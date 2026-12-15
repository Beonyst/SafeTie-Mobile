#![forbid(unsafe_code)]
mod profile;
use async_trait::async_trait;
use crypto::{Error, Result, SharedSecret, blocking, derive, open, seal};
use identity::{Card, ContactStore, Id, Identity};
pub use profile::{MAX_AVATAR, Profile};
use redb::{
    Database, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition,
    WriteTransaction,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use zeroize::Zeroizing;

type Schema = TableDefinition<'static, &'static [u8], &'static [u8]>;
const META: Schema = TableDefinition::new("profile_v1");
const CONTACTS: Schema = TableDefinition::new("contacts_v1");
/// Shared bound for stored envelopes and a peer's advertised inventory.
pub const MAX_CHUNKS: usize = 4096;
const CHUNKS: Schema = TableDefinition::new("chunks_v1");
const HISTORY: Schema = TableDefinition::new("history_v1");

fn db<T, E>(r: std::result::Result<T, E>) -> Result<T> {
    r.map_err(|_| Error::Storage)
}
fn encode<T: Serialize>(v: &T) -> Result<Zeroizing<Vec<u8>>> {
    Ok(Zeroizing::new(db(postcard::to_allocvec(v))?))
}
fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    db(postcard::from_bytes(bytes))
}
/// Monotonic state of a locally composed message.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Delivery {
    /// Old history contains no transfer state.
    Unknown,
    /// No successful transfer yet.
    #[default]
    Queued,
    /// Written to a neighbour, possibly a relay.
    Sent,
    /// The intended recipient signed a receipt.
    Delivered,
}
impl Delivery {
    /// Outgoing status shared by both interfaces.
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Нет подтверждения",
            Self::Queued => "В очереди",
            Self::Sent => "Отправлено",
            Self::Delivered => "Доставлено",
        }
    }
}
/// Local-only copy, encrypted under a separate history key.
#[derive(Clone, Serialize, Deserialize)]
pub struct Message {
    /// Other participant's signing key identifier.
    pub peer: Id,
    /// True when composed on this device.
    pub outgoing: bool,
    /// Local insertion time in milliseconds since Unix epoch.
    pub timestamp: u64,
    /// Authenticated message body.
    pub text: String,
    /// Stored as an optional suffix for compatibility with v1 history.
    #[serde(skip)]
    pub delivery: Delivery,
}
impl Message {
    fn from_history(bytes: &[u8]) -> Result<Self> {
        let (mut message, suffix) = db(postcard::take_from_bytes::<Self>(bytes))?;
        message.delivery = if suffix.is_empty() {
            Delivery::Unknown
        } else {
            decode(suffix)?
        };
        Ok(message)
    }
    /// Timestamp the local copy, independent of the sender's clock.
    pub fn new(peer: Id, outgoing: bool, text: String) -> Result<Self> {
        let timestamp = db(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH))?
            .as_millis() as u64;
        Ok(Self {
            peer,
            outgoing,
            text,
            timestamp,
            delivery: Delivery::Queued,
        })
    }
}
/// Session-local versions. No persistent journal or migration is needed.
#[derive(Default)]
struct Versions {
    sequence: u64,
    live: Option<BTreeMap<Id, u64>>,
}
/// A single transaction snapshot. Missing keys in versions are deletions.
pub struct HistoryDelta {
    pub versions: BTreeMap<Id, u64>,
    pub changed: Vec<(Id, Message, Vec<u8>)>,
}
/// Shared unlocked handle. redb serializes commits and provides snapshot reads.
#[derive(Clone)]
pub struct Vault {
    db: Arc<Database>,
    versions: Arc<Mutex<Versions>>,
    key: SharedSecret,
}
impl Vault {
    /// Reserve a sequence number per conversation under the redb writer lock.
    /// Failed sends can leave gaps. Readers never wait for missing numbers.
    pub async fn next_post_number(&self, peer: Id) -> Result<u64> {
        self.write(move |tx, key| {
            let label = derive(&key[..], &[b"post-order/v1".as_slice(), &peer].concat())?;
            let mut meta = db(tx.open_table(META))?;
            let previous: u64 = match db(meta.get(&label[..]))? {
                Some(row) => decode(&open(key, &label[..], row.value())?)?,
                None => 0,
            };
            let next = previous.checked_add(1).ok_or(Error::Limit)?;
            let value = seal(key, &label[..], &encode(&next)?)?;
            db(meta.insert(&label[..], value.as_slice()))?;
            Ok(next)
        })
        .await
    }
    /// Persist the last authenticated outbound route, encrypted in the profile.
    pub async fn set_route(&self, id: Id, route: String) -> Result<()> {
        self.write(move |tx, key| {
            let idx = derive(&key[..], &[b"route".as_slice(), &id].concat())?;
            let mut t = db(tx.open_table(META))?;
            let val = seal(key, &idx[..], route.as_bytes())?;
            db(t.insert(&idx[..], val.as_slice()))?;
            Ok(())
        })
        .await
    }
    /// Return an outbound route only for an existing contact.
    pub async fn route(&self, id: Id) -> Result<Option<String>> {
        let this = self.clone();
        blocking(move || {
            let idx = derive(&this.key[..], &[b"route".as_slice(), &id].concat())?;
            let tx = db(this.db.begin_read())?;
            let t = db(tx.open_table(META))?;
            db(t.get(&idx[..]))?
                .map(|val| db(String::from_utf8(open(&this.key, &idx[..], val.value())?)))
                .transpose()
        })
        .await
    }

