//! Copies what changed in a connected account into the vault. Each account has a watermark
//! that moves only past what was saved, so a sync that stops half-way loses nothing.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use crew_core::actions::{self, Act};
use reqwest::{Client, Response, StatusCode, Url};
use serde::Serialize;
use serde_json::{Value, json};
use workspace_core::{
    SourceText, WorkspaceVault, account_copy, account_items, remove_account_items, save_account_items, scan_prompt_threats,
};

use crate::oauth::{FailedCopy, OAuthProvider, StoredOAuthConnection, change_connections, ensure_fresh_access_token, load_all_connections, may_leave, may_use};
use crate::security::validate_outbound_url_ssrf;

/// Items of a first sync, and the most that one later sync reads.
const FIRST: usize = 50;
const MOST: usize = 200;
const LONGEST: usize = 100_000;
const CALENDAR_PAST: i64 = 2;
const CALENDAR_AHEAD: i64 = 14;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSyncReport {
    pub provider: String,
    pub synced_new: usize,
    pub updated_existing: usize,
    pub removed: usize,
    /// Copies with text that reads like orders to an assistant.
    pub quarantined: usize,
    pub watermark: Option<String>,
    pub message: String,
}

/// What one sync has read so far.
#[derive(Default)]
struct Fetched {
    /// Reference, a stamp that changes with the item, and the text.
    items: Vec<(String, String, SourceText)>,
    gone: Vec<String>,
    /// Reference, name and reason of each document that could not be read.
    failed: Vec<FailedCopy>,
    watermark: Option<String>,
    more: bool,
}

struct Api {
    client: Client,
    token: String,
    name: &'static str,
    /// The account server of a test, in place of every real one.
    #[cfg(test)]
    base: Option<String>,
}

/// Why there is no answer, and the status if the account server gave one.
struct Refusal {
    status: Option<StatusCode>,
    why: String,
}

impl Refusal {
    /// The reason is the account's and not one document's: no answer, no sign-in, or too often.
    fn stops_all(&self) -> bool {
        matches!(self.status, None | Some(StatusCode::UNAUTHORIZED | StatusCode::TOO_MANY_REQUESTS))
    }
}

impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Self { status: None, why }
    }
}

impl From<Refusal> for String {
    fn from(refusal: Refusal) -> Self {
        refusal.why
    }
}

type Known = BTreeMap<String, String>;
type Result<T> = std::result::Result<T, String>;

/// Reads one account and saves what is new, changed or gone.
pub async fn sync_oauth_provider(vault: &WorkspaceVault, provider: OAuthProvider) -> Result<CloudSyncReport> {
    let _turn = turn().await;
    let api = signed_in(vault, provider).await?;
    sync_with(vault, provider, &api).await
}

/// One account at a time, so two syncs cannot copy the same item twice.
async fn turn() -> tokio::sync::MutexGuard<'static, ()> {
    static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    TURN.lock().await
}

/// The account, when it may be asked now. A reason why not is kept with it.
async fn signed_in(vault: &WorkspaceVault, provider: OAuthProvider) -> Result<Api> {
    let found = match may_use(vault.root(), provider).and_then(|()| may_leave(vault.root(), provider.token_url())) {
        Ok(()) => ensure_fresh_access_token(vault.root(), provider).await,
        Err(why) => Err(why),
    };
    match found {
        Ok(token) => Api::new(token, provider),
        Err(why) => {
            note_result(vault, provider, |c| c.last_error = Some(why.clone()));
            Err(why)
        }
    }
}

/// Reads one document that failed, on its own.
pub async fn retry_copy(vault: &WorkspaceVault, provider: OAuthProvider, reference: &str) -> Result<CloudSyncReport> {
    let _turn = turn().await;
    let api = signed_in(vault, provider).await?;
    retry_with(vault, provider, &api, reference).await
}

async fn retry_with(vault: &WorkspaceVault, provider: OAuthProvider, api: &Api, reference: &str) -> Result<CloudSyncReport> {
    let failed = load_all_connections(vault.root())?.remove(provider.id()).map(|c| c.failed).unwrap_or_default();
    if !failed.iter().any(|found| found.reference == reference) {
        return Err("That document is no longer on the list of failed ones.".into());
    }
    let act = Act { kind: "sync", destination: provider.display_name(), outcome: "started", ..Act::default() };
    actions::outside(vault.root(), &act).map_err(|error| error.message)?;
    let read = one(api, reference).await.ok_or("Mercury cannot read this one on its own.")?;
    let item = match read {
        Ok(item) => item,
        Err(refusal) => {
            let why = refusal.why.clone();
            note_result(vault, provider, |c| {
                c.failed.iter_mut().filter(|f| f.reference == reference).for_each(|f| f.why = why.clone());
            });
            return Err(refusal.why);
        }
    };
    let copies = vault.clone();
    let gone = item.is_none().then(|| reference.to_string());
    let items: Vec<_> = item.into_iter().collect();
    let save = move || {
        let gone: Vec<String> = gone.into_iter().collect();
        save_account_items(&copies, provider.id(), provider.display_name(), items, &gone)
    };
    let report = tokio::task::spawn_blocking(save).await.map_err(|e| e.to_string())?.map_err(|e| e.message)?;
    let count = copies_in(vault, provider);
    note_result(vault, provider, |c| {
        c.failed.retain(|found| found.reference != reference);
        c.synced_count = count;
    });
    Ok(CloudSyncReport {
        provider: provider.id().into(),
        synced_new: report.added,
        updated_existing: report.updated,
        removed: report.removed_stale,
        quarantined: 0,
        watermark: None,
        message: format!("{}: {}", provider.display_name(), report.message),
    })
}

