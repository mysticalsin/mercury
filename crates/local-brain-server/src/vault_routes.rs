//! Notes, tasks, meetings, folders, the trash and search over HTTP.

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::{
    CreateMeetingInput, FormatError, MeetingEdit, NoteEdit, SmartFolder, TaskEdit, TidyMove, adapt_draft_locally,
    analyze_writing_style, delete_smart_folder, load_smart_folders, parse_imported_transcript, save_smart_folder,
};

use crate::agent::hide_locked;
use crate::reply::{Answer, Fault, Reply, file};
use crate::{AppState, search_model};

/// Room for 10 MB in base64.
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
        .route("/api/notes/{id}/link-mention", post(link_mention))
        .route("/api/notes/{id}/pin", post(pin_note))
        .route("/api/notes/{id}/folder", post(move_note))
        .route("/api/notes/{id}/lock", post(lock_note))
        .route("/api/notes/{id}/unlock", post(unlock_note))
        .route("/api/notes/{id}/checklist/toggle", post(toggle_checkbox))
        .route("/api/notes/{id}/attachments", post(add_attachment).layer(DefaultBodyLimit::max(ATTACHMENT_BODY)))
        .route("/api/notes/{id}/attachments/{file}", get(open_attachment).post(open_locked_attachment).delete(delete_attachment))
        .route("/api/folders", get(folders).post(create_folder).patch(rename_folder).delete(delete_folder))
        .route("/api/vault/tidy", get(preview_tidy).post(apply_tidy))
        .route("/api/vault/tidy/undo", post(undo_tidy))
        .route("/api/smart-folders", get(smart_folders).post(put_smart_folder))
        .route("/api/smart-folders/{id}", delete(remove_smart_folder))
        .route("/api/tasks", post(save_task))
        .route("/api/tasks/{id}", patch(change_task).delete(delete_task))
        .route("/api/tasks/{id}/duplicate", post(duplicate_task))
        .route("/api/meetings", get(meetings).post(create_meeting))
        .route("/api/meetings/import-transcript", post(import_transcript_preview))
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
    limit: Option<usize>,
}

async fn search(State(app): App, Query(query): Query<Search>) -> Answer {
    let asked = query.q.clone();
    let found = app.work(move |v| Ok(v.search_all(&query.q, query.limit.unwrap_or(16).clamp(1, 50)))).await?;
    Ok(Json(json!({ "query": asked, "engine": found.engine, "elapsedMs": found.elapsed_ms, "results": found.results })))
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

// ---- Notes ----

async fn note(State(app): App, Path(id): Path<String>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "note": v.note(&id)? })))).await
}

async fn save_note(State(app): App, Json(mut edit): Json<NoteEdit>) -> Reply {
    edit.id = some(edit.id);
    let new = edit.id.is_none();
    let note = app.work(move |v| Ok(v.save_note(edit)?)).await?;
    if new {
        app.announce("note.created", &note.id);
    }
    created(new, json!({ "ok": true, "note": note }))
}

async fn delete_note(State(app): App, Path(id): Path<String>) -> Answer {
    let audit_id = id.clone();
    let res = app
        .work(move |v| if v.delete_note(&id)? { Ok(Json(json!({ "ok": true, "deleted": id }))) } else { Err(Fault::missing("note")) })
        .await?;
    app.audit("note.delete", "note", audit_id, "ALLOW", json!({}));
    Ok(res)
}

async fn duplicate_note(State(app): App, Path(id): Path<String>) -> Reply {
    created(true, json!({ "ok": true, "note": app.work(move |v| Ok(v.duplicate_note(&id)?)).await? }))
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
}

async fn lock_note(State(app): App, Path(id): Path<String>, Json(with): Json<Passphrase>) -> Answer {
    let audit_id = id.clone();
    let res = app
        .work(move |v| {
            let before = v.note(&id)?;
            let note = v.lock_note(&id, &with.passphrase)?;
            hide_locked(v.root(), &before).map_err(|why| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, format!("The note is locked, but {why}")))?;
            Ok(Json(json!({ "ok": true, "note": note })))
        })
        .await?;
    app.audit("note.lock", "note", audit_id, "ALLOW", json!({}));
    Ok(res)
}

fn refused(error: FormatError) -> Fault {
    match error {
        FormatError::Validation(why) => Fault::new(StatusCode::UNAUTHORIZED, why),
        other => other.into(),
    }
}

