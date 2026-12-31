//! Notes, tasks, meetings, folders, the trash and search over HTTP.

use std::io::{Read, Seek};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use crew_core::actions::{self, Act};
use crew_core::retrieval;
use futures::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use workspace_core::{CreateMeetingInput, FormatError, MeetingEdit, NoteEdit, SmartFolder, TaskEdit, TidyMove, delete_smart_folder, load_smart_folders, save_smart_folder};
use workspace_core::{adapt_draft_locally, analyze_writing_style};

use crate::agent::{hide_locked, hide_now_locked};
use crate::company_link::step::free_to_move;
use crate::reply::{Answer, Fault, Reply, file};
use crate::{AppState, search_model};

/// Room for a file of 11 MB in base64, the largest the interface sends.
const ATTACHMENT_BODY: usize = 15 * 1024 * 1024;
/// A little more than an import takes, so that its own message explains the limit.
const ARCHIVE_BODY: usize = 210 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/search", get(search))
        .route("/api/search/model", get(model_status).post(model_download).delete(model_remove))
        .route("/api/style/profile", get(style_profile).post(style_profile_selected))
        .route("/api/style/adapt", post(style_adapt))
        .route("/api/notes", post(save_note))
        .route("/api/notes/{id}", get(note).delete(delete_note))
        .route("/api/notes/{id}/duplicate", post(duplicate_note))
        .route("/api/notes/{id}/export", get(export_note))
        .route("/api/notes/{id}/mentions", get(mentions))
        .route("/api/notes/{id}/related", get(related))
        .route("/api/notes/{id}/link-mention", post(link_mention))
        .route("/api/notes/{id}/recall", post(note_recall))
        .route("/api/notes/{id}/pin", post(pin_note))
        .route("/api/notes/{id}/folder", post(move_note))
        .route("/api/notes/{id}/lock", post(lock_note))
        .route("/api/notes/{id}/unlock", post(unlock_note))
        .route("/api/notes/{id}/checklist/toggle", post(toggle_checkbox))
        .route("/api/notes/{id}/attachments", post(add_attachment).layer(DefaultBodyLimit::max(ATTACHMENT_BODY)))
        .route("/api/notes/{id}/attachments/{file}", get(open_attachment).post(open_locked_attachment).delete(delete_attachment))
        .route("/api/notes/{id}/picture", get(picture))
        .route("/api/tidy", get(tidy_plan).post(tidy_move))
        .route("/api/tidy/undo", post(tidy_undo))
        .route("/api/folders", get(folders).post(create_folder).patch(rename_folder).delete(delete_folder))
        .route("/api/smart-folders", get(smart_folders).post(put_smart_folder))
        .route("/api/smart-folders/{id}", delete(remove_smart_folder))
        .route("/api/tasks", post(save_task))
        .route("/api/tasks/{id}", patch(change_task).delete(delete_task))
        .route("/api/tasks/{id}/duplicate", post(duplicate_task))
        .route("/api/meetings", get(meetings).post(create_meeting))
        .route("/api/meetings/{id}", patch(change_meeting).delete(delete_meeting))
        .route("/api/meetings/{id}/actions-to-tasks", post(actions_to_tasks))
        .route("/api/views", post(save_view))
        .route("/api/views/{id}", delete(delete_view))
        .route("/api/trash", get(trash).delete(empty_trash))
        .route("/api/trash/{id}", delete(purge))
        .route("/api/trash/{id}/restore", post(restore))
        // The address keeps the name of the archive format, which other programs know.
        .route("/api/export/noura", get(export_vault))
        .route("/api/import/noura", post(import_vault).layer(DefaultBodyLimit::max(ARCHIVE_BODY)))
}

type App = State<AppState>;

fn some(id: Option<String>) -> Option<String> {
    id.filter(|i| !i.trim().is_empty())
}

fn created(new: bool, body: Value) -> Reply {
    Ok((if new { StatusCode::CREATED } else { StatusCode::OK }, Json(body)).into_response())
}

// ---- Search ----

#[derive(Deserialize)]
struct Search {
    q: String,
    brief: Option<bool>,
    #[serde(flatten)]
    filters: workspace_core::genui::RecallFilters,
    limit: Option<usize>,
}

