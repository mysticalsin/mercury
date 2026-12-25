--------------------------- MODULE MultiTenantMercury ---------------------------
(*
  Formal TLA+ Safety Specification for Mercury Enterprise Multi-Tenancy,
  Tamper-Evident WORM Audit Ledger, Compliance Legal Holds, Personal Exports,
  and Indirect Prompt-Injection Quarantine.

  Corresponds directly to:
    - crates/workspace-core/src/tenant.rs
    - crates/crew-core/migrations/015_enterprise_multi_tenant.sql
    - crates/crew-core/src/tenancy.rs
    - crates/crew-core/src/exports.rs
    - crates/crew-core/src/runner.rs
*)

EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    Tenants,        \* Finite set of valid TenantIds (e.g. {"tnt_bank_a", "tnt_bank_b"})
    Actors,         \* Finite set of ActorAddresses
    Workspaces,     \* Finite set of WorkspaceIds
    Roles           \* {"owner", "admin", "auditor", "member", "viewer"}

VARIABLES
    tenantStatus,   \* [Tenants -> {"none", "active", "suspended", "offboarded"}]
    memberships,    \* [Tenants -> [Actors -> Roles \cup {"none"}]]
    wsTenant,       \* [Workspaces -> Tenants \cup {"none"}]
    legalHolds,     \* Set of records [tenant |-> t, ws |-> w_or_all, active |-> BOOLEAN]
    exports,        \* [Actors -> [ws |-> Workspaces \cup {"none"}, ready |-> BOOLEAN]]
    auditLog,       \* [Tenants -> Sequence of [seq, prevSeq, action, actor, decision]]
    noteTrusted,    \* [Workspaces -> BOOLEAN] (FALSE = untrusted / quarantined prompt injection)
    autoApproved    \* Set of [ws |-> w, actor |-> a] where just_do_it executed

vars == <<tenantStatus, memberships, wsTenant, legalHolds, exports, auditLog, noteTrusted, autoApproved>>

-----------------------------------------------------------------------------
(* Helper predicates *)

ActiveHoldOnWorkspace(t, w) ==
    \E h \in legalHolds :
        h.active /\ h.tenant = t /\ (h.ws = "ALL" \/ h.ws = w)

ActiveHoldOnTenant(t) ==
    \E h \in legalHolds : h.active /\ h.tenant = t

IsTenantAdmin(t, a) ==
    memberships[t][a] \in {"owner", "admin"}

IsTenantMember(t, a) ==
    memberships[t][a] # "none"

AppendAudit(t, act, actor, dec) ==
    LET log == auditLog[t]
        nextSeq == Len(log) + 1
        prevSeq == Len(log)
    IN [auditLog EXCEPT ![t] = Append(log, [seq |-> nextSeq, prevSeq |-> prevSeq,
                                            action |-> act, actor |-> actor, decision |-> dec])]

-----------------------------------------------------------------------------
(* Initial state *)

Init ==
    /\ tenantStatus = [t \in Tenants |-> "none"]
    /\ memberships  = [t \in Tenants |-> [a \in Actors |-> "none"]]
    /\ wsTenant     = [w \in Workspaces |-> "none"]
    /\ legalHolds   = {}
    /\ exports      = [a \in Actors |-> [ws |-> "none", ready |-> FALSE]]
    /\ auditLog     = [t \in Tenants |-> << >>]
    /\ noteTrusted  = [w \in Workspaces |-> TRUE]
    /\ autoApproved = {}

-----------------------------------------------------------------------------
(* State Transitions *)

\* 1. Idempotent Tenant Onboarding
OnboardTenant(t, owner) ==
    /\ tenantStatus[t] = "none"
    /\ tenantStatus' = [tenantStatus EXCEPT ![t] = "active"]
    /\ memberships'  = [memberships EXCEPT ![t][owner] = "owner"]
    /\ auditLog'     = AppendAudit(t, "tenant.onboard", owner, "allow")
    /\ UNCHANGED <<wsTenant, legalHolds, exports, noteTrusted, autoApproved>>

