//! What the person at this computer lets agents reach: folders to read, folders to save to and
//! local tool addresses. It is kept beside the workspace, never in a vault, and read at the start.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use axum::routing::get;
use axum::{Json, Router};
use crew_core::actions::{self, Act};
use crew_core::tool_protocol::endpoint;
use crew_core::{Config, Error, Result, valid};
use directories::UserDirs;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Body, CrewState, Reply};

const FILE: &str = "connected.json";
const MOST: usize = 20;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Choice {
    folders: BTreeMap<String, PathBuf>,
    save_folders: Vec<String>,
    tool_urls: Vec<String>,
}

pub fn routes() -> Router<CrewState> {
    Router::new().route("/api/computer", get(show).post(choose))
}

/// One entry for each identity that uses this database, so none changes another's.
fn saved(db: &Path) -> Result<BTreeMap<String, Choice>> {
    let damaged = || Error::new(500, "The list of chosen folders is damaged. Choose them again.");
    match fs::read(db.with_file_name(FILE)) {
        Ok(text) => serde_json::from_slice(&text).map_err(|_| damaged()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(_) => Err(damaged()),
    }
}

fn store(db: &Path, all: &BTreeMap<String, Choice>) -> Result<()> {
    let (file, next) = (db.with_file_name(FILE), db.with_file_name("connected.json.new"));
    let written = serde_json::to_vec_pretty(all)
        .map_err(std::io::Error::from)
        .and_then(|text| fs::write(&next, text))
        .and_then(|()| fs::rename(&next, &file));
    written.map_err(|_| Error::new(500, "The choice could not be saved on this computer."))
}

/// Drops what a deleted account chose, so that a new one at its address starts with nothing. A
/// damaged list grants nothing and is left as it is.
pub fn forget(db: &Path, actor: &str) -> Result<()> {
    let Ok(mut all) = saved(db) else { return Ok(()) };
    if all.remove(actor).is_none() {
        return Ok(());
    }
    store(db, &all)
}

/// Adds what `actor` chose to the start options. A folder that no longer passes is left out.
pub fn apply(db: &Path, actor: &str, config: &mut Config) -> Choice {
    let chosen = saved(db).map(|mut all| all.remove(actor).unwrap_or_default());
    let chosen = chosen.unwrap_or_else(|error| {
        tracing::warn!("{}", error.message);
        Choice::default()
    });
    for (name, path) in &chosen.folders {
        let taken = config.folders.keys().any(|other| other.to_lowercase() == name.to_lowercase());
        match allowed(db, config.vault.as_deref(), path) {
            Ok(path) if !taken => {
                config.folders.insert(name.clone(), path);
                if chosen.save_folders.contains(name) {
                    config.save_folders.push(name.clone());
                }
            }
            Ok(_) => {}
            Err(error) => tracing::warn!("The folder {name} is left out: {}", error.message),
        }
    }
    config.save_folders.sort();
    let urls = chosen.tool_urls.iter().filter(|url| endpoint(url).is_ok() && !config.tool_urls.contains(url));
    let urls: Vec<String> = urls.cloned().collect();
    config.tool_urls.extend(urls);
    chosen
}

/// The folder without links, when agents may be given it.
fn allowed(db: &Path, vault: Option<&Path>, path: &Path) -> Result<PathBuf> {
    const OWN: &str = "Choose another folder. Mercury’s own folders, system folders, your home folder as a \
        whole and folders that hold passwords or app data can’t be shared.";
    let real = path.is_absolute().then(|| path.canonicalize().ok()).flatten();
    let real = real.filter(|real| real.is_dir());
    let real = real.ok_or_else(|| Error::new(422, "Choose a folder that exists on this computer."))?;
    let settled = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.into());
    let overlaps = |other: &Path| {
        let other = settled(other);
        real.starts_with(&other) || other.starts_with(&real)
    };
    let home = UserDirs::new().map(|dirs| settled(dirs.home_dir()));
    let home = home.ok_or_else(|| Error::new(500, "The home folder is unavailable."))?;

    let mut own = vec![workspace_core::state::base_dir(), super::launch::default_vault()];
    own.extend(vault.map(Path::to_path_buf));
    own.extend(db.parent().map(Path::to_path_buf));
    let system = [
        "/System", "/Library", "/usr", "/bin", "/sbin", "/etc", "/private/etc", "/private/var/db",
        "/private/var/root", "/dev", "/proc", "/sys", "/boot", "/root", "C:\\Windows", "C:\\Program Files",
    ];
    let synced = ["Library/CloudStorage", "Library/Mobile Documents"].map(|part| home.join(part));
    let app_data = (real.starts_with(home.join("Library")) && !synced.iter().any(|at| real.starts_with(at)))
        || real.starts_with(home.join("AppData"));
    // Hidden folders hold keys and settings, such as .ssh and .aws.
    let hidden = real.components().any(|part| part.as_os_str().to_string_lossy().starts_with('.'));
    valid(
        !hidden
            && !app_data
            && !home.starts_with(&real)
            && !own.iter().any(|folder| overlaps(folder))
            && !system.iter().any(|folder| overlaps(Path::new(folder))),
        OWN,
    )?;
    guard::policy::Policy::current(vault).folder(&real).map_err(|why| Error::new(403, why.message))?;
    Ok(real)
}

