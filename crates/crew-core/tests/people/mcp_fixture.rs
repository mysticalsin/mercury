//! A disposable loopback MCP service with a synthetic directory. No external calls.

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Shared {
    /// `params` of every `tools/call`.
    pub calls: Mutex<Vec<Value>>,
    pub envelopes: Mutex<Vec<Value>>,
    pub headers: Mutex<Vec<HeaderMap>>,
    /// HTTP status of every reply while not zero.
    pub failure: AtomicU16,
    pub tool_error: AtomicBool,
    /// `session`, `stream`, `gzip`, `large` or `wrong-id`.
    pub twist: Mutex<&'static str>,
    /// A method whose reply waits for `release`.
    pub hold: Mutex<&'static str>,
    pub working: AtomicBool,
    pub release: AtomicBool,
    pub tools: Mutex<Value>,
}

pub struct Service {
    pub url: String,
    pub shared: Arc<Shared>,
}

impl std::ops::Deref for Service {
    type Target = Shared;
    fn deref(&self) -> &Shared {
        &self.shared
    }
}

impl Service {
    pub fn calls(&self) -> Vec<Value> {
        self.calls.lock().unwrap().clone()
    }

    pub fn wait_until_held(&self) {
        for _ in 0..600 {
            if self.working.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the request never arrived");
    }
}

pub fn examples() -> Value {
    json!([
        {"name": "directory", "description": "Find matching topics in a local index.",
         "annotations": {"readOnlyHint": true, "openWorldHint": false},
         "inputSchema": {"type": "object", "properties": {
             "topic": {"type": "string", "minLength": 1, "description": "What to look for"},
             "count": {"type": "integer", "minimum": 1, "maximum": 5},
             "format": {"type": "string", "enum": ["Short", "Full"]},
             "archived": {"type": "boolean"}}, "required": ["topic"]}},
        {"name": "change", "description": "Update an index entry.", "inputSchema": {"type": "object"}},
        {"name": "online", "annotations": {"readOnlyHint": true}, "inputSchema": {"type": "object"}},
    ])
}

async fn post(State(service): State<Arc<Shared>>, headers: HeaderMap, body: Bytes) -> Response {
    let body: Value = serde_json::from_slice(&body).unwrap();
    service.envelopes.lock().unwrap().push(body.clone());
    service.headers.lock().unwrap().push(headers);
    let failure = service.failure.load(Ordering::SeqCst);
    if failure != 0 {
        return StatusCode::from_u16(failure).unwrap().into_response();
    }
    let method = body["method"].as_str().unwrap();
    let result = match method {
        "initialize" => json!({"capabilities": {"tools": {}}, "protocolVersion": "2025-06-18"}),
        "notifications/initialized" => return StatusCode::ACCEPTED.into_response(),
        "tools/list" => json!({"tools": service.tools.lock().unwrap().clone()}),
        "tools/call" => {
            service.calls.lock().unwrap().push(body["params"].clone());
            let topic = body["params"]["arguments"]["topic"].as_str().unwrap_or("");
            json!({"content": [{"type": "text", "text": format!("Directory result for {topic}")}],
                "isError": service.tool_error.load(Ordering::SeqCst)})
        }
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    if method == *service.hold.lock().unwrap() {
        service.working.store(true, Ordering::SeqCst);
        for _ in 0..1400 {
            if service.release.load(Ordering::SeqCst) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    let twist = *service.twist.lock().unwrap();
    let id = if twist == "wrong-id" { json!(99) } else { body["id"].clone() };
    let mut reply = json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string();
    if twist == "large" {
        reply.push_str(&" ".repeat(520_000));
    }
    let kind = if twist == "stream" { "text/event-stream" } else { "application/json" };
    let mut response = ([(header::CONTENT_TYPE, kind)], reply).into_response();
    match twist {
        "session" => response.headers_mut().insert("mcp-session-id", "one".parse().unwrap()),
        "gzip" => response.headers_mut().insert(header::CONTENT_ENCODING, "gzip".parse().unwrap()),
        _ => None,
    };
    response
}

/// Serves on its own thread, so plain tests can drive the worker.
pub fn service() -> Service {
    let shared = Arc::new(Shared { tools: Mutex::new(examples()), ..Shared::default() });
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://127.0.0.1:{}/mcp", listener.local_addr().unwrap().port());
    listener.set_nonblocking(true).unwrap();
    let app = Router::new().route("/mcp", axum::routing::post(post)).with_state(shared.clone());
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            axum::serve(listener, app).await.unwrap();
        });
    });
    Service { url, shared }
}
