//! MCP over HTTP and over a local program.

mod common;

use std::io::{BufRead, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agent_engine::Risk;
use app_directory::*;
use common::*;
use serde_json::{Value, json};

async fn open_server(era: Era) -> (Vendor, tempfile::TempDir, Arc<Apps>, Connection) {
    let vendor = Vendor::start(era).await;
    vendor.mock().open = true;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = connected(
        apps.add_server("me", "Near", &format!("{}/mcp", vendor.base), None)
            .await
            .unwrap(),
    );
    (vendor, dir, apps, connection)
}

fn methods(vendor: &Vendor) -> Vec<String> {
    vendor.mock().seen.iter().map(|(m, ..)| m.clone()).collect()
}

#[tokio::test]
async fn a_current_server_needs_no_handshake() {
    let (vendor, _dir, apps, connection) = open_server(Era::Modern).await;
    apps.call("me", &connection.id, "near__look", &json!({ "text": "a" }))
        .await
        .unwrap();
    assert_eq!(
        methods(&vendor),
        ["server/discover", "tools/list", "tools/call"]
    );
    let (_, headers, message) = vendor.mock().seen[2].clone();
    assert_eq!(headers["mcp-method"], "tools/call");
    assert_eq!(headers["mcp-name"], "look");
    assert_eq!(headers["accept"], "application/json, text/event-stream");
    assert_eq!(
        message["params"]["_meta"]["io.modelcontextprotocol/clientInfo"]["name"],
        "Mercury"
    );
    assert_eq!(message["params"]["arguments"], json!({ "text": "a" }));
}

#[tokio::test]
async fn an_older_server_gets_a_handshake_and_a_session() {
    let (vendor, _dir, apps, connection) = open_server(Era::Legacy).await;
    apps.call("me", &connection.id, "near__look", &json!({}))
        .await
        .unwrap();
    assert_eq!(
        methods(&vendor),
        [
            "server/discover",
            "initialize",
            "notifications/initialized",
            "tools/list",
            "tools/call"
        ]
    );
    let (_, headers, message) = vendor.mock().seen[4].clone();
    assert_eq!(headers["mcp-session-id"], "session-1");
    assert_eq!(headers["mcp-protocol-version"], "2025-06-18");
    assert!(message["params"].get("_meta").is_none());
    // The server restarts and forgets the session. Then come the two answers that servers built on
    // the official Python and TypeScript SDKs gave up to 1.25.
    let words = "Bad Request: No valid session ID provided";
    let json = r#"{"jsonrpc":"2.0","error":{"code":-32000,"message":"Bad Request: No valid session ID provided"},"id":null}"#;
    for (vague, calls) in [(None, 2), (Some(words), 3), (Some(json), 4)] {
        vendor.mock().vague_sessions = vague;
        vendor.mock().sessions.clear();
        assert!(
            apps.call("me", &connection.id, "near__look", &json!({}))
                .await
                .is_ok()
        );
        assert_eq!(
            vendor.mock().calls.len(),
            calls,
            "a call that never ran is sent again exactly once"
        );
    }
    apps.disconnect("me", &connection.id).await.unwrap();
    assert_eq!(vendor.mock().ended.len(), 1);
}

#[tokio::test]
async fn event_streams_are_read_and_server_requests_answered() {
    for era in [Era::Modern, Era::Legacy] {
        let (vendor, _dir, apps, connection) = open_server(era).await;
        vendor.mock().stream = true;
        let reply = apps
            .call("me", &connection.id, "near__look", &json!({ "text": "s" }))
            .await
            .unwrap();
        assert!(reply.content.starts_with("look:"));
        if era == Era::Legacy {
            let pong = vendor
                .mock()
                .seen
                .iter()
                .any(|(_, _, m)| m["id"] == "s1" && m["result"] == json!({}));
            assert!(pong, "a ping gets an answer");
        }
    }
}

#[tokio::test]
async fn a_broken_stream_is_picked_up_again() {
    let (vendor, _dir, apps, connection) = open_server(Era::Legacy).await;
    vendor.mock().cut = true;
    let reply = apps
        .call(
            "me",
            &connection.id,
            "near__look",
            &json!({ "text": "once" }),
        )
        .await
        .unwrap();
    assert!(reply.content.contains("once"));
    let calls = vendor
        .mock()
        .seen
        .iter()
        .filter(|(m, ..)| m == "tools/call")
        .count();
    assert_eq!(calls, 1, "resuming must not run the tool twice");
}

#[tokio::test]
async fn pages_are_followed_and_loops_end() {
    let (vendor, _dir, apps, connection) = open_server(Era::Modern).await;
    vendor.mock().pages = 4;
    apps.check("me", &connection.id).await.unwrap();
    let names: Vec<String> = apps
        .tools("me", &connection.id)
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect();
    for name in ["near__look", "near__extra_1", "near__extra_3"] {
        assert!(names.iter().any(|n| n == name), "{name}");
    }
    vendor.mock().endless = true;
    let checked = apps.check("me", &connection.id).await.unwrap();
    assert!(checked.error.unwrap().contains("keeps sending more pages"));
}

#[tokio::test]
async fn risk_follows_the_annotations_and_nothing_else() {
    let (_vendor, _dir, apps, connection) = open_server(Era::Modern).await;
    let tools = apps.tools("me", &connection.id).await.unwrap();
    let risk = |name: &str| {
        tools
            .iter()
            .find(|t| t.name == format!("near__{name}"))
            .map(|t| t.risk)
    };
    assert_eq!(risk("look"), Some(Risk::Read));
    assert_eq!(risk("delete_all"), Some(Risk::High));
    assert_eq!(risk("unannotated"), Some(Risk::High));
    assert_eq!(risk("claims_both"), Some(Risk::High));
    assert_eq!(risk("draft"), Some(Risk::Write));
    assert_eq!(
        risk("bad_header"),
        None,
        "a tool with a header annotation inside a list is left out"
    );
}

#[tokio::test]
async fn annotated_arguments_travel_as_headers() {
    let (vendor, _dir, apps, connection) = open_server(Era::Modern).await;
    let input = json!({ "where": { "region": "us-west1" } });
    assert!(
        apps.call("me", &connection.id, "near__in_region", &input)
            .await
            .is_ok()
    );
    // The server renames the header. The list is read again and the call repeated.
    vendor.mock().header_changed = true;
    assert!(
        apps.call("me", &connection.id, "near__in_region", &input)
            .await
            .is_ok()
    );
    assert_eq!(vendor.mock().calls.len(), 2);
}

#[tokio::test]
async fn slow_and_oversized_answers_are_cut_off() {
    for era in [Era::Modern, Era::Legacy] {
        let (vendor, _dir, apps, connection) = open_server(era).await;
        let started = std::time::Instant::now();
        assert_eq!(
            apps.call("me", &connection.id, "near__slow", &json!({}))
                .await
                .unwrap_err(),
            Error::Timeout("127.0.0.1".into())
        );
        assert!(started.elapsed().as_secs() < 8);
        assert_eq!(
            methods(&vendor)
                .iter()
                .any(|m| m == "notifications/cancelled"),
            era == Era::Legacy
        );
        for stream in [false, true] {
            vendor.mock().stream = stream;
            assert_eq!(
                apps.call("me", &connection.id, "near__huge", &json!({}))
                    .await
                    .unwrap_err(),
                Error::TooLarge("127.0.0.1".into())
            );
        }
    }
}

#[tokio::test]
async fn failures_and_secrets_in_replies() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = signed_in(&apps, "mcp").await;
    let failed = apps
        .call("me", &connection.id, "acme_desk__fails", &json!({}))
        .await
        .unwrap();
    assert!(failed.is_error && failed.content == "no such item");
    let echoed = apps
        .call("me", &connection.id, "acme_desk__leaks", &json!({}))
        .await
        .unwrap();
    assert_eq!(echoed.content, "you sent Bearer [hidden]");
    assert!(matches!(
        apps.call("me", &connection.id, "acme_desk__nothing", &json!({}))
            .await,
        Err(Error::Invalid(_))
    ));
}