/// The one search over the files of the vault and the person's Brain.
async fn search(State(app): App, Query(query): Query<Search>) -> Answer {
    let asked = query.q.clone();
    let state = app.clone();
    let (engine, elapsed, results) = app
        .work(move |v| {
            let limit = query.limit.unwrap_or(16).clamp(1, 50);
            let vault = if query.brief.unwrap_or(false) { v.for_assistants() } else { v.without_locked() };
            // Scope the index before candidate selection, so a rare folder can still fill the list.
            let filtered = query.filters != workspace_core::genui::RecallFilters::default();
            let vault = if filtered {
                let ids: Vec<_> = vault.load_notes().iter().filter(|n| query.filters.matches(n)).map(workspace_core::WorkspaceVault::choice).collect();
                vault.only(&ids)
            } else {
                vault
            };
            let files = vault.search_all(&query.q, 40);
            let (mut sources, weights) = state.sources(Some(&vault), &query.q);
            if filtered {
                sources.retain(|s| s.store == "note");
            }
            let model = workspace_core::embed::installed();
            let hits = retrieval::rank(&sources, model.as_deref(), &query.q, weights, true, limit);
            Ok((files.engine, files.elapsed_ms, retrieval::listed(&hits, &files.results)))
        })
        .await?;
    Ok(Json(json!({ "query": asked, "engine": engine, "elapsedMs": elapsed, "results": results })))
}

/// Other notes, tasks, meetings and records that share words with this note.
async fn related(State(app): App, Path(id): Path<String>) -> Answer {
    let state = app.clone();
    app.work(move |v| {
        let note = v.without_locked().note(&id)?;
        let query = retrieval::related_query(&note.title, &note.tags);
        let (sources, weights) = state.sources(Some(v), &query);
        let model = workspace_core::embed::installed();
        let hits = retrieval::related(&sources, model.as_deref(), &query, weights, &id, 6);
        Ok(Json(json!({ "related": retrieval::listed(&hits, &[]) })))
    })
    .await
}

async fn model_status(State(app): App) -> Answer {
    app.work(|v| Ok(Json(search_model::status(v)))).await
}

#[derive(Deserialize)]
struct Consent {
    #[serde(default)]
    agreed: bool,
}

async fn model_download(State(app): App, Json(consent): Json<Consent>) -> Reply {
    if !consent.agreed {
        return Err(Fault::new(StatusCode::UNPROCESSABLE_ENTITY, "The search model is downloaded only after a person agrees to it."));
    }
    // A model the app carries is used, not downloaded, so the download policy does not apply to it.
    let address = format!("https://{}", workspace_core::embed::MODEL.source);
    if workspace_core::embed::bundled_dir().is_none()
        && let Err(refused) = guard::policy::download(Some(app.current_vault().root()), &address)
    {
        return Ok(crate::hand::answer(&refused));
    }
    search_model::start(app.current_vault());
    Ok((StatusCode::ACCEPTED, Json(search_model::status(&app.current_vault()))).into_response())
}

async fn model_remove(State(app): App) -> Answer {
    app.work(|v| {
        search_model::remove(v)?;
        Ok(Json(search_model::status(v)))
    })
    .await
}

// ---- Tidy folders ----

async fn tidy_plan(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!(v.tidy_plan())))).await
}

#[derive(Deserialize)]
struct Seen {
    moves: Vec<TidyMove>,
}

async fn tidy_move(State(app): App, Json(seen): Json<Seen>) -> Answer {
    app.work(move |v| Ok(Json(json!(v.tidy_move(&seen.moves)?)))).await
}

async fn tidy_undo(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!(v.tidy_undo()?)))).await
}

// ---- Notes ----

async fn note(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "note": v.note(&id)? })))).await
}

async fn save_note(State(app): App, Json(mut edit): Json<NoteEdit>) -> Reply {
    edit.id = some(edit.id);
    let new = edit.id.is_none();
    let (note, renamed) = app.work(move |v| Ok(v.save_note_renaming(edit)?)).await?;
    if new {
        app.announce("note.created", &note.id);
    }
    created(new, json!({ "ok": true, "note": note, "renamed": renamed }))
}

