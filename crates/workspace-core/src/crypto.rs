//! Authenticated encryption for Locked Notes and per-tenant secret envelopes.
//!
//! Formats supported:
//! - `rain-lock-v1:<salt_b64>:<nonce_b64>:<ciphertext_b64>` — legacy PBKDF2-HMAC-SHA256 (100k)
//!   + AES-256-GCM with static AAD (retained for seamless decryption of existing notes/tests).
//! - `rain-lock-v2:<salt_b64>:<nonce_b64>:<ciphertext_b64>` — OWASP 2025 PBKDF2-HMAC-SHA256
//!   (600,000 iterations) + AES-256-GCM with structured AAD binding
//!   `(tenant_id, workspace_id, resource_kind, resource_id, key_version)` to stop ciphertext
//!   transplantation across records or tenants.
//! - `rain-hkdf-v2:<salt_b64>:<nonce_b64>:<ciphertext_b64>` — fast HKDF-SHA256 per-record DEK
//!   derived from a high-entropy 256-bit tenant/machine KEK + AES-256-GCM with structured AAD
//!   (eliminates the 100k-round PBKDF2 CPU bottleneck on already-random machine/KMS keys).

use std::hint::black_box;
use std::num::NonZeroU32;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::hkdf;
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};

const PREFIX_V1: &str = "rain-lock-v1";
const PREFIX_V2: &str = "rain-lock-v2";
const PREFIX_HKDF_V2: &str = "rain-hkdf-v2";
const ITERATIONS_V1: u32 = 100_000;
const ITERATIONS_V2: u32 = 600_000;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const AAD_V1_BYTES: &[u8] = b"rain-local-brain-locked-note-v1";

fn wipe_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        *b = 0;
    }
    black_box(buf);
}

struct HkdfKeyLen;
impl hkdf::KeyType for HkdfKeyLen {
    fn len(&self) -> usize {
        32
    }
}

/// Builds a canonical domain-separated AAD binding ciphertext to a specific tenant, workspace,
/// resource kind, resource ID, and key version so ciphertext cannot be transplanted.
pub fn build_aad(
    tenant_id: &str,
    workspace_id: &str,
    resource_kind: &str,
    resource_id: &str,
    key_version: u32,
) -> Vec<u8> {
    format!("v2|{tenant_id}|{workspace_id}|{resource_kind}|{resource_id}|{key_version}").into_bytes()
}

/// Returns true if `value` uses any recognized Mercury sealed/locked envelope prefix.
pub fn is_sealed_envelope(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.starts_with("rain-lock-v1:")
        || trimmed.starts_with("rain-lock-v2:")
        || trimmed.starts_with("rain-hkdf-v2:")
}

fn derive_pbkdf2_key(passphrase: &str, salt: &[u8], iterations: u32) -> Result<LessSafeKey, String> {
    let mut key_bytes = [0u8; 32];
    let iters = NonZeroU32::new(iterations).expect("non-zero iterations");
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        iters,
        salt,
        passphrase.as_bytes(),
        &mut key_bytes,
    );
    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes);
    wipe_bytes(&mut key_bytes);
    let unbound = unbound.map_err(|_| "Failed to initialize AES-256-GCM key".to_string())?;
    Ok(LessSafeKey::new(unbound))
}

fn derive_hkdf_key(master_key: &[u8; 32], salt: &[u8], info: &[u8]) -> Result<LessSafeKey, String> {
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(master_key);
    let info_slices = [b"mercury-hkdf-v2|".as_slice(), info];
    let okm = prk
        .expand(&info_slices, HkdfKeyLen)
        .map_err(|_| "Failed to expand HKDF key".to_string())?;
    let mut key_bytes = [0u8; 32];
    okm.fill(&mut key_bytes)
        .map_err(|_| "Failed to fill HKDF key material".to_string())?;
    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes);
    wipe_bytes(&mut key_bytes);
    let unbound = unbound.map_err(|_| "Failed to initialize AES-256-GCM key".to_string())?;
    Ok(LessSafeKey::new(unbound))
}

