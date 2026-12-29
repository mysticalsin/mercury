//! Folders of this Mac kept in step with a company's server. Off until a person chooses a folder.
//! What happens to each file is decided by `workspace_core::sync`; here is the far side of it, over
//! the connection's own address and key, and what this Mac remembers, kept with the vault's state
//! and never in the vault.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Path as Part, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{Local, SecondsFormat, Utc};
use reqwest::{Method, RequestBuilder, Response, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::runtime::Handle;
use workspace_core::WorkspaceVault;
use workspace_core::sync::folder::{Folder, MOST_BYTES, folders};
use workspace_core::sync::{Asked, Base, Cut, Deletions, Done, Had, Listing, Memory, Report, Side, Step, key, run_with_progress};

use super::{Companies, Result, Stored, look, may_contact, name, permitted, record, refuse, request, said, send};
use crate::AppState;
use crate::body::Unread;
use crate::reply::{Answer, Fault};

const FILE: &str = "in-step.json";
/// The longest a folder waits for its next round while Mercury is open.
const EVERY: Duration = Duration::from_secs(60);
/// A file of 25 MB over a slow line.
const CARRIES: Duration = Duration::from_secs(300);
const MOST_COPIES: usize = 20;
/// More than the list of a very large folder takes.
const LIST_BYTES: usize = 4 * crate::body::LARGEST;

/// One chosen folder.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// Since when nothing has been waiting.
    pub since: Option<String>,
    /// When a round last reached the server.
    pub last: Option<String>,
    pub problem: Option<String>,
    pub waiting: Deletions,
    pub copies: Vec<String>,
    pub skipped: BTreeMap<String, String>,
    /// The deletions the person agreed to.
    yes: Deletions,
    /// When each file was deleted here without a question, in seconds, for the last day.
    gone: Vec<i64>,
    /// Copies of locked notes, which stay on this Mac.
    stays: BTreeSet<String>,
    base: Base,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Linked {
    pub folders: BTreeMap<String, Kept>,
    /// Notes and folders that stay on this Mac.
    pub keep: BTreeSet<String>,
}

type Saved = BTreeMap<String, Linked>;

/// The file is read, changed and written as one step.
static CHANGING: Mutex<()> = Mutex::new(());
/// One round at a time.
static ROUND: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);

fn file(vault: &WorkspaceVault) -> PathBuf {
    vault.state_dir().join(FILE)
}

fn load(vault: &WorkspaceVault) -> Result<Saved> {
    Ok(workspace_core::files::settings(&file(vault))?.unwrap_or_default())
}

fn change<T>(vault: &WorkspaceVault, step: impl FnOnce(&mut Saved) -> T) -> Result<T> {
    let _held = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut saved = load(vault)?;
    let done = step(&mut saved);
    let content = serde_json::to_vec(&saved).map_err(|error| error.to_string())?;
    workspace_core::write_private(&file(vault), &content)?;
    Ok(done)
}

/// What is known about one folder of one connection, if it is still chosen.
fn in_folder(vault: &WorkspaceVault, id: &str, folder: &str, step: impl FnOnce(&mut Kept)) -> Result<()> {
    change(vault, |saved| {
        if let Some(kept) = saved.get_mut(id).and_then(|linked| linked.folders.get_mut(folder)) {
            step(kept);
        }
    })
}

fn a_day_ago() -> i64 {
    Utc::now().timestamp() - 86_400
}

/// What this Mac remembers about a folder while a round runs.
struct Held {
    vault: WorkspaceVault,
    id: String,
    folder: String,
    base: Base,
    unsaved: usize,
}

impl Memory for Held {
    fn base(&mut self) -> std::result::Result<Base, Cut> {
        Ok(self.base.clone())
    }

    fn record(&mut self, at: &str, had: Option<Had>) -> std::result::Result<(), Cut> {
        match had {
            Some(had) => self.base.insert(at.into(), had),
            None => self.base.remove(at),
        };
        self.unsaved += 1;
        if self.unsaved >= 25 { self.save() } else { Ok(()) }
    }

    fn keep(&mut self, at: &str) -> std::result::Result<(), Cut> {
        let at = at.to_string();
        in_folder(&self.vault, &self.id, &self.folder, |kept| {
            kept.stays.insert(at);
        })
        .map_err(|fault| Cut(fault.message))
    }

