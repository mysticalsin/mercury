//! Two Macs keep a folder in step with a server, over real connections: the Mac's own code, a
//! connection made with a short code, and the server's routes and rules as they ship.

use std::fs;
use std::path::Path;

use local_brain_server::company_link::Companies;
use reqwest::Method;
use serde_json::json;
use tempfile::TempDir;
use workspace_core::WorkspaceVault;

use crate::case::{Browser, Case, OWNER, Start};

struct Mac {
    _folder: TempDir,
    vault: WorkspaceVault,
    companies: Companies,
    id: String,
}

impl Mac {
    async fn connect(case: &Case, owner: &Browser) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(folder.path().join("notes"), "Mine").unwrap();
        let companies = Companies::at(folder.path().join("home"));
        let code = owner.post("/api/door/device-code", json!({})).await["code"].as_str().unwrap().to_string();
        let (company, _) = companies.connect(vault.root(), &case.base, &code, "Test Mac").await.unwrap();
        Self { _folder: folder, vault, companies, id: company.id }
    }

    fn choose(&self, folder: &str) {
        self.companies.choose_folder(self.vault.root(), &self.vault, &self.id, folder, true).unwrap();
    }

    async fn step(&self) {
        self.companies.step_now(self.vault.root(), &self.vault, &self.id, true).await.unwrap();
        let linked = self.companies.in_step(&self.vault, &self.id).unwrap();
        for (folder, kept) in linked.folders {
            assert_eq!(kept.problem, None, "{folder}");
            assert!(kept.skipped.is_empty(), "{folder}: {:?}", kept.skipped);
        }
    }

    fn put(&self, rel: &str, text: &str) {
        put(self.vault.root(), rel, text);
    }

    fn text(&self, rel: &str) -> String {
        fs::read_to_string(self.vault.root().join(rel)).unwrap_or_default()
    }
}