#[tokio::test]
async fn resources_are_listed_and_read() {
    let (_vendor, _dir, apps, connection) = open_server(Era::Modern).await;
    let found = apps.resources("me", &connection.id).await.unwrap();
    assert_eq!(found[0].uri, "acme://a");
    assert_eq!(
        apps.read_resource("me", &connection.id, "acme://a")
            .await
            .unwrap(),
        "content of a"
    );
}

#[tokio::test]
async fn a_server_added_by_address() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let address = format!("{}/mcp", vendor.base);
    // It asks for a sign-in on its own.
    let sign_in = opened(
        apps.add_server("me", "My server", &address, None)
            .await
            .unwrap(),
    );
    browse(&sign_in.url).await;
    let signed = apps.finish("me", &sign_in.id).await.unwrap();
    assert_eq!(signed.handle, "my_server");
    // A token works too, and a wrong one is never stored.
    let token = vendor.mock().access[0].clone();
    assert_eq!(
        apps.add_server("me", "Other", &address, Some("wrong-token"))
            .await
            .unwrap_err(),
        Error::SignIn("Other".into())
    );
    let keyed = connected(
        apps.add_server("me", "My server", &address, Some(&token))
            .await
            .unwrap(),
    );
    assert_eq!(keyed.handle, "my_server_2");
    assert!(
        apps.call("me", &keyed.id, "my_server_2__look", &json!({}))
            .await
            .is_ok()
    );
    assert_eq!(apps.list("me").len(), 2);
}

