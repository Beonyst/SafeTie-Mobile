#![deny(unsafe_code)]
//! JNI boundary. One serialized account, all calls originate on the app worker.
use base64ct::{Base64, Encoding};
use crypto::{Error, Result, blocking};
use identity::{Card, ContactStore, Id, Identity};
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue},
    sys::jstring,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use storage::Vault;
use sync::Node;
use transport_api::{Connection, Link, PeerInfo};
use zeroize::Zeroizing;

struct Account {
    v: Vault,
    me: Identity,
    node: Node,
    pending: Option<Card>,
}
static ACCOUNT: Mutex<Option<Account>> = Mutex::new(None);
fn failed<T>(_: T) -> Error {
    Error::Invalid
}
fn info(c: &Card) -> Result<Value> {
    Ok(json!({"name":c.name(),"id":hex::encode(c.id()),"print":hex::encode_upper(c.digest()?)}))
}
struct Socket {
    vm: Arc<JavaVM>,
    stream: GlobalRef,
}
// A Tokio worker has no Java caller to catch a pending exception at detach.
// Fail this exchange before any partial record reaches the protocol.
fn socket_io<T>(
    vm: &JavaVM,
    operation: impl FnOnce(&mut JNIEnv<'_>) -> jni::errors::Result<T>,
) -> Result<T> {
    let mut env = vm.attach_current_thread().map_err(failed)?;
    let result = operation(&mut env);
    if env.exception_check().map_err(failed)? {
        env.exception_clear().map_err(failed)?;
        return Err(std::io::Error::other("Bluetooth stream failed").into());
    }
    result.map_err(failed)
}
#[async_trait::async_trait]
impl Link for Socket {
    async fn write(&mut self, bytes: &[u8]) -> Result<()> {
        let (vm, stream, buf) = (self.vm.clone(), self.stream.clone(), bytes.to_vec());
        blocking(move || {
            socket_io(&vm, |env| {
                let array = env.byte_array_from_slice(&buf)?;
                env.call_method(&stream, "sendRecord", "([B)V", &[JValue::Object(&array)])?;
                Ok(())
            })
        })
        .await
    }
    async fn read(&mut self, out: &mut [u8]) -> Result<()> {
        let (vm, stream, n) = (self.vm.clone(), self.stream.clone(), out.len());
        let bytes = blocking(move || {
            socket_io(&vm, |env| {
                let array = env.new_byte_array(n as i32)?;
                env.call_method(&stream, "readRecord", "([B)V", &[JValue::Object(&array)])?;
                env.convert_byte_array(&array)
            })
        })
        .await?;
        out.copy_from_slice(&bytes);
        Ok(())
    }
}
async fn command(
    slot: &mut Option<Account>,
    op: &str,
    a: String,
    mut b: String,
    c: String,
    link: Option<Socket>,
) -> Result<Value> {
    if op == "lock" {
        *slot = None;
        return Ok(json!({}));
    }
    if op == "unlock"
        && let Some(account) = slot.as_mut()
    {
        account
            .v
            .verify_password(Zeroizing::new(std::mem::take(&mut b)))
            .await?;
        account.pending = None;
    } else if op == "unlock" {
        let v = Vault::unlock(a.clone().into(), Zeroizing::new(std::mem::take(&mut b))).await?;
        let init = if c.is_empty() {
            None
        } else {
            Some((c.clone(), crypto::random()?))
        };
        let me = v.identity(init).await?;
        let node = Node::new(v.clone(), me.clone());
        *slot = Some(Account {
            v,
            me,
            node,
            pending: None,
        });
    }
    let user = slot.as_mut().ok_or(Error::Invalid)?;
    let id = || -> Result<Id> { hex::decode(&a).map_err(failed)?.try_into().map_err(failed) };
    let revisions = match op {
        "changes" => a.as_str(),
        "send" => c.as_str(),
        _ => "",
    };
    match op {
        "unlock" | "list" | "changes" => {}
        "react" => {
            let post = hex::decode(&b)
                .map_err(failed)?
                .try_into()
                .map_err(failed)?;
            user.node
                .react(id()?, post, c.parse().map_err(failed)?)
                .await?;
            return Ok(json!({}));
        }
        "chatAvatar" => {
            let profile = user.v.contact_profile(id()?).await?;
            let revision = profile.revision().to_string();
            if b == revision {
                return Ok(json!({}));
            }
            return Ok(
                json!({"revision":revision,"avatar":Base64::encode_string(profile.avatar())}),
            );
        }
        "contactProfile" => {
            let profile = user.v.contact_profile(id()?).await?;
            return Ok(
                json!({"bio":profile.bio(),"avatar":Base64::encode_string(profile.avatar())}),
            );
        }
        "profile" | "saveProfile" => {
            let mut profile = user.v.profile().await?;
            if op == "saveProfile" {
                let mode = if let Some(mode) = b.strip_prefix("share:") {
                    profile.shared = true;
                    mode
                } else if let Some(mode) = b.strip_prefix("private:") {
                    profile.shared = false;
                    mode
                } else {
                    b.as_str()
                };
                let bytes = match mode {
                    "keep" => None,
                    "clear" => Some(vec![]),
                    "replace" if c.len() <= storage::MAX_AVATAR.div_ceil(3) * 4 => {
                        Some(Base64::decode_vec(&c).map_err(failed)?)
                    }
                    _ => return Err(Error::Invalid),
                };
                profile.update(a, bytes.as_deref())?;
                user.v.save_profile(profile.clone()).await?;
            }
            return Ok(
                json!({"shared":profile.shared,"bio":profile.bio(),"avatar":Base64::encode_string(profile.avatar())}),
            );
        }
        "arrivals" => {
            let chats: Vec<_> = user
                .node
                .take_arrivals()
                .into_iter()
                .map(hex::encode)
                .collect();
            return Ok(json!({"chats":chats}));
        }
        "invite" => return Ok(json!({"code":sync::meeting::code()?})),
        "qr" => {
            user.me.card().render(a.as_ref())?;
            return info(user.me.card());
        }
        "scan" => {
            user.pending = None;
            let card = Card::scan(a.as_ref())?;
            if card.id() == user.me.card().id() || card.address() == user.me.card().address() {
                return Err(Error::Invalid);
            }
            let result = info(&card)?;
            user.pending = Some(card);
            return Ok(result);
        }
        "add" => {
            user.v
                .add(user.pending.take().ok_or(Error::Invalid)?, id()?)
                .await?
        }
        "remove" => user.v.remove(id()?).await?,
        "send" => {
            user.node.post(id()?, None, b.into_bytes()).await?;
        }
        "file" => {
            user.node
                .post(id()?, Some(b), Base64::decode_vec(&c).map_err(failed)?)
                .await?;
        }
        "group" => {
            let members = b
                .split(',')
                .map(|v| hex::decode(v).map_err(failed)?.try_into().map_err(failed))
                .collect::<Result<Vec<Id>>>()?;
            user.node.create_room(a.clone(), members).await?;
        }
        "uuid" | "sync" => {
            let peer = user.v.find(id()?).await?.ok_or(Error::Invalid)?;
            let dial = b == "dial";
            if op == "uuid" {
                let (from, to) = if dial {
                    (user.me.card(), &peer)
                } else {
                    (&peer, user.me.card())
                };
                return Ok(json!({"uuid":hex::encode(protocol_btp::rfcomm_uuid(from,to)?)}));
            }
            let conn = Connection {
                peer: PeerInfo(peer.address()),
                link: Box::new(link.ok_or(Error::Invalid)?),
            };
            let mut session = protocol_btp::Session::establish(conn, &user.me, &peer, dial).await?;
            user.node.sync(&mut session, dial).await?;
        }
        _ => return Err(Error::Invalid),
    }
    let mut contacts = Vec::new();
    for card in user.v.contacts().await? {
        let mut item = info(&card)?;
        item["route"] = json!(user.v.route(card.id()).await?.unwrap_or_default());
        contacts.push(item);
    }
    let timeline = user.node.timeline().await?;
    let name = |id: Id| -> String {
        if id == user.me.card().id() {
            return "Вы".into();
        }
        let key = hex::encode(id);
        contacts
            .iter()
            .find(|c| c["id"] == key)
            .and_then(|c| c["name"].as_str())
            .unwrap_or("Нет в контактах")
            .to_owned()
    };
    let rooms=timeline.rooms.into_iter().map(|(id,r)|json!({
        "name":r.name,"id":hex::encode(id),"members":r.members.into_iter().map(name).collect::<Vec<_>>()
    })).collect::<Vec<_>>();
    // References are scoped to the caller's snapshot. Multiple identical posts
    // consume distinct indices, even when timestamps coincide.
    let mut previous = std::collections::HashMap::<_, std::collections::VecDeque<_>>::new();
    for (index, revision) in revisions.split(',').enumerate() {
        if !revision.is_empty() {
            previous.entry(revision).or_default().push_back(index);
        }
    }
    let mut history = Vec::with_capacity(timeline.items.len());
    for m in timeline.items {
        let author = name(m.author);
        let status = m.delivery.label();
        let revision = hex::encode(crypto::hash(&[&m.revision[..], author.as_bytes()].concat()));
        if let Some(index) = previous
            .get_mut(revision.as_str())
            .and_then(|q| q.pop_front())
        {
            history.push(json!(index));
            continue;
        }
        let mut item = json!({
            "post":m.post_id.map(hex::encode),"counts":m.counts,"mine":m.mine,
            "revision":revision, "id":hex::encode(m.peer), "out":m.outgoing,
            "status":status, "text":m.text, "time":m.timestamp, "author":author
        });
        if let Some((filename, bytes)) = &m.file {
            item["file"] = json!(filename);
            item["bytes"] = json!(Base64::encode_string(bytes));
        }
        history.push(item);
    }
    contacts.extend(rooms);
    Ok(json!({"me":info(user.me.card())?,"contacts":contacts,"history":history}))
}

/// Exchange a temporary key buffer with the app's Android Keystore adapter.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_safetie_app_Bridge_background(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    path: JString<'_>,
    array: JByteArray<'_>,
    restore: jni::sys::jboolean,
) -> jni::sys::jboolean {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<()> {
        if env.get_array_length(&array).map_err(failed)? != 32 {
            return Err(Error::Invalid);
        }
        let mut slot = ACCOUNT.lock().map_err(failed)?;
        if restore == 0 {
            let mut bytes = Zeroizing::new([0i8; 32]);
            for (dst, src) in bytes
                .iter_mut()
                .zip(slot.as_ref().ok_or(Error::Invalid)?.v.session_key())
            {
                *dst = *src as i8;
            }
            env.set_byte_array_region(&array, 0, &bytes[..])
                .map_err(failed)?;
        } else {
            let path = String::from(env.get_string(&path).map_err(failed)?);
            let mut key = crypto::SharedSecret::default();
            let bytes = Zeroizing::new(env.convert_byte_array(&array).map_err(failed)?);
            key.copy_from_slice(&bytes);
            if let Some(active) = slot.as_ref() {
                if !crypto::equal(active.v.session_key(), &key[..]) {
                    return Err(Error::Invalid);
                }
                return Ok(());
            }
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(failed)?;
            let v = rt.block_on(Vault::resume(path.into(), key))?;
            let me = rt.block_on(v.identity(None))?;
            let node = Node::new(v.clone(), me.clone());
            *slot = Some(Account {
                v,
                me,
                node,
                pending: None,
            });
        }
        Ok(())
    }));
    u8::from(matches!(result, Ok(Ok(()))))
}