type One = std::result::Result<Option<(String, String, SourceText)>, Refusal>;

/// Reads one listed document or page. `None` for a kind that cannot be read on its own.
async fn one(api: &Api, reference: &str) -> Option<One> {
    match reference.split_once(':') {
        Some(("gdrive", id)) if plain_id(id) => Some(one_document(api, id).await),
        Some(("notion", id)) if plain_id(id) => Some(one_page(api, id).await),
        _ => None,
    }
}

/// What was listed as failed is asked for again with every sync, so that nothing waits for a click.
async fn read_listed(api: &Api, listed: &[FailedCopy], out: &mut Fetched) {
    for old in listed {
        let reached = out.items.iter().any(|(reference, ..)| *reference == old.reference)
            || out.gone.contains(&old.reference)
            || out.failed.iter().any(|found| found.reference == old.reference);
        if reached {
            continue;
        }
        match one(api, &old.reference).await {
            Some(Ok(Some(item))) => out.items.push(item),
            Some(Ok(None)) => out.gone.push(old.reference.clone()),
            Some(Err(refusal)) if refusal.stops_all() => return,
            Some(Err(refusal)) => out.failed.push(FailedCopy { why: refusal.why, ..old.clone() }),
            None => {}
        }
    }
}

/// An id that cannot turn one address into another.
fn plain_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

/// One Drive document, or nothing when it is no longer there to copy.
async fn one_document(api: &Api, id: &str) -> std::result::Result<Option<(String, String, SourceText)>, Refusal> {
    let fields = [("fields", "id,name,mimeType,trashed,modifiedTime,createdTime,webViewLink")];
    let file = match api.json(&format!("{DRIVE}/files/{id}"), &fields, None).await {
        Err(refusal) if refusal.status == Some(StatusCode::NOT_FOUND) => return Ok(None),
        answer => answer?,
    };
    if file["trashed"] == true {
        return Ok(None);
    }
    document(api, &file).await.map(Some)
}

async fn one_page(api: &Api, id: &str) -> std::result::Result<Option<(String, String, SourceText)>, Refusal> {
    let page = match api.json(&format!("https://api.notion.com/v1/pages/{id}"), &[], None).await {
        Err(refusal) if refusal.status == Some(StatusCode::NOT_FOUND) => return Ok(None),
        answer => answer?,
    };
    if page["archived"] == true || page["in_trash"] == true {
        return Ok(None);
    }
    notion_page(api, &page).await.map(Some)
}

fn copies_in(vault: &WorkspaceVault, provider: OAuthProvider) -> usize {
    vault.load_notes().iter().filter(|n| n.source_app.as_deref() == Some(provider.id())).count()
}

/// A first copy that is not complete after a day starts again from the beginning. True when it did.
pub(crate) fn start_again_if_stalled(vault: &WorkspaceVault, provider: OAuthProvider, now: DateTime<Utc>) -> bool {
    let day_ago = now - chrono::Duration::days(1);
    // One that is only read on request is not said to have been started again.
    let stalled = |c: &StoredOAuthConnection| {
        let since = c.restarted_at.as_deref().unwrap_or(&c.connected_at);
        c.connected
            && !c.paused
            && c.sync_interval_mins > 0
            && c.last_sync_at.is_none()
            && DateTime::parse_from_rfc3339(since).is_ok_and(|since| since.to_utc() <= day_ago)
    };
    // Looked at first: this is asked every few seconds, and nothing is written unless it is so.
    let found = load_all_connections(vault.root()).is_ok_and(|all| all.get(provider.id()).is_some_and(stalled));
    if found {
        note_result(vault, provider, |c| {
            c.watermark = None;
            c.restarted_at = Some(now.to_rfc3339());
            c.last_error = Some("The first copy was not complete after a day, so it was started again.".into());
        });
    }
    found
}

