//! New entries of the RSS and Atom feeds a person named. A feed is read like any web page: the
//! privacy setting decides, and each read is noted before it happens.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use workspace_core::connectors::ErrorKind;
use workspace_core::connectors::documents::html_text;
use workspace_core::{Problem, SourceText, SyncConnectorReport, SyncHold, WorkspaceVault, hold_sync, note_held_sync, save_account_items, watched};

use crate::actions::{self, Act};
use crate::error::{Error, Result, valid};
use crate::store::Config;
use crate::web;
use crate::xml::{Document, Node};

const ID: &str = "feeds";
const MOST_BYTES: usize = 2 * 1024 * 1024;
const MOST_FEEDS: usize = 30;
const MOST_ENTRIES: usize = 50;
const MOST_TEXT: usize = 20_000;

fn said(error: impl std::fmt::Display) -> Error {
    Error::new(422, error.to_string())
}

/// The text of the first child with one of these names, with everything inside it.
fn child(entry: Node, names: &[&str]) -> String {
    let found = names.iter().find_map(|name| entry.children().find(|c| c.name() == *name));
    found.map(|node| node.descendants().filter(|n| n.is_text()).map(Node::text).collect::<String>().trim().to_string()).unwrap_or_default()
}

/// The entries of one feed as reference, stamp and note.
fn entries(address: &str, source: &str) -> Result<Vec<(String, String, SourceText)>> {
    let document = Document::parse(source.trim_start_matches('\u{feff}').trim_start())?;
    let root = document.root();
    valid(matches!(root.name(), "rss" | "feed" | "RDF"), "This address does not give an RSS or Atom feed.")?;
    let channel = root.children().find(|c| c.name() == "channel");
    let name = child(channel.unwrap_or(root), &["title"]);
    let name = if name.is_empty() { "Feed".to_string() } else { name.split_whitespace().collect::<Vec<_>>().join(" ") };
    let folder: String = name.chars().filter(|c| !matches!(c, '/' | '\\') && !c.is_control()).take(60).collect();
    let folder = folder.trim().trim_start_matches('.');
    let listed = root.outermost(&["item", "entry"]).take(MOST_ENTRIES);
    Ok(listed
        .filter_map(|entry| {
            let link = entry
                .children()
                .filter(|c| c.name() == "link")
                .find(|c| matches!(c.attribute("rel"), None | Some("alternate")))
                .map(|c| c.attribute("href").map_or_else(|| c.text().trim().to_string(), str::to_string))
                .unwrap_or_default();
            let title = html_text(&child(entry, &["title"]));
            let id = [child(entry, &["guid", "id"]), link.clone(), title.clone()].into_iter().find(|id| !id.is_empty())?;
            let text: String = html_text(&child(entry, &["encoded", "content", "description", "summary"])).chars().take(MOST_TEXT).collect();
            let date = child(entry, &["pubDate", "published", "updated", "date"]);
            let date = DateTime::parse_from_rfc2822(&date).or_else(|_| DateTime::parse_from_rfc3339(&date)).ok();
            let date = date.map(|d| d.to_rfc3339_opts(SecondsFormat::Secs, true));
            let link = if link.starts_with("https://") || link.starts_with("http://") { format!("<{link}>\n\n") } else { String::new() };
            let body = format!("From {name}.\n\n{link}{text}\n");
            let note = SourceText {
                title: if title.is_empty() { format!("Entry of {name}") } else { title },
                folder: format!("Feeds/{}", if folder.is_empty() { "Feed" } else { folder }),
                body,
                tags: vec!["feed".into()],
                category: "link",
                created: date.clone(),
                updated: date,
            };
            let stamp = workspace_core::embed::sha256_hex(format!("{}\n{}", note.title, note.body).as_bytes())[..16].to_string();
            Some((format!("feed:{address}#{id}"), stamp, note))
        })
        .collect())
}

async fn one(config: &Config, root: &std::path::Path, address: &str, by_hand: bool) -> Result<Vec<(String, String, SourceText)>> {
    // The setting was asked just before, so the read does start.
    let decision = if by_hand { "by hand" } else { "" };
    let act = Act { kind: "web read", destination: address, outcome: "started", decision, ..Act::default() };
    actions::outside(root, &act)?;
    let mut reply = web::get(config, address, "application/rss+xml,application/atom+xml,application/xml,text/xml", by_hand).await?;
    let status = reply.status().as_u16();
    valid(status == 200, &format!("The website returned HTTP {status}."))?;
    let data = web::body(&mut reply, MOST_BYTES, "Choose a feed under 2 MB.").await?;
    entries(address, &String::from_utf8_lossy(&data))
}

