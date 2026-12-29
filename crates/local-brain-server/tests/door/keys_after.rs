//! The index of keys and the waiting after wrong ones, seen from a tool whose key is good.

use serde_json::json;

use crate::case::{Case, MEMBER, Start};
use crate::keys::{ask, key};

#[tokio::test]
async fn a_good_key_is_not_refused_because_another_tool_sends_an_old_one() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let (_, member, _) = case.two().await;
    let (good, _, _) = key(&member, json!({"name": "Desk tool"})).await;
    let (old, id, _) = key(&member, json!({"name": "Old tool"})).await;
    member.request(reqwest::Method::DELETE, &format!("/api/connect/clients/{id}")).send().await.unwrap();
    // The program with the removed key goes on trying, as such programs do.
    for _ in 0..10 {
        ask(&case, &old, "tools/list", json!({})).await;
    }
    ask(&case, &old, "tools/list", json!({})).await;
    assert_eq!(ask(&case, &good, "tools/list", json!({})).await.0, 200);
}

#[tokio::test]
async fn a_list_of_keys_that_could_not_be_read_once_is_read_again() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let (owner, member, _) = case.two().await;
    let (token, _, _) = key(&member, json!({"name": "Desk tool"})).await;
    let notes = case.data().join("people").join(case.account(MEMBER)).join("notes");
    let file = workspace_core::WorkspaceVault::open_or_init(notes, "Notes").unwrap().state_dir().join("clients.json");
    let list = std::fs::read(&file).unwrap();
    // Unreadable for one moment, during which somebody else makes a key and the first is used.
    std::fs::write(&file, b"not yet whole").unwrap();
    key(&owner, json!({"name": "Other tool"})).await;
    ask(&case, &token, "tools/list", json!({})).await;
    std::fs::write(&file, list).unwrap();
    assert_eq!(ask(&case, &token, "tools/list", json!({})).await.0, 200);
}