async fn sync_with(vault: &WorkspaceVault, provider: OAuthProvider, api: &Api) -> Result<CloudSyncReport> {
    let connection = |v: &WorkspaceVault| load_all_connections(v.root()).map(|mut all| all.remove(provider.id()));
    let (last, listed) = connection(vault)?.map(|c| (c.watermark, c.failed)).unwrap_or_default();
    let known = account_items(vault, provider.id());
    let act = Act { kind: "sync", destination: provider.display_name(), outcome: "started", ..Act::default() };
    actions::outside(vault.root(), &act).map_err(|error| error.message)?;
    let mut fetched = Fetched { watermark: last.clone(), ..Default::default() };
    let read = match provider {
        OAuthProvider::GoogleGmail => gmail(api, last.as_deref(), &known, &mut fetched).await,
        OAuthProvider::GoogleCalendar => google_calendar(api, &known, &mut fetched).await,
        OAuthProvider::GoogleDrive => google_drive(api, last.as_deref(), &mut fetched).await,
        OAuthProvider::Microsoft365 => microsoft(api, last.as_deref(), &known, &mut fetched).await,
        OAuthProvider::Github => github(api, last.as_deref(), &known, &mut fetched).await,
        OAuthProvider::Linear => linear(api, last.as_deref(), &known, &mut fetched).await,
        OAuthProvider::Slack => slack(api, &known, &mut fetched).await,
        OAuthProvider::Notion => notion(api, last.as_deref(), &mut fetched).await,
    };
    if read.is_ok() {
        read_listed(api, &listed, &mut fetched).await;
    }
    if connection(vault)?.is_none_or(|c| !c.connected) {
        return Err(format!("{} was disconnected while it was read. Nothing was saved.", provider.display_name()));
    }
    // What was read before a failure is kept. The watermark says how far that is.
    let Fetched { items, gone, failed, watermark, more } = fetched;
    let read_again: Vec<String> = items.iter().map(|(reference, ..)| reference.clone()).chain(gone.iter().cloned()).collect();
    let unread = failed.len();
    let quarantined = items.iter().filter(|(.., text)| !scan_prompt_threats(&text.body).is_empty()).count();
    let copies = vault.clone();
    let save = move || save_account_items(&copies, provider.id(), provider.display_name(), items, &gone);
    let saved = tokio::task::spawn_blocking(save).await.map_err(|e| e.to_string())?.map_err(|e| e.message);
    let before = last.clone();
    let watermark = if saved.is_ok() { watermark } else { last };
    let mut outcome = match (saved, read) {
        (Ok(report), Err(why)) if report.added + report.updated > 0 => Err(format!("{why} {} items were copied before that.", report.added + report.updated)),
        (Ok(_), Err(why)) | (Err(why), _) => Err(why),
        (Ok(report), Ok(())) => Ok(report),
    };
    let count = copies_in(vault, provider);
    // A locked copy is not listed at all, and a copy that is there names itself.
    let failed: Vec<FailedCopy> = failed
        .into_iter()
        .filter_map(|mut found| match account_copy(vault, provider.id(), &found.reference) {
            Some((true, _)) => None,
            Some(_) => Some(FailedCopy { name: String::new(), ..found }),
            None => {
                found.name = found.name.chars().take(200).collect();
                Some(found)
            }
        })
        .collect();
    let mut full = false;
    note_result(vault, provider, |connection| {
        connection.failed.retain(|old| {
            !read_again.contains(&old.reference) && !failed.iter().any(|new| new.reference == old.reference)
        });
        connection.failed.extend(failed);
        // No more are listed than this. The place is not moved on, so the rest is read again.
        full = connection.failed.len() > MOST;
        connection.failed.truncate(MOST);
        connection.synced_count = count;
        connection.last_error = outcome.as_ref().err().cloned();
        connection.watermark = watermark.clone();
        if full {
            let why = format!("More than {MOST} documents could not be read. Those listed can be retried, and the rest is read again.");
            connection.watermark = before.clone();
            connection.last_error = Some(why.clone());
            outcome = Err(why);
        } else if outcome.is_ok() {
            connection.last_sync_at = Some(Utc::now().to_rfc3339());
            connection.restarted_at = None;
        }
    });
    let report = outcome?;
    let mut message = format!("{}: {}", provider.display_name(), report.message);
    if quarantined > 0 {
        message += &format!(" {quarantined} with text that reads like orders to an assistant. Ask leaves it out, and connected assistants get a warning with it.");
    }
    if unread > 0 {
        message += &format!(" {unread} could not be read. They are listed with the reason.");
    }
    if more {
        message += " There is more. The next sync goes on from here.";
    }
    Ok(CloudSyncReport {
        provider: provider.id().into(),
        synced_new: report.added,
        updated_existing: report.updated,
        removed: report.removed_stale,
        quarantined,
        watermark,
        message,
    })
}

/// Changes the saved connection as it is now, not as it was before the sync.
fn note_result(vault: &WorkspaceVault, provider: OAuthProvider, change: impl FnOnce(&mut StoredOAuthConnection)) {
    let saved = change_connections(vault.root(), |all| {
        if let Some(connection) = all.get_mut(provider.id()) {
            change(connection);
        }
        Ok(())
    });
    if let Err(why) = saved {
        tracing::warn!("The state of {} could not be saved: {why}", provider.display_name());
    }
}

/// Moves the copies of a disconnected account to the trash. The account keeps its own.
pub fn purge_oauth_synced_notes(vault: &WorkspaceVault, provider: OAuthProvider) -> Result<usize> {
    remove_account_items(vault, provider.id(), provider.display_name()).map_err(|e| e.message)
}

pub(crate) fn api_client() -> Result<Client> {
    let client = guard::net::client_builder().timeout(Duration::from_secs(30)).user_agent("Mercury").build();
    client.map_err(|e| e.to_string())
}

impl Api {
    fn new(token: String, provider: OAuthProvider) -> Result<Self> {
        Ok(Self {
            client: api_client()?,
            token,
            name: provider.display_name(),
            #[cfg(test)]
            base: None,
        })
    }

    async fn address(&self, address: &str) -> Result<Url> {
        #[cfg(test)]
        if let Some(base) = &self.base {
            return Url::parse(&address.replace("https:/", base)).map_err(|e| e.to_string());
        }
        validate_outbound_url_ssrf(address, false).await?;
        Url::parse(address).map_err(|e| e.to_string())
    }

    async fn request(&self, address: &str, query: &[(&str, &str)], body: Option<Value>) -> std::result::Result<Response, Refusal> {
        let url = self.address(address).await?;
        let request = match body {
            Some(body) => self.client.post(url).json(&body),
            None => self.client.get(url),
        };
        // Notion asks for its version. The others ignore the header.
        let request = request.query(query).bearer_auth(&self.token).header("Notion-Version", "2022-06-28");
        let response = request.send().await.map_err(|e| format!("{} could not be reached: {}", self.name, e.without_url()))?;
        let name = self.name;
        let status = response.status();
        let why = match status {
            _ if status.is_success() => return Ok(response),
            StatusCode::UNAUTHORIZED => format!("{name} did not accept the sign-in. Connect it again."),
            StatusCode::FORBIDDEN => format!("{name} did not allow this. Connect it again and allow Mercury to read it."),
            StatusCode::TOO_MANY_REQUESTS => format!("{name} asked Mercury to wait. The next sync goes on from here."),
            _ => format!("{name} answered with an error ({status})."),
        };
        Err(Refusal { status: Some(status), why })
    }

