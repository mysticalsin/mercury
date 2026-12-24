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

/// The Mac's side of a company connection against a real server: a short code made in a browser,
/// the key that becomes the window's cookie, and the device ended from the browser.
#[test]
fn a_mac_connects_with_a_short_code_and_is_out_at_once_when_it_is_ended() {
    use local_brain_server::company_link::{Companies, take};

    let folder = tempfile::tempdir().unwrap();
    let ui = folder.path().join("ui");
    std::fs::create_dir_all(&ui).unwrap();
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
    let trial = Trial::default();
    let plan = Plan { program: APP.into(), data: folder.path().join("data"), ui, port, secret: "k".repeat(64), wait: Duration::from_secs(60) };
    let listening = trial.start(|| Ok(plan)).unwrap();
    let server = listening.address.clone();
    let code = listening.link.unwrap().split_once('#').unwrap().1.to_string();
    let (home, root) = (folder.path().join("mac"), folder.path().join("notes"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    let companies = Companies::at(home.clone());

    tauri::async_runtime::block_on(async {
        let http = guard::net::client_builder().no_proxy().timeout(Duration::from_secs(30)).build().unwrap();
        let post = |path: &str, cookie: &str, body: Value| {
            let request = http.post(format!("{server}{path}")).header("x-mercury", "local").header("origin", &server);
            request.header("cookie", cookie).json(&body).send()
        };
        let get = |path: &str, cookie: String| {
            let request = http.get(format!("{server}{path}")).header("cookie", cookie).send();
            async move {
                let response = request.await.unwrap();
                let status = response.status().as_u16();
                let body = response.bytes().await.unwrap();
                (status, serde_json::from_slice::<Value>(&body).unwrap_or_default())
            }
        };
        let owner = json!({"code": code, "address": "owner@example.invalid", "name": "Robin",
            "password": "correct horse battery", "device": "Laptop"});
        let joined = post("/api/door/join", "", owner).await.unwrap();
        let browser = joined.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
        let made = post("/api/door/device-code", &browser, json!({})).await.unwrap().bytes().await.unwrap();
        let made: Value = serde_json::from_slice(&made).unwrap();
        let short = made["code"].as_str().unwrap();

        let (company, _) = companies.connect(&root, &server, short, "Test Mac").await.unwrap();
        assert_eq!(company.person, "owner@example.invalid");
        // Once: the same code connects nothing else.
        let again = Companies::at(folder.path().join("another"));
        assert!(again.connect(&root, &server, short, "Another").await.is_err());

        companies.open(&root, &company.id).await.unwrap();
        let key = take(&company.id).unwrap().key;
        assert!(!std::fs::read_to_string(home.join("companies.json")).unwrap().contains(&key));
        // As the window sends it: the key in the server's cookie.
        let (status, session) = get("/api/session", format!("mercury_server={key}")).await;
        assert_eq!((status, &session["user"]["address"]), (200, &json!("owner@example.invalid")), "{session}");

        let (_, devices) = get("/api/door/devices", browser.clone()).await;
        let mac = devices.as_array().unwrap().iter().find(|device| device["name"] == "Test Mac").unwrap();
        let ended = post(&format!("/api/door/devices/{}/end", mac["id"].as_str().unwrap()), &browser, json!({}));
        assert!(ended.await.unwrap().status().is_success());
        assert_eq!(get("/api/session", format!("mercury_server={key}")).await.0, 401, "out at once");
        let why = companies.open(&root, &company.id).await.unwrap_err();
        assert!(why.message.contains("was signed out"), "{}", why.message);
        assert!(companies.list().unwrap().is_empty());
    });
    trial.stop();
}
