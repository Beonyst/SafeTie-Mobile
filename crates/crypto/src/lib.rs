#![forbid(unsafe_code)]
use async_trait::async_trait;
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305,
    aead::{Aead, Payload},
};
use fips203::{
    ml_kem_768 as kem,
    traits::{Decaps, Encaps, KeyGen, SerDes},
};
use fips204::{
    ml_dsa_44 as dsa,
    traits::{KeyGen as _, SerDes as _, Signer, Verifier},
};
use rand::{RngCore, rngs::OsRng};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

/// Common boundary errors without secret-bearing context.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Invalid packet, key or authentication failure.
    #[error("authentication or encoding failed")]
    Invalid,
    /// Resource, platform or sequence limit.
    #[error("unavailable or limit exceeded")]
    Limit,
    /// Persistence failure.
    #[error("storage failure")]
    Storage,
    /// Stream failure.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}
/// Workspace result.
pub type Result<T> = std::result::Result<T, Error>;
/// Secret erased on drop.
pub type SharedSecret = Zeroizing<[u8; 32]>;
/// Fixed format hybrid offer or reply.
pub type HandshakeMessage = Vec<u8>;
/// Generate fresh bytes with the OS RNG.
pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut a = [0; N];
    OsRng.try_fill_bytes(&mut a).map_err(|_| Error::Limit)?;
    Ok(a)
}
/// Compare equal-length authenticators.
pub fn equal(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}
/// Content identifier.
pub fn hash(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}
/// Domain-separated HKDF-SHA256.
pub fn derive(key: &[u8], info: &[u8]) -> Result<SharedSecret> {
    let mut out = Zeroizing::new([0; 32]);
    hkdf::Hkdf::<Sha256>::new(Some(b"pqbm/v1"), key)
        .expand(info, &mut *out)
        .map_err(|_| Error::Invalid)?;
    Ok(out)
}
/// Encrypt with a fresh 192-bit nonce prefix.
pub fn seal(k: &SharedSecret, aad: &[u8], msg: &[u8]) -> Result<Vec<u8>> {
    let nonce = random::<24>()?;
    let mut out = nonce.to_vec();
    out.extend(
        XChaCha20Poly1305::new((&**k).into())
            .encrypt((&nonce).into(), Payload { msg, aad })
            .map_err(|_| Error::Invalid)?,
    );
    Ok(out)
}
/// Authenticate before returning plaintext.
pub fn open(k: &SharedSecret, aad: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    let (n, msg) = data.split_at_checked(24).ok_or(Error::Invalid)?;
    XChaCha20Poly1305::new((&**k).into())
        .decrypt(n.into(), Payload { msg, aad })
        .map_err(|_| Error::Invalid)
}
fn arr<const N: usize>(v: &[u8]) -> Result<[u8; N]> {
    v.try_into().map_err(|_| Error::Invalid)
}
/// ML-DSA-44 public key from private seed.
pub fn public_sign(seed: &SharedSecret) -> Vec<u8> {
    dsa::KG::keygen_from_seed(seed).0.into_bytes().to_vec()
}
/// Sign a domain-separated transcript.
pub fn sign(seed: &SharedSecret, msg: &[u8]) -> Result<Vec<u8>> {
    Ok(dsa::KG::keygen_from_seed(seed)
        .1
        .try_sign(msg, b"pqbm/v1")
        .map_err(|_| Error::Invalid)?
        .to_vec())
}
/// Verify a detached ML-DSA signature.
pub fn verify(pk: &[u8], msg: &[u8], sig: &[u8]) -> Result<()> {
    let pk = dsa::PublicKey::try_from_bytes(arr(pk)?).map_err(|_| Error::Invalid)?;
    if !pk.verify(msg, &arr(sig)?, b"pqbm/v1") {
        return Err(Error::Invalid);
    }
    Ok(())
}
/// Hybrid exchange with single-use initiator state.
#[async_trait]
pub trait KeyExchange {
    /// Generate fresh ephemeral public keys.
    async fn initiate(&mut self) -> Result<HandshakeMessage>;
    /// Encapsulate and bind both handshake flights.
    async fn respond(
        &mut self,
        offer: HandshakeMessage,
    ) -> Result<(HandshakeMessage, SharedSecret)>;
    /// Consume outstanding initiator state.
    async fn finish(&mut self, reply: HandshakeMessage) -> Result<SharedSecret>;
}
/// Run CPU or storage work away from runtime workers.
pub async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| Error::Limit)?
}
/// X25519 plus ML-KEM-768.
#[derive(Default)]
pub struct Hybrid(Option<SharedSecret>);
fn pair(s: &SharedSecret) -> Result<(StaticSecret, kem::EncapsKey, kem::DecapsKey)> {
    let (pk, sk) = kem::KG::keygen_from_seed(*derive(&s[..], b"d")?, *derive(&s[..], b"z")?);
    Ok((StaticSecret::from(*derive(&s[..], b"x")?), pk, sk))
}
/// Derive a reusable public key for offline envelopes.
pub fn offer(s: &SharedSecret) -> Result<Vec<u8>> {
    let (x, pk, _) = pair(s)?;
    Ok([PublicKey::from(&x).as_bytes().as_slice(), &pk.into_bytes()].concat())
}
fn combine(
    x: StaticSecret,
    peer: &[u8],
    pq: SharedSecret,
    a: &[u8],
    b: &[u8],
) -> Result<SharedSecret> {
    let dh = x.diffie_hellman(&PublicKey::from(arr::<32>(peer)?));
    if !dh.was_contributory() {
        return Err(Error::Invalid);
    }
    let mut ikm = Zeroizing::new([0; 64]);
    ikm[..32].copy_from_slice(dh.as_bytes());
    ikm[32..].copy_from_slice(&pq[..]);
    derive(&ikm[..], &hash(&[b"hybrid".as_slice(), a, b].concat()))
}
/// Encrypt a fresh secret to a hybrid public key.
pub fn encaps(a: &[u8]) -> Result<(Vec<u8>, SharedSecret)> {
    let (peer, p) = a.split_at_checked(32).ok_or(Error::Invalid)?;
    let pk = kem::EncapsKey::try_from_bytes(arr(p)?).map_err(|_| Error::Invalid)?;
    let (pq, ct) = pk.try_encaps().map_err(|_| Error::Invalid)?;
    let x = StaticSecret::from(random::<32>()?);
    let b = [PublicKey::from(&x).as_bytes().as_slice(), &ct.into_bytes()].concat();
    let k = combine(x, peer, Zeroizing::new(pq.into_bytes()), a, &b)?;
    Ok((b, k))
}
/// Recover the hybrid key. Confirm it using AEAD before use.
pub fn decaps(s: &SharedSecret, b: &[u8]) -> Result<SharedSecret> {
    let (peer, c) = b.split_at_checked(32).ok_or(Error::Invalid)?;
    let (x, _, sk) = pair(s)?;
    let ct = kem::CipherText::try_from_bytes(arr(c)?).map_err(|_| Error::Invalid)?;
    let pq = sk.try_decaps(&ct).map_err(|_| Error::Invalid)?;
    combine(x, peer, Zeroizing::new(pq.into_bytes()), &offer(s)?, b)
}
#[async_trait]
impl KeyExchange for Hybrid {
    async fn initiate(&mut self) -> Result<Vec<u8>> {
        let s = Zeroizing::new(random()?);
        self.0 = Some(s.clone());
        blocking(move || offer(&s)).await
    }
    async fn respond(&mut self, a: Vec<u8>) -> Result<(Vec<u8>, SharedSecret)> {
        blocking(move || encaps(&a)).await
    }
    async fn finish(&mut self, b: Vec<u8>) -> Result<SharedSecret> {
        let s = self.0.take().ok_or(Error::Invalid)?;
        blocking(move || decaps(&s, &b)).await
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn agreement() -> Result<()> {
        let mut a = Hybrid::default();
        let (b, k) = Hybrid::default().respond(a.initiate().await?).await?;
        assert!(equal(&k[..], &a.finish(b.clone()).await?[..]));
        assert!(a.finish(b).await.is_err());
        Ok(())
    }
    proptest::proptest! {
        #[test]
        fn tamper(m in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..512)) {
            let k = Zeroizing::new([1; 32]);
            let mut c = seal(&k, b"a", &m).unwrap();
            assert_eq!(open(&k, b"a", &c).unwrap(), m);
            c[0] ^= 1;
            assert!(open(&k, b"a", &c).is_err());
        }
    }
}