async fn delete_note(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| if v.delete_note(&id)? { Ok(Json(json!({ "ok": true, "deleted": id }))) } else { Err(Fault::missing("note")) }).await
}

async fn duplicate_note(State(app): App, Path(id): Path<String>) -> Reply {
    let asked = app.clone();
    let note = app.work(move |v| {
        let note = v.note(&id)?;
        asked.room(note.body.len() as u64 + note.attachments.iter().map(|file| file.size_bytes).sum::<u64>())?;
        Ok(v.duplicate_note(&id)?)
    });
    created(true, json!({ "ok": true, "note": note.await? }))
}

async fn export_note(State(app): App, Path(id): Path<String>) -> Reply {
    let export = app.work(move |v| Ok(v.export_note(&id)?)).await?;
    Ok(file(&export.filename, export.mime, false, export.content))
}

async fn mentions(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| v.note_mentions(&id).map(|m| Json(json!(m))).ok_or_else(|| Fault::missing("note"))).await
}

#[derive(Deserialize)]
struct Link {
    source_note_id: String,
}

async fn link_mention(State(app): App, Path(id): Path<String>, Json(link): Json<Link>) -> Answer {
    app.work(move |v| {
        let matched = v.link_mention(&link.source_note_id, &id)?;
        Ok(Json(json!({ "ok": true, "matched_text": matched, "source_note_id": link.source_note_id, "target_note_id": id })))
    })
    .await
}

#[derive(Deserialize)]
struct NoteRecall {
    excluded: bool,
    version: Option<String>,
}

async fn note_recall(State(app): App, Path(id): Path<String>, Json(change): Json<NoteRecall>) -> Answer {
    app.work(move |v| {
        let note = v.exclude_from_recall(&id, change.excluded, change.version.as_deref())?;
        Ok(Json(json!({ "ok": true, "note": note })))
    }).await
}

#[derive(Deserialize)]
struct Pin {
    pinned: bool,
}

async fn pin_note(State(app): App, Path(id): Path<String>, Json(pin): Json<Pin>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "note": v.pin_note(&id, pin.pinned)? })))).await
}

#[derive(Deserialize)]
struct Move {
    folder: String,
}

async fn move_note(State(app): App, Path(id): Path<String>, Json(to): Json<Move>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "note": v.move_note_folder(&id, &to.folder)? })))).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Passphrase {
    passphrase: String,
    /// Take the lock off for good, instead of only showing the text once.
    #[serde(default)]
    persist_unlocked: bool,
    /// The refusal that named the files which cannot be opened, sent back by a person who gives
    /// those up.
    #[serde(default)]
    give_up: Option<String>,
}

async fn lock_note(State(app): App, Path(id): Path<String>, Json(with): Json<Passphrase>) -> Answer {
    let runs = app.clone();
    let audit_id = id.clone();
    let res = app
        .work(move |v| {
            let before = v.note(&id)?;
            let locked = v.lock_note(&id, &with.passphrase);
            // A step after the note was written locked may fail. Its conversations are hidden then too.
            let happened = locked.is_ok() || v.lock_happened(&before);
            // Named after the conversations were cleared, so that only what really stays is listed.
            let mut copies = None;
            if happened {
                let hidden = hide_locked(v.root(), &before).and_then(|()| runs.note_locks_changed());
                copies = v.copies_left(&before);
                if let Err(why) = hidden {
                    let copies = copies.unwrap_or_default();
                    return Err(Fault::new(StatusCode::INTERNAL_SERVER_ERROR, format!("The note is locked, but {why} {copies}")));
                }
            }
            let note = match (locked, &copies) {
                (Ok(note), _) => note,
                (Err(error), Some(copies)) => return Err(FormatError::Conflict(format!("{error} {copies}")).into()),
                (Err(error), None) => return Err(error.into()),
            };
            let note_id = json!(id);
            let act = Act { kind: "lock", arguments: Some(&note_id), outcome: "locked", ..Act::default() };
            actions::noted(v.root(), &act);
            Ok(Json(json!({ "ok": true, "note": note, "warning": copies })))
        })
        .await?;
    app.audit("note.lock", "note", audit_id, "ALLOW", json!({}));
    Ok(res)
}

