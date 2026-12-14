#![forbid(unsafe_code)]
use async_trait::async_trait;
use crypto::{
    Error, Hybrid, KeyExchange, Result, SharedSecret, blocking, derive, equal, open, seal,
};
use identity::{Card, Identity};
use tokio::time::{Duration, Instant};
use transport_api::Connection;
/// Size of each encrypted application record including its tag.
pub const RECORD: usize = 8192;
/// Rotation measured from session start, independent of wall clock offsets.
pub const ROTATION: Duration = Duration::from_secs(86400);
const WIDTH: u64 = 64;
/// Authenticated full-duplex record layer. Discard session on I/O error.
#[async_trait]
pub trait BtpSession: Send {
    /// Pinned identity, only when the authenticated peer supports profile exchange.
    fn profile_peer(&self) -> Option<identity::Id> {
        None
    }
    /// Send one padded record.
    async fn send_stream(&mut self, data: &[u8]) -> Result<()>;
    /// Authenticate and strip padding from a record.
    async fn recv_stream(&mut self) -> Result<Vec<u8>>;
}
#[derive(Default)]
struct Window {
    next: u64,
    seen: u64,
}
impl Window {
    fn range(&self) -> std::ops::Range<u64> {
        self.next.saturating_sub(WIDTH)..self.next.saturating_add(WIDTH)
    }
    fn accept(&mut self, i: u64) -> Result<()> {
        if !self.range().contains(&i) {
            return Err(Error::Invalid);
        }
        if i >= self.next {
            self.seen = self
                .seen
                .checked_shl((i - self.next + 1) as u32)
                .unwrap_or(0)
                | 1;
            self.next = i + 1;
        } else {
            let bit = 1 << (self.next - i - 1);
            if self.seen & bit != 0 {
                return Err(Error::Invalid);
            }
            self.seen |= bit
        }
        Ok(())
    }
}
fn tag(k: &SharedSecret, i: u64) -> Result<SharedSecret> {
    derive(&k[..], &i.to_be_bytes())
}
fn advance(k: &SharedSecret) -> Result<SharedSecret> {
    derive(&k[..], b"rotate")
}
// Encrypted padding was all zero in older clients. They ignore this suffix.
const PROFILE_CAP: &[u8] = b"STprofile1";
struct Receiver {
    profiles: bool,
    key: SharedSecret,
    window: Window,
}
impl Receiver {
    fn new(key: SharedSecret) -> Self {
        Self {
            key,
            profiles: false,
            window: Window::default(),
        }
    }
    fn decode(&mut self, packet: &[u8]) -> Result<Option<Vec<u8>>> {
        let (prefix, body) = packet.split_at_checked(16).ok_or(Error::Invalid)?;
        let mut matched = None;
        for i in self.window.range() {
            if equal(prefix, &tag(&self.key, i)?[..16]) {
                matched = Some(i)
            }
        }
        let Some(i) = matched else { return Ok(None) };
        let plain = open(&self.key, prefix, body)?;
        let (size, data) = plain.split_at_checked(2).ok_or(Error::Invalid)?;
        let len = u16::from_be_bytes([size[0], size[1]]) as usize;
        let msg = data.get(..len).ok_or(Error::Invalid)?;
        self.window.accept(i)?;
        self.profiles |= data[len..].ends_with(PROFILE_CAP);
        Ok(Some(msg.to_vec()))
    }
}
/// Session with separate sender chains and bounded late delivery.
pub struct Session {
    peer: identity::Id,
    io: Connection,
    tx: SharedSecret,
    seq: u64,
    started: Instant,
    rx: Receiver,
    old: Option<(Instant, Receiver)>,
}
async fn flight(c: &mut Connection, key: &SharedSecret, label: &[u8], bytes: &[u8]) -> Result<()> {
    c.link.write(&seal(key, label, bytes)?).await
}
async fn receive(
    c: &mut Connection,
    key: &SharedSecret,
    label: &[u8],
    len: usize,
) -> Result<Vec<u8>> {
    let mut buf = vec![0; len + 40];
    c.link.read(&mut buf).await?;
    open(key, label, &buf)
}
async fn signed(me: Identity, ctx: Vec<u8>, body: Vec<u8>) -> Result<Vec<u8>> {
    blocking(move || {
        let sig = me.sign(&[ctx.as_slice(), &body].concat())?;
        Ok([body, sig].concat())
    })
    .await
}
async fn checked(peer: Card, ctx: Vec<u8>, bytes: Vec<u8>, n: usize) -> Result<Vec<u8>> {
    blocking(move || {
        let (body, sig) = bytes.split_at_checked(n).ok_or(Error::Invalid)?;
        peer.verify(&[ctx.as_slice(), body].concat(), sig)?;
        Ok(body.to_vec())
    })
    .await
}
impl Session {
    /// Authenticate pinned QR identities with a fresh signed hybrid handshake.
    /// The caller must enforce a deadline and obtain the card from its contact store.
    pub async fn establish(
        mut c: Connection,
        me: &Identity,
        peer: &Card,
        dial: bool,
    ) -> Result<Self> {
        if c.peer.0 != peer.address() || peer.id() == me.card().id() {
            return Err(Error::Invalid);
        }
        let (a, b) = if dial {
            (me.card(), peer)
        } else {
            (peer, me.card())
        };
        let mask = a.rendezvous(b)?;
        let ctx = [b"btp1".as_slice(), &a.digest()?, &b.digest()?].concat();
        let mut kex = Hybrid::default();
        let secret = if dial {
            let offer = kex.initiate().await?;
            let first = signed(me.clone(), ctx.clone(), offer.clone()).await?;
            flight(&mut c, &mask, b"offer", &first).await?;
            let second = receive(&mut c, &mask, b"reply", 1120 + 2420).await?;
            let reply = checked(peer.clone(), [ctx, offer].concat(), second, 1120).await?;
            kex.finish(reply).await?
        } else {
            let first = receive(&mut c, &mask, b"offer", 1216 + 2420).await?;
            let offer = checked(peer.clone(), ctx.clone(), first, 1216).await?;
            let (reply, key) = kex.respond(offer.clone()).await?;
            let second = signed(me.clone(), [ctx, offer].concat(), reply).await?;
            flight(&mut c, &mask, b"reply", &second).await?;
            key
        };
        let mut tx = derive(&secret[..], b"initiator")?;
        let mut rx = derive(&secret[..], b"responder")?;
        if !dial {
            std::mem::swap(&mut tx, &mut rx)
        }
        flight(&mut c, &tx, b"confirm", &[]).await?;
        receive(&mut c, &rx, b"confirm", 0).await?;
        Ok(Self {
            peer: peer.id(),
            io: c,
            tx,
            seq: 0,
            started: Instant::now(),
            rx: Receiver::new(rx),
            old: None,
        })
    }
}
#[async_trait]
impl BtpSession for Session {
    fn profile_peer(&self) -> Option<identity::Id> {
        self.rx.profiles.then_some(self.peer)
    }
    async fn send_stream(&mut self, data: &[u8]) -> Result<()> {
        if data.len() > RECORD - 58 {
            return Err(Error::Limit);
        }
        if self.started.elapsed() >= ROTATION {
            self.tx = advance(&self.tx)?;
            self.started = Instant::now();
            self.seq = 0;
        }
        let prefix = tag(&self.tx, self.seq)?;
        self.seq = self.seq.checked_add(1).ok_or(Error::Limit)?;
        let mut padded = vec![0; RECORD - 56];
        padded[..2].copy_from_slice(&(data.len() as u16).to_be_bytes());
        padded[2..2 + data.len()].copy_from_slice(data);
        let start = padded.len() - PROFILE_CAP.len();
        if data.len() + 2 <= start {
            padded[start..].copy_from_slice(PROFILE_CAP);
        }
        let body = seal(&self.tx, &prefix[..16], &padded)?;
        self.io.link.write(&[&prefix[..16], &body].concat()).await
    }
    async fn recv_stream(&mut self) -> Result<Vec<u8>> {
        let mut buf = vec![0; RECORD];
        self.io.link.read(&mut buf).await?;
        if self
            .old
            .as_ref()
            .is_some_and(|(t, _)| t.elapsed() > Duration::from_millis(identity::LATENCY as u64))
        {
            self.old = None
        }
        if let Some(msg) = self.rx.decode(&buf)? {
            return Ok(msg);
        }
        if let Some((_, old)) = &mut self.old
            && let Some(msg) = old.decode(&buf)?
        {
            return Ok(msg);
        }
        let mut next = Receiver::new(advance(&self.rx.key)?);
        let msg = next.decode(&buf)?.ok_or(Error::Invalid)?;
        self.old = Some((Instant::now(), std::mem::replace(&mut self.rx, next)));
        Ok(msg)
    }
}

