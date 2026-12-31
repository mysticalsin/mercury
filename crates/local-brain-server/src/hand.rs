//! A request the person made in a window: the address they said yes to comes in with it, and what
//! was refused on the way goes out as 403 with plain words.

use axum::Json;
use axum::body::{Body, to_bytes};
use axum::extract::Request;
#[cfg(feature = "desk")]
use axum::extract::State;
use axum::http::{StatusCode, header};
#[cfg(feature = "desk")]
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use guard::policy::Refused;
#[cfg(feature = "desk")]
use guard::policy::Policy;
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};

#[cfg(feature = "desk")]
use crate::AppState;

/// The address the person allowed for this one request, percent encoded.
const ALLOW: &str = "x-mercury-allow";

pub(crate) async fn by_hand(request: Request, next: Next) -> Response {
    let allowed = request.headers().get(ALLOW).and_then(|value| value.to_str().ok());
    let allowed = allowed.map(|value| percent_decode_str(value).decode_utf8_lossy().into_owned());
    let (response, refused) = guard::policy::by_hand(allowed, next.run(request)).await;
    if refused.is_empty() || response.status().is_success() {
        return response;
    }
    // Routes word and number their failures differently. A refusal reads the same from all of them.
    let (mut parts, body) = response.into_parts();
    let bytes = to_bytes(body, 64 * 1024).await.unwrap_or_default();
    let said = String::from_utf8_lossy(&bytes);
    // The vault's routes also say it under `error`, the workspace's under `detail` alone.
    match refused.iter().find(|refused| said.contains(&refused.message)) {
        Some(refused) => worded(refused, said.contains("\"error\":")),
        None => {
            parts.headers.remove(header::CONTENT_LENGTH);
            Response::from_parts(parts, Body::from(bytes))
        }
    }
}

pub(crate) fn answer(refused: &Refused) -> Response {
    worded(refused, true)
}

fn worded(refused: &Refused, both: bool) -> Response {
    let mut body = json!({ "detail": refused.message });
    if both {
        body["error"] = Value::from(refused.message.as_str());
    }
    if let Some(ask) = &refused.ask {
        body["ask"] = Value::from(ask.as_str());
    }
    (StatusCode::FORBIDDEN, Json(body)).into_response()
}

/// Speech needs no vault and knows nothing of the organization, so both are asked here.
#[cfg(feature = "desk")]
pub(crate) async fn speech_rules(State(app): State<AppState>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    // Ending or pausing a recording is always possible.
    if request.method() == Method::POST && !path.ends_with("/stop") && !path.ends_with("/pause") {
        let vault = app.current_vault();
        let model = path
            .strip_prefix("/api/voice/models/")
            .and_then(|rest| rest.strip_suffix("/download"))
            // The route reads the id decoded, so the rules have to see it that way too.
            .map(|id| percent_decode_str(id).decode_utf8_lossy());
        let allowed = guard::policy::never_on_a_server("Dictation and recording").and_then(|()| match model {
            Some(id) => match app.voice.models.list().into_iter().find(|listed| listed.model.id == id) {
                // A model the app carries is used, not downloaded, so the download policy does not apply to it.
                Some(listed) if listed.bundled => Ok(()),
                Some(listed) => guard::policy::download(Some(vault.root()), &listed.url),
                None => Ok(()),
            },
            None => Policy::current(Some(vault.root())).dictation(),
        });
        if let Err(refused) = allowed {
            return answer(&refused);
        }
    }
    next.run(request).await
}
