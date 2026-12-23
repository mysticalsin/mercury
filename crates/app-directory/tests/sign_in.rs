//! OAuth against a vendor on this computer.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use app_directory::http::{Http, Limits};
use app_directory::*;
use common::*;

static EMPTY: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();

#[tokio::test]
async fn connect_registers_signs_in_and_works() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let sign_in = opened(
        apps.connect("me", "Acme Desk", "mcp", &values(&[]))
            .await
            .unwrap(),
    );

    let url = url::Url::parse(&sign_in.url).unwrap();
    let query: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!(query["code_challenge_method"], "S256");
    assert_eq!(query["resource"], format!("{}/mcp", vendor.base));
    assert_eq!(query["scope"], "tools offline_access");
    assert!(query["state"].len() >= 32);
    let wish = vendor.mock().registered[0].clone();
    assert_eq!(wish["application_type"], "native");
    assert_eq!(wish["token_endpoint_auth_method"], "none");
    assert!(
        wish["redirect_uris"][0]
            .as_str()
            .unwrap()
            .starts_with("http://127.0.0.1:")
    );

    let (status, page) = browse(&sign_in.url).await;
    assert_eq!(status, 200);
    assert!(page.contains("close this tab"));
    let connection = apps.finish("me", &sign_in.id).await.unwrap();
    assert_eq!(
        (
            connection.status,
            connection.handle.as_str(),
            connection.scopes.as_slice()
        ),
        (Status::Connected, "acme_desk", &["tools".to_string()][..])
    );
    assert!(connection.checked.is_some());
    let sent = vendor.mock().token_requests[0].1.clone();
    assert_eq!(sent["resource"], format!("{}/mcp", vendor.base));

    let reply = apps
        .call(
            "me",
            &connection.id,
            "acme_desk__look",
            &serde_json::json!({ "text": "hi" }),
        )
        .await
        .unwrap();
    assert!(reply.content.contains("look") && !reply.is_error);
}

#[tokio::test]
async fn nothing_secret_is_written_in_clear_text() {
    use std::os::unix::fs::PermissionsExt;
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    signed_in(&apps, "mcp").await;
    apps.connect("me", "Acme Desk", "key", &values(&[("token", KEY)]))
        .await
        .unwrap();
    let mut files = 0;
    for file in std::fs::read_dir(dir.path().join(".rain/connections")).unwrap() {
        let file = file.unwrap();
        let text = std::fs::read_to_string(file.path()).unwrap();
        assert!(
            !text.contains("access-token")
                && !text.contains("refresh-token")
                && !text.contains(KEY),
            "{text}"
        );
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        files += 1;
    }
    assert_eq!(files, 2);
    let shown = serde_json::to_string(&apps.list("me")).unwrap();
    assert!(
        !shown.contains("access-token") && !shown.contains(KEY) && !shown.contains("rain-lock")
    );
}

#[tokio::test]
async fn a_verifier_that_does_not_match_is_refused() {
    let vendor = Vendor::start(Era::Modern).await;
    vendor.mock().wrong_challenge = true;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let sign_in = opened(
        apps.connect("me", "Acme Desk", "mcp", &values(&[]))
            .await
            .unwrap(),
    );
    browse(&sign_in.url).await;
    assert_eq!(
        apps.finish("me", &sign_in.id).await.unwrap_err(),
        Error::SignIn("Acme Desk".into())
    );
    assert!(apps.list("me").is_empty());
}

#[tokio::test]
async fn a_forged_answer_does_not_end_or_complete_the_sign_in() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let sign_in = opened(
        apps.connect("me", "Acme Desk", "mcp", &values(&[]))
            .await
            .unwrap(),
    );
    let redirect = vendor.mock().registered[0]["redirect_uris"][0]
        .as_str()
        .unwrap()
        .to_string();
    for forged in [
        "?code=stolen",
        "?code=stolen&state=guess",
        "?error=access_denied&state=",
    ] {
        assert_eq!(browse(&format!("{redirect}{forged}")).await.0, 400);
    }
    assert_eq!(
        browse(&redirect.replace("/callback", "/other")).await.0,
        400
    );
    // A connection that stays silent must not hold the real one up.
    let _idle = tokio::net::TcpStream::connect(url::Url::parse(&redirect).unwrap().authority())
        .await
        .unwrap();
    let started = std::time::Instant::now();
    browse(&sign_in.url).await;
    assert!(apps.finish("me", &sign_in.id).await.is_ok());
    assert!(started.elapsed().as_secs() < 5);
}

