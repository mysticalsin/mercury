//! The two addresses of a server that are asked without a sign-in, so anybody at all may try them:
//! the one that starts a schedule and the one that shows a published page. Neither tells a stranger
//! whether something exists, and both are counted before anything is looked up.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::to_bytes;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use crew_core::public_links::{self, Delivery, MESSAGE};

use crate::door::{Inner, peer, refused};

const MINUTE: i64 = 60_000;
/// Requests a minute from one visitor, and from everybody together.
const FROM_ONE: u32 = 120;
const FROM_ALL: u32 = 1200;
/// How long a message may take to arrive.
const ARRIVES: Duration = Duration::from_secs(10);

/// The requests of one minute. A visitor is noted only for a request that was let through, so made up
/// addresses can't fill the memory: there are never more of them than requests a minute from everybody.
#[derive(Default)]
struct Minute {
    since: i64,
    all: u32,
    from: HashMap<String, u32>,
}

#[derive(Default)]
pub(crate) struct Counts(Mutex<Minute>);

impl Counts {
    fn take(&self, source: Option<String>, now: i64) -> bool {
        let mut minute = self.0.lock().expect("counts");
        if !(0..MINUTE).contains(&(now - minute.since)) {
            *minute = Minute { since: now, ..Minute::default() };
        }
        if minute.all >= FROM_ALL {
            return false;
        }
        // A visitor who is over their own share takes nothing from everybody's.
        if let Some(source) = source {
            let count = minute.from.entry(source).or_insert(0);
            if *count >= FROM_ONE {
                return false;
            }
            *count += 1;
        }
        minute.all += 1;
        true
    }
}

/// The content policy of an answer that is not the app's own.
#[derive(Clone)]
pub(crate) struct Policy(pub HeaderValue);

pub(crate) fn routes() -> Router<Arc<Inner>> {
    Router::new().route("/api/hooks/{id}", any(hook)).route("/p/{token}", any(page))
}

/// The same words for every reason there is nothing to say.
fn nothing() -> Response {
    refused(404, "Not Found")
}

fn counted(door: &Inner, request: &Request) -> bool {
    door.public.take(door.source(request.headers(), peer(request)), door.now())
}

fn too_often() -> Response {
    refused(429, "Too many requests. Try again later.")
}

fn header_of(request: &Request, name: &str) -> String {
    let value = request.headers().get(name).and_then(|value| value.to_str().ok());
    value.unwrap_or_default().to_string()
}

async fn hook(State(door): State<Arc<Inner>>, Path(id): Path<String>, request: Request) -> Response {
    if !counted(&door, &request) {
        return too_often();
    }
    if request.method() != Method::POST {
        return nothing();
    }
    let (time, signature) = (header_of(&request, "x-mercury-time"), header_of(&request, "x-mercury-signature"));
    let body = match tokio::time::timeout(ARRIVES, to_bytes(request.into_body(), MESSAGE)).await {
        Ok(Ok(body)) => body,
        Ok(Err(_)) => return refused(413, "Send a smaller message."),
        Err(_) => return refused(408, "The message did not arrive in time."),
    };
    let done = door.run(move |door| {
        public_links::deliver(door.store(), &id, &time, &signature, &body, door.now())
    });
    match done.await {
        Ok(Delivery::Started) => (StatusCode::ACCEPTED, axum::Json(serde_json::json!({}))).into_response(),
        Ok(Delivery::Refused) => nothing(),
        Ok(Delivery::Again) => refused(409, "This message was already taken."),
        Ok(Delivery::TooOften) => too_often(),
        Ok(Delivery::NotStarted) => refused(409, "The schedule did not start now."),
        Err(error) => {
            tracing::error!("a web address of a schedule: {error}");
            refused(500, "Something went wrong. Try again.")
        }
    }
}

async fn page(State(door): State<Arc<Inner>>, Path(token): Path<String>, request: Request) -> Response {
    if !counted(&door, &request) {
        return too_often();
    }
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return nothing();
    }
    let found = door.run(move |door| public_links::page(door.store(), &token, door.now()));
    let document = match found.await {
        Ok(Some(document)) => document,
        Ok(None) => return nothing(),
        Err(error) => {
            tracing::error!("a public page: {error}");
            return refused(500, "Something went wrong. Try again.");
        }
    };
    let policy = format!(
        "default-src 'none'; style-src {}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; sandbox",
        crew_core::documents::style_source()
    );
    let headers = [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::HeaderName::from_static("x-robots-tag"), "noindex, nofollow")];
    let mut response = (headers, document).into_response();
    if let Ok(policy) = HeaderValue::from_str(&policy) {
        response.extensions_mut().insert(Policy(policy));
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_up_addresses_cannot_fill_the_memory() {
        let counts = Counts::default();
        for number in 0..20_000 {
            counts.take(Some(format!("2001:db8::{number:x}")), 1);
        }
        assert!(counts.0.lock().unwrap().from.len() <= FROM_ALL as usize);
        // The next minute starts afresh.
        assert!(counts.take(Some("2001:db8::1".into()), 1 + MINUTE));
    }
}
