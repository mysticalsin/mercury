//! Per-Tenant AES-256-GCM Data Encryption Key (DEK) Envelope Encryption & Crypto-Shredding.
//!
//! Every uploaded binary/artifact stored in `binaries` is encrypted with its owning tenant's
//! active 256-bit DEK wrapped in `tenant_key_rings(tenant_id, key_version)` under the server's
//! master Key Encryption Key (KEK).
//!
//! Envelope wire format:
//!   `b"MDEK1\0"` (6 bytes) | `key_version: u32 BE` (4 bytes) | `nonce` (12 bytes) | `ciphertext || tag`
//!
//! Legacy unencrypted blobs (without the `MDEK1\0` magic prefix) remain transparently readable.
//! When `offboard_tenant` runs, `shred_tenant_deks` erases all wrapped DEK material for that
//! tenant, cryptographically shredding every blob ever written under that tenant.

use std::sync::OnceLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::{Connection, OptionalExtension, params};
use workspace_core::tenant::LOCAL_TENANT_ID;

use crate::error::{Error, Result};
use crate::store::now;

pub const ENVELOPE_MAGIC: &[u8; 6] = b"MDEK1\0";
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;
const KEK_SECRET_NAME: &str = "mercury_enterprise_master_kek_v1";

static MASTER_KEK: OnceLock<[u8; KEY_LEN]> = OnceLock::new();