#[tokio::test]
async fn an_answer_from_another_sign_in_service_is_refused() {
    let vendor = Vendor::start(Era::Modern).await;
    vendor.mock().sends_issuer = Some("https://evil.example".into());
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let sign_in = opened(
        apps.connect("me", "Acme Desk", "mcp", &values(&[]))
            .await
            .unwrap(),
    );
    browse(&sign_in.url).await;
    assert!(matches!(
        apps.finish("me", &sign_in.id).await,
        Err(Error::Refused(_))
    ));
    assert!(
        vendor.mock().token_requests.is_empty(),
        "the code must not leave this computer"
    );
}

#[tokio::test]
async fn unsafe_metadata_stops_the_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    type Break = fn(&mut Mock);
    let cases: [(&str, Break); 4] = [
        ("PKCE", |m| m.pkce_methods = vec!["plain"]),
        ("different sign-in service", |m| {
            m.issuer = Some("https://evil.example".into())
        }),
        ("another address", |m| {
            m.resource = Some("https://evil.example/mcp".into())
        }),
        ("register themselves", |m| m.no_registration = true),
    ];
    for (words, change) in cases {
        let vendor = Vendor::start(Era::Modern).await;
        change(&mut vendor.mock());
        let error = vendor
            .apps(dir.path())
            .connect("me", "Acme Desk", "mcp", &values(&[]))
            .await
            .unwrap_err();
        assert!(error.to_string().contains(words), "{words}: {error}");
        assert!(vendor.mock().registered.is_empty());
    }
}

#[tokio::test]
async fn metadata_of_a_neighbour_on_the_same_host_is_refused() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let nothing = values(&[]);
    let connect = || apps.connect("me", "Acme Desk", "mcp", &nothing);
    // A token issued for the neighbour would end up at this server.
    for neighbour in ["/neighbour/mcp", "/mc", "/mcp/deeper"] {
        vendor.mock().resource = Some(format!("{}{neighbour}", vendor.base));
        let error = connect().await.unwrap_err();
        assert!(error.to_string().contains("another address"), "{error}");
    }
    assert!(vendor.mock().registered.is_empty());
    // A server may describe its whole host.
    vendor.mock().resource = Some(vendor.base.clone());
    opened(connect().await.unwrap());
}

#[tokio::test]
async fn a_remote_server_cannot_point_the_sign_in_at_this_computer() {
    let vendor = Vendor::start(Era::Modern).await;
    let http = Http::new("test", Limits::new(3, 100_000)).unwrap();
    // The metadata address comes from the server's own refusal, so it is untrusted.
    let server = url::Url::parse("https://example.com/mcp").unwrap();
    for place in [
        format!("{}/.well-known/oauth-protected-resource/mcp", vendor.base),
        "https://10.0.0.1/meta".into(),
        "http://169.254.169.254/".into(),
    ] {
        let error = oauth::discover(
            &http,
            &server,
            &format!("Bearer resource_metadata=\"{place}\""),
        )
        .await
        .unwrap_err();
        assert!(matches!(error, Error::Refused(_)), "{error}");
    }
    assert!(vendor.mock().seen.is_empty());
}

#[tokio::test]
async fn servers_that_only_know_localhost_get_localhost() {
    let vendor = Vendor::start(Era::Modern).await;
    vendor.mock().localhost_only = true;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    signed_in(&apps, "mcp").await;
    assert!(
        vendor.mock().registered[0]["redirect_uris"][0]
            .as_str()
            .unwrap()
            .starts_with("http://localhost:")
    );
}

#[tokio::test]
async fn an_expired_token_is_renewed_once_and_rotated() {
    let vendor = Vendor::start(Era::Modern).await;
    vendor.mock().expires_in = 1;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = signed_in(&apps, "mcp").await;
    vendor.mock().expires_in = 3600;
    // Ten calls at once share one renewal. A second use of the old token would end everything.
    let id = &connection.id;
    let input = serde_json::json!({});
    let replies =
        futures::future::join_all((0..10).map(|_| apps.call("me", id, "acme_desk__look", &input)))
            .await;
    assert!(replies.iter().all(Result::is_ok), "{replies:?}");
    assert_eq!(vendor.mock().refreshes, 1);
    assert_eq!(
        vendor.mock().token_requests[1].1["resource"],
        format!("{}/mcp", vendor.base)
    );
    // The rotated token was stored: a new process keeps working.
    vendor.mock().access.clear();
    let later = vendor.apps(dir.path());
    assert!(
        later
            .call("me", id, "acme_desk__look", &input)
            .await
            .is_ok()
    );
    assert_eq!(vendor.mock().refreshes, 2);
}

