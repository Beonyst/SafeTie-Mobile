#![forbid(unsafe_code)]
use async_trait::async_trait;
use crypto::{Error, Result, SharedSecret};
use serde::{Deserialize, Serialize};
use std::path::Path;
/// Stable hash of the signing key.
pub type Id = [u8; 32];
/// Agreed transport domain.
pub const TRANSPORT: &str = "org.example.bluetooth";
/// Maximum link latency in milliseconds.
pub const LATENCY: u32 = 30000;
/// In-person card. Treat its rendezvous token as confidential.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Card {
    name: String,
    address: [u8; 6],
    signing: Vec<u8>,
    kem: Vec<u8>,
    token: Id,
    transport: String,
    latency: u32,
}
impl Card {
    /// Signing fingerprint.
    pub fn id(&self) -> Id {
        crypto::hash(&self.signing)
    }
    /// Display name confirmed in person.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Stable BLE public address, display byte order.
    pub fn address(&self) -> [u8; 6] {
        self.address
    }
    /// Offline encryption key.
    pub fn key(&self) -> &[u8] {
        &self.kem
    }
    /// Verify contact signature.
    pub fn verify(&self, msg: &[u8], sig: &[u8]) -> Result<()> {
        crypto::verify(&self.signing, msg, sig)
    }
    /// Initiator-first rendezvous key for masking session setup.
    pub fn rendezvous(&self, responder: &Self) -> Result<SharedSecret> {
        crypto::derive(
            &[self.token, responder.token].concat(),
            &[self.digest()?, responder.digest()?].concat(),
        )
    }
    /// Bind the whole card to the signed handshake.
    pub fn digest(&self) -> Result<Id> {
        Ok(crypto::hash(&self.bytes()?))
    }
    /// Canonical card for an authenticated introduction.
    pub fn bytes(&self) -> Result<Vec<u8>> {
        postcard::to_allocvec(self).map_err(|_| Error::Invalid)
    }
    fn check(&self) -> Result<()> {
        if self.name.trim().is_empty()
            || self.name.len() > 64
            || self.name.chars().any(char::is_control)
            || self.signing.len() != 1312
            || self.kem.len() != 1216
            || self.transport != TRANSPORT
            || self.latency != LATENCY
            || self.address == [0; 6]
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
    /// Render binary QR with a quiet zone.
    pub fn render(&self, path: &Path) -> Result<()> {
        self.qr_image()?.save(path).map_err(|_| Error::Storage)
    }
    /// Build a binary QR in memory without exposing it through temporary files.
    pub fn qr_image(&self) -> Result<image::GrayImage> {
        Ok(
            qrcode::QrCode::with_error_correction_level(self.bytes()?, qrcode::EcLevel::L)
                .map_err(|_| Error::Invalid)?
                .render::<image::Luma<u8>>()
                .module_dimensions(6, 6)
                .build(),
        )
    }
    /// Decode exactly one QR from a local camera image.
    pub fn scan(path: &Path) -> Result<Self> {
        let mut reader = image::ImageReader::open(path)?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        reader.limits(limits);
        let img = reader.decode().map_err(|_| Error::Invalid)?.into_luma8();
        Self::scan_image(img)
    }
    /// Decode one camera frame without saving a photo.
    pub fn scan_frame(side: u32, bytes: Vec<u8>) -> Result<Self> {
        Self::scan_image(image::GrayImage::from_raw(side, side, bytes).ok_or(Error::Invalid)?)
    }
    fn scan_image(img: image::GrayImage) -> Result<Self> {
        let mut prepared = rqrr::PreparedImage::prepare(img);
        let grids = prepared.detect_grids();
        let [grid] = grids.as_slice() else {
            return Err(Error::Invalid);
        };
        let mut bytes = vec![];
        grid.decode_to(&mut bytes).map_err(|_| Error::Invalid)?;
        Self::decode(&bytes)
    }
    /// Validate a canonical contact card.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let card: Self = postcard::from_bytes(bytes).map_err(|_| Error::Invalid)?;
        card.check()?;
        if card.bytes()? != bytes {
            return Err(Error::Invalid);
        }
        Ok(card)
    }
}
/// Local identity reconstructed from a protected master seed.
#[derive(Clone)]
pub struct Identity {
    card: Card,
    sign: SharedSecret,
    kem: SharedSecret,
}
impl Identity {
    /// Deterministically restore independent subkeys.
    pub fn restore(seed: SharedSecret, name: String, address: [u8; 6]) -> Result<Self> {
        let sign = crypto::derive(&seed[..], b"sign")?;
        let kem = crypto::derive(&seed[..], b"kem")?;
        let card = Card {
            name,
            address,
            signing: crypto::public_sign(&sign),
            kem: crypto::offer(&kem)?,
            token: *crypto::derive(&seed[..], b"qr")?,
            transport: TRANSPORT.into(),
            latency: LATENCY,
        };
        card.check()?;
        Ok(Self { card, sign, kem })
    }
    /// Public identity and rendezvous data.
    pub fn card(&self) -> &Card {
        &self.card
    }
    /// Sign a protocol transcript.
    pub fn sign(&self, data: &[u8]) -> Result<Vec<u8>> {
        crypto::sign(&self.sign, data)
    }
    /// Decapsulate offline message key.
    pub fn receive(&self, reply: &[u8]) -> Result<SharedSecret> {
        crypto::decaps(&self.kem, reply)
    }
}
/// Available only on an unlocked vault.
#[async_trait]
pub trait ContactStore {
    /// Pin a scanned card after comparing its fingerprint.
    async fn add(&self, card: Card, confirmed: Id) -> Result<()>;
    /// Forget a pinned contact.
    async fn remove(&self, id: Id) -> Result<()>;
    /// Look up a verified card.
    async fn find(&self, id: Id) -> Result<Option<Card>>;
    /// Snapshot of pinned contacts.
    async fn contacts(&self) -> Result<Vec<Card>>;
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qr() -> Result<()> {
        let a = Identity::restore([5; 32].into(), "Алиса".into(), [1; 6])?;
        let path = std::env::temp_dir().join(format!("pqbm-{}.png", std::process::id()));
        a.card.render(&path)?;
        let card = Card::scan(&path)?;
        std::fs::remove_file(path)?;
        assert!(card == a.card);
        card.verify(b"test", &a.sign(b"test")?)
    }
    proptest::proptest! {
        #[test]
        fn invalid_names(n in "[a-z]{65,80}") {
            assert!(Identity::restore([1; 32].into(), n, [1; 6]).is_err());
        }
    }
}
