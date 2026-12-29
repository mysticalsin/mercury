//! One guarded HTTP client for every provider: address checks, typed failures, bounded retries and
//! cancellation at every wait.

use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{RequestBuilder, Response, StatusCode};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::decode::{Decoder, Format};
use crate::types::EngineError;

const RETRIES: u32 = 2;
/// A longer wait is shown to the person instead of being sat out.
const LONGEST_WAIT: Duration = Duration::from_secs(20);
const UNKNOWN_WAIT: u64 = 60;
const LARGEST_LIST: usize = 16 * 1024 * 1024;
const LARGEST_ERROR: usize = 64 * 1024;

pub(crate) struct Http {
    pub provider: String,
    base: String,
    key: Option<String>,
    headers: HeaderMap,
    client: reqwest::Client,
}

/// A refused request with what an adapter needs to correct it.
#[derive(Debug)]
pub(crate) struct Failure {
    pub error: EngineError,
    pub status: u16,
    pub body: Value,
    wait: Option<Duration>,
    retry: bool,
}

impl From<EngineError> for Failure {
    fn from(error: EngineError) -> Self {
        let retry = matches!(error, EngineError::Unreachable { .. });
        Self { error, status: 0, body: Value::Null, wait: None, retry }
    }
}

impl From<Failure> for EngineError {
    fn from(failure: Failure) -> Self {
        failure.error
    }
}

/// True when the address names this computer, or a model that whoever runs this server named.
pub(crate) fn is_loopback(base: &str) -> bool {
    url::Url::parse(base).is_ok_and(|url| match url.host() {
        _ if guard::policy::named_inside(&url) => true,
        Some(url::Host::Domain(name)) => name == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    })
}