\* 2. Create Workspace strictly bound to an Active Tenant
CreateWorkspace(t, w, actor) ==
    /\ tenantStatus[t] = "active"
    /\ IsTenantAdmin(t, actor)
    /\ wsTenant[w] = "none"
    /\ wsTenant' = [wsTenant EXCEPT ![w] = t]
    /\ auditLog' = AppendAudit(t, "workspace.create", actor, "allow")
    /\ UNCHANGED <<tenantStatus, memberships, legalHolds, exports, noteTrusted, autoApproved>>

\* 3. Place Compliance Legal Hold (Tenant-wide or Workspace-scoped)
PlaceLegalHold(t, targetWs, actor) ==
    /\ tenantStatus[t] \in {"active", "suspended"}
    /\ memberships[t][actor] \in {"owner", "admin", "auditor"}
    /\ targetWs \in Workspaces \cup {"ALL"}
    /\ legalHolds' = legalHolds \cup {[tenant |-> t, ws |-> targetWs, active |-> TRUE]}
    /\ auditLog'   = AppendAudit(t, "legal_hold.place", actor, "allow")
    /\ UNCHANGED <<tenantStatus, memberships, wsTenant, exports, noteTrusted, autoApproved>>

\* 4. Release Compliance Legal Hold
ReleaseLegalHold(h, actor) ==
    /\ h \in legalHolds
    /\ h.active = TRUE
    /\ memberships[h.tenant][actor] \in {"owner", "admin", "auditor"}
    /\ legalHolds' = (legalHolds \ {h}) \cup {[h EXCEPT !.active = FALSE]}
    /\ auditLog'   = AppendAudit(h.tenant, "legal_hold.release", actor, "allow")
    /\ UNCHANGED <<tenantStatus, memberships, wsTenant, exports, noteTrusted, autoApproved>>

\* 5. Request Personal Export scoped to a Workspace the actor belongs to
CreateExport(t, w, actor) ==
    /\ tenantStatus[t] = "active"
    /\ wsTenant[w] = t
    /\ IsTenantMember(t, actor)
    /\ exports'  = [exports EXCEPT ![actor] = [ws |-> w, ready |-> TRUE]]
    /\ auditLog' = AppendAudit(t, "export.create", actor, "allow")
    /\ UNCHANGED <<tenantStatus, memberships, wsTenant, legalHolds, noteTrusted, autoApproved>>

\* 6. Delete Workspace (Refused under Legal Hold; Atomically Purges Exports - B5)
DeleteWorkspace(t, w, actor) ==
    /\ tenantStatus[t] = "active"
    /\ wsTenant[w] = t
    /\ IsTenantAdmin(t, actor)
    /\ ~ActiveHoldOnWorkspace(t, w)
    /\ wsTenant' = [wsTenant EXCEPT ![w] = "none"]
    /\ exports'  = [a \in Actors |->
                      IF exports[a].ws = w
                      THEN [ws |-> "none", ready |-> FALSE]
                      ELSE exports[a]]
    /\ auditLog' = AppendAudit(t, "workspace.delete", actor, "allow")
    /\ UNCHANGED <<tenantStatus, memberships, legalHolds, noteTrusted, autoApproved>>

\* 7. Suspend Tenant (Blocks normal mutations immediately)
SuspendTenant(t, actor) ==
    /\ tenantStatus[t] = "active"
    /\ IsTenantAdmin(t, actor)
    /\ tenantStatus' = [tenantStatus EXCEPT ![t] = "suspended"]
    /\ auditLog'     = AppendAudit(t, "tenant.suspend", actor, "allow")
    /\ UNCHANGED <<memberships, wsTenant, legalHolds, exports, noteTrusted, autoApproved>>

\* 8. Offboard Tenant (Blocked while ANY Legal Hold is active; Preserves WORM Audit Ledger)
OffboardTenant(t, actor) ==
    /\ tenantStatus[t] \in {"active", "suspended"}
    /\ memberships[t][actor] = "owner"
    /\ ~ActiveHoldOnTenant(t)
    /\ tenantStatus' = [tenantStatus EXCEPT ![t] = "offboarded"]
    /\ wsTenant'     = [w \in Workspaces |-> IF wsTenant[w] = t THEN "none" ELSE wsTenant[w]]
    /\ exports'      = [a \in Actors |->
                          IF exports[a].ws # "none" /\ wsTenant[exports[a].ws] = t
                          THEN [ws |-> "none", ready |-> FALSE]
                          ELSE exports[a]]
    /\ auditLog'     = AppendAudit(t, "tenant.offboard", actor, "allow")
    /\ UNCHANGED <<memberships, legalHolds, noteTrusted, autoApproved>>

