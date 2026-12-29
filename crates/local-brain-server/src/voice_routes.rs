//! Speech over HTTP: models, clips, live dictation and meeting recordings.

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, FromRef, Path, Query, Request, State};
use axum::http::{StatusCode, Uri};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use voice::{Details, Error, Format, Options, Shape, Silenced, Speaker, Voice, audio, words::Words};

use crate::AppState;

/// About 17 minutes of 16 kHz float audio.
const CLIP: usize = 64 << 20;
const FRAMES: usize = 4 << 20;

/// Outside the vault, because models and recordings do not belong in an export or a synced folder.
pub fn folder() -> PathBuf {
    workspace_core::state::base_dir().join("voice")
}

impl FromRef<AppState> for Arc<Voice> {
    fn from_ref(state: &AppState) -> Self {
        state.voice.clone()
    }
}

/// Usable under any state that holds a [`Voice`].
pub fn routes<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<Voice>: FromRef<S>,
{
    Router::new()
        .route("/api/voice/models", get(models))
        .route("/api/voice/models/{id}", delete(delete_model))
        .route("/api/voice/models/{id}/download", post(download).delete(cancel_download))
        .route("/api/voice/transcribe", post(transcribe).layer(DefaultBodyLimit::max(CLIP)))
        .route("/api/voice/dictation", post(dictate))
        .route("/api/voice/dictation/{id}", get(dictation).delete(cancel_dictation))
        .route("/api/voice/dictation/{id}/audio", post(hear).layer(DefaultBodyLimit::max(FRAMES)))
        .route("/api/voice/dictation/{id}/stop", post(finish_dictation))
        .route("/api/voice/meetings", get(meetings).post(start_meeting))
        .route("/api/voice/meetings/{id}", get(meeting).delete(delete_meeting))
        .route("/api/voice/meetings/{id}/transcript", get(transcript))
        .route("/api/voice/meetings/{id}/audio", post(append).delete(delete_audio).layer(DefaultBodyLimit::max(FRAMES)))
        .route("/api/voice/meetings/{id}/pause", post(pause))
        .route("/api/voice/meetings/{id}/resume", post(resume))
        .route("/api/voice/meetings/{id}/stop", post(stop))
        .route("/api/voice/meetings/{id}/recover", post(recover))
        .route("/api/voice/meetings/{id}/details", post(describe))
        .route("/api/voice/meetings/{id}/gap", post(gap))
        .route("/api/voice/words", get(words).put(set_words))
        .route("/api/voice/recorder", get(recorder))
        .route("/api/voice/recorder/{action}", post(record))
        .route_layer(from_fn(only_from_the_app))
}

/// A page elsewhere cannot send this header without asking first, so it can never start a download or a recording.
pub(crate) async fn only_from_the_app(request: Request, next: Next) -> Response {
    let known = request.headers().get("x-mercury").is_some_and(|value| value == "local");
    if known || request.method().is_safe() {
        return next.run(request).await;
    }
    Refusal(StatusCode::FORBIDDEN, "Open the app to make changes.".into()).into_response()
}

struct Refusal(StatusCode, String);

impl From<Error> for Refusal {
    fn from(error: Error) -> Self {
        Self(StatusCode::from_u16(error.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), error.to_string())
    }
}

impl From<BytesRejection> for Refusal {
    fn from(error: BytesRejection) -> Self {
        let large = error.status() == StatusCode::PAYLOAD_TOO_LARGE;
        let detail = if large { "This sound is too long to send at once.".into() } else { error.body_text() };
        Self(error.status(), detail)
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "detail": self.1 }))).into_response()
    }
}

type Answer = Result<Json<Value>, Refusal>;
type Speech = State<Arc<Voice>>;
type Body = Result<Bytes, BytesRejection>;

fn answer(value: impl serde::Serialize) -> Answer {
    serde_json::to_value(value).map(Json).map_err(|e| Error::Failed(e.to_string()).into())
}

fn query<T: DeserializeOwned>(uri: &Uri) -> Result<T, Refusal> {
    Query::try_from_uri(uri).map(|q| q.0).map_err(|e| Error::Invalid(format!("Check the request: {}.", e.body_text())).into())
}