impl Http {
    /// `auth` is the header the key goes in, with the prefix the provider expects before it.
    pub fn new(
        provider: &str,
        base: &str,
        key: Option<String>,
        auth: (&'static str, &str),
    ) -> Result<Self, EngineError> {
        let local = is_loopback(base);
        let mut headers = HeaderMap::new();
        if let Some(key) = &key {
            let mut value = HeaderValue::from_str(&format!("{}{key}", auth.1))
                .map_err(|_| EngineError::Auth { provider: provider.into() })?;
            value.set_sensitive(true);
            headers.insert(HeaderName::from_static(auth.0), value);
        }
        let mut builder = guard::net::model_client_builder()
            .user_agent("desktop-app/1.0")
            .connect_timeout(Duration::from_secs(10))
            // A local model can take minutes to load and read a long prompt before its first word.
            .read_timeout(Duration::from_secs(if local { 1800 } else { 600 }));
        if local {
            builder = builder.no_proxy();
        }
        let client = builder.build().map_err(|error| EngineError::Provider {
            provider: provider.into(),
            message: error.to_string(),
            retryable: false,
        })?;
        Ok(Self { provider: provider.into(), base: base.trim_end_matches('/').into(), key, headers, client })
    }

    pub fn header(mut self, name: &'static str, value: &'static str) -> Self {
        self.headers.insert(HeaderName::from_static(name), HeaderValue::from_static(value));
        self
    }

    pub fn on_device(&self) -> bool {
        is_loopback(&self.base)
    }

    pub fn fail(&self, message: impl Into<String>, retryable: bool) -> EngineError {
        let mut message = message.into();
        if let Some(key) = self.key.as_ref().filter(|key| !key.is_empty()) {
            message = message.replace(key.as_str(), "[key]");
        }
        let message = message.trim().trim_end_matches('.').chars().take(500).collect();
        EngineError::Provider { provider: self.provider.clone(), message, retryable }
    }

    async fn url(&self, path: &str) -> Result<String, EngineError> {
        let url = format!("{}{path}", self.base);
        guard::net::validate_model_url(&self.base)
            .await
            .map_err(|reason| self.fail(reason, false))?;
        Ok(url)
    }

    pub async fn get(&self, path: &str) -> Result<Value, EngineError> {
        let request = self.client.get(self.url(path).await?).timeout(Duration::from_secs(15));
        Ok(self.json(request).await?)
    }

    /// A short lookup that answers with one JSON document.
    pub async fn ask(&self, path: &str, body: &Value) -> Result<Value, EngineError> {
        let request = self.client.post(self.url(path).await?).json(body).timeout(Duration::from_secs(15));
        Ok(self.json(request).await?)
    }

    #[allow(clippy::result_large_err)]
    async fn json(&self, request: RequestBuilder) -> Result<Value, Failure> {
        let mut response = self.send(request).await?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| self.unreachable())? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > LARGEST_LIST {
                return Err(self.fail("the reply is too large", false).into());
            }
        }
        serde_json::from_slice(&bytes)
            .map_err(|_| self.fail("the reply is not readable. Check the address", false).into())
    }

    fn unreachable(&self) -> EngineError {
        EngineError::Unreachable { provider: self.provider.clone() }
    }

    #[allow(clippy::result_large_err)]
    async fn send(&self, request: RequestBuilder) -> Result<Response, Failure> {
        let response = request.headers(self.headers.clone()).send().await.map_err(|error| {
            // The provider may still be working on a request it received, and would charge for both.
            let retry = error.is_connect() || !error.is_timeout();
            tracing::debug!(provider = %self.provider, "request failed: {}", error.without_url());
            Failure { retry, ..self.unreachable().into() }
        })?;
        if response.status().is_success() { Ok(response) } else { Err(self.refused(response).await) }
    }

    /// Opens a stream. Only a failed connection, a rate limit or a server failure is tried again,
    /// and only here, before the first byte of an answer.
    #[allow(clippy::result_large_err)]
    pub async fn stream(
        &self,
        path: &str,
        body: &Value,
        extra: &[(&'static str, &'static str)],
        format: Format,
        cancel: &CancellationToken,
    ) -> Result<Frames, Failure> {
        let mut attempt = 0;
        loop {
            let sent = async {
                let mut request = self.client.post(self.url(path).await?).json(body);
                for (name, value) in extra {
                    request = request.header(*name, *value);
                }
                self.send(request).await
            };
            let failure = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(EngineError::Cancelled.into()),
                sent = sent => match sent {
                    Ok(response) => return Ok(Frames::new(self, response, format, cancel)),
                    Err(failure) => failure,
                }
            };
            let wait = failure.wait.unwrap_or(Duration::from_millis(500 << attempt));
            if !failure.retry || attempt == RETRIES || wait > LONGEST_WAIT {
                return Err(failure);
            }
            attempt += 1;
            tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(EngineError::Cancelled.into()),
                _ = tokio::time::sleep(wait) => {}
            }
        }
    }

    async fn refused(&self, mut response: Response) -> Failure {
        let status = response.status();
        let headers = response.headers().clone();
        let mut bytes = Vec::new();
        while bytes.len() < LARGEST_ERROR && let Ok(Some(chunk)) = response.chunk().await {
            bytes.extend_from_slice(&chunk);
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let body = serde_json::from_str(&text).unwrap_or(Value::String(text));
        let mut failure = self.explain(status.as_u16(), &body);
        failure.wait = retry_after(&headers).or(failure.wait);
        if let (EngineError::RateLimited { seconds, .. }, Some(wait)) = (&mut failure.error, failure.wait) {
            *seconds = wait.as_secs().max(1);
        }
        if headers.get("x-should-retry").is_some_and(|value| value == "false") {
            failure.retry = false;
        }
        failure.body = body;
        failure
    }

    /// Reads a provider's error body, whether it came as a status or in the middle of a stream.
    pub fn explain(&self, status: u16, body: &Value) -> Failure {
        let body = body.get(0).unwrap_or(body);
        let text = body.as_str().filter(|text| text.len() < 300 && !text.contains('<')).unwrap_or_default();
        let inner = body.get("error").filter(|error| error.is_object()).unwrap_or(body);
        let message = ["message", "error", "detail"]
            .iter()
            .find_map(|field| inner[*field].as_str())
            .unwrap_or(text);
        let codes: Vec<&str> = [&inner["code"], &inner["type"], &inner["status"], &body["code"]]
            .into_iter()
            .chain(inner["details"].as_array().into_iter().flatten().map(|detail| &detail["reason"]))
            .filter_map(Value::as_str)
            .collect();
        let has = |wanted: &[&str]| codes.iter().any(|code| wanted.contains(code));
        let lower = message.to_lowercase();

        let bad_key = status == 401
            || has(&["authentication", "authentication_error", "invalid_api_key", "API_KEY_INVALID"])
            || (matches!(status, 400 | 403)
                && lower.contains("api key")
                && ["invalid", "incorrect", "not valid", "expired"].iter().any(|word| lower.contains(word)));
        // These read as rate limits by status but no wait will fix them.
        let unpaid = has(&[
            "insufficient_quota",
            "credit_balance_exhausted",
            "quota_exceeded",
            "payment_required",
            "billing_error",
            "organization_usage_limit_exceeded",
        ]) || codes.iter().any(|code| code.ends_with("spend_limit_exceeded"));
        let limited = status == 429
            || has(&["rate_limit_error", "rate_limit_exceeded", "rate_limit", "too_many_requests"]);
        let missing = has(&["model_not_found", "not_found_error"])
            || (status == 404 && lower.contains("model"));

        let provider = self.provider.clone();
        let (error, retry) = if bad_key {
            (EngineError::Auth { provider }, false)
        } else if unpaid {
            (self.fail(message, false), false)
        } else if limited {
            (EngineError::RateLimited { provider, seconds: UNKNOWN_WAIT }, true)
        } else if missing {
            (EngineError::UnknownModel { provider, model: String::new() }, false)
        } else {
            let retry = status >= 500
                || has(&["overloaded_error", "server_error", "server_is_overloaded", "api_error", "gateway_timeout"]);
            let message = match (message, status) {
                ("", 404) => "nothing answers at this address".into(),
                ("", 0) => "the answer stopped with an error".into(),
                ("", _) => StatusCode::from_u16(status).map(|code| code.to_string()).unwrap_or_default(),
                (message, _) => message.to_owned(),
            };
            (self.fail(message, retry), retry)
        };
        let wait = inner["details"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|detail| detail["retryDelay"].as_str()?.strip_suffix('s')?.parse().ok())
            .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok());
        Failure { error, status, body: Value::Null, wait, retry }
    }
}