    /// Pass the session key to Android Keystore for opt-in device-bound recovery.
    pub fn session_key(&self) -> &[u8] {
        &self.key[..]
    }
    /// Restore only an existing vault with a key unwrapped by the device.
    pub async fn resume(path: PathBuf, key: SharedSecret) -> Result<Self> {
        blocking(move || {
            let database = db(Database::open(path))?;
            {
                let read = db(database.begin_read())?;
                let meta = db(read.open_table(META))?;
                let auth = db(meta.get(b"auth".as_slice()))?.ok_or(Error::Storage)?;
                open(&key, b"auth", auth.value().get(16..).ok_or(Error::Storage)?)?;
            }
            Ok(Self {
                db: Arc::new(database),
                versions: Default::default(),
                key,
            })
        })
        .await
    }
    /// Verify the password again while background sync owns the open database.
    pub async fn verify_password(&self, password: Zeroizing<String>) -> Result<()> {
        let this = self.clone();
        blocking(move || {
            let tx = db(this.db.begin_read())?;
            let meta = db(tx.open_table(META))?;
            let header = db(meta.get(b"auth".as_slice()))?.ok_or(Error::Storage)?;
            let salt = header.value().get(..16).ok_or(Error::Storage)?;
            let mut master = SharedSecret::default();
            db(argon2::Argon2::default().hash_password_into(
                password.as_bytes(),
                salt,
                &mut master[..],
            ))?;
            let candidate = derive(&master[..], b"redb/v1")?;
            if !crypto::equal(&candidate[..], &this.key[..]) {
                return Err(Error::Invalid);
            }
            Ok(())
        })
        .await
    }
    /// Open a redb file or initialize a new one. Reject other formats.
    pub async fn unlock(path: PathBuf, password: Zeroizing<String>) -> Result<Self> {
        blocking(move || {
            // Older profiles accepted a minimum of 12 UTF-8 bytes.
            if password.len() < 12 || (!path.exists() && password.chars().count() < 12) {
                return Err(Error::Invalid);
            }
            let database = if path == std::path::Path::new(":memory:") {
                db(Database::builder().create_with_backend(redb::backends::InMemoryBackend::new()))?
            } else {
                db(Database::create(path))?
            };
            let tx = db(database.begin_write())?;
            let key;
            {
                let mut meta = db(tx.open_table(META))?;
                let header = db(meta.get(b"auth".as_slice()))?.map(|v| v.value().to_vec());
                let salt = match &header {
                    Some(h) => h
                        .get(..16)
                        .ok_or(Error::Storage)?
                        .try_into()
                        .map_err(|_| Error::Storage)?,
                    None if password.chars().count() < 12 => return Err(Error::Invalid),
                    None => crypto::random::<16>()?,
                };
                let mut master = SharedSecret::default();
                db(argon2::Argon2::default().hash_password_into(
                    password.as_bytes(),
                    &salt,
                    &mut master[..],
                ))?;
                key = derive(&master[..], b"redb/v1")?;
                if let Some(h) = header {
                    open(&key, b"auth", &h[16..])?;
                } else {
                    if !db(meta.is_empty())? {
                        return Err(Error::Storage);
                    }
                    let mut data = salt.to_vec();
                    data.extend(seal(&key, b"auth", &[])?);
                    db(meta.insert(b"auth".as_slice(), data.as_slice()))?;
                }
            }
            for schema in [CONTACTS, CHUNKS, HISTORY] {
                db(tx.open_table(schema))?;
            }
            db(tx.commit())?;
            Ok(Self {
                db: Arc::new(database),
                versions: Default::default(),
                key,
            })
        })
        .await
    }
    async fn write<T: Send + 'static>(
        &self,
        f: impl FnOnce(&WriteTransaction, &SharedSecret) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.write_rows(move |tx, key, _| f(tx, key)).await
    }
    async fn write_rows<T: Send + 'static>(
        &self,
        f: impl FnOnce(&WriteTransaction, &SharedSecret, &mut Vec<(Id, bool)>) -> Result<T>
        + Send
        + 'static,
    ) -> Result<T> {
        let this = self.clone();
        blocking(move || {
            let tx = db(this.db.begin_write())?;
            let mut changes = Vec::new();
            let result = f(&tx, &this.key, &mut changes)?;
            // Publish only committed keys, under the same lock as snapshot acquisition.
            let mut state = db(this.versions.lock())?;
            db(tx.commit())?;
            if !changes.is_empty() {
                state.sequence += 1;
                let seq = state.sequence;
                if let Some(live) = &mut state.live {
                    for (id, present) in changes {
                        if present {
                            live.insert(id, seq);
                        } else {
                            live.remove(&id);
                        }
                    }
                }
            }
            Ok(result)
        })
        .await
    }
    /// Read each row once per revision. The caller must discard its cursor on lock.
    pub async fn history_delta(&self, known: BTreeMap<Id, u64>) -> Result<HistoryDelta> {
        let this = self.clone();
        blocking(move || {
            let mut state = db(this.versions.lock())?;
            let tx = db(this.db.begin_read())?;
            let table = db(tx.open_table(HISTORY))?;
            if state.live.is_none() {
                let mut live = BTreeMap::new();
                for entry in db(table.iter())? {
                    let (key, _) = db(entry)?;
                    live.insert(db(key.value().try_into())?, state.sequence);
                }
                state.live = Some(live);
            }
            let versions = state.live.clone().ok_or(Error::Storage)?;
            drop(state);
            let mut changed = Vec::new();
            let chunks = db(tx.open_table(CHUNKS))?;
            let hk = derive(&this.key[..], b"history")?;
            let ck = derive(&this.key[..], b"chunks")?;
            for (&id, rev) in &versions {
                if known.get(&id) == Some(rev) {
                    continue;
                }
                let row = db(table.get(&id[..]))?.ok_or(Error::Storage)?;
                let bytes = Zeroizing::new(open(&hk, &id, row.value())?);
                let chunk = db(chunks.get(&id[..]))?.ok_or(Error::Storage)?;
                let raw = open(&ck, &id, chunk.value())?;
                if !crypto::equal(&id, &derive(&this.key[..], &crypto::hash(&raw))?[..]) {
                    return Err(Error::Storage);
                }
                changed.push((id, Message::from_history(&bytes)?, raw));
            }
            Ok(HistoryDelta { versions, changed })
        })
        .await
    }
    /// Restore the same identity across restarts or create it once.
    pub async fn identity(&self, init: Option<(String, [u8; 6])>) -> Result<Identity> {
        self.write(move |tx, key| {
            let mut table = db(tx.open_table(META))?;
            let label = b"identity".as_slice();
            let value = db(table.get(label))?.map(|r| r.value().to_vec());
            let (mut seed, name, addr): ([u8; 32], String, [u8; 6]) = if let Some(v) = value {
                decode(&Zeroizing::new(open(key, label, &v)?))?
            } else {
                let (name, addr) = init.ok_or(Error::Invalid)?;
                let data = (crypto::random::<32>()?, name, addr);
                let value = seal(key, label, &encode(&data)?)?;
                db(table.insert(label, value.as_slice()))?;
                data
            };
            Identity::restore(std::mem::take(&mut seed).into(), name, addr)
        })
        .await
    }
    async fn rows<T: Send + 'static>(
        &self,
        schema: Schema,
        domain: &'static [u8],
        parse: impl Fn(&[u8]) -> Result<T> + Send + 'static,
    ) -> Result<Vec<T>> {
        let this = self.clone();
        blocking(move || {
            let key = derive(&this.key[..], domain)?;
            let tx = db(this.db.begin_read())?;
            let table = db(tx.open_table(schema))?;
            let mut rows = vec![];
            for row in db(table.iter())? {
                let (k, v) = db(row)?;
                let bytes = Zeroizing::new(open(&key, k.value(), v.value())?);
                if domain == b"chunks"
                    && !crypto::equal(
                        k.value(),
                        &derive(&this.key[..], &crypto::hash(&bytes))?[..],
                    )
                {
                    return Err(Error::Storage);
                }
                rows.push(parse(&bytes)?);
            }
            Ok(rows)
        })
        .await
    }
    /// Atomically insert a unique envelope and, only for a participant, its local copy.
    pub async fn store(&self, bytes: Vec<u8>, message: Option<Message>) -> Result<bool> {
        self.store_with_receipt(bytes, message, None).await
    }
    /// Commit an incoming letter and its encrypted receipt together.
    pub async fn store_with_receipt(
        &self,
        bytes: Vec<u8>,
        message: Option<Message>,
        receipt: Option<Vec<u8>>,
    ) -> Result<bool> {
        if bytes.len() > 15000 || receipt.as_ref().is_some_and(|r| r.len() > 15000) {
            return Err(Error::Limit);
        }
        self.write_rows(move |tx, key, changes| {
            let id = derive(&key[..], &crypto::hash(&bytes))?;
            let mut chunks = db(tx.open_table(CHUNKS))?;
            if db(chunks.get(&id[..]))?.is_some() {
                return Ok(false);
            }
            if db(chunks.len())? + u64::from(receipt.is_some()) >= MAX_CHUNKS as u64 {
                return Err(Error::Limit);
            }
            let value = seal(&derive(&key[..], b"chunks")?, &id[..], &bytes)?;
            db(chunks.insert(&id[..], value.as_slice()))?;
            if let Some(raw) = receipt {
                let idx = derive(&key[..], &crypto::hash(&raw))?;
                let value = seal(&derive(&key[..], b"chunks")?, &idx[..], &raw)?;
                db(chunks.insert(&idx[..], value.as_slice()))?;
            }
            if let Some(m) = message {
                let mut history = db(tx.open_table(HISTORY))?;
                let value = seal(
                    &derive(&key[..], b"history")?,
                    &id[..],
                    &encode(&(&m, m.delivery))?,
                )?;
                changes.push((*id, true));
                db(history.insert(&id[..], value.as_slice()))?;
            }
            Ok(true)
        })
        .await
    }
    /// Queue every part for every recipient or roll back the whole send.
    pub async fn enqueue(&self, batch: Vec<(Vec<u8>, Message)>) -> Result<()> {
        self.write_rows(move |tx, key, changes| {
            let mut chunks = db(tx.open_table(CHUNKS))?;
            let mut history = db(tx.open_table(HISTORY))?;
            if db(chunks.len())? + batch.len() as u64 > MAX_CHUNKS as u64 {
                return Err(Error::Limit);
            }
            let ck = derive(&key[..], b"chunks")?;
            let hk = derive(&key[..], b"history")?;
            for (raw, m) in batch {
                if raw.len() > 8000 || !m.outgoing {
                    return Err(Error::Invalid);
                }
                let idx = derive(&key[..], &crypto::hash(&raw))?;
                let data = seal(&ck, &idx[..], &raw)?;
                let row = seal(&hk, &idx[..], &encode(&(&m, m.delivery))?)?;
                db(chunks.insert(&idx[..], data.as_slice()))?;
                changes.push((*idx, true));
                db(history.insert(&idx[..], row.as_slice()))?;
            }
            Ok(())
        })
        .await
    }
    /// Read verified ciphertext inventory.
    pub async fn chunks(&self) -> Result<Vec<Vec<u8>>> {
        self.rows(CHUNKS, b"chunks", |b| Ok(b.to_vec())).await
    }
    /// Local conversation timeline in insertion order, oldest first.
    pub async fn history(&self) -> Result<Vec<Message>> {
        let mut rows: Vec<Message> = self
            .rows(HISTORY, b"history", Message::from_history)
            .await?;
        rows.sort_by_key(|m| m.timestamp);
        Ok(rows)
    }
    /// A receipt can advance only the sender's own row for that exact recipient.
    pub async fn advance(&self, ids: Vec<Id>, signer: Option<Id>) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        self.write_rows(move |tx, key, changes| {
            let history_key = derive(&key[..], b"history")?;
            let mut table = db(tx.open_table(HISTORY))?;
            let next = if signer.is_some() {
                Delivery::Delivered
            } else {
                Delivery::Sent
            };
            for digest in ids {
                let idx = derive(&key[..], &digest)?;
                let Some(row) = db(table.get(&idx[..]))? else {
                    continue;
                };
                let bytes = Zeroizing::new(open(&history_key, &idx[..], row.value())?);
                drop(row);
                let m = Message::from_history(&bytes)?;
                if !m.outgoing || m.delivery >= next || signer.is_some_and(|id| id != m.peer) {
                    continue;
                }
                let value = seal(&history_key, &idx[..], &encode(&(m, next))?)?;
                changes.push((*idx, true));
                db(table.insert(&idx[..], value.as_slice()))?;
            }
            Ok(())
        })
        .await
    }
    /// Remove expired ciphertext and associated local copy together.
    pub async fn discard(&self, digest: Id) -> Result<()> {
        self.write_rows(move |tx, k, changes| {
            let id = derive(&k[..], &digest)?;
            changes.push((*id, false));
            for schema in [CHUNKS, HISTORY] {
                let mut t = db(tx.open_table(schema))?;
                db(t.remove(&id[..]))?;
            }
            Ok(())
        })
        .await
    }
}
#[async_trait]
impl ContactStore for Vault {
    async fn add(&self, card: Card, confirmed: Id) -> Result<()> {
        if !crypto::equal(&card.digest()?, &confirmed) {
            return Err(Error::Invalid);
        }
        self.write(move |tx, k| {
            let mut t = db(tx.open_table(CONTACTS))?;
            if db(t.len())? >= 256 {
                return Err(Error::Limit);
            }
            let key = derive(&k[..], b"contacts")?;
            let id = derive(&key[..], &card.id())?;
            if db(t.get(&id[..]))?.is_some() {
                return Err(Error::Invalid);
            }
            for row in db(t.iter())? {
                let (idx, value) = db(row)?;
                let other: Card = decode(&open(&key, idx.value(), value.value())?)?;
                if other.address() == card.address() {
                    return Err(Error::Invalid);
                }
            }
            let value = seal(&key, &id[..], &encode(&card)?)?;
            db(t.insert(&id[..], value.as_slice()))?;
            Ok(())
        })
        .await
    }
    async fn remove(&self, id: Id) -> Result<()> {
        self.write(move |tx, k| {
            let key = derive(&k[..], b"contacts")?;
            let idx = derive(&key[..], &id)?;
            let mut t = db(tx.open_table(CONTACTS))?;
            db(t.remove(&idx[..]))?;
            let route = derive(&k[..], &[b"route".as_slice(), &id].concat())?;
            db(db(tx.open_table(META))?.remove(&route[..]))?;
            let profile = profile::contact_key(k, id)?;
            db(db(tx.open_table(META))?.remove(&profile[..]))?;
            Ok(())
        })
        .await
    }
    async fn find(&self, id: Id) -> Result<Option<Card>> {
        let this = self.clone();
        blocking(move || {
            let key = derive(&this.key[..], b"contacts")?;
            let idx = derive(&key[..], &id)?;
            let tx = db(this.db.begin_read())?;
            let t = db(tx.open_table(CONTACTS))?;
            db(t.get(&idx[..]))?
                .map(|v| decode(&open(&key, &idx[..], v.value())?))
                .transpose()
        })
        .await
    }
    async fn contacts(&self) -> Result<Vec<Card>> {
        self.rows(CONTACTS, b"contacts", decode).await
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn password_length_counts_characters() {
        let open = |pw| Vault::unlock(":memory:".into(), Zeroizing::new(pw));
        assert!(open("я".repeat(11)).await.is_err());
        assert!(open("я".repeat(12)).await.is_ok());
    }
    #[tokio::test]
    async fn incremental_snapshots() -> Result<()> {
        let path = std::env::temp_dir().join(format!(
            "delta-{}.redb",
            u64::from_le_bytes(crypto::random()?)
        ));
        let v = Vault::unlock(path.clone(), Zeroizing::new("test-password".into())).await?;
        let msg = || Message::new([2; 32], true, "same".into());
        v.store(vec![1], Some(msg()?)).await?;
        let first = v.history_delta(Default::default()).await?;
        assert_eq!(first.changed.len(), 1);
        assert!(
            v.history_delta(first.versions.clone())
                .await?
                .changed
                .is_empty()
        );
        assert!(
            v.enqueue(vec![(vec![3], msg()?), (vec![0; 8001], msg()?)])
                .await
                .is_err()
        );
        assert!(
            v.history_delta(first.versions.clone())
                .await?
                .changed
                .is_empty()
        );
        v.clone().store(vec![2], Some(msg()?)).await?;
        let next = v.history_delta(first.versions).await?;
        assert_eq!(next.changed.len(), 1);
        let id = crypto::hash(&[1]);
        v.advance(vec![id], None).await?;
        let sent = v.history_delta(next.versions).await?;
        assert_eq!(sent.changed.len(), 1);
        assert!(sent.changed[0].1.delivery == Delivery::Sent);
        v.discard(id).await?;
        let removed = v.history_delta(sent.versions).await?;
        assert!(removed.changed.is_empty());
        assert_eq!(removed.versions.len(), 1);
        drop(v);
        std::fs::remove_file(path)?;
        Ok(())
    }
    #[tokio::test]
    async fn persistence() -> Result<()> {
        let p =
            std::env::temp_dir().join(format!("pq-{:x}.db", u64::from_le_bytes(crypto::random()?)));
        let pass = || Zeroizing::new("test-password".to_string());
        let v = Vault::unlock(p.clone(), pass()).await?;
        let a = v.identity(Some(("PrivateName".into(), [1; 6]))).await?;
        assert!(v.add(a.card().clone(), a.card().id()).await.is_err());
        v.add(a.card().clone(), a.card().digest()?).await?;
        assert_eq!(v.next_post_number([1; 32]).await?, 1);
        assert_eq!(v.next_post_number([2; 32]).await?, 1);
        let mut profile = v.profile().await?;
        profile.update("PrivateName".into(), None)?;
        v.save_profile(profile).await?;
        drop(v);
        assert!(!std::fs::read(&p)?.windows(11).any(|s| s == b"PrivateName"));
        assert!(
            Vault::unlock(p.clone(), Zeroizing::new("wrong-password".into()))
                .await
                .is_err()
        );
        let v = Vault::unlock(p.clone(), pass()).await?;
        assert_eq!(v.profile().await?.bio(), "PrivateName");
        assert_eq!(v.next_post_number([1; 32]).await?, 2);
        assert!(v.identity(None).await?.card() == a.card());
        assert!(v.find(a.card().id()).await?.is_some());
        v.remove(a.card().id()).await?;
        assert!(v.contacts().await?.is_empty());
        drop(v);
        std::fs::remove_file(p)?;
        Ok(())
    }
}
