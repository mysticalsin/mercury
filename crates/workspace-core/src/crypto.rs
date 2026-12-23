//! Authenticated encryption for Apple Notes-style Locked Notes.
//! Uses `ring` AES-256-GCM with PBKDF2-HMAC-SHA256 (100,000 iterations),
//! random 16-byte salt, and random 12-byte nonce. Ciphertext is encoded as
//! `rain-lock-v1:<salt_b64>:<nonce_b64>:<ciphertext_b64>`.
//!
//! Notes are locked in a second form, `rain-lock-v2:<iterations>:<salt>:<nonce>:<ciphertext>`,
//! with 600,000 iterations. What is encrypted is bound to its note, to the field or attachment it
//! is and to the way its key was derived, so it opens nowhere else. The first form still opens,
//! and is what [`encrypt_bytes`] writes for other secrets.

use std::cell::RefCell;
use std::num::NonZeroU32;
use std::rc::Rc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};

const PREFIX: &str = "rain-lock-v1";
const ITERATIONS: u32 = 100_000;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const AAD_BYTES: &[u8] = b"rain-local-brain-locked-note-v1";
const BOUND_PREFIX: &str = "rain-lock-v2";
const BOUND_ITERATIONS: u32 = 600_000;
/// More than this in a file is not from Mercury, and would keep the computer busy for long.
const MOST_ITERATIONS: u32 = 2_400_000;

/// Whether this is something encrypted by a lock, told by its content and never by its name.
pub fn is_sealed(content: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(content) else { return false };
    let parts: Vec<&str> = text.trim().split(':').collect();
    let fields = match parts[0] {
        PREFIX if parts.len() == 4 => &parts[1..],
        BOUND_PREFIX if parts.len() == 5 && parts[1].parse::<u32>().is_ok() => &parts[2..],
        _ => return false,
    };
    let sized = |field: &str, length: usize| B64.decode(field).is_ok_and(|bytes| bytes.len() == length);
    sized(fields[0], SALT_LEN) && sized(fields[1], NONCE_LEN) && B64.decode(fields[2]).is_ok_and(|bytes| bytes.len() >= 16)
}

pub(crate) fn is_bound(blob: &str) -> bool {
    blob.trim_start().starts_with(BOUND_PREFIX)
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    SystemRandom::new().fill(&mut bytes).map_err(|_| "CSPRNG failed".to_string())?;
    Ok(bytes)
}

fn bound_to(iterations: u32, salt: &[u8], note: &str, field: &str) -> Vec<u8> {
    format!("{BOUND_PREFIX}\0{iterations}\0{}\0{note}\0{field}", B64.encode(salt)).into_bytes()
}

type Derived = (Vec<u8>, u32, Rc<LessSafeKey>);

/// The keys of one operation on a locked note. Deriving one is slow on purpose, so each is made
/// once however many parts it opens or seals.
pub(crate) struct Keys<'a> {
    passphrase: &'a str,
    /// The salt of what this operation seals.
    salt: Vec<u8>,
    derived: RefCell<Vec<Derived>>,
}

impl<'a> Keys<'a> {
    pub fn new(passphrase: &'a str) -> Result<Self, String> {
        Ok(Self { passphrase, salt: random::<SALT_LEN>()?.to_vec(), derived: RefCell::default() })
    }

    /// Seals with the salt that `blob` has, so that changing a note derives one key and not two.
    pub fn like(passphrase: &'a str, blob: &str) -> Result<Self, String> {
        let mut keys = Self::new(passphrase)?;
        if is_bound(blob)
            && let Some(salt) = blob.trim().split(':').nth(2).and_then(|salt| B64.decode(salt).ok()).filter(|salt| salt.len() == SALT_LEN)
        {
            keys.salt = salt;
        }
        Ok(keys)
    }

