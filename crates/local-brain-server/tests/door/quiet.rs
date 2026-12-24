//! Who is woken by a change, and what switching a person off ends.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use app_directory::Settings;
use app_directory::http::Limits;
use crew_core::apps::Hub;
use serde_json::json;

use crate::case::{Browser, Case, Feed, MEMBER, OWNER, Start};
use crate::vendor::{Era, KEY, Vendor};

const OUTSIDER: &str = "outsider@example.invalid";

#[tokio::test]
async fn a_change_wakes_only_the_members_of_its_workspace() {
    let case = Case::new().await;
    let (owner, member, studio) = case.two().await;
    let lab = owner.post("/api/workspaces", json!({"name": "Lab"})).await["id"].as_str().unwrap().to_string();
    let outsider = case.invited(&owner, &lab, OUTSIDER).await;
    let (mut inside, mut outside) = (Feed::open(&member).await, Feed::open(&outsider).await);

    owner.tell_all(&lab).await;
    assert_eq!(outside.woken().await, lab);
    // Signing in somewhere else changes nothing that any window shows.
    case.browser().sign_in(OWNER, "Phone").await;
    owner.tell_all(&studio).await;
    assert_eq!(inside.woken().await, studio, "the member was woken for another workspace first");
    owner.tell_all(&lab).await;
    assert_eq!(outside.woken().await, lab, "the outsider heard of a workspace they are not in");

    // Somebody who was removed hears nothing more of it.
    owner.act(&studio, "people.remove", json!({"address": MEMBER})).await;
    owner.tell_all(&studio).await;
    let own = member.post("/api/workspaces", json!({"name": "Mine"})).await["id"].as_str().unwrap().to_string();
    assert_eq!(inside.woken().await, own);
}

/// What only its owner can see gives a colleague nothing to load, while the owner's other windows hear it.
#[tokio::test]
async fn a_private_change_wakes_no_colleague() {
    let case = Case::new().await;
    let (owner, member, studio) = case.two().await;
    let (mut colleague, mut own) = (Feed::open(&member).await, Feed::open(&owner).await);
    let path = format!("/api/w/{studio}/revision");
    let number = async |of: &Browser| of.get(&path).await["workspace"].as_i64().unwrap();
    let before = (number(&owner).await, number(&member).await);
    owner.act(&studio, "todo.create", json!({"title": "Mine"})).await;
    assert_eq!(own.woken().await, studio);
    assert!(number(&owner).await > before.0);
    assert_eq!(number(&member).await, before.1, "the colleague would load everything again");
    // The first thing the colleague hears is something of their own.
    let theirs = member.post("/api/workspaces", json!({"name": "Mine"})).await["id"].as_str().unwrap().to_string();
    assert_eq!(colleague.woken().await, theirs);
}

#[tokio::test]
async fn switching_a_person_off_ends_their_connected_apps_and_nobody_elses() {
    let vendor = Vendor::start(Era::Modern).await;
    guard::policy::allow_inside(&vendor.base).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let mut settings = Settings::new(folder.path(), || false);
    settings.catalog = vendor.catalog();
    settings.limits = Limits::new(3, 200_000);
    let hub: Arc<Hub> = Hub::open(settings).unwrap();
    let case = Case::with(Start { apps: Some(hub.clone()), ..Start::default() }).await;
    let (owner, _member, _) = case.two().await;
    let key = BTreeMap::from([("token".to_string(), KEY.to_string())]);
    for person in [OWNER, MEMBER] {
        hub.connect(person, "Acme Desk", "key", &key).await.unwrap();
    }
    let connected = |person: &str| hub.overview(person)["connections"].as_array().unwrap().len();
    assert_eq!((connected(OWNER), connected(MEMBER)), (1, 1));

    owner.post("/api/door/people/off", json!({"address": MEMBER})).await;
    for _ in 0..100 {
        if connected(MEMBER) == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!((connected(OWNER), connected(MEMBER)), (1, 0));
}
