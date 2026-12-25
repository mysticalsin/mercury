//! What a person reads when a command line goes wrong.

use std::process::Command;

fn run(arguments: &[&str], vault: &std::path::Path) -> (bool, String) {
    let home = vault.parent().expect("a folder around it");
    let output = Command::new(env!("CARGO_BIN_EXE_local-brain")).args(arguments).arg("--vault").arg(vault).env("HOME", home).output().unwrap();
    (output.status.success(), String::from_utf8(output.stderr).unwrap())
}

#[test]
fn a_check_of_a_folder_that_is_not_there_makes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let typo = dir.path().join("typo-vault");
    let (ok, said) = run(&["doctor"], &typo);
    assert!(!ok && said.contains("There is no vault at"), "{said}");
    assert!(!typo.exists());
}

#[test]
fn an_error_is_a_sentence() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("plain.txt");
    std::fs::write(&file, "words").unwrap();
    let (ok, said) = run(&["init"], &file);
    assert!(!ok && said.contains("is a file, not a folder"), "{said}");
    assert!(!said.contains("Os {") && !said.contains("Io("), "{said}");

    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let (ok, said) = run(&["serve", "--port", &port], &dir.path().join("vault"));
    assert!(!ok && said.contains("port is already in use"), "{said}");
}
