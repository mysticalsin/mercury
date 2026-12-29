//! `local-brain server`, run as whoever runs a server would run it.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use serde_json::Value;

use crate::free_port::free_port;

const SECRET: &str = "a-server-secret-of-the-test-0123456789";

/// A server with no models to look for, and what it printed first.
fn start(data: &Path, more: &[&str]) -> (Child, Value) {
    started(data, more, Stdio::null())
}

fn started(data: &Path, more: &[&str], log: Stdio) -> (Child, Value) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_local-brain"))
        .args(["server", "--with-parent", "--data"])
        .arg(data)
        .args(if more.contains(&"--port") { &[][..] } else { &["--port", "0"] })
        .args(more)
        .env("HOME", data)
        .env("MERCURY_OLLAMA_MODELS", "")
        .env("MERCURY_SECRET_KEY", SECRET)
        .env_remove("MERCURY_PUBLIC_URL")
        .env_remove("PORT")
        .env_remove("RENDER_EXTERNAL_URL")
        .env_remove("FLY_APP_NAME")
        .env_remove("RAILWAY_PUBLIC_DOMAIN")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(log)
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let said = serde_json::from_str(&line).unwrap_or_else(|_| panic!("{line:?}"));
    (child, said)
}

fn refusal(data: &Path, more: &[&str]) -> String {
    let (mut child, said) = start(data, more);
    assert_eq!(child.wait().unwrap().code(), Some(2), "{said}");
    said["refused"].as_str().unwrap().to_string()
}

#[test]
fn an_address_that_hands_out_the_keys_of_the_machine_cannot_be_named() {
    let data = tempfile::tempdir().unwrap();
    let why = refusal(data.path(), &["--public-url", "http://localhost:0", "--inside", "http://169.254.169.254"]);
    assert!(why.contains("keys of this machine"), "{why}");
}

#[test]
fn it_prints_one_line_and_ends_with_its_parent() {
    let dir = tempfile::tempdir().unwrap();
    let address = ["--public-url", "http://localhost:47300"];
    assert!(refusal(&dir.path().join("missing"), &address).contains("does not exist"));
    assert!(refusal(dir.path(), &[]).contains("--public-url"));
    assert!(refusal(dir.path(), &["--public-url", "http://mercury.example.com"]).contains("https://"));

    let (mut first, said) = start(dir.path(), &address);
    assert_eq!(said["address"], "http://localhost:47300");
    assert!(said["link"].as_str().unwrap().starts_with("http://localhost:47300/join#"), "{said}");
    assert!(refusal(dir.path(), &address).contains("already using this data folder"));
    drop(first.stdin.take());
    assert!(first.wait().unwrap().success());

    // The address was remembered.
    let (mut again, said) = start(dir.path(), &[]);
    assert_eq!(said["address"], "http://localhost:47300");
    drop(again.stdin.take());
    assert!(again.wait().unwrap().success());
}

/// Whoever rents a server reads the link in the log page of the host: the sentence of the guide and
/// the link, each on a line of its own and in plain words.
#[test]
fn the_owners_link_stands_in_the_log_as_plain_words() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_local-brain"))
        .args(["server", "--data"])
        .arg(dir.path())
        .args(["--public-url", "https://mercury.example.com", "--visitor-header", "x-visitor"])
        .args(["--port", "0", "--with-parent"])
        .env("MERCURY_SECRET_KEY", SECRET)
        .env("MERCURY_STATE_DIR", dir.path().join("own-state"))
        .env("MERCURY_OLLAMA_MODELS", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines().map(Result::unwrap);
    let said: Value = serde_json::from_str(&lines.next().unwrap()).unwrap();
    let sentence = lines.next().unwrap();
    assert_eq!(sentence, "Open this link within one hour to become the owner of this server:");
    assert_eq!(lines.next().unwrap(), said["link"].as_str().unwrap());
    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
}

#[test]
fn the_help_names_the_header_a_proxy_must_set() {
    let output = Command::new(env!("CARGO_BIN_EXE_local-brain")).args(["server", "--help"]).output().unwrap();
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(help.contains("--visitor-header") && help.contains("MERCURY_VISITOR_HEADER"), "{help}");
}

