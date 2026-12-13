//! Signed, per-recipient group posts and chunked attachments.
use super::*;
use base64ct::{Base64, Encoding};
use std::sync::Arc;
use storage::Delivery;
const PREFIX: &str = "\0SafeTie/v2/";
const PART: usize = 2400;
/// Bound local memory and the number of relayed envelopes.
pub const MAX_FILE: usize = 128 * 1024;

#[derive(Clone, Serialize, Deserialize)]
/// Immutable group definition. Membership changes produce a different group.
pub struct Room {
    salt: Id,
    /// Name chosen by the creator.
    pub name: String,
    /// Sorted signing-key identifiers, including the local user.
    pub members: Vec<Id>,
}
impl Room {
    /// Identifier binds the name and entire roster.
    pub fn id(&self) -> Result<Id> {
        Ok(hash(&encode(&(b"room/v1", self))?))
    }
    fn valid(&self, me: Id, author: Id) -> bool {
        (3..=6).contains(&self.members.len())
            && self.members.windows(2).all(|p| p[0] < p[1])
            && self.members.contains(&me)
            && self.members.contains(&author)
            && !self.name.trim().is_empty()
            && self.name.len() <= 80
            && !self.name.chars().any(char::is_control)
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct Descriptor {
    room: Option<Room>,
    nonce: Id,
    file: Option<String>,
    size: usize,
    digest: Id,
}
#[derive(Serialize, Deserialize)]
struct Part {
    meta: Descriptor,
    index: usize,
    bytes: Vec<u8>,
}
/// One logical chat item, with a file only after full hash verification.
#[derive(Clone)]
pub struct Item {
    /// Digest of the rendered content, independent of the local author label.
    pub revision: Id,
    /// Contact or group ID.
    pub peer: Id,
    /// Authenticated sender.
    pub author: Id,
    /// Display text or file summary.
    pub text: String,
    /// Local time of first part.
    pub timestamp: u64,
    /// Sent from this device.
    pub outgoing: bool,
    /// Least advanced state across all parts and recipients.
    pub delivery: Delivery,
    /// Suggested file name and verified content.
    pub file: Option<(String, Vec<u8>)>,
}
/// Conversation list and merged history.
#[derive(Default)]
pub struct Timeline {
    /// Groups visible during history retention.
    pub rooms: BTreeMap<Id, Room>,
    /// All messages ordered by local time.
    pub items: Vec<Arc<Item>>,
}
struct Assembly {
    meta: Descriptor,
    item: Item,
    parts: BTreeMap<usize, Vec<u8>>,
    copies: BTreeSet<(Id, usize)>,
}
fn valid_file(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 160
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}
fn valid_part(me: Id, author: Id, peer: Id, encoded: &str) -> Option<Part> {
    let part = decode::<Part>(&Base64::decode_vec(encoded).ok()?).ok()?;
    let Part { meta, index, bytes } = &part;
    if meta.size > MAX_FILE
        || (meta.file.is_none() && meta.size > 4096)
        || meta.file.as_deref().is_some_and(|n| !valid_file(n))
        || *index >= meta.size.div_ceil(PART).max(1)
        || bytes.len() != (meta.size - index * PART).min(PART)
        || meta
            .room
            .as_ref()
            .is_some_and(|r| !r.valid(me, author) || !r.members.contains(&peer))
    {
        return None;
    }
    Some(part)
}
/// Route by the authenticated author or the same validated room as the timeline.
/// The Bluetooth peer may only be forwarding this envelope.
pub(super) fn incoming_chat(me: Id, author: Id, text: &str) -> Option<Id> {
    let Some(encoded) = text.strip_prefix(PREFIX) else {
        return Some(author);
    };
    match valid_part(me, author, author, encoded)?.meta.room {
        Some(room) => room.id().ok(),
        None => Some(author),
    }
}
fn merge(me: Id, history: Vec<Message>) -> Result<Timeline> {
    let mut result = Timeline::default();
    let mut collected = BTreeMap::new();
    for m in history {
        let author = if m.outgoing { me } else { m.peer };
        let mut item = Item {
            revision: [0; 32],
            peer: m.peer,
            author,
            text: String::new(),
            timestamp: m.timestamp,
            outgoing: m.outgoing,
            delivery: m.delivery,
            file: None,
        };
        let Some(encoded) = m.text.strip_prefix(PREFIX) else {
            item.text = m.text;
            result.items.push(Arc::new(item));
            continue;
        };
        let Some(Part { meta, index, bytes }) = valid_part(me, author, m.peer, encoded) else {
            continue;
        };
        if let Some(room) = &meta.room {
            item.peer = room.id()?;
            result.rooms.insert(item.peer, room.clone());
        }
        let key = (item.peer, author, hash(&encode(&meta)?));
        let group = collected.entry(key).or_insert_with(|| Assembly {
            meta,
            item,
            parts: BTreeMap::new(),
            copies: BTreeSet::new(),
        });
        group.parts.insert(index, bytes);
        group.copies.insert((m.peer, index));
        group.item.delivery = group.item.delivery.min(m.delivery);
    }
    for Assembly {
        meta,
        mut item,
        parts,
        copies,
    } in collected.into_values()
    {
        let n = meta.size.div_ceil(PART).max(1);
        let recipients = meta.room.as_ref().map_or(1, |r| r.members.len() - 1);
        if item.outgoing && copies.len() != n * recipients {
            item.delivery = Delivery::Unknown;
        }
        if parts.len() != n {
            item.text = format!("Получение · {} из {} частей", parts.len(), n);
        } else {
            let bytes: Vec<u8> = parts.into_values().flatten().collect();
            if hash(&bytes) != meta.digest {
                continue;
            }
            if let Some(name) = meta.file {
                item.text = format!("Файл · {} · {} Б", name, bytes.len());
                item.file = Some((name, bytes));
            } else if let Ok(text) = String::from_utf8(bytes) {
                item.text = text;
            } else {
                continue;
            }
        }
        result.items.push(Arc::new(item));
    }
    for item in &mut result.items {
        let item = Arc::make_mut(item);
        let file = item.file.as_ref().map(|(name, data)| (name, hash(data)));
        item.revision = hash(&encode(&(
            item.peer,
            item.author,
            item.outgoing,
            item.timestamp,
            item.delivery,
            &item.text,
            file,
        ))?);
    }
    result.items.sort_by_key(|m| m.timestamp);
    Ok(result)
}
// A plain post has its own storage key. Multipart posts share a descriptor
// across recipients. Keep the authenticated author in the grouping key.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Plain(Id),
    Parts(Id, Id, Id),
}
fn group(me: Id, id: Id, m: &Message) -> Result<Group> {
    if let Some(text) = m.text.strip_prefix(PREFIX)
        && let Ok(bytes) = Base64::decode_vec(text)
        && let Ok(part) = decode::<Part>(&bytes)
    {
        let author = if m.outgoing { me } else { m.peer };
        let peer = match &part.meta.room {
            Some(r) => r.id()?,
            None => m.peer,
        };
        return Ok(Group::Parts(peer, author, hash(&encode(&part.meta)?)));
    }
    Ok(Group::Plain(id))
}
struct CachedRow {
    message: Message,
    group: Group,
    expires: u64,
    digest: Id,
}
#[derive(Default)]
pub(super) struct Cache {
    versions: BTreeMap<Id, u64>,
    rows: BTreeMap<Id, CachedRow>,
    rendered: BTreeMap<Group, Timeline>,
}
impl Cache {
    fn apply(&mut self, me: Id, delta: storage::HistoryDelta) -> Result<()> {
        let mut dirty = BTreeSet::new();
        let mut updates = BTreeMap::new();
        for (id, message, raw) in delta.changed {
            let group = group(me, id, &message)?;
            dirty.insert(group);
            updates.insert(
                id,
                CachedRow {
                    message,
                    group,
                    expires: inspect(&raw)?.header.expires,
                    digest: hash(&raw),
                },
            );
        }
        let mut batches = BTreeMap::<Group, Vec<Message>>::new();
        for (&id, row) in &self.rows {
            if !delta.versions.contains_key(&id) || updates.contains_key(&id) {
                dirty.insert(row.group);
            }
        }
        for (&id, row) in &self.rows {
            if dirty.contains(&row.group)
                && delta.versions.contains_key(&id)
                && !updates.contains_key(&id)
            {
                batches
                    .entry(row.group)
                    .or_default()
                    .push(row.message.clone());
            }
        }
        for row in updates.values() {
            batches
                .entry(row.group)
                .or_default()
                .push(row.message.clone());
        }
        // Commit the cursor only after every affected assembly succeeds.
        let mut rendered = BTreeMap::new();
        for (group, mut messages) in batches {
            messages.sort_by_key(|m| m.timestamp);
            rendered.insert(group, merge(me, messages)?);
        }
        self.rows.retain(|id, _| delta.versions.contains_key(id));
        self.rows.append(&mut updates);
        self.rendered.retain(|k, _| !dirty.contains(k));
        self.rendered.append(&mut rendered);
        self.versions = delta.versions;
        Ok(())
    }
    fn snapshot(&self) -> Timeline {
        let mut result = Timeline::default();
        for batch in self.rendered.values() {
            result.rooms.extend(batch.rooms.clone());
            result.items.extend(batch.items.iter().cloned());
        }
        result.items.sort_by_key(|m| m.timestamp);
        result
    }
}
impl Node {
    /// Load the initial snapshot once. Subsequent reads fetch committed changes only.
    pub async fn timeline(&self) -> Result<Timeline> {
        Ok(self.current_cache().await?.snapshot())
    }
    /// Return raw rows from the same cursor used for the rendered timeline.
    pub async fn history(&self) -> Result<Vec<Message>> {
        let cache = self.current_cache().await?;
        let mut rows: Vec<_> = cache.rows.values().map(|r| r.message.clone()).collect();
        rows.sort_by_key(|m| m.timestamp);
        Ok(rows)
    }
    async fn current_cache(&self) -> Result<tokio::sync::OwnedMutexGuard<Cache>> {
        let mut cache = self.cache.clone().lock_owned().await;
        let me = self.me.card().id();
        loop {
            let delta = self.vault.history_delta(cache.versions.clone()).await?;
            if !delta.changed.is_empty() || delta.versions.len() != cache.versions.len() {
                cache = blocking(move || {
                    cache.apply(me, delta)?;
                    Ok(cache)
                })
                .await?;
            }
            let time = now()?;
            let expired: Vec<_> = cache
                .rows
                .values()
                .filter(|row| row.expires <= time)
                .map(|row| row.digest)
                .collect();
            if expired.is_empty() {
                return Ok(cache);
            }
            for digest in expired {
                self.vault.discard(digest).await?;
            }
        }
    }
    /// Create a chat with two to five existing contacts and announce it.
    pub async fn create_room(&self, name: String, mut members: Vec<Id>) -> Result<Id> {
        let me = self.me.card().id();
        members.push(me);
        members.sort();
        let room = Room {
            salt: crypto::random()?,
            name,
            members,
        };
        if !room.valid(me, me) {
            return Err(Error::Invalid);
        }
        let id = room.id()?;
        self.distribute(id, Some(room), None, "Чат создан".as_bytes().to_vec())
            .await?;
        Ok(id)
    }
    /// Send text or a file to an existing conversation.
    pub async fn post(&self, target: Id, file: Option<String>, bytes: Vec<u8>) -> Result<()> {
        if file.is_none() && self.vault.find(target).await?.is_some() {
            let text = String::from_utf8(bytes).map_err(|_| Error::Invalid)?;
            if text.starts_with(PREFIX) {
                return Err(Error::Invalid);
            }
            self.send(target, text).await?;
            return Ok(());
        }
        let room = self.timeline().await?.rooms.remove(&target);
        self.distribute(target, room, file, bytes).await
    }
    async fn distribute(
        &self,
        target: Id,
        room: Option<Room>,
        file: Option<String>,
        bytes: Vec<u8>,
    ) -> Result<()> {
        if bytes.len() > MAX_FILE
            || file.as_deref().is_some_and(|n| !valid_file(n))
            || (file.is_none()
                && (bytes.is_empty() || bytes.len() > 4096 || std::str::from_utf8(&bytes).is_err()))
        {
            return Err(Error::Limit);
        }
        let me = self.me.clone();
        let mut peers = vec![];
        for id in room
            .as_ref()
            .map_or(std::slice::from_ref(&target), |r| r.members.as_slice())
        {
            if *id != me.card().id() {
                peers.push(self.vault.find(*id).await?.ok_or(Error::Invalid)?);
            }
        }
        if peers.is_empty() {
            return Err(Error::Invalid);
        }
        self.inventory().await?;
        let batch = blocking(move || {
            let meta = Descriptor {
                room,
                file,
                nonce: crypto::random()?,
                size: bytes.len(),
                digest: hash(&bytes),
            };
            let mut rows = vec![];
            for index in 0..bytes.len().div_ceil(PART).max(1) {
                let part = Part {
                    meta: meta.clone(),
                    index,
                    bytes: bytes[index * PART..((index + 1) * PART).min(bytes.len())].to_vec(),
                };
                let text = format!("{PREFIX}{}", Base64::encode_string(&encode(&part)?));
                for peer in &peers {
                    rows.push((
                        pack(&me, peer, text.clone())?,
                        Message::new(peer.id(), true, text.clone())?,
                    ));
                }
            }
            Ok(rows)
        })
        .await?;
        self.vault.enqueue(batch).await
    }
}
