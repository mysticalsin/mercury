//! Physical Per-Tenant SQLite Store Pool for `IsolationModel::Bridged`.
//!
//! - `Pooled` and `Silo` tenants run directly against the control-plane `Store`.
//! - `Bridged` tenants receive their own dedicated physical SQLite database file at
//!   `<control_db_dir>/tenants/<tenant_id>.sqlite` (validated strictly via `TenantId`),
//!   eliminating shared-DB noisy-neighbor lock contention and enabling single-file backup/purge.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use rusqlite::params;
use workspace_core::tenant::{IsolationModel, TenantId};

use crate::error::{Error, Result};
use crate::store::Store;
use crate::tenancy;

#[derive(Clone)]
pub struct TenantStorePool {
    control: Arc<Store>,
    tenants_dir: PathBuf,
    bridged: Arc<RwLock<HashMap<String, Arc<Store>>>>,
}

impl TenantStorePool {
    pub fn new(control: Arc<Store>) -> Self {
        let base_dir = control
            .path()
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        Self {
            control,
            tenants_dir: base_dir.join("tenants"),
            bridged: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn control(&self) -> &Arc<Store> {
        &self.control
    }

    /// Physical path for a `Bridged` tenant's isolated SQLite database file.
    pub fn bridged_db_path(&self, tenant_id: &TenantId) -> PathBuf {
        self.tenants_dir.join(format!("{}.sqlite", tenant_id.as_str()))
    }

    /// Returns the authoritative `Store` for `tenant_id`:
    /// - For `IsolationModel::Bridged`, opens/caches `<db_dir>/tenants/<tid>.sqlite` and syncs tenant metadata.
    /// - For `IsolationModel::Pooled` or `IsolationModel::Silo`, returns the shared/silo control store.
    pub fn store_for_tenant(&self, tenant_id: &str) -> Result<Arc<Store>> {
        if tenant_id == workspace_core::tenant::LOCAL_TENANT_ID {
            return Ok(self.control.clone());
        }
        let tid = TenantId::parse(tenant_id).map_err(|e| Error::new(400, e))?;
        if let Some(existing) = self
            .bridged
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(tid.as_str())
            .cloned()
        {
            return Ok(existing);
        }
        let tenant = tenancy::get_tenant(&self.control, tid.as_str())?;
        if tenant.isolation_mode != IsolationModel::Bridged {
            return Ok(self.control.clone());
        }

        std::fs::create_dir_all(&self.tenants_dir)
            .map_err(|e| Error::new(500, format!("Could not prepare bridged tenant directory: {e}")))?;
        let db_path = self.bridged_db_path(&tid);
        let store = Store::open(db_path, self.control.config.clone())?;

        // Mirror tenant record and quotas into the dedicated Bridged SQLite file so local FKs & triggers work.
        let quotas = tenancy::get_quotas(&self.control, tid.as_str())?;
        let cfg_json = serde_json::to_string(&tenant.config)?;
        store.write(|db| {
            db.execute(
                "INSERT INTO tenants(id, slug, name, isolation_mode, status, data_residency, config_json, key_version, onboarding_key, created, updated) \
                 VALUES(?, ?, ?, 'bridged', ?, ?, ?, ?, '', ?, ?) \
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, status=excluded.status, data_residency=excluded.data_residency, \
                 config_json=excluded.config_json, key_version=excluded.key_version, updated=excluded.updated",
                params![
                    tenant.id,
                    tenant.slug,
                    tenant.name,
                    tenant.status.as_str(),
                    tenant.data_residency,
                    cfg_json,
                    tenant.key_version as i64,
                    tenant.created,
                    tenant.updated,
                ],
            )?;
            db.execute(
                "INSERT INTO tenant_quotas(tenant_id, max_workspaces, max_concurrent_jobs, max_requests_per_sec, max_burst_requests, max_storage_bytes, max_tokens_per_day, updated) \
                 VALUES(?, ?, ?, ?, ?, ?, ?, ?) \
                 ON CONFLICT(tenant_id) DO UPDATE SET max_workspaces=excluded.max_workspaces, max_concurrent_jobs=excluded.max_concurrent_jobs, \
                 max_requests_per_sec=excluded.max_requests_per_sec, max_burst_requests=excluded.max_burst_requests, \
                 max_storage_bytes=excluded.max_storage_bytes, max_tokens_per_day=excluded.max_tokens_per_day, updated=excluded.updated",
                params![
                    tenant.id,
                    quotas.max_workspaces as i64,
                    quotas.max_concurrent_jobs as i64,
                    quotas.max_requests_per_sec as i64,
                    quotas.max_burst_requests as i64,
                    quotas.max_storage_bytes as i64,
                    quotas.max_tokens_per_day as i64,
                    tenant.updated,
                ],
            )?;
            Ok(())
        })?;

        let mut map = self.bridged.write().unwrap_or_else(|e| e.into_inner());
        let entry = map.entry(tid.as_str().to_string()).or_insert_with(|| store.clone());
        Ok(entry.clone())
    }

    /// Provisions an onboarded workspace inside a `Bridged` tenant's physical SQLite file so
    /// live `/api/session` and `/api/w/{wid}` routes immediately serve it from the isolated DB.
    pub fn ensure_bridged_workspace(
        &self,
        tenant_id: &str,
        ws_id: &str,
        owner: &str,
        ws_name: &str,
    ) -> Result<()> {
        let store = self.store_for_tenant(tenant_id)?;
        if store.path() == self.control.path() {
            return Ok(());
        }
        let ts = crate::store::now();
        store.write(|db| {
            crate::workspaces::introduce(db, owner)?;
            db.execute(
                "INSERT OR IGNORE INTO workspaces(id, name, created, revision, options, tenant_id) \
                 VALUES(?, ?, ?, 1, '{}', ?)",
                params![ws_id, ws_name, ts, tenant_id],
            )?;
            db.execute(
                "INSERT OR IGNORE INTO members(workspace, address, role, prefs) VALUES(?, ?, 'owner', '{}')",
                params![ws_id, owner],
            )?;
            crate::agents::lead(&crate::store::Ctx::new(db, ws_id, owner, &store.config)?)?;
            Ok(())
        })
    }

    /// Mirrors updated quotas into an already-open `Bridged` tenant store.
    pub fn sync_quotas(
        &self,
        tenant_id: &str,
        quotas: &workspace_core::tenant::TenantQuotaPolicy,
    ) -> Result<()> {
        let store = self.store_for_tenant(tenant_id)?;
        if store.path() == self.control.path() {
            return Ok(());
        }
        let ts = crate::store::now();
        store.write(|db| {
            db.execute(
                "INSERT INTO tenant_quotas(tenant_id, max_workspaces, max_concurrent_jobs, max_requests_per_sec, max_burst_requests, max_storage_bytes, max_tokens_per_day, updated) \
                 VALUES(?, ?, ?, ?, ?, ?, ?, ?) \
                 ON CONFLICT(tenant_id) DO UPDATE SET max_workspaces=excluded.max_workspaces, max_concurrent_jobs=excluded.max_concurrent_jobs, \
                 max_requests_per_sec=excluded.max_requests_per_sec, max_burst_requests=excluded.max_burst_requests, \
                 max_storage_bytes=excluded.max_storage_bytes, max_tokens_per_day=excluded.max_tokens_per_day, updated=excluded.updated",
                params![
                    tenant_id,
                    quotas.max_workspaces as i64,
                    quotas.max_concurrent_jobs as i64,
                    quotas.max_requests_per_sec as i64,
                    quotas.max_burst_requests as i64,
                    quotas.max_storage_bytes as i64,
                    quotas.max_tokens_per_day as i64,
                    ts,
                ],
            )?;
            Ok(())
        })
    }

    /// Evicts and permanently deletes the physical SQLite files of an offboarded `Bridged` tenant.
    pub fn purge_bridged_store(&self, tenant_id: &str) -> Result<bool> {
        let tid = TenantId::parse(tenant_id).map_err(|e| Error::new(400, e))?;
        let removed = self
            .bridged
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(tid.as_str());
        if let Some(store) = removed {
            store.release();
            drop(store);
        }
        let base = self.bridged_db_path(&tid);
        let mut existed = false;
        for suffix in ["", "-wal", "-shm"] {
            let candidate = PathBuf::from(format!("{}{suffix}", base.display()));
            if candidate.exists() {
                existed = true;
                let _ = std::fs::remove_file(&candidate);
            }
        }
        Ok(existed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Config;
    use crate::tenancy::{OnboardTenantInput, onboard_tenant};

    #[test]
    fn bridged_tenant_gets_isolated_physical_sqlite_file_and_purges_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let control = Store::open(dir.path().join("control.sqlite"), Arc::new(Config::default())).unwrap();
        let pool = TenantStorePool::new(control.clone());

        let bridged = onboard_tenant(
            &control,
            OnboardTenantInput {
                id: Some("tnt_bridge_bank".into()),
                slug: "bridge-bank".into(),
                name: "Bridge Bank".into(),
                owner_address: "lead@bridge.example".into(),
                owner_name: Some("Lead".into()),
                isolation_mode: Some(IsolationModel::Bridged),
                data_residency: Some("ch-zurich".into()),
                initial_workspace_name: Some("FX Desk".into()),
                onboarding_key: Some("bridge-1".into()),
                config: None,
                quotas: None,
            },
            "trace-b",
        )
        .unwrap();

        let bridged_store = pool.store_for_tenant(&bridged.tenant.id).unwrap();
        assert_ne!(bridged_store.path(), control.path());
        assert!(bridged_store.path().ends_with("tenants/tnt_bridge_bank.sqlite"));
        assert!(bridged_store.path().exists());

        // Pooled tenant stays on control DB
        let pooled = onboard_tenant(
            &control,
            OnboardTenantInput {
                id: Some("tnt_pool_bank".into()),
                slug: "pool-bank".into(),
                name: "Pool Bank".into(),
                owner_address: "lead@pool.example".into(),
                owner_name: Some("Lead".into()),
                isolation_mode: Some(IsolationModel::Pooled),
                data_residency: Some("us-east".into()),
                initial_workspace_name: Some("Desk".into()),
                onboarding_key: Some("pool-1".into()),
                config: None,
                quotas: None,
            },
            "trace-p",
        )
        .unwrap();
        let pooled_store = pool.store_for_tenant(&pooled.tenant.id).unwrap();
        assert_eq!(pooled_store.path(), control.path());

        drop(bridged_store);
        assert!(pool.purge_bridged_store("tnt_bridge_bank").unwrap());
        assert!(!dir.path().join("tenants/tnt_bridge_bank.sqlite").exists());
    }
}