    fn gone_lately(&mut self) -> std::result::Result<usize, Cut> {
        let saved = load(&self.vault).map_err(|fault| Cut(fault.message))?;
        let kept = saved.get(&self.id).and_then(|linked| linked.folders.get(&self.folder));
        Ok(kept.map_or(0, |kept| kept.gone.iter().filter(|at| **at > a_day_ago()).count()))
    }

    fn gone(&mut self, _path: &str) -> std::result::Result<(), Cut> {
        in_folder(&self.vault, &self.id, &self.folder, |kept| {
            kept.gone.retain(|at| *at > a_day_ago());
            kept.gone.push(Utc::now().timestamp());
        })
        .map_err(|fault| Cut(fault.message))
    }

    fn save(&mut self) -> std::result::Result<(), Cut> {
        self.unsaved = 0;
        let base = self.base.clone();
        in_folder(&self.vault, &self.id, &self.folder, |kept| kept.base = base).map_err(|fault| Cut(fault.message))
    }
}

/// The server's side of a folder.
struct Far {
    address: String,
    token: String,
    folder: String,
    runtime: Handle,
    changed: bool,
}

impl Far {
    fn url(&self, path: &str, asked: &[(&str, &str)]) -> std::result::Result<String, Cut> {
        let mut url = Url::parse(&format!("{}{path}", self.address)).map_err(|_| Cut("This connection is damaged.".into()))?;
        if !asked.is_empty() {
            url.query_pairs_mut().extend_pairs(asked);
        }
        Ok(url.path().to_string() + &url.query().map(|query| format!("?{query}")).unwrap_or_default())
    }

    fn ask(&self, method: Method, path: &str, asked: &[(&str, &str)], with: impl FnOnce(RequestBuilder) -> RequestBuilder) -> std::result::Result<Response, Cut> {
        let url = self.url(path, asked)?;
        let request = with(request(&self.address, method, &url).map_err(|fault| Cut(fault.message))?.bearer_auth(&self.token));
        let response = self.runtime.block_on(send(&self.address, request)).map_err(|fault| Cut(fault.message))?;
        if response.status() == StatusCode::UNAUTHORIZED {
            return Err(Cut(format!("This Mac was signed out of {}. Connect it again with a new code.", name(&self.address))));
        }
        Ok(response)
    }

    fn refused(&self, response: Response) -> Cut {
        if response.status() == StatusCode::NOT_FOUND {
            return Cut("Your company’s server cannot keep folders in step yet. Ask whoever runs it to update the server.".into());
        }
        Cut(self.runtime.block_on(said(response)).message)
    }

    fn json<T: serde::de::DeserializeOwned>(&self, response: Response) -> std::result::Result<T, Cut> {
        if !response.status().is_success() {
            return Err(self.refused(response));
        }
        let content = self.runtime.block_on(crate::body::bytes(response, LIST_BYTES)).ok();
        content.and_then(|content| serde_json::from_slice(&content).ok()).ok_or_else(|| Cut("The server sent an answer Mercury can’t read.".into()))
    }

    fn done(&mut self, response: Response) -> std::result::Result<Done, Cut> {
        if response.status() == StatusCode::PAYLOAD_TOO_LARGE {
            return Ok(Done::Refused("The server does not take a file this large.".into()));
        }
        let done = self.json(response)?;
        self.changed |= matches!(done, Done::Done(_));
        Ok(done)
    }
}

impl Side for Far {
    fn list(&mut self, folder: &str) -> std::result::Result<Listing, Cut> {
        self.folder = folder.to_string();
        let response = self.ask(Method::GET, "/api/step/list", &[("folder", folder)], |r| r)?;
        self.json(response)
    }

