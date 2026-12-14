#![forbid(unsafe_code)]
pub mod chat;
pub mod meeting;
mod profiles;
use crypto::{Error, Result, blocking, hash};
use identity::{Card, ContactStore, Id, Identity};
use protocol_btp::BtpSession;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use storage::{MAX_CHUNKS, Message, Vault};
const WEEK: u64 = 604800;
const PAGE: usize = 128;
fn now() -> Result<u64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| Error::Limit)?
        .as_secs())
}
#[derive(Serialize, Deserialize)]
struct Header {
    to: Id,
    expires: u64,
    reply: Vec<u8>,
}
#[derive(Serialize, Deserialize)]
struct Envelope {
    header: Header,
    body: Vec<u8>,
}
#[derive(Serialize, Deserialize)]
struct Letter {
    from: Id,
    text: String,
    sig: Vec<u8>,
}
fn encode<T: Serialize>(v: &T) -> Result<Vec<u8>> {
    postcard::to_allocvec(v).map_err(|_| Error::Invalid)
}
fn decode<T: serde::de::DeserializeOwned + Serialize>(raw: &[u8]) -> Result<T> {
    let v = postcard::from_bytes(raw).map_err(|_| Error::Invalid)?;
    if encode(&v)? != raw {
        return Err(Error::Invalid);
    }
    Ok(v)
}
fn transcript(h: &Header, from: Id, text: &str) -> Result<Vec<u8>> {
    encode(&(b"letter/v1", h, from, text))
}
fn pack(me: &Identity, to: &Card, text: String) -> Result<Vec<u8>> {
    if text.is_empty() || text.len() > 4096 {
        return Err(Error::Limit);
    }
    let (reply, k) = crypto::encaps(to.key())?;
    let header = Header {
        to: to.id(),
        expires: now()? + WEEK,
        reply,
    };
    let from = me.card().id();
    let sig = me.sign(&transcript(&header, from, &text)?)?;
    let body = crypto::seal(&k, &encode(&header)?, &encode(&Letter { from, text, sig })?)?;
    encode(&Envelope { header, body })
}
fn inspect(raw: &[u8]) -> Result<Envelope> {
    if raw.len() > 8000 {
        return Err(Error::Limit);
    }
    let e: Envelope = decode(raw)?;
    if e.header.reply.len() != 1120 || e.header.expires > now()? + WEEK + 300 || e.body.len() < 2492
    {
        return Err(Error::Invalid);
    }
    Ok(e)
}
enum Payload {
    Text(Id, String),
    Receipt(Id, Id),
}
fn receipt(me: &Identity, author: &Card, digest: Id, expires: u64) -> Result<Vec<u8>> {
    let (reply, key) = crypto::encaps(author.key())?;
    let header = Header {
        to: author.id(),
        expires,
        reply,
    };
    let from = me.card().id();
    let sig = me.sign(&encode(&(b"receipt/v1", &header, from, digest))?)?;
    // The marker is inside the ciphertext. An old reader cannot decode it as a letter.
    let plain = encode(&([255u8; 32], 255u8, from, digest, sig))?;
    let body = crypto::seal(&key, &encode(&header)?, &plain)?;
    encode(&Envelope { header, body })
}
fn unpack(me: &Identity, e: Envelope, contacts: &[Card]) -> Result<Payload> {
    if e.header.to != me.card().id() || e.header.expires <= now()? {
        return Err(Error::Invalid);
    }
    let k = me.receive(&e.header.reply)?;
    let plain = crypto::open(&k, &encode(&e.header)?, &e.body)?;
    if let Some(data) = plain.strip_prefix(&[255u8; 33]) {
        let (from, digest, sig): (Id, Id, Vec<u8>) = decode(data)?;
        let signer = contacts
            .iter()
            .find(|c| c.id() == from)
            .ok_or(Error::Invalid)?;
        signer.verify(&encode(&(b"receipt/v1", &e.header, from, digest))?, &sig)?;
        return Ok(Payload::Receipt(from, digest));
    }
    let m: Letter = decode(&plain)?;
    let author = contacts
        .iter()
        .find(|c| c.id() == m.from)
        .ok_or(Error::Invalid)?;
    author.verify(&transcript(&e.header, m.from, &m.text)?, &m.sig)?;
    Ok(Payload::Text(m.from, m.text))
}
/// Offline queue, inbox and opaque relay cache.
#[derive(Clone)]
pub struct Node {
    reactions: std::sync::Arc<tokio::sync::Mutex<()>>,
    cache: std::sync::Arc<tokio::sync::Mutex<chat::Cache>>,
    arrivals: Arc<Mutex<BTreeSet<Id>>>,
    vault: Vault,
    me: Identity,
}
impl Node {
    /// Bind the unlocked local identity to storage.
    pub fn new(vault: Vault, me: Identity) -> Self {
        Self {
            vault,
            me,
            reactions: Default::default(),
            cache: Default::default(),
            arrivals: Default::default(),
        }
    }
    /// One notification per conversation per batch, even for multipart files.
    pub fn take_arrivals(&self) -> BTreeSet<Id> {
        std::mem::take(&mut *self.arrivals.lock().unwrap_or_else(|e| e.into_inner()))
    }
    async fn inventory(&self) -> Result<BTreeMap<Id, Vec<u8>>> {
        let mut map = BTreeMap::new();
        for raw in self.vault.chunks().await? {
            let id = hash(&raw);
            if inspect(&raw)?.header.expires <= now()? {
                self.vault.discard(id).await?
            } else {
                map.insert(id, raw);
            }
        }
        Ok(map)
    }
    /// Return only letters authenticated against current contacts.
    pub async fn inbox(&self) -> Result<Vec<(Id, String)>> {
        let map = self.inventory().await?;
        let contacts = self.vault.contacts().await?;
        let me = self.me.clone();
        blocking(move || {
            let mut out = vec![];
            for raw in map.into_values() {
                let e = inspect(&raw)?;
                if let Ok(Payload::Text(from, text)) = unpack(&me, e, &contacts) {
                    out.push(Message::new(from, false, text)?)
                }
            }
            let mut timeline = chat::merge(me.card().id(), out)?;
            timeline.order_posts();
            Ok(timeline
                .items
                .iter()
                .map(|m| (m.author, m.text.clone()))
                .collect())
        })
        .await
    }
    /// Exchange bounded inventories and request missing immutable chunks.
    /// A broken transfer resumes by content hash at the next encounter.
    pub async fn sync(&self, s: &mut dyn BtpSession, dial: bool) -> Result<()> {
        let mut map = self.inventory().await?;
        if dial {
            push(s, &map, &self.vault).await?;
            self.pull(s, &mut map).await?;
        } else {
            self.pull(s, &mut map).await?;
            push(s, &map, &self.vault).await?;
        }
        if let Some(peer) = s.profile_peer() {
            profiles::exchange(&self.vault, s, peer, dial).await?;
        }
        Ok(())
    }
    async fn pull(&self, s: &mut dyn BtpSession, map: &mut BTreeMap<Id, Vec<u8>>) -> Result<()> {
        let mut seen = BTreeSet::new();
        // The sender terminates the inventory with an extra empty page.
        // Leave room for a receipt per incoming letter. Even a full inbox must
        // finish the request/response handshake so the reverse leg can run.
        let mut free = MAX_CHUNKS.saturating_sub(map.len());
        for _ in 0..=MAX_CHUNKS.div_ceil(PAGE) {
            let page: Vec<Id> = decode(&s.recv_stream().await?)?;
            if page.is_empty() {
                return Ok(());
            }
            if page.len() > PAGE
                || page.iter().any(|id| !seen.insert(*id))
                || seen.len() > MAX_CHUNKS
            {
                return Err(Error::Invalid);
            }
            let want: Vec<_> = page
                .into_iter()
                .filter(|id| !map.contains_key(id))
                .take(free / 2)
                .collect();
            s.send_stream(&encode(&want)?).await?;
            for id in want {
                let raw = s.recv_stream().await?;
                if hash(&raw) != id {
                    return Err(Error::Invalid);
                }
                if free < 2 {
                    continue;
                }
                let e = inspect(&raw)?;
                if e.header.expires <= now()? {
                    continue;
                }
                if e.header.to != self.me.card().id() {
                    account_store(&mut free, self.vault.store(raw, None).await, 1)?;
                    continue;
                }
                let contacts = self.vault.contacts().await?;
                let me = self.me.clone();
                let expires = e.header.expires;
                let Ok(payload) = blocking(move || unpack(&me, e, &contacts)).await else {
                    continue;
                };
                match payload {
                    Payload::Receipt(signer, digest) => {
                        self.vault.advance(vec![digest], Some(signer)).await?;
                        account_store(&mut free, self.vault.store(raw, None).await, 1)?;
                    }
                    Payload::Text(peer, text) => {
                        let me = self.me.clone();
                        let author = self.vault.find(peer).await?.ok_or(Error::Invalid)?;
                        let ack = blocking(move || receipt(&me, &author, id, expires)).await?;
                        let chat = chat::incoming_chat(self.me.card().id(), peer, &text);
                        let message = Message::new(peer, false, text)?;
                        let stored = self
                            .vault
                            .store_with_receipt(raw, Some(message), Some(ack.clone()))
                            .await;
                        if account_store(&mut free, stored, 2)? {
                            if let Some(chat) = chat {
                                self.arrivals
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .insert(chat);
                            }
                            // Include fresh receipts in this encounter's return inventory.
                            map.insert(hash(&ack), ack);
                        }
                    }
                }
            }
        }
        Err(Error::Limit)
    }
}
// Another connection can fill the queue after the inventory snapshot.
// Drain the requested page without claiming delivery of unsaved envelopes.
fn account_store(free: &mut usize, stored: Result<bool>, slots: usize) -> Result<bool> {
    match stored {
        Ok(true) => {
            *free -= slots;
            Ok(true)
        }
        Ok(false) => Ok(false),
        Err(Error::Limit) => {
            *free = 0;
            Ok(false)
        }
        Err(err) => Err(err),
    }
}
async fn push(s: &mut dyn BtpSession, map: &BTreeMap<Id, Vec<u8>>, vault: &Vault) -> Result<()> {
    let ids: Vec<_> = map.keys().copied().collect();
    for page in ids.chunks(PAGE) {
        s.send_stream(&encode(&page)?).await?;
        let wanted: Vec<Id> = decode(&s.recv_stream().await?)?;
        let mut allowed: BTreeSet<_> = page.iter().copied().collect();
        for &id in &wanted {
            if !allowed.remove(&id) {
                return Err(Error::Invalid);
            }
            s.send_stream(map.get(&id).ok_or(Error::Invalid)?).await?
        }
        vault.advance(wanted, None).await?;
    }
    s.send_stream(&encode(&Vec::<Id>::new())?).await
}
#[cfg(test)]
mod tests {
    use super::*;
    use protocol_btp::Session;
    use transport_api::{Mock, PeerInfo, Transport};
    async fn node(n: u8) -> Result<Node> {
        let v = Vault::unlock(":memory:".into(), "some-test-password".to_string().into()).await?;
        let me = v.identity(Some((n.to_string(), [n; 6]))).await?;
        Ok(Node::new(v, me))
    }
    async fn meet(a: &Node, b: &Node) -> Result<()> {
        let p = PeerInfo(b.me.card().address());
        let (x, y) = Mock::pair(PeerInfo(a.me.card().address()), p);
        let c = x.connect(&p).await?;
        let d = y.accept().await?;
        let (mut s, mut r) = tokio::try_join!(
            Session::establish(c, &a.me, b.me.card(), true),
            Session::establish(d, &b.me, a.me.card(), false)
        )?;
        tokio::try_join!(a.sync(&mut s, true), b.sync(&mut r, false))?;
        Ok(())
    }
    #[tokio::test]
    async fn direct_profiles() -> Result<()> {
        let (a, b) = tokio::try_join!(node(1), node(2))?;
        for (local, remote) in [(&a, &b), (&b, &a)] {
            let card = remote.me.card();
            local.vault.add(card.clone(), card.digest()?).await?;
        }
        let id = a.me.card().id();
        let mut profile = a.vault.profile().await?;
        profile.update("Личное".into(), None)?;
        a.vault.save_profile(profile.clone()).await?;
        meet(&a, &b).await?;
        assert_eq!(b.vault.contact_profile(id).await?.bio(), "");
        profile.shared = true;
        profile.update("Привет".into(), None)?;
        a.vault.save_profile(profile.clone()).await?;
        meet(&b, &a).await?;
        assert_eq!(b.vault.contact_profile(id).await?.bio(), "Привет");
        assert!(b.history().await?.is_empty());
        profile.shared = false;
        a.vault.save_profile(profile).await?;
        meet(&a, &b).await?;
        b.vault.cache_profile(id, 1, "stale".into(), vec![]).await?;
        assert_eq!(b.vault.contact_profile(id).await?.bio(), "");
        assert!(
            b.vault
                .cache_profile(id, 3, "bad".into(), vec![1])
                .await
                .is_err()
        );
        b.vault.remove(id).await?;
        assert_eq!(b.vault.contact_profile(id).await?.revision(), 0);
        assert!(
            b.vault
                .cache_profile(id, 4, "late".into(), vec![])
                .await
                .is_err()
        );
        Ok(())
    }
    #[tokio::test]
    async fn reactions_survive_reordering_and_reopen() -> Result<()> {
        let (a, b, c) = tokio::try_join!(node(1), node(2), node(3))?;
        for local in [&a, &b, &c] {
            for remote in [&a, &b, &c] {
                let card = remote.me.card();
                if card.id() != local.me.card().id() {
                    local.vault.add(card.clone(), card.digest()?).await?;
                }
            }
        }
        let peer = b.me.card().id();
        a.send(peer, "same".into()).await?;
        a.send(peer, "same".into()).await?;
        let post = a.timeline().await?.items[0].post_id.unwrap();
        tokio::try_join!(a.react(peer, post, 0), a.react(peer, post, 1))?;
        assert!(a.react(peer, post, 2).await.is_err());
        assert!(a.react(peer, post, 5).await.is_err());
        a.react(peer, post, 0).await?;
        meet(&a, &b).await?;
        b.react(a.me.card().id(), post, 1).await?;
        meet(&a, &b).await?;
        let t = Node::new(a.vault.clone(), a.me.clone()).timeline().await?;
        assert_eq!(t.items.len(), 2);
        assert_eq!(t.items[0].counts, [0, 2, 0, 0, 0]);
        assert_eq!(t.items[1].counts, [0; 5]);
        let room = a
            .create_room("group".into(), vec![peer, c.me.card().id()])
            .await?;
        let group = a
            .timeline()
            .await?
            .items
            .iter()
            .find(|m| m.peer == room)
            .unwrap()
            .post_id
            .unwrap();
        a.react(room, group, 4).await?;
        meet(&a, &b).await?;
        b.react(room, group, 3).await?;
        meet(&b, &c).await?;
        meet(&a, &c).await?;
        assert_eq!(
            c.timeline()
                .await?
                .items
                .iter()
                .find(|m| m.peer == room)
                .unwrap()
                .counts,
            [0, 0, 0, 1, 1]
        );
        Ok(())
    }
    #[tokio::test]
    async fn reply_after_large_attachment() -> Result<()> {
        let (sender, phone) = tokio::try_join!(node(1), node(2))?;
        for (local, remote) in [(&sender, &phone), (&phone, &sender)] {
            let card = remote.me.card();
            local.vault.add(card.clone(), card.digest()?).await?;
        }
        let to = phone.me.card().id();
        sender
            .post(to, Some("full.bin".into()), vec![7; chat::MAX_FILE])
            .await?;
        meet(&sender, &phone).await?;
        assert_eq!(
            phone.timeline().await?.items[0]
                .file
                .as_ref()
                .unwrap()
                .1
                .len(),
            chat::MAX_FILE
        );
        let reply = |text: &str| phone.send(sender.me.card().id(), text.to_owned());
        reply("after one").await?;
        meet(&sender, &phone).await?;
        assert!(
            sender
                .history()
                .await?
                .iter()
                .any(|m| m.text == "after one")
        );
        // More than eight pages including the receipts. The phone only listens.
        sender
            .post(to, Some("extra.bin".into()), vec![4; 384 * 1024])
            .await?;
        meet(&sender, &phone).await?;
        assert!(sender.vault.chunks().await?.len() > 1024);
        reply("after nine pages").await?;
        meet(&sender, &phone).await?;
        assert!(
            sender
                .history()
                .await?
                .iter()
                .any(|m| m.text == "after nine pages")
        );
        meet(&sender, &phone).await?;
        assert!(phone.history().await?.iter().any(|m|m.text=="after nine pages" && m.delivery==storage::Delivery::Delivered));
        Ok(())
    }
    #[tokio::test]
    async fn burst_keeps_composition_order() -> Result<()> {
        let (a, b) = tokio::try_join!(node(1), node(2))?;
        for (local, remote) in [(&a, &b), (&b, &a)] {
            let card = remote.me.card();
            local.vault.add(card.clone(), card.digest()?).await?;
        }
        let expected: Vec<_> = (0..135).map(|i| format!("message {i}")).collect();
        for text in &expected {
            a.post(b.me.card().id(), None, text.as_bytes().to_vec())
                .await?;
        }
        meet(&a, &b).await?;
        for local in [&a, &b] {
            let reopened = Node::new(local.vault.clone(), local.me.clone());
            let actual: Vec<_> = reopened
                .timeline()
                .await?
                .items
                .iter()
                .map(|m| m.text.clone())
                .collect();
            assert_eq!(actual, expected);
        }
        Ok(())
    }
    #[tokio::test]
    async fn relay() -> Result<()> {
        let (a, b, c) = tokio::try_join!(node(1), node(2), node(3))?;
        for i in [&a, &b, &c] {
            for j in [&a, &b, &c] {
                let card = j.me.card();
                if i.me.card() != card {
                    i.vault.add(card.clone(), card.digest()?).await?
                }
            }
        }
        let digest = a.send(c.me.card().id(), "Привет".into()).await?;
        assert!(a.history().await?[0].delivery == storage::Delivery::Queued);
        meet(&a, &b).await?;
        assert!(a.history().await?[0].delivery == storage::Delivery::Sent);
        a.vault
            .advance(vec![digest], Some(b.me.card().id()))
            .await?;
        assert!(a.history().await?[0].delivery == storage::Delivery::Sent);
        assert!(b.inbox().await?.is_empty());
        assert!(b.take_arrivals().is_empty());
        assert!(b.history().await?.is_empty());
        assert!(a.history().await?[0].outgoing);
        let raw = b.vault.chunks().await?.pop().ok_or(Error::Invalid)?;
        let e = inspect(&raw)?;
        assert!(
            crypto::open(
                &b.me.receive(&e.header.reply)?,
                &encode(&e.header)?,
                &e.body
            )
            .is_err()
        );
        meet(&b, &c).await?;
        meet(&b, &c).await?;
        assert_eq!(
            c.inbox().await?,
            vec![(a.me.card().id(), "Привет".to_string())]
        );
        assert_eq!(c.take_arrivals(), BTreeSet::from([a.me.card().id()]));
        assert!(c.take_arrivals().is_empty());
        let letters = c.history().await?;
        assert_eq!(letters.len(), 1);
        assert!(!letters[0].outgoing);
        meet(&b, &a).await?;
        assert!(a.history().await?[0].delivery == storage::Delivery::Delivered);
        assert_eq!(a.history().await?.len(), 1);
        assert!(b.history().await?.is_empty());
        meet(&a, &c).await?;
        assert!(a.history().await?[0].delivery == storage::Delivery::Delivered);
        Ok(())
    }
    #[tokio::test]
    async fn reuse_unchanged_rows() -> Result<()> {
        let (a, b) = tokio::try_join!(node(1), node(2))?;
        let card = b.me.card();
        a.vault.add(card.clone(), card.digest()?).await?;
        let id = a.send(card.id(), "first".into()).await?;
        let first = a.timeline().await?;
        let other = a.send(card.id(), "second".into()).await?;
        let next = a.clone().timeline().await?;
        let find = |t: &chat::Timeline, text: &str| {
            t.items.iter().find(|m| m.text == text).unwrap().clone()
        };
        assert!(std::sync::Arc::ptr_eq(
            &first.items[0],
            &find(&next, "first")
        ));
        a.vault.advance(vec![id], None).await?;
        let sent = a.timeline().await?;
        assert!(find(&sent, "first").delivery == storage::Delivery::Sent);
        assert!(std::sync::Arc::ptr_eq(
            &find(&next, "second"),
            &find(&sent, "second")
        ));
        a.vault.discard(other).await?;
        assert_eq!(a.timeline().await?.items.len(), 1);
        let mut expired = inspect(&pack(&a.me, card, "expired".into())?)?;
        expired.header.expires = 0;
        a.vault
            .store(
                encode(&expired)?,
                Some(Message::new(card.id(), true, "expired".into())?),
            )
            .await?;
        assert_eq!(a.timeline().await?.items.len(), 1);
        assert_eq!(a.vault.chunks().await?.len(), 1);
        Ok(())
    }
    #[tokio::test]
    async fn group_file_and_reply() -> Result<()> {
        let (a, b, c) = tokio::try_join!(node(1), node(2), node(3))?;
        for i in [&a, &b, &c] {
            for j in [&a, &b, &c] {
                let card = j.me.card();
                if i.me.card() != card {
                    i.vault.add(card.clone(), card.digest()?).await?;
                }
            }
        }
        let room = a
            .create_room("Группа".into(), vec![b.me.card().id(), c.me.card().id()])
            .await?;
        let content: Vec<u8> = (0..6100).map(|i| i as u8).collect();
        a.post(room, Some("вложение.bin".into()), content.clone())
            .await?;
        assert_eq!(a.timeline().await?.items.len(), 2);
        meet(&a, &b).await?;
        assert_eq!(b.take_arrivals(), BTreeSet::from([room]));
        assert!(a.take_arrivals().is_empty());
        b.post(room, None, "Ответ".as_bytes().to_vec()).await?;
        meet(&b, &c).await?;
        assert_eq!(c.take_arrivals(), BTreeSet::from([room]));
        let t = c.timeline().await?;
        assert_eq!(t.rooms[&room].name, "Группа");
        assert_eq!(t.items.len(), 3);
        assert!(
            t.items
                .iter()
                .any(|m| m.text == "Ответ" && m.author == b.me.card().id())
        );
        assert!(
            t.items
                .iter()
                .any(|m| m.file.as_ref().is_some_and(|(_, data)| *data == content))
        );
        assert!(c.post(room, Some("../bad".into()), vec![1]).await.is_err());
        assert!(
            c.post(room, Some("large".into()), vec![0; chat::MAX_FILE + 1])
                .await
                .is_err()
        );
        Ok(())
    }
    proptest::proptest! {
        #[test]
        fn canonical(ids in proptest::collection::vec(proptest::prelude::any::<Id>(), 0..128)) {
            let mut b = encode(&ids).unwrap();
            assert_eq!(decode::<Vec<Id>>(&b).unwrap(), ids);
            b.push(0);
            assert!(decode::<Vec<Id>>(&b).is_err());
        }
    }
}