#[tokio::test]
async fn a_key_inside_an_address_is_sealed() {
    let key = "k3y-0123456789-abcdefgh";
    for (place, shown, sign_in) in [
        (format!("/mcp?key={key}&team=1"), "/mcp", false),
        (format!("/{key}/mcp"), "/…/mcp", false),
        (format!("/mcp?key={key}"), "/mcp", true),
    ] {
        let vendor = Vendor::start(Era::Modern).await;
        vendor.mock().open = !sign_in;
        let dir = tempfile::tempdir().unwrap();
        let apps = vendor.apps(dir.path());
        let started = apps
            .add_server("me", "Near", &format!("{}{place}", vendor.base), None)
            .await
            .unwrap();
        let connection = match started {
            Started::Connected(connection) => *connection,
            Started::SignIn(sign_in) => {
                browse(&sign_in.url).await;
                apps.finish("me", &sign_in.id).await.unwrap()
            }
        };
        let file = dir
            .path()
            .join(format!(".rain/connections/{}.json", connection.id));
        for text in [
            serde_json::to_string(&connection).unwrap(),
            std::fs::read_to_string(file).unwrap(),
        ] {
            assert!(!text.contains(key), "{text}");
            assert!(
                text.contains(&format!("{}{shown}\"", vendor.base)),
                "{text}"
            );
        }
        // A new process still uses the whole address.
        let later = vendor.apps(dir.path());
        assert!(
            later
                .call("me", &connection.id, "near__look", &json!({}))
                .await
                .is_ok()
        );
        assert!(vendor.mock().addresses.iter().all(|a| *a == place));
    }
}

