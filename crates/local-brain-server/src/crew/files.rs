//! Files, their history and the viewer, plus the times a schedule skipped.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body as Bytes;
use axum::extract::multipart::{Multipart, MultipartError};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use crew_core::extract::{Purpose, TEXT_LIMIT, inspect};
use crew_core::fields::{Edit, Line, Raw, Text, parse};
use crew_core::library::{self, Audience, Export, Share};
use crew_core::{Error, Result, brain, calendar_link, previews, schedule_log, schedules, valid};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{Semaphore, SemaphorePermit};
use tokio::time::timeout;

use super::people::public;
use super::{Body, CrewState, Part, Refusal, Reply};

const LARGEST: usize = 100_000_000;

/// Large documents take memory many times their size, so only two are read at a time.
static READERS: Semaphore = Semaphore::const_new(2);

async fn reader() -> Reply<SemaphorePermit<'static>> {
    match timeout(Duration::from_secs(20), READERS.acquire()).await {
        Ok(Ok(permit)) => Ok(permit),
        _ => Err(Error::new(503, "The document reader is busy. Try again.").into()),
    }
}

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/w/{wid}/library-search", post(search))
        .route("/api/w/{wid}/history/{key}", get(history))
        .route("/api/w/{wid}/upload", post(upload))
        // Ends in `upload`, so that a file fits.
        .route("/api/w/{wid}/sent/upload", post(super::sent::sent))
        .route("/api/moves/upload", post(super::sent::moved_in))
        .route("/api/w/{wid}/action/brain.retry-file", post(read_again))
        .route("/api/w/{wid}/files/{key}", get(download))
        .route("/api/w/{wid}/preview/{key}", get(preview))
        .route("/api/w/{wid}/schedules/{key}/gaps/{gap}", get(skipped))
        .route("/api/w/{wid}/schedules.ics", get(calendar))
        // Opened by calendar apps, which cannot sign in. The secret in the address is the key.
        .route("/calendar/{file}", get(subscribed))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    query: Text<1, 200>,
}

async fn search(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Search>) -> Reply {
    Ok(Json(json!(state.view(wid, move |ctx| library::matches(ctx, &p.query)).await?)))
}

async fn history(State(state): State<CrewState>, Path((wid, key)): Path<(String, String)>) -> Reply {
    Ok(Json(json!(state.view(wid, move |ctx| library::versions(ctx, &key)).await?)))
}

/// What a person chose about the file. The text of a new Brain entry comes from the file itself.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Upload {
    purpose: Purpose,
    scope: Share,
    room: Line,
    agent: Line,
    area: Option<Text<1, 80>>,
    slot: Text<0, 100>,
    title: Text<0, 180>,
    /// Replaces the text of the file, as a description does for a picture.
    text: Raw<TEXT_LIMIT>,
    description: Text<0, 1200>,
    folder: Text<0, 160>,
}

fn broken(error: MultipartError) -> Error {
    Error::new(422, format!("The file did not arrive complete: {}", error.body_text()))
}

async fn received(mut form: Multipart) -> Result<(String, Vec<u8>, Upload)> {
    let (mut file, mut choices) = (None, Upload::default());
    while let Some(mut field) = form.next_field().await.map_err(broken)? {
        match field.name() {
            Some("file") => {
                let name = field.file_name().unwrap_or("File").to_string();
                let mut data = Vec::new();
                while let Some(part) = field.chunk().await.map_err(broken)? {
                    valid(data.len() + part.len() <= LARGEST, "Choose a nonempty file up to 100 MB.")?;
                    data.extend_from_slice(&part);
                }
                file = Some((name, data));
            }
            Some("metadata") => {
                let text = field.text().await.map_err(broken)?;
                valid(crew_core::fields::few_enough(text.as_bytes()), "Check the file details.")?;
                let sent: Value = serde_json::from_str(&text).map_err(|_| Error::new(422, "Check the file details."))?;
                choices = parse(sent)?;
            }
            _ => {}
        }
    }
    let (name, data) = file.ok_or_else(|| Error::new(422, "Choose a file."))?;
    Ok((name, data, choices))
}

