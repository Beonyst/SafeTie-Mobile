//! Profile snapshots stay on the authenticated link. No forwarded envelopes.
use super::*;

const CHUNK: usize = 8000;
const MAX_PNG: usize = 192 * 1024;

pub(super) async fn exchange(
    v: &Vault,
    s: &mut dyn BtpSession,
    peer: Id,
    dial: bool,
) -> Result<()> {
    if dial {
        send(v, s, peer).await?;
        receive(v, s, peer).await
    } else {
        receive(v, s, peer).await?;
        send(v, s, peer).await
    }
}

async fn send(v: &Vault, s: &mut dyn BtpSession, peer: Id) -> Result<()> {
    let known: u64 = decode(&s.recv_stream().await?)?;
    let profile = v.profile().await?;
    if profile.revision() <= known || v.find(peer).await?.is_none() {
        return s.send_stream(&[]).await;
    }
    // A newer empty snapshot clears an earlier publication.
    let (bio, png) = if profile.shared {
        (profile.bio(), profile.avatar())
    } else {
        ("", &[][..])
    };
    s.send_stream(&encode(&(profile.revision(), bio, png.len(), hash(png)))?)
        .await?;
    for chunk in png.chunks(CHUNK) {
        s.send_stream(chunk).await?;
    }
    Ok(())
}

async fn receive(v: &Vault, s: &mut dyn BtpSession, peer: Id) -> Result<()> {
    let known = v.contact_profile(peer).await?.revision();
    s.send_stream(&encode(&known)?).await?;
    let header = s.recv_stream().await?;
    if header.is_empty() {
        return Ok(());
    }
    let (revision, bio, size, digest): (u64, String, usize, Id) = decode(&header)?;
    if revision <= known || size > MAX_PNG || bio.chars().count() > 160 {
        return Err(Error::Invalid);
    }
    let mut png = Vec::with_capacity(size);
    while png.len() < size {
        let chunk = s.recv_stream().await?;
        if chunk.len() != (size - png.len()).min(CHUNK) {
            return Err(Error::Invalid);
        }
        png.extend_from_slice(&chunk);
    }
    if hash(&png) != digest {
        return Err(Error::Invalid);
    }
    v.cache_profile(peer, revision, bio, png).await
}