async fn unlock_note(State(app): App, Path(id): Path<String>, Json(with): Json<Passphrase>) -> Answer {
    let vault_key = app.current_vault().root().display().to_string();
    if let Err(retry_after) = app.unlock_lockout.check_allowed(&vault_key, &id) {
        app.audit("note.unlock", "note", id.clone(), "DENY", json!({ "reason": "lockout", "retryAfterSeconds": retry_after }));
        return Err(Fault::new(
            StatusCode::TOO_MANY_REQUESTS,
            format!("Too many failed unlock attempts for this note. Try again in {retry_after} seconds."),
        )
        .with("retryAfterSeconds", retry_after));
    }
    let note_id = id.clone();
    let persist = with.persist_unlocked;
    let result = app
        .work(move |v| v.unlock_note(&note_id, &with.passphrase, with.persist_unlocked).map_err(refused))
        .await;
    match result {
        Ok(note) => {
            app.unlock_lockout.record_success(&vault_key, &id);
            app.audit("note.unlock", "note", id, "ALLOW", json!({ "persistUnlocked": persist }));
            Ok(Json(json!({ "ok": true, "note": note })))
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
    let (note, attachment) = app.work(move |v| Ok(v.add_note_attachment(&id, &new.filename, &mime, &content)?)).await?;
    created(true, json!({ "ok": true, "note": note, "attachment": attachment }))
}

async fn attachment(app: AppState, id: String, name: String, passphrase: Option<String>) -> Reply {
    let locked = passphrase.is_some();
    let vault_key = app.current_vault().root().display().to_string();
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
    app.work(move |v| Ok(Json(json!({ "ok": true, "folders": v.rename_folder(&folder.from, &folder.to)? })))).await
}

/// The notes inside move up. Nothing is deleted with the folder.
async fn delete_folder(State(app): App, Query(folder): Query<Folder>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "folders": v.delete_folder(&folder.name)? })))).await
}

async fn preview_tidy(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "ok": true, "plan": v.preview_tidy_folders() })))).await
}

async fn apply_tidy(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "ok": true, "report": v.apply_tidy_folders()? })))).await
}

#[derive(Deserialize)]
struct UndoTidy {
    moved: Vec<TidyMove>,
}

async fn undo_tidy(State(app): App, Json(body): Json<UndoTidy>) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "report": v.undo_tidy_folders(&body.moved)? })))).await
}

async fn smart_folders(State(app): App) -> Answer {
    app.work(|v| Ok(Json(json!({ "smartFolders": load_smart_folders(v.root()) })))).await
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
    app.work(|v| Ok(Json(json!({ "meetings": v.load_meetings() })))).await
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
        .work(move |v| {
            let meeting = v.meeting(&id)?;
            let source = format!("[[{}]]", meeting.title);
            let known = v.load_tasks();
            let new = meeting.action_items.iter().filter(|a| !a.done && !known.iter().any(|t| t.title == a.text && t.source.as_deref() == Some(&source)));
            let edits = new.map(|a| TaskEdit {
                title: Some(a.text.clone()),
                body: Some(format!("From the meeting {source} on {}.", meeting.date)),
                assignee: a.owner.clone(),
                due: a.due.clone(),
                source: Some(source.clone()),
                tags: Some(vec!["meeting-action".into()]),
                ..Default::default()
            });
            let made: Result<Vec<_>, FormatError> = edits.map(|e| v.save_task(e)).collect();
            Ok(made?)
        })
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
}

async fn save_view(State(app): App, Json(view): Json<View>) -> Reply {
    created(true, json!({ "ok": true, "view": app.work(move |v| Ok(v.save_view(&view.title, &view.prompt, &view.lens)?)).await? }))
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

async fn import_vault(State(app): App, body: axum::body::Bytes) -> Answer {
    app.work(move |v| Ok(Json(json!({ "ok": true, "report": v.import_zip(&body)? })))).await
}

// ---- Writing Style Profile (G-Style) & Transcript Import Preview (G-Listen) ----

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StyleSelection {
    #[serde(default)]
    note_ids: Vec<String>,
}

async fn style_profile(State(app): App) -> Answer {
    app.work(|v| {
        let notes = v.load_notes();
        let profile = analyze_writing_style(&notes, None);
        Ok(Json(json!({ "ok": true, "profile": profile })))
    })
    .await
}

async fn style_profile_selected(State(app): App, Json(sel): Json<StyleSelection>) -> Answer {
    app.work(move |v| {
        let notes = v.load_notes();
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
        let notes = v.load_notes();
        let ids = if req.note_ids.is_empty() { None } else { Some(req.note_ids.as_slice()) };
        let profile = analyze_writing_style(&notes, ids);
        let adapted = adapt_draft_locally(&req.draft, &profile);
        Ok(Json(json!({ "ok": true, "profile": profile, "result": adapted })))
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportTranscriptReq {
    filename: String,
    content: String,
}

async fn import_transcript_preview(Json(req): Json<ImportTranscriptReq>) -> Answer {
    if req.content.len() > 5 * 1024 * 1024 {
        return Err(Fault::new(StatusCode::PAYLOAD_TOO_LARGE, "Transcript files can be at most 5 MB."));
    }
    let preview = parse_imported_transcript(&req.filename, &req.content)?;
    Ok(Json(json!({ "ok": true, "preview": preview })))
}