#[tokio::test]
async fn revoked_access_asks_for_a_new_sign_in() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = signed_in(&apps, "mcp").await;
    vendor.revoke_all();
    let error = apps
        .call(
            "me",
            &connection.id,
            "acme_desk__look",
            &serde_json::json!({}),
        )
        .await
        .unwrap_err();
    assert_eq!(error, Error::SignIn("Acme Desk".into()));
    let now = apps.get("me", &connection.id).unwrap();
    assert_eq!(now.status, Status::NeedsSignIn);
    assert_eq!(
        now.error.unwrap(),
        "Acme Desk no longer accepts this sign-in. Connect it again."
    );
    assert_eq!(
        apps.check("me", &connection.id).await.unwrap().status,
        Status::NeedsSignIn
    );

    let sign_in = opened(
        apps.reconnect("me", &connection.id, &values(&[]))
            .await
            .unwrap(),
    );
    browse(&sign_in.url).await;
    let again = apps.finish("me", &sign_in.id).await.unwrap();
    assert_eq!(
        (again.id.as_str(), again.status, again.handle.as_str()),
        (connection.id.as_str(), Status::Connected, "acme_desk")
    );
    assert_eq!(apps.list("me").len(), 1);
}

#[tokio::test]
async fn a_server_that_lists_tools_to_anyone_is_proven_with_a_call() {
    let vendor = Vendor::start(Era::Modern).await;
    vendor.mock().lists_to_anyone = true;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = signed_in(&apps, "called").await;
    assert_eq!(connection.status, Status::Connected);
    vendor.revoke_all();
    let after = apps.check("me", &connection.id).await.unwrap();
    assert_eq!(after.status, Status::NeedsSignIn);
}

#[tokio::test]
async fn a_renamed_tool_does_not_stop_people_from_signing_in() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = signed_in(&apps, "renamed").await;
    assert_eq!(connection.status, Status::Connected);
}

#[tokio::test]
async fn missing_permissions_are_requested_at_the_next_sign_in() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = signed_in(&apps, "mcp").await;
    vendor.mock().scope_missing = true;
    assert!(matches!(
        apps.call(
            "me",
            &connection.id,
            "acme_desk__look",
            &serde_json::json!({})
        )
        .await,
        Err(Error::SignIn(_))
    ));
    assert_eq!(
        vendor.mock().refreshes,
        0,
        "a renewed token has the same permissions"
    );
    assert_eq!(
        apps.get("me", &connection.id).unwrap().scopes,
        ["tools", "admin"]
    );
    let sign_in = opened(
        apps.reconnect("me", &connection.id, &values(&[]))
            .await
            .unwrap(),
    );
    assert!(sign_in.url.contains("scope=tools+admin"), "{}", sign_in.url);
}

#[tokio::test]
async fn disconnect_revokes_and_deletes() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = signed_in(&apps, "mcp").await;
    let done = apps.disconnect("me", &connection.id).await.unwrap();
    assert!(done.revoked);
    assert_eq!(vendor.mock().revoked.len(), 2);
    assert!(vendor.mock().access.is_empty() && vendor.mock().refresh.is_empty());
    assert!(apps.list("me").is_empty());
    assert_eq!(
        std::fs::read_dir(dir.path().join(".rain/connections"))
            .unwrap()
            .count(),
        0
    );
    assert_eq!(apps.get("me", &connection.id).unwrap_err(), Error::Missing);

    // A key has nothing to revoke, so the person learns where to remove it.
    let key = connected(
        apps.connect("me", "Acme Desk", "key", &values(&[("token", KEY)]))
            .await
            .unwrap(),
    );
    let done = apps.disconnect("me", &key.id).await.unwrap();
    assert_eq!(
        (done.revoked, done.manage.as_deref()),
        (false, Some("https://example.com/keys"))
    );
}

#[tokio::test]
async fn an_own_client_uses_its_secret_and_its_fixed_address() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = signed_in(&apps, "own").await;
    assert_eq!(connection.account.as_deref(), Some("Ada"));
    let sent = vendor.mock().token_requests[0].1.clone();
    assert_eq!(
        (sent["client_id"].as_str(), sent["client_secret"].as_str()),
        ("own", "own-secret")
    );
    assert!(sent["redirect_uri"].starts_with("http://localhost:"));
    assert!(vendor.mock().registered.is_empty());
    // A renewal needs the same proof.
    vendor.mock().access.clear();
    let answer = apps
        .request("me", &connection.id, "GET", "/me", &values(&[]), None)
        .await
        .unwrap();
    assert_eq!(answer.status, 200);
    assert_eq!(
        vendor.mock().token_requests[1].1["client_secret"],
        "own-secret"
    );
    assert!(apps.disconnect("me", &connection.id).await.unwrap().revoked);
}