#[cfg(feature = "desk")]
#[test]
fn serve_listens_for_this_computer_alone() {
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_local-brain"))
        .args(["serve", "--host", "0.0.0.0", "--port", "0", "--vault"])
        .arg(dir.path().join("notes"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("only listens on this computer"));
}

/// A start that is refused, with `MERCURY_SECRET_KEY` as given.
fn refused_with(data: &Path, secret: Option<&str>) -> String {
    let mut command = Command::new(env!("CARGO_BIN_EXE_local-brain"));
    command.args(["server", "--port", "0", "--public-url", "http://localhost:47300", "--data"]).arg(data);
    match secret {
        Some(secret) => command.env("MERCURY_SECRET_KEY", secret),
        None => command.env_remove("MERCURY_SECRET_KEY"),
    };
    let output = command.env("HOME", data).stdin(Stdio::null()).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    let said: Value = serde_json::from_slice(&output.stdout).unwrap();
    said["refused"].as_str().unwrap().to_string()
}

#[test]
fn a_missing_or_short_secret_and_a_folder_that_cannot_be_written_stop_the_start() {
    let dir = tempfile::tempdir().unwrap();
    assert!(refused_with(dir.path(), None).starts_with("Set MERCURY_SECRET_KEY"));
    assert!(refused_with(dir.path(), Some("short")).contains("too short"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
        let why = refused_with(&locked, Some(SECRET));
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(why.contains("can’t be written to"), "{why}");
    }
}

/// What the console says: whether it worked, and its words.
fn console(more: &[&str], data: &Path, key: &str) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_local-brain"))
        .args(more)
        .arg("--data")
        .arg(data)
        .env("MERCURY_SECRET_KEY", SECRET)
        .env("MERCURY_BACKUP_KEY", key)
        .env("HOME", data)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = if output.status.success() { output.stdout } else { output.stderr };
    (output.status.success(), String::from_utf8_lossy(&said).into_owned())
}

#[test]
fn the_console_makes_and_checks_a_backup_while_the_server_runs_and_restores_only_when_it_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let (mut server, _) = start(data, &["--public-url", "http://localhost:47300"]);
    let (worked, said) = console(&["backup", "now"], data, "");
    assert!(worked && said.starts_with("Made backups/mercury-"), "{said}");
    let (worked, said) = console(&["backup", "verify"], data, "");
    assert!(worked && said.contains("restored into an empty folder"), "{said}");
    let (worked, said) = console(&["backup", "list"], data, "");
    assert!(worked && said.contains(".mercurybackup"), "{said}");
    let key = crew_core::keep::server::show_key(data, SECRET, false, crew_core::now()).unwrap();
    let file = std::fs::read_dir(data.join("backups"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|e| e == "mercurybackup"))
        .unwrap();
    let file = file.to_str().unwrap();
    let (worked, said) = console(&["restore", file], data, &key);
    assert!(!worked && said.contains("already using this data folder"), "{said}");
    drop(server.stdin.take());
    assert!(server.wait().unwrap().success());
    let (worked, said) = console(&["restore", file], data, "0000-0000-0000-0000-0000-0000-0000-0000");
    assert!(!worked && said.contains("does not open"), "{said}");
    let (worked, said) = console(&["restore", file], data, &key);
    assert!(worked && said.starts_with("Restored."), "{said}");
    assert!(data.join("before-restore").is_dir());
}

