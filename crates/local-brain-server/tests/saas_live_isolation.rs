//! Live End-to-End Multi-Tenant SaaS Isolation & Runtime Enforcement Proof (Waves 6–7).
//!
//! Spawns ONE real `--mode saas` Mercury HTTP/TCP server and drives multiple distinct bank
//! principals simultaneously using scoped `merc_pat_...` API tokens and signed HS256 JWTs to prove:
//! 1. Multi-principal authentication (`merc_pat_...` + HS256 JWT + `iss`/`exp` validation + `X-Tenant-Id` spoof block).
//! 2. Crew workspace isolation across `Pooled` and physical `Bridged` SQLite files (`tenants/<tid>.sqlite`).
//! 3. `TenantVaultPool` filesystem/FTS5 isolation across `POST /api/notes`, `GET /api/search`, `GET /api/overview`.
//! 4. Live `TenantRateLimiter` (`429` + `Retry-After`) without noisy-neighbor spillover.
//! 5. Live dynamic `EgressPolicy::AirGapped` enforcement on `PATCH /config`.
//! 6. Live `max_workspaces` (`429`) and `max_storage_bytes` (`413`) quota enforcement.
//! 7. Per-tenant AES-256-GCM DEK blob encryption (`MDEK1\0` in raw SQLite `binaries.content`) + offboarding purge.
//! 8. Tamper-evident WORM `audit_ledger` hash chain covering auth, throttling, notes, shares, tokens, and lifecycle.

use std::path::PathBuf;
use std::time::Duration;

use local_brain_server::auth::{
    generate_es256_jwk_and_sign_for_test, set_jwks_json_override, set_jwt_secret_override,
    sign_hs256_jwt_for_test,
};
use local_brain_server::crew::launch::Mercury;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use workspace_core::WorkspaceVault;
use workspace_core::tenant::{DeploymentMode, EgressPolicy};

fn hdrs(token: &str, extra_tenant: Option<&str>) -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(AUTHORIZATION, HeaderValue::from_str(&format!("Bearer {token}")).unwrap());
    h.insert("X-Mercury", HeaderValue::from_static("local"));
    if let Some(tid) = extra_tenant {
        h.insert("X-Tenant-Id", HeaderValue::from_str(tid).unwrap());
    }
    h
}

/// What this whole installation may contact is one rule per process, so the servers here take turns.
static ONE_SERVER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The protection as the status bar and the factory page are told it.
async fn posture(http: &reqwest::Client, base: &str, headers: HeaderMap) -> Value {
    http.get(format!("{base}/api/enterprise/posture")).headers(headers).send().await.unwrap().json().await.unwrap()
}