    fn read(&mut self, path: &str) -> std::result::Result<Option<Vec<u8>>, Cut> {
        let response = self.ask(Method::GET, "/api/step/file", &[("path", path)], |r| r.timeout(CARRIES))?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(self.refused(response));
        }
        // Counted while it arrives, so that no answer can fill the memory.
        let content = self.runtime.block_on(crate::body::bytes(response, MOST_BYTES as usize)).map_err(|unread| {
            Cut(match unread {
                Unread::TooLarge => format!("The server sent more than 25 MB for {path}, so this round stopped."),
                Unread::Broken => "The file did not arrive whole.".into(),
            })
        })?;
        Ok(Some(content))
    }

    fn write(&mut self, path: &str, content: &[u8], expected: Option<&str>) -> std::result::Result<Done, Cut> {
        let mut asked = vec![("path", path)];
        asked.extend(expected.map(|expected| ("expected", expected)));
        let content = content.to_vec();
        let response = self.ask(Method::PUT, "/api/step/file", &asked, |r| r.timeout(CARRIES).body(content))?;
        self.done(response)
    }

    fn trash(&mut self, path: &str, expected: &str) -> std::result::Result<Done, Cut> {
        let body = json!({"path": path, "expected": expected, "folder": self.folder});
        let response = self.ask(Method::POST, "/api/step/trash", &[], |r| r.json(&body))?;
        self.done(response)
    }

    fn rename(&mut self, from: &str, to: &str, expected: &str) -> std::result::Result<Done, Cut> {
        let body = json!({"path": from, "to": to, "expected": expected});
        let response = self.ask(Method::POST, "/api/step/rename", &[], |r| r.json(&body))?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(Done::Refused("Your company’s server cannot change only the capitals or accents of a name yet. Ask whoever runs it to update the server.".into()));
        }
        self.done(response)
    }

    // A server of before this takes the file to its trash, as it did then.
    fn moved(&mut self, path: &str, expected: &str, to: &str) -> std::result::Result<Done, Cut> {
        let body = json!({"path": path, "expected": expected, "folder": self.folder, "moved_to": to});
        let response = self.ask(Method::POST, "/api/step/trash", &[], |r| r.json(&body))?;
        self.done(response)
    }

    fn locked_as(&mut self, path: &str, note: &str) -> std::result::Result<Option<String>, Cut> {
        let body = json!({"path": path, "note": note});
        let response = self.ask(Method::POST, "/api/step/locked", &[], |r| r.json(&body))?;
        Ok(self.json::<Value>(response)?["locked"].as_str().map(String::from))
    }

    fn close(&mut self, path: &str, expected: &str, note: &str, locked: &str) -> std::result::Result<Done, Cut> {
        let body = json!({"path": path, "expected": expected, "folder": self.folder, "note": note, "locked": locked});
        let response = self.ask(Method::POST, "/api/step/trash", &[], |r| r.json(&body))?;
        self.done(response)
    }

    fn make(&mut self, folder: &str) -> std::result::Result<(), Cut> {
        let body = json!({"folder": folder});
        let response = self.ask(Method::POST, "/api/step/folder", &[], |r| r.json(&body))?;
        self.json::<Value>(response).map(drop)
    }
}

fn stamp() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[derive(Clone, Copy, Default)]
struct RoundProgress {
    done: usize,
    total: usize,
}

static PROGRESS: LazyLock<Mutex<HashMap<(String, String), RoundProgress>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn set_progress(company_id: &str, folder: &str, done: usize, total: usize) {
    let mut map = PROGRESS.lock().unwrap_or_else(PoisonError::into_inner);
    map.insert((company_id.to_string(), folder.to_string()), RoundProgress { done, total });
}

fn clear_progress(company_id: &str, folder: &str) {
    let mut map = PROGRESS.lock().unwrap_or_else(PoisonError::into_inner);
    map.remove(&(company_id.to_string(), folder.to_string()));
}

fn get_progress(company_id: &str, folder: &str) -> Option<RoundProgress> {
    let map = PROGRESS.lock().unwrap_or_else(PoisonError::into_inner);
    map.get(&(company_id.to_string(), folder.to_string())).copied()
}

struct ProgressGuard {
    company_id: String,
    folder: String,
}

impl ProgressGuard {
    fn new(company_id: &str, folder: &str) -> Self {
        set_progress(company_id, folder, 0, 0);
        Self { company_id: company_id.to_string(), folder: folder.to_string() }
    }
}

impl Drop for ProgressGuard {
    fn drop(&mut self) {
        clear_progress(&self.company_id, &self.folder);
    }
}

/// One round of one folder, away from the threads that answer requests.
struct One {
    vault: WorkspaceVault,
    settings: PathBuf,
    company: Stored,
    token: String,
    from: String,
}