fn body<T: DeserializeOwned + Default>(bytes: Body) -> Result<T, Refusal> {
    let bytes = bytes?;
    if bytes.is_empty() {
        return Ok(T::default());
    }
    serde_json::from_slice(&bytes).map_err(|e| Error::Invalid(format!("Check the request: {e}.")).into())
}

/// File work stays off the threads that answer requests.
async fn blocking<T: serde::Serialize + Send + 'static>(
    work: impl FnOnce() -> voice::Result<T> + Send + 'static,
) -> Answer {
    answer(tokio::task::spawn_blocking(work).await.map_err(|e| Error::Failed(e.to_string()))??)
}

/// How the bytes of a request are to be read. Without a rate they are a WAV file.
#[derive(Deserialize)]
struct Pcm {
    rate: Option<u32>,
    #[serde(default = "one")]
    channels: u16,
    #[serde(default = "sixteen")]
    format: Format,
    /// Where this audio starts, in milliseconds of sound without pauses. Makes a repeated request harmless.
    at: Option<u64>,
}

fn one() -> u16 {
    1
}

fn sixteen() -> Format {
    Format::S16
}

impl Pcm {
    fn shape(&self) -> voice::Result<Shape> {
        let rate = self.rate.ok_or_else(|| Error::Invalid("Say which sample rate the audio has.".into()))?;
        Ok(Shape { rate, channels: self.channels, format: self.format })
    }
}

async fn models(State(voice): Speech) -> Answer {
    blocking(move || Ok(json!({ "models": voice.models.list() }))).await
}

async fn download(State(voice): Speech, Path(id): Path<String>) -> Answer {
    answer(voice.models.download(&id)?)
}

async fn cancel_download(State(voice): Speech, Path(id): Path<String>) -> Answer {
    answer(voice.models.cancel(&id).await?)
}

async fn delete_model(State(voice): Speech, Path(id): Path<String>) -> Answer {
    answer(voice.models.delete(&id).await?)
}

#[derive(Deserialize)]
struct Listen {
    model: Option<String>,
    #[serde(default = "auto")]
    language: String,
}

impl Default for Listen {
    fn default() -> Self {
        Self { model: None, language: auto() }
    }
}

fn auto() -> String {
    "auto".into()
}

async fn transcribe(State(voice): Speech, uri: Uri, bytes: Body) -> Answer {
    let (listen, pcm, bytes): (Listen, Pcm, Bytes) = (query(&uri)?, query(&uri)?, bytes?);
    let speech = tokio::task::spawn_blocking(move || match pcm.rate {
        Some(_) => audio::speech(pcm.shape()?, &bytes),
        None => audio::wav(&bytes).and_then(|(shape, data)| audio::speech(shape, data)),
    });
    let speech = speech.await.map_err(|e| Error::Failed(e.to_string()))??;
    let spans = voice.transcribe(listen.model.as_deref(), &listen.language, speech).await?;
    answer(json!({ "text": voice::engine::join(&spans), "spans": spans }))
}

async fn dictate(State(voice): Speech, bytes: Body) -> Answer {
    let listen: Listen = body(bytes)?;
    answer(voice.dictate(listen.model.as_deref(), &listen.language)?.heard())
}

async fn dictation(State(voice): Speech, Path(id): Path<String>) -> Answer {
    answer(voice.dictation(&id)?.heard())
}

async fn hear(State(voice): Speech, Path(id): Path<String>, uri: Uri, bytes: Body) -> Answer {
    let (pcm, bytes): (Pcm, Bytes) = (query(&uri)?, bytes?);
    let shape = pcm.shape()?;
    blocking(move || voice.dictation(&id)?.push(shape, &bytes, pcm.at)).await
}

async fn finish_dictation(State(voice): Speech, Path(id): Path<String>) -> Answer {
    answer(voice.dictation(&id)?.finish().await?)
}

async fn cancel_dictation(State(voice): Speech, Path(id): Path<String>) -> Answer {
    let dictation = voice.dictation(&id)?;
    dictation.cancel();
    answer(dictation.heard())
}