/// A command works on what the server sealed, so it needs the server's key: with a key of its own,
/// or the Keychain of whoever types it, it could not read the check values of the record of actions.
#[tokio::test]
async fn a_command_on_the_console_seals_and_opens_with_the_key_of_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let port = free_port();
    let url = format!("http://localhost:{port}");
    let (mut server, said) = start(data, &["--port", &port.to_string(), "--public-url", &url]);
    let code = said["link"].as_str().unwrap().split_once('#').unwrap().1;
    let joining = serde_json::json!({"code": code, "address": "ana@example.invalid", "name": "Ana", "password": "a long made-up password", "device": "Browser"});
    let asked = reqwest::Client::new().post(format!("{url}/api/door/join")).header("origin", &url).header("x-mercury", "local");
    assert!(asked.json(&joining).send().await.unwrap().status().is_success());

    for command in [&["admin", "people"][..], &["admin", "link", "ana@example.invalid"], &["backup", "now"]] {
        let (worked, said) = console(command, data, "");
        assert!(worked, "{command:?} {said}");
    }
    drop(server.stdin.take());
    assert!(server.wait().unwrap().success());
    let count = |table: &str| {
        let db = rusqlite::Connection::open(data.join("workspace.sqlite")).unwrap();
        db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get::<_, i64>(0)).unwrap()
    };
    assert!(count("action_record") > 0);
    assert_eq!(count("action_record_uncompared"), 0, "a command could not read the check values");

    let key = crew_core::keep::server::show_key(data, SECRET, false, crew_core::now()).unwrap();
    let file = std::fs::read_dir(data.join("backups")).unwrap().map(|entry| entry.unwrap().path());
    let file = file.into_iter().find(|path| path.extension().is_some_and(|e| e == "mercurybackup")).unwrap();
    let (worked, said) = console(&["restore", file.to_str().unwrap()], data, &key);
    assert!(worked, "{said}");
    let mut folders = vec![data.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            assert_ne!(entry.file_name(), "vault_secret.key", "a key of its own: {}", entry.path().display());
            if entry.file_type().unwrap().is_dir() {
                folders.push(entry.path());
            }
        }
    }
}

/// The build for a server has no desk, and says so.
#[cfg(not(feature = "desk"))]
#[test]
fn the_build_for_a_server_starts_nothing_for_a_desk() {
    let dir = tempfile::tempdir().unwrap();
    for task in ["serve", "crew"] {
        let output = Command::new(env!("CARGO_BIN_EXE_local-brain")).arg(task).env("HOME", dir.path()).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{task}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("runs a server only"), "{task}");
    }
}

/// deploy/compose.yaml and a host's own page leave a setting empty rather than out.
#[test]
fn settings_that_a_host_file_leaves_empty_do_not_stop_the_start() {
    let dir = tempfile::tempdir().unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_local-brain"))
        .args(["server", "--with-parent", "--port", "0", "--data"])
        .arg(dir.path())
        .env("HOME", dir.path())
        .env("MERCURY_OLLAMA_MODELS", "")
        .env("MERCURY_SECRET_KEY", SECRET)
        .env("MERCURY_PUBLIC_URL", "")
        .env("MERCURY_INSIDE", "")
        .env("MERCURY_VISITOR_HEADER", "")
        .env("RENDER_EXTERNAL_URL", "https://mercury.example.invalid")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = child.unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    drop(child.stdin.take());
    child.wait().unwrap();
    assert!(line.contains(r#""address":"https://mercury.example.invalid""#), "{line:?}");
}

/// deploy/check.py builds the image and runs two people in it. Here its two people run against the
/// program itself, so that what it asks of a server is true without a container.
#[test]
fn the_script_that_proves_the_image_runs_its_two_people_against_the_program() {
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let url = format!("http://localhost:{port}");
    let child = Command::new(env!("CARGO_BIN_EXE_local-brain"))
        .args(["server", "--with-parent", "--port", &port.to_string(), "--public-url", &url, "--data"])
        .arg(dir.path())
        .args(["--ui-dir"])
        .arg(interface(dir.path()))
        .env("HOME", dir.path())
        .env("MERCURY_OLLAMA_MODELS", "")
        .env("MERCURY_SECRET_KEY", SECRET)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = child.unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let said: Value = serde_json::from_str(&line).unwrap_or_else(|_| panic!("{line:?}"));
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deploy/check.py");
    let output = Command::new("python3")
        .arg("-I")
        .arg(script)
        .args(["--url", &url, "--link", said["link"].as_str().unwrap()])
        .output()
        .unwrap();
    // Without --url the link is read from the log, where a name stands before the line that holds it.
    let read = "import runpy, sys; print(runpy.run_path(sys.argv[1])['owner_link'](sys.argv[2], sys.argv[3]))";
    let found = Command::new("python3")
        .args(["-I", "-c", read])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deploy/check.py"))
        .args([&format!("mercury-1  | {line}"), &url])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&found.stdout).trim(), said["link"].as_str().unwrap());
    drop(child.stdin.take());
    child.wait().unwrap();
    let printed = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{printed}{}", String::from_utf8_lossy(&output.stderr));
    assert!(printed.contains("both sign in again"), "{printed}");
}

fn interface(data: &Path) -> std::path::PathBuf {
    let folder = data.join("interface");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("index.html"), "<!doctype html>").unwrap();
    folder
}
