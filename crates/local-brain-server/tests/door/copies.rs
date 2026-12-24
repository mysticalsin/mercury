//! A Mac that keeps a copy of its company's backups, against a real server. Between the two stands
//! a wire of the test's own, which notes what was asked and can cut an answer off in the middle.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crew_core::keep::server;
use crew_core::now;
use local_brain_server::company_link::{BackupCopy, Companies};
use reqwest::Method;
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use workspace_core::privacy::{PrivacySettings, remember_cloud_yes, save_privacy_settings};

use super::case::{Browser, Case, MEMBER, PASSWORD, Start, code, refused};

const SECRET: &str = "copying-server-secret-0123456789abcdef";
const OTHER: &str = "another-server-secret-0123456789abcdef";
const DAY: i64 = 24 * 60 * 60 * 1000;

#[derive(Clone)]
struct Wire {
    address: String,
    /// The head of every request, as the Mac sent it.
    asked: Arc<Mutex<Vec<String>>>,
    /// The next download ends after this many bytes of its answer. 0: whole.
    cut: Arc<AtomicUsize>,
    /// Nothing gets through any more.
    down: Arc<AtomicBool>,
    /// A download waits here until this is false again.
    held: Arc<AtomicBool>,
}

impl Wire {
    async fn to(case: &Case) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let here = listener.local_addr().unwrap().to_string();
        let there = case.base.strip_prefix("http://").unwrap().to_string();
        let wire = Wire { address: format!("http://{here}"), asked: Default::default(), cut: Default::default(), down: Default::default(), held: Default::default() };
        // The door of this program is a server, which calls inside only what it was told to.
        guard::policy::allow_inside(&wire.address).unwrap();
        let kept = wire.clone();
        tokio::spawn(async move {
            while let Ok((mac, _)) = listener.accept().await {
                if kept.down.load(Ordering::SeqCst) {
                    continue;
                }
                let (wire, here, there) = (kept.clone(), here.clone(), there.clone());
                tokio::spawn(async move { wire.carry(mac, &here, &there).await });
            }
        });
        wire
    }

    async fn carry(&self, mac: TcpStream, here: &str, there: &str) {
        let server = TcpStream::connect(there).await.unwrap();
        let (mut from_mac, mut to_mac) = mac.into_split();
        let (mut from_server, mut to_server) = server.into_split();
        let left = AtomicUsize::new(0);
        let up = async {
            let mut read = vec![0; 1 << 16];
            while let Ok(got @ 1..) = from_mac.read(&mut read).await {
                let text = String::from_utf8_lossy(&read[..got]).replace(here, there);
                if text.starts_with("GET ") || text.starts_with("POST ") {
                    self.asked.lock().unwrap().push(text.clone());
                    if text.contains("/newest/file") {
                        left.store(self.cut.swap(0, Ordering::SeqCst), Ordering::SeqCst);
                        while self.held.load(Ordering::SeqCst) {
                            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                        }
                    }
                }
                if to_server.write_all(text.as_bytes()).await.is_err() {
                    break;
                }
            }
        };
        let down = async {
            let mut read = vec![0; 1 << 16];
            while let Ok(got @ 1..) = from_server.read(&mut read).await {
                let limit = left.load(Ordering::SeqCst);
                let pass = if limit == 0 { got } else { got.min(limit) };
                if to_mac.write_all(&read[..pass]).await.is_err() || (limit > 0 && limit <= got) {
                    break;
                }
                if limit > 0 {
                    left.store(limit - got, Ordering::SeqCst);
                }
            }
        };
        // Whichever side ends first ends the connection.
        tokio::select! { () = up => {}, () = down => {} }
    }

    fn times(&self, of: &str) -> usize {
        self.asked.lock().unwrap().iter().filter(|head| head.starts_with(of)).count()
    }

    fn downloads(&self) -> usize {
        self.times("GET /api/admin/backup/newest/file ")
    }
}

struct Mac {
    home: TempDir,
    root: TempDir,
    folder: TempDir,
    id: String,
}

impl Mac {
    fn companies(&self) -> Companies {
        Companies::at(self.home.path().into())
    }

    async fn connect(browser: &Browser, wire: &Wire) -> Self {
        let made = browser.post("/api/door/device-code", json!({})).await;
        let (home, root, folder) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
        let companies = Companies::at(home.path().into());
        let connected = companies.connect(root.path(), &wire.address, made["code"].as_str().unwrap(), "My Mac").await;
        let (company, _) = connected.map_err(|why| why.message).unwrap();
        Mac { home, root, folder, id: company.id }
    }