/// The choice as it will be kept: real paths, known names, local addresses.
fn checked(db: &Path, vault: Option<&Path>, mut choice: Choice) -> Result<Choice> {
    static LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\w[\w .()-]{0,62}$").expect("label"));
    valid(choice.folders.len() <= MOST && choice.tool_urls.len() <= MOST, "Choose up to 20 of each.")?;
    let mut names = Vec::new();
    for (name, path) in &mut choice.folders {
        let lower = name.to_lowercase();
        valid(
            name == name.trim() && LABEL.is_match(name) && !names.contains(&lower),
            "Give each folder its own short name, using letters, numbers, spaces, dots or dashes.",
        )?;
        names.push(lower);
        *path = allowed(db, vault, path)?;
    }
    choice.save_folders.sort();
    choice.save_folders.dedup();
    let known = choice.save_folders.iter().all(|name| choice.folders.contains_key(name));
    valid(known, "A save folder must be one of the chosen folders.")?;
    for url in &choice.tool_urls {
        endpoint(url)?;
    }
    choice.tool_urls.sort();
    choice.tool_urls.dedup();
    Ok(choice)
}

fn reply(choice: &Choice, loaded: &Choice) -> Value {
    let mut value = json!(choice);
    // The agents keep the folders that were there when Mercury started, and a tool address that was
    // there then. A new tool address counts at once.
    let kept = loaded.tool_urls.iter().all(|url| choice.tool_urls.contains(url));
    value["restartNeeded"] = json!(choice.folders != loaded.folders || choice.save_folders != loaded.save_folders || !kept);
    value
}

async fn show(axum::extract::State(state): axum::extract::State<CrewState>) -> Reply {
    state.run(|s| Ok(Json(reply(&saved(s.store.path())?.remove(&s.actor).unwrap_or_default(), &s.chosen)))).await
}

async fn choose(axum::extract::State(state): axum::extract::State<CrewState>, Body(choice): Body<Choice>) -> Reply {
    state
        .run(move |s| {
            let db = s.store.path();
            let choice = checked(db, s.store.config.vault.as_deref(), choice)?;
            // A damaged list is replaced: what it held can't be read anyway.
            let mut all = saved(db).unwrap_or_default();
            let before = all.insert(s.actor.clone(), choice.clone()).unwrap_or_default();
            // Written down before it counts: this changes what agents may reach.
            for url in choice.tool_urls.iter().filter(|url| !before.tool_urls.contains(url)) {
                let act = Act { kind: "setting", destination: url, outcome: "Agents may use this local tool", ..Act::default() };
                s.store.write(|db| actions::append(db, &s.actor, &act))?;
            }
            store(db, &all)?;
            *s.store.config.added_tool_urls.write().unwrap_or_else(std::sync::PoisonError::into_inner) = choice.tool_urls.clone();
            Ok(Json(reply(&choice, &s.chosen)))
        })
        .await
}
