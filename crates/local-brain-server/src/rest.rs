//! The rest of a request that was answered early, such as a file refused for its size.

use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, BodyDataStream, Bytes, HttpBody};
use axum::extract::Request;
use axum::http::header;
use axum::middleware::{Next, from_fn};
use axum::response::Response;
use futures::{Stream, StreamExt};
use tokio::sync::oneshot;
use tokio::time::timeout;

/// How long a caller is heard after the answer is known, and how long a silence ends it.
const LONGEST: Duration = Duration::from_secs(10);
const SILENCE: Duration = Duration::from_secs(1);

/// Hears every caller out before the answer goes back. A connection that closes with bytes still
/// unread is reset, and the caller would see a broken connection instead of the reason.
pub fn heard_out(routes: Router) -> Router {
    routes.layer(from_fn(hear_out))
}

async fn hear_out(request: Request, next: Next) -> Response {
    // Whoever asks before sending has sent nothing yet.
    if request.body().is_end_stream() || request.headers().contains_key(header::EXPECT) {
        return next.run(request).await;
    }
    let (left, mut unread) = oneshot::channel();
    let request = request.map(|body| Body::from_stream(Heard { body: Some(body.into_data_stream()), left: Some(left) }));
    let response = next.run(request).await;
    if let Ok(mut rest) = unread.try_recv() {
        let listen = async { while let Ok(Some(Ok(_))) = timeout(SILENCE, rest.next()).await {} };
        let _ = timeout(LONGEST, listen).await;
    }
    response
}

/// The body of a request. When it is dropped before its end, the rest goes back to [`hear_out`].
struct Heard {
    body: Option<BodyDataStream>,
    left: Option<oneshot::Sender<BodyDataStream>>,
}

impl Stream for Heard {
    type Item = Result<Bytes, axum::Error>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context) -> Poll<Option<Self::Item>> {
        let Some(body) = &mut self.body else { return Poll::Ready(None) };
        let next = body.poll_next_unpin(context);
        if matches!(next, Poll::Ready(None | Some(Err(_)))) {
            self.body = None;
        }
        next
    }
}

impl Drop for Heard {
    fn drop(&mut self) {
        if let (Some(body), Some(left)) = (self.body.take(), self.left.take()) {
            let _ = left.send(body);
        }
    }
}