    async fn json(&self, address: &str, query: &[(&str, &str)], body: Option<Value>) -> std::result::Result<Value, Refusal> {
        let response = self.request(address, query, body).await?;
        Ok(crate::body::json(response).await.ok_or_else(|| format!("{} sent an answer Mercury cannot read.", self.name))?)
    }
}

fn text<'a>(value: &'a Value, pointer: &str) -> &'a str {
    value.pointer(pointer).and_then(Value::as_str).unwrap_or_default().trim()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn titled(title: &str, otherwise: &str) -> String {
    if title.is_empty() { otherwise.into() } else { title.into() }
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}\n\nThe rest is only in the original.", &text[..end]),
        None => text.into(),
    }
}

/// "Name: value" for each value that is there, then the text.
fn facts(facts: &[(&str, &str)], body: &str) -> String {
    let lines: String = facts.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("**{k}:** {v}  \n")).collect();
    format!("{}\n\n{}", lines.trim_end(), cut(body.trim())).trim().to_string()
}

fn tags(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

// ---- Google ----

const GMAIL: &str = "https://gmail.googleapis.com/gmail/v1/users/me/messages";

async fn gmail(api: &Api, last: Option<&str>, known: &Known, out: &mut Fetched) -> Result<()> {
    let since: Option<i64> = last.and_then(|w| w.parse().ok());
    let mut ids: Vec<String> = Vec::new();
    let mut page = String::new();
    // Newest first, and only the names. The texts are read from the oldest on.
    loop {
        let after = since.map(|s| format!("after:{}", s - 1)).unwrap_or_default();
        let answer = api.json(GMAIL, &[("labelIds", "INBOX"), ("maxResults", if since.is_some() { "500" } else { "50" }), ("q", &after), ("pageToken", &page)], None).await?;
        ids.extend(list(&answer["messages"]).iter().map(|m| text(m, "/id").to_string()));
        page = text(&answer, "/nextPageToken").into();
        if page.is_empty() || since.is_none() {
            break;
        }
    }
    ids.truncate(if since.is_none() { FIRST } else { usize::MAX });
    ids.retain(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)) && !known.contains_key(&format!("gmail:{id}")));
    out.more = ids.len() > MOST;
    if since.is_none() && ids.is_empty() {
        out.watermark = Some(Utc::now().timestamp().to_string());
    }
    for id in ids.iter().rev().take(MOST) {
        let headers = [("format", "metadata"), ("metadataHeaders", "Subject"), ("metadataHeaders", "From"), ("metadataHeaders", "Date")];
        let mail = match api.json(&format!("{GMAIL}/{id}"), &headers, None).await {
            // Deleted since the list was made.
            Err(refusal) if refusal.status == Some(StatusCode::NOT_FOUND) => continue,
            answer => answer?,
        };
        let header = |name: &str| list(&mail["payload"]["headers"]).iter().find(|h| text(h, "/name").eq_ignore_ascii_case(name)).map_or("", |h| text(h, "/value"));
        let at = text(&mail, "/internalDate").parse::<i64>().ok().and_then(DateTime::from_timestamp_millis);
        let at = at.ok_or_else(|| format!("{} sent a mail without a date.", api.name))?;
        let copy = SourceText {
            title: titled(header("Subject"), "Mail without a subject"),
            folder: "Gmail".into(),
            body: facts(&[("From", header("From")), ("Date", header("Date"))], &plain(text(&mail, "/snippet"))),
            tags: tags(&["email", "gmail"]),
            category: "email",
            created: Some(at.to_rfc3339()),
            updated: Some(at.to_rfc3339()),
        };
        out.items.push((format!("gmail:{id}"), at.timestamp().to_string(), copy));
        out.watermark = Some(at.timestamp().to_string());
    }
    Ok(())
}

/// Gmail writes the characters of HTML as entities in its previews.
fn plain(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}

/// The days around today that Mercury keeps copies of.
fn window() -> (String, String) {
    let at = |days: i64| (Utc::now() + chrono::Duration::days(days)).to_rfc3339_opts(SecondsFormat::Secs, true);
    (at(-CALENDAR_PAST), at(CALENDAR_AHEAD))
}

/// Events that should be in the list and are not were cancelled or moved out of the window.
fn cancelled(known: &Known, prefix: &str, from: &str, out: &mut Fetched) {
    let listed: Vec<&String> = out.items.iter().map(|(reference, ..)| reference).collect();
    let gone = known.iter().filter(|(r, end)| r.starts_with(prefix) && end.as_str() >= from && !listed.contains(r)).map(|(r, _)| r.clone()).collect::<Vec<_>>();
    out.gone.extend(gone);
}

fn event(title: &str, folder: &str, when: (&str, &str), location: &str, people: &str, body: &str, tag: &str) -> SourceText {
    let shown = |t: &str| DateTime::parse_from_rfc3339(t).map_or(t.to_string(), |t| t.format("%Y-%m-%d %H:%M (UTC%:z)").to_string());
    SourceText {
        title: titled(title, "Event without a title"),
        folder: folder.into(),
        body: facts(&[("Starts", &shown(when.0)), ("Ends", &shown(when.1)), ("Location", location), ("With", people)], body),
        tags: tags(&["calendar", tag]),
        category: "calendar",
        ..Default::default()
    }
}