pub(crate) fn refused(error: FormatError) -> Fault {
    match error {
        FormatError::Validation(why) => Fault::new(StatusCode::UNAUTHORIZED, why),
        other => other.into(),
    }
}

async fn unlock_note(State(app): App, Path(id): Path<String>, Json(with): Json<Passphrase>) -> Answer {
    let vault_key = app.try_current_vault()?.root().display().to_string();
    if let Err(retry_after) = app.unlock_lockout.check_allowed(&vault_key, &id) {
        app.audit("note.unlock", "note", id.clone(), "DENY", json!({ "reason": "lockout", "retryAfterSeconds": retry_after }));
        return Err(Fault::new(
            StatusCode::TOO_MANY_REQUESTS,
            format!("Too many failed unlock attempts for this note. Try again in {retry_after} seconds."),
        )
        .with("retryAfterSeconds", retry_after));
    }
    let runs = app.clone();
    let note_id = id.clone();
    let persist = with.persist_unlocked;
    let result = app
        .work(move |v| {
            // The warning names what is left sealed, or readable where an earlier version's note
            // could not be sealed, and why.
            let opened = match &with.give_up {
                Some(told) if with.persist_unlocked => v.unlock_losing(&note_id, &with.passphrase, told),
                _ => v.unlock_saying(&note_id, &with.passphrase, with.persist_unlocked),
            };
            let (note, warning) = opened.map_err(refused)?;
            let how = if with.persist_unlocked { "lock removed" } else { "shown once" };
            let note_id_val = json!(note_id);
            let act = Act { kind: "unlock", arguments: Some(&note_id_val), outcome: how, ..Act::default() };
            actions::noted(v.root(), &act);
            // A run shows its text again from the note itself, so a failure here hides nothing.
            if let Err(why) = runs.note_locks_changed() {
                tracing::warn!("After an unlock: {why}");
            }
            // Opening a note of an earlier version seals it, which is a lock for its conversations.
            let warning = match hide_now_locked(v) {
                Ok(()) => warning,
                Err(why) => Some([warning.unwrap_or_default(), why].join(" ").trim().to_string()),
            };
            Ok(Json(json!({ "ok": true, "note": note, "warning": warning })))
        })
        .await;
    match result {
        Ok(res) => {
            app.unlock_lockout.record_success(&vault_key, &id);
            app.audit("note.unlock", "note", id, "ALLOW", json!({ "persistUnlocked": persist }));
            Ok(res)
        }
        Err(err) => {
            if err.status == StatusCode::UNAUTHORIZED {
                app.metrics.inc_unlock_failure();
                app.audit("note.unlock", "note", id.clone(), "DENY", json!({ "reason": "invalid_passphrase" }));
                if let Some(retry_after) = app.unlock_lockout.record_failure(&vault_key, &id) {
                    return Err(Fault::new(
                        StatusCode::TOO_MANY_REQUESTS,
                        format!("Too many failed unlock attempts for this note. Locked for {retry_after} seconds."),
                    )
                    .with("retryAfterSeconds", retry_after));
                }
            }
            Err(err)
        }
    }
}

#[derive(Deserialize)]
struct Toggle {
    index: usize,
    version: Option<String>,
}

async fn toggle_checkbox(State(app): App, Path(id): Path<String>, Json(at): Json<Toggle>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "note": v.toggle_checkbox_at(&id, at.index, at.version.as_deref())? })))).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attachment {
    filename: String,
    #[serde(default)]
    mime: String,
    content_base64: String,
}

async fn add_attachment(State(app): App, Path(id): Path<String>, Json(new): Json<Attachment>) -> Reply {
    let content = B64.decode(new.content_base64.trim()).map_err(|_| Fault::new(StatusCode::UNPROCESSABLE_ENTITY, "The file did not arrive whole. Attach it again."))?;
    let mime = if new.mime.is_empty() { "application/octet-stream".into() } else { new.mime };
    let (note, attachment, notice) = app
        .work(move |v| {
            let (note, attachment) = v.add_note_attachment(&id, &new.filename, &mime, &content)?;
            // The file is kept as it came. What search cannot read in it is said now.
            Ok((note, attachment, workspace_core::words::problem(&content, &new.filename)))
        })
        .await?;
    created(true, json!({ "ok": true, "note": note, "attachment": attachment, "notice": notice }))
}