/// When each address was last tried, so that the one that waited longest is asked about first.
fn last_tried(vault: &WorkspaceVault) -> BTreeMap<String, i64> {
    let text = std::fs::read(vault.state_dir().join("feeds-tried.json")).unwrap_or_default();
    serde_json::from_slice(&text).unwrap_or_default()
}

async fn read_all(config: &Config, vault: &WorkspaceVault, addresses: &[String], by_hand: bool) -> Result<(Vec<(String, String, SourceText)>, Vec<Problem>)> {
    let root = config.root().unwrap_or_else(|| vault.root().to_path_buf());
    let mut tried = last_tried(vault);
    let mut order: Vec<&String> = addresses.iter().collect();
    order.sort_by_key(|address| tried.get(*address).copied().unwrap_or(0));
    // A yes covers one address. It is asked for before anything is read.
    if let Some(first) = order.first()
        && let Err(refused) = guard::policy::outbound(Some(&root), first, by_hand)
        && refused.ask.is_some()
    {
        return Err(Error::new(403, refused.message));
    }
    let (mut items, mut problems) = (Vec::new(), Vec::new());
    for address in order {
        if let Err(refused) = guard::policy::outbound(Some(&root), address, by_hand) {
            let reason = if refused.ask.is_some() { "One yes covers one address. Sync again to read this one.".into() } else { refused.message };
            problems.push(Problem { path: address.clone(), reason });
            continue;
        }
        tried.insert(address.clone(), Utc::now().timestamp_micros());
        match one(config, &root, address, by_hand).await {
            Ok(found) => items.extend(found),
            Err(error) => problems.push(Problem { path: address.clone(), reason: error.message }),
        }
    }
    tried.retain(|address, _| addresses.contains(address));
    // Losing this only changes which address is asked about first.
    let _ = std::fs::write(vault.state_dir().join("feeds-tried.json"), serde_json::to_vec(&tried).unwrap_or_default());
    if items.is_empty()
        && let Some(first) = problems.first()
    {
        return Err(Error::new(422, first.reason.clone()));
    }
    Ok((items, problems))
}

/// Waits for a sync of another source to end, for up to two minutes.
async fn turn(vault: &WorkspaceVault) -> Result<SyncHold> {
    for _ in 0..480 {
        match hold_sync(vault) {
            Ok(held) => return Ok(held),
            Err(error) if error.kind == ErrorKind::Busy => tokio::time::sleep(Duration::from_millis(250)).await,
            Err(error) => return Err(said(error)),
        }
    }
    hold_sync(vault).map_err(said)
}

fn save(vault: &WorkspaceVault, items: Vec<(String, String, SourceText)>, problems: Vec<Problem>) -> Result<SyncConnectorReport> {
    // Entries that a feed no longer lists stay: feeds only ever show their newest.
    let mut report = save_account_items(vault, ID, "Feeds", items, &[]).map_err(said)?;
    report.skipped = problems.len();
    if let Some(first) = problems.first() {
        let count = if problems.len() == 1 { "1 feed was".into() } else { format!("{} feeds were", problems.len()) };
        report.message += &format!(" {count} not read. {}: {}", first.path, first.reason);
    }
    report.problems = problems;
    vault.sync_index().map_err(said)?;
    Ok(report)
}

/// Reads every feed. `by_hand` is for a read the person started, which may ask them first.
pub async fn sync(config: Arc<Config>, vault: WorkspaceVault, by_hand: bool) -> Result<SyncConnectorReport> {
    let Some((was_on, addresses)) = watched(&vault, ID).map_err(said)? else { return Err(Error::new(422, "Feeds are paused. Resume them before you sync.")) };
    valid(!addresses.is_empty(), "Add the address of a feed first.")?;
    valid(addresses.len() <= MOST_FEEDS, "Mercury reads up to 30 feeds.")?;
    let read = read_all(&config, &vault, &addresses, by_hand).await;
    // Held while saving, so that two reads do not save the same entry and a disconnect stays done.
    let held = turn(&vault).await?;
    let still_on = watched(&vault, ID).map_err(said)?.is_some_and(|(on, _)| on || !was_on);
    valid(still_on, "Feeds were paused or disconnected while they were read, so nothing was saved.")?;
    let done = read.and_then(|(items, problems)| save(&vault, items, problems));
    note_held_sync(&vault, &held, ID, done.as_ref().map_err(|error| error.message.as_str())).map_err(said)?;
    done
}
