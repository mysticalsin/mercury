-- Enterprise Multi-Principal Scoped API Tokens and Per-Tenant DEK Key Rings (Crypto-Shredding).

CREATE TABLE IF NOT EXISTS principal_tokens (
    id TEXT PRIMARY KEY,
    tenant_id TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    actor TEXT NOT NULL,
    label TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    scopes_json TEXT NOT NULL DEFAULT '["*"]',
    expires_at INTEGER NOT NULL DEFAULT 0,
    revoked_at INTEGER NOT NULL DEFAULT 0,
    created_by TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS principal_tokens_by_tenant
    ON principal_tokens(tenant_id, actor, revoked_at);

CREATE INDEX IF NOT EXISTS principal_tokens_by_hash
    ON principal_tokens(token_hash)
    WHERE revoked_at = 0;

CREATE TABLE IF NOT EXISTS tenant_key_rings (
    tenant_id TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    key_version INTEGER NOT NULL,
    wrapped_dek_b64 TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    shredded_at INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(tenant_id, key_version)
);