fn decode_hex_key(raw: &str) -> Option<[u8; KEY_LEN]> {
    let trimmed = raw.trim();
    if trimmed.len() != 64 {
        return None;
    }
    let mut out = [0u8; KEY_LEN];
    for i in 0..KEY_LEN {
        out[i] = u8::from_str_radix(&trimmed[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn master_kek() -> [u8; KEY_LEN] {
    *MASTER_KEK.get_or_init(|| {
        // 1. Explicit operator-provisioned 256-bit KEK (On-Prem / SaaS KMS injection).
        if let Ok(raw) = std::env::var("MERCURY_MASTER_KEY_HEX")
            && let Some(key) = decode_hex_key(&raw)
        {
            return key;
        }
        // 2. Sealed OS Keychain / AES-256-GCM state reference outside the vault.
        let state_dir = workspace_core::state::base_dir();
        let ref_file = state_dir.join("enterprise_master_kek.ref");
        if let Ok(stored) = std::fs::read_to_string(&ref_file)
            && let Ok(opened) = guard::secrets::open_secret(&state_dir, KEK_SECRET_NAME, stored.trim())
            && let Ok(bytes) = B64.decode(opened.trim())
            && bytes.len() == KEY_LEN
        {
            let mut key = [0u8; KEY_LEN];
            key.copy_from_slice(&bytes);
            return key;
        }
        // 3. Generate fresh CSPRNG 256-bit KEK and seal it outside the vault.
        let mut key = [0u8; KEY_LEN];
        let rng = SystemRandom::new();
        let _ = rng.fill(&mut key);
        if let Ok(sealed) = guard::secrets::seal_secret(&state_dir, KEK_SECRET_NAME, &B64.encode(key)) {
            let _ = std::fs::create_dir_all(&state_dir);
            let _ = std::fs::write(&ref_file, sealed);
        }
        key
    })
}

fn aes_seal(key_bytes: &[u8; KEY_LEN], aad: &[u8], plaintext: &[u8]) -> Result<([u8; NONCE_LEN], Vec<u8>)> {
    let mut nonce_bytes = [0u8; NONCE_LEN];
    SystemRandom::new()
        .fill(&mut nonce_bytes)
        .map_err(|_| Error::new(500, "CSPRNG unavailable for envelope encryption."))?;
    let unbound = UnboundKey::new(&AES_256_GCM, key_bytes)
        .map_err(|_| Error::new(500, "Invalid AES-256-GCM key material."))?;
    let key = LessSafeKey::new(unbound);
    let mut in_out = plaintext.to_vec();
    key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce_bytes), Aad::from(aad), &mut in_out)
        .map_err(|_| Error::new(500, "Failed to seal AES-256-GCM envelope."))?;
    Ok((nonce_bytes, in_out))
}

fn aes_open(key_bytes: &[u8; KEY_LEN], nonce_bytes: [u8; NONCE_LEN], aad: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>> {
    let unbound = UnboundKey::new(&AES_256_GCM, key_bytes)
        .map_err(|_| Error::new(500, "Invalid AES-256-GCM key material."))?;
    let key = LessSafeKey::new(unbound);
    let mut in_out = ciphertext.to_vec();
    let plain = key
        .open_in_place(Nonce::assume_unique_for_key(nonce_bytes), Aad::from(aad), &mut in_out)
        .map_err(|_| Error::new(410, "Encrypted tenant payload could not be decrypted (key shredded or corrupted)."))?;
    Ok(plain.to_vec())
}

fn wrap_aad(tenant_id: &str, key_version: u32) -> Vec<u8> {
    format!("mdek-wrap-v1|{tenant_id}|{key_version}").into_bytes()
}

fn blob_aad(tenant_id: &str, workspace_id: &str, entry_id: &str, key_version: u32) -> Vec<u8> {
    format!("mdek1|{tenant_id}|{workspace_id}|{entry_id}|{key_version}").into_bytes()
}

fn tenant_for_workspace(db: &Connection, workspace_id: &str) -> Result<String> {
    let tid: Option<String> = db
        .prepare_cached("SELECT tenant_id FROM workspaces WHERE id=?")?
        .query_row([workspace_id], |r| r.get(0))
        .optional()?;
    Ok(tid.unwrap_or_else(|| LOCAL_TENANT_ID.to_string()))
}

/// Ensures an active wrapped DEK exists for `tenant_id`'s current `key_version`, returning `(version, dek)`.
pub fn active_tenant_dek(db: &Connection, tenant_id: &str) -> Result<(u32, [u8; KEY_LEN])> {
    let key_version: u32 = db
        .prepare_cached("SELECT key_version FROM tenants WHERE id=?")?
        .query_row([tenant_id], |r| Ok(r.get::<_, i64>(0)? as u32))
        .optional()?
        .unwrap_or(1);
    if let Some(dek) = load_tenant_dek(db, tenant_id, key_version)? {
        return Ok((key_version, dek));
    }
    let mut raw_dek = [0u8; KEY_LEN];
    SystemRandom::new()
        .fill(&mut raw_dek)
        .map_err(|_| Error::new(500, "CSPRNG unavailable for tenant DEK generation."))?;
    let kek = master_kek();
    let (nonce, wrapped) = aes_seal(&kek, &wrap_aad(tenant_id, key_version), &raw_dek)?;
    let mut payload = Vec::with_capacity(NONCE_LEN + wrapped.len());
    payload.extend_from_slice(&nonce);
    payload.extend_from_slice(&wrapped);
    db.execute(
        "INSERT OR IGNORE INTO tenant_key_rings(tenant_id, key_version, wrapped_dek_b64, created_at, shredded_at) \
         VALUES(?, ?, ?, ?, 0)",
        params![tenant_id, key_version as i64, B64.encode(&payload), now()],
    )?;
    // Reload in case a concurrent writer won the INSERT OR IGNORE race.
    let dek = load_tenant_dek(db, tenant_id, key_version)?
        .ok_or_else(|| Error::new(410, "Tenant encryption key has been cryptographically shredded."))?;
    Ok((key_version, dek))
}

fn load_tenant_dek(db: &Connection, tenant_id: &str, key_version: u32) -> Result<Option<[u8; KEY_LEN]>> {
    let row: Option<(String, i64)> = db
        .prepare_cached(
            "SELECT wrapped_dek_b64, shredded_at FROM tenant_key_rings WHERE tenant_id=? AND key_version=?",
        )?
        .query_row(params![tenant_id, key_version as i64], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let Some((wrapped_b64, shredded_at)) = row else {
        return Ok(None);
    };
    if shredded_at > 0 || wrapped_b64.is_empty() {
        return Err(Error::new(410, "Tenant encryption key has been cryptographically shredded."));
    }
    let raw = B64
        .decode(wrapped_b64.trim())
        .map_err(|_| Error::new(500, "Corrupt tenant key ring entry."))?;
    if raw.len() <= NONCE_LEN {
        return Err(Error::new(500, "Truncated tenant key ring entry."));
    }
    let mut nonce = [0u8; NONCE_LEN];
    nonce.copy_from_slice(&raw[..NONCE_LEN]);
    let kek = master_kek();
    let plain = aes_open(&kek, nonce, &wrap_aad(tenant_id, key_version), &raw[NONCE_LEN..])?;
    if plain.len() != KEY_LEN {
        return Err(Error::new(500, "Invalid unwrapped tenant DEK length."));
    }
    let mut dek = [0u8; KEY_LEN];
    dek.copy_from_slice(&plain);
    Ok(Some(dek))
}

/// Permanently erases wrapped DEK material for `tenant_id` (crypto-shredding on offboard).
pub fn shred_tenant_deks(db: &Connection, tenant_id: &str) -> Result<usize> {
    let ts = now();
    let count = db.execute(
        "UPDATE tenant_key_rings SET wrapped_dek_b64='', shredded_at=? WHERE tenant_id=? AND shredded_at=0",
        params![ts, tenant_id],
    )?;
    Ok(count)
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyRotationReport {
    pub tenant_id: String,
    pub previous_version: u32,
    pub new_version: u32,
    pub rewrapped_blobs: usize,
}

/// Rotates `tenant_id`'s active DEK to `key_version + 1` and optionally re-encrypts all existing
/// `binaries` blobs belonging to `tenant_id` under the new version in place.
/// Previous key versions remain readable for any non-rewrapped blobs until explicit offboard shred.
pub fn rotate_tenant_dek(db: &Connection, tenant_id: &str, rewrap_existing: bool) -> Result<KeyRotationReport> {
    let previous_version: u32 = db
        .prepare_cached("SELECT key_version FROM tenants WHERE id=?")?
        .query_row([tenant_id], |r| Ok(r.get::<_, i64>(0)? as u32))
        .optional()?
        .ok_or_else(|| Error::new(404, "Tenant not found."))?;
    let new_version = previous_version.saturating_add(1);
    db.execute(
        "UPDATE tenants SET key_version=?, updated=? WHERE id=?",
        params![new_version as i64, now(), tenant_id],
    )?;
    let _ = active_tenant_dek(db, tenant_id)?;

    let mut rewrapped_blobs = 0usize;
    if rewrap_existing {
        let mut stmt = db.prepare_cached(
            "SELECT b.entry, e.workspace, b.content \
             FROM binaries b \
             JOIN entries e ON e.id = b.entry \
             JOIN workspaces w ON w.id = e.workspace \
             WHERE w.tenant_id = ?",
        )?;
        let rows: Vec<(String, String, Vec<u8>)> = stmt
            .query_map([tenant_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (entry_id, workspace_id, stored) in rows {
            let plain = decrypt_blob(db, &workspace_id, &entry_id, &stored)?;
            let fresh = encrypt_blob(db, &workspace_id, &entry_id, &plain)?;
            db.execute("UPDATE binaries SET content=? WHERE entry=?", params![fresh, entry_id])?;
            rewrapped_blobs += 1;
        }
    }

    Ok(KeyRotationReport {
        tenant_id: tenant_id.to_string(),
        previous_version,
        new_version,
        rewrapped_blobs,
    })
}

/// Encrypts binary artifact content under the owning workspace tenant's active DEK.
pub fn encrypt_blob(db: &Connection, workspace_id: &str, entry_id: &str, plaintext: &[u8]) -> Result<Vec<u8>> {
    let tenant_id = tenant_for_workspace(db, workspace_id)?;
    let (key_version, dek) = active_tenant_dek(db, &tenant_id)?;
    let (nonce, ciphertext) = aes_seal(&dek, &blob_aad(&tenant_id, workspace_id, entry_id, key_version), plaintext)?;
    let mut out = Vec::with_capacity(ENVELOPE_MAGIC.len() + 4 + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(ENVELOPE_MAGIC);
    out.extend_from_slice(&key_version.to_be_bytes());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Transparently decrypts `MDEK1\0`-enveloped blobs; returns legacy plaintext blobs unchanged.
pub fn decrypt_blob(db: &Connection, workspace_id: &str, entry_id: &str, stored: &[u8]) -> Result<Vec<u8>> {
    if !stored.starts_with(ENVELOPE_MAGIC) {
        return Ok(stored.to_vec());
    }
    let header_len = ENVELOPE_MAGIC.len() + 4 + NONCE_LEN;
    if stored.len() <= header_len {
        return Err(Error::new(500, "Corrupt encrypted artifact envelope."));
    }
    let key_version = u32::from_be_bytes([stored[6], stored[7], stored[8], stored[9]]);
    let mut nonce = [0u8; NONCE_LEN];
    nonce.copy_from_slice(&stored[10..22]);
    let tenant_id = tenant_for_workspace(db, workspace_id)?;
    let dek = load_tenant_dek(db, &tenant_id, key_version)?
        .ok_or_else(|| Error::new(410, "Tenant encryption key is missing or shredded."))?;
    aes_open(&dek, nonce, &blob_aad(&tenant_id, workspace_id, entry_id, key_version), &stored[22..])
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{Config, Store};

    #[test]
    fn blob_roundtrips_with_aad_rotates_and_becomes_unrecoverable_after_crypto_shred() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("dek.sqlite"), Arc::new(Config::default())).unwrap();
        let wid = "ws_test_1";
        let eid = "art_secret_1";
        let plain = b"Top Secret Banking Wire Settlement Report";

        store
            .write(|db| {
                db.execute(
                    "INSERT INTO tenants(id,slug,name,isolation_mode,status,data_residency,config_json,key_version,onboarding_key,created,updated) \
                     VALUES('tnt_dek','dek','DEK Bank','pooled','active','eu','{}',1,'dek1',1,1)",
                    [],
                )?;
                db.execute("INSERT INTO accounts(address,name) VALUES('u@e.com','U')", [])?;
                db.execute("INSERT INTO workspaces(id,name,created,tenant_id) VALUES(?,'Desk',1,'tnt_dek')", [wid])?;
                db.execute(
                    "INSERT INTO entries(id,workspace,kind,owner,scope,data,created,updated,version) VALUES(?,?,'artifact','u@e.com','workspace','{}',1,1,1)",
                    params![eid, wid],
                )?;
                let enc = encrypt_blob(db, wid, eid, plain)?;
                assert!(enc.starts_with(ENVELOPE_MAGIC));
                assert_eq!(u32::from_be_bytes([enc[6], enc[7], enc[8], enc[9]]), 1);
                assert!(!enc.windows(plain.len()).any(|w| w == plain));
                db.execute("INSERT INTO binaries(entry, content) VALUES(?, ?)", params![eid, enc])?;

                // Legitimate decrypt succeeds
                assert_eq!(decrypt_blob(db, wid, eid, &enc)?, plain);
                // Wrong entry_id AAD fails closed (ciphertext transplantation blocked!)
                assert!(decrypt_blob(db, wid, "art_other", &enc).is_err());

                // Live key rotation re-wraps blob from v1 -> v2 while keeping exact plaintext readable
                let rot = rotate_tenant_dek(db, "tnt_dek", true)?;
                assert_eq!(rot.previous_version, 1);
                assert_eq!(rot.new_version, 2);
                assert_eq!(rot.rewrapped_blobs, 1);
                let v2_blob: Vec<u8> = db.query_row("SELECT content FROM binaries WHERE entry=?", [eid], |r| r.get(0))?;
                assert_eq!(u32::from_be_bytes([v2_blob[6], v2_blob[7], v2_blob[8], v2_blob[9]]), 2);
                assert_eq!(decrypt_blob(db, wid, eid, &v2_blob)?, plain);

                // Crypto-shred tenant DEKs -> previously captured ciphertext becomes permanently unreadable!
                let shredded = shred_tenant_deks(db, "tnt_dek")?;
                assert_eq!(shredded, 2);
                let err = decrypt_blob(db, wid, eid, &v2_blob).unwrap_err();
                assert_eq!(err.status, 410);
                Ok(())
            })
            .unwrap();
    }
}
