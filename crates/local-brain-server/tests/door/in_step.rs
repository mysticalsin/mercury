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