impl Failure {
    /// Providers name the missing model in prose. The request knows it exactly.
    pub fn about(mut self, wanted: &str) -> Self {
        if let EngineError::UnknownModel { model, .. } = &mut self.error {
            *model = wanted.into();
        }
        self
    }
}

fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    let number = |name| headers.get(name)?.to_str().ok()?.trim().parse::<f64>().ok();
    let seconds = number("retry-after-ms").map(|ms| ms / 1000.0).or_else(|| number("retry-after"))?;
    Duration::try_from_secs_f64(seconds).ok()
}

/// The JSON events of one running answer.
pub(crate) struct Frames {
    provider: String,
    response: Response,
    decoder: Decoder,
    cancel: CancellationToken,
    closed: bool,
}

impl Frames {
    fn new(http: &Http, response: Response, format: Format, cancel: &CancellationToken) -> Self {
        Self {
            provider: http.provider.clone(),
            response,
            decoder: Decoder::new(format),
            cancel: cancel.clone(),
            closed: false,
        }
    }

    fn broken(&self, message: &str) -> EngineError {
        EngineError::Provider { provider: self.provider.clone(), message: message.into(), retryable: true }
    }

    /// The error for a stream that closed before its closing event.
    pub fn cut_short(&self) -> EngineError {
        self.broken("the connection closed before the answer was complete")
    }

    /// `None` when the provider closed the stream.
    pub async fn next(&mut self) -> Result<Option<Value>, EngineError> {
        loop {
            if self.cancel.is_cancelled() {
                return Err(EngineError::Cancelled);
            }
            let payload = match self.decoder.next() {
                Some(payload) => payload,
                None if self.closed => match self.decoder.finish() {
                    Some(payload) => payload,
                    None => return Ok(None),
                },
                None => {
                    if self.decoder.overflowed() {
                        return Err(self.broken("the answer has an event that is too large"));
                    }
                    let chunk = tokio::select! {
                        biased;
                        _ = self.cancel.cancelled() => return Err(EngineError::Cancelled),
                        chunk = self.response.chunk() => chunk,
                    };
                    match chunk {
                        Ok(Some(bytes)) => self.decoder.push(&bytes),
                        Ok(None) => self.closed = true,
                        Err(_) => return Err(self.cut_short()),
                    }
                    continue;
                }
            };
            if payload == "[DONE]" {
                return Ok(None);
            }
            return serde_json::from_str(&payload)
                .map(Some)
                .map_err(|_| self.broken("part of the answer is not readable"));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    /// Answers every request with `head` and then `body` over and over. Counts the requests.
    async fn endless(head: &'static str, body: &'static [u8]) -> (Http, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let _ = socket.read(&mut [0; 4096]).await;
                    let _ = socket.write_all(head.as_bytes()).await;
                    while !body.is_empty() && socket.write_all(body).await.is_ok() {}
                    tokio::time::sleep(Duration::from_secs(60)).await;
                });
            }
        });
        let mut http = Http::new("Test", &base, None, ("authorization", "Bearer ")).unwrap();
        http.client = guard::net::client_builder().no_proxy().read_timeout(Duration::from_millis(300)).build().unwrap();
        (http, asked)
    }

    /// The provider may be working on it, and would charge for the second one too.
    #[tokio::test]
    async fn a_question_that_got_no_answer_in_time_is_not_asked_again() {
        let (http, asked) = endless("", b"").await;
        let sent = http.stream("/x", &Value::Null, &[], Format::Lines, &CancellationToken::new()).await;
        assert!(matches!(sent.err().unwrap().error, EngineError::Unreachable { .. }));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn an_error_page_without_end_is_not_read_to_the_end() {
        let (http, _) = endless("HTTP/1.1 400 Bad Request\r\nconnection: close\r\n\r\n", &[b'x'; 8192]).await;
        let cancel = CancellationToken::new();
        let sent = http.stream("/x", &Value::Null, &[], Format::Lines, &cancel);
        let failure = tokio::time::timeout(Duration::from_secs(5), sent).await.expect("ends").err().unwrap();
        assert_eq!((failure.status, failure.error.to_string().as_str()), (400, "Test returned an error: 400 Bad Request."));
    }
}