    fn key(&self, salt: &[u8], iterations: u32) -> Result<Rc<LessSafeKey>, String> {
        if let Some((.., key)) = self.derived.borrow().iter().find(|(s, i, _)| s == salt && *i == iterations) {
            return Ok(key.clone());
        }
        let key = Rc::new(derive_key(self.passphrase, salt, iterations)?);
        self.derived.borrow_mut().push((salt.to_vec(), iterations, key.clone()));
        Ok(key)
    }

    /// Encrypts one part of the note `note`, in the second form.
    pub fn seal(&self, note: &str, field: &str, plaintext: &[u8]) -> Result<String, String> {
        if self.passphrase.len() < 4 {
            return Err("Passphrase must be at least 4 characters.".into());
        }
        let nonce = random::<NONCE_LEN>()?;
        let mut in_out = plaintext.to_vec();
        self.key(&self.salt, BOUND_ITERATIONS)?
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(bound_to(BOUND_ITERATIONS, &self.salt, note, field)), &mut in_out)
            .map_err(|_| "Encryption failed".to_string())?;
        Ok(format!("{BOUND_PREFIX}:{BOUND_ITERATIONS}:{}:{}:{}", B64.encode(&self.salt), B64.encode(nonce), B64.encode(in_out)))
    }

    /// Decrypts either form. The second one only as the part and the note it was sealed as.
    pub fn open(&self, note: &str, field: &str, blob: &str) -> Result<Vec<u8>, String> {
        if !is_bound(blob) {
            let (salt, nonce, mut ciphertext) = parts(blob, PREFIX, 1)?;
            return opened(&*self.key(&salt, ITERATIONS)?, nonce, Aad::from(AAD_BYTES), &mut ciphertext);
        }
        let iterations = blob.trim().split(':').nth(1).and_then(|n| n.parse::<u32>().ok()).filter(|n| (BOUND_ITERATIONS..=MOST_ITERATIONS).contains(n));
        let iterations = iterations.ok_or("The encrypted text in this file is damaged.")?;
        let (salt, nonce, mut ciphertext) = parts(blob, BOUND_PREFIX, 2)?;
        opened(&*self.key(&salt, iterations)?, nonce, Aad::from(bound_to(iterations, &salt, note, field)), &mut ciphertext)
    }
}

/// Salt, nonce and ciphertext.
type Parts = (Vec<u8>, [u8; NONCE_LEN], Vec<u8>);

/// The parts of a blob, which follow the first `skip` fields.
fn parts(blob: &str, prefix: &str, skip: usize) -> Result<Parts, String> {
    let parts: Vec<&str> = blob.trim().split(':').collect();
    if parts.len() != skip + 3 || parts[0] != prefix {
        return Err("The encrypted text in this file is damaged.".into());
    }
    let salt = B64.decode(parts[skip]).map_err(|_| "Invalid salt encoding".to_string())?;
    let nonce = B64.decode(parts[skip + 1]).map_err(|_| "Invalid nonce encoding".to_string())?;
    let nonce = nonce.try_into().map_err(|_| "Invalid nonce length".to_string())?;
    let ciphertext = B64.decode(parts[skip + 2]).map_err(|_| "Invalid ciphertext encoding".to_string())?;
    Ok((salt, nonce, ciphertext))
}

fn opened<A: AsRef<[u8]>>(key: &LessSafeKey, nonce: [u8; NONCE_LEN], aad: Aad<A>, ciphertext: &mut [u8]) -> Result<Vec<u8>, String> {
    let plain = key.open_in_place(Nonce::assume_unique_for_key(nonce), aad, ciphertext).map_err(|_| "That passphrase does not open this note.".to_string())?;
    Ok(plain.to_vec())
}

fn derive_key(passphrase: &str, salt: &[u8], iterations: u32) -> Result<LessSafeKey, String> {
    let mut key_bytes = [0u8; 32];
    let iters = NonZeroU32::new(iterations).ok_or("The encrypted text in this file is damaged.")?;
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        iters,
        salt,
        passphrase.as_bytes(),
        &mut key_bytes,
    );
    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
        .map_err(|_| "Failed to initialize AES-256-GCM key".to_string())?;
    Ok(LessSafeKey::new(unbound))
}

