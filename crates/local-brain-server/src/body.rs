//! Replies from other servers, read with a size limit.

use reqwest::Response;
use serde_json::Value;

/// Far more than any real answer holds.
pub(crate) const LARGEST: usize = 16 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unread {
    TooLarge,
    Broken,
}

pub(crate) async fn bytes(mut response: Response, limit: usize) -> Result<Vec<u8>, Unread> {
    let mut content = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Unread::Broken)? {
        if chunk.len() > limit - content.len() {
            return Err(Unread::TooLarge);
        }
        content.extend_from_slice(&chunk);
    }
    Ok(content)
}

pub(crate) async fn json(response: Response) -> Option<Value> {
    serde_json::from_slice(&bytes(response, LARGEST).await.ok()?).ok()
}
