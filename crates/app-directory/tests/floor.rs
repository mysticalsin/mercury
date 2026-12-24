//! Connected apps under the floor of a server: no program is started and nothing on the machine
//! or inside its network is called. The floor is for the whole process, so this is a test program
//! of its own.

use std::sync::Arc;

use app_directory::http::{Body, Http, SMALL, WORK};
use app_directory::mcp::{Client, Command};
use reqwest::{Method, Url};

#[cfg(unix)]
#[tokio::test]
async fn a_server_starts_no_connected_program() {
    guard::policy::server_floor();
    let dir = tempfile::tempdir().unwrap();
    let mark = dir.path().join("started");
    let command = Command {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), format!("touch '{}'", mark.display())],
        ..Command::default()
    };
    let client = Client::command("Local", command, WORK);
    let why = client.tools().await.expect_err("it ran").to_string();
    assert!(why.contains("server"), "{why}");
    assert!(!mark.exists(), "the program was started");
}

#[tokio::test]
async fn a_server_calls_no_app_on_its_own_machine() {
    guard::policy::server_floor();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let http = Arc::new(Http::new("Mercury", WORK).unwrap());
    for host in ["127.0.0.1", "localhost"] {
        let url = Url::parse(&format!("http://{host}:{port}/mcp")).unwrap();
        let sent = http.send(Method::GET, &url, Default::default(), Body::Empty, true, SMALL).await;
        assert!(sent.is_err(), "{host} was called");
    }
    assert!(listener.accept().is_err(), "a connection reached this machine");
}
