//! What the person at this computer lets agents reach, chosen in Settings.

use std::fs;

use serde_json::json;

use crate::case::{Case, OTHER, OWNER, refused};

#[tokio::test]
async fn folders_and_tool_addresses_are_chosen_by_the_person_at_this_computer() {
    let case = Case::new();
    let me = case.serve(OWNER).await;
    let board = tempfile::Builder::new().prefix("board").tempdir().unwrap();
    let board = board.path().canonicalize().unwrap();
    let choice = json!({"folders": {"Board": board}, "saveFolders": ["Board"], "toolUrls": ["http://127.0.0.1:8765/mcp"]});
    let saved = me.post("/api/computer", choice.clone()).await;
    assert_eq!((&saved["folders"], &saved["saveFolders"]), (&choice["folders"], &choice["saveFolders"]));
    assert_eq!(saved["restartNeeded"], true);
    assert_eq!(me.get("/api/computer").await, saved);

    // Another identity on this database neither sees nor changes it.
    let other = case.serve(OTHER).await;
    assert_eq!(other.get("/api/computer").await["folders"], json!({}));
    other.post("/api/computer", json!({"folders": {}, "saveFolders": [], "toolUrls": []})).await;
    assert_eq!(me.get("/api/computer").await, saved);
    let anonymous = me.http.post(format!("{}/api/computer", me.base)).json(&choice).send().await.unwrap();
    assert!(anonymous.status().is_client_error());

    // The next start offers them.
    let next = case.studio().await.0;
    let can = next.get("/api/session").await["capabilities"].clone();
    assert_eq!((&can["folders"], &can["saveFolders"], &can["localTools"]), (&json!(["Board"]), &json!(["Board"]), &json!(true)));
    assert_eq!(next.get("/api/computer").await["restartNeeded"], false);
}

#[tokio::test]
async fn a_tool_address_counts_at_once() {
    let case = Case::new();
    let me = case.serve(OWNER).await;
    assert_eq!(me.get("/api/session").await["capabilities"]["localTools"], false);
    let saved = me.post("/api/computer", json!({"folders": {}, "saveFolders": [], "toolUrls": ["http://127.0.0.1:8765/mcp"]})).await;
    assert_eq!(saved["restartNeeded"], false);
    assert_eq!(me.get("/api/session").await["capabilities"]["localTools"], true);
}

#[tokio::test]
async fn deleting_the_account_drops_what_it_chose_for_agents() {
    let case = Case::new();
    let me = case.serve(OWNER).await;
    let board = tempfile::Builder::new().prefix("board").tempdir().unwrap();
    let board = board.path().canonicalize().unwrap();
    let choice = json!({"folders": {"Board": board}, "saveFolders": ["Board"], "toolUrls": ["http://127.0.0.1:8765/mcp"]});
    me.post("/api/computer", choice).await;
    let review = me.get("/api/account/removal").await;
    me.post("/api/account/removal", json!({"email": OWNER, "review": review})).await;

    // A new account at the same address.
    let next = case.serve(OWNER).await;
    let chosen = next.get("/api/computer").await;
    assert_eq!((&chosen["folders"], &chosen["toolUrls"]), (&json!({}), &json!([])));
}

#[tokio::test]
async fn private_places_and_other_addresses_cannot_be_chosen() {
    let case = Case::new();
    let me = case.serve(OWNER).await;
    let home = directories::UserDirs::new().unwrap().home_dir().to_path_buf();
    let inside = case.folder().join("inside");
    fs::create_dir(&inside).unwrap();
    let dotted = tempfile::Builder::new().prefix("board").tempdir().unwrap();
    let dotted = dotted.path().join(".aws");
    fs::create_dir(&dotted).unwrap();
    let choose = |path: &std::path::Path| json!({"folders": {"Bad": path}, "saveFolders": [], "toolUrls": []});
    let missing = home.join("no-such-folder-for-mercury");
    for path in [std::path::Path::new("/"), &home, &home.join("Library"), &case.folder(), &inside, &dotted, &missing] {
        refused(me.try_post("/api/computer", choose(path)).await, 422).await;
    }
    for choice in [
        json!({"folders": {}, "saveFolders": ["Board"], "toolUrls": []}),
        json!({"folders": {}, "saveFolders": [], "toolUrls": ["https://example.com/mcp"]}),
    ] {
        refused(me.try_post("/api/computer", choice).await, 422).await;
    }
}
