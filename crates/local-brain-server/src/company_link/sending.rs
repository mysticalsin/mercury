//! "Send to <company>": a note, a meeting, a record of the Brain or a file of this Mac goes to the
//! company's server after the person has seen the exact text. Keys and private lines are cut before
//! it is shown, locked notes cannot be chosen, and nothing waits anywhere when it cannot go.

use std::collections::HashSet;
use std::time::Duration;

use axum::extract::{Path as Part, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use crew_core::actions::{self, Act};
use crew_core::outbound::{self, Inside};
use crew_core::{library, public_links};
use reqwest::Method;
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use workspace_core::{WorkspaceVault, defense, sensitive};

use super::{Companies, Stored, bad, may_contact, name, no, refuse, request, root, said, send};
use crate::AppState;
use crate::reply::{Answer, Fault};

/// What was sent, so that it can be listed, sent again and taken back.
const FILE: &str = "sent-to-companies.json";
/// A file that goes whole. The server takes about 100 MB a request.
const LARGEST: usize = 25_000_000;
const TEXT_ENDINGS: &[&str] = &[".md", ".txt", ".csv"];

type Result<T> = std::result::Result<T, Fault>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Note,
    Meeting,
    Brain,
    File,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Self::Note => "a note",
            Self::Meeting => "a meeting",
            Self::Brain => "a Brain record",
            Self::File => "a file",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chosen {
    pub kind: Kind,
    pub id: String,
    /// The workspace of this Mac that holds a Brain record or a file.
    #[serde(default)]
    pub workspace: String,
    /// The parts of a meeting. `None` is all of them but the transcript.
    #[serde(default)]
    pub parts: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
pub struct Segment {
    pub text: String,
    /// A name, an amount or an address.
    pub what: Option<sensitive::What>,
}

#[derive(Debug, Serialize)]
pub struct Line {
    pub n: usize,
    pub segments: Vec<Segment>,
    /// Why Mercury cut it. Such a line is never sent.
    pub cut: Option<&'static str>,
    /// The line starts unticked: the person left it out the last time, or for the reason in `why`.
    pub left: bool,
    /// It looks as if it gives a password away.
    pub why: Option<&'static str>,
    #[serde(skip)]
    text: String,
}

#[derive(Debug, Serialize)]
pub struct MeetingPart {
    pub key: &'static str,
    pub label: &'static str,
    pub on: bool,
}

#[derive(Debug, Serialize)]
pub struct Preview {
    pub title: String,
    pub lines: Vec<Line>,
    /// Kinds of keys that were taken out, such as `github_token`.
    pub keys: Vec<String>,
    pub parts: Vec<MeetingPart>,
    /// A file that goes whole: the lines only show what it says, and none can be cut.
    pub whole: Option<Whole>,
    /// What does not go along.
    pub notes: Vec<String>,
    /// An agent wrote this from a note that is locked now: sending it takes a tick of its own.
    pub locked: bool,
    /// Where it went before, newest first.
    pub before: Vec<Before>,
    /// Compared when it is sent, so that only what was shown goes.
    pub digest: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Before {
    pub address: String,
    pub place: String,
    pub place_name: String,
    pub share: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Whole {
    pub name: String,
    pub size: usize,
    #[serde(skip)]
    data: Vec<u8>,
}

fn hex(bytes: &[u8]) -> String {
    digest(&SHA256, bytes).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn segments(text: &str) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut at = 0;
    let push = |out: &mut Vec<Segment>, text: &str, what| {
        if !text.is_empty() {
            out.push(Segment { text: text.to_string(), what });
        }
    };
    for mark in sensitive::marks(text) {
        push(&mut out, &text[at..mark.start], None);
        push(&mut out, &text[mark.start..mark.end], Some(mark.what));
        at = mark.end;
    }
    push(&mut out, &text[at..], None);
    out
}

fn reason(category: &str) -> &'static str {
    match category {
        "health" => "About health",
        "personal_finance" => "About your own money",
        _ => "Marked private",
    }
}

/// Keys replaced and private lines marked, by the one function that does that.
fn lines(text: &str) -> (Vec<Line>, Vec<String>) {
    let found = defense::preview_privacy_firewall("", text);
    let shown = defense::scrub_secrets(text).redacted_text;
    let lines = shown
        .split('\n')
        .enumerate()
        .map(|(at, line)| {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let cut = found.excluded_segments.iter().find(|cut| cut.line == at + 1).map(|cut| reason(&cut.category));
            let why = (cut.is_none() && outbound::looks_secret(line)).then_some("Looks like a password or key");
            Line { n: at + 1, segments: segments(line), cut, left: why.is_some(), why, text: line.to_string() }
        })
        .collect();
    (lines, found.redacted_secrets)
}

const PARTS: &[(&str, &str)] = &[
    ("attendees", "Who was there"),
    ("summary", "Summary"),
    ("decisions", "Decisions"),
    ("actions", "Actions"),
    ("risks", "Risks"),
    ("questions", "Open questions"),
    ("notes", "Your notes"),
    ("transcript", "Transcript"),
];

/// The chosen item as it is on this Mac.
struct Raw {
    title: String,
    text: String,
    /// The name of a file, and its bytes when it goes whole.
    file: Option<(String, Option<Vec<u8>>)>,
    parts: Vec<MeetingPart>,
    notes: Vec<String>,
    /// Sets apart the ids of one folder or workspace from those of another.
    scope: String,
    /// Where it goes in the Brain there, and its section.
    area: String,
    slot: String,
    /// An agent wrote it from a note that is locked now.
    locked: bool,
}

fn gone() -> Fault {
    Fault::new(axum::http::StatusCode::NOT_FOUND, "This is locked or no longer there, so it cannot be sent.")
}

fn from_vault(vault: &WorkspaceVault, chosen: &Chosen) -> Result<Raw> {
    let mut raw = Raw {
        title: String::new(),
        text: String::new(),
        file: None,
        parts: Vec::new(),
        notes: Vec::new(),
        scope: vault.load_manifest().id,
        // Notes and meetings hold what was found out and decided, not what the company sells.
        area: "Learnings".into(),
        slot: String::new(),
        locked: false,
    };
    if chosen.kind == Kind::Note {
        // As programs outside Mercury see the vault: a locked note is not there, not even its title.
        let note = vault.for_assistants().note(&chosen.id).map_err(|_| gone())?;
        if !note.attachments.is_empty() {
            raw.notes.push("Pictures and attached files stay on this Mac.".into());
        }
        (raw.title, raw.text) = (note.title, note.body);
    } else {
        let meeting = vault.meeting(&chosen.id).map_err(|_| gone())?;
        let list = |items: &[String]| items.iter().map(|item| format!("- {item}")).collect::<Vec<_>>().join("\n");
        let actions: Vec<String> = meeting
            .action_items
            .iter()
            .map(|a| format!("{}{}", a.text, if a.done { " (done)" } else { "" }))
            .collect();
        let sections = meeting.template_sections.iter().map(|s| format!("## {}\n{}", s.title, s.lines.join("\n")));
        let own = [meeting.intro.clone(), meeting.other.clone()].into_iter().chain(sections);
        let content = [
            meeting.attendees.join(", "),
            meeting.summary.clone(),
            list(&meeting.decisions),
            list(&actions),
            list(&meeting.risks),
            list(&meeting.questions),
            own.filter(|part| !part.trim().is_empty()).collect::<Vec<_>>().join("\n\n"),
            meeting.transcript.clone(),
        ];
        let mut text = vec![format!("Meeting of {}", meeting.date)];
        for ((key, label), content) in PARTS.iter().zip(content) {
            if content.trim().is_empty() {
                continue;
            }
            let on = chosen.parts.as_ref().map_or(*key != "transcript", |parts| parts.iter().any(|p| p == key));
            raw.parts.push(MeetingPart { key, label, on });
            if on {
                text.push(format!("## {label}\n{}", content.trim()));
            }
        }
        (raw.title, raw.text) = (meeting.title, text.join("\n\n"));
    }
    Ok(raw)
}

fn from_store(app: &AppState, chosen: &Chosen) -> Result<Raw> {
    let (store, person) = app.person.get().ok_or_else(gone)?;
    let kind = if chosen.kind == Kind::Brain { "knowledge" } else { "artifact" };
    let raw = store.view(&chosen.workspace, person, |ctx| {
        let item = ctx.get(&chosen.id, kind)?;
        let mut raw = Raw {
            title: String::new(),
            text: item.text("text").into(),
            file: None,
            parts: Vec::new(),
            notes: Vec::new(),
            scope: chosen.workspace.clone(),
            area: item.text("area").into(),
            slot: item.text("slot").into(),
            locked: public_links::used_locked(ctx, &item)?,
        };
        if chosen.kind == Kind::Brain {
            raw.title = item.text("title").into();
            return Ok(raw);
        }
        raw.title = item.text("name").into();
        let lower = raw.title.to_lowercase();
        let mut name = raw.title.clone();
        let mut bytes = None;
        if item.has("uploaded") {
            let data = library::content(ctx, &item.id)?;
            let words = item.text("mime").starts_with("text/") || TEXT_ENDINGS.iter().any(|end| lower.ends_with(end));
            match std::str::from_utf8(&data).ok().filter(|_| words) {
                Some(text) => raw.text = text.to_string(),
                None => bytes = Some(data),
            }
        } else if !TEXT_ENDINGS.iter().any(|end| lower.ends_with(end)) {
            // A page written in Mercury is text.
            name.push_str(".md");
        }
        raw.file = Some((name, bytes));
        Ok(raw)
    });
    raw.map_err(|error| Fault::new(axum::http::StatusCode::UNPROCESSABLE_ENTITY, error.message))
}

/// Exactly what would leave this Mac.
pub fn preview(app: &AppState, vault: &WorkspaceVault, chosen: &Chosen) -> Result<(Preview, Filed)> {
    shown_of(app, vault, chosen, true)
}

/// [`preview`]. Without `inside`, a file that goes whole is not looked into: that changes nothing of
/// what is shown of it, and what refuses it there says nothing about whether it is still here.
fn shown_of(app: &AppState, vault: &WorkspaceVault, chosen: &Chosen, inside: bool) -> Result<(Preview, Filed)> {
    let mut raw = match chosen.kind {
        Kind::Note | Kind::Meeting => from_vault(vault, chosen)?,
        Kind::Brain | Kind::File => from_store(app, chosen)?,
    };
    raw.title = vault.without_locked_titles(&raw.title);
    let text = vault.without_locked_titles(&raw.text);
    // Said of a file that goes whole, in which no name can be replaced.
    let named_a_locked_note = text != raw.text;
    raw.text = text;
    let (title, mut keys) = lines(&raw.title);
    let title = if title.iter().any(|line| line.cut.is_some() || line.why.is_some()) {
        raw.notes.push("The title was cut, because it looks private.".into());
        "Sent from my Mac".to_string()
    } else {
        title.into_iter().map(|line| line.text).collect::<Vec<_>>().join(" ")
    };
    let (mut shown, found) = lines(&raw.text);
    keys.extend(found);
    let mut whole = None;
    let mut file = None;
    if let Some((named, bytes)) = raw.file {
        // The name goes by the title, which was cleaned: a locked or private one does not travel.
        let named = if title == named {
            named
        } else {
            let ending = named.rsplit_once('.').map(|(_, ending)| ending);
            match ending.filter(|e| e.len() <= 8 && e.bytes().all(|b| b.is_ascii_alphanumeric())) {
                Some(ending) if !title.ends_with(&format!(".{ending}")) => format!("{title}.{ending}"),
                _ => title.clone(),
            }
        };
        file = Some(named.clone());
        if let Some(data) = bytes {
            if data.len() > LARGEST {
                return Err(refuse("This file is larger than 25 MB, so it cannot be sent."));
            }
            if inside {
                look_into(vault, &data, !keys.is_empty(), named_a_locked_note, &mut raw.notes)?;
            }
            if shown.iter().any(|line| line.cut.is_some() || line.why.is_some()) {
                raw.notes.push("Some lines of this file look private or like a password. No line can be cut from it, so send it only if that is fine.".into());
                shown.iter_mut().for_each(|line| (line.cut, line.why, line.left) = (None, None, false));
            }
            whole = Some(Whole { name: named, size: data.len(), data });
        }
    }
    let seen: Vec<(&str, bool)> = shown.iter().map(|line| (line.text.as_str(), line.cut.is_some())).collect();
    let data = whole.as_ref().map(|file| hex(&file.data));
    let digest = hex(json!([title, seen, data, file]).to_string().as_bytes());
    // A file goes to the files there. Everything else becomes a record of the Brain.
    if matches!(chosen.kind, Kind::Note | Kind::Meeting | Kind::Brain) {
        raw.notes.push(format!("It goes to the Brain there, under {}.", raw.area));
    }
    let preview = Preview { title, lines: shown, keys, parts: raw.parts, whole, notes: raw.notes, locked: raw.locked, before: Vec::new(), digest };
    Ok((preview, Filed { scope: raw.scope, area: raw.area, slot: raw.slot }))
}

/// What [`preview`] knows of an item besides what it shows.
#[derive(Debug)]
pub struct Filed {
    scope: String,
    area: String,
    slot: String,
}

/// Refuses a file that goes whole with a key or the name of a locked note anywhere in it, and says
/// what of it could not be looked at.
fn look_into(vault: &WorkspaceVault, data: &[u8], key_seen: bool, named: bool, notes: &mut Vec<String>) -> Result<()> {
    let Inside { text, packed, unread } = outbound::inside(data);
    let clean = |text: &str| defense::scrub_secrets(text).clean;
    if key_seen || !clean(&String::from_utf8_lossy(data)) || !clean(&text) {
        return Err(refuse("This file holds what looks like a key or password, and it cannot be cut out of the file. It was not sent. Remove it in the program that made the file, from comments and properties too, add the new copy here, and send that one."));
    }
    if named || vault.without_locked_titles(&text) != text {
        return Err(refuse("This file names a locked note in its text, comments or properties, and the name cannot be cut out of the file. It was not sent. Remove the name, add the new copy here and send that one, or unlock the note first."));
    }
    if unread && packed {
        notes.push("Some parts inside this file, such as objects or macros placed in it, could not be looked into. They go too, and were not checked.".into());
    } else if unread {
        notes.push("Comments, hidden text and properties of this file go too, and were not checked.".into());
    } else if packed {
        notes.push("Mercury looked for keys and names of locked notes in the text, comments and properties inside this file. Pictures in it were not checked.".into());
    }
    if text.lines().any(outbound::looks_secret) {
        notes.push("Something in this file looks like a password. Send it only if that is fine.".into());
    }
    Ok(())
}

/// The preview a person sees, with the lines they left out before unticked.
pub fn previewed_for(app: &AppState, vault: &WorkspaceVault, companies: &Companies, chosen: &Chosen) -> Result<Preview> {
    let (mut shown, filed) = preview(app, vault, chosen)?;
    let from = from_id(chosen, &filed.scope);
    let mut earlier: Vec<Sent> = companies.sent()?.into_iter().filter(|sent| sent.from == from).collect();
    earlier.sort_by_key(|sent| std::cmp::Reverse(sent.at));
    // A meeting sent again starts with the parts of last time.
    if chosen.parts.is_none()
        && let Some(parts) = earlier.first().and_then(|sent| sent.chosen.parts.clone())
    {
        shown = preview(app, vault, &Chosen { parts: Some(parts), ..chosen.clone() })?.0;
    }
    let left: HashSet<&String> = earlier.iter().flat_map(|sent| &sent.cut).collect();
    for line in &mut shown.lines {
        line.left |= line.cut.is_none() && left.contains(&hex(line.text.as_bytes()));
    }
    let went = |sent: Sent| Before { address: sent.address, place: sent.place, place_name: sent.place_name, share: sent.share };
    shown.before = earlier.into_iter().map(went).collect();
    Ok(shown)
}

/// What the item is called on a server, however often it is sent.
fn from_id(chosen: &Chosen, scope: &str) -> String {
    hex(json!([chosen.kind, scope, chosen.id]).to_string().as_bytes())[..32].to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sent {
    /// The server it went to.
    pub address: String,
    /// What it is called there when it is sent again.
    pub from: String,
    #[serde(flatten)]
    pub chosen: Chosen,
    pub title: String,
    /// The workspace of the company.
    pub place: String,
    pub place_name: String,
    /// `private` or `workspace`.
    pub share: String,
    pub at: i64,
    digest: String,
    /// Fingerprints of the lines the person left out, to leave them out of a new version too.
    #[serde(default)]
    cut: Vec<String>,
}

impl Companies {
    fn sent(&self) -> Result<Vec<Sent>> {
        Ok(workspace_core::files::settings(&self.home.join(FILE))?.unwrap_or_default())
    }

    fn keep_sent(&self, step: impl FnOnce(&mut Vec<Sent>)) -> Result<()> {
        let _held = super::LIST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut list = self.sent()?;
        step(&mut list);
        let content = serde_json::to_vec_pretty(&list).map_err(|error| error.to_string())?;
        workspace_core::write_private(&self.home.join(FILE), &content)?;
        Ok(())
    }
}

/// An id of a company's server, which goes into an address.
fn plain(id: &str) -> Result<&str> {
    let ok = !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if ok { Ok(id) } else { Err(refuse("Choose a workspace of the company.")) }
}

/// A row in the record before anything leaves. Only the fingerprint of what leaves is kept.
pub(super) fn record(app_root: &std::path::Path, address: &str, payload: &Value, outcome: &str) -> Result<()> {
    let act = Act { kind: "company push", destination: address, arguments: Some(payload), decision: "approved", outcome, ..Act::default() };
    actions::outside(app_root, &act).map_err(|error| Fault::new(axum::http::StatusCode::INTERNAL_SERVER_ERROR, error.message))
}

/// Sends to the company with the key of this Mac and reads its answer.
pub(super) async fn ask(companies: &Companies, company: &Stored, method: Method, path: &str, body: Option<Vec<u8>>, kind: &str) -> Result<Value> {
    let key = companies.key(company)?;
    let mut asked = request(&company.address, method, path)?.bearer_auth(&key);
    if let Some(body) = body {
        // Long enough for a whole workspace on a slow line.
        asked = asked.header("content-type", kind).timeout(Duration::from_secs(600)).body(body);
    }
    let response = send(&company.address, asked).await?;
    if !response.status().is_success() {
        return Err(said(response).await);
    }
    crate::body::json(response).await.ok_or_else(|| bad("The server sent an answer Mercury can’t read."))
}

impl Companies {
    /// The workspaces this person has there.
    pub async fn places(&self, root: &std::path::Path, id: &str) -> Result<Vec<Value>> {
        let company = self.find(id)?;
        may_contact(root, &company.address)?;
        let session = ask(self, &company, Method::GET, "/api/session", None, "").await?;
        Ok(session["workspaces"].as_array().cloned().unwrap_or_default())
    }
}

#[derive(Debug, Deserialize)]
pub struct Asked {
    #[serde(flatten)]
    pub chosen: Chosen,
    /// Lines the person cut.
    #[serde(default)]
    pub cut: HashSet<usize>,
    pub digest: String,
    pub place: String,
    #[serde(default)]
    pub place_name: String,
    #[serde(default)]
    pub share: String,
    /// The tick for what an agent wrote from a note that is locked now.
    #[serde(default)]
    pub anyway: bool,
}

fn asked_yes(root: &std::path::Path, address: &str, what: &str) -> Result<()> {
    super::permitted(root, address)?;
    let question = format!("On-device only is on. Send {what} to {address} anyway, this once?");
    guard::policy::outbound_by_hand(Some(root), address, &question).map_err(|refused| no(refused.message))
}

/// Sends what the preview showed, without the lines the person cut.
pub async fn deliver(app: &AppState, companies: &Companies, id: &str, asked: Asked) -> Result<Value> {
    let company = companies.find(id)?;
    let place = plain(&asked.place)?.to_string();
    let vault = app.current_vault();
    let (shown, filed) = {
        let (app, chosen, vault) = (app.clone(), asked.chosen.clone(), vault.clone());
        let done = tokio::task::spawn_blocking(move || preview(&app, &vault, &chosen)).await;
        done.map_err(|_| refuse("It could not be read."))??
    };
    if shown.digest != asked.digest {
        return Err(Fault::new(axum::http::StatusCode::CONFLICT, "It has changed since you looked. Look at it again before you send it."));
    }
    if shown.locked && !asked.anyway {
        return Err(refuse("An agent wrote this from a note that is locked now. Tick the box that says to send it all the same, or keep it on this Mac."));
    }
    let text: Vec<&str> = shown.lines.iter().filter(|line| line.cut.is_none() && !asked.cut.contains(&line.n)).map(|line| line.text.as_str()).collect();
    let text = text.join("\n");
    let left_out = shown.lines.iter().filter(|line| asked.cut.contains(&line.n) && !line.text.trim().is_empty());
    let left_out: Vec<String> = left_out.map(|line| hex(line.text.as_bytes())).collect();
    let from = from_id(&asked.chosen, &filed.scope);
    let share = if asked.share == "private" { "private" } else { "workspace" };
    let mut payload = json!({"from": from, "title": shown.title, "text": text, "share": share, "area": filed.area, "slot": filed.slot});
    if let Some(whole) = &shown.whole {
        if !asked.cut.is_empty() {
            return Err(refuse("No line can be cut from this file."));
        }
        payload["text"] = "".into();
        payload["file"] = json!({"name": whole.name, "data": B64.encode(&whole.data)});
    } else if text.trim().is_empty() {
        return Err(refuse("Nothing is left to send."));
    } else if asked.chosen.kind == Kind::File {
        let named = if shown.title.contains('.') { shown.title.clone() } else { format!("{}.md", shown.title) };
        payload["file"] = json!({"name": named, "data": B64.encode(text.as_bytes())});
        payload["text"] = "".into();
    }
    let root = root(app);
    asked_yes(&root, &company.address, asked.chosen.kind.word())?;
    record(&root, &company.address, &payload, &format!("Sending {}", asked.chosen.kind.word()))?;
    let body = serde_json::to_vec(&payload).map_err(|error| error.to_string())?;
    let path = format!("/api/w/{place}/sent/upload");
    let answer = match ask(companies, &company, Method::POST, &path, Some(body), "application/json").await {
        Ok(answer) => answer,
        Err(why) => {
            let act = Act { kind: "company push", destination: &company.address, outcome: "Not sent", ..Act::default() };
            actions::noted(&root, &act);
            return Err(why);
        }
    };
    let sent = Sent {
        address: company.address.clone(),
        from: from.clone(),
        chosen: asked.chosen,
        title: shown.title,
        place,
        place_name: asked.place_name.chars().take(80).collect(),
        share: share.into(),
        at: crew_core::now(),
        digest: shown.digest,
        cut: left_out,
    };
    companies.keep_sent(|list| {
        list.retain(|known| !(known.address == sent.address && known.from == from && known.place == sent.place));
        list.push(sent);
    })?;
    Ok(json!({"outcome": answer["outcome"], "waits": answer["waits"], "name": name(&company.address)}))
}

/// What left this Mac, newest first, and whether it has changed here since.
pub fn listed(app: &AppState, vault: &WorkspaceVault, companies: &Companies) -> Result<Vec<Value>> {
    let connected = companies.load()?;
    let mut all = companies.sent()?;
    all.sort_by_key(|sent| std::cmp::Reverse(sent.at));
    Ok(all
        .into_iter()
        .map(|sent| {
            let now = shown_of(app, vault, &sent.chosen, false).ok().map(|(preview, _)| preview.digest);
            // Nothing of a note that is locked now is shown, not even the title it had when it was sent.
            let title = if now.is_none() { "Locked or deleted here".to_string() } else { vault.without_locked_titles(&sent.title) };
            let company = connected.iter().find(|company| company.address == sent.address);
            json!({"from": sent.from, "company": company.map(|c| &c.id), "name": name(&sent.address), "kind": sent.chosen.kind,
                "id": sent.chosen.id, "workspace": sent.chosen.workspace, "parts": sent.chosen.parts, "title": title,
                "place": sent.place, "placeName": sent.place_name, "share": sent.share, "at": sent.at,
                "gone": now.is_none(), "changed": now.is_some_and(|now| now != sent.digest)})
        })
        .collect())
}

/// Removes it from the company's server.
pub async fn take_back(root: &std::path::Path, companies: &Companies, id: &str, from: &str, place: &str) -> Result<Value> {
    let company = companies.find(id)?;
    let place = plain(place)?;
    let known = companies.sent()?;
    if !known.iter().any(|sent| sent.address == company.address && sent.from == from && sent.place == place) {
        return Err(Fault::missing("entry"));
    }
    let payload = json!({"from": from});
    asked_yes(root, &company.address, "the request to take it back")?;
    record(root, &company.address, &payload, "Taking back what was sent")?;
    let body = payload.to_string().into_bytes();
    let answer = ask(companies, &company, Method::POST, &format!("/api/w/{place}/action/sent.take"), Some(body), "application/json").await?;
    companies.keep_sent(|list| list.retain(|sent| !(sent.address == company.address && sent.from == from && sent.place == place)))?;
    Ok(json!({"removed": answer["removed"]}))
}

async fn previewed(State(app): State<AppState>, Json(chosen): Json<Chosen>) -> Answer {
    let state = app.clone();
    let preview = app.work(move |vault| previewed_for(&state, vault, &Companies::here(), &chosen)).await?;
    Ok(Json(json!(preview)))
}

async fn places(State(app): State<AppState>, Part(id): Part<String>) -> Answer {
    Ok(Json(json!({"places": Companies::here().places(&root(&app), &id).await?})))
}

async fn sending(State(app): State<AppState>, Part(id): Part<String>, Json(asked): Json<Asked>) -> Answer {
    Ok(Json(deliver(&app, &Companies::here(), &id, asked).await?))
}

async fn sent(State(app): State<AppState>) -> Answer {
    let state = app.clone();
    let items = app.work(move |vault| listed(&state, vault, &Companies::here())).await?;
    Ok(Json(json!({"items": items})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Take {
    from: String,
    place: String,
}

async fn taken(State(app): State<AppState>, Part(id): Part<String>, Json(asked): Json<Take>) -> Answer {
    Ok(Json(take_back(&root(&app), &Companies::here(), &id, &asked.from, &asked.place).await?))
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/company/preview", post(previewed))
        .route("/api/company/sent", get(sent))
        .route("/api/company/{id}/places", get(places))
        .route("/api/company/{id}/send", post(sending))
        .route("/api/company/{id}/take-back", post(taken))
}
