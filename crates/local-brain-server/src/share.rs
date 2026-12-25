//! Temporary Scoped Note Sharing (`G-Share`):
//! Grants temporary read-only access to up to 8 chosen unlocked notes for one named client,
//! expiring within 15 minutes. Raw tokens are returned once at creation and stored only as
//! SHA-256 digests. Lock state and expiry are re-verified on every external read.

use std::collections::HashSet;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get};
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::AppState;
use crate::reply::{Answer, Fault};

pub const MAX_SHARED_NOTES: usize = 8;
pub const MAX_TTL_MINUTES: u32 = 15;

const INVALID_SHARE_MSG: &str = "This temporary share token is invalid or expired.";

fn canonical_vault(root: &FsPath) -> PathBuf {
    std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareAuditEntry {
    pub at: String,
    pub note_ids: Vec<String>,
}

#[derive(Debug, Clone)]
struct ShareGrant {
    id: String,
    tenant_id: String,
    vault_root: PathBuf,
    client_name: String,
    token_hash: [u8; 32],
    note_ids: Vec<String>,
    note_titles: Vec<String>,
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    revoked: bool,
    audit: Vec<ShareAuditEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicShareGrant {
    pub id: String,
    pub client_name: String,
    pub note_ids: Vec<String>,
    pub note_titles: Vec<String>,
    pub created_at: String,
    pub expires_at: String,
    pub remaining_seconds: i64,
    pub active: bool,
    pub revoked: bool,
    pub read_count: usize,
    pub last_read_at: Option<String>,
    pub audit: Vec<ShareAuditEntry>,
}

#[derive(Default, Clone)]
pub struct ShareRegistry {
    grants: Arc<Mutex<Vec<ShareGrant>>>,
}

fn hash_token(token: &str) -> [u8; 32] {
    let d = digest(&SHA256, token.as_bytes());
    let mut out = [0u8; 32];
    out.copy_from_slice(d.as_ref());
    out
}

impl ShareGrant {
    fn to_public(&self, now: DateTime<Utc>) -> PublicShareGrant {
        let remaining = (self.expires_at - now).num_seconds().max(0);
        let active = !self.revoked && remaining > 0;
        PublicShareGrant {
            id: self.id.clone(),
            client_name: self.client_name.clone(),
            note_ids: self.note_ids.clone(),
            note_titles: self.note_titles.clone(),
            created_at: self.created_at.to_rfc3339(),
            expires_at: self.expires_at.to_rfc3339(),
            remaining_seconds: if active { remaining } else { 0 },
            active,
            revoked: self.revoked,
            read_count: self.audit.len(),
            last_read_at: self.audit.last().map(|a| a.at.clone()),
            audit: self.audit.clone(),
        }
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/share/grants", get(list_grants).post(create_grant))
        .route("/api/share/grants/{id}", delete(revoke_grant))
        .route("/api/share/read", get(read_shared_notes))
}

async fn list_grants(State(app): State<AppState>) -> Answer {
    let now = Utc::now();
    let current = canonical_vault(app.current_vault().root());
    let list: Vec<PublicShareGrant> = app
        .shares
        .grants
        .lock()
        .expect("shares lock")
        .iter()
        .rev()
        .filter(|g| g.vault_root == current)
        .map(|g| g.to_public(now))
        .collect();
    Ok(Json(json!({ "ok": true, "grants": list, "maxNotes": MAX_SHARED_NOTES, "maxMinutes": MAX_TTL_MINUTES })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateGrantReq {
    client_name: String,
    note_ids: Vec<String>,
    #[serde(default = "default_ttl")]
    ttl_minutes: u32,
}

fn default_ttl() -> u32 {
    15
}

fn token_matches(a: &[u8; 32], b: &[u8; 32]) -> bool {
    guard::ct_eq(a, b)
}

async fn create_grant(State(app): State<AppState>, Json(req): Json<CreateGrantReq>) -> Answer {
    let client_name = req.client_name.trim().to_string();
    if client_name.is_empty() || client_name.len() > 80 {
        return Err(Fault::new(StatusCode::UNPROCESSABLE_ENTITY, "Enter a client name (1 to 80 characters)."));
    }
    if req.ttl_minutes == 0 || req.ttl_minutes > MAX_TTL_MINUTES {
        return Err(Fault::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("Temporary note shares must expire within {MAX_TTL_MINUTES} minutes."),
        ));
    }
    let mut seen = HashSet::new();
    let unique_ids: Vec<String> = req
        .note_ids
        .into_iter()
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty() && seen.insert(id.clone()))
        .collect();
    if unique_ids.is_empty() || unique_ids.len() > MAX_SHARED_NOTES {
        return Err(Fault::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("Choose between 1 and {MAX_SHARED_NOTES} unlocked notes to share."),
        ));
    }

    let check_ids = unique_ids.clone();
    let (vault_root, titles): (PathBuf, Vec<String>) = app
        .work(move |v| {
            let mut resolved = Vec::with_capacity(check_ids.len());
            for id in &check_ids {
                let note = v.note(id)?;
                if note.locked {
                    return Err(Fault::new(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        format!("Locked note '{}' cannot be shared with external clients.", note.title),
                    ));
                }
                resolved.push(note.title);
            }
            Ok((canonical_vault(v.root()), resolved))
        })
        .await?;

    let token = format!("merc_share_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let now = Utc::now();
    let expires_at = now + Duration::minutes(i64::from(req.ttl_minutes));
    let tenant_id = crate::auth::current_tenant_id()
        .unwrap_or_else(|| workspace_core::tenant::LOCAL_TENANT_ID.to_string());
    let grant = ShareGrant {
        id: format!("shr_{}", &Uuid::new_v4().simple().to_string()[..10]),
        tenant_id,
        vault_root,
        client_name,
        token_hash: hash_token(&token),
        note_ids: unique_ids,
        note_titles: titles,
        created_at: now,
        expires_at,
        revoked: false,
        audit: vec![],
    };
    let public = grant.to_public(now);
    let grant_id = public.id.clone();
    let shared_count = public.note_ids.len();
    let shared_client = public.client_name.clone();
    {
        let mut grants = app.shares.grants.lock().expect("shares lock");
        let cutoff = now - Duration::hours(24);
        grants.retain(|g| (!g.revoked && g.expires_at > now) || g.created_at > cutoff);
        grants.push(grant);
    }
    app.audit(
        "share.create",
        "share_grant",
        grant_id,
        "ALLOW",
        json!({ "clientName": shared_client, "noteCount": shared_count }),
    );

    Ok(Json(json!({
        "ok": true,
        "grant": public,
        "token": token,
        "readUrl": format!("{}/api/share/read", app.public_url),
    })))
}

async fn revoke_grant(State(app): State<AppState>, Path(id): Path<String>) -> Answer {
    let current = canonical_vault(app.current_vault().root());
    let mut grants = app.shares.grants.lock().expect("shares lock");
    let Some(grant) = grants.iter_mut().find(|g| g.id == id && g.vault_root == current) else {
        return Err(Fault::missing("share grant"));
    };
    grant.revoked = true;
    let public = grant.to_public(Utc::now());
    drop(grants);
    app.audit(
        "share.revoke",
        "share_grant",
        id,
        "ALLOW",
        json!({ "clientName": public.client_name }),
    );
    Ok(Json(json!({ "ok": true, "grant": public })))
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadShareQuery {
    #[serde(default)]
    id: Option<String>,
}

async fn read_shared_notes(
    State(app): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ReadShareQuery>,
) -> Answer {
    let raw_auth = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    if raw_auth.is_empty() || !raw_auth.starts_with("merc_share_") {
        return Err(Fault::new(StatusCode::UNAUTHORIZED, INVALID_SHARE_MSG));
    }
    let want_hash = hash_token(raw_auth);
    let now = Utc::now();

    let (grant_id, grant_tenant_id, expected_vault, client_name, expires_at, allowed_ids) = {
        let grants = app.shares.grants.lock().expect("shares lock");
        let mut matched: Option<&ShareGrant> = None;
        for grant in grants.iter() {
            if token_matches(&grant.token_hash, &want_hash) {
                matched = Some(grant);
            }
        }
        let Some(grant) = matched else {
            return Err(Fault::new(StatusCode::UNAUTHORIZED, INVALID_SHARE_MSG));
        };
        if grant.revoked || now >= grant.expires_at {
            return Err(Fault::new(StatusCode::UNAUTHORIZED, INVALID_SHARE_MSG));
        }
        (
            grant.id.clone(),
            grant.tenant_id.clone(),
            grant.vault_root.clone(),
            grant.client_name.clone(),
            grant.expires_at.to_rfc3339(),
            grant.note_ids.clone(),
        )
    };

    let parsed_tid = workspace_core::tenant::TenantId::parse(&grant_tenant_id)
        .map_err(|_| Fault::new(StatusCode::UNAUTHORIZED, INVALID_SHARE_MSG))?;
    let vault = app.vault_for_tenant(&parsed_tid);
    if canonical_vault(vault.root()) != expected_vault {
        return Err(Fault::new(StatusCode::UNAUTHORIZED, INVALID_SHARE_MSG));
    }

    let target_ids = if let Some(ref single) = query.id {
        if !allowed_ids.contains(single) {
            return Err(Fault::new(StatusCode::NOT_FOUND, "That note is not included in this temporary share."));
        }
        vec![single.clone()]
    } else {
        allowed_ids.clone()
    };

    let fetch_ids = target_ids.clone();
    let expected_vault_check = expected_vault.clone();
    let notes: Vec<Value> = tokio::task::spawn_blocking(move || {
        // Re-verify the active vault didn't switch while dispatching the blocking read.
        if canonical_vault(vault.root()) != expected_vault_check {
            return Err(Fault::new(StatusCode::UNAUTHORIZED, INVALID_SHARE_MSG));
        }
        let mut out = Vec::new();
        for id in &fetch_ids {
            // Re-verify on every read: if a note was locked or deleted since sharing, exclude it immediately.
            if let Ok(note) = vault.note(id)
                && !note.locked
            {
                out.push(json!({
                    "id": note.id,
                    "title": note.title,
                    "folder": note.folder,
                    "tags": note.tags,
                    "updated": note.updated,
                    "body": note.body,
                }));
            }
        }
        Ok(out)
    })
    .await
    .map_err(|_| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, "Mercury could not read the shared notes."))??;

    let returned_ids: Vec<String> = notes
        .iter()
        .filter_map(|n| n["id"].as_str().map(String::from))
        .collect();
    let returned_count = returned_ids.len();
    {
        let now_after = Utc::now();
        let mut grants = app.shares.grants.lock().expect("shares lock");
        let Some(grant) = grants
            .iter_mut()
            .find(|g| token_matches(&g.token_hash, &want_hash) && g.vault_root == expected_vault)
        else {
            return Err(Fault::new(StatusCode::UNAUTHORIZED, INVALID_SHARE_MSG));
        };
        if grant.revoked || now_after >= grant.expires_at {
            return Err(Fault::new(StatusCode::UNAUTHORIZED, INVALID_SHARE_MSG));
        }
        grant.audit.push(ShareAuditEntry {
            at: now_after.to_rfc3339(),
            note_ids: returned_ids,
        });
        if grant.audit.len() > 50 {
            let drop_n = grant.audit.len() - 50;
            grant.audit.drain(0..drop_n);
        }
    }
    app.audit_for_tenant(
        &grant_tenant_id,
        &format!("share:{client_name}"),
        "share_token",
        "share.read",
        "share_grant",
        grant_id,
        "ALLOW",
        json!({ "clientName": client_name, "noteCount": returned_count }),
    );

    Ok(Json(json!({
        "ok": true,
        "clientName": client_name,
        "expiresAt": expires_at,
        "readOnly": true,
        "notes": notes,
    })))
}
