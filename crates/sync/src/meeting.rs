//! RFCOMM bootstrap. The transport is untrusted until Session::establish completes.
use crypto::{Error, Result, SharedSecret, derive, equal, open, seal};
use identity::{Card, ContactStore, Identity};
use protocol_btp::Session;
use storage::Vault;
use transport_api::{Connection, Link, PeerInfo};

/// Service lookup is independent of the confidential invitation.
pub const SERVICE: u128 = 0x51983c3d_766e_433e_b748_7b0e12cc98a3;

/// Generate a one-use, 96-bit invitation.
pub fn code() -> Result<String> {
    Ok(crypto::random::<12>()?
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect())
}
fn pass(code: &str) -> Result<SharedSecret> {
    let s = code.replace([' ', '-'], "").to_ascii_uppercase();
    if s.len() != 24 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Invalid);
    }
    derive(s.as_bytes(), b"SafeTie/code/v1")
}
/// Use a QR card as an invitation while its owner is showing it.
pub fn qr_code(c: &Card) -> Result<String> {
    Ok(c.digest()?[..12]
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect())
}
async fn card_exchange(io: &mut dyn Link, k: &SharedSecret, me: &Card, dial: bool) -> Result<Card> {
    let mut plain = vec![0; 3000];
    let raw = me.bytes()?;
    if raw.len() > 2998 {
        return Err(Error::Limit);
    }
    plain[..2].copy_from_slice(&(raw.len() as u16).to_be_bytes());
    plain[2..2 + raw.len()].copy_from_slice(&raw);
    let packet = seal(k, &[dial as u8], &plain)?;
    let mut buf = vec![0; 3040];
    if dial {
        io.write(&packet).await?;
        io.read(&mut buf).await?
    } else {
        io.read(&mut buf).await?;
        io.write(&packet).await?
    }
    let p = open(k, &[(!dial) as u8], &buf)?;
    let n = u16::from_be_bytes([p[0], p[1]]) as usize;
    Card::decode(p.get(2..2 + n).ok_or(Error::Invalid)?)
}
/// Dial with a pinned contact or an invitation. The listener supplies a random challenge.
pub async fn exchange(
    node: &super::Node,
    mut link: Box<dyn Link>,
    dial: bool,
    peer: Option<Card>,
    invite: Option<String>,
    route: &str,
) -> Result<bool> {
    let me = &node.me;
    let v = &node.vault;
    let mut nonce = [0u8; 32];
    let mut proof = [0u8; 32];
    let (key, known) = if dial {
        link.read(&mut nonce).await?;
        let key = if let Some(c) = &invite {
            pass(c)?
        } else {
            me.card().rendezvous(peer.as_ref().ok_or(Error::Invalid)?)?
        };
        let proof = derive(&key[..], &[b"proof".as_slice(), &nonce].concat())?;
        link.write(&proof[..]).await?;
        (key, if invite.is_some() { None } else { peer.clone() })
    } else {
        nonce = crypto::random()?;
        link.write(&nonce).await?;
        link.read(&mut proof).await?;
        let mut found = None;
        if let Some(c) = invite {
            for candidate in [c, qr_code(me.card())?] {
                let key = pass(&candidate)?;
                if equal(
                    &derive(&key[..], &[b"proof".as_slice(), &nonce].concat())?[..],
                    &proof,
                ) {
                    found = Some((key, None));
                }
            }
        }
        for c in v.contacts().await? {
            let key = c.rendezvous(me.card())?;
            if equal(
                &derive(&key[..], &[b"proof".as_slice(), &nonce].concat())?[..],
                &proof,
            ) {
                found = Some((key, Some(c)))
            }
        }
        found.ok_or(Error::Invalid)?
    };
    let meeting = known.is_none();
    let remote = match known {
        Some(c) => c,
        None => card_exchange(&mut *link, &derive(&key[..], &nonce)?, me.card(), dial).await?,
    };
    if peer.as_ref().is_some_and(|p| p != &remote) || remote.address() == me.card().address() {
        return Err(Error::Invalid);
    }
    let conn = Connection {
        peer: PeerInfo(remote.address()),
        link,
    };
    let mut session = Session::establish(conn, me, &remote, dial).await?;
    pin(v, &remote, me).await?;
    if dial {
        v.set_route(remote.id(), route.to_owned()).await?;
    }
    if !meeting {
        node.sync(&mut session, dial).await?
    }
    Ok(meeting)
}
async fn pin(v: &Vault, c: &Card, me: &Identity) -> Result<()> {
    if me.card().id() == c.id() {
        return Err(Error::Invalid);
    }
    match v.find(c.id()).await? {
        Some(existing) if &existing != c => Err(Error::Invalid),
        Some(_) => Ok(()),
        None => v.add(c.clone(), c.digest()?).await,
    }
}