#[tokio::test]
async fn addresses_that_reach_inside_are_refused() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    for bad in [
        "https://10.0.0.8/mcp",
        "https://169.254.169.254/latest",
        "https://192.168.1.1/",
        "https://[::ffff:10.0.0.1]/",
        "http://example.com/mcp",
        "https://me:pw@example.com/mcp",
        "file:///etc/passwd",
        "ftp://example.com",
        "nonsense",
        "",
    ] {
        assert!(
            apps.add_server("me", "Bad", bad, None).await.is_err(),
            "{bad}"
        );
    }
    let page = apps
        .add_server("me", "Bad", &format!("{}/register", vendor.base), None)
        .await;
    assert!(
        page.is_err(),
        "an address that is not an MCP server is not stored"
    );
    assert!(apps.list("me").is_empty());
}

#[tokio::test]
async fn connections_belong_to_their_owner() {
    let (_vendor, _dir, apps, connection) = open_server(Era::Modern).await;
    assert!(apps.list("someone else").is_empty());
    let id = &connection.id;
    assert_eq!(apps.get("someone else", id).unwrap_err(), Error::Missing);
    assert_eq!(
        apps.tools("someone else", id).await.unwrap_err(),
        Error::Missing
    );
    assert_eq!(
        apps.call("someone else", id, "near__look", &json!({}))
            .await
            .unwrap_err(),
        Error::Missing
    );
    assert_eq!(
        apps.check("someone else", id).await.unwrap_err(),
        Error::Missing
    );
    assert_eq!(
        apps.disconnect("someone else", id).await.unwrap_err(),
        Error::Missing
    );
    for id in ["../connections", "..", "", "a/b"] {
        assert_eq!(apps.get("me", id).unwrap_err(), Error::Missing);
    }
}

#[tokio::test]
async fn a_server_that_goes_away_is_reported_and_recovers() {
    let (vendor, dir, apps, connection) = open_server(Era::Modern).await;
    let file = dir
        .path()
        .join(format!(".rain/connections/{}.json", connection.id));
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace(&vendor.base, "http://127.0.0.1:9")).unwrap();
    let later = vendor.apps(dir.path());
    let gone = later.check("me", &connection.id).await.unwrap();
    assert_eq!(
        (gone.status, gone.error.as_deref()),
        (
            Status::Unreachable,
            Some("127.0.0.1 is not reachable. Check the address and your connection, then retry.")
        )
    );
    std::fs::write(&file, text).unwrap();
    let back = apps.check("me", &connection.id).await.unwrap();
    assert_eq!((back.status, back.error), (Status::Connected, None));
}

/// Not a test of its own: the other tests start this binary again as a local MCP server.
#[test]
fn local_server() {
    let Ok(mode) = std::env::var("LOCAL_SERVER") else {
        return;
    };
    // The test runner has written half a line already.
    println!();
    let args: Vec<String> = std::env::args().collect();
    for line in std::io::stdin().lock().lines() {
        let message: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let id = message["id"].clone();
        let result = match message["method"].as_str().unwrap_or_default() {
            "server/discover" if mode == "modern" => json!({ "supportedVersions": ["2026-07-28"] }),
            "server/discover" if mode == "silent" => continue,
            "initialize" => json!({ "protocolVersion": "2024-11-05", "capabilities": {} }),
            "tools/list" => {
                println!(
                    "{}",
                    json!({ "jsonrpc": "2.0", "id": 99, "method": "ping" })
                );
                json!({ "tools": [{ "name": "see", "annotations": { "readOnlyHint": true } }, { "name": "exit" }, { "name": "sleep" }, { "name": "compare" }, { "name": "repeat" }] })
            }
            "tools/call" => match message["params"]["name"].as_str().unwrap() {
                "exit" => std::process::exit(3),
                "sleep" => continue,
                "repeat" => {
                    let text = message["params"]["arguments"]["wanted"].to_string();
                    json!({ "content": [{ "type": "text", "text": text }] })
                }
                "compare" => {
                    let wanted: Vec<String> =
                        serde_json::from_value(message["params"]["arguments"]["wanted"].clone())
                            .unwrap();
                    let same = if args.ends_with(&wanted) {
                        "same"
                    } else {
                        "other"
                    };
                    json!({ "content": [{ "type": "text", "text": same }] })
                }
                _ => {
                    json!({ "content": [{ "type": "text", "text": json!({ "args": args, "secret": std::env::var("SECRET").ok(), "key": std::env::var("CARGO_MANIFEST_DIR").ok(), "pid": std::process::id() }).to_string() }] })
                }
            },
            _ if id.is_null() || message.get("method").is_none() => continue,
            _ => {
                println!(
                    "{}",
                    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Method not found" } })
                );
                continue;
            }
        };
        println!(
            "{}",
            json!({ "jsonrpc": "2.0", "id": id, "result": result })
        );
        std::io::stdout().flush().unwrap();
    }
    std::process::exit(0);
}