async fn upload(State(state): State<CrewState>, Path(wid): Path<String>, form: Multipart) -> Reply {
    // Only a member may make this computer read a file.
    state.view(wid.clone(), |_| Ok(())).await?;
    let (name, data, p) = received(form).await.map_err(super::Refusal)?;
    let purpose = p.purpose;
    let reading = reader().await?;
    let (name, data, details) = state
        .run(move |_| {
            let details = inspect(&name, &data, purpose)?;
            Ok((name, data, details))
        })
        .await?;
    drop(reading);
    // A document that was not read is kept, and the window says so at once.
    let unread = details.unreadable.map(|why| why.sentence());
    let upload_bytes = data.len() as i64;
    let tid = state.request_tenant_id();
    let wid_for_usage = wid.clone();
    let saved = state
        .edit(wid, move |ctx| {
            let audience =
                Audience { scope: p.scope.name().into(), room: p.room.into_string(), agent: p.agent.into_string() };
            // The same thing added again to a chat or to the Brain is the one already there.
            if purpose == Purpose::Chat {
                let held = library::same_files(ctx, &audience, &data)?;
                if let Some(file) = held.into_iter().find(|file| file.text("name") == name) {
                    return Ok(json!({"id": file.id, "existing": true}));
                }
            }
            if purpose == Purpose::Brain
                && let Some((file, knowledge)) = brain::same_document(ctx, &audience, &data, &p.text.0)?
            {
                return Ok(json!({"id": file, "knowledge": knowledge, "existing": true}));
            }
            let file = library::store_upload(ctx, &audience, &name, &data, &details, Value::Null)?;
            if purpose != Purpose::Brain {
                return Ok(json!({"id": file.id, "unread": unread}));
            }
            let entry = brain::Add {
                scope: audience.scope,
                room: audience.room,
                agent: audience.agent,
                area: p.area.map_or_else(|| "Business".into(), Text::into_string),
                slot: p.slot.into_string(),
                title: p.title.into_string(),
                text: p.text.0,
                description: p.description.into_string(),
                folder: p.folder.into_string(),
                kind: brain::SourceType::File,
                artifact: file.id.clone(),
                ..brain::Add::default()
            };
            Ok(json!({"id": file.id, "knowledge": brain::add(ctx, entry, None)?.id, "unread": unread}))
        })
        .await?;
    if saved.get("existing") != Some(&Value::Bool(true))
        && let Some(artifact_id) = saved["id"].as_str()
    {
        let store = state.store.clone();
        let idem = format!("upload:{artifact_id}");
        tokio::task::spawn_blocking(move || {
            let _ = crew_core::tenancy::record_usage(
                &store,
                &tid,
                &idem,
                "storage_upload_bytes",
                upload_bytes,
                json!({ "workspace": wid_for_usage }),
            );
        });
    }
    Ok(Json(saved))
}

/// Reads the same file again. Not an ordinary action, because those run inside a transaction and
/// a long document would hold up every other change.
async fn read_again(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Value>) -> Reply {
    let p: Arc<Edit> = Arc::new(parse(p).map_err(super::Refusal)?);
    let asked = p.clone();
    let (file, data) = state.view(wid.clone(), move |ctx| brain::original(ctx, &asked)).await?;
    let reading = reader().await?;
    let (file, found) =
        state.run(move |_| {
            workspace_core::reading::try_again(&data);
            inspect(file.text("name"), &data, Purpose::Brain).map(|found| (file, found))
        }).await?;
    drop(reading);
    let saved = state.edit(wid, move |ctx| brain::reread(ctx, &p, &file, found)).await?;
    Ok(Json(public(saved.view())))
}

#[derive(Deserialize)]
struct Format {
    #[serde(default)]
    fmt: Option<String>,
    #[serde(default)]
    inline: bool,
}

async fn download(
    State(state): State<CrewState>,
    Path((wid, key)): Path<(String, String)>,
    Part(Query(p)): Part<Query<Format>>,
    headers: HeaderMap,
) -> Reply<Response> {
    let file = state
        .view(wid, move |ctx| {
            library::export(ctx, &ctx.get(&key, "artifact")?, p.fmt.as_deref().unwrap_or("original"))
        })
        .await?;
    Ok(answer(file, headers.get(header::RANGE).map(|range| range.to_str().unwrap_or("")), p.inline))
}

/// First and last byte of a single range, or `None` when the file has no such part.
fn part(range: &str, size: usize) -> Option<(usize, usize)> {
    let (start, end) = range.strip_prefix("bytes=")?.split_once('-')?;
    let number = |text: &str| match text {
        "" => Some(None),
        text if text.len() <= 12 && text.bytes().all(|b| b.is_ascii_digit()) => text.parse::<usize>().ok().map(Some),
        _ => None,
    };
    let last = size.checked_sub(1)?;
    let (first, last) = match (number(start)?, number(end)?) {
        (None, None) => return None,
        (None, Some(count)) => (size.saturating_sub(count), last),
        (Some(first), None) => (first, last),
        (Some(first), Some(end)) => (first, end.min(last)),
    };
    (first <= last).then_some((first, last))
}

