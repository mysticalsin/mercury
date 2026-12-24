//! "Try a server on this Mac" runs this program itself, from the start to the first sign-in and the end.

use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::Duration;

use mercury_desktop::try_server::{Plan, Trial};
use serde_json::{Value, json};

const APP: &str = env!("CARGO_BIN_EXE_mercury-desktop");

#[test]
fn the_app_itself_serves_until_its_first_owner_has_signed_in_and_it_is_stopped() {
    let folder = tempfile::tempdir().unwrap();
    let ui = folder.path().join("ui");
    std::fs::create_dir_all(&ui).unwrap();
    std::fs::write(ui.join("join.html"), "<!doctype html><title>join</title>").unwrap();
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
    let trial = Trial::default();
    let plan = Plan {
        program: APP.into(),
        data: folder.path().join("data"),
        ui,
        port,
        secret: "k".repeat(64),
        wait: Duration::from_secs(60),
    };
    let listening = trial.start(|| Ok(plan)).unwrap();
    assert_eq!(listening.address, format!("http://localhost:{port}"));
    let link = listening.link.clone().expect("a link for the first owner");
    let (page, code) = link.split_once('#').unwrap();
    assert_eq!(page, format!("{}/join", listening.address));

    tauri::async_runtime::block_on(async {
        let http = guard::net::client_builder().no_proxy().timeout(Duration::from_secs(30)).build().unwrap();
        let shown = http.get(page).send().await.unwrap().text().await.unwrap();
        assert!(shown.contains("<title>join</title>"), "{shown}");
        let body = json!({"code": code, "address": "owner@example.invalid", "name": "Robin",
            "password": "correct horse battery", "device": "Laptop"});
        let join = http.post(format!("{}/api/door/join", listening.address));
        let join = join.header("x-mercury", "local").header("origin", &listening.address).json(&body);
        let joined = join.send().await.unwrap();
        let cookie = joined.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
        let session = http.get(format!("{}/api/session", listening.address)).header("cookie", cookie);
        let session: Value = serde_json::from_slice(&session.send().await.unwrap().bytes().await.unwrap()).unwrap();
        assert_eq!(session["server"]["owner"], true, "{session}");
        // The link is used, so the app no longer offers it.
        assert_eq!(trial.look().await.unwrap().link, None);
    });

    // What quitting Mercury does.
    trial.stop();
    assert_eq!(trial.running(), None);
    assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err(), "the server is still listening");
}

#[test]
fn a_server_that_can_not_start_says_why_on_one_line() {
    let asked = Command::new(APP).args(["server", "--nonsense"]).stdin(Stdio::null()).output().unwrap();
    assert_eq!(asked.status.code(), Some(2));
    let said: Value = serde_json::from_slice(&asked.stdout).unwrap();
    assert!(said["refused"].as_str().unwrap().contains("--nonsense"), "{said}");
}