/// Pair-specific RFCOMM service, ordered by dialing and listening role.
/// Independent of Bluetooth MAC addresses and distinct from BTP traffic keys.
pub fn rfcomm_uuid(dialer: &Card, listener: &Card) -> Result<[u8; 16]> {
    let key = dialer.rendezvous(listener)?;
    let derived = derive(&key[..], b"SafeTie/RFCOMM/v1")?;
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&derived[..16]);
    bytes[6] = (bytes[6] & 15) | 0x80;
    bytes[8] = (bytes[8] & 63) | 0x80;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn rollover() -> Result<()> {
        use transport_api::{Mock, PeerInfo, Transport};
        let a = Identity::restore([1; 32].into(), "A".into(), [1; 6])?;
        let b = Identity::restore([2; 32].into(), "B".into(), [2; 6])?;
        let target = PeerInfo(b.card().address());
        let (x, y) = Mock::pair(PeerInfo(a.card().address()), target);
        let c = x.connect(&target).await?;
        let d = y.accept().await?;
        let (mut s, mut r) = tokio::try_join!(
            Session::establish(c, &a, b.card(), true),
            Session::establish(d, &b, a.card(), false)
        )?;
        assert!(r.profile_peer().is_none());
        s.send_stream(b"before").await?;
        assert_eq!(r.recv_stream().await?, b"before");
        assert_eq!(r.profile_peer(), Some(a.card().id()));
        s.started -= ROTATION;
        s.send_stream(b"after").await?;
        assert_eq!(r.recv_stream().await?, b"after");
        assert!(r.old.is_some());
        assert_eq!(s.seq, 1);
        Ok(())
    }

    proptest::proptest! {
        #[test]
        fn sliding(indices in proptest::collection::vec(0u64..400, 1..200)) {
            let mut window = Window::default();
            let mut seen = std::collections::BTreeSet::new();
            for i in indices {
                let high = seen.last().copied().map_or(0u64, |x: u64| x + 1);
                let ok = i + 64 >= high && i < high + 64 && seen.insert(i);
                assert_eq!(window.accept(i).is_ok(), ok);
            }
        }
    }
}