async fn meetings(State(voice): Speech) -> Answer {
    blocking(move || Ok(json!({ "meetings": voice.meetings.list() }))).await
}

/// The recording Mercury makes itself, which no window has to stay open for.
async fn recorder(State(voice): Speech) -> Answer {
    blocking(move || Ok(voice.recorder.status())).await
}

async fn record(State(voice): Speech, Path(action): Path<String>, bytes: Body) -> Answer {
    let options: Options = if action == "start" { body(bytes)? } else { Options::default() };
    blocking(move || match action.as_str() {
        "start" => voice.recorder.start(options),
        "pause" => voice.recorder.pause(),
        "resume" => voice.recorder.resume(),
        "stop" => voice.recorder.stop(),
        _ => Err(Error::Missing("There is nothing like that to do with a recording.".into())),
    })
    .await
}

async fn start_meeting(State(voice): Speech, bytes: Body) -> Answer {
    let options: Options = body(bytes)?;
    blocking(move || voice.meetings.start(options)).await
}

#[derive(Deserialize)]
struct After {
    /// Lines the caller already has.
    #[serde(default)]
    after: usize,
}

async fn meeting(State(voice): Speech, Path(id): Path<String>, uri: Uri) -> Answer {
    let after = query::<After>(&uri)?.after;
    blocking(move || {
        let (meeting, lines) = voice.meetings.get(&id)?;
        Ok(json!({ "meeting": meeting, "lines": lines.get(after..).unwrap_or_default() }))
    })
    .await
}

async fn transcript(State(voice): Speech, Path(id): Path<String>) -> Answer {
    blocking(move || Ok(json!({ "text": voice::transcript(&voice.meetings.get(&id)?.1) }))).await
}

#[derive(Deserialize)]
struct Source {
    speaker: Speaker,
}

async fn append(State(voice): Speech, Path(id): Path<String>, uri: Uri, bytes: Body) -> Answer {
    let (source, pcm, bytes): (Source, Pcm, Bytes) = (query(&uri)?, query(&uri)?, bytes?);
    let shape = pcm.shape()?;
    blocking(move || voice.meetings.append(&id, source.speaker, shape, &bytes, pcm.at)).await
}

async fn delete_audio(State(voice): Speech, Path(id): Path<String>) -> Answer {
    blocking(move || voice.meetings.delete_audio(&id)).await
}

async fn delete_meeting(State(voice): Speech, Path(id): Path<String>) -> Answer {
    blocking(move || voice.meetings.delete(&id).map(|()| json!({ "ok": true }))).await
}

async fn pause(State(voice): Speech, Path(id): Path<String>) -> Answer {
    blocking(move || voice.meetings.pause(&id)).await
}

async fn resume(State(voice): Speech, Path(id): Path<String>) -> Answer {
    blocking(move || voice.meetings.resume(&id)).await
}

async fn stop(State(voice): Speech, Path(id): Path<String>) -> Answer {
    blocking(move || voice.meetings.stop(&id)).await
}

async fn recover(State(voice): Speech, Path(id): Path<String>) -> Answer {
    blocking(move || voice.meetings.recover(&id)).await
}

async fn describe(State(voice): Speech, Path(id): Path<String>, bytes: Body) -> Answer {
    let details: Details = body(bytes)?;
    blocking(move || voice.meetings.describe(&id, details)).await
}

#[derive(Deserialize, Default)]
struct Without {
    seconds: u64,
}

/// The window had no microphone for this long.
async fn gap(State(voice): Speech, Path(id): Path<String>, bytes: Body) -> Answer {
    let without: Without = body(bytes)?;
    blocking(move || voice.meetings.gap(&id, without.seconds, Silenced::Microphone)).await
}

async fn words(State(voice): Speech) -> Answer {
    blocking(move || Ok(voice.words.get())).await
}

async fn set_words(State(voice): Speech, bytes: Body) -> Answer {
    let words: Words = body(bytes)?;
    blocking(move || voice.words.set(words)).await
}
