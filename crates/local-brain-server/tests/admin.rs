//! `local-brain admin`, run as whoever runs a server would run it. All identities are synthetic.

use std::num::NonZeroU32;
use std::process::Command;
use std::sync::Arc;

use crew_core::sign_in::{Accounts, Joining};
use crew_core::{Config, Store, now};

const OWNER: &str = "owner@example.invalid";
const PASSWORD: &str = "correct horse battery";

/// What the command printed and whether it succeeded.
fn admin(data: &std::path::Path, arguments: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_local-brain"))
        .arg("admin")
        .args(arguments)
        .arg("--data")
        .arg(data)
        .output()
        .unwrap();
    let said = if output.status.success() { output.stdout } else { output.stderr };
    (output.status.success(), String::from_utf8(said).unwrap().trim().to_string())
}

fn accounts(data: &std::path::Path) -> Accounts {
    let store = Store::open(data.join("workspace.sqlite"), Arc::new(Config::default())).unwrap();
    Accounts::with_rounds(store, NonZeroU32::new(10).unwrap())
}

fn code(printed: &str) -> &str {
    printed.split_once("https://mercury.example.invalid/join#").expect("a link").1
}

#[test]
fn whoever_runs_the_server_makes_the_owner_and_looks_after_people() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    // A mistyped folder is said, not started.
    let (ok, why) = admin(data, &["people"]);
    assert!(!ok && why.contains("no workspace"), "{why}");
    let (ok, why) = admin(data, &["owner"]);
    assert!(!ok && why.contains("--public-url"), "{why}");

    let (ok, printed) = admin(data, &["owner", "--public-url", "https://mercury.example.invalid"]);
    assert!(ok, "{printed}");
    let owner = Joining { address: OWNER, name: "Robin", password: PASSWORD };
    accounts(data).use_code(code(&printed), owner, "Laptop", now()).unwrap();
    let (ok, why) = admin(data, &["owner"]);
    assert!(!ok && why.contains("already has an owner"), "{why}");

    // The server's address was remembered, and a lost password gets a new link.
    let (ok, printed) = admin(data, &["link", OWNER]);
    assert!(ok, "{printed}");
    let again = Joining { password: "a brand new password", ..Joining::default() };
    accounts(data).use_code(code(&printed), again, "Phone", now()).unwrap();
    let (ok, why) = admin(data, &["link", "nobody@example.invalid"]);
    assert!(!ok && why.contains("No account"), "{why}");
    // A command that is refused changes nothing, so no later link points somewhere else.
    for refused in [&["owner"][..], &["link", "nobody@example.invalid"]] {
        let mut arguments = refused.to_vec();
        arguments.extend(["--public-url", "https://mistyped.example.invalid"]);
        assert!(!admin(data, &arguments).0);
        assert_eq!(accounts(data).address().unwrap().unwrap(), "https://mercury.example.invalid");
    }

    let kept = accounts(data);
    let link = kept.link_code("pat@example.invalid", now()).unwrap();
    let pat = Joining { password: PASSWORD, ..Joining::default() };
    let pat = kept.use_code(&link, pat, "Phone", now()).unwrap();
    let (ok, listed) = admin(data, &["people"]);
    assert!(ok, "{listed}");
    assert_eq!(listed, "owner@example.invalid\tRobin\towner, signed in on 1\npat@example.invalid\tpat\tsigned in on 1");
    assert!(!listed.contains(PASSWORD) && !listed.contains(&pat.token));

    assert!(admin(data, &["disable", "pat@example.invalid"]).0);
    assert_eq!(kept.session(&pat.token, now()).err().unwrap().status, 401);
    assert!(admin(data, &["people"]).1.ends_with("pat\tswitched off"));
    // Once they have notes here, whoever looks after the server is told where.
    let id = kept.people(now()).unwrap().into_iter().find(|p| p.disabled).unwrap().id;
    std::fs::create_dir_all(data.join("people").join(&id).join("notes")).unwrap();
    assert!(admin(data, &["people"]).1.ends_with(&format!("pat\tswitched off, notes in people/{id}")));
    assert_eq!(admin(data, &["sign-out-all"]), (true, "Sessions ended: 1".into()));
    assert!(admin(data, &["people"]).1.contains("owner, signed in on 0"));

    assert_eq!(admin(data, &["enable", "pat@example.invalid"]), (true, "pat@example.invalid can sign in again.".into()));
    assert!(admin(data, &["people"]).1.ends_with("pat\tsigned in on 0"));

    // Sign out everywhere for one person also takes the password, and says how to give a new one.
    let (ok, said) = admin(data, &["sign-out-all", "pat@example.invalid"]);
    assert!(ok && said.contains("admin link pat@example.invalid"), "{said}");
    assert!(admin(data, &["people"]).1.ends_with("pat\tno password yet"));
}