/// Decode a single square luminance frame from the Android camera.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_safetie_app_Bridge_frame(
    env: JNIEnv<'_>,
    _: JClass<'_>,
    pixels: JByteArray<'_>,
    side: i32,
) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<String> {
        if !(1..=4096).contains(&side)
            || env.get_array_length(&pixels).map_err(failed)? != side * side
        {
            return Err(Error::Limit);
        }
        let bytes = env.convert_byte_array(&pixels).map_err(failed)?;
        let card = Card::scan_frame(side as u32, bytes)?;
        let mut slot = ACCOUNT.lock().map_err(failed)?;
        let user = slot.as_mut().ok_or(Error::Invalid)?;
        if card.id() == user.me.card().id() || card.address() == user.me.card().address() {
            return Err(Error::Invalid);
        }
        let value = info(&card)?.to_string();
        user.pending = Some(card);
        Ok(value)
    }));
    match result {
        Ok(Ok(value)) => env
            .new_string(value)
            .map(|s| s.into_raw())
            .unwrap_or(std::ptr::null_mut()),
        _ => std::ptr::null_mut(),
    }
}

// Only the exported ABI symbol requires an unsafe attribute; no raw pointer operations.
// SAFETY: this library exclusively owns the qualified JNI name below.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_safetie_app_Bridge_call(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    op: JString<'_>,
    a: JString<'_>,
    b: JString<'_>,
    c: JString<'_>,
    stream: JObject<'_>,
) -> jstring {
    let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<Value> {
        let mut read = |s: &JString<'_>| env.get_string(s).map(String::from).map_err(failed);
        let (op, a, b, c) = (read(&op)?, read(&a)?, read(&b)?, read(&c)?);
        let socket = if stream.is_null() {
            None
        } else {
            Some(Socket {
                vm: Arc::new(env.get_java_vm().map_err(failed)?),
                stream: env.new_global_ref(stream).map_err(failed)?,
            })
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .thread_stack_size(4 * 1024 * 1024)
            .build()
            .map_err(failed)?;
        let mut slot = ACCOUNT.lock().map_err(failed)?;
        if op == "auto" {
            let user = slot.as_ref().ok_or(Error::Invalid)?;
            let node = user.node.clone();
            let vault = user.v.clone();
            drop(slot);
            return runtime.block_on(async move {
                let peer = if a.is_empty() {
                    None
                } else {
                    Some(
                        vault
                            .find(hex::decode(a).map_err(failed)?.try_into().map_err(failed)?)
                            .await?
                            .ok_or(Error::Invalid)?,
                    )
                };
                let dial = !c.is_empty();
                let code = if b == "qr" {
                    Some(sync::meeting::qr_code(
                        peer.as_ref().ok_or(Error::Invalid)?,
                    )?)
                } else if b.is_empty() {
                    None
                } else {
                    Some(b)
                };
                let joined = sync::meeting::exchange(
                    &node,
                    Box::new(socket.ok_or(Error::Invalid)?),
                    dial,
                    peer,
                    code,
                    &c,
                )
                .await?;
                Ok(json!({"joined":joined}))
            });
        }
        runtime.block_on(command(&mut slot, &op, a, b, c, socket))
    }));
    let data = match response {
        Ok(Ok(v)) => v.to_string(),
        _ => r#"{"error":true}"#.to_owned(),
    };
    env.new_string(data)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