async fn attachment(app: AppState, id: String, name: String, passphrase: Option<String>) -> Reply {
    let locked = passphrase.is_some();
    let vault_key = app.try_current_vault()?.root().display().to_string();
    if locked && let Err(retry_after) = app.unlock_lockout.check_allowed(&vault_key, &id) {
        return Err(Fault::new(
            StatusCode::TOO_MANY_REQUESTS,
            format!("Too many failed unlock attempts for this note. Try again in {retry_after} seconds."),
        )
        .with("retryAfterSeconds", retry_after));
    }
    let note_id = id.clone();
    let res = app
        .work(move |v| v.read_attachment(&note_id, &name, passphrase.as_deref()).map_err(|e| if locked { refused(e) } else { e.into() }))
        .await;
    let (about, content) = match res {
        Ok(pair) => {
            if locked {
                app.unlock_lockout.record_success(&vault_key, &id);
            }
            pair
        }
        Err(err) => {
            if locked && err.status == StatusCode::UNAUTHORIZED {
                app.metrics.inc_unlock_failure();
                let _ = app.unlock_lockout.record_failure(&vault_key, &id);
            }
            return Err(err);
        }
    };
    // Only plain pictures are shown in the window. Anything else could run as a page.
    let picture = matches!(about.mime.as_str(), "image/png" | "image/jpeg" | "image/webp" | "image/gif");
    Ok(file(&about.name, if picture { &about.mime } else { "application/octet-stream" }, picture, content))
}

async fn open_attachment(State(app): App, Path((id, name)): Path<(String, String)>) -> Reply {
    attachment(app, id, name, None).await
}

async fn open_locked_attachment(State(app): App, Path((id, name)): Path<(String, String)>, Json(with): Json<Passphrase>) -> Reply {
    attachment(app, id, name, Some(with.passphrase)).await
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

async fn picture(State(app): App, Path(id): Path<String>, Query(of): Query<Named>) -> Reply {
    let (name, mime, content) = app.work(move |v| Ok(v.picture(&id, &of.name)?)).await?;
    Ok(file(&name, mime, true, content))
}

async fn delete_attachment(State(app): App, Path((id, name)): Path<(String, String)>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "note": v.delete_attachment(&id, &name)? })))).await
}

// ---- Folders ----

async fn folders(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "folders": v.list_folders() })))).await
}

#[derive(Deserialize)]
struct Folder {
    name: String,
}

async fn create_folder(State(app): App, Json(folder): Json<Folder>) -> Reply {
    created(true, json!({ "ok": true, "folders": app.work(move |v| Ok(v.create_folder(&folder.name)?)).await? }))
}

#[derive(Deserialize)]
struct Rename {
    from: String,
    to: String,
}

async fn rename_folder(State(app): App, Json(folder): Json<Rename>) -> Answer {
    app.work(move |v| {
        free_to_move(v, &folder.from)?;
        Ok(Json(json!({ "ok": true, "folders": v.rename_folder(&folder.from, &folder.to)? })))
    })
    .await
}

/// The notes inside go to the Trash, where they can be restored.
async fn delete_folder(State(app): App, Query(folder): Query<Folder>) -> Answer {
    app.work(move |v| {
        free_to_move(v, &folder.name)?;
        Ok(Json(json!({ "ok": true, "trashed": v.trash_folder(&folder.name)?, "folders": v.list_folders() })))
    })
    .await
}

async fn smart_folders(State(app): App) -> Answer {
    app.work(|v| {
        let mut folders = load_smart_folders(v.root());
        // Nothing is synced from a computer of the server's own.
        if guard::policy::on_server() {
            folders.retain(|folder| folder.source_app.as_deref() != Some("mac-synced"));
        }
        Ok(Json(json!({ "smartFolders": folders })))
    })
    .await
}

async fn put_smart_folder(State(app): App, Json(folder): Json<SmartFolder>) -> Reply {
    created(true, json!({ "ok": true, "smartFolders": app.work(move |v| Ok(save_smart_folder(v.root(), folder)?)).await? }))
}

