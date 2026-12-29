//! Streamable HTTP.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures::StreamExt;
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Method, Response};
use serde_json::{Value, json};
use url::Url;

use super::{Era, LEGACY, MODERN, Outcome, message, note, outcome, reply_to};
use crate::error::{Error, Result};
use crate::http::{Body, Http, answer, failure, is_loopback, read, text};

const SESSION: HeaderName = HeaderName::from_static("mcp-session-id");
const VERSION: HeaderName = HeaderName::from_static("mcp-protocol-version");
const LAST_EVENT: HeaderName = HeaderName::from_static("last-event-id");
/// How often a dropped answer is picked up again.
const RESUMES: usize = 5;

pub struct Remote {
    http: Arc<Http>,
    url: Url,
    local: bool,
    auth: RwLock<HeaderMap>,
    next: AtomicU64,
}

#[derive(Default)]
struct Event {
    id: Option<String>,
    data: String,
    retry: Option<u64>,
}

/// Where a broken stream continues.
#[derive(Default)]
struct Bookmark {
    id: Option<String>,
    wait: Option<u64>,
    size: usize,
}

impl Remote {
    pub fn new(http: Arc<Http>, url: Url) -> Self {
        Self {
            local: is_loopback(&url),
            http,
            url,
            auth: RwLock::default(),
            next: AtomicU64::new(1),
        }
    }

    pub fn host(&self) -> &str {
        self.url.host_str().unwrap_or("The server")
    }

    pub fn authorize(&self, headers: HeaderMap) {
        *self.auth.write().expect("auth") = headers;
    }

    fn headers(&self, era: &Era) -> Result<HeaderMap> {
        let mut headers = HeaderMap::from_iter([(
            ACCEPT,
            HeaderValue::from_static("application/json, text/event-stream"),
        )]);
        match era {
            Era::Modern => {
                headers.insert(VERSION, HeaderValue::from_static(MODERN));
            }
            Era::Legacy { version, session } => {
                headers.insert(VERSION, encoded(version)?);
                if let Some(session) = session {
                    headers.insert(
                        SESSION,
                        HeaderValue::from_str(session).map_err(|_| {
                            Error::Refused(format!(
                                "{} sent a session id that can’t be used.",
                                self.host()
                            ))
                        })?,
                    );
                }
            }
        }
        headers.extend(self.auth.read().expect("auth").clone());
        Ok(headers)
    }

    pub async fn send(
        &self,
        era: &Era,
        method: &str,
        params: Value,
        extra: Vec<(HeaderName, String)>,
        time: Duration,
    ) -> Result<Outcome> {
        let mut headers = self.headers(era)?;
        if *era == Era::Modern {
            headers.insert(HeaderName::from_static("mcp-method"), encoded(method)?);
            let name = match method {
                "tools/call" => params["name"].as_str(),
                "resources/read" => params["uri"].as_str(),
                _ => None,
            };
            if let Some(name) = name {
                headers.insert(HeaderName::from_static("mcp-name"), encoded(name)?);
            }
            for (name, value) in extra {
                headers.insert(name, encoded(&value)?);
            }
        }
        Ok(self.post(era, headers, method, params, time).await?.0)
    }

    pub async fn initialize(
        &self,
        params: Value,
        time: Duration,
    ) -> Result<(Outcome, Option<String>)> {
        let mut headers = self.headers(&Era::Legacy {
            version: LEGACY[0].into(),
            session: None,
        })?;
        // The version header only exists once a version was agreed.
        headers.remove(VERSION);
        let start = Era::Legacy {
            version: LEGACY[0].into(),
            session: None,
        };
        self.post(&start, headers, "initialize", params, time).await
    }

    pub async fn notify(&self, era: &Era, method: &str, params: Value) -> Result<()> {
        self.tell(era, note(method, params)).await
    }

    async fn tell(&self, era: &Era, body: Value) -> Result<()> {
        let headers = self.headers(era)?;
        let reply = self
            .http
            .send(
                Method::POST,
                &self.url,
                headers,
                Body::Json(body),
                self.local,
                crate::http::SMALL,
            )
            .await?;
        if (200..300).contains(&reply.status) {
            Ok(())
        } else {
            Err(answer(self.host(), &reply))
        }
    }