/// Encrypts a note body with a user passphrase using AES-256-GCM.
pub fn encrypt_note_body(plaintext: &str, passphrase: &str) -> Result<String, String> {
    encrypt_bytes(plaintext.as_bytes(), passphrase)
}

/// The same format for any content, such as an attachment.
pub fn encrypt_bytes(plaintext: &[u8], passphrase: &str) -> Result<String, String> {
    if passphrase.len() < 4 {
        return Err("Passphrase must be at least 4 characters.".into());
    }
    let rng = SystemRandom::new();
    let mut salt = [0u8; SALT_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rng.fill(&mut salt)
        .map_err(|_| "CSPRNG failed generating salt".to_string())?;
    rng.fill(&mut nonce_bytes)
        .map_err(|_| "CSPRNG failed generating nonce".to_string())?;

    let key = derive_key(passphrase, &salt, ITERATIONS)?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut in_out = plaintext.to_vec();
    key.seal_in_place_append_tag(nonce, Aad::from(AAD_BYTES), &mut in_out)
        .map_err(|_| "Encryption failed".to_string())?;

    Ok(format!(
        "{PREFIX}:{}:{}:{}",
        B64.encode(salt),
        B64.encode(nonce_bytes),
        B64.encode(in_out)
    ))
}

/// Decrypts a locked note payload using the user passphrase.
pub fn decrypt_note_body(blob: &str, passphrase: &str) -> Result<String, String> {
    String::from_utf8(decrypt_bytes(blob, passphrase)?).map_err(|_| "The decrypted text is not valid UTF-8.".to_string())
}

/// Opens the first form, which is not bound to anything.
pub fn decrypt_bytes(blob: &str, passphrase: &str) -> Result<Vec<u8>, String> {
    let (salt, nonce, mut ciphertext) = parts(blob, PREFIX, 1)?;
    opened(&derive_key(passphrase, &salt, ITERATIONS)?, nonce, Aad::from(AAD_BYTES), &mut ciphertext)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_sealed_for_a_note_opens_only_as_that_part_of_that_note() {
        let keys = Keys::new("a long passphrase").unwrap();
        let blob = keys.seal("note_a", "body", b"words").unwrap();
        assert!(blob.starts_with("rain-lock-v2:600000:") && is_sealed(blob.as_bytes()));
        assert_eq!(keys.open("note_a", "body", &blob).unwrap(), b"words");
        assert!(keys.open("note_b", "body", &blob).is_err() && keys.open("note_a", "meta", &blob).is_err());
        // A count from a foreign file is bounded, both ways.
        for count in ["4000000000", "1000", "600001"] {
            let other = blob.replacen(":600000:", &format!(":{count}:"), 1);
            assert!(keys.open("note_a", "body", &other).is_err(), "{count}");
        }
        let old = encrypt_note_body("old words", "seas").unwrap();
        assert_eq!(Keys::new("seas").unwrap().open("any", "body", &old).unwrap(), b"old words");
        assert!(is_sealed(old.as_bytes()) && !is_sealed(b"rain-lock-v1: about locks") && !is_sealed(b"rope"));
    }

    #[test]
    fn aes_256_gcm_roundtrip_and_wrong_passphrase_rejection() {
        let secret_note = "# Board Compensation Draft\n\nStrictly confidential numbers: 420k EUR.";
        let blob = encrypt_note_body(secret_note, "rain-vault-2026").unwrap();
        assert!(blob.starts_with("rain-lock-v1:"));
        assert!(!blob.contains("420k"));
        assert!(!blob.contains("Board Compensation"));

        let opened = decrypt_note_body(&blob, "rain-vault-2026").unwrap();
        assert_eq!(opened, secret_note);

        let wrong = decrypt_note_body(&blob, "wrong-passphrase");
        assert!(wrong.is_err());

        // Random salt + nonce guarantees semantically distinct ciphertexts for same input
        let blob2 = encrypt_note_body(secret_note, "rain-vault-2026").unwrap();
        assert_ne!(blob, blob2);
    }
}