async fn remove_smart_folder(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "smartFolders": delete_smart_folder(v.root(), &id)? })))).await
}

// ---- Tasks ----

async fn save_task(State(app): App, Json(mut edit): Json<TaskEdit>) -> Reply {
    edit.id = some(edit.id);
    let new = edit.id.is_none();
    let task = app.work(move |v| Ok(v.save_task(edit)?)).await?;
    if new {
        app.announce("task.created", &task.id);
    }
    created(new, json!({ "ok": true, "task": task }))
}

async fn change_task(State(app): App, Path(id): Path<String>, Json(edit): Json<TaskEdit>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "task": v.save_task(TaskEdit { id: Some(id), ..edit })? })))).await
}

async fn delete_task(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| if v.delete_task(&id)? { Ok(Json(json!({ "ok": true, "deleted": id }))) } else { Err(Fault::missing("task")) }).await
}

async fn duplicate_task(State(app): App, Path(id): Path<String>) -> Reply {
    created(true, json!({ "ok": true, "task": app.work(move |v| Ok(v.duplicate_task(&id)?)).await? }))
}

// ---- Meetings ----

async fn meetings(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "meetings": v.load_meetings(), "locked": v.locked_meetings() })))).await
}

async fn create_meeting(State(app): App, Json(input): Json<CreateMeetingInput>) -> Reply {
    let meeting = app.work(move |v| Ok(v.create_meeting(input)?)).await?;
    app.announce("meeting.created", &meeting.id);
    created(true, json!({ "ok": true, "meeting": meeting }))
}

async fn change_meeting(State(app): App, Path(id): Path<String>, Json(edit): Json<MeetingEdit>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "meeting": v.update_meeting(&id, edit)? })))).await
}

async fn delete_meeting(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| if v.delete_meeting(&id)? { Ok(Json(json!({ "ok": true, "deleted": id }))) } else { Err(Fault::missing("meeting")) }).await
}

/// Makes a task of every open action that has none yet, so pressing the button twice is safe.
async fn actions_to_tasks(State(app): App, Path(id): Path<String>) -> Answer {
    let tasks = app
        .work(move |v| Ok(v.tasks_from_actions(&id)?))
        .await?;
    tasks.iter().for_each(|t| app.announce("task.created", &t.id));
    Ok(Json(json!({ "ok": true, "createdCount": tasks.len(), "tasks": tasks })))
}

// ---- Views, trash and archives ----

#[derive(Deserialize)]
struct View {
    title: String,
    prompt: String,
    lens: String,
    #[serde(default)]
    filters: workspace_core::genui::RecallFilters,
}

async fn save_view(State(app): App, Json(view): Json<View>) -> Reply {
    created(true, json!({ "ok": true, "view": app.work(move |v| Ok(v.keep_view(&view.title, &view.prompt, &view.lens, view.filters)?)).await? }))
}

async fn delete_view(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| if v.delete_view(&id)? { Ok(Json(json!({ "ok": true, "deleted": id }))) } else { Err(Fault::missing("view")) }).await
}

async fn trash(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "items": v.list_trash() })))).await
}

async fn restore(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "item": v.restore(&id)? })))).await
}

async fn purge(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| {
        v.purge(&id)?;
        Ok(Json(json!({ "ok": true, "deleted": id })))
    })
    .await
}

async fn empty_trash(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "ok": true, "deletedCount": v.empty_trash()? })))).await
}

async fn export_vault(State(app): App) -> Reply {
    let export = app.work(|v| Ok(v.export_zip()?)).await?;
    Ok(file(&export.filename, export.mime, false, export.content))
}

/// An archive is held in memory whole while it is unpacked, so one is unpacked at a time.
static IMPORT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
/// How long an archive that is being sent may bring nothing, and how long it may take in all.
const QUIET: Duration = Duration::from_secs(60);
const ARRIVES: Duration = Duration::from_secs(600);

fn short() -> Fault {
    Fault::new(StatusCode::PAYLOAD_TOO_LARGE, "The archive did not arrive whole, or is too large. Try again.")
}