#[tokio::test]
async fn client_credentials_are_exchanged_and_renewed() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let wrong = apps
        .connect(
            "me",
            "Acme Desk",
            "client",
            &values(&[("client_id", "own"), ("client_secret", "nope")]),
        )
        .await;
    assert_eq!(wrong.unwrap_err(), Error::SignIn("Acme Desk".into()));
    let connection = connected(
        apps.connect(
            "me",
            "Acme Desk",
            "client",
            &values(&[("client_id", "own"), ("client_secret", "own-secret")]),
        )
        .await
        .unwrap(),
    );
    vendor.mock().access.clear();
    assert_eq!(
        apps.request("me", &connection.id, "GET", "/me", &values(&[]), None)
            .await
            .unwrap()
            .status,
        200
    );
    assert_eq!(
        apps.get("me", &connection.id).unwrap().status,
        Status::Connected
    );
}

#[tokio::test]
async fn an_exchanged_token_can_travel_in_the_vendors_own_header() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = connected(
        apps.connect(
            "me",
            "Acme Desk",
            "client_header",
            &values(&[("client_id", "own"), ("client_secret", "own-secret")]),
        )
        .await
        .unwrap(),
    );
    assert_eq!(connection.account.as_deref(), Some("Ada"));
    let (_, headers, _) = vendor.mock().seen.last().unwrap().clone();
    assert!(
        headers["x-access"]
            .to_str()
            .unwrap()
            .starts_with("access-token")
    );
    assert!(headers.get("authorization").is_none());
}

#[tokio::test]
async fn a_disconnect_waits_for_a_renewal_and_ends_what_it_brought() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = signed_in(&apps, "mcp").await;
    {
        let mut mock = vendor.mock();
        mock.access.clear();
        mock.token_delay = 400;
    }
    let input = serde_json::json!({});
    let call = apps.call("me", &connection.id, "acme_desk__look", &input);
    let disconnect = async {
        let started = std::time::Instant::now();
        while vendor.mock().refreshes == 0 {
            assert!(started.elapsed().as_secs() < 10, "no renewal");
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        apps.disconnect("me", &connection.id).await
    };
    let (_, done) = tokio::join!(call, disconnect);
    assert!(done.unwrap().revoked);
    let mock = vendor.mock();
    assert!(
        mock.access.is_empty() && mock.refresh.is_empty(),
        "{:?} {:?}",
        mock.access,
        mock.refresh
    );
    assert_eq!(
        std::fs::read_dir(dir.path().join(".rain/connections"))
            .unwrap()
            .count(),
        0
    );
}

#[tokio::test]
async fn a_sign_in_that_cannot_be_stored_leaves_no_access_behind() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = signed_in(&apps, "mcp").await;
    let sign_in = opened(
        apps.reconnect("me", &connection.id, &values(&[]))
            .await
            .unwrap(),
    );
    apps.disconnect("me", &connection.id).await.unwrap();
    browse(&sign_in.url).await;
    assert_eq!(
        apps.finish("me", &sign_in.id).await.unwrap_err(),
        Error::Missing
    );
    let mock = vendor.mock();
    assert_eq!(mock.token_requests.len(), 2);
    assert!(mock.access.is_empty() && mock.refresh.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn connections_made_at_the_same_moment_keep_apart() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let made = (0..24).map(|_| {
        let apps = apps.clone();
        tokio::spawn(async move {
            connected(
                apps.connect("me", "Acme Desk", "key", &values(&[("token", KEY)]))
                    .await
                    .unwrap(),
            )
            .handle
        })
    });
    let handles: std::collections::BTreeSet<String> = futures::future::join_all(made)
        .await
        .into_iter()
        .map(|made| made.unwrap())
        .collect();
    assert_eq!(handles.len(), 24, "{handles:?}");
}

