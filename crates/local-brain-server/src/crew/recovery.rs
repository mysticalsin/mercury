//! What Mercury serves instead of the workspace when its file is damaged: one page that says so and
//! waits for a yes. Nothing is opened or replaced until then.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::DateTime;
use crew_core::backup::{self, Saved};
use crew_core::{Error, Result, require};
use serde::Deserialize;
use serde_json::json;

use super::{Refusal, guard};

struct Damaged {
    db: PathBuf,
    port: u16,
    token: guard::Token,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    /// Without one, an empty workspace, which is only possible when no backup can be used.
    file: Option<String>,
}

/// `None` when the workspace at `db` can be opened as usual.
pub fn router(db: &Path, port: u16, token: &str) -> Result<Option<Router>> {
    if backup::trouble(db, &backup::workspace())?.is_none() {
        return Ok(None);
    }
    let state = Arc::new(Damaged { db: db.into(), port, token: guard::Token::new(token)? });
    let router = Router::new()
        .route("/api/recovery", post(recover))
        .route("/api/{*rest}", axum::routing::any(unavailable))
        .route("/recovery.js", get(|| async { ([(header::CONTENT_TYPE, "text/javascript")], SCRIPT) }))
        .fallback(page)
        .layer(from_fn_with_state(state.clone(), check))
        .with_state(state);
    Ok(Some(router))
}

async fn check(State(state): State<Arc<Damaged>>, request: Request, next: Next) -> Response {
    let entering = guard::enter(&state.token, state.port, &request);
    let headers = request.headers();
    let admitted = guard::own_page(headers).and_then(|()| {
        let known = entering.is_some() || guard::signed_in(&state.token, state.port, headers);
        require(known, 401, "Open Mercury from the app, or from the address it shows when it starts.")?;
        let marked = headers.get("x-mercury").is_some_and(|sent| sent == "local");
        require(matches!(*request.method(), Method::GET | Method::HEAD) || marked, 403, "Open the app to make changes.")?;
        Ok(())
    });
    let mut response = match (admitted, entering) {
        (Err(refusal), _) => refusal.into_response(),
        (Ok(()), Some(response)) => response,
        (Ok(()), None) => next.run(request).await,
    };
    guard::harden(&mut response);
    response
}

async fn unavailable() -> Refusal {
    Refusal(Error::new(503, "The workspace file needs attention first. Open the Mercury window."))
}

async fn recover(State(state): State<Arc<Damaged>>, body: Bytes) -> Response {
    let done = tokio::task::spawn_blocking(move || {
        let choice: Choice = serde_json::from_slice(&body).map_err(|_| Error::new(422, "Choose a backup."))?;
        backup::recover(&state.db, &backup::workspace(), choice.file.as_deref())
    })
    .await;
    match done.unwrap_or_else(|_| Err(Error::new(500, "Something went wrong. Try again."))) {
        Ok(()) => (StatusCode::OK, Json(json!({}))).into_response(),
        Err(error) => Refusal(error).into_response(),
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The script rewrites the time for where the person is.
fn when(copy: &Saved) -> String {
    let date = DateTime::from_timestamp_millis(copy.made).unwrap_or_default();
    format!("<time data-ms=\"{}\">{}</time>", copy.made, date.format("%-d %B %Y at %H:%M UTC"))
}

async fn page(State(state): State<Arc<Damaged>>) -> Response {
    let written = tokio::task::spawn_blocking(move || {
        let known = backup::workspace();
        let why = match backup::trouble(&state.db, &known) {
            Ok(Some(why)) => why,
            Ok(None) => return document("Your workspace is back", "<p>Quit Mercury and open it again.</p>"),
            Err(error) => return document("Mercury can’t open your workspace", &format!("<p>{}</p>", escape(&error.message))),
        };
        let (good, unread) = backup::last_good(&state.db, &known);
        let unread = unread.map(|why| {
            let next = "Your backups are left as they are. Close what may be using them, check that you may \
                        read them, and open Mercury again.";
            format!("<p role=\"alert\">{} {next}</p>", escape(&why.message))
        });
        let offer = match good {
            Some(copy) => format!(
                "<p>The last good backup is from {date}.</p><button id=\"ask\">Restore this backup</button>\
                 <div id=\"sure\" hidden><p>Restore the backup from {date}? Changes made after it are not in it. \
                 Older backups can still hold text agents read from a note that was locked later.</p>\
                 <button id=\"yes\" data-file=\"{}\">Yes, restore it</button> <button id=\"no\">Cancel</button></div>",
                escape(&copy.file),
                date = when(&copy),
            ),
            // A backup that can't be read may well be good, so nothing else is offered.
            None if unread.is_some() => String::new(),
            None => "<p>There is no backup that can be used.</p><button id=\"ask\">Start with an empty workspace</button>\
                <div id=\"sure\" hidden><p>Start with no agents and no chats? Your notes stay as they are.</p>\
                <button id=\"yes\">Yes, start empty</button> <button id=\"no\">Cancel</button></div>"
                .into(),
        };
        let offer = unread.unwrap_or_default() + &offer;
        let body = format!(
            "<p>{}</p><p>Nothing has been changed. If you go on, the damaged file is kept under another name.</p>\
             {offer}<p id=\"failed\" role=\"alert\"></p><p><small>{}</small></p>",
            escape(&why),
            escape(&state.db.display().to_string()),
        );
        document("Mercury can’t open your workspace", &body)
    })
    .await;
    Html(written.unwrap_or_default()).into_response()
}

fn document(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Mercury</title>\
         <style>body{{font:15px/1.5 system-ui;background:#101010;color:#eee;max-width:34rem;margin:12vh auto;padding:0 1.5rem}}\
         button{{font:inherit;padding:.5rem 1rem}}small{{color:#999;word-break:break-all}}</style>\
         <h1>{title}</h1>{body}<script src=\"/recovery.js\"></script></html>"
    )
}

const SCRIPT: &str = r#"const $=id=>document.getElementById(id)
for(const t of document.querySelectorAll('time'))t.textContent=new Date(+t.dataset.ms).toLocaleString()
const show=sure=>{$('sure').hidden=!sure;$('ask').hidden=sure}
if($('ask')){
$('ask').onclick=()=>show(true)
$('no').onclick=()=>show(false)
$('yes').onclick=async()=>{
  $('yes').disabled=true
  const sent=await fetch('/api/recovery',{method:'POST',headers:{'X-Mercury':'local','Content-Type':'application/json'},
    body:JSON.stringify({file:$('yes').dataset.file??null})}).catch(()=>null)
  if(sent?.ok)return location.reload()
  $('yes').disabled=false
  $('failed').textContent=(await sent?.json().catch(()=>null))?.detail||'That did not work. Try again.'
}}
"#;