impl One {
    fn run(&self, folder: &str, linked: &Linked, runtime: Handle) -> std::result::Result<Report, Cut> {
        let Some(known) = linked.folders.get(folder) else { return Ok(Report::default()) };
        let _guard = ProgressGuard::new(&self.company.id, folder);
        let kept: BTreeSet<String> = linked.keep.iter().chain(&known.stays).map(|path| key(path)).collect();
        // What an earlier Mercury wrote down, under the names' keys of today.
        let base = known.base.values().map(|had| (key(&had.path), Had { of: had.of.as_deref().map(key), ..had.clone() })).collect();
        let mut memory = Held { vault: self.vault.clone(), id: self.company.id.clone(), folder: folder.into(), base, unsaved: 0 };
        let mut here = Folder::new(self.vault.clone());
        let mut there = Far { address: self.company.address.clone(), token: self.token.clone(), folder: String::new(), runtime, changed: false };
        let date = Local::now().format("%Y-%m-%d").to_string();
        let asked = Asked { folder, kept: &kept, yes: &known.yes, date: &date, from: &self.from };
        let company_id = self.company.id.clone();
        let report = run_with_progress(
            &mut here,
            &mut there,
            &mut memory,
            &asked,
            &mut |plan| {
                let sends = plan.count(Step::Send) + plan.count(Step::Both) + plan.renamed_there();
                let deletions = plan.count(Step::TrashThere);
                if sends + deletions == 0 {
                    return Ok(());
                }
                // Written down before anything leaves.
                let outcome = format!("Keeping {folder} in step: sending {sends} changed files and {deletions} deletions");
                record(&self.settings, "sync", &self.company.address, &outcome).map_err(|fault| Cut(fault.message))
            },
            &mut |done, total| set_progress(&company_id, folder, done, total),
        );
        let saved = memory.save();
        if there.changed {
            let _ = there.ask(Method::POST, "/api/step/settle", &[], |r| r.json(&json!({})));
        }
        let report = report?;
        saved?;
        Ok(report)
    }
}

/// Puts what a round found where the page reads it.
fn note_down(kept: &mut Kept, outcome: std::result::Result<Report, Cut>) {
    match outcome {
        Ok(report) => {
            let now = stamp();
            let in_step = report.in_step();
            kept.since = in_step.then(|| kept.since.take().unwrap_or_else(|| now.clone()));
            kept.last = Some(now);
            kept.problem = report.stopped;
            if report.waiting.is_empty() {
                kept.yes = Deletions::default();
            }
            kept.waiting = report.waiting;
            kept.skipped = report.skipped;
            kept.copies.extend(report.copies);
            let over = kept.copies.len().saturating_sub(MOST_COPIES);
            kept.copies.drain(..over);
        }
        Err(cut) => {
            kept.since = None;
            kept.problem = Some(cut.0);
        }
    }
}

/// Refuses to rename or delete a folder while it, one inside it or one around it is kept in step:
/// the server would take that for notes to delete there.
pub fn free_to_move(vault: &WorkspaceVault, folder: &str) -> Result<()> {
    let within = |one: &str, other: &str| one.strip_prefix(other).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    let at = key(folder.trim());
    let held = load(vault)?.values().flat_map(|linked| linked.folders.keys()).find(|kept| within(&at, &key(kept)) || within(&key(kept), &at)).cloned();
    match held {
        Some(kept) => Err(refuse(format!(
            "The folder {kept} is kept in step with your company. Switch that off on the Company page first, then try again."
        ))),
        None => Ok(()),
    }
}

impl Companies {
    /// The folders of this vault that are kept in step over one connection.
    pub fn in_step(&self, vault: &WorkspaceVault, id: &str) -> Result<Linked> {
        Ok(load(vault)?.remove(id).unwrap_or_default())
    }

    /// Chooses a folder, or stops keeping it. Nothing is deleted on either side by stopping.
    pub fn choose_folder(&self, settings: &Path, vault: &WorkspaceVault, id: &str, folder: &str, on: bool) -> Result<()> {
        let company = self.find(id)?;
        if !on {
            return change(vault, |saved| {
                if let Some(linked) = saved.get_mut(id) {
                    linked.folders.remove(folder);
                }
            });
        }
        if !vault.can_keep_in_step(folder) {
            return Err(refuse("This folder cannot be kept in step."));
        }
        let at = key(folder);
        let within = |one: &str, other: &str| one.strip_prefix(other).is_some_and(|rest| rest.starts_with('/'));
        if self.in_step(vault, id)?.folders.keys().any(|known| within(&at, &key(known)) || within(&key(known), &at)) {
            return Err(refuse("A folder inside this one, or around it, is kept in step already."));
        }
        permitted(settings, &company.address)?;
        record(settings, "sync", &company.address, &format!("Keeping the folder {folder} in step from now on"))?;
        change(vault, |saved| {
            saved.entry(id.into()).or_default().folders.entry(folder.into()).or_default();
        })
    }