    async fn post(
        &self,
        era: &Era,
        headers: HeaderMap,
        method: &str,
        params: Value,
        time: Duration,
    ) -> Result<(Outcome, Option<String>)> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let work = self.exchange(era, headers, id, message(id, method, params), time);
        match tokio::time::timeout(time, work)
            .await
            .unwrap_or_else(|_| Err(Error::Timeout(self.host().into())))
        {
            // In the older protocol a closed connection does not stop the work.
            Err(Error::Timeout(host))
                if matches!(era, Era::Legacy { .. }) && method != "initialize" =>
            {
                let stop = json!({ "requestId": id, "reason": "timeout" });
                let _ = tokio::time::timeout(
                    Duration::from_secs(2),
                    self.notify(era, "notifications/cancelled", stop),
                )
                .await;
                Err(Error::Timeout(host))
            }
            other => other,
        }
    }

    async fn exchange(
        &self,
        era: &Era,
        headers: HeaderMap,
        id: u64,
        body: Value,
        time: Duration,
    ) -> Result<(Outcome, Option<String>)> {
        let response = self
            .http
            .open(
                Method::POST,
                &self.url,
                headers,
                Body::Json(body),
                self.local,
                time,
            )
            .await?;
        let status = response.status().as_u16();
        let session = Some(text(response.headers(), SESSION))
            .filter(|s| !s.is_empty())
            .map(String::from);
        let challenge = text(response.headers(), "www-authenticate").to_string();
        if status == 401 || (status == 403 && challenge.contains("insufficient_scope")) {
            return Err(Error::Unauthorized(challenge));
        }
        if response.status().is_success()
            && text(response.headers(), CONTENT_TYPE).starts_with("text/event-stream")
        {
            return Ok((self.follow(era, response, id, time).await?, session));
        }
        let headers = response.headers().clone();
        let body = read(response, self.http.work.size).await?;
        // The protocol asks for 404 when a session is unknown. Servers built on the official SDKs
        // up to 1.25 answer 400 and say it in words, in JSON or in plain text.
        let in_session = matches!(era, Era::Legacy { session, .. } if session.is_some());
        let forgot = status == 400
            && in_session
            && String::from_utf8_lossy(&body)
                .to_ascii_lowercase()
                .contains("session id");
        let status = if forgot { 404 } else { status };
        let found = serde_json::from_slice::<Value>(&body)
            .ok()
            .and_then(|v| mine(v, id, !(200..300).contains(&status)));
        if let Some(found) = found {
            return Ok((outcome(status, found), session));
        }
        if (200..300).contains(&status) {
            return Err(Error::Unread(format!(
                "{} did not answer like an MCP server. Check the address.",
                self.host()
            )));
        }
        let Error::Answer { code, message, .. } = answer(
            self.host(),
            &crate::http::Reply {
                status,
                headers,
                body,
            },
        ) else {
            return Err(Error::Unauthorized(challenge));
        };
        Ok((
            Outcome::Failed {
                http: status,
                code,
                message,
                data: Value::Null,
            },
            session,
        ))
    }

    /// Reads events until the answer to `id` arrives, picking the stream up again when it breaks.
    async fn follow(
        &self,
        era: &Era,
        mut response: Response,
        id: u64,
        time: Duration,
    ) -> Result<Outcome> {
        let mut mark = Bookmark::default();
        for _ in 0..=RESUMES {
            let broken = match self.listen(era, response, id, &mut mark).await {
                Ok(Some(found)) => return Ok(outcome(200, found)),
                Ok(None) => Error::Unreachable(self.host().into()),
                Err(error @ Error::Unreachable(_)) => error,
                Err(error) => return Err(error),
            };
            let (Era::Legacy { .. }, Some(last)) = (era, &mark.id) else {
                return Err(broken);
            };
            tokio::time::sleep(Duration::from_millis(mark.wait.unwrap_or(500).min(10_000))).await;
            let mut headers = self.headers(era)?;
            headers.insert(ACCEPT, HeaderValue::from_static("text/event-stream"));
            headers.insert(
                LAST_EVENT,
                HeaderValue::from_str(last).map_err(|_| broken.clone())?,
            );
            response = self
                .http
                .open(
                    Method::GET,
                    &self.url,
                    headers,
                    Body::Empty,
                    self.local,
                    time,
                )
                .await?;
            if !response.status().is_success() {
                return Err(broken);
            }
        }
        Err(Error::Unreachable(self.host().into()))
    }

    async fn listen(
        &self,
        era: &Era,
        response: Response,
        id: u64,
        mark: &mut Bookmark,
    ) -> Result<Option<Value>> {
        let host = self.host();
        let mut stream = response.bytes_stream();
        let mut pending = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| failure(host, &e))?;
            mark.size += chunk.len();
            if mark.size > self.http.work.size {
                return Err(Error::TooLarge(host.into()));
            }
            pending.extend_from_slice(&chunk);
            while let Some(event) = next_event(&mut pending) {
                mark.id = event.id.or(mark.id.take());
                mark.wait = event.retry.or(mark.wait);
                let Ok(value) = serde_json::from_str::<Value>(&event.data) else {
                    continue;
                };
                if value["method"].is_string() {
                    if matches!(era, Era::Legacy { .. })
                        && let Some(reply) = reply_to(&value)
                    {
                        self.tell(era, reply).await?;
                    }
                } else if let Some(found) = mine(value, id, false) {
                    return Ok(Some(found));
                }
            }
        }
        Ok(None)
    }

    pub async fn close(&self, era: Option<Era>) {
        if let Some(
            era @ Era::Legacy {
                session: Some(_), ..
            },
        ) = era
            && let Ok(headers) = self.headers(&era)
        {
            let _ = self
                .http
                .send(
                    Method::DELETE,
                    &self.url,
                    headers,
                    Body::Empty,
                    self.local,
                    crate::http::Limits::new(5, 64 * 1024),
                )
                .await;
        }
    }
}