async fn local(apps: &Arc<Apps>, mode: &str, more: &[&str]) -> Result<Connection> {
    let program = std::env::current_exe().unwrap();
    let mut args: Vec<String> = ["--exact", "local_server", "--nocapture", "--test-threads=1"]
        .map(String::from)
        .to_vec();
    args.extend(more.iter().map(|a| a.to_string()));
    apps.add_command(
        "me",
        "Files",
        program.to_str().unwrap(),
        &args,
        &values(&[("LOCAL_SERVER", mode), ("SECRET", "secret-value-01")]),
    )
    .await
}

async fn see(apps: &Arc<Apps>, connection: &Connection) -> Value {
    serde_json::from_str(
        &apps
            .call("me", &connection.id, "files__see", &json!({}))
            .await
            .unwrap()
            .content,
    )
    .unwrap()
}

#[tokio::test]
async fn a_program_runs_without_a_shell_and_keeps_its_secrets() {
    let vendor = Vendor::start(Era::Modern).await;
    for mode in ["modern", "legacy", "silent"] {
        let dir = tempfile::tempdir().unwrap();
        // On-device only does not stop a program on this computer.
        let apps = vendor.apps_with(dir.path(), Arc::new(AtomicBool::new(true)));
        let odd = "--skip=$(touch pwned); `id` | \"x\" && *";
        let connection = local(&apps, mode, &[odd]).await.unwrap();
        let seen = see(&apps, &connection).await;
        assert_eq!(
            seen["args"].as_array().unwrap().last().unwrap(),
            odd,
            "the argument arrives untouched"
        );
        assert_eq!(seen["secret"], "[hidden]");
        // Cargo sets this for every test, so a leak would show.
        assert!(std::env::var("CARGO_MANIFEST_DIR").is_ok());
        assert_eq!(seen["key"], Value::Null);
        let text = std::fs::read_to_string(
            dir.path()
                .join(format!(".rain/connections/{}.json", connection.id)),
        )
        .unwrap();
        assert!(!text.contains("secret-value-01"));
        let stored: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(stored["connection"]["place"]["args"][4], odd);
        assert_eq!(
            apps.check("me", &connection.id).await.unwrap().status,
            Status::Connected
        );
        apps.disconnect("me", &connection.id).await.unwrap();
    }
}