    pub fn keep_here(&self, vault: &WorkspaceVault, id: &str, path: &str, on: bool) -> Result<()> {
        self.find(id)?;
        let path = path.trim().trim_matches('/').to_string();
        if path.is_empty() {
            return Err(refuse("Choose a note or a folder."));
        }
        change(vault, |saved| {
            let keep = &mut saved.entry(id.into()).or_default().keep;
            keep.retain(|known| key(known) != key(&path));
            if on {
                keep.insert(path);
            }
        })
    }

    /// The person's answer to deletions that wait: yes deletes them, no brings the files back to
    /// the side that no longer has them. An open file that a lock would take stays on this Mac
    /// instead, and is not sent. The answer covers the files of `shown`, which the person saw, and
    /// not what has come to wait since.
    pub async fn answer(&self, vault: &WorkspaceVault, id: &str, folder: &str, delete: bool, shown: &Deletions) -> Result<()> {
        // Not while a round runs, which would write over the answer.
        let _one = ROUND.lock().await;
        in_folder(vault, id, folder, |kept| {
            let waiting = &mut kept.waiting;
            let answered = Deletions {
                here: waiting.here.intersection(&shown.here).cloned().collect(),
                there: waiting.there.intersection(&shown.there).cloned().collect(),
                locked: waiting.locked.intersection(&shown.locked).cloned().collect(),
            };
            waiting.here.retain(|path| !answered.here.contains(path));
            waiting.there.retain(|path| !answered.there.contains(path));
            waiting.locked.retain(|path| !answered.locked.contains(path));
            // The person has looked: the count of what went unasked starts again.
            if !answered.here.is_empty() {
                kept.gone.clear();
            }
            if delete {
                kept.yes = answered;
            } else {
                kept.stays.extend(answered.locked.iter().map(|path| key(path)));
                kept.base.retain(|_, had| !answered.here.contains(&had.path) && !answered.there.contains(&had.path));
            }
        })
    }

    /// Sends a file that was held back because of a lock, at the person's word: what was known of
    /// it is forgotten, so that it goes as a new file.
    pub async fn send_again(&self, vault: &WorkspaceVault, id: &str, folder: &str, path: &str) -> Result<()> {
        self.find(id)?;
        let _one = ROUND.lock().await;
        let at = key(path);
        in_folder(vault, id, folder, |kept| {
            let base = &kept.base;
            // With the files that are attached to it.
            kept.stays.retain(|known| *known != at && base.get(known).and_then(|had| had.of.as_deref()) != Some(&at));
            kept.base.retain(|known, had| *known != at && had.of.as_deref() != Some(&at));
        })
    }

    /// The page about what is in step: for each chosen folder since when, and what waits.
    pub async fn page(&self, settings: &Path, vault: &WorkspaceVault, id: &str) -> Result<Value> {
        let company = self.find(id)?;
        let linked = self.in_step(vault, id)?;
        let (there, there_problem) = match self.folders_there(settings, &company).await {
            Ok(there) => (there, None),
            Err(why) => (Vec::new(), Some(why.message)),
        };
        let shown: Vec<Value> = linked
            .folders
            .iter()
            .map(|(folder, kept)| {
                // As the file is spelled, where that is known.
                let spelled = |at: &String| -> String {
                    let had = kept.base.get(at).map(|had| &had.path);
                    had.or_else(|| kept.copies.iter().find(|copy| key(copy) == *at)).unwrap_or(at).clone()
                };
                let progress = get_progress(id, folder);
                let mut item = json!({
                    "folder": folder, "since": kept.since, "last": kept.last, "problem": kept.problem,
                    "waiting": kept.waiting, "copies": kept.copies, "skipped": kept.skipped, "files": kept.base.len(),
                    "stays": kept.stays.iter().map(spelled).collect::<Vec<_>>(),
                    "running": progress.is_some(),
                });
                if let Some(p) = progress {
                    item["progress"] = json!({"done": p.done, "total": p.total});
                }
                item
            })
            .collect();
        let here = folders(vault);
        // What can be kept on this Mac: the folders and files under the chosen folders.
        let under = |path: &str| linked.folders.keys().any(|folder| path.strip_prefix(folder.as_str()).is_some_and(|rest| rest.starts_with('/')));
        let mut keepable: BTreeSet<String> = here.iter().filter(|path| under(path)).cloned().collect();
        keepable.extend(linked.folders.values().flat_map(|kept| kept.base.values()).filter(|had| had.of.is_none()).map(|had| had.path.clone()));
        Ok(json!({
            "name": name(&company.address), "folders": shown, "here": here, "there": there, "there_problem": there_problem,
            "keep": linked.keep, "keepable": keepable,
        }))
    }

