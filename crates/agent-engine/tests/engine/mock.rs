//! A loopback server that plays back prepared replies and records what it was sent.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Method, Response, Uri};
use serde_json::Value;

#[derive(Clone)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
    /// Bytes sent at once.
    pub size: usize,
    /// Keep the connection open after the body.
    pub hang: bool,
    /// Break the connection after the body.
    pub cut: bool,
}

pub fn ok(body: impl Into<Vec<u8>>) -> Reply {
    Reply { status: 200, headers: Vec::new(), body: body.into(), size: usize::MAX, hang: false, cut: false }
}

pub fn fail(status: u16, body: impl Into<Vec<u8>>) -> Reply {
    Reply { status, ..ok(body) }
}

impl Reply {
    pub fn header(mut self, name: &'static str, value: &str) -> Self {
        self.headers.push((name, value.into()));
        self
    }
    pub fn split(mut self, size: usize) -> Self {
        self.size = size;
        self
    }
    pub fn hang(mut self) -> Self {
        self.hang = true;
        self
    }
    pub fn cut(mut self) -> Self {
        self.cut = true;
        self
    }
}

#[derive(Clone, Debug)]
pub struct Seen {
    pub path: String,
    pub headers: HeaderMap,
    pub body: Value,
}

#[derive(Clone, Default)]
struct State {
    seen: Arc<Mutex<Vec<Seen>>>,
    replies: Arc<Mutex<HashMap<String, VecDeque<Reply>>>>,
    dropped: Arc<AtomicUsize>,
}

pub struct Mock {
    pub url: String,
    state: State,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Mock {
    fn drop(&mut self) {
        self.server.abort();
    }
}

struct Open(Arc<AtomicUsize>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

async fn serve(state: State, _: Method, uri: Uri, headers: HeaderMap, body: Bytes) -> Response<Body> {
    let path = uri.path_and_query().unwrap().to_string();
    let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
    state.seen.lock().unwrap().push(Seen { path: path.clone(), headers, body });
    let reply = {
        let mut replies = state.replies.lock().unwrap();
        match replies.get_mut(&path) {
            Some(queue) if queue.len() > 1 => queue.pop_front().unwrap(),
            Some(queue) => queue[0].clone(),
            None => fail(404, "nothing here"),
        }
    };
    let mut response = Response::builder().status(reply.status);
    for (name, value) in &reply.headers {
        response = response.header(*name, value);
    }
    let open = reply.hang.then(|| Open(state.dropped.clone()));
    let chunks: Vec<Bytes> = reply.body.chunks(reply.size.max(1)).map(Bytes::copy_from_slice).collect();
    let stream = futures::stream::unfold((chunks.into_iter(), open, reply), |(mut chunks, open, reply)| async {
        if let Some(chunk) = chunks.next() {
            tokio::task::yield_now().await;
            return Some((Ok(chunk), (chunks, open, reply)));
        }
        if reply.hang {
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
        if reply.cut {
            let reply = Reply { cut: false, ..reply };
            return Some((Err(std::io::Error::other("cut")), (chunks, open, reply)));
        }
        None
    });
    response.body(Body::from_stream(stream)).unwrap()
}

impl Mock {
    pub async fn start() -> Self {
        let state = State::default();
        let shared = state.clone();
        let app = axum::Router::new()
            .fallback(move |method, uri, headers, body| serve(shared.clone(), method, uri, headers, body));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { url, state, server }
    }

    /// Replies are used in order and the last one is repeated.
    pub fn on(&self, path: &str, replies: impl IntoIterator<Item = Reply>) -> &Self {
        self.state.replies.lock().unwrap().insert(path.into(), replies.into_iter().collect());
        self
    }

    pub fn seen(&self, path: &str) -> Vec<Seen> {
        self.state.seen.lock().unwrap().iter().filter(|seen| seen.path == path).cloned().collect()
    }

    pub fn all(&self) -> Vec<Seen> {
        self.state.seen.lock().unwrap().clone()
    }

    /// Waits until the client has let go of a hanging reply.
    pub async fn dropped(&self) -> bool {
        for _ in 0..100 {
            if self.state.dropped.load(Ordering::SeqCst) > 0 {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        false
    }
}
