//! The `local-brain` program as a terminal or the desktop app starts it.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use reqwest::Client;
use rusqlite::Connection;
use serde_json::{Value, json};

struct Program {
    child: Child,
    url: String,
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn command(home: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_local-brain"));
    command.args(args).env("HOME", home).env_remove("XDG_DATA_HOME").env_remove("MERCURY_LAUNCH_TOKEN");
    // The throwaway home is this copy's everyday one.
    let support = if cfg!(target_os = "macos") { "Library/Application Support" } else { ".local/share" };
    command.env("MERCURY_STATE_DIR", home.join(support).join("dev.rain.mercury"));
    command.env_remove("MERCURY_OLLAMA_MODELS").current_dir(home).stdout(Stdio::piped());
    command
}

impl Program {
    fn start(mut command: Command) -> Self {
        let mut child = command.spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let ready: Value = serde_json::from_str(&line).unwrap_or_else(|_| panic!("one JSON line, got {line:?}"));
        assert_eq!(ready.as_object().unwrap().len(), 1);
        Self { child, url: ready["url"].as_str().unwrap().to_string() }
    }

    fn token(&self) -> &str {
        self.url.split_once("/?k=").unwrap().1
    }

    async fn session(&self) -> Value {
        let base = self.url.split_once("/?k=").unwrap().0;
        let reply = client().get(format!("{base}/api/session")).bearer_auth(self.token()).send().await.unwrap();
        reply.json().await.unwrap()
    }

