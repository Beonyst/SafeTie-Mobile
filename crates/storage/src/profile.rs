use super::*;
use image::{ImageFormat, ImageReader, Limits};
use std::io::Cursor;

/// Local presentation data, separate from the immutable identity card.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Profile {
    bio: String,
    png: Vec<u8>,
    // Stored separately so 0.5.8 profiles open with sharing disabled.
    #[serde(skip)]
    pub shared: bool,
    #[serde(skip)]
    revision: u64,
}
impl Profile {
    /// Monotonic published version. Zero means no public profile yet.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Description in Unicode scalar values.
    pub fn bio(&self) -> &str {
        &self.bio
    }
    /// Cropped avatar with source metadata removed, empty when unset.
    pub fn avatar(&self) -> &[u8] {
        &self.png
    }

    /// Keep the previous image when omitted, clear it with an empty slice.
    pub fn update(&mut self, bio: String, image: Option<&[u8]>) -> Result<()> {
        if bio.chars().count() > 160 || bio.chars().any(char::is_control) {
            return Err(Error::Limit);
        }
        if let Some(bytes) = image {
            self.png = if bytes.is_empty() {
                vec![]
            } else {
                thumbnail(bytes)?
            };
        }
        self.bio = bio;
        Ok(())
    }
}
/// Maximum encoded input before decoding.
pub const MAX_AVATAR: usize = 8 * 1024 * 1024;
fn thumbnail(bytes: &[u8]) -> Result<Vec<u8>> {
    if bytes.len() > MAX_AVATAR {
        return Err(Error::Limit);
    }
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return Err(Error::Invalid);
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| Error::Invalid)?;
    use image::ImageDecoder;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || decoder.total_bytes() > 80 * 1024 * 1024 {
        return Err(Error::Limit);
    }
    let orientation = decoder.orientation().map_err(|_| Error::Invalid)?;
    let mut image = image::DynamicImage::from_decoder(decoder).map_err(|_| Error::Invalid)?;
    image.apply_orientation(orientation);
    let side = w.min(h);
    let mut out = Cursor::new(Vec::new());
    image
        .crop_imm(
            (image.width() - side) / 2,
            (image.height() - side) / 2,
            side,
            side,
        )
        .thumbnail(192, 192)
        .to_rgba8()
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|_| Error::Invalid)?;
    Ok(out.into_inner())
}

impl Vault {
    /// Load the optional encrypted local profile from an existing vault.
    pub async fn profile(&self) -> Result<Profile> {
        let this = self.clone();
        blocking(move || {
            let idx = derive(&this.key[..], b"personal-profile/v1")?;
            let tx = db(this.db.begin_read())?;
            let t = db(tx.open_table(META))?;
            let mut profile: Profile = match db(t.get(&idx[..]))? {
                Some(row) => decode(&open(&this.key, &idx[..], row.value())?)?,
                None => Profile::default(),
            };
            let policy = derive(&this.key[..], b"profile-policy/v1")?;
            if let Some(row) = db(t.get(&policy[..]))? {
                (profile.shared, profile.revision) =
                    decode(&open(&this.key, &policy[..], row.value())?)?;
            }
            Ok(profile)
        })
        .await
    }
    /// Atomically replace avatar and bio without changing keys or QR.
    pub async fn save_profile(&self, profile: Profile) -> Result<()> {
        self.write(move |tx, key| {
            let idx = derive(&key[..], b"personal-profile/v1")?;
            let val = seal(key, &idx[..], &encode(&profile)?)?;
            let mut t = db(tx.open_table(META))?;
            db(t.insert(&idx[..], val.as_slice()))?;
            let policy = derive(&key[..], b"profile-policy/v1")?;
            let (was_shared, rev): (bool, u64) = match db(t.get(&policy[..]))? {
                Some(row) => decode(&open(key, &policy[..], row.value())?)?,
                None => (false, 0),
            };
            if was_shared || profile.shared {
                let next = rev.checked_add(1).ok_or(Error::Limit)?;
                let data = seal(key, &policy[..], &encode(&(profile.shared, next))?)?;
                db(t.insert(&policy[..], data.as_slice()))?;
            }
            Ok(())
        })
        .await
    }
}
pub(super) fn contact_key(key: &SharedSecret, id: Id) -> Result<SharedSecret> {
    derive(&key[..], &[b"contact-profile/v1".as_slice(), &id].concat())
}
impl Vault {
    /// Last complete snapshot from an authenticated direct connection.
    pub async fn contact_profile(&self, id: Id) -> Result<Profile> {
        let this = self.clone();
        blocking(move || {
            let idx = contact_key(&this.key, id)?;
            let tx = db(this.db.begin_read())?;
            let t = db(tx.open_table(META))?;
            let Some(row) = db(t.get(&idx[..]))? else {
                return Ok(Profile::default());
            };
            let (revision, mut profile): (u64, Profile) =
                decode(&open(&this.key, &idx[..], row.value())?)?;
            profile.revision = revision;
            Ok(profile)
        })
        .await
    }

    /// Ignore stale transfers and never recreate a removed contact's cache.
    pub async fn cache_profile(
        &self,
        id: Id,
        revision: u64,
        bio: String,
        png: Vec<u8>,
    ) -> Result<()> {
        if revision == 0 || png.len() > 192 * 1024 {
            return Err(Error::Invalid);
        }
        let profile = blocking(move || {
            if !png.is_empty() {
                let reader = ImageReader::with_format(Cursor::new(&png), ImageFormat::Png);
                let (w, h) = reader.into_dimensions().map_err(|_| Error::Invalid)?;
                if w != h || w > 192 {
                    return Err(Error::Invalid);
                }
            }
            let mut profile = Profile::default();
            profile.update(bio, Some(&png))?;
            Ok(profile)
        })
        .await?;
        let snapshot = (revision, profile);
        self.write(move |tx, key| {
            let contacts = derive(&key[..], b"contacts")?;
            let contact = derive(&contacts[..], &id)?;
            if db(db(tx.open_table(CONTACTS))?.get(&contact[..]))?.is_none() {
                return Err(Error::Invalid);
            }
            let idx = contact_key(key, id)?;
            let mut t = db(tx.open_table(META))?;
            if let Some(row) = db(t.get(&idx[..]))? {
                let (old, _): (u64, Profile) = decode(&open(key, &idx[..], row.value())?)?;
                if old >= revision {
                    return Ok(());
                }
            }
            let data = seal(key, &idx[..], &encode(&snapshot)?)?;
            db(t.insert(&idx[..], data.as_slice()))?;
            Ok(())
        })
        .await
    }
}
#[test]
fn crop_and_limits() {
    let mut p = Profile::default();
    let mut input = Cursor::new(Vec::new());
    image::RgbImage::new(720, 400)
        .write_to(&mut input, ImageFormat::Jpeg)
        .unwrap();
    p.update("ю".repeat(160), Some(input.get_ref())).unwrap();
    assert_eq!(image::load_from_memory(p.avatar()).unwrap().width(), 192);
    assert!(p.update("ю".repeat(161), None).is_err());
    assert!(p.update(String::new(), Some(b"invalid")).is_err());
    assert_eq!(p.bio().chars().count(), 160);
    p.update(String::new(), Some(&[])).unwrap();
    assert!(p.avatar().is_empty());
}
