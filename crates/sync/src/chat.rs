//! Signed, per-recipient group posts and chunked attachments.
use super::*;
use base64ct::{Base64, Encoding};
use std::sync::Arc;
use storage::Delivery;
const PREFIX: &str = "\0SafeTie/v2/";
const PART: usize = 2400;
/// Bound local memory and the number of relayed envelopes.
pub const MAX_FILE: usize = 1024 * 1024;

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
            && self.name.chars().count() <= 80
            && !self.name.chars().any(char::is_control)
    }
}
#[test]
fn room_name_counts_characters() {
    let mut room = Room {
        salt: [0; 32],
        name: "Я🙂".repeat(40),
        members: vec![[1; 32], [2; 32], [3; 32]],
    };
    assert!(room.valid([1; 32], [2; 32]));
    room.name.push('я');
    assert!(!room.valid([1; 32], [2; 32]));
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
    /// Stable across recipients, retries and delivery status changes.
    pub post_id: Option<Id>,
    /// Counts in REACTIONS order.
    pub counts: [u8; 5],
    /// Local selections in the low five bits.
    pub mine: u8,
    number: Option<u64>,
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
    /// Logical posts in display order.
    pub items: Vec<Arc<Item>>,
}
// The descriptor ID is inside the signed, encrypted letter. It is not a
// cipher nonce. Keep 128 random bits and the existing 32-byte wire layout.
const ORDER_TAG: &[u8; 8] = b"STorder1";
impl Descriptor {
    fn number(&self) -> Option<u64> {
        if self.nonce.starts_with(ORDER_TAG) {
            Some(u64::from_be_bytes(self.nonce[8..16].try_into().ok()?))
        } else {
            None
        }
    }
}
impl Timeline {
    // Preserve the local interleaving of authors. Only permute numbered slots
    // of the same author in the same conversation, including delayed relays.
    pub(super) fn order_posts(&mut self) {
        self.items.sort_by_key(|item| item.timestamp);
        let mut slots = BTreeMap::<(Id, Id), Vec<usize>>::new();
        for (index, item) in self.items.iter().enumerate() {
            if item.number.is_some() {
                slots
                    .entry((item.peer, item.author))
                    .or_default()
                    .push(index);
            }
        }
        for indices in slots.values() {
            let mut posts: Vec<_> = indices.iter().map(|&i| self.items[i].clone()).collect();
            posts.sort_by_key(|item| item.number);
            for (&index, post) in indices.iter().zip(posts) {
                self.items[index] = post;
            }
        }
    }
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
/// Bit positions are part of the wire format.
pub const REACTIONS: [&str; 5] = ["🔥", "❤️", "😱", "🤯", "💔"];
// Invalid base64 in the v2 namespace keeps control rows hidden on older clients.
const VOTE: &str = "\0SafeTie/v2/!reaction1/";
#[derive(Serialize, Deserialize)]
struct Vote {
    room: Option<Id>,
    post: Id,
    sequence: u64,
    mask: u8,
}
impl Vote {
    fn parse(text: &str) -> Option<Self> {
        let raw = Base64::decode_vec(text.strip_prefix(VOTE)?).ok()?;
        let vote = decode::<Self>(&raw).ok()?;
        (vote.sequence > 0 && vote.mask < 32 && vote.mask.count_ones() <= 2).then_some(vote)
    }
}
fn post_id(author: Id, meta: &Descriptor) -> Result<Id> {
    Ok(hash(&encode(&(b"post/v1", author, meta))?))
}
pub(super) fn merge(me: Id, history: Vec<Message>) -> Result<Timeline> {
    let mut result = Timeline::default();
    let mut collected = BTreeMap::new();
    let mut votes = BTreeMap::new();
    for m in history {
        let author = if m.outgoing { me } else { m.peer };
        if let Some(v) = Vote::parse(&m.text) {
            // The voter is always derived from the authenticated letter.
            let key = (v.room.unwrap_or(m.peer), v.post, author, v.room.is_some());
            let state = votes.entry(key).or_insert((0, 0));
            *state = (*state).max((v.sequence, v.mask));
            continue;
        }
        let mut item = Item {
            post_id: None,
            counts: [0; 5],
            mine: 0,
            number: None,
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
        item.post_id = Some(post_id(author, &meta)?);
        item.number = meta.number();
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
        let post = item.post_id.ok_or(Error::Invalid)?;
        let direct = [me, item.peer];
        let voters = meta
            .room
            .as_ref()
            .map_or(direct.as_slice(), |r| r.members.as_slice());
        for &voter in voters {
            if let Some(&(_, mask)) = votes.get(&(item.peer, post, voter, meta.room.is_some())) {
                if voter == me {
                    item.mine = mask;
                }
                for (i, n) in item.counts.iter_mut().enumerate() {
                    *n += (mask >> i) & 1;
                }
            }
        }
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
            item.number,
            item.post_id,
            item.mine,
            item.counts,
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
    Parts(Id, Id),
}
fn group(me: Id, id: Id, m: &Message) -> Result<Group> {
    if let Some(v) = Vote::parse(&m.text) {
        return Ok(Group::Parts(v.room.unwrap_or(m.peer), v.post));
    }
    if let Some(text) = m.text.strip_prefix(PREFIX)
        && let Ok(bytes) = Base64::decode_vec(text)
        && let Ok(part) = decode::<Part>(&bytes)
    {
        let author = if m.outgoing { me } else { m.peer };
        let peer = match &part.meta.room {
            Some(r) => r.id()?,
            None => m.peer,
        };
        return Ok(Group::Parts(peer, post_id(author, &part.meta)?));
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
        result.order_posts();
        result
    }
}
impl Node {
    /// Load the initial snapshot once. Subsequent reads fetch committed changes only.
    pub async fn timeline(&self) -> Result<Timeline> {
        Ok(self.current_cache().await?.snapshot())
    }
    /// Logical history in the same order as the conversation view.
    pub async fn history(&self) -> Result<Vec<Message>> {
        Ok(self
            .timeline()
            .await?
            .items
            .iter()
            .map(|m| Message {
                peer: m.peer,
                outgoing: m.outgoing,
                timestamp: m.timestamp,
                text: m.text.clone(),
                delivery: m.delivery,
            })
            .collect())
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
    /// Toggle a choice. Each update supersedes the entire previous selection,
    /// including when clearing the last bit. Serialize local read-modify-write.
    pub async fn react(&self, target: Id, post: Id, index: usize) -> Result<()> {
        if index >= REACTIONS.len() {
            return Err(Error::Invalid);
        }
        let _guard = self.reactions.lock().await;
        let timeline = self.timeline().await?;
        let item = timeline
            .items
            .iter()
            .find(|m| m.peer == target && m.post_id == Some(post))
            .ok_or(Error::Invalid)?;
        let mask = item.mine ^ (1 << index);
        if mask.count_ones() > 2 {
            return Err(Error::Limit);
        }
        let room = timeline.rooms.get(&target);
        let mut peers = vec![];
        for &id in room.map_or(std::slice::from_ref(&target), |r| r.members.as_slice()) {
            if id != self.me.card().id() {
                peers.push(self.vault.find(id).await?.ok_or(Error::Invalid)?);
            }
        }
        if peers.is_empty() {
            return Err(Error::Invalid);
        }
        let vote = Vote {
            room: room.map(|_| target),
            post,
            mask,
            sequence: self.vault.next_post_number(target).await?,
        };
        let text = format!("{VOTE}{}", Base64::encode_string(&encode(&vote)?));
        let me = self.me.clone();
        let batch = blocking(move || {
            peers
                .iter()
                .map(|peer| {
                    Ok((
                        pack(&me, peer, text.clone())?,
                        Message::new(peer.id(), true, text.clone())?,
                    ))
                })
                .collect::<Result<Vec<_>>>()
        })
        .await?;
        self.vault.enqueue(batch).await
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
    /// Send a direct post and return its first envelope digest.
    pub async fn send(&self, id: Id, text: String) -> Result<Id> {
        self.distribute(id, None, None, text.into_bytes()).await
    }
    /// Send text or a file to an existing conversation.
    pub async fn post(&self, target: Id, file: Option<String>, bytes: Vec<u8>) -> Result<()> {
        let room = if self.vault.find(target).await?.is_some() {
            None
        } else {
            Some(
                self.timeline()
                    .await?
                    .rooms
                    .remove(&target)
                    .ok_or(Error::Invalid)?,
            )
        };
        self.distribute(target, room, file, bytes).await.map(|_| ())
    }
    async fn distribute(
        &self,
        target: Id,
        room: Option<Room>,
        file: Option<String>,
        bytes: Vec<u8>,
    ) -> Result<Id> {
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
        let number = self.vault.next_post_number(target).await?;
        self.inventory().await?;
        let batch = blocking(move || {
            let mut nonce: Id = crypto::random()?;
            nonce[..8].copy_from_slice(ORDER_TAG);
            nonce[8..16].copy_from_slice(&number.to_be_bytes());
            let meta = Descriptor {
                room,
                file,
                nonce,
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
        let digest = hash(&batch.first().ok_or(Error::Invalid)?.0);
        self.vault.enqueue(batch).await?;
        Ok(digest)
    }
}

#[test]
fn reaction_replay_and_invalid_masks() -> Result<()> {
    let me = [1; 32];
    let other = [2; 32];
    let bytes = b"hello".to_vec();
    let part = Part {
        meta: Descriptor {
            room: None,
            nonce: [3; 32],
            file: None,
            size: bytes.len(),
            digest: hash(&bytes),
        },
        index: 0,
        bytes,
    };
    let post = post_id(me, &part.meta)?;
    let message = Message::new(
        other,
        true,
        format!("{PREFIX}{}", Base64::encode_string(&encode(&part)?)),
    )?;
    let vote = |sequence, mask| -> Result<Message> {
        let v = Vote {
            post,
            room: None,
            sequence,
            mask,
        };
        Message::new(
            other,
            false,
            format!("{VOTE}{}", Base64::encode_string(&encode(&v)?)),
        )
    };
    let mut history = vec![
        vote(2, 5)?,
        vote(1, 2)?,
        vote(2, 5)?,
        vote(3, 7)?,
        vote(4, 32)?,
        message,
    ];
    let first = merge(me, history.clone())?;
    assert_eq!(first.items.len(), 1);
    assert_eq!(first.items[0].counts, [1, 0, 1, 0, 0]);
    history.insert(0, vote(5, 0)?);
    let cleared = merge(me, history)?;
    assert_eq!(cleared.items[0].counts, [0; 5]);
    assert_ne!(cleared.items[0].revision, first.items[0].revision);
    Ok(())
}
