//! The floor of a server, one refusal for each line of it. The setting is for the whole process,
//! so these tests are a program of their own.

use std::path::Path;

use guard::net::{client_builder, is_blocked_ssrf_ip, refused_answer, refused_model_answer, validate_model_url, validate_outbound_url_ssrf};
use guard::policy::{self, Policy, Refused};
use workspace_core::privacy::{PrivacySettings, save_privacy_settings};

/// A server, with a folder whose profile and saved setting allow everything.
fn server() -> tempfile::TempDir {
    policy::server_floor();
    let vault = tempfile::tempdir().unwrap();
    let open = PrivacySettings { model_mode: "cloud_enabled".into(), ..PrivacySettings::default() };
    save_privacy_settings(vault.path(), open).unwrap();
    policy::set_for_test(vault.path(), Policy::default());
    vault
}

fn refused(asked: Result<(), Refused>) {
    let why = asked.expect_err("a server allowed it").message;
    assert!(why.contains("server"), "{why}");
}

#[test]
fn a_server_runs_no_programs() {
    let vault = server();
    let now = Policy::current(Some(vault.path()));
    assert!(now.no_programs);
    refused(now.program());
    refused(Policy::default().program());
    refused(policy::never_on_a_server("Running programs"));
}

#[test]
fn a_server_runs_no_commands() {
    let vault = server();
    let now = Policy::current(Some(vault.path()));
    assert!(now.no_commands);
    refused(now.command());
    refused(Policy::default().command());
}

#[test]
fn a_server_opens_no_folder() {
    let vault = server();
    let allowed = Policy { allowed_folders: Some(vec![vault.path().into()]), ..Policy::default() };
    policy::set_for_test(vault.path(), allowed);
    refused(Policy::current(Some(vault.path())).folder(vault.path()));
    refused(Policy::default().folder(Path::new("/")));
}

#[test]
fn a_server_has_no_hover() {
    let vault = server();
    let now = Policy::current(Some(vault.path()));
    assert!(now.no_hover);
    refused(now.hover());
    refused(Policy::default().hover());
}

#[test]
fn a_server_hears_and_says_nothing() {
    let vault = server();
    let now = Policy::current(Some(vault.path()));
    assert!(now.no_dictation);
    refused(now.dictation());
    refused(Policy::default().dictation());
}

#[tokio::test]
async fn a_server_calls_no_address_inside_its_network() {
    let vault = server();
    for inside in ["127.0.0.1", "::1", "10.0.0.5", "169.254.169.254"] {
        assert!(is_blocked_ssrf_ip(inside.parse().unwrap(), true), "{inside}");
    }
    for inside in ["http://127.0.0.1:11434", "http://localhost:11434", "http://[::1]:80", "https://10.0.0.5/x"] {
        assert!(validate_outbound_url_ssrf(inside, true).await.is_err(), "{inside}");
        assert!(policy::outbound(Some(vault.path()), inside, true).is_err(), "{inside}");
    }
}

/// The company's own model stands beside the server. Whoever starts the server names it, for the
/// path to that model and for nothing else.
#[tokio::test]
async fn an_address_named_at_the_start_is_for_the_model_and_nothing_else() {
    let vault = server();
    policy::set_for_test(vault.path(), Policy { on_device_only: true, ..Policy::default() });
    policy::allow_inside("http://10.0.0.5:11434").unwrap();
    policy::allow_inside("http://model.internal:8000/v1").unwrap();
    for named in ["http://10.0.0.5:11434/api/chat", "http://model.internal:8000/v1/models"] {
        assert!(validate_model_url(named).await.is_ok(), "{named}");
        assert!(policy::named_inside(&url::Url::parse(named).unwrap()), "{named}");
        // What a person types for a connection, an app, a page or an agent goes these ways.
        for loopback in [true, false] {
            assert!(validate_outbound_url_ssrf(named, loopback).await.is_err(), "{named}");
        }
        assert!(policy::outbound(Some(vault.path()), named, true).is_err(), "{named}");
    }
    for beside in ["http://10.0.0.5:22", "https://10.0.0.5:11434", "http://10.0.0.6:11434", "http://model.internal"] {
        assert!(validate_model_url(beside).await.is_err(), "{beside}");
    }
    assert!(!refused_model_answer("model.internal", "10.0.0.9".parse().unwrap()));
    assert!(refused_answer("model.internal", "10.0.0.9".parse().unwrap()));
    // The name is known, but what it leads to is where a cloud hands out keys.
    assert!(refused_model_answer("model.internal", "169.254.169.254".parse().unwrap()));
    let keys = ["http://169.254.169.254", "http://[fd00:ec2::254]", "http://100.100.100.200", "http://[::ffff:a9fe:a9fe]"];
    for wrong in keys.into_iter().chain(["10.0.0.5:11434", "ftp://10.0.0.5", "model"]) {
        assert!(policy::allow_inside(wrong).is_err(), "{wrong}");
    }
}

/// A name is checked again when the client looks it up, so the answer of the DNS counts.
#[tokio::test]
async fn a_name_that_leads_inside_is_not_connected_to() {
    let _vault = server();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let client = client_builder().no_proxy().timeout(std::time::Duration::from_secs(2)).build().unwrap();
    let why = client.get(format!("http://localhost:{port}/")).send().await.expect_err("it was asked");
    assert!(why.is_connect(), "{why:?}");
    assert!(listener.accept().is_err(), "a connection reached this machine");
}