    async fn switch_on(&self, key: &str) -> Result<(), String> {
        let done = self.companies().keep_copies(self.root.path(), &self.id, self.folder.path(), PASSWORD, key).await;
        done.map(drop).map_err(|why| why.message)
    }

    async fn run(&self) -> Result<bool, String> {
        self.companies().copy_now(self.root.path(), &self.id, now()).await.map_err(|why| why.message)
    }

    fn copy(&self) -> BackupCopy {
        self.companies().copies(now()).map_err(|why| why.message).unwrap().remove(0)
    }

    fn files(&self) -> Vec<String> {
        files(self.folder.path())
    }
}

fn files(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).unwrap();
    let mut names: Vec<String> = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

/// A new backup on the server, after the one it makes by itself for its first person.
async fn backup(case: &Case, owner: &Browser) -> server::Made {
    for _ in 0..200 {
        // While the first one is being written down, reading can fail.
        if matches!(server::newest(&case.data()), Ok(Some(_))) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    owner.post("/api/admin/backup", json!({})).await;
    server::newest(&case.data()).unwrap().unwrap()
}

/// A server with an owner, one backup and its key, and the wire to it.
async fn company() -> (Case, Browser, Wire, server::Made, String) {
    let case = Case::with(Start { secret: Some(SECRET), ..Start::default() }).await;
    let owner = case.owner().await;
    let made = backup(&case, &owner).await;
    let key = owner.post("/api/admin/backup/key", json!({})).await["key"].as_str().unwrap().to_string();
    let wire = Wire::to(&case).await;
    (case, owner, wire, made, key)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cut_off_copy_goes_on_is_opened_and_restores_a_new_server() {
    let (_case, _owner, wire, made, key) = company().await;
    let mac = Mac::connect(&_owner, &wire).await;
    mac.switch_on(&key).await.unwrap();
    wire.cut.store((made.size / 2) as usize, Ordering::SeqCst);
    let why = mac.run().await.unwrap_err();
    assert!(why.contains("cut off"), "{why}");
    let part = mac.files();
    assert!(part.len() == 1 && part[0].ends_with(".part"), "{part:?}");
    let have = std::fs::metadata(mac.folder.path().join(&part[0])).unwrap().len();
    assert!(have > 0 && have < made.size, "{have}");
    let copy = mac.copy();
    assert!(copy.problem.contains("cut off") && copy.out_of_date_since > 0 && copy.last.is_none(), "{copy:?}");

    assert_eq!(mac.run().await, Ok(true));
    let asked = wire.asked.lock().unwrap().last().unwrap().clone();
    assert!(asked.contains(&format!("range: bytes={have}-")), "{asked}");
    assert_eq!(mac.files(), std::slice::from_ref(&made.name));
    let copy = mac.copy();
    assert_eq!(copy.last.as_ref().unwrap()["opened"], true);
    assert_eq!((copy.problem.as_str(), copy.out_of_date_since, copy.has_key), ("", 0, true));
    // The key is in no file of this Mac as it was typed.
    let kept = std::fs::read_to_string(mac.home.path().join("company_copies.json")).unwrap();
    assert!(!kept.contains(&key) && !kept.contains(&key.replace('-', "")) && !kept.contains(PASSWORD), "{kept}");
    // Nothing new: nothing is fetched again.
    let before = wire.downloads();
    assert_eq!(mac.run().await, Ok(true));
    assert_eq!(wire.downloads(), before);

    // The copy as it is, on the first page of a new server.
    let second = Case::with(Start { secret: Some(OTHER), ..Start::default() }).await;
    let file = std::fs::read(mac.folder.path().join(&made.name)).unwrap();
    let link = second.door.owner_link().unwrap().unwrap();
    let done = super::backup::restore(&second.browser(), code(&link), &key, file).await;
    assert_eq!(done.status(), 200);
    let done: Value = done.json().await.unwrap();
    assert_eq!(done["counts"]["people"], 1, "{done}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_that_does_not_fit_is_said_and_the_right_one_needs_no_new_download() {
    let (_case, owner, wire, made, key) = company().await;
    let mac = Mac::connect(&owner, &wire).await;
    assert!(mac.switch_on("too short").await.unwrap_err().contains("32"));
    mac.switch_on("0000-0000-0000-0000-0000-0000-0000-0000").await.unwrap();
    let why = mac.run().await.unwrap_err();
    assert!(why.contains("key does not fit"), "{why}");
    assert!(!mac.files().contains(&made.name), "{:?}", mac.files());
    mac.switch_on(&key).await.unwrap();
    let before = wire.downloads();
    assert_eq!(mac.run().await, Ok(true));
    assert_eq!((wire.downloads(), mac.files()), (before, vec![made.name]));
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_key_size_and_checksum_are_checked_and_a_damaged_copy_is_thrown_away() {
    let (case, owner, wire, made, _) = company().await;
    let mac = Mac::connect(&owner, &wire).await;
    mac.switch_on("").await.unwrap();
    // The file on the server no longer is what its list says.
    let file = server::file_of(&case.data(), &made.name).unwrap();
    let good = std::fs::read(&file).unwrap();
    let mut bad = good.clone();
    *bad.last_mut().unwrap() ^= 1;
    std::fs::write(&file, bad).unwrap();
    let why = mac.run().await.unwrap_err();
    assert!(why.contains("did not arrive"), "{why}");
    assert!(mac.files().is_empty(), "{:?}", mac.files());
    std::fs::write(&file, good).unwrap();
    assert_eq!(mac.run().await, Ok(true));
    let copy = mac.copy();
    assert_eq!((copy.last.unwrap()["opened"].clone(), copy.has_key), (json!(false), false));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_full_disk_and_a_folder_that_is_gone_are_said_and_nothing_is_made() {
    let (_case, owner, wire, _, _) = company().await;
    let mac = Mac::connect(&owner, &wire).await;
    mac.switch_on("").await.unwrap();
    let full = mac.companies().with_free(|_| Some(1000));
    let why = full.copy_now(mac.root.path(), &mac.id, now()).await.unwrap_err().message;
    assert!(why.contains("not enough free room"), "{why}");
    assert_eq!((wire.downloads(), mac.files().len()), (0, 0));
    assert!(mac.copy().problem.contains("free room"));

    std::fs::remove_dir(mac.folder.path()).unwrap();
    assert!(mac.run().await.unwrap_err().contains("folder is not there"));
    assert!(!mac.folder.path().exists(), "it must not become a folder of this disk");
    assert!(mac.copy().problem.contains("folder is not there"));
}

#[tokio::test(flavor = "multi_thread")]
async fn seven_are_kept_and_no_other_file_is_touched() {
    let (case, owner, wire, _, _) = company().await;
    let mac = Mac::connect(&owner, &wire).await;
    mac.switch_on("").await.unwrap();
    let foreign = ["holiday.jpg", "mercury-deadbeef-20200101-000000000.mercurybackup"];
    for name in foreign {
        std::fs::write(mac.folder.path().join(name), "mine").unwrap();
    }
    let mut names = Vec::new();
    for count in 1..=9 {
        names.push(backup(&case, &owner).await.name);
        if count == 9 {
            // The person put something of their own under the second name.
            std::fs::write(mac.folder.path().join(&names[1]), "changed by hand").unwrap();
        }
        assert_eq!(mac.run().await, Ok(true));
        let ours = mac.files().len() - foreign.len();
        assert_eq!(ours, count.min(7) + usize::from(count == 9), "after {count}: {:?}", mac.files());
    }
    let left = mac.files();
    assert!(!left.contains(&names[0]), "the oldest went when the eighth was whole");
    assert!(left.contains(&names[1]), "a file that is no longer what Mercury wrote stays");
    for name in foreign {
        assert_eq!(std::fs::read_to_string(mac.folder.path().join(name)).unwrap(), "mine");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_an_allowed_device_of_the_owner_fetches_without_a_recent_password() {
    let case = Case::with(Start { secret: Some(SECRET), ..Start::default() }).await;
    let (owner, member, _) = case.two().await;
    backup(&case, &owner).await;
    let wire = Wire::to(&case).await;
    let theirs = Mac::connect(&member, &wire).await;
    let why = theirs.switch_on("").await.unwrap_err();
    assert!(why.contains("Only the owner"), "{why}");
    assert!(theirs.companies().copies(now()).map_err(|why| why.message).unwrap().is_empty());
    refused(member.try_post("/api/admin/backup/copies", json!({})).await, 403).await;

    let mac = Mac::connect(&owner, &wire).await;
    mac.switch_on("").await.unwrap();
    let mut other = case.browser();
    other.sign_in(super::case::OWNER, "Another laptop").await;
    case.let_pass(11 * 60_000);
    // An old sign-in gets no right.
    let said = refused(other.try_post("/api/admin/backup/copies", json!({})).await, 403).await;
    assert!(said["proof"].is_string(), "{said}");
    let fetch = |browser: &Browser| browser.request(Method::GET, "/api/admin/backup/newest/file").send();
    for (browser, who) in [(&other, "another device of the owner"), (&member, MEMBER)] {
        assert_eq!(fetch(browser).await.unwrap().status(), 403, "{who}");
    }
    // With nobody there, the allowed Mac still gets it.
    assert_eq!(mac.run().await, Ok(true));
    assert!(mac.copy().last.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_right_is_taken_back_on_the_devices_page_and_ends_with_the_sign_in() {
    let (case, owner, wire, _, _) = company().await;
    let mac = Mac::connect(&owner, &wire).await;
    mac.switch_on("").await.unwrap();
    let device = || async {
        let devices = owner.get("/api/door/devices").await;
        devices.as_array().unwrap().iter().find(|d| d["name"] == "My Mac").unwrap().clone()
    };
    let shown = device().await;
    assert_eq!(shown["copies"], true, "{shown}");
    let id = shown["id"].as_str().unwrap().to_string();
    owner.post(&format!("/api/door/devices/{id}/stop-copies"), json!({})).await;
    assert_eq!(device().await["copies"], false);
    let why = mac.run().await.unwrap_err();
    assert!(why.contains("may no longer"), "{why}");
    assert_eq!(wire.downloads(), 0);

    mac.switch_on("").await.unwrap();
    owner.post(&format!("/api/door/devices/{id}/end"), json!({})).await;
    let why = mac.run().await.unwrap_err();
    assert!(why.contains("was signed out"), "{why}");
    let copy = mac.copy();
    assert!(copy.problem.contains("was signed out") && copy.out_of_date_since > 0, "{copy:?}");

    // Sign out everywhere ends it too.
    let again = Mac::connect(&owner, &wire).await;
    again.switch_on("").await.unwrap();
    let console = crew_core::sign_in::Accounts::with_rounds(case.store(), std::num::NonZeroU32::new(10).unwrap());
    console.end_sessions(Some(super::case::OWNER), now()).unwrap();
    assert!(again.run().await.unwrap_err().contains("was signed out"));
    assert_eq!(wire.downloads(), 0);
    // Disconnect takes the copy's settings and its key with it.
    again.companies().disconnect(again.root.path(), &again.id).await.map_err(|why| why.message).unwrap();
    assert!(again.companies().copies(now()).map_err(|why| why.message).unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn two_starts_fetch_once_and_a_day_that_was_missed_is_caught_up() {
    let (case, owner, wire, _, _) = company().await;
    let mac = Mac::connect(&owner, &wire).await;
    mac.switch_on("").await.unwrap();
    let (one, two) = tokio::join!(mac.run(), mac.run());
    assert!(one.is_ok() && two.is_ok(), "{one:?} {two:?}");
    assert_eq!(wire.downloads(), 1);

    let looked = || wire.times("GET /api/admin/backup/newest ");
    let before = looked();
    mac.companies().copy_due(mac.root.path(), now() + 60_000).await;
    assert_eq!(looked(), before, "nothing is owed a minute later");
    // The Mac was away for some days.
    let made = backup(&case, &owner).await;
    mac.companies().copy_due(mac.root.path(), now() + 3 * DAY).await;
    assert_eq!((looked(), wire.downloads()), (before + 1, 2));
    assert!(mac.files().contains(&made.name));

    // Switched off: the files stay, and nothing more is asked.
    let told = mac.companies().stop_copies(mac.root.path(), &mac.id).await;
    assert!(told.map_err(|why| why.message).unwrap());
    mac.companies().copy_due(mac.root.path(), now() + 9 * DAY).await;
    assert_eq!((mac.files().len(), wire.downloads()), (2, 2));
    assert!(owner.get("/api/door/devices").await.as_array().unwrap().iter().all(|d| d["copies"] == false));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_cannot_be_reached_is_said() {
    let (_case, owner, wire, _, _) = company().await;
    let mac = Mac::connect(&owner, &wire).await;
    mac.switch_on("").await.unwrap();
    wire.down.store(true, Ordering::SeqCst);
    let why = mac.run().await.unwrap_err();
    assert!(why.contains("can’t be reached") || why.contains("Offline"), "{why}");
    assert!(mac.copy().out_of_date_since > 0);
}

/// The person's own setting for this Mac.
fn models(mac: &Mac, mode: &str) {
    let settings = PrivacySettings { model_mode: mode.into(), ..PrivacySettings::default() };
    save_privacy_settings(mac.root.path(), settings).unwrap();
    remember_cloud_yes(mac.root.path(), mode == "cloud_enabled").unwrap();
}

fn kept(mac: &Mac) -> Value {
    serde_json::from_slice::<Value>(&std::fs::read(mac.home.path().join("company_copies.json")).unwrap()).unwrap()[0].take()
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_question_that_was_put_counts_as_a_yes() {
    let (_case, owner, wire, _, _) = company().await;
    let mac = Mac::connect(&owner, &wire).await;
    models(&mac, "cloud_enabled");
    mac.switch_on("").await.unwrap();
    assert_eq!(kept(&mac)["asked"], false);
    models(&mac, "on_device_only");
    mac.switch_on("").await.unwrap();
    assert_eq!(kept(&mac)["asked"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_folder_gets_nothing_once_on_device_only_is_on_without_a_yes_for_it() {
    let (_case, owner, wire, _, _) = company().await;
    let mut mac = Mac::connect(&owner, &wire).await;
    let synced = mac.folder.path().join("Library/CloudStorage/Drive");
    std::fs::create_dir_all(&synced).unwrap();
    models(&mac, "cloud_enabled");
    let done = mac.companies().keep_copies(mac.root.path(), &mac.id, &synced, PASSWORD, "").await;
    done.map_err(|why| why.message).unwrap();
    models(&mac, "on_device_only");
    let why = mac.run().await.unwrap_err();
    assert!(why.contains("synced to a cloud"), "{why}");
    assert_eq!((wire.downloads(), files(&synced).len()), (0, 0));
    models(&mac, "cloud_enabled");
    assert_eq!(mac.run().await, Ok(true));
    mac.folder = tempdir().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_key_is_tried_on_the_copy_that_is_there() {
    let (_case, owner, wire, _, key) = company().await;
    let mac = Mac::connect(&owner, &wire).await;
    mac.switch_on(&key).await.unwrap();
    assert_eq!(mac.run().await, Ok(true));
    mac.switch_on("0000-0000-0000-0000-0000-0000-0000-0000").await.unwrap();
    let why = mac.run().await.unwrap_err();
    assert!(why.contains("key does not fit"), "{why}");
    let copy = mac.copy();
    assert_eq!(copy.last.unwrap()["opened"], false);
    mac.switch_on(&key).await.unwrap();
    assert_eq!(mac.run().await, Ok(true));
    assert_eq!((mac.copy().last.unwrap()["opened"].clone(), wire.downloads()), (json!(true), 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_written_while_the_settings_were_saved_is_still_counted() {
    let (_case, owner, wire, made, key) = company().await;
    let mac = Mac::connect(&owner, &wire).await;
    mac.switch_on("").await.unwrap();
    wire.held.store(true, Ordering::SeqCst);
    let (done, ()) = tokio::join!(mac.run(), async {
        for _ in 0..500 {
            if wire.downloads() == 1 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        mac.switch_on(&key).await.unwrap();
        wire.held.store(false, Ordering::SeqCst);
    });
    assert_eq!(done, Ok(true));
    let entry = kept(&mac);
    assert_eq!(entry["written"][0]["name"], json!(made.name), "{entry}");
    assert_eq!((&entry["part"], &entry["last"]["opened"]), (&json!(""), &json!(false)), "{entry}");
    // The new key is tried at the next turn of the clock.
    mac.companies().copy_due(mac.root.path(), now()).await;
    assert_eq!(mac.copy().last.unwrap()["opened"], true);
    assert_eq!(wire.downloads(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_the_organisation_left_out_is_not_told_that_copies_stopped() {
    let (_case, owner, wire, _, _) = company().await;
    let mac = Mac::connect(&owner, &wire).await;
    mac.switch_on("").await.unwrap();
    let named = guard::policy::Policy { enterprise_server: Some("https://ours.invalid".into()), ..Default::default() };
    guard::policy::set_for_test(mac.root.path(), named);
    let told = mac.companies().stop_copies(mac.root.path(), &mac.id).await.map_err(|why| why.message).unwrap();
    assert!(!told);
    assert_eq!(wire.times("POST /api/door/devices/here/stop-copies "), 0);
}
