//! A body that is handed on only while its sender may still make the change. Somebody can send the
//! first bytes of a request, be signed out, and send the rest much later: so it is asked again before
//! each part and once more at the end, which is right before the route acts on what arrived.

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::Request;
use axum::response::Response;
use futures::stream::{self, StreamExt};

/// The answer to give instead, once the body was cut off.
pub(super) type Told = Arc<Mutex<Option<Response>>>;

/// `ask` says why the sender may no longer go on, or nothing.
pub(super) fn while_allowed<F, A>(request: Request, ask: F) -> (Request, Told)
where
    F: Fn() -> A + Send + Sync + 'static,
    A: Future<Output = Option<Response>> + Send + 'static,
{
    let told = Told::default();
    let (ask, tell) = (Arc::new(ask), told.clone());
    let request = request.map(move |body| {
        Body::from_stream(stream::unfold(Some(body.into_data_stream()), move |parts| {
            let (ask, tell) = (ask.clone(), tell.clone());
            async move {
                let mut parts = parts?;
                let part = parts.next().await;
                if !matches!(part, Some(Err(_)))
                    && let Some(refusal) = ask().await
                {
                    *tell.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(refusal);
                    return Some((Err(axum::Error::new("The sender may no longer do this.")), None));
                }
                part.map(|part| (part, Some(parts)))
            }
        }))
    });
    (request, told)
}