/// The answer to our request. An HTTP error may answer without an id.
fn mine(value: Value, id: u64, loose: bool) -> Option<Value> {
    let found = match value {
        Value::Array(batch) => batch.into_iter().find(|v| v["id"] == id)?,
        one => one,
    };
    let ours = found["id"] == id
        || (loose
            && found["id"].is_null()
            && found["error"].is_object()
            && found["jsonrpc"] == "2.0");
    (ours && (found.get("result").is_some() || found["error"].is_object())).then_some(found)
}

/// Takes one complete event off the front of the buffer.
fn next_event(pending: &mut Vec<u8>) -> Option<Event> {
    let mut event = Event::default();
    let mut at = 0;
    loop {
        let end = at + pending[at..].iter().position(|b| *b == b'\n')?;
        let line = String::from_utf8_lossy(&pending[at..end])
            .trim_end_matches('\r')
            .to_string();
        at = end + 1;
        if line.is_empty() {
            pending.drain(..at);
            return Some(event);
        }
        let (field, value) = line.split_once(':').unwrap_or((&line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "id" => event.id = Some(value.into()),
            "retry" => event.retry = value.parse().ok(),
            "data" => {
                if !event.data.is_empty() {
                    event.data.push('\n');
                }
                event.data.push_str(value);
            }
            _ => {}
        }
    }
}

/// Header values outside plain ASCII travel as `=?base64?...?=`.
fn encoded(value: &str) -> Result<HeaderValue> {
    let plain = value.bytes().all(|b| (0x20..0x7f).contains(&b))
        && value.trim() == value
        && !(value.starts_with("=?base64?") && value.ends_with("?="));
    let text = if plain {
        value.to_string()
    } else {
        format!("=?base64?{}?=", STANDARD.encode(value))
    };
    HeaderValue::from_str(&text).map_err(|_| Error::Invalid("This value can’t be sent.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_survive_any_cut() {
        let text =
            b": hello\r\nid: 7\r\nretry: 20\r\ndata: {\"a\":\r\ndata: 1}\r\n\r\ndata: x\n\nda"
                .to_vec();
        let mut buffer = Vec::new();
        let mut events = Vec::new();
        for byte in text {
            buffer.push(byte);
            events.extend(next_event(&mut buffer));
        }
        assert_eq!(events.len(), 2);
        assert_eq!(
            (
                events[0].id.as_deref(),
                events[0].retry,
                events[0].data.as_str()
            ),
            (Some("7"), Some(20), "{\"a\":\n1}")
        );
        assert_eq!(events[1].data, "x");
        assert_eq!(buffer, b"da");
    }

    #[test]
    fn header_values_follow_the_specification() {
        for (value, sent) in [
            ("us-west1", "us-west1"),
            ("Hello, 世界", "=?base64?SGVsbG8sIOS4lueVjA==?="),
            (" padded ", "=?base64?IHBhZGRlZCA=?="),
            ("line1\nline2", "=?base64?bGluZTEKbGluZTI=?="),
            ("=?base64?literal?=", "=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?="),
        ] {
            assert_eq!(encoded(value).unwrap(), sent);
        }
    }
}