    /// Ask the program to stop, as the system does.
    fn terminate(mut self) {
        let status = Command::new("kill").arg(self.child.id().to_string()).status().unwrap();
        assert!(status.success());
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "{status}");
                return;
            }
            assert!(Instant::now() < until, "the program did not stop");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn client() -> Client {
    Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build().unwrap()
}

#[tokio::test]
async fn crew_prints_one_address_and_serves_the_interface() {
    let home = tempfile::tempdir().unwrap();
    fs::create_dir(home.path().join("ui")).unwrap();
    fs::write(home.path().join("ui/index.html"), "<title>Mercury</title>").unwrap();
    let db = home.path().join("a/workspace.sqlite");
    let args = [
        "crew", "--db", db.to_str().unwrap(), "--user", "owner@example.invalid", "--port", "0", "--site-origin",
        "https://site.invalid", "--agent-origin", "https://agent.invalid", "--tool-url", "http://127.0.0.1:4000/mcp",
        "--brain-folder", "Board=/tmp/board", "--save-folder", "Board", "--ui-dir", "ui",
    ];
    let mut start = command(home.path(), &args);
    start.env("MERCURY_LAUNCH_TOKEN", "chosen-token").env("MERCURY_OLLAMA_MODELS", "qwen3:0.6b, other,,other");
    let program = Program::start(start);
    assert_eq!(program.token(), "chosen-token");
    let session = program.session().await;
    let expected = json!({
        "models": ["Local tools", "Ollama · qwen3:0.6b", "Ollama · other"], "sites": ["https://site.invalid"],
        "anySite": false, "saveFolders": ["Board"], "folders": ["Board"], "localTools": true, "desk": true,
        "meaningSearch": false, "pictureModels": {"local": null, "cloud": null},
    });
    assert_eq!(session["capabilities"], expected);
    assert_eq!(session["user"]["address"], "owner@example.invalid");
    let entered = client().get(&program.url).send().await.unwrap();
    assert_eq!(entered.status(), 303);
    let cookie = entered.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
    let base = program.url.split_once("?k=").unwrap().0.to_string();
    let page = client().get(&base).header("cookie", cookie).send().await.unwrap();
    assert_eq!(page.text().await.unwrap(), "<title>Mercury</title>");
    // An open stream does not keep the program from stopping, and a clean stop leaves no session.
    let stream = client().get(format!("{base}api/events")).bearer_auth("chosen-token").send().await.unwrap();
    assert_eq!(stream.status(), 200);
    program.terminate();
    let left = Connection::open(&db).unwrap();
    let left: i64 = left.query_row("SELECT count(*) FROM local_sessions", [], |r| r.get(0)).unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn crew_makes_a_new_token_every_time_and_keeps_its_data_at_home() {
    let home = tempfile::tempdir().unwrap();
    let first = Program::start(command(home.path(), &["crew", "--port", "0"]));
    assert_eq!(first.token().len(), 43);
    assert_eq!(first.session().await["user"], json!({
        "address": "local@example.invalid", "name": "You", "prefs": {}, "revision": 1,
        "instance": first.session().await["user"]["instance"],
    }));
    assert!(home.path().join(".mercury-local/workspace.sqlite").exists());
    let second = Program::start(command(home.path(), &["crew", "--port", "0"]));
    assert_ne!(first.token(), second.token());
}

#[tokio::test]
async fn a_model_program_started_after_mercury_is_found_when_asked() {
    let home = tempfile::tempdir().unwrap();
    let place = std::net::SocketAddr::from(([127, 0, 0, 1], crate::free_port::free_port()));
    let row = |id: &str, name: &str, port: u16, order: u8| {
        json!({"id": id, "kind": id, "name": name, "endpoint": format!("http://127.0.0.1:{port}"), "enabled": true, "order": order})
    };
    fs::create_dir(home.path().join(".rain")).unwrap();
    let rows = json!([row("ollama", "Ollama", place.port(), 0), row("lm-studio", "LM Studio", 9, 1)]);
    fs::write(home.path().join(".rain/providers.json"), rows.to_string()).unwrap();
    let db = home.path().join("workspace.sqlite");
    let program = Program::start(command(home.path(), &["crew", "--db", db.to_str().unwrap(), "--port", "0"]));
    let base = program.url.split_once("/?k=").unwrap().0.to_string();
    let ask = || async {
        let reply = client().get(format!("{base}/api/models")).bearer_auth(program.token()).send().await.unwrap();
        reply.json::<Value>().await.unwrap()
    };
    let nothing = json!({"enabled": false, "available": [], "missing": [], "status": "none", "models": ["Local tools"]});
    assert_eq!(ask().await, nothing);

    let tags = || async { axum::Json(json!({"models": [{"name": "small:1b"}]})) };
    let ollama = axum::Router::new().route("/api/tags", axum::routing::get(tags));
    let listener = tokio::net::TcpListener::bind(place).await.unwrap();
    let running = tokio::spawn(async move { axum::serve(listener, ollama).await });
    let label = "Ollama · small:1b";
    let found = json!({
        "enabled": true, "available": [label], "missing": [], "status": "ready", "models": ["Local tools", label],
        "offers": {label: {"provider": "Ollama", "onDevice": true, "payer": "mac", "effort": false, "images": false, "windows": []}},
    });
    assert_eq!(ask().await, found);
    assert_eq!(program.session().await["capabilities"]["models"], found["models"]);

    running.abort();
    let _ = running.await;
    assert_eq!(ask().await, nothing);
}

#[test]
fn crew_refuses_settings_it_cannot_honour() {
    let home = tempfile::tempdir().unwrap();
    for (args, message) in [
        (&["--tool-url", "http://localhost:4000/mcp"][..], "Use a local HTTP address"),
        (&["--brain-folder", "Board"], "Use a unique folder label"),
        (&["--save-folder", "Board"], "A save destination must name"),
        (&["--user", "nobody"], "Enter a valid email address."),
        (&["--site-origin", "https://site.invalid/path?key=1"], ""),
    ] {
        let run = command(home.path(), &[&["crew", "--port", "0"], args].concat()).stderr(Stdio::piped()).output();
        let run = run.unwrap();
        assert!(!run.status.success() && run.stdout.is_empty(), "{args:?}");
        assert!(String::from_utf8_lossy(&run.stderr).contains(message), "{args:?}");
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn serve_offers_the_workspace_next_to_the_vault() {
    let home = tempfile::tempdir().unwrap();
    let vault = home.path().join("vault");
    let program = Program::start(command(home.path(), &["--vault", vault.to_str().unwrap(), "serve", "--port", "0"]));
    let base = program.url.split_once("/?k=").unwrap().0;
    let health = client().get(format!("{base}/api/health")).bearer_auth(program.token()).send().await.unwrap();
    let health: Value = health.json().await.unwrap();
    assert_eq!(health["workspacePath"], vault.to_str().unwrap());
    assert_eq!(health["mcpEndpoint"], format!("{base}/mcp"));
    assert_eq!(program.session().await["user"]["name"], "You");
    assert_eq!(client().get(format!("{base}/api/session")).send().await.unwrap().status(), 401);
    assert!(home.path().join(".local/share/dev.rain.mercury/workspace.sqlite").exists());
    let inside = |folder: &Path| -> bool {
        fs::read_dir(folder).unwrap().flatten().any(|f| f.file_name().to_string_lossy().contains("sqlite"))
    };
    assert!(!inside(&vault));
    program.terminate();
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn the_vault_answers_only_the_signed_in_app() {
    let home = tempfile::tempdir().unwrap();
    let program = Program::start(command(home.path(), &["--vault", "vault", "serve", "--port", "0"]));
    let base = program.url.split_once("/?k=").unwrap().0;
    let note = json!({"title": "Harbour plan", "body": "Row out at six."});
    let write = |path: &str| client().post(format!("{base}{path}")).header("x-mercury", "local").json(&note);
    let read = |path: &str| client().get(format!("{base}{path}"));
    let status = async |request: reqwest::RequestBuilder| request.send().await.unwrap().status().as_u16();

    for path in ["/api/health", "/api/overview", "/api/search?q=plan", "/api/export/noura", "/api/voice/models"] {
        assert_eq!(status(read(path)).await, 401, "{path}");
        assert_eq!(status(read(path).bearer_auth("guess")).await, 401, "{path}");
        assert_eq!(status(read(path).bearer_auth(program.token())).await, 200, "{path}");
    }
    assert_eq!(status(write("/api/notes")).await, 401);
    let bare = client().post(format!("{base}/api/notes")).bearer_auth(program.token()).json(&note);
    assert_eq!(status(bare).await, 403, "a form on another page cannot add the header");
    let other = |request: reqwest::RequestBuilder| {
        request.bearer_auth(program.token()).header("origin", "http://localhost:9999")
    };
    assert_eq!(status(other(write("/api/notes"))).await, 403);
    let refused = other(read("/api/overview")).send().await.unwrap();
    assert_eq!(refused.status(), 403);
    assert!(!refused.headers().contains_key("access-control-allow-origin"));
    let overview: Value = read("/api/overview").bearer_auth(program.token()).send().await.unwrap().json().await.unwrap();
    assert!(!overview.to_string().contains("Harbour plan"));
    assert_eq!(status(write("/api/notes").bearer_auth(program.token())).await, 201);

    let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    let ask = || client().post(format!("{base}/mcp")).json(&list);
    assert_eq!(status(ask()).await, 401, "an assistant needs the token it was given");
    assert_eq!(status(ask().header("origin", "http://localhost:9999")).await, 403);

    // G-Share external read: created with launch token, read with ONLY temporary merc_share_ token.
    let overview: Value = read("/api/overview").bearer_auth(program.token()).send().await.unwrap().json().await.unwrap();
    let note_id = overview["notes"].as_array().unwrap().iter()
        .find(|n| n["title"] == "Harbour plan").unwrap()["id"].as_str().unwrap().to_string();
    let grant_resp = client()
        .post(format!("{base}/api/share/grants"))
        .bearer_auth(program.token())
        .header("x-mercury", "local")
        .json(&json!({"clientName": "External Reader", "noteIds": [note_id], "ttlMinutes": 5}))
        .send()
        .await
        .unwrap();
    assert_eq!(grant_resp.status(), 200);
    let grant_body: Value = grant_resp.json().await.unwrap();
    let share_token = grant_body["token"].as_str().unwrap().to_string();
    let shared_read = client().get(format!("{base}/api/share/read")).bearer_auth(&share_token).send().await.unwrap();
    assert_eq!(shared_read.status(), 200, "external client with valid merc_share_ token must reach /api/share/read");
    let shared_json: Value = shared_read.json().await.unwrap();
    assert_eq!(shared_json["notes"][0]["title"], "Harbour plan");
    assert_eq!(status(read("/api/share/read")).await, 401);
    assert_eq!(status(read("/api/share/read").bearer_auth(&share_token).header("origin", "http://localhost:9999")).await, 403);

    let back = read("/api/oauth/github/callback?code=a&state=b").header("sec-fetch-site", "cross-site");
    assert!(![401, 403].contains(&status(back).await), "a provider can send the browser back");
    program.terminate();
}

/// The refusal comes from the size that is announced, while the file is still being sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_is_too_large_gets_the_reason_and_not_a_broken_connection() {
    let home = tempfile::tempdir().unwrap();
    let db = home.path().join("workspace.sqlite");
    let program = Program::start(command(home.path(), &["crew", "--db", db.to_str().unwrap(), "--port", "0"]));
    let base = program.url.split_once("/?k=").unwrap().0.to_string();
    let mut broken = Vec::new();
    for _ in 0..20 {
        let send = client().post(format!("{base}/api/workspaces")).bearer_auth(program.token()).header("x-mercury", "local");
        match send.body(vec![b'x'; 24 << 20]).send().await {
            Ok(reply) => {
                assert_eq!(reply.status(), 413);
                assert!(reply.text().await.unwrap().contains("too large"));
            }
            Err(error) => broken.push(format!("{error:?}")),
        }
    }
    assert!(broken.is_empty(), "{} of 20 were cut off, the last with {}", broken.len(), broken.last().unwrap());
    program.terminate();
}

#[cfg(unix)]
#[test]
fn serve_refuses_a_vault_that_would_hold_the_workspace_file() {
    let home = tempfile::tempdir().unwrap();
    let run = command(home.path(), &["--vault", ".", "serve", "--port", "0"]).stderr(Stdio::piped()).output().unwrap();
    assert!(!run.status.success() && run.stdout.is_empty());
    let message = String::from_utf8_lossy(&run.stderr).to_string();
    assert!(message.starts_with("Choose a vault outside the application support folder."), "{message}");
}

#[test]
fn a_test_copy_never_falls_back_to_the_everyday_notes() {
    let home = tempfile::tempdir().unwrap();
    for args in [&["init"][..], &["doctor"]] {
        let mut command = command(home.path(), args);
        command.env("MERCURY_STATE_DIR", home.path().join("state"));
        command.env_remove("MERCURY_VAULT").env_remove("RAIN_LOCAL_BRAIN_VAULT").stderr(Stdio::piped());
        let ran = command.output().unwrap();
        let said = String::from_utf8_lossy(&ran.stderr);
        // A check refuses a folder that is not there before it would open it.
        let why = if args == ["doctor"] { "There is no vault at" } else { "test copy" };
        assert!(!ran.status.success() && said.contains(why), "{args:?}: {said}");
        assert!(!home.path().join("Mercury").exists(), "{args:?}");
    }
}