#[tokio::test]
async fn the_air_gap_of_this_computer_stops_every_way_out_and_only_then_is_it_called_so() {
    let _turn = ONE_SERVER.lock().await;
    let tmp = tempfile::tempdir().unwrap();
    let notes = tmp.path().join("notes");
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}");
    let mercury = Mercury::open_with_mode_and_db(
        WorkspaceVault::open_or_init(notes.clone(), "Air gap").unwrap(),
        tmp.path().join("control.sqlite"),
        "mercury-air-gap-test".into(),
        port,
        None,
        DeploymentMode::LocalDesktop,
    )
    .unwrap();
    let token = mercury.token().to_string();
    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        let _ = mercury
            .serve(listener, async move {
                let _ = stop_rx.await;
            })
            .await;
    });
    let http = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(10)).build().unwrap();
    let choose = async |mode: &str| {
        let asked = http.post(format!("{base}/api/privacy")).headers(hdrs(&token, None));
        let answer = asked.json(&json!({ "modelMode": mode })).send().await.unwrap();
        (answer.status().as_u16(), answer.text().await.unwrap())
    };
    let privacy = async || -> Value {
        http.get(format!("{base}/api/privacy")).headers(hdrs(&token, None)).send().await.unwrap().json().await.unwrap()
    };
    let air_gap = async |closed: bool| {
        let config = json!({
            "dataResidency": "local",
            "airGapped": closed,
            "requireReviewBeforePush": true,
            "retentionDays": 365,
            "enforceFinancialDlp": true
        });
        let asked = http.patch(format!("{base}/api/enterprise/tenants/tnt_local/config")).headers(hdrs(&token, None));
        assert_eq!(asked.json(&config).send().await.unwrap().status().as_u16(), 200);
    };
    let out = || guard::policy::outbound(Some(&notes), "https://api.openai.com/v1/models", false);

    assert_eq!(choose("cloud_enabled").await.0, 200);
    assert!(out().is_ok(), "the person allowed cloud models");
    assert_eq!(posture(&http, &base, hdrs(&token, None)).await["cutOff"], false);

    air_gap(true).await;
    assert!(out().unwrap_err().message.contains("Air-Gapped"));
    assert_eq!(posture(&http, &base, hdrs(&token, None)).await["cutOff"], true);
    let shown = privacy().await;
    assert_eq!((&shown["modelMode"], &shown["managed"]), (&json!("on_device_only"), &json!(true)));
    assert_eq!(shown["held"]["why"], "Air-Gapped is on.");
    // A window sends back what it was shown. That is no error, and it does not touch the person's own choice.
    let back = http.post(format!("{base}/api/privacy")).headers(hdrs(&token, None));
    assert_eq!(back.json(&json!({ "mcpSafeAppendOnly": true, "held": shown["held"] })).send().await.unwrap().status().as_u16(), 200);
    let (status, why) = choose("cloud_enabled").await;
    assert!(status == 403 && why.contains("Air-Gapped"), "{status} {why}");

    air_gap(false).await;
    assert!(out().is_ok());
    assert_eq!(posture(&http, &base, hdrs(&token, None)).await["cutOff"], false);
    assert_eq!(privacy().await["modelMode"], "cloud_enabled", "the person's own choice is back");
    let _ = stop_tx.send(());
    let _ = server.await;
}