    /// The folders of the person's notes on the server. Opening the page never asks for a yes.
    async fn folders_there(&self, settings: &Path, company: &Stored) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct There {
            folders: Vec<String>,
        }
        permitted(settings, &company.address)?;
        guard::policy::outbound(Some(settings), &company.address, false).map_err(|refused| refuse(refused.message))?;
        let asked = request(&company.address, Method::GET, "/api/step/folders")?.bearer_auth(self.key(company)?);
        let response = send(&company.address, asked).await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Err(refuse("Your company’s server cannot keep folders in step yet. Ask whoever runs it to update the server."));
        }
        if !response.status().is_success() {
            return Err(said(response).await);
        }
        let content = crate::body::bytes(response, LIST_BYTES).await.ok();
        let there: There = content.and_then(|content| serde_json::from_slice(&content).ok()).ok_or_else(|| refuse("The server sent an answer Mercury can’t read."))?;
        Ok(there.folders)
    }

    /// One round for every chosen folder. `by_hand` is a person's own press, which may ask for a
    /// yes to the address; a round that starts by itself never asks.
    pub async fn step_now(&self, settings: &Path, vault: &WorkspaceVault, id: &str, by_hand: bool) -> Result<()> {
        let company = self.find(id)?;
        let _one = ROUND.lock().await;
        let linked = self.in_step(vault, id)?;
        if linked.folders.is_empty() {
            return Ok(());
        }
        let ready = async {
            let token = self.key(&company)?;
            if by_hand {
                may_contact(settings, &company.address)?;
            } else {
                permitted(settings, &company.address)?;
                guard::policy::outbound(Some(settings), &company.address, false).map_err(|refused| refuse(refused.message))?;
            }
            look(&company.address).await?;
            Ok::<_, Fault>(token)
        };
        let token = match ready.await {
            Ok(token) => token,
            Err(why) => {
                for folder in linked.folders.keys() {
                    clear_progress(id, folder);
                    in_folder(vault, id, folder, |kept| note_down(kept, Err(Cut(why.message.clone()))))?;
                }
                return Err(why);
            }
        };
        let one = One { vault: vault.clone(), settings: settings.into(), company, token, from: workspace_core::detect_device_name() };
        let (id, runtime) = (id.to_string(), Handle::current());
        let done = tokio::task::spawn_blocking(move || {
            for folder in linked.folders.keys() {
                let outcome = one.run(folder, &linked, runtime.clone());
                in_folder(&one.vault, &id, folder, |kept| note_down(kept, outcome))?;
            }
            one.vault.settle_arrived();
            Ok::<_, Fault>(())
        });
        done.await.map_err(|_| refuse("Mercury could not finish this because of an error of its own."))?
    }

    /// What this Mac remembered about a connection that is gone.
    pub fn forget_in_step(&self, vault: &WorkspaceVault, id: &str) -> Result<()> {
        if !file(vault).exists() {
            return Ok(());
        }
        change(vault, |saved| {
            saved.remove(id);
        })
    }
}