#[tokio::test]
async fn a_sign_in_can_be_cancelled_and_belongs_to_its_owner() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let first = opened(
        apps.connect("me", "Acme Desk", "mcp", &values(&[]))
            .await
            .unwrap(),
    );
    assert_eq!(
        apps.finish("someone else", &first.id).await.unwrap_err(),
        Error::Missing
    );
    assert_eq!(
        apps.cancel("someone else", &first.id).await.unwrap_err(),
        Error::Missing
    );
    // Starting over replaces the first page.
    let second = opened(
        apps.connect("me", "Acme Desk", "mcp", &values(&[]))
            .await
            .unwrap(),
    );
    assert_eq!(
        apps.finish("me", &first.id).await.unwrap_err(),
        Error::Missing
    );
    let redirect = vendor.mock().registered[1]["redirect_uris"][0]
        .as_str()
        .unwrap()
        .to_string();
    apps.cancel("me", &second.id).await.unwrap();
    assert!(
        tokio::net::TcpStream::connect(url::Url::parse(&redirect).unwrap().authority())
            .await
            .is_err(),
        "the port is free again"
    );
}

#[tokio::test]
async fn a_sign_in_someone_waits_for_can_still_be_cancelled_or_replaced() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let own = values(&[("client_id", "own"), ("client_secret", "own-secret")]);
    let wait = |sign_in: &SignIn| {
        let (apps, id) = (apps.clone(), sign_in.id.clone());
        tokio::spawn(async move { apps.finish("me", &id).await })
    };
    let first = opened(
        apps.connect("me", "Acme Desk", "fixed", &own)
            .await
            .unwrap(),
    );
    let first = wait(&first);
    tokio::task::yield_now().await;
    // The person closed the page and presses Connect again. The vendor only knows this one port.
    let second = opened(
        apps.connect("me", "Acme Desk", "fixed", &own)
            .await
            .unwrap(),
    );
    let ended = first.await.unwrap().unwrap_err();
    assert!(ended.to_string().contains("cancelled"), "{ended}");
    let waiting = wait(&second);
    tokio::task::yield_now().await;
    // Another app with the same port under its other name.
    let third = opened(
        apps.connect("me", "Other Desk", "fixed_too", &own)
            .await
            .unwrap(),
    );
    assert!(waiting.await.unwrap().is_err());
    let waiting = wait(&third);
    tokio::task::yield_now().await;
    apps.cancel("me", &third.id).await.unwrap();
    assert!(waiting.await.unwrap().is_err());
    // Two windows may wait for the same sign-in.
    let last = opened(
        apps.connect("me", "Other Desk", "fixed_too", &own)
            .await
            .unwrap(),
    );
    let both = (wait(&last), wait(&last));
    tokio::task::yield_now().await;
    browse(&last.url).await;
    assert!(both.0.await.unwrap().is_ok() && both.1.await.unwrap().is_ok());
    assert_eq!(apps.list("me").len(), 1);
}

#[tokio::test]
async fn a_renewal_ends_well_when_the_caller_gives_up() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = signed_in(&apps, "mcp").await;
    {
        let mut mock = vendor.mock();
        mock.access.clear();
        mock.token_delay = 300;
    }
    let input = serde_json::json!({});
    let call = || apps.call("me", &connection.id, "acme_desk__look", &input);
    let renewing = async {
        while vendor.mock().refreshes == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    };
    // Someone stops the run after the vendor replaced the token and before Mercury stored the new one.
    tokio::select! {
        _ = call() => panic!("too early"),
        () = renewing => {}
    }
    call().await.unwrap();
    assert_eq!(vendor.mock().refreshes, 1);
}

#[tokio::test]
async fn a_server_that_asks_for_a_sign_in_late_gets_one() {
    let vendor = Vendor::start(Era::Modern).await;
    vendor.mock().asks_late = true;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let address = format!("{}/mcp", vendor.base);
    let connection = connected(apps.add_server("me", "Near", &address, None).await.unwrap());
    let input = serde_json::json!({});
    let call = || apps.call("me", &connection.id, "near__look", &input);
    assert_eq!(call().await.unwrap_err(), Error::SignIn("Near".into()));
    let again = || apps.reconnect("me", &connection.id, &EMPTY);
    let sign_in = opened(again().await.unwrap());
    browse(&sign_in.url).await;
    let signed = apps.finish("me", &sign_in.id).await.unwrap();
    assert_eq!(
        (&signed.id, signed.status),
        (&connection.id, Status::Connected)
    );
    call().await.unwrap();
    // The next one goes to the sign-in as well.
    vendor.revoke_all();
    assert!(call().await.is_err());
    opened(again().await.unwrap());
}

