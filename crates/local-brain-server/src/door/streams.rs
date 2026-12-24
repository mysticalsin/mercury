//! Every open stream belongs to one session and ends with it, also in the middle of an answer.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use axum::body::{Body, HttpBody};
use axum::response::Response;
use futures::StreamExt;
use futures::stream::unfold;
use tokio_util::sync::CancellationToken;

use super::Inner;

#[derive(Default)]
struct Watched {
    ended: CancellationToken,
    streams: usize,
}

#[derive(Default)]
pub(super) struct Streams {
    open: Arc<Mutex<HashMap<String, Watched>>>,
    /// The whole server is stopping.
    closing: CancellationToken,
}

fn lock(open: &Mutex<HashMap<String, Watched>>) -> MutexGuard<'_, HashMap<String, Watched>> {
    open.lock().unwrap_or_else(|held| held.into_inner())
}

/// One open stream of a session.
struct Watch {
    open: Arc<Mutex<HashMap<String, Watched>>>,
    session: String,
    ended: CancellationToken,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let mut open = lock(&self.open);
        if let Some(watched) = open.get_mut(&self.session) {
            watched.streams = watched.streams.saturating_sub(1);
            if watched.streams == 0 {
                open.remove(&self.session);
            }
        }
    }
}

impl Streams {
    pub(super) fn closed(&self) -> CancellationToken {
        self.closing.clone()
    }

    /// The sessions that have a stream open.
    pub(super) fn open(&self) -> Vec<String> {
        lock(&self.open).keys().cloned().collect()
    }

    pub(super) fn end(&self, sessions: &[String]) {
        let open = lock(&self.open);
        for watched in sessions.iter().filter_map(|session| open.get(session)) {
            watched.ended.cancel();
        }
    }

    fn watch(&self, session: &str) -> Watch {
        let mut open = lock(&self.open);
        let watched = open.entry(session.into()).or_insert_with(|| Watched { ended: self.closing.child_token(), streams: 0 });
        watched.streams += 1;
        Watch { open: self.open.clone(), session: session.into(), ended: watched.ended.clone() }
    }
}

/// A body whose size is not known yet is cut off the moment its session ends, and every part of it is
/// sent only while the session still counts.
pub(super) fn bound_to(door: &Arc<Inner>, session: &str, response: Response) -> Response {
    if response.body().size_hint().exact().is_some() {
        return response;
    }
    let (parts, body) = response.into_parts();
    let watch = door.streams.watch(session);
    let state = (body.into_data_stream(), watch, door.clone());
    let kept = unfold(state, |(mut body, watch, door)| async move {
        let next = tokio::select! {
            biased;
            () = watch.ended.cancelled() => None,
            next = body.next() => next,
        }?;
        let session = watch.session.clone();
        let alive = door.run(move |door| door.accounts.alive(&session, door.now())).await;
        alive.unwrap_or(false).then_some((next, (body, watch, door)))
    });
    Response::from_parts(parts, Body::from_stream(kept))
}