/// Keeps every chosen folder in step while Mercury is open.
pub(crate) async fn tick(app: &AppState) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let vault = app.current_vault();
    if !file(&vault).exists() {
        return;
    }
    {
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if last.is_some_and(|at| at.elapsed() < EVERY) {
            return;
        }
        *last = Some(Instant::now());
    }
    let Ok(saved) = load(&vault) else { return };
    let settings = app.settings_root(&vault);
    let mut changed = false;
    for (id, linked) in saved {
        if linked.folders.is_empty() {
            continue;
        }
        // The reason is kept with the folder and shown on its page.
        let _ = Companies::here().step_now(&settings, &vault, &id, false).await;
        changed = true;
    }
    if changed && let Err(why) = app.note_locks_changed() {
        tracing::warn!("Runs that read locked notes could not be checked: {why}");
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    folder: String,
    on: bool,
    #[serde(default)]
    background: bool,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Now {
    #[serde(default)]
    background: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Keeping {
    path: String,
    on: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answered {
    folder: String,
    delete: bool,
    /// The deletions the page showed.
    waiting: Deletions,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Again {
    folder: String,
    path: String,
}

type App = State<AppState>;

async fn shown(app: AppState, id: String) -> Answer {
    let vault = app.current_vault();
    let settings = app.settings_root(&vault);
    Ok(Json(Companies::here().page(&settings, &vault, &id).await?))
}

async fn open_page(State(app): App, Part(id): Part<String>) -> Answer {
    shown(app, id).await
}

fn spawn_round(app: AppState, settings: PathBuf, vault: WorkspaceVault, id: String, folders: Vec<String>) {
    for folder in &folders {
        set_progress(&id, folder, 0, 0);
    }
    tokio::spawn(async move {
        let _ = Companies::here().step_now(&settings, &vault, &id, true).await;
        for folder in &folders {
            clear_progress(&id, folder);
        }
        if let Err(why) = app.note_locks_changed() {
            tracing::warn!("Runs that read locked notes could not be checked: {why}");
        }
    });
}

async fn choose(State(app): App, Part(id): Part<String>, Json(asked): Json<Choice>) -> Answer {
    let (vault, settings) = (app.current_vault(), app.settings_root(&app.current_vault()));
    Companies::here().choose_folder(&settings, &vault, &id, &asked.folder, asked.on)?;
    if asked.on {
        if asked.background {
            spawn_round(app.clone(), settings, vault, id.clone(), vec![asked.folder]);
        } else {
            // What goes wrong is kept with the folder and shown on the page.
            let _ = Companies::here().step_now(&settings, &vault, &id, true).await;
        }
    }
    shown(app, id).await
}

async fn keep(State(app): App, Part(id): Part<String>, Json(asked): Json<Keeping>) -> Answer {
    Companies::here().keep_here(&app.current_vault(), &id, &asked.path, asked.on)?;
    shown(app, id).await
}

async fn answer(State(app): App, Part(id): Part<String>, Json(asked): Json<Answered>) -> Answer {
    let (vault, settings) = (app.current_vault(), app.settings_root(&app.current_vault()));
    Companies::here().answer(&vault, &id, &asked.folder, asked.delete, &asked.waiting).await?;
    let _ = Companies::here().step_now(&settings, &vault, &id, true).await;
    shown(app, id).await
}

async fn send_held(State(app): App, Part(id): Part<String>, Json(asked): Json<Again>) -> Answer {
    let (vault, settings) = (app.current_vault(), app.settings_root(&app.current_vault()));
    Companies::here().send_again(&vault, &id, &asked.folder, &asked.path).await?;
    let _ = Companies::here().step_now(&settings, &vault, &id, true).await;
    shown(app, id).await
}

async fn now(State(app): App, Part(id): Part<String>, body: Option<Json<Now>>) -> Answer {
    let (vault, settings) = (app.current_vault(), app.settings_root(&app.current_vault()));
    if body.is_some_and(|Json(n)| n.background) {
        let folders: Vec<String> = Companies::here().in_step(&vault, &id)?.folders.into_keys().collect();
        if !folders.is_empty() {
            spawn_round(app.clone(), settings, vault, id.clone(), folders);
        }
        return shown(app, id).await;
    }
    Companies::here().step_now(&settings, &vault, &id, true).await?;
    if let Err(why) = app.note_locks_changed() {
        tracing::warn!("Runs that read locked notes could not be checked: {why}");
    }
    shown(app, id).await
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/company/{id}/step", get(open_page).post(choose))
        .route("/api/company/{id}/step/keep", post(keep))
        .route("/api/company/{id}/step/answer", post(answer))
        .route("/api/company/{id}/step/now", post(now))
        .route("/api/company/{id}/step/send", post(send_held))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_kept_in_step_and_what_is_around_it_cannot_be_moved() {
        let dir = tempfile::tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Notes").unwrap();
        change(&vault, |saved| saved.entry("acme".into()).or_default().folders.insert("Work/Bids".into(), Kept::default())).unwrap();
        for held in ["Work/Bids", "Work", "Work/Bids/2026"] {
            let why = free_to_move(&vault, held).unwrap_err().message;
            assert!(why.contains("Switch that off on the Company page"), "{held}: {why}");
        }
        free_to_move(&vault, "Work/Other").unwrap();
    }
}