#[tokio::test]
async fn on_device_only_refuses_every_remote_way_in() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let on = Arc::new(AtomicBool::new(true));
    let mut settings = Settings::new(dir.path(), {
        let on = on.clone();
        move || on.load(Ordering::Relaxed)
    });
    settings.catalog = Catalog::built_in().clone();
    let apps = Apps::open(settings).unwrap();
    assert_eq!(
        apps.connect("me", "Linear", "sign-in", &values(&[]))
            .await
            .unwrap_err(),
        Error::OnDeviceOnly("Linear".into())
    );
    assert_eq!(
        apps.connect("me", "GitHub", "token", &values(&[("token", "x")]))
            .await
            .unwrap_err(),
        Error::OnDeviceOnly("GitHub".into())
    );
    assert_eq!(
        apps.add_server("me", "Far", "https://example.com/mcp", None)
            .await
            .unwrap_err(),
        Error::OnDeviceOnly("Far".into())
    );
    // This computer is not remote.
    vendor.mock().open = true;
    assert!(
        apps.add_server("me", "Near", &format!("{}/mcp", vendor.base), None)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn on_device_only_keeps_a_local_server_from_signing_in_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    for elsewhere in [
        "authorization_servers",
        "registration_endpoint",
        "authorization_endpoint",
        "token_endpoint",
    ] {
        let vendor = Vendor::start(Era::Modern).await;
        vendor.mock().elsewhere = Some(elsewhere);
        let apps = vendor.apps_with(dir.path(), Arc::new(AtomicBool::new(true)));
        let address = format!("{}/mcp", vendor.base);
        let error = match apps.add_server("me", "Near", &address, None).await {
            Err(error) => error,
            Ok(started) => {
                let sign_in = opened(started);
                assert!(sign_in.url.starts_with(&vendor.base), "{elsewhere}");
                browse(&sign_in.url).await;
                apps.finish("me", &sign_in.id).await.unwrap_err()
            }
        };
        assert!(
            matches!(error, Error::OnDeviceOnly(_)),
            "{elsewhere}: {error}"
        );
    }
}

/// Sign-in against the example server in the official TypeScript SDK, which accepts only tokens issued for its own address.
/// `npm install @modelcontextprotocol/sdk`, then set REFERENCE_SIGN_IN to dist/esm/examples/server/simpleStreamableHttp.js.
#[tokio::test]
#[ignore = "needs the published reference server"]
async fn the_reference_sign_in_works() {
    let script = std::env::var("REFERENCE_SIGN_IN").expect("REFERENCE_SIGN_IN");
    let free = || {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    };
    let (port, auth) = (free(), free());
    let mut server = tokio::process::Command::new("node")
        .args([script.as_str(), "--oauth", "--oauth-strict"])
        .env("MCP_PORT", port.to_string())
        .env("MCP_AUTH_PORT", auth.to_string())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    for port in [port, auth] {
        while tokio::net::TcpStream::connect(("localhost", port))
            .await
            .is_err()
        {
            assert!(server.try_wait().unwrap().is_none(), "the server stopped");
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let apps = Apps::open(Settings::new(dir.path(), || true)).unwrap();
    let sign_in = opened(
        apps.add_server(
            "me",
            "Reference",
            &format!("http://localhost:{port}/mcp"),
            None,
        )
        .await
        .unwrap(),
    );
    assert_eq!(browse(&sign_in.url).await.0, 200);
    let connection = apps.finish("me", &sign_in.id).await.unwrap();
    let hello = apps
        .call(
            "me",
            &connection.id,
            "reference__greet",
            &serde_json::json!({ "name": "Ada" }),
        )
        .await
        .unwrap();
    assert!(hello.content.contains("Ada"), "{}", hello.content);
    assert_eq!(
        apps.check("me", &connection.id).await.unwrap().status,
        Status::Connected
    );
}

#[tokio::test]
async fn a_new_sign_in_without_a_refresh_token_keeps_nothing_of_the_old_one() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = signed_in(&apps, "mcp").await;
    vendor.mock().no_refresh = true;
    let again = apps.reconnect("me", &connection.id, &values(&[])).await.unwrap();
    let Started::SignIn(sign_in) = again else {
        panic!("signs in in the browser");
    };
    browse(&sign_in.url).await;
    apps.finish("me", &sign_in.id).await.unwrap();
    vendor.mock().access.clear();
    let failed = apps.call("me", &connection.id, "acme_desk__look", &serde_json::json!({})).await;
    assert!(matches!(failed, Err(Error::SignIn(_))), "{failed:?}");
    assert_eq!(vendor.mock().refreshes, 0);
}