/// A day or a time, as UTC, so that ends can be compared as texts.
fn utc(at: &str) -> String {
    DateTime::parse_from_rfc3339(at).map_or(at.to_string(), |t| t.to_utc().to_rfc3339_opts(SecondsFormat::Secs, true))
}

async fn google_calendar(api: &Api, known: &Known, out: &mut Fetched) -> Result<()> {
    let (from, to) = window();
    let mut page = String::new();
    loop {
        let query = [("timeMin", from.as_str()), ("timeMax", &to), ("singleEvents", "true"), ("orderBy", "startTime"), ("maxResults", "250"), ("pageToken", &page)];
        let query: Vec<_> = query.into_iter().filter(|(_, v)| !v.is_empty()).collect();
        let answer = api.json("https://www.googleapis.com/calendar/v3/calendars/primary/events", &query, None).await?;
        for item in list(&answer["items"]).iter().filter(|e| text(e, "/status") != "cancelled") {
            let time = |side: &str| titled(text(item, &format!("/{side}/dateTime")), text(item, &format!("/{side}/date")));
            let name = |p: &Value| titled(text(p, "/displayName"), text(p, "/email"));
            let people = list(&item["attendees"]).iter().map(name).collect::<Vec<_>>().join(", ");
            let copy = event(text(item, "/summary"), "Google Calendar", (&time("start"), &time("end")), text(item, "/location"), &people, text(item, "/description"), "google-calendar");
            out.items.push((format!("gcal:{}", text(item, "/id")), utc(&time("end")), copy));
        }
        page = text(&answer, "/nextPageToken").into();
        if page.is_empty() {
            break;
        }
    }
    cancelled(known, "gcal:", &from, out);
    out.watermark = Some(from);
    Ok(())
}

const DRIVE: &str = "https://www.googleapis.com/drive/v3";
const DOCUMENT: &str = "application/vnd.google-apps.document";

/// The first sync reads the newest documents. Later ones read Drive's own list of changes.
async fn google_drive(api: &Api, last: Option<&str>, out: &mut Fetched) -> Result<()> {
    let Some(mut page) = last.filter(|w| w.bytes().all(|b| b.is_ascii_digit())).map(str::to_string) else {
        let start = api.json(&format!("{DRIVE}/changes/startPageToken"), &[], None).await?;
        let only = format!("trashed = false and mimeType = '{DOCUMENT}'");
        let query = [("q", only.as_str()), ("pageSize", "50"), ("orderBy", "modifiedTime desc"), ("fields", "files(id,name,modifiedTime,createdTime,webViewLink)")];
        let answer = api.json(&format!("{DRIVE}/files"), &query, None).await?;
        for file in list(&answer["files"]) {
            read_document(api, file, out).await?;
        }
        out.watermark = Some(text(&start, "/startPageToken").into());
        return Ok(());
    };
    loop {
        let fields = "newStartPageToken,nextPageToken,changes(fileId,removed,file(id,name,mimeType,trashed,modifiedTime,createdTime,webViewLink))";
        let answer = api.json(&format!("{DRIVE}/changes"), &[("pageToken", &page), ("pageSize", "100"), ("fields", fields)], None).await?;
        for change in list(&answer["changes"]) {
            let file = &change["file"];
            if change["removed"] == true || file["trashed"] == true {
                out.gone.push(format!("gdrive:{}", text(change, "/fileId")));
            } else if text(file, "/mimeType") == DOCUMENT {
                read_document(api, file, out).await?;
            }
        }
        let next = text(&answer, "/nextPageToken");
        out.watermark = Some(titled(next, text(&answer, "/newStartPageToken")));
        if next.is_empty() {
            return Ok(());
        }
        if out.items.len() >= MOST {
            out.more = true;
            return Ok(());
        }
        page = next.into();
    }
}

/// Adds one document, or notes why it could not be read, so that it does not hold up the others.
async fn read_document(api: &Api, file: &Value, out: &mut Fetched) -> Result<()> {
    match document(api, file).await {
        Ok(item) => out.items.push(item),
        Err(refusal) if refusal.stops_all() => return Err(refusal.why),
        Err(refusal) => out.failed.push(FailedCopy {
            reference: format!("gdrive:{}", text(file, "/id")),
            name: titled(text(file, "/name"), "Document without a title"),
            why: refusal.why,
        }),
    }
    Ok(())
}

async fn document(api: &Api, file: &Value) -> std::result::Result<(String, String, SourceText), Refusal> {
    let (id, changed) = (text(file, "/id"), text(file, "/modifiedTime"));
    let content = match api.request(&format!("{DRIVE}/files/{id}/export"), &[("mimeType", "text/plain")], None).await {
        Ok(content) => match crate::body::bytes(content, crate::body::LARGEST).await {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            // It must not hold up the others.
            Err(crate::body::Unread::TooLarge) => "This document is too large to copy. Open it in Google Drive.".into(),
            Err(crate::body::Unread::Broken) => {
                let why = format!("{} stopped in the middle of a document.", api.name);
                return Err(Refusal { status: Some(StatusCode::OK), why });
            }
        },
        // Too large, or its owner does not allow downloads. It must not hold up the others.
        Err(refusal) if matches!(refusal.status, Some(StatusCode::FORBIDDEN | StatusCode::NOT_FOUND)) => "Google Drive does not give out the text of this document. Open it there.".into(),
        Err(refusal) => return Err(refusal),
    };
    let copy = SourceText {
        title: titled(text(file, "/name"), "Document without a title"),
        folder: "Google Drive".into(),
        body: facts(&[("Link", text(file, "/webViewLink"))], content.trim_start_matches('\u{feff}')),
        tags: tags(&["google-drive"]),
        category: "file",
        created: Some(text(file, "/createdTime").to_string()).filter(|t| !t.is_empty()),
        updated: Some(changed.to_string()).filter(|t| !t.is_empty()),
    };
    Ok((format!("gdrive:{id}"), changed.into(), copy))
}

