//! What a route answers: JSON, or a reason a person can read.

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use orbs_runtime::OrbError;
use serde_json::{Map, Value, json};
use workspace_core::{ConnectorError, FormatError};

#[derive(Debug)]
pub struct Fault {
    pub status: StatusCode,
    pub message: String,
    more: Map<String, Value>,
}

pub type Answer = Result<Json<Value>, Fault>;
pub type Reply = Result<Response, Fault>;

impl Fault {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self { status, message: message.into(), more: Map::new() }
    }

    pub fn missing(what: &str) -> Self {
        Self::new(StatusCode::NOT_FOUND, format!("This {what} no longer exists."))
    }

    /// Something the interface needs to act on the reason.
    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.more.insert(key.into(), value.into());
        self
    }
}

/// What was asked for a setting, as its route takes it. A field it does not know is refused and said,
/// never dropped, so that nobody believes something was saved that was not.
pub fn settings<T: serde::de::DeserializeOwned>(asked: Value) -> Result<T, Fault> {
    serde_json::from_value(asked)
        .map_err(|e| Fault::new(StatusCode::UNPROCESSABLE_ENTITY, format!("Those settings could not be read: {e}")))
}

impl IntoResponse for Fault {
    fn into_response(self) -> Response {
        let mut body = self.more;
        body.insert("detail".into(), self.message.clone().into());
        body.insert("error".into(), self.message.into());
        (self.status, Json(Value::Object(body))).into_response()
    }
}

impl From<String> for Fault {
    fn from(message: String) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }
}

impl From<FormatError> for Fault {
    fn from(error: FormatError) -> Self {
        let status = match &error {
            FormatError::NotFound(_) => StatusCode::NOT_FOUND,
            FormatError::Conflict(_) => StatusCode::CONFLICT,
            FormatError::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
            FormatError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
            FormatError::Validation(_) | FormatError::UnsafePath(_) | FormatError::Yaml(_) => StatusCode::UNPROCESSABLE_ENTITY,
        };
        Self::new(status, error.to_string())
    }
}

impl From<OrbError> for Fault {
    fn from(error: OrbError) -> Self {
        let status = match error {
            OrbError::Format(error) => return error.into(),
            OrbError::NotFound(_) => StatusCode::NOT_FOUND,
            OrbError::Paused => StatusCode::CONFLICT,
            OrbError::RateLimited(_) => StatusCode::TOO_MANY_REQUESTS,
            OrbError::PromptInjection(_) | OrbError::Validation(_) => StatusCode::UNPROCESSABLE_ENTITY,
        };
        Self::new(status, error.to_string())
    }
}

impl From<ConnectorError> for Fault {
    fn from(error: ConnectorError) -> Self {
        let more = json!(error);
        let mut fault = Self::new(StatusCode::BAD_REQUEST, error.message);
        for key in ["kind", "settingsPath", "settingsUrl"] {
            fault = fault.with(key, more[key].clone());
        }
        fault
    }
}

/// A file for the person to keep, or to look at when `inline`.
pub fn file(name: &str, mime: &str, inline: bool, content: Vec<u8>) -> Response {
    let plain: String = name.chars().map(|c| if c.is_ascii_graphic() && !matches!(c, '"' | '\\') || c == ' ' { c } else { '_' }).collect();
    let coded: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
    let how = format!("{}; filename=\"{plain}\"; filename*=UTF-8''{coded}", if inline { "inline" } else { "attachment" });
    let mut response = content.into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_str(mime).unwrap_or(HeaderValue::from_static("application/octet-stream")));
    headers.insert(header::CONTENT_DISPOSITION, HeaderValue::from_str(&how).expect("only plain characters"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