fn put(root: &Path, rel: &str, text: &str) {
    fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
    fs::write(root.join(rel), text).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn two_macs_and_the_server_hold_the_same_folder() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    // The server runs in this process, so its floor is on for the Macs of this test too.
    guard::policy::allow_inside(&case.base).unwrap();
    let owner = case.owner().await;
    let (first, second) = (Mac::connect(&case, &owner).await, Mac::connect(&case, &owner).await);

    first.put("Projects/Plan.md", "---\n# kept as it is\naliases: [Roadmap]\n---\nquinceplum\n");
    first.put("Projects/Deep/Log.md", "a log\n");
    first.put("Elsewhere/Private.md", "not chosen\n");
    first.choose("Projects");
    first.step().await;
    let account = owner.get("/api/session").await["user"]["instance"].as_str().unwrap().to_string();
    let server = case.data().join("people").join(account).join("notes");
    let there = |rel: &str| fs::read_to_string(server.join(rel)).unwrap_or_default();
    assert_eq!(there("Projects/Plan.md"), first.text("Projects/Plan.md"));
    assert!(!server.join("Elsewhere").exists());
    assert!(owner.get("/api/search?q=quinceplum").await["results"].to_string().contains("Plan"));

    second.choose("Projects");
    second.step().await;
    assert_eq!(second.text("Projects/Plan.md"), first.text("Projects/Plan.md"));
    assert_eq!(second.text("Projects/Deep/Log.md"), "a log\n");

    // An edit on the server's side and a deletion on a Mac travel, and nothing is lost.
    put(&server, "Projects/Deep/Log.md", "a log, and more\n");
    fs::remove_file(first.vault.root().join("Projects/Plan.md")).unwrap();
    first.step().await;
    second.step().await;
    assert_eq!(first.text("Projects/Deep/Log.md"), "a log, and more\n");
    assert_eq!(second.text("Projects/Deep/Log.md"), "a log, and more\n");
    assert!(!second.vault.root().join("Projects/Plan.md").exists() && !server.join("Projects/Plan.md").exists());
    assert!(second.vault.list_trash().iter().any(|item| item.path == "Projects/Plan.md"));
    let linked = second.companies.in_step(&second.vault, &second.id).unwrap();
    assert!(linked.folders["Projects"].since.is_some());

    // Signed out at the server: said, and nothing on the Mac is touched.
    let devices = owner.get("/api/door/devices").await;
    for device in devices.as_array().unwrap().iter().filter(|device| device["here"] != true) {
        owner.post(&format!("/api/door/devices/{}/end", device["id"].as_str().unwrap()), json!({})).await;
    }
    first.put("Projects/New.md", "kumquat\n");
    first.companies.step_now(first.vault.root(), &first.vault, &first.id, true).await.unwrap();
    let linked = first.companies.in_step(&first.vault, &first.id).unwrap();
    assert!(linked.folders["Projects"].problem.as_deref().is_some_and(|why| why.contains("signed out")), "{linked:?}");
    assert_eq!(first.text("Projects/New.md"), "kumquat\n");
    assert!(!server.join("Projects/New.md").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_page_names_the_servers_folders_and_a_yes_covers_only_what_was_shown() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    guard::policy::allow_inside(&case.base).unwrap();
    let owner = case.owner().await;
    let mac = Mac::connect(&case, &owner).await;
    owner.post("/api/step/folder", json!({"folder": "Shared"})).await;
    for n in 0..60 {
        mac.put(&format!("Work/Note {n}.md"), &format!("text {n}\n"));
    }
    mac.choose("Work");
    mac.step().await;
    let settings = mac.vault.root();
    let page = mac.companies.page(settings, &mac.vault, &mac.id).await.unwrap();
    assert!(page["there"].as_array().unwrap().iter().any(|folder| folder == "Shared"), "{page}");
    // What the interface's tests answer with has these, and no others.
    let mut keys: Vec<&String> = page.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["folders", "here", "keep", "keepable", "name", "there", "there_problem"]);

    for n in 0..25 {
        fs::remove_file(mac.vault.root().join(format!("Work/Note {n}.md"))).unwrap();
    }
    mac.step().await;
    let shown = mac.companies.in_step(&mac.vault, &mac.id).unwrap().folders["Work"].waiting.clone();
    assert_eq!(shown.there.len(), 25);
    // More go while the page stays open: the yes does not cover them.
    for n in 25..50 {
        fs::remove_file(mac.vault.root().join(format!("Work/Note {n}.md"))).unwrap();
    }
    mac.put("Work/Another.md", "stays\n");
    mac.step().await;
    mac.companies.answer(&mac.vault, &mac.id, "Work", true, &shown).await.unwrap();
    mac.step().await;
    let account = owner.get("/api/session").await["user"]["instance"].as_str().unwrap().to_string();
    let server = case.data().join("people").join(account).join("notes");
    let left = |n: usize| server.join(format!("Work/Note {n}.md")).exists();
    assert!((0..25).all(|n| !left(n)), "what was shown is deleted");
    assert!((25..50).all(left), "what was not shown is still there");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lock_leaves_the_open_note_in_no_trash_of_the_server_or_another_mac() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    guard::policy::allow_inside(&case.base).unwrap();
    let owner = case.owner().await;
    let (first, second) = (Mac::connect(&case, &owner).await, Mac::connect(&case, &owner).await);
    first.put("Work/Harbour.md", "mulberry\n");
    for mac in [&first, &second] {
        mac.choose("Work");
        mac.step().await;
    }
    let note = first.vault.load_notes().into_iter().find(|n| n.path == "Work/Harbour.md").unwrap();
    first.vault.lock_note(&note.id, "a long passphrase").unwrap();
    first.step().await;
    second.step().await;
    // The other Mac is asked before its open copy goes.
    assert_eq!(second.text("Work/Harbour.md"), "mulberry\n");
    let shown = second.companies.in_step(&second.vault, &second.id).unwrap().folders["Work"].waiting.clone();
    assert_eq!(Vec::from_iter(&shown.locked), ["Work/Harbour.md"]);
    second.companies.answer(&second.vault, &second.id, "Work", true, &shown).await.unwrap();
    second.step().await;
    let account = owner.get("/api/session").await["user"]["instance"].as_str().unwrap().to_string();
    let server = WorkspaceVault::open_or_init(case.data().join("people").join(account).join("notes"), "Mine").unwrap();
    for vault in [&server, &second.vault] {
        assert!(!vault.root().join("Work/Harbour.md").exists());
        assert!(vault.list_trash().is_empty(), "{:?}", vault.list_trash());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_note_the_person_keeps_after_a_lock_stays_on_its_mac_and_is_not_sent() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    guard::policy::allow_inside(&case.base).unwrap();
    let owner = case.owner().await;
    let (first, second) = (Mac::connect(&case, &owner).await, Mac::connect(&case, &owner).await);
    first.put("Work/Harbour.md", "mulberry\n");
    for mac in [&first, &second] {
        mac.choose("Work");
        mac.step().await;
    }
    let note = first.vault.load_notes().into_iter().find(|n| n.path == "Work/Harbour.md").unwrap();
    first.vault.lock_note(&note.id, "a long passphrase").unwrap();
    first.step().await;
    second.step().await;
    let shown = second.companies.in_step(&second.vault, &second.id).unwrap().folders["Work"].waiting.clone();
    second.companies.answer(&second.vault, &second.id, "Work", false, &shown).await.unwrap();
    second.step().await;
    second.step().await;
    let linked = second.companies.in_step(&second.vault, &second.id).unwrap();
    assert!(linked.folders["Work"].waiting.is_empty(), "{linked:?}");
    assert_eq!(second.text("Work/Harbour.md"), "mulberry\n");
    let account = owner.get("/api/session").await["user"]["instance"].as_str().unwrap().to_string();
    assert!(!case.data().join("people").join(account).join("notes/Work/Harbour.md").exists(), "the open words went back");
}

#[tokio::test]
async fn the_routes_take_only_what_is_kept_in_step_and_only_from_somebody_signed_in() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let owner = case.owner().await;
    assert_eq!(case.browser().try_get("/api/step/list?folder=Projects").await.status(), 401);
    for folder in ["..", ".noura", "Tasks", "", "Projects/../.."] {
        assert_eq!(owner.try_get(&format!("/api/step/list?folder={folder}")).await.status(), 422, "{folder}");
    }
    for path in ["../outside.md", ".noura/workspace.yaml", "Projects/.hidden", "Tasks/one.md"] {
        let written = owner.request(Method::PUT, &format!("/api/step/file?path={path}")).body("x").send().await.unwrap();
        assert_eq!(written.status(), 422, "{path}");
        assert_eq!(owner.try_get(&format!("/api/step/file?path={path}")).await.status(), 404, "{path}");
    }
    // A file is replaced only when it is the one that was looked at.
    owner.post("/api/step/folder", json!({"folder": "Projects"})).await;
    let put = |expected: &str| owner.request(Method::PUT, &format!("/api/step/file?path=Projects/a.md{expected}"));
    let done = |response: reqwest::Response| async { response.json::<serde_json::Value>().await.unwrap() };
    assert!(done(put("").body("one").send().await.unwrap()).await["Done"].is_string());
    assert_eq!(done(put("").body("two").send().await.unwrap()).await, json!("Changed"));
    assert_eq!(done(put("&expected=0000000000000000").body("two").send().await.unwrap()).await, json!("Changed"));
    let read = owner.try_get("/api/step/file?path=Projects/a.md").await.text().await.unwrap();
    assert_eq!(read, "one", "{OWNER}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_drops_a_folder_a_few_files_at_a_time_is_asked_about() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    guard::policy::allow_inside(&case.base).unwrap();
    let owner = case.owner().await;
    let mac = Mac::connect(&case, &owner).await;
    for n in 100..200 {
        mac.put(&format!("Projects/{n}.md"), &format!("note {n}\n"));
    }
    mac.choose("Projects");
    mac.step().await;
    let account = owner.get("/api/session").await["user"]["instance"].as_str().unwrap().to_string();
    let server = case.data().join("people").join(account).join("notes");
    let drop_there = |range: std::ops::Range<u32>| range.for_each(|n| fs::remove_file(server.join(format!("Projects/{n}.md"))).unwrap());
    let here = |mac: &Mac| fs::read_dir(mac.vault.root().join("Projects")).unwrap().count();
    let waiting = |mac: &Mac| mac.companies.in_step(&mac.vault, &mac.id).unwrap().folders["Projects"].waiting.clone();

    // A quarter goes as any deletion does; the next few would empty the folder bit by bit.
    drop_there(100..125);
    mac.step().await;
    assert_eq!((here(&mac), waiting(&mac).here.len()), (75, 0));
    drop_there(125..145);
    mac.step().await;
    assert_eq!((here(&mac), waiting(&mac).here.len()), (75, 20));

    // A yes covers them, and a single deletion after it is not asked about.
    mac.companies.answer(&mac.vault, &mac.id, "Projects", true, &waiting(&mac)).await.unwrap();
    mac.step().await;
    assert_eq!(here(&mac), 55);
    drop_there(145..146);
    mac.step().await;
    assert_eq!((here(&mac), waiting(&mac).here.len()), (54, 0));
}