// ---- Microsoft ----

const GRAPH: &str = "https://graph.microsoft.com/v1.0/me";

async fn microsoft(api: &Api, last: Option<&str>, known: &Known, out: &mut Fetched) -> Result<()> {
    let next = |answer: &Value| Some(text(answer, "/@odata.nextLink").to_string()).filter(|n| n.starts_with("https://graph.microsoft.com/"));
    let since = last.filter(|w| DateTime::parse_from_rfc3339(w).is_ok());
    if since.is_none() {
        out.watermark = None;
    }
    let filter = since.map(|w| format!("receivedDateTime ge {w}")).unwrap_or_default();
    let order = if since.is_some() { "receivedDateTime asc" } else { "receivedDateTime desc" };
    let query = [("$top", "50"), ("$select", "id,subject,from,receivedDateTime,bodyPreview"), ("$orderby", order), ("$filter", &filter)];
    let query: Vec<_> = query.into_iter().filter(|(_, v)| !v.is_empty()).collect();
    let mut answer = api.json(&format!("{GRAPH}/mailFolders/inbox/messages"), &query, None).await?;
    loop {
        for mail in list(&answer["value"]) {
            let at = text(mail, "/receivedDateTime");
            if out.watermark.as_deref().is_none_or(|w| w < at) {
                out.watermark = Some(at.into());
            }
            let reference = format!("outlook_mail:{}", text(mail, "/id"));
            if known.contains_key(&reference) {
                continue;
            }
            let (name, address) = (text(mail, "/from/emailAddress/name"), text(mail, "/from/emailAddress/address"));
            let from = if name.is_empty() || name == address { address.into() } else { format!("{name} <{address}>") };
            let copy = SourceText {
                title: titled(text(mail, "/subject"), "Mail without a subject"),
                folder: "Outlook".into(),
                body: facts(&[("From", &from), ("Date", at)], text(mail, "/bodyPreview")),
                tags: tags(&["email", "outlook"]),
                category: "email",
                created: Some(at.into()),
                updated: Some(at.into()),
            };
            out.items.push((reference, at.into(), copy));
        }
        let Some(more) = next(&answer).filter(|_| since.is_some()) else { break };
        if out.items.len() >= MOST {
            out.more = true;
            break;
        }
        answer = api.json(&more, &[], None).await?;
    }

    let (from, to) = window();
    let query = [("startDateTime", from.as_str()), ("endDateTime", &to), ("$top", "100"), ("$select", "id,subject,start,end,location,attendees,bodyPreview,isCancelled")];
    let mut answer = api.json(&format!("{GRAPH}/calendarView"), &query, None).await?;
    loop {
        for item in list(&answer["value"]).iter().filter(|e| e["isCancelled"] != true) {
            // Graph gives UTC without saying so in the text.
            let time = |side: &str| {
                let at = text(item, &format!("/{side}/dateTime"));
                at.parse::<NaiveDateTime>().map_or(at.to_string(), |t| t.and_utc().to_rfc3339_opts(SecondsFormat::Secs, true))
            };
            let people = list(&item["attendees"]).iter().map(|p| titled(text(p, "/emailAddress/name"), text(p, "/emailAddress/address"))).collect::<Vec<_>>().join(", ");
            let copy = event(text(item, "/subject"), "Outlook Calendar", (&time("start"), &time("end")), text(item, "/location/displayName"), &people, text(item, "/bodyPreview"), "outlook");
            out.items.push((format!("outlook_cal:{}", text(item, "/id")), time("end"), copy));
        }
        let Some(more) = next(&answer) else { break };
        answer = api.json(&more, &[], None).await?;
    }
    cancelled(known, "outlook_cal:", &from, out);
    Ok(())
}

// ---- GitHub and Linear ----

async fn github(api: &Api, last: Option<&str>, known: &Known, out: &mut Fetched) -> Result<()> {
    for page in 1.. {
        let page = page.to_string();
        // Oldest change first, so that the watermark can stop anywhere.
        let mut query = vec![("filter", "assigned"), ("sort", "updated"), ("direction", "asc"), ("per_page", "100"), ("page", page.as_str())];
        match last {
            Some(since) => query.extend([("state", "all"), ("since", since)]),
            None => query.push(("state", "open")),
        }
        let answer = api.json("https://api.github.com/issues", &query, None).await?;
        for issue in list(&answer) {
            let (reference, changed) = (format!("github:{}", issue["id"]), text(issue, "/updated_at"));
            out.watermark = Some(changed.into());
            // Something closed that was never copied is of no use here.
            if known.get(&reference).is_some_and(|k| k == changed) || (text(issue, "/state") == "closed" && !known.contains_key(&reference)) {
                continue;
            }
            let kind = if issue["pull_request"].is_object() { "pull-request" } else { "issue" };
            let place = titled(text(issue, "/repository/full_name"), "GitHub");
            let copy = SourceText {
                title: format!("{place} #{}: {}", issue["number"], text(issue, "/title")),
                folder: "GitHub".into(),
                body: facts(&[("State", text(issue, "/state")), ("Link", text(issue, "/html_url"))], text(issue, "/body")),
                tags: tags(&["github", kind]),
                category: "service",
                created: Some(text(issue, "/created_at").into()),
                updated: Some(changed.into()),
            };
            out.items.push((reference, changed.into(), copy));
        }
        if list(&answer).len() < 100 {
            break;
        }
        if out.items.len() >= MOST {
            out.more = true;
            break;
        }
    }
    if out.watermark.is_none() {
        out.watermark = Some(Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true));
    }
    Ok(())
}