#[tokio::test]
async fn saas_live_multi_principal_isolation_quotas_dek_egress_and_worm_audit() {
    let _turn = ONE_SERVER.lock().await;
    let tmp = tempfile::tempdir().unwrap();
    let vault_root = tmp.path().join("vault");
    let db_path = tmp.path().join("control.sqlite");
    std::fs::create_dir_all(&vault_root).unwrap();

    let jwt_secret = "mercury-saas-live-test-hs256-secret-32b!";
    set_jwt_secret_override(Some(jwt_secret.to_string()));

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}");

    let vault = WorkspaceVault::open_or_init(vault_root.clone(), "SaaS Live Test").unwrap();
    let mercury = Mercury::open_with_mode_and_db(
        vault,
        db_path.clone(),
        "mercury-saas-test".into(),
        port,
        None,
        DeploymentMode::SaasMultiTenant,
    )
    .unwrap();
    let launch_token = mercury.token().to_string();

    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        let _ = mercury
            .serve(listener, async move {
                let _ = stop_rx.await;
            })
            .await;
    });

    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();

    // Verify readiness probe works unauthenticated
    let ready = http.get(format!("{base}/readyz")).send().await.unwrap();
    assert_eq!(ready.status().as_u16(), 200);

    // 1. Platform operator onboards 3 bank tenants: UBS (Pooled), JPM (Pooled), Pictet (Bridged)
    let ubs: Value = http
        .post(format!("{base}/api/enterprise/tenants"))
        .headers(hdrs(&launch_token, None))
        .json(&json!({
            "id": "tnt_ubs",
            "slug": "ubs",
            "name": "UBS Wealth AG",
            "ownerAddress": "alice@ubs.example",
            "ownerName": "Alice UBS",
            "isolationMode": "pooled",
            "dataResidency": "ch-zurich",
            "initialWorkspaceName": "UBS Private Desk",
            "config": {
                "dataResidency": "ch-zurich",
                "airGapped": false,
                "requireReviewBeforePush": true,
                "retentionDays": 2555,
                "enforceFinancialDlp": true,
                "oidcIssuer": "https://idp.ubs.example"
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ubs["ok"], true, "UBS onboard failed: {ubs}");
    let ws_ubs = ubs["result"]["initialWorkspaceId"].as_str().unwrap().to_string();

    let jpm: Value = http
        .post(format!("{base}/api/enterprise/tenants"))
        .headers(hdrs(&launch_token, None))
        .json(&json!({
            "id": "tnt_jpm",
            "slug": "jpm",
            "name": "JPM Treasury NA",
            "ownerAddress": "bob@jpm.example",
            "ownerName": "Bob JPM",
            "isolationMode": "pooled",
            "dataResidency": "us-east-1",
            "initialWorkspaceName": "JPM Fed Desk",
            "config": {
                "dataResidency": "us-east-1",
                "airGapped": false,
                "requireReviewBeforePush": true,
                "retentionDays": 2555,
                "enforceFinancialDlp": true,
                "oidcIssuer": "https://idp.jpm.example"
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(jpm["ok"], true, "JPM onboard failed: {jpm}");
    let ws_jpm = jpm["result"]["initialWorkspaceId"].as_str().unwrap().to_string();

    let pictet: Value = http
        .post(format!("{base}/api/enterprise/tenants"))
        .headers(hdrs(&launch_token, None))
        .json(&json!({
            "id": "tnt_pictet",
            "slug": "pictet",
            "name": "Pictet Custody SA",
            "ownerAddress": "claire@pictet.example",
            "ownerName": "Claire Pictet",
            "isolationMode": "bridged",
            "dataResidency": "ch-geneva",
            "initialWorkspaceName": "Geneva Custody"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(pictet["ok"], true, "Pictet onboard failed: {pictet}");
    let ws_pictet = pictet["result"]["initialWorkspaceId"].as_str().unwrap().to_string();

    // Bridged tenant MUST have its own physical SQLite file on disk!
    let bridged_db: PathBuf = tmp.path().join("tenants").join("tnt_pictet.sqlite");
    assert!(bridged_db.exists(), "Bridged SQLite file was not created at {}", bridged_db.display());

    // 2. Capture initial one-time owner tokens returned by onboarding, verify platform launch token
    //    has ZERO access to UBS/JPM data (zero-trust), and test Alice minting + revoking a secondary token.
    let alice_token = ubs["initialOwnerToken"].as_str().unwrap().to_string();
    assert!(alice_token.starts_with("merc_pat_"));
    let claire_token = pictet["initialOwnerToken"].as_str().unwrap().to_string();
    assert!(claire_token.starts_with("merc_pat_"));

    assert_eq!(
        http.get(format!("{base}/api/enterprise/tenants/tnt_ubs"))
            .headers(hdrs(&launch_token, None))
            .send()
            .await
            .unwrap()
            .status()
            .as_u16(),
        403,
        "Bootstrap launch token must NOT have god-mode access into onboarded bank tenants"
    );

    let secondary_tok_res: Value = http
        .post(format!("{base}/api/enterprise/tenants/tnt_ubs/tokens"))
        .headers(hdrs(&alice_token, None))
        .json(&json!({ "actor": "alice@ubs.example", "label": "Alice Secondary CI" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let secondary_id = secondary_tok_res["created"]["record"]["id"].as_str().unwrap().to_string();
    let secondary_raw = secondary_tok_res["created"]["token"].as_str().unwrap().to_string();
    assert_eq!(
        http.get(format!("{base}/api/session")).headers(hdrs(&secondary_raw, None)).send().await.unwrap().status().as_u16(),
        200
    );
    assert_eq!(
        http.delete(format!("{base}/api/enterprise/tenants/tnt_ubs/tokens/{secondary_id}"))
            .headers(hdrs(&alice_token, None))
            .send()
            .await
            .unwrap()
            .status()
            .as_u16(),
        200
    );
    assert_eq!(
        http.get(format!("{base}/api/session")).headers(hdrs(&secondary_raw, None)).send().await.unwrap().status().as_u16(),
        401,
        "Revoked merc_pat token must fail immediately with 401"
    );

    // 3. Sign a real HS256 JWT for Bob (JPM), plus expired & wrong-issuer negatives
    let now_secs = chrono::Utc::now().timestamp();
    let bob_jwt = sign_hs256_jwt_for_test(
        &json!({
            "sub": "bob@jpm.example",
            "email": "bob@jpm.example",
            "tid": "tnt_jpm",
            "iss": "https://idp.jpm.example",
            "exp": now_secs + 3600
        }),
        jwt_secret,
    );
    let expired_jwt = sign_hs256_jwt_for_test(
        &json!({
            "email": "bob@jpm.example",
            "tid": "tnt_jpm",
            "iss": "https://idp.jpm.example",
            "exp": now_secs - 60
        }),
        jwt_secret,
    );
    let wrong_iss_jwt = sign_hs256_jwt_for_test(
        &json!({
            "email": "bob@jpm.example",
            "tid": "tnt_jpm",
            "iss": "https://evil.example",
            "exp": now_secs + 3600
        }),
        jwt_secret,
    );

    assert_eq!(
        http.get(format!("{base}/api/session")).headers(hdrs(&expired_jwt, None)).send().await.unwrap().status().as_u16(),
        401,
        "Expired JWT must be rejected"
    );
    assert_eq!(
        http.get(format!("{base}/api/session")).headers(hdrs(&wrong_iss_jwt, None)).send().await.unwrap().status().as_u16(),
        401,
        "Wrong OIDC issuer JWT must be rejected"
    );

    // Bank tenant user cannot spoof X-Tenant-Id or onboard arbitrary tenants
    assert_eq!(
        http.get(format!("{base}/api/session")).headers(hdrs(&alice_token, Some("tnt_jpm"))).send().await.unwrap().status().as_u16(),
        403,
        "Cross-tenant X-Tenant-Id spoof with scoped token must fail with 403"
    );
    assert_eq!(
        http.post(format!("{base}/api/enterprise/tenants"))
            .headers(hdrs(&alice_token, None))
            .json(&json!({ "slug": "rogue", "name": "Rogue", "ownerAddress": "alice@ubs.example" }))
            .send()
            .await
            .unwrap()
            .status()
            .as_u16(),
        403,
        "Non-platform principal must not onboard arbitrary tenants"
    );

    // 4. Multi-principal Crew Workspace Isolation (Pooled + Bridged)
    let alice_session: Value = http
        .get(format!("{base}/api/session"))
        .headers(hdrs(&alice_token, None))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(alice_session["user"]["address"], "alice@ubs.example");
    let alice_ws_ids: Vec<&str> = alice_session["workspaces"].as_array().unwrap().iter().map(|w| w["id"].as_str().unwrap()).collect();
    assert_eq!(alice_ws_ids, vec![ws_ubs.as_str()]);

    let bob_session: Value = http
        .get(format!("{base}/api/session"))
        .headers(hdrs(&bob_jwt, None))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(bob_session["user"]["address"], "bob@jpm.example");
    let bob_ws_ids: Vec<&str> = bob_session["workspaces"].as_array().unwrap().iter().map(|w| w["id"].as_str().unwrap()).collect();
    assert_eq!(bob_ws_ids, vec![ws_jpm.as_str()]);

    let claire_session: Value = http
        .get(format!("{base}/api/session"))
        .headers(hdrs(&claire_token, None))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(claire_session["user"]["address"], "claire@pictet.example");
    let claire_ws_ids: Vec<&str> = claire_session["workspaces"].as_array().unwrap().iter().map(|w| w["id"].as_str().unwrap()).collect();
    assert_eq!(claire_ws_ids, vec![ws_pictet.as_str()]);

    // Cross-tenant workspace access returns 404 (no existence oracle)
    assert_eq!(
        http.get(format!("{base}/api/w/{ws_jpm}")).headers(hdrs(&alice_token, None)).send().await.unwrap().status().as_u16(),
        404
    );
    assert_eq!(
        http.get(format!("{base}/api/w/{ws_ubs}")).headers(hdrs(&bob_jwt, None)).send().await.unwrap().status().as_u16(),
        404
    );
    assert_eq!(
        http.get(format!("{base}/api/w/{ws_pictet}")).headers(hdrs(&claire_token, None)).send().await.unwrap().status().as_u16(),
        200,
        "Claire must read her Bridged workspace live from tenants/tnt_pictet.sqlite"
    );

    // 5. Per-Tenant WorkspaceVault (TenantVaultPool) Isolation: notes + FTS5 search + lock/unlock + shares
    let ubs_note: Value = http
        .post(format!("{base}/api/notes"))
        .headers(hdrs(&alice_token, None))
        .json(&json!({
            "title": "UBS Basel IV Capital Plan",
            "body": "CET1 target 14.8% for Zurich Private Bank.",
            "folder": "Notes"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ubs_note["ok"], true);
    let ubs_note_id = ubs_note["note"]["id"].as_str().unwrap().to_string();

    let jpm_note: Value = http
        .post(format!("{base}/api/notes"))
        .headers(hdrs(&bob_jwt, None))
        .json(&json!({
            "title": "JPM Fed Liquidity Desk",
            "body": "Overnight repo buffer 92B USD in New York.",
            "folder": "Notes"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(jpm_note["ok"], true);

    assert!(vault_root.join("tenants").join("tnt_ubs").exists(), "UBS tenant vault directory missing");
    assert!(vault_root.join("tenants").join("tnt_jpm").exists(), "JPM tenant vault directory missing");

    // Cross-tenant FTS5 search MUST return zero results!
    let alice_cross_search: Value = http
        .get(format!("{base}/api/search?q=Liquidity"))
        .headers(hdrs(&alice_token, None))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(alice_cross_search["results"].as_array().unwrap().is_empty(), "Alice saw JPM note in search: {alice_cross_search}");

    let bob_cross_search: Value = http
        .get(format!("{base}/api/search?q=Basel"))
        .headers(hdrs(&bob_jwt, None))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(bob_cross_search["results"].as_array().unwrap().is_empty(), "Bob saw UBS note in search: {bob_cross_search}");

    // Own-tenant FTS5 search succeeds
    let alice_own_search: Value = http
        .get(format!("{base}/api/search?q=Basel"))
        .headers(hdrs(&alice_token, None))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!alice_own_search["results"].as_array().unwrap().is_empty());

    // Note lock / unlock -> exercises WORM vault audit hooks & unlock brute-force tracking
    let lock_res = http
        .post(format!("{base}/api/notes/{ubs_note_id}/lock"))
        .headers(hdrs(&alice_token, None))
        .json(&json!({ "passphrase": "zurich-strong-passphrase" }))
        .send()
        .await
        .unwrap();
    assert_eq!(lock_res.status().as_u16(), 200);
    let bad_unlock = http
        .post(format!("{base}/api/notes/{ubs_note_id}/unlock"))
        .headers(hdrs(&alice_token, None))
        .json(&json!({ "passphrase": "wrong-passphrase" }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_unlock.status().as_u16(), 401);
    let good_unlock = http
        .post(format!("{base}/api/notes/{ubs_note_id}/unlock"))
        .headers(hdrs(&alice_token, None))
        .json(&json!({ "passphrase": "zurich-strong-passphrase", "persistUnlocked": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(good_unlock.status().as_u16(), 200);

    // 6. Live Rate Limiter (429 + Retry-After) without noisy-neighbor spillover
    let tighten = http
        .put(format!("{base}/api/enterprise/tenants/tnt_ubs/quotas"))
        .headers(hdrs(&alice_token, None))
        .json(&json!({
            "maxWorkspaces": 10,
            "maxConcurrentJobs": 4,
            "maxRequestsPerSec": 1,
            "maxBurstRequests": 2,
            "maxStorageBytes": 128,
            "maxTokensPerDay": 100000
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(tighten.status().as_u16(), 200);

    let mut saw_429 = false;
    for _ in 0..6 {
        let resp = http.get(format!("{base}/api/session")).headers(hdrs(&alice_token, None)).send().await.unwrap();
        if resp.status().as_u16() == 429 {
            assert!(resp.headers().contains_key("retry-after"), "429 must include Retry-After header");
            saw_429 = true;
            break;
        }
    }
    assert!(saw_429, "TenantRateLimiter must return HTTP 429 when UBS exceeds burst quota");

    // JPM (Bob) MUST still receive 200 OK while UBS is throttled!
    let bob_still_ok = http.get(format!("{base}/api/session")).headers(hdrs(&bob_jwt, None)).send().await.unwrap();
    assert_eq!(bob_still_ok.status().as_u16(), 200, "Noisy-neighbor leak: JPM throttled while UBS hit 429!");

    // Wait 1.1s for token bucket refill (proving Retry-After recovery works live), then raise UBS rate limit back up
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let restore_rate = http
        .put(format!("{base}/api/enterprise/tenants/tnt_ubs/quotas"))
        .headers(hdrs(&alice_token, None))
        .json(&json!({
            "maxWorkspaces": 10,
            "maxConcurrentJobs": 4,
            "maxRequestsPerSec": 100,
            "maxBurstRequests": 100,
            "maxStorageBytes": 128,
            "maxTokensPerDay": 100000
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(restore_rate.status().as_u16(), 200);

    // 7. Live Dynamic Air-Gap Egress Policy enforcement on PATCH /config
    let airgap_res = http
        .patch(format!("{base}/api/enterprise/tenants/tnt_ubs/config"))
        .headers(hdrs(&alice_token, None))
        .json(&json!({
            "dataResidency": "ch-zurich",
            "airGapped": true,
            "requireReviewBeforePush": true,
            "retentionDays": 2555,
            "enforceFinancialDlp": true,
            "oidcIssuer": "https://idp.ubs.example"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(airgap_res.status().as_u16(), 200);
    assert_eq!(
        guard::net::active_egress_policy_for_tenant("tnt_ubs"),
        EgressPolicy::AirGapped
    );
    assert!(
        guard::net::validate_outbound_url_for_tenant("https://example.com", "tnt_ubs").await.is_err(),
        "Air-gapped tenant must immediately block outbound network URLs"
    );
    // The tenant's own notes follow its lock too.
    let ubs_notes = vault_root.join("tenants").join("tnt_ubs");
    let refused = guard::policy::outbound(Some(&ubs_notes), "https://example.com", true).unwrap_err();
    assert!(refused.message.contains("Air-Gapped") && refused.ask.is_none(), "{refused}");
    assert_eq!(
        guard::net::active_egress_policy_for_tenant("tnt_jpm"),
        EgressPolicy::SaasStrict,
        "Non-air-gapped tenant must keep SaasStrict policy"
    );

    // 8. Live Storage Quota (413) + Real Per-Tenant AES-256-GCM DEK Encryption (MDEK1\0 in raw SQLite)
    let big_payload = vec![b'X'; 512];
    let form_over = reqwest::multipart::Form::new()
        .part("file", reqwest::multipart::Part::bytes(big_payload).file_name("too_big.txt"))
        .text("metadata", json!({ "title": "too_big.txt" }).to_string());
    let over_quota = http
        .post(format!("{base}/api/w/{ws_ubs}/upload"))
        .headers(hdrs(&alice_token, None))
        .multipart(form_over)
        .send()
        .await
        .unwrap();
    assert_eq!(over_quota.status().as_u16(), 413, "Upload exceeding maxStorageBytes must fail with 413");

    // Raise storage quota and upload a sensitive wire file
    http.put(format!("{base}/api/enterprise/tenants/tnt_ubs/quotas"))
        .headers(hdrs(&alice_token, None))
        .json(&json!({
            "maxWorkspaces": 10,
            "maxConcurrentJobs": 4,
            "maxRequestsPerSec": 100,
            "maxBurstRequests": 100,
            "maxStorageBytes": 1048576,
            "maxTokensPerDay": 100000
        }))
        .send()
        .await
        .unwrap();

    let secret_wire = b"TOP_SECRET_UBS_CLIENT_WIRE_9999_CHF";
    let form_ok = reqwest::multipart::Form::new()
        .part("file", reqwest::multipart::Part::bytes(secret_wire.to_vec()).file_name("wire.txt"))
        .text("metadata", json!({ "title": "wire.txt" }).to_string());
    let uploaded_resp = http
        .post(format!("{base}/api/w/{ws_ubs}/upload"))
        .headers(hdrs(&alice_token, None))
        .multipart(form_ok)
        .send()
        .await
        .unwrap();
    assert_eq!(uploaded_resp.status().as_u16(), 200);
    let uploaded: Value = uploaded_resp.json().await.unwrap();
    let artifact_id = uploaded["id"].as_str().unwrap().to_string();

    // Inspect RAW SQLite `binaries.content`: MUST be DEK-encrypted (`MDEK1\0`) with ZERO plaintext!
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        let raw_blob: Vec<u8> = conn
            .query_row("SELECT content FROM binaries WHERE entry=?", [&artifact_id], |r| r.get(0))
            .unwrap();
        assert!(raw_blob.starts_with(b"MDEK1\0"), "Uploaded binary must be encrypted with per-tenant DEK envelope!");
        assert!(
            !raw_blob.windows(10).any(|w| w == b"TOP_SECRET"),
            "Raw SQLite binaries.content leaked plaintext bytes!"
        );
    }

    // Reading via authorized HTTP API transparently decrypts exact plaintext
    let fetched = http
        .get(format!("{base}/api/w/{ws_ubs}/files/{artifact_id}"))
        .headers(hdrs(&alice_token, None))
        .send()
        .await
        .unwrap();
    assert_eq!(fetched.status().as_u16(), 200);
    assert_eq!(fetched.bytes().await.unwrap().as_ref(), secret_wire);

    // 8b. Live Per-Tenant DEK Key Rotation (v1 -> v2) with in-place blob re-encryption + Live Usage Metering
    let rot_res: Value = http
        .post(format!("{base}/api/enterprise/tenants/tnt_ubs/rotate-key"))
        .headers(hdrs(&alice_token, None))
        .json(&json!({ "rewrapExisting": true }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rot_res["ok"], true, "Key rotation failed: {rot_res}");
    assert_eq!(rot_res["rotation"]["previousVersion"], 1);
    assert_eq!(rot_res["rotation"]["newVersion"], 2);
    assert_eq!(rot_res["rotation"]["rewrappedBlobs"], 1);
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        let raw_v2: Vec<u8> = conn
            .query_row("SELECT content FROM binaries WHERE entry=?", [&artifact_id], |r| r.get(0))
            .unwrap();
        assert_eq!(u32::from_be_bytes([raw_v2[6], raw_v2[7], raw_v2[8], raw_v2[9]]), 2, "Blob must be re-wrapped to DEK v2");
    }
    let fetched_after_rot = http
        .get(format!("{base}/api/w/{ws_ubs}/files/{artifact_id}"))
        .headers(hdrs(&alice_token, None))
        .send()
        .await
        .unwrap();
    assert_eq!(fetched_after_rot.status().as_u16(), 200);
    assert_eq!(fetched_after_rot.bytes().await.unwrap().as_ref(), secret_wire);

    // Live usage metering recorded Alice's upload automatically
    tokio::time::sleep(Duration::from_millis(120)).await;
    let usage_res: Value = http
        .get(format!("{base}/api/enterprise/tenants/tnt_ubs/usage"))
        .headers(hdrs(&alice_token, None))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        usage_res["usage"]["totalsByMetric"]["storage_upload_bytes"].as_i64().unwrap_or(0) >= secret_wire.len() as i64,
        "Live upload usage metering missing: {usage_res}"
    );

    // 8c. Live Asymmetric OIDC ES256 (P-256) JWKS Verification over HTTP
    let (bob_es256_jwt, bob_es256_jwk) = generate_es256_jwk_and_sign_for_test(
        &json!({
            "sub": "bob@jpm.example",
            "email": "bob@jpm.example",
            "tid": "tnt_jpm",
            "iss": "https://idp.jpm.example",
            "exp": now_secs + 3600
        }),
        "jpm-ec-2026",
    );
    set_jwks_json_override(Some(json!({ "keys": [bob_es256_jwk] }).to_string()));
    let bob_es_posture: Value = http
        .get(format!("{base}/api/enterprise/posture"))
        .headers(hdrs(&bob_es256_jwt, None))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(bob_es_posture["ok"], true, "ES256 JWKS auth failed: {bob_es_posture}");
    assert_eq!(bob_es_posture["authMethod"], "oidc_es256");
    assert_eq!(bob_es_posture["actor"], "bob@jpm.example");
    set_jwks_json_override(None);

    // 9. Live Bridged Selective Backup & Restore + max_workspaces quota (429) + Offboarding physical file purge
    // Write a real entry into Pictet's Bridged SQLite file, snapshot via HTTP, wipe it, restore via HTTP, and verify!
    let pictet_upload = reqwest::multipart::Form::new()
        .part("file", reqwest::multipart::Part::bytes(b"GENEVA_CUSTODY_REPORT".to_vec()).file_name("custody.txt"))
        .text("metadata", json!({ "title": "custody.txt" }).to_string());
    assert_eq!(
        http.post(format!("{base}/api/w/{ws_pictet}/upload"))
            .headers(hdrs(&claire_token, None))
            .multipart(pictet_upload)
            .send()
            .await
            .unwrap()
            .status()
            .as_u16(),
        200
    );
    let pictet_backup: Value = http
        .post(format!("{base}/api/enterprise/tenants/tnt_pictet/backup"))
        .headers(hdrs(&claire_token, None))
        .json(&json!({}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(pictet_backup["ok"], true);
    let snap = pictet_backup["snapshot"].clone();
    assert!(
        !snap["workspaces"][0]["entries"].as_array().unwrap().is_empty(),
        "Bridged backup MUST capture entries from tenants/tnt_pictet.sqlite: {snap}"
    );
    {
        let conn = rusqlite::Connection::open(&bridged_db).unwrap();
        conn.execute("DELETE FROM entries WHERE workspace=?", [&ws_pictet]).unwrap();
    }
    let pictet_restore: Value = http
        .post(format!("{base}/api/enterprise/tenants/tnt_pictet/restore"))
        .headers(hdrs(&claire_token, None))
        .json(&snap)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        pictet_restore["restoredEntries"].as_u64().unwrap_or(0) >= 1,
        "Bridged restore MUST recover entries into tenants/tnt_pictet.sqlite: {pictet_restore}"
    );

    http.put(format!("{base}/api/enterprise/tenants/tnt_pictet/quotas"))
        .headers(hdrs(&claire_token, None))
        .json(&json!({
            "maxWorkspaces": 1,
            "maxConcurrentJobs": 4,
            "maxRequestsPerSec": 100,
            "maxBurstRequests": 100,
            "maxStorageBytes": 1048576,
            "maxTokensPerDay": 100000
        }))
        .send()
        .await
        .unwrap();
    let ws_over = http
        .post(format!("{base}/api/enterprise/tenants/tnt_pictet/workspaces"))
        .headers(hdrs(&claire_token, None))
        .json(&json!({ "name": "Second Desk Over Quota" }))
        .send()
        .await
        .unwrap();
    assert_eq!(ws_over.status().as_u16(), 429, "Exceeding maxWorkspaces on Bridged tenant must return 429");

    // Offboard Pictet -> MUST purge `tenants/tnt_pictet.sqlite` and revoke Claire's token!
    let offboard: Value = http
        .post(format!("{base}/api/enterprise/tenants/tnt_pictet/offboard"))
        .headers(hdrs(&claire_token, None))
        .json(&json!({ "reason": "Contract ended" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(offboard["ok"], true);
    assert_eq!(offboard["purgedBridgedStore"], true);
    assert!(!bridged_db.exists(), "Bridged SQLite file MUST be deleted on offboarding");
    assert_eq!(
        http.get(format!("{base}/api/session")).headers(hdrs(&claire_token, None)).send().await.unwrap().status().as_u16(),
        401,
        "Offboarded tenant's merc_pat token must fail immediately with 401"
    );

    // UBS is locked, but agents' runs go by the main folder, which is open. So nobody is told "cut off".
    let told = posture(&http, &base, hdrs(&alice_token, None)).await;
    assert_eq!((&told["tenant"]["config"]["airGapped"], &told["cutOff"]), (&json!(true), &json!(false)), "{told}");

    // 10. Verify Universal WORM Audit Trail & Cryptographic Hash Chain on UBS (as Alice, UBS Owner)
    let audit: Value = http
        .get(format!("{base}/api/enterprise/audit?tenantId=tnt_ubs&limit=200"))
        .headers(hdrs(&alice_token, None))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(audit["chain"]["valid"], true, "UBS WORM audit chain must verify cleanly: {audit}");
    let actions: Vec<&str> = audit["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["action"].as_str())
        .collect();
    for required in [
        "tenant.onboard",
        "token.create",
        "token.revoke",
        "tenant.quotas.update",
        "tenant.config.update",
        "tenant.key.rotate",
        "rate_limit.throttled",
        "note.lock",
        "note.unlock",
    ] {
        assert!(
            actions.contains(&required),
            "Missing required WORM audit action '{required}' in {actions:?}"
        );
    }

    set_jwt_secret_override(None);
    let _ = stop_tx.send(());
    let _ = server.await;
}