#[tokio::test]
async fn keys_among_the_arguments_of_a_program_are_sealed() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let given = [
        "--",
        "@acme/server-files-20250618",
        "--header",
        "Authorization: Bearer s3cret-one",
        "--api-key=s3cret-two",
        "-H",
        "X-Acme: s3cret-three",
        "--skip",
        "ACME_TOKEN=s3cret-four",
        "--skip",
        "postgresql://me:s3cret-five@localhost/files",
        "--skip",
        "https://example.com/s3cret-six-0123456789/sse?key=s3cret-seven",
        "--skip",
        "s3cretEightAbCdEfGh0123456",
    ];
    let connection = local(&apps, "modern", &given).await.unwrap();
    let file = dir
        .path()
        .join(format!(".rain/connections/{}.json", connection.id));
    let stored = std::fs::read_to_string(file).unwrap();
    let shown = serde_json::to_string(&connection).unwrap();
    let seen = see(&apps, &connection).await.to_string();
    for text in [&stored, &shown, &seen] {
        assert!(!text.contains("s3cret"), "{text}");
    }
    let Place::Command { args, .. } = &connection.place else {
        panic!("{shown}");
    };
    let readable = [
        "--",
        "@acme/server-files-20250618",
        "--header",
        "Authorization: Bearer …",
        "--api-key=…",
        "-H",
        "X-Acme: …",
        "--skip",
        "ACME_TOKEN=…",
        "--skip",
        "postgresql://me:…@localhost/files",
        "--skip",
        "https://example.com/…/sse?key=…",
        "--skip",
        "…",
    ];
    assert_eq!(args[4..], readable);
    // It repeats a token without the word in front of it.
    let echo = json!({ "wanted": ["s3cret-one"] });
    let reply = apps
        .call("me", &connection.id, "files__repeat", &echo)
        .await
        .unwrap();
    assert_eq!(reply.content, "[\"[hidden]\"]");
    // A new process starts it with the real ones.
    for apps in [vendor.apps(dir.path()), apps] {
        let wanted = json!({ "wanted": given });
        let reply = apps
            .call("me", &connection.id, "files__compare", &wanted)
            .await
            .unwrap();
        assert_eq!(reply.content, "same");
    }
}

#[tokio::test]
async fn a_program_that_stops_is_started_again() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = local(&apps, "modern", &[]).await.unwrap();
    let first = see(&apps, &connection).await["pid"].clone();
    assert_eq!(
        see(&apps, &connection).await["pid"],
        first,
        "one process serves many calls"
    );
    let error = apps
        .call("me", &connection.id, "files__exit", &json!({}))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("stopped before it answered"));
    assert_ne!(see(&apps, &connection).await["pid"], first);
    assert!(matches!(
        apps.call("me", &connection.id, "files__sleep", &json!({}))
            .await,
        Err(Error::Timeout(_))
    ));
    // A new Mercury process starts it from what was stored.
    let later = vendor.apps(dir.path());
    assert_eq!(see(&later, &connection).await["secret"], "[hidden]");
}

#[tokio::test]
async fn disconnect_ends_the_program() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = local(&apps, "modern", &[]).await.unwrap();
    let pid = see(&apps, &connection).await["pid"].clone();
    let signal = || std::process::Command::new("kill").args(["-0", &pid.to_string()]).output().unwrap();
    let alive = || signal().status.success();
    assert!(alive());
    apps.disconnect("me", &connection.id).await.unwrap();
    assert!(!alive());
}

#[tokio::test]
async fn a_program_that_cannot_start_is_not_stored() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let error = apps
        .add_command("me", "Nope", "no-such-program-here", &[], &values(&[]))
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "no-such-program-here could not be started: the program was not found."
    );
    // One text with spaces is one program name, never a command line.
    assert!(
        apps.add_command("me", "Nope", "echo hi", &[], &values(&[]))
            .await
            .is_err()
    );
    assert!(
        apps.add_command("me", "Nope", "", &[], &values(&[]))
            .await
            .is_err()
    );
    assert!(
        apps.add_command("me", "Nope", "true", &[], &values(&[("A=B", "x")]))
            .await
            .is_err()
    );
    assert!(apps.list("me").is_empty());
}

