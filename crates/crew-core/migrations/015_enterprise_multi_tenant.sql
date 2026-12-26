-- Enterprise Multi-Tenancy, Tamper-Evident WORM Audit Ledger, Legal Holds, Usage Metering,
-- Workspace-Delete Export Purge (B5), and Cross-Op Idempotency Hardening (B10).

CREATE TABLE IF NOT EXISTS tenants (
    id TEXT PRIMARY KEY,
    slug TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    isolation_mode TEXT NOT NULL DEFAULT 'silo',
    status TEXT NOT NULL DEFAULT 'active',
    data_residency TEXT NOT NULL DEFAULT 'local',
    config_json TEXT NOT NULL DEFAULT '{}',
    key_version INTEGER NOT NULL DEFAULT 1,
    onboarding_key TEXT NOT NULL DEFAULT '',
    created INTEGER NOT NULL,
    updated INTEGER NOT NULL
);

INSERT OR IGNORE INTO tenants(
    id, slug, name, isolation_mode, status, data_residency, config_json, key_version, onboarding_key, created, updated
) VALUES (
    'tnt_local', 'local', 'Local Workspace', 'silo', 'active', 'local', '{}', 1, 'local-bootstrap', 0, 0
);

CREATE TABLE IF NOT EXISTS tenant_memberships (
    tenant_id TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    address TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT 'member',
    status TEXT NOT NULL DEFAULT 'active',
    created INTEGER NOT NULL,
    updated INTEGER NOT NULL,
    PRIMARY KEY(tenant_id, address)
);

CREATE TABLE IF NOT EXISTS tenant_quotas (
    tenant_id TEXT PRIMARY KEY REFERENCES tenants(id) ON DELETE CASCADE,
    max_workspaces INTEGER NOT NULL DEFAULT 50,
    max_concurrent_jobs INTEGER NOT NULL DEFAULT 8,
    max_requests_per_sec INTEGER NOT NULL DEFAULT 40,
    max_burst_requests INTEGER NOT NULL DEFAULT 80,
    max_storage_bytes INTEGER NOT NULL DEFAULT 10737418240,
    max_tokens_per_day INTEGER NOT NULL DEFAULT 2000000,
    updated INTEGER NOT NULL
);

INSERT OR IGNORE INTO tenant_quotas(tenant_id, updated) VALUES ('tnt_local', 0);

CREATE TABLE IF NOT EXISTS tenant_usage_ledger (
    tenant_id TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    idempotency_key TEXT NOT NULL,
    metric TEXT NOT NULL,
    units INTEGER NOT NULL,
    metadata_json TEXT NOT NULL DEFAULT '{}',
    recorded_at INTEGER NOT NULL,
    PRIMARY KEY(tenant_id, idempotency_key)
);

CREATE TABLE IF NOT EXISTS legal_holds (
    id TEXT PRIMARY KEY,
    tenant_id TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id TEXT NOT NULL DEFAULT '',
    reason TEXT NOT NULL,
    placed_by TEXT NOT NULL,
    placed_at INTEGER NOT NULL,
    released_at INTEGER NOT NULL DEFAULT 0,
    released_by TEXT NOT NULL DEFAULT ''
);

-- Tamper-evident, cryptographically hash-chained WORM compliance audit ledger.
CREATE TABLE IF NOT EXISTS audit_ledger (
    tenant_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    ts_ms INTEGER NOT NULL,
    trace_id TEXT NOT NULL,
    workspace_id TEXT NOT NULL DEFAULT '',
    caller_id TEXT NOT NULL,
    subject_id TEXT NOT NULL,
    auth_method TEXT NOT NULL,
    action TEXT NOT NULL,
    resource_kind TEXT NOT NULL,
    resource_id TEXT NOT NULL DEFAULT '',
    decision TEXT NOT NULL,
    payload_sha256 TEXT NOT NULL,
    detail_json TEXT NOT NULL DEFAULT '{}',
    prev_hash TEXT NOT NULL,
    entry_hash TEXT NOT NULL,
    PRIMARY KEY(tenant_id, seq)
);

CREATE TRIGGER IF NOT EXISTS audit_ledger_no_update BEFORE UPDATE ON audit_ledger
BEGIN
    SELECT RAISE(ABORT, 'audit_ledger is append-only and immutable');
END;

CREATE TRIGGER IF NOT EXISTS audit_ledger_no_delete BEFORE DELETE ON audit_ledger
BEGIN
    SELECT RAISE(ABORT, 'audit_ledger is append-only and immutable');
END;

-- Scope every workspace under an explicit TenantId (defaults cleanly to tnt_local for LocalDesktop).
ALTER TABLE workspaces ADD COLUMN tenant_id TEXT NOT NULL DEFAULT 'tnt_local';

-- Prevent cross-operation idempotency key collisions (B10) without breaking 4-column submissions inserts.
CREATE TABLE IF NOT EXISTS submission_guards (
    workspace TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    actor TEXT NOT NULL,
    request_id TEXT NOT NULL,
    op TEXT NOT NULL,
    payload_hash TEXT NOT NULL,
    created INTEGER NOT NULL,
    PRIMARY KEY(workspace, actor, request_id)
);

-- Fix B5: SQLite ON DELETE CASCADE does not fire AFTER DELETE triggers on child tables;
-- clear cached personal_exports BEFORE deleting a workspace so revoked data cannot be downloaded.
CREATE TRIGGER IF NOT EXISTS export_workspace_deleted BEFORE DELETE ON workspaces
BEGIN
    DELETE FROM personal_exports
    WHERE owner IN (SELECT address FROM members WHERE workspace = OLD.id);
END;

-- Compliance Legal Hold enforcement at the database boundary: refuse workspace deletion while held.
CREATE TRIGGER IF NOT EXISTS block_delete_workspace_under_hold BEFORE DELETE ON workspaces
WHEN EXISTS (
    SELECT 1 FROM legal_holds
    WHERE released_at = 0
      AND tenant_id = OLD.tenant_id
      AND (workspace_id = '' OR workspace_id = OLD.id)
)
BEGIN
    SELECT RAISE(ABORT, 'Workspace is protected by an active compliance Legal Hold');
END;
