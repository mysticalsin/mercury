# apps

## 1. The extra 'fresh sign-in' re-check inside two OAuth handlers can never fire, so it gives no real protection of its own

Verdict: refuted, severity note

Who: Not exploitable by any of the nine attackers today — this is a code-quality/defense-in-depth gap, not a working bypass. It matters only to whoever edits door/rules.rs later.

Proof: In routes_gateway.rs, save_oauth_app() refuses to replace a stored OAuth client secret only `if due.is_some() && replaces_app_secret(...)`, and oauth_start() refuses to restart a sign-in only `if due.is_some() && signed_in(...)`. `due` is `crate::Due = Option<Extension<ProofDue>>`, and `ProofDue` is inserted by door/checks.rs `forward()` only on the branch reached when a request was NOT refused for staleness. For both routes, rules.rs marks the rule `.fresh()` (`owner("/api/oauth/apps").fresh()` and `done("/api/oauth/{provider}/start").fresh()`), which makes `step()` return `Some(reason)` for every write unconditionally; `forward()` then refuses any such write whose session isn't fresh *before* the handler runs, and only inserts `ProofDue` on the request that reaches a handler with `fresh == true`. So `due` is always `None` once these handlers execute, and the `replaces_app_secret`/`signed_in` branches are dead code. I confirmed this by reading door/checks.rs `step()`/`forward()` together with the two rule entries; I did not find a path where `due` is ever `Some` here.

Where: crates/local-brain-server/src/routes_gateway.rs (save_oauth_app, oauth_start) together with crates/local-brain-server/src/door/rules.rs (`owner("/api/oauth/apps").fresh()`, `done("/api/oauth/{provider}/start").fresh()`) and door/checks.rs (`step`, `forward`)

Harm: None today — the route-level `.fresh()` rule already blocks any non-fresh write to these two paths before the handler runs, so a stolen session cookie that isn't fresh still cannot replace an OAuth app's client secret or restart a connected sign-in. The risk is latent: if someone later removes `.fresh()` from either rule (believing the handler's own check already covers it), the protection silently disappears with no test to catch it, since the handler code still compiles and looks like it is checking something.

Repair (first agent): Either delete the now-dead `due`/`replaces_app_secret`/`signed_in` guard clauses from the two handlers (since rules.rs already enforces freshness) and add a comment pointing at the rule, or keep the handler check as the single source of truth and remove `.fresh()` from rules.rs for these two paths instead — not both. Add a door-level test that posts to `/api/oauth/apps` and `/api/oauth/{provider}/start` with a stale (non-fresh) session and asserts a 401/403 'needs_proof' refusal, so either implementation stays covered.

Second agent: Only one narrow part holds. On a server the two `due.is_some()` branches are never reached. On my box, after making my own sessions 11 minutes old in its database, POST /api/oauth/apps (Ana, both replacing a secret and a first registration) and POST /api/oauth/github/start (Ben) each got 403 {"detail":"Confirm that it is you first, in the Mercury window.","proof":"make this change"}. That is the door's words, not the handler's 'replace a stored key'. Variants did not get round it: /api/oauth/app%73 gave 405; /api/oauth/apps/, /github/%73tart and /github/start/ gave 404.

The claim itself is wrong, shown by reading (not run, since it is the Mac path):
(1) These handlers are shared with the Mac app. crew/launch.rs:242 wraps build_router (which is api_router, lib.rs:259) in behind_sign_in, which applies guard::check_vault (crew/mod.rs:375-376).
(2) check_vault calls identity::gate (crew/guard.rs:188).
(3) may_replace (crew/identity.rs:71-77) lists POST /api/oauth/apps and /api/oauth/{p}/start.
(4) When the Mac's proof is due (proof.rs:58-59), gate inserts ProofDue (identity.rs:97) and passes the request to the handler.
So on a Mac these two branches are what asks for Touch ID or the password before an OAuth client secret is replaced or a connected sign-in restarted. The report missed this second place that inserts ProofDue.

The latent risk is also wrong. If `.fresh()` were removed from either rule, step() would return None and forward() would insert ProofDue for a session that is not fresh (checks.rs:269-270). The handler check would then start refusing the replacement or restart. The protection would not vanish; only first-time registration or first-time sign-in would open to an old session. It is true that no test pins `.fresh()` on these two rows: tests/rules.rs checks identity::sensitive, not may_replace.

Repair (second agent): Change no behaviour. Do not apply the first proposed repair: deleting the due/replaces_app_secret/signed_in clauses would remove the Mac's identity proof on both routes. The second (dropping `.fresh()`) would weaken the server for first-time registration and sign-in. Optional only: a one-line comment in the two handlers saying the check serves the Mac (identity::gate) while the server's door rule refuses earlier, and a door test that posts to both paths after let_pass(11 * 60_000) and expects 403 with a `proof` field, to pin the two `.fresh()` rows. crates/local-brain-server/src/routes_gateway.rs:571-594 (handlers, correct as written); crew/identity.rs:71-97, crew/guard.rs:188 and crew/launch.rs:242 (the Mac path that makes them live); door/rules.rs:226-227 and door/checks.rs:251-270 (the server path)