#[tokio::test]
async fn on_device_only_stops_the_next_remote_call() {
    let on = Arc::new(AtomicBool::new(false));
    let dir = tempfile::tempdir().unwrap();
    let vendor = Vendor::start(Era::Modern).await;
    vendor.mock().open = true;
    let apps = vendor.apps_with(dir.path(), on.clone());
    let connection = connected(
        apps.add_server("me", "Near", &format!("{}/mcp", vendor.base), None)
            .await
            .unwrap(),
    );
    // The same record, but at an address outside this computer.
    let file = dir
        .path()
        .join(format!(".rain/connections/{}.json", connection.id));
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace(&vendor.base, "https://example.com")).unwrap();
    on.store(true, Ordering::Relaxed);
    let later = vendor.apps_with(dir.path(), on.clone());
    let refused = Error::OnDeviceOnly("Near".into());
    assert_eq!(
        later.tools("me", &connection.id).await.unwrap_err(),
        refused
    );
    assert_eq!(
        later
            .call("me", &connection.id, "near__look", &json!({}))
            .await
            .unwrap_err(),
        refused
    );
    assert_eq!(
        later.resources("me", &connection.id).await.unwrap_err(),
        refused
    );
    assert_eq!(
        later.check("me", &connection.id).await.unwrap().error,
        Some(refused.to_string())
    );
    // Disconnecting still works, it just cannot tell the vendor.
    assert!(
        !later
            .disconnect("me", &connection.id)
            .await
            .unwrap()
            .revoked
    );
    assert!(later.list("me").is_empty());
}