async fn linear(api: &Api, last: Option<&str>, known: &Known, out: &mut Fetched) -> Result<()> {
    const QUERY: &str = "query($filter: IssueFilter, $after: String) { viewer { assignedIssues(first: 50, after: $after, orderBy: updatedAt, filter: $filter) { nodes { id identifier title description dueDate createdAt updatedAt url state { name type } } pageInfo { hasNextPage endCursor } } } }";
    let filter = match last {
        Some(since) => json!({ "updatedAt": { "gt": since } }),
        None => json!({ "state": { "type": { "nin": ["completed", "canceled"] } } }),
    };
    let mut after = Value::Null;
    let mut newest = last.unwrap_or_default().to_string();
    // Linear lists the newest change first, so the watermark moves only when all pages are read.
    loop {
        let answer = api.json("https://api.linear.app/graphql", &[], Some(json!({ "query": QUERY, "variables": { "filter": filter, "after": after } }))).await?;
        if let Some(error) = list(&answer["errors"]).first() {
            return Err(format!("{} refused the question: {}", api.name, text(error, "/message")));
        }
        let page = &answer["data"]["viewer"]["assignedIssues"];
        for issue in list(&page["nodes"]) {
            let (reference, changed) = (format!("linear:{}", text(issue, "/id")), text(issue, "/updatedAt"));
            newest = newest.max(changed.into());
            if matches!(text(issue, "/state/type"), "completed" | "canceled") && !known.contains_key(&reference) {
                continue;
            }
            let copy = SourceText {
                title: format!("{}: {}", text(issue, "/identifier"), text(issue, "/title")),
                folder: "Linear".into(),
                body: facts(&[("State", text(issue, "/state/name")), ("Due", text(issue, "/dueDate")), ("Link", text(issue, "/url"))], text(issue, "/description")),
                tags: tags(&["linear", "issue"]),
                category: "service",
                created: Some(text(issue, "/createdAt").into()),
                updated: Some(changed.into()),
            };
            out.items.push((reference, changed.into(), copy));
        }
        if page["pageInfo"]["hasNextPage"] != true {
            break;
        }
        after = page["pageInfo"]["endCursor"].clone();
    }
    out.watermark = Some(if newest.is_empty() { Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true) } else { newest });
    Ok(())
}

// ---- Slack and Notion ----

async fn slack(api: &Api, known: &Known, out: &mut Fetched) -> Result<()> {
    // Slack reports most errors in the answer of a request that succeeded.
    let ask = async |method: &str, query: &[(&str, &str)]| {
        let answer = api.json(&format!("https://slack.com/api/{method}"), query, None).await?;
        if answer["ok"] == true { Ok(answer) } else { Err(format!("{} refused this ({}). Connect it again if it goes on.", api.name, text(&answer, "/error"))) }
    };
    let (mut channels, mut cursor) = (Vec::new(), String::new());
    loop {
        let query = [("types", "public_channel"), ("exclude_archived", "true"), ("limit", "200"), ("cursor", cursor.as_str())];
        let answer = ask("users.conversations", &query).await?;
        channels.extend(list(&answer["channels"]).iter().cloned());
        cursor = text(&answer, "/response_metadata/next_cursor").into();
        if cursor.is_empty() {
            break;
        }
    }
    let mut people: HashMap<String, String> = HashMap::new();
    for channel in &channels {
        let (id, name) = (text(channel, "/id"), text(channel, "/name"));
        let reference = format!("slack:{id}");
        let answer = ask("conversations.history", &[("channel", id), ("limit", "50")]).await?;
        let messages = list(&answer["messages"]);
        let Some(newest) = messages.first().map(|m| text(m, "/ts")) else { continue };
        if known.get(&reference).is_some_and(|k| k == newest) {
            continue;
        }
        for message in messages {
            let named = text(message, "/text").split("<@").skip(1).filter_map(|rest| rest.split(['>', '|']).next());
            for person in named.chain([text(message, "/user")]).filter(|p| !p.is_empty()) {
                if !people.contains_key(person) {
                    let user = &ask("users.info", &[("user", person)]).await?["user"];
                    let name = titled(text(user, "/profile/display_name"), &titled(text(user, "/real_name"), text(user, "/name")));
                    people.insert(person.into(), name);
                }
            }
        }
        let at = |ts: &str| ts.split('.').next().and_then(|s| s.parse().ok()).and_then(|s| DateTime::from_timestamp(s, 0));
        let line = |m: &Value| {
            let who = people.get(text(m, "/user")).cloned().unwrap_or_else(|| titled(text(m, "/username"), "Someone"));
            let mut said = text(m, "/text").to_string();
            people.iter().for_each(|(id, name)| said = said.replace(&format!("<@{id}>"), &format!("@{name}")));
            let when = at(text(m, "/ts")).map(|t| t.format("%Y-%m-%d %H:%M UTC").to_string()).unwrap_or_default();
            (!said.is_empty()).then(|| format!("- **{who}** ({when}): {}", plain(&said).replace('\n', "\n  ")))
        };
        let lines: Vec<String> = messages.iter().rev().filter_map(line).collect();
        if lines.is_empty() {
            continue;
        }
        let copy = SourceText {
            title: format!("Slack #{name}"),
            folder: "Slack".into(),
            body: format!("The last {} messages in #{name}.\n\n{}", lines.len(), lines.join("\n")),
            tags: tags(&["slack", "messages"]),
            category: "messages",
            updated: at(newest).map(|t| t.to_rfc3339()),
            ..Default::default()
        };
        out.items.push((reference, newest.into(), copy));
        out.watermark = out.watermark.take().max(Some(newest.into()));
    }
    Ok(())
}