/// Encrypts a note body with a user passphrase using AES-256-GCM (v1 wire format).
pub fn encrypt_note_body(plaintext: &str, passphrase: &str) -> Result<String, String> {
    encrypt_bytes(plaintext.as_bytes(), passphrase)
}

/// The same format for any content, such as an attachment.
pub fn encrypt_bytes(plaintext: &[u8], passphrase: &str) -> Result<String, String> {
    if passphrase.chars().count() < 4 {
        return Err("Passphrase must be at least 4 characters.".into());
    }
    let rng = SystemRandom::new();
    let mut salt = [0u8; SALT_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rng.fill(&mut salt)
        .map_err(|_| "CSPRNG failed generating salt".to_string())?;
    rng.fill(&mut nonce_bytes)
        .map_err(|_| "CSPRNG failed generating nonce".to_string())?;

    let key = derive_pbkdf2_key(passphrase, &salt, ITERATIONS_V1)?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut in_out = plaintext.to_vec();
    key.seal_in_place_append_tag(nonce, Aad::from(AAD_V1_BYTES), &mut in_out)
        .map_err(|_| "Encryption failed".to_string())?;

    Ok(format!(
        "{PREFIX_V1}:{}:{}:{}",
        B64.encode(salt),
        B64.encode(nonce_bytes),
        B64.encode(in_out)
    ))
}

/// Encrypts bytes with OWASP-grade 600,000-round PBKDF2-HMAC-SHA256 + AES-256-GCM bound to
/// structured AAD (`rain-lock-v2`), preventing cross-note or cross-tenant ciphertext swaps.
pub fn encrypt_bytes_v2(
    plaintext: &[u8],
    passphrase: &str,
    aad: &[u8],
    min_chars: usize,
) -> Result<String, String> {
    if passphrase.chars().count() < min_chars.max(4) {
        return Err(format!("Passphrase must be at least {} characters.", min_chars.max(4)));
    }
    let rng = SystemRandom::new();
    let mut salt = [0u8; SALT_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rng.fill(&mut salt)
        .map_err(|_| "CSPRNG failed generating salt".to_string())?;
    rng.fill(&mut nonce_bytes)
        .map_err(|_| "CSPRNG failed generating nonce".to_string())?;

    let key = derive_pbkdf2_key(passphrase, &salt, ITERATIONS_V2)?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut in_out = plaintext.to_vec();
    key.seal_in_place_append_tag(nonce, Aad::from(aad), &mut in_out)
        .map_err(|_| "Encryption failed".to_string())?;

    Ok(format!(
        "{PREFIX_V2}:{}:{}:{}",
        B64.encode(salt),
        B64.encode(nonce_bytes),
        B64.encode(in_out)
    ))
}

/// Fast envelope encryption for high-entropy 256-bit machine/tenant KEKs (`rain-hkdf-v2`).
/// Derives a unique per-record DEK via HKDF-SHA256 with random salt + structured AAD.
pub fn encrypt_hkdf_with_aad(
    plaintext: &[u8],
    master_key: &[u8; 32],
    aad: &[u8],
) -> Result<String, String> {
    let rng = SystemRandom::new();
    let mut salt = [0u8; SALT_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rng.fill(&mut salt)
        .map_err(|_| "CSPRNG failed generating salt".to_string())?;
    rng.fill(&mut nonce_bytes)
        .map_err(|_| "CSPRNG failed generating nonce".to_string())?;

    let key = derive_hkdf_key(master_key, &salt, aad)?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut in_out = plaintext.to_vec();
    key.seal_in_place_append_tag(nonce, Aad::from(aad), &mut in_out)
        .map_err(|_| "Encryption failed".to_string())?;

    Ok(format!(
        "{PREFIX_HKDF_V2}:{}:{}:{}",
        B64.encode(salt),
        B64.encode(nonce_bytes),
        B64.encode(in_out)
    ))
}

/// Decrypts a `rain-hkdf-v2:` envelope using the 256-bit tenant/machine KEK and expected AAD.
pub fn decrypt_hkdf_with_aad(
    blob: &str,
    master_key: &[u8; 32],
    aad: &[u8],
) -> Result<Vec<u8>, String> {
    let parts: Vec<&str> = blob.trim().split(':').collect();
    if parts.len() != 4 || parts[0] != PREFIX_HKDF_V2 {
        return Err("The encrypted envelope is damaged or uses an unexpected format.".into());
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
    let key = derive_hkdf_key(master_key, &salt, aad)?;
    let nonce = Nonce::assume_unique_for_key(nonce_arr);
    let plain = key
        .open_in_place(nonce, Aad::from(aad), &mut ciphertext)
        .map_err(|_| "Decryption failed: key or context AAD mismatch.".to_string())?;
    Ok(plain.to_vec())
}

/// Decrypts a locked note payload using the user passphrase (supports `v1` and `v2`).
pub fn decrypt_note_body(blob: &str, passphrase: &str) -> Result<String, String> {
    String::from_utf8(decrypt_bytes(blob, passphrase)?)
        .map_err(|_| "The decrypted text is not valid UTF-8.".to_string())
}

pub fn decrypt_bytes(blob: &str, passphrase: &str) -> Result<Vec<u8>, String> {
    decrypt_bytes_with_aad(blob, passphrase, AAD_V1_BYTES)
}

/// Decrypts `rain-lock-v2:` (enforcing exact `aad`) or legacy `rain-lock-v1:` (static v1 AAD).
pub fn decrypt_bytes_with_aad(blob: &str, passphrase: &str, aad: &[u8]) -> Result<Vec<u8>, String> {
    let parts: Vec<&str> = blob.trim().split(':').collect();
    if parts.len() != 4 {
        return Err("The encrypted text in this file is damaged.".into());
    }
    let (iterations, effective_aad) = match parts[0] {
        PREFIX_V1 => (ITERATIONS_V1, AAD_V1_BYTES),
        PREFIX_V2 => (ITERATIONS_V2, aad),
        _ => return Err("The encrypted text in this file is damaged.".into()),
    };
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
    let key = derive_pbkdf2_key(passphrase, &salt, iterations)?;
    let nonce = Nonce::assume_unique_for_key(nonce_arr);
    let plain = key
        .open_in_place(nonce, Aad::from(effective_aad), &mut ciphertext)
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

    #[test]
    fn v2_envelopes_bind_aad_and_stop_ciphertext_transplantation() {
        let aad_note_a = build_aad("bank_a", "ws_1", "note", "note_a", 1);
        let aad_note_b = build_aad("bank_a", "ws_1", "note", "note_b", 1);
        let aad_bank_b = build_aad("bank_b", "ws_1", "note", "note_a", 1);

        let blob = encrypt_bytes_v2(b"MNPI M&A term sheet", "bank-strong-pass-12", &aad_note_a, 12).unwrap();
        assert!(blob.starts_with("rain-lock-v2:"));
        assert!(is_sealed_envelope(&blob));
        assert_eq!(decrypt_bytes_with_aad(&blob, "bank-strong-pass-12", &aad_note_a).unwrap(), b"MNPI M&A term sheet");
        assert!(decrypt_bytes_with_aad(&blob, "bank-strong-pass-12", &aad_note_b).is_err());
        assert!(decrypt_bytes_with_aad(&blob, "bank-strong-pass-12", &aad_bank_b).is_err());

        // Short passphrases rejected when enterprise floor is 12
        assert!(encrypt_bytes_v2(b"x", "short", &aad_note_a, 12).is_err());

        // HKDF-SHA256 envelope binds tenant KEK + structured AAD
        let kek_a = [0x42u8; 32];
        let kek_b = [0x43u8; 32];
        let sealed = encrypt_hkdf_with_aad(b"pat_secret_value", &kek_a, &aad_note_a).unwrap();
        assert!(sealed.starts_with("rain-hkdf-v2:"));
        assert_eq!(decrypt_hkdf_with_aad(&sealed, &kek_a, &aad_note_a).unwrap(), b"pat_secret_value");
        assert!(decrypt_hkdf_with_aad(&sealed, &kek_b, &aad_note_a).is_err());
        assert!(decrypt_hkdf_with_aad(&sealed, &kek_a, &aad_bank_b).is_err());
    }
}