fn answer(file: Export, range: Option<&str>, inline: bool) -> Response {
    let mime_lower = file.mime.to_ascii_lowercase();
    let safe_image = matches!(
        mime_lower.as_str(),
        "image/png" | "image/jpeg" | "image/webp" | "image/gif" | "image/avif" | "image/bmp" | "image/x-icon"
    );
    let safe_av = (mime_lower.starts_with("audio/") || mime_lower.starts_with("video/"))
        && !mime_lower.contains("xml")
        && !mime_lower.contains("html");
    // Everything else (including image/svg+xml, text/html, application/xhtml+xml) could run in the window, so it is only ever saved.
    let mode = if inline && (safe_image || safe_av) { "inline" } else { "attachment" };
    let name: String = file
        .name
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => char::from(b).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect();
    let headers = [
        (header::CONTENT_TYPE, file.mime),
        (header::CONTENT_DISPOSITION, format!("{mode}; filename*=UTF-8''{name}")),
        (header::ACCEPT_RANGES, "bytes".into()),
    ];
    let (size, mut data) = (file.data.len(), file.data);
    let Some(range) = range else { return (headers, Bytes::from(data)).into_response() };
    let Some((first, last)) = part(range, size) else {
        return (StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{size}"))]).into_response();
    };
    data.truncate(last + 1);
    data.drain(..first);
    let shown = [(header::CONTENT_RANGE, format!("bytes {first}-{last}/{size}"))];
    (StatusCode::PARTIAL_CONTENT, headers, shown, Bytes::from(data)).into_response()
}

#[derive(Deserialize)]
struct Place {
    version: i64,
    #[serde(default)]
    index: usize,
    /// A sheet's worked-out values in place of its formulas.
    #[serde(default)]
    values: bool,
}

async fn preview(
    State(state): State<CrewState>,
    Path((wid, key)): Path<(String, String)>,
    Part(Query(p)): Part<Query<Place>>,
) -> Reply {
    let (space, id) = (wid.clone(), key.clone());
    let (file, data) = state.view(space, move |ctx| previews::source(ctx, &id, p.version)).await?;
    let reading = reader().await?;
    let view = state.run(move |_| previews::read(&file, &data, p.index, !p.values)).await?;
    drop(reading);
    // Reading the document can outlive the person's access to it.
    state.view(wid, move |ctx| ctx.at(&key, "artifact", p.version)).await?;
    Ok(Json(view))
}

#[derive(Deserialize)]
struct Before {
    #[serde(default)]
    before: i64,
}

async fn skipped(
    State(state): State<CrewState>,
    Part(Path((wid, key, gap))): Part<Path<(String, String, i64)>>,
    Part(Query(p)): Part<Query<Before>>,
) -> Reply {
    let page = state
        .view(wid, move |ctx| {
            valid(gap > 0 && p.before >= 0, "Choose a valid group and time.")?;
            schedule_log::page(ctx, &key, gap, p.before)
        })
        .await?;
    Ok(Json(page))
}

async fn calendar(State(state): State<CrewState>, Path(wid): Path<String>) -> Reply<Response> {
    let text = state.view(wid, schedules::calendar).await?;
    let headers = [
        (header::CONTENT_TYPE, "text/calendar; charset=utf-8"),
        (header::CONTENT_DISPOSITION, "attachment; filename=\"schedules.ics\""),
    ];
    Ok((headers, text).into_response())
}

async fn subscribed(State(state): State<CrewState>, Path(file): Path<String>) -> Reply<Response> {
    let secret = file.strip_suffix(".ics").unwrap_or("").to_string();
    let text = state.run(move |s| calendar_link::open(&s.store, &s.actor, &secret)).await?;
    let text = text.ok_or_else(|| Refusal(Error::new(404, "This calendar address no longer works.")))?;
    Ok(([(header::CONTENT_TYPE, "text/calendar; charset=utf-8")], text).into_response())
}

#[cfg(test)]
mod tests {
    use super::part;

    #[test]
    fn ranges_stay_inside_the_file() {
        let cases = [
            ("bytes=1-3", Some((1, 3))),
            ("bytes=4-", Some((4, 9))),
            ("bytes=-3", Some((7, 9))),
            ("bytes=-99", Some((0, 9))),
            ("bytes=8-99", Some((8, 9))),
            ("bytes=-0", None),
            ("bytes=10-", None),
            ("bytes=3-1", None),
            ("bytes=-", None),
            ("bytes=0-1,3-4", None),
            ("bytes=+1-3", None),
            ("items=0-1", None),
        ];
        for (range, expected) in cases {
            assert_eq!(part(range, 10), expected, "{range}");
        }
        assert_eq!(part("bytes=0-", 0), None);
    }
}