\* 9. Sync Untrusted / Quarantined External Note into Workspace
IngestUntrustedNote(w) ==
    /\ wsTenant[w] # "none"
    /\ noteTrusted' = [noteTrusted EXCEPT ![w] = FALSE]
    /\ UNCHANGED <<tenantStatus, memberships, wsTenant, legalHolds, exports, auditLog, autoApproved>>

\* 10. Autonomous `just_do_it` Execution (B1: Strictly Forbidden on Untrusted Context)
ExecuteJustDoIt(t, w, actor) ==
    /\ tenantStatus[t] = "active"
    /\ wsTenant[w] = t
    /\ IsTenantMember(t, actor)
    /\ noteTrusted[w] = TRUE
    /\ autoApproved' = autoApproved \cup {[ws |-> w, actor |-> actor]}
    /\ auditLog'     = AppendAudit(t, "agent.just_do_it", actor, "allow")
    /\ UNCHANGED <<tenantStatus, memberships, wsTenant, legalHolds, exports, noteTrusted>>

Next ==
    \/ \E t \in Tenants, a \in Actors : OnboardTenant(t, a)
    \/ \E t \in Tenants, w \in Workspaces, a \in Actors : CreateWorkspace(t, w, a)
    \/ \E t \in Tenants, w \in Workspaces \cup {"ALL"}, a \in Actors : PlaceLegalHold(t, w, a)
    \/ \E h \in legalHolds, a \in Actors : ReleaseLegalHold(h, a)
    \/ \E t \in Tenants, w \in Workspaces, a \in Actors : CreateExport(t, w, a)
    \/ \E t \in Tenants, w \in Workspaces, a \in Actors : DeleteWorkspace(t, w, a)
    \/ \E t \in Tenants, a \in Actors : SuspendTenant(t, a)
    \/ \E t \in Tenants, a \in Actors : OffboardTenant(t, a)
    \/ \E w \in Workspaces : IngestUntrustedNote(w)
    \/ \E t \in Tenants, w \in Workspaces, a \in Actors : ExecuteJustDoIt(t, w, a)

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* Safety Invariants — Checked on Every Reachable State *)

\* INV-1: Every live workspace belongs to an active or suspended (never offboarded or nonexistent) tenant.
CrossTenantWorkspaceOwnership ==
    \A w \in Workspaces :
        wsTenant[w] # "none" => tenantStatus[wsTenant[w]] \in {"active", "suspended"}

\* INV-2: No personal export remains downloadable once its parent workspace is deleted or offboarded (B5).
ExportPurgedOnWorkspaceDelete ==
    \A a \in Actors :
        exports[a].ready =>
            /\ exports[a].ws # "none"
            /\ wsTenant[exports[a].ws] # "none"

\* INV-3: An offboarded tenant can NEVER have an active compliance Legal Hold.
NoOffboardUnderLegalHold ==
    \A t \in Tenants :
        tenantStatus[t] = "offboarded" => ~ActiveHoldOnTenant(t)

\* INV-4: WORM Audit Ledger is strictly contiguous, monotonic, and tamper-evident per tenant.
AuditChainContinuous ==
    \A t \in Tenants :
        \A i \in 1..Len(auditLog[t]) :
            /\ auditLog[t][i].seq = i
            /\ auditLog[t][i].prevSeq = i - 1

\* INV-5: Autonomous `just_do_it` never fires on a workspace marked untrusted before execution (B1).
\* (Modeled as transition precondition + state property that audit entries exist for every execution.)
EveryAutoApprovalAudited ==
    \A rec \in autoApproved :
        \E t \in Tenants, i \in 1..Len(auditLog[t]) :
            auditLog[t][i].action = "agent.just_do_it" /\ auditLog[t][i].actor = rec.actor

Safety ==
    /\ CrossTenantWorkspaceOwnership
    /\ ExportPurgedOnWorkspaceDelete
    /\ NoOffboardUnderLegalHold
    /\ AuditChainContinuous
    /\ EveryAutoApprovalAudited

=============================================================================