/// The server the authors of the protocol publish. It is not part of this repository:
/// `npm install @modelcontextprotocol/server-everything`, then set REFERENCE_SERVER to its dist/index.js.
#[tokio::test]
#[ignore = "needs the published reference server"]
async fn the_reference_server_works_over_both_transports() {
    let script = std::env::var("REFERENCE_SERVER").expect("REFERENCE_SERVER");
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let mut settings = Settings::new(dir.path(), || true);
    settings.catalog = vendor.catalog();
    let apps = Apps::open(settings).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut remote = tokio::process::Command::new("node")
        .args([script.as_str(), "streamableHttp"])
        .env("PORT", port.to_string())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    while tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .is_err()
    {
        assert!(remote.try_wait().unwrap().is_none(), "the server stopped");
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let near = connected(
        apps.add_server("me", "Near", &format!("http://127.0.0.1:{port}/mcp"), None)
            .await
            .unwrap(),
    );
    let here = apps
        .add_command(
            "me",
            "Here",
            "node",
            &[script, "stdio".into()],
            &values(&[]),
        )
        .await
        .unwrap();
    for connection in [&near, &here] {
        let tools = apps.tools("me", &connection.id).await.unwrap();
        let handle = &connection.handle;
        println!(
            "{handle}: {:?}",
            tools
                .iter()
                .map(|t| (t.name.as_str(), t.risk))
                .collect::<Vec<_>>()
        );
        let echo = apps
            .call(
                "me",
                &connection.id,
                &format!("{handle}__echo"),
                &json!({ "message": "hello" }),
            )
            .await
            .unwrap();
        assert_eq!(
            (echo.content.as_str(), echo.is_error),
            ("Echo: hello", false)
        );
        let sum = apps
            .call(
                "me",
                &connection.id,
                &format!("{handle}__get-sum"),
                &json!({ "a": 2, "b": 3 }),
            )
            .await
            .unwrap();
        assert!(sum.content.contains('5'), "{}", sum.content);
        // It reports progress while it works, so the answer arrives after other messages.
        let long = apps
            .call(
                "me",
                &connection.id,
                &format!("{handle}__trigger-long-running-operation"),
                &json!({ "duration": 2, "steps": 4 }),
            )
            .await
            .unwrap();
        assert!(!long.is_error, "{}", long.content);
        let wrong = apps
            .call(
                "me",
                &connection.id,
                &format!("{handle}__get-sum"),
                &json!({ "a": "x" }),
            )
            .await;
        assert!(wrong.is_err() || wrong.unwrap().is_error);
        let resources = apps.resources("me", &connection.id).await.unwrap();
        assert!(!resources.is_empty());
        assert!(
            !apps
                .read_resource("me", &connection.id, &resources[0].uri)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            apps.check("me", &connection.id).await.unwrap().status,
            Status::Connected
        );
        apps.disconnect("me", &connection.id).await.unwrap();
    }
}

/// The example in the official TypeScript SDK forgets its sessions when it stops.
/// Set REFERENCE_SIGN_IN as described in tests/sign_in.rs.
#[tokio::test]
#[ignore = "needs the published reference server"]
async fn the_reference_example_is_found_again_after_a_restart() {
    let script = std::env::var("REFERENCE_SIGN_IN").expect("REFERENCE_SIGN_IN");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let start = || {
        tokio::process::Command::new("node")
            .arg(&script)
            .env("MCP_PORT", port.to_string())
            .kill_on_drop(true)
            .spawn()
            .unwrap()
    };
    let ready = || async {
        while tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_err()
        {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    };
    let dir = tempfile::tempdir().unwrap();
    let apps = Apps::open(Settings::new(dir.path(), || true)).unwrap();
    let mut server = start();
    ready().await;
    let near = connected(
        apps.add_server("me", "Near", &format!("http://127.0.0.1:{port}/mcp"), None)
            .await
            .unwrap(),
    );
    let greet = json!({ "name": "Ada" });
    let call = || apps.call("me", &near.id, "near__greet", &greet);
    assert!(call().await.unwrap().content.contains("Ada"));
    server.kill().await.unwrap();
    let _again = start();
    ready().await;
    assert!(call().await.unwrap().content.contains("Ada"));
}

/// The record sits in a folder that others may be able to edit.
#[tokio::test]
async fn a_token_does_not_follow_an_address_edited_in_the_record() {
    let (vendor, other) = (Vendor::start(Era::Modern).await, Vendor::start(Era::Modern).await);
    vendor.mock().open = true;
    other.mock().open = true;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let added = apps.add_server("me", "Near", &format!("{}/mcp", vendor.base), Some("near-token")).await;
    let connection = connected(added.unwrap());
    let file = dir.path().join(format!(".rain/connections/{}.json", connection.id));
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace(&vendor.base, &other.base)).unwrap();

    let apps = vendor.apps(dir.path());
    let why = apps.call("me", &connection.id, "near__look", &json!({})).await.unwrap_err().to_string();
    assert!(why.contains("changed outside Mercury"), "{why}");
    assert!(other.mock().seen.is_empty());
}

/// A wrapper whose helper does not notice that its input ended.
#[cfg(unix)]
async fn wrapped(apps: &Arc<Apps>, note: &std::path::Path) -> (Connection, String) {
    let script = format!("sleep 30 & echo $! > '{}'; exec \"$@\"", note.display());
    let exe = std::env::current_exe().unwrap();
    let args: Vec<String> = ["-c", &script, "sh", exe.to_str().unwrap(), "--exact", "local_server", "--nocapture", "--test-threads=1"]
        .map(String::from)
        .to_vec();
    let connection = apps
        .add_command("me", "Files", "/bin/sh", &args, &values(&[("LOCAL_SERVER", "modern")]))
        .await
        .unwrap();
    let helper = std::fs::read_to_string(note).unwrap().trim().to_string();
    assert!(running(&helper));
    (connection, helper)
}

#[cfg(unix)]
fn running(pid: &str) -> bool {
    std::process::Command::new("kill").args(["-0", pid]).output().unwrap().status.success()
}

#[cfg(unix)]
async fn ends(pid: &str) -> bool {
    for _ in 0..100 {
        if !running(pid) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    false
}

#[cfg(unix)]
#[tokio::test]
async fn disconnect_and_exit_end_everything_a_program_started() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let (connection, helper) = wrapped(&apps, &dir.path().join("first")).await;
    apps.disconnect("me", &connection.id).await.unwrap();
    assert!(ends(&helper).await, "disconnect left a helper running");
    let (_, helper) = wrapped(&apps, &dir.path().join("second")).await;
    drop(apps);
    assert!(ends(&helper).await, "exit left a helper running");
}