/// Writes what is sent to `file`, so that nobody waits for somebody who sends slowly or stops.
async fn receive(body: Body, mut file: tokio::fs::File) -> Result<tokio::fs::File, Fault> {
    let unkept = |_| Fault::new(StatusCode::INSUFFICIENT_STORAGE, "The archive could not be kept. Check the free space.");
    let mut parts = body.into_data_stream();
    let mut size = 0;
    while let Some(part) = tokio::time::timeout(QUIET, parts.next()).await.map_err(|_| short())? {
        let part = part.map_err(|_| short())?;
        size += part.len();
        if size > ARCHIVE_BODY {
            return Err(short());
        }
        file.write_all(&part).await.map_err(unkept)?;
    }
    file.flush().await.map_err(unkept)?;
    Ok(file)
}

/// A file without a name, so that it is gone however the import ends.
fn unnamed(folder: &std::path::Path) -> std::io::Result<std::fs::File> {
    let path = folder.join(format!("arriving-{}", uuid::Uuid::new_v4().simple()));
    let file = std::fs::File::options().read(true).write(true).create_new(true).open(&path)?;
    std::fs::remove_file(&path)?;
    Ok(file)
}

async fn import_vault(State(app): App, request: axum::extract::Request) -> Answer {
    // One at a time for each person, so that nobody fills the disk with archives on their way.
    let mine = app.arriving.clone().try_lock_owned().map_err(|_| {
        Fault::new(StatusCode::CONFLICT, "Your other import is still running. Try again when it is done.")
    })?;
    let failed = || Fault::new(StatusCode::INTERNAL_SERVER_ERROR, "The archive could not be kept. Try again.");
    let file = app.work(move |v| unnamed(v.state_dir()).map_err(|_| failed())).await?;
    let arrived = tokio::time::timeout(ARRIVES, receive(request.into_body(), tokio::fs::File::from_std(file)));
    let mut file = arrived.await.map_err(|_| short())??.into_std().await;
    let busy = || Fault::new(StatusCode::SERVICE_UNAVAILABLE, "Another import is running. Try again when it is done.");
    let turn = tokio::time::timeout(Duration::from_secs(120), IMPORT.acquire()).await;
    let turn = turn.map_err(|_| busy())?.map_err(|_| busy())?;
    app.work(move |v| {
        // Both turns are held until the work is over, also when the caller has gone.
        let _held = (mine, turn);
        let mut body = Vec::new();
        file.rewind().and_then(|()| file.read_to_end(&mut body)).map_err(|_| failed())?;
        Ok(Json(json!({ "ok": true, "report": v.import_zip(&body)? })))
    })
    .await
}

// ---- Writing Style Profile (G-Style) ----

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StyleSelection {
    #[serde(default)]
    note_ids: Vec<String>,
}

async fn style_profile(State(app): App) -> Answer {
    app.work(|v| {
        let notes = v.for_assistants().load_notes();
        let profile = analyze_writing_style(&notes, None);
        Ok(Json(json!({ "ok": true, "profile": profile })))
    })
    .await
}

async fn style_profile_selected(State(app): App, Json(sel): Json<StyleSelection>) -> Answer {
    app.work(move |v| {
        let notes = v.for_assistants().load_notes();
        let ids = if sel.note_ids.is_empty() { None } else { Some(sel.note_ids.as_slice()) };
        let profile = analyze_writing_style(&notes, ids);
        Ok(Json(json!({ "ok": true, "profile": profile })))
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StyleAdaptReq {
    draft: String,
    #[serde(default)]
    note_ids: Vec<String>,
}

async fn style_adapt(State(app): App, Json(req): Json<StyleAdaptReq>) -> Answer {
    if req.draft.trim().is_empty() {
        return Err(Fault::new(StatusCode::UNPROCESSABLE_ENTITY, "Write or paste a draft to adapt."));
    }
    app.work(move |v| {
        let notes = v.for_assistants().load_notes();
        let ids = if req.note_ids.is_empty() { None } else { Some(req.note_ids.as_slice()) };
        let profile = analyze_writing_style(&notes, ids);
        let adapted = adapt_draft_locally(&req.draft, &profile);
        Ok(Json(json!({ "ok": true, "profile": profile, "result": adapted })))
    })
    .await
}
