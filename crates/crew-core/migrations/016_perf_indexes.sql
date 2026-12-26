-- Tenant/workspace-prefixed composite indexes and selective partial indexes eliminating
-- full-table SCANs and TEMP B-TREE sorts across hot HTTP endpoints and background daemons.

-- 1. Unindexed FK + account/tenant membership lookups
CREATE INDEX IF NOT EXISTS members_by_address
    ON members(address, workspace);

CREATE INDEX IF NOT EXISTS tenant_memberships_by_address
    ON tenant_memberships(address, tenant_id);

CREATE INDEX IF NOT EXISTS workspaces_by_tenant
    ON workspaces(tenant_id, created);

CREATE INDEX IF NOT EXISTS legal_holds_active
    ON legal_holds(tenant_id, workspace_id)
    WHERE released_at = 0;

CREATE INDEX IF NOT EXISTS tenants_by_onboarding_key
    ON tenants(onboarding_key)
    WHERE onboarding_key <> '';

CREATE INDEX IF NOT EXISTS audit_ledger_tenant_ts
    ON audit_ledger(tenant_id, ts_ms DESC);

CREATE INDEX IF NOT EXISTS tenant_usage_by_metric
    ON tenant_usage_ledger(tenant_id, metric, recorded_at DESC);

-- 2. Workspace-scoped entries lookups & room visibility
CREATE INDEX IF NOT EXISTS entries_workspace_scope_kind
    ON entries(workspace, scope, kind);

CREATE INDEX IF NOT EXISTS entries_workspace_room
    ON entries(workspace, json_extract(data, '$.room'))
    WHERE scope = 'room';

CREATE INDEX IF NOT EXISTS active_jobs_by_agent
    ON entries(workspace, json_extract(data, '$.agent'))
    WHERE kind = 'job' AND json_extract(data, '$.status') IN ('queued', 'running', 'waiting');

CREATE INDEX IF NOT EXISTS thread_all_jobs
    ON entries(workspace, json_extract(data, '$.thread'))
    WHERE kind = 'job';

CREATE INDEX IF NOT EXISTS sources_by_artifact
    ON entries(workspace, json_extract(data, '$.artifact'))
    WHERE kind = 'source' AND json_extract(data, '$.artifact') <> '';

CREATE INDEX IF NOT EXISTS knowledge_by_source
    ON entries(workspace, json_extract(data, '$.source'))
    WHERE kind = 'knowledge';

-- 3. Background daemon partial indexes (eliminating idle full-table SCAN entries!)
CREATE INDEX IF NOT EXISTS active_websites
    ON entries(created)
    WHERE kind = 'website' AND json_extract(data, '$.status') IN ('queued', 'reading');

CREATE INDEX IF NOT EXISTS due_websites
    ON entries(json_extract(data, '$.due'))
    WHERE kind = 'website'
      AND json_extract(data, '$.due') > 0
      AND json_extract(data, '$.status') IN ('completed', 'partial', 'failed');

-- Fix 006_web_due.sql IN-list order mismatch ('auditPlan','source') + exclude webDue=0 manual rows
DROP INDEX IF EXISTS web_updates;
CREATE INDEX IF NOT EXISTS web_updates_due
    ON entries(json_extract(data, '$.webDue'))
    WHERE kind IN ('auditPlan', 'source')
      AND json_extract(data, '$.enabled') = 1
      AND json_extract(data, '$.webDue') > 0;

CREATE INDEX IF NOT EXISTS waking_todos
    ON entries(json_extract(data, '$.wake'))
    WHERE kind = 'todo' AND json_extract(data, '$.state') IN ('upcoming', 'snoozed');

CREATE INDEX IF NOT EXISTS due_room_tasks
    ON entries(json_extract(data, '$.next'))
    WHERE kind = 'roomTask' AND json_extract(data, '$.next') > 0;

DROP INDEX IF EXISTS due;
CREATE INDEX IF NOT EXISTS due_schedules
    ON entries(json_extract(data, '$.next'))
    WHERE kind = 'schedule' AND json_extract(data, '$.enabled') = 1;

DROP INDEX IF EXISTS next_decision_expiry;
CREATE INDEX IF NOT EXISTS next_decision_expiry
    ON entries(json_extract(data, '$.askUntil'))
    WHERE kind = 'job'
      AND json_extract(data, '$.status') = 'waiting'
      AND json_extract(data, '$.askUntil') IS NOT NULL;

CREATE INDEX IF NOT EXISTS due_folders
    ON entries(owner, COALESCE(json_extract(data, '$.next'), 0))
    WHERE kind = 'folder' AND COALESCE(json_extract(data, '$.paused'), 0) = 0;

-- 4. Note checks, comparison queue, invitations & personal exports
CREATE INDEX IF NOT EXISTS comparison_queue_deadline
    ON comparison_queue(deadline);

CREATE INDEX IF NOT EXISTS note_checks_workspace_opened
    ON note_checks(workspace, opened);

CREATE INDEX IF NOT EXISTS note_checks_open_notices
    ON note_checks(workspace, actor, opened DESC)
    WHERE decision IS NULL;

CREATE INDEX IF NOT EXISTS invitations_by_inviter
    ON invitations(inviter);

CREATE INDEX IF NOT EXISTS exports_pending_or_ready
    ON personal_exports(state, expires, requested);