async fn notion(api: &Api, last: Option<&str>, out: &mut Fetched) -> Result<()> {
    let mut pages: Vec<Value> = Vec::new();
    let mut cursor = Value::Null;
    // Newest first, and only what the search shows. The texts are read from the oldest on.
    'search: loop {
        let mut body = json!({ "page_size": 100, "filter": { "property": "object", "value": "page" }, "sort": { "direction": "descending", "timestamp": "last_edited_time" } });
        if !cursor.is_null() {
            body["start_cursor"] = cursor;
        }
        let answer = api.json("https://api.notion.com/v1/search", &[], Some(body)).await?;
        for page in list(&answer["results"]) {
            // Notion gives times to the minute, so the same minute is read again.
            if last.is_some_and(|w| text(page, "/last_edited_time") < w) || last.is_none() && pages.len() == FIRST {
                break 'search;
            }
            pages.push(page.clone());
        }
        cursor = answer["next_cursor"].clone();
        if answer["has_more"] != true || cursor.is_null() {
            break;
        }
    }
    out.more = pages.len() > MOST;
    for page in pages.iter().rev().take(MOST) {
        match notion_page(api, page).await {
            Ok(item) => out.items.push(item),
            Err(refusal) if refusal.stops_all() => return Err(refusal.why),
            Err(refusal) => out.failed.push(FailedCopy {
                reference: format!("notion:{}", text(page, "/id")),
                name: page_title(page),
                why: refusal.why,
            }),
        }
        out.watermark = Some(text(page, "/last_edited_time").into());
    }
    Ok(())
}

fn page_title(page: &Value) -> String {
    let parts = page["properties"].as_object().into_iter().flatten().filter(|(_, p)| p["type"] == "title");
    let title: String = parts.map(|(_, p)| rich(&p["title"])).collect();
    titled(title.trim(), "Page without a title")
}

async fn notion_page(api: &Api, page: &Value) -> std::result::Result<(String, String, SourceText), Refusal> {
    let (id, changed) = (text(page, "/id"), text(page, "/last_edited_time"));
    let copy = SourceText {
        title: page_title(page),
        folder: "Notion".into(),
        body: facts(&[("Link", text(page, "/url"))], &blocks(api, id).await?),
        tags: tags(&["notion"]),
        category: "note",
        created: Some(text(page, "/created_time").into()),
        updated: Some(changed.into()),
    };
    Ok((format!("notion:{id}"), changed.into(), copy))
}

fn rich(parts: &Value) -> String {
    list(parts).iter().filter_map(|t| t["plain_text"].as_str()).collect()
}

/// The text of a page, with the blocks inside other blocks.
async fn blocks(api: &Api, page: &str) -> std::result::Result<String, Refusal> {
    let mut out = String::new();
    // What is still to be written, the next one last.
    let mut left: Vec<(usize, Value)> = vec![(0, json!({ "id": page, "has_children": true }))];
    while let Some((depth, block)) = left.pop() {
        let kind = text(&block, "/type");
        let said = rich(&block[kind]["rich_text"]);
        let mark = match kind {
            "heading_1" => "# ",
            "heading_2" => "## ",
            "heading_3" => "### ",
            "bulleted_list_item" | "toggle" => "- ",
            "numbered_list_item" => "1. ",
            "to_do" if block[kind]["checked"] == true => "- [x] ",
            "to_do" => "- [ ] ",
            "quote" | "callout" => "> ",
            _ => "",
        };
        if kind == "code" {
            out += &format!("```\n{said}\n```\n");
        } else if !said.is_empty() {
            let indent = "  ".repeat(depth.saturating_sub(1));
            out += &format!("{indent}{mark}{said}\n{}", if mark.starts_with(['-', '1']) { "" } else { "\n" });
        }
        // Pages inside a page are pages of their own.
        if block["has_children"] != true || matches!(kind, "child_page" | "child_database") || out.len() > LONGEST {
            continue;
        }
        let mut inside = Vec::new();
        let mut cursor = String::new();
        loop {
            let query = [("page_size", "100"), ("start_cursor", cursor.as_str())];
            let query = if cursor.is_empty() { &query[..1] } else { &query[..] };
            let answer = api.json(&format!("https://api.notion.com/v1/blocks/{}/children", text(&block, "/id")), query, None).await?;
            inside.extend(list(&answer["results"]).iter().map(|b| (depth + 1, b.clone())));
            cursor = text(&answer, "/next_cursor").into();
            if cursor.is_empty() {
                break;
            }
        }
        left.extend(inside.into_iter().rev());
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
