//! Authenticated encryption for Apple Notes-style Locked Notes.
//! Uses `ring` AES-256-GCM with PBKDF2-HMAC-SHA256 (100,000 iterations),
//! random 16-byte salt, and random 12-byte nonce. Ciphertext is encoded as
//! `rain-lock-v1:<salt_b64>:<nonce_b64>:<ciphertext_b64>`.

use std::num::NonZeroU32;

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

fn derive_key(passphrase: &str, salt: &[u8]) -> Result<LessSafeKey, String> {
    let mut key_bytes = [0u8; 32];
    let iters = NonZeroU32::new(ITERATIONS).expect("non-zero iterations");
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

    let key = derive_key(passphrase, &salt)?;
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

pub fn decrypt_bytes(blob: &str, passphrase: &str) -> Result<Vec<u8>, String> {
    let parts: Vec<&str> = blob.trim().split(':').collect();
    if parts.len() != 4 || parts[0] != PREFIX {
        return Err("The encrypted text in this file is damaged.".into());
    }
    let salt = B64
        .decode(parts[1])
        .map_err(|_| "Invalid salt encoding".to_string())?;
    let nonce_raw = B64
        .decode(parts[2])
        .map_err(|_| "Invalid nonce encoding".to_string())?;
    let mut ciphertext = B64
        .decode(parts[3])
        .map_err(|_| "Invalid ciphertext encoding".to_string())?;

    let nonce_arr: [u8; NONCE_LEN] = nonce_raw
        .try_into()
        .map_err(|_| "Invalid nonce length".to_string())?;
    let key = derive_key(passphrase, &salt)?;
    let nonce = Nonce::assume_unique_for_key(nonce_arr);
    let plain = key
        .open_in_place(nonce, Aad::from(AAD_BYTES), &mut ciphertext)
        .map_err(|_| "That passphrase does not open this note.".to_string())?;
    Ok(plain.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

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
