//! What a server counts for an answer that never reported what it used.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_engine::meter::{Held, Meter, metered};
use agent_engine::*;
use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

#[derive(Default)]
struct Counted(Mutex<Vec<u64>>);

impl Meter for Counted {
    fn allow(&self, _: Option<&str>, _: u64) -> Result<Held, String> {
        Ok(Box::new(()))
    }
    fn used(&self, _: Option<&str>, tokens: u64) {
        self.0.lock().unwrap().push(tokens);
    }
}

/// Writes `written` characters, then fails with `end`, or never ends.
struct Broken {
    written: usize,
    end: Option<EngineError>,
}

#[async_trait]
impl Provider for Broken {
    fn name(&self) -> &str {
        "Broken"
    }
    fn on_device(&self) -> bool {
        false
    }
    async fn models(&self) -> Result<Vec<ModelInfo>, EngineError> {
        Ok(vec![])
    }
    async fn stream(
        &self,
        _: &ChatRequest,
        sink: &(dyn Fn(Delta) + Send + Sync),
        _: &CancellationToken,
    ) -> Result<Turn, EngineError> {
        if self.written > 0 {
            sink(Delta::Text("a".repeat(self.written)));
        }
        match &self.end {
            Some(error) => Err(error.clone()),
            None => std::future::pending().await,
        }
    }
}

async fn counted(written: usize, end: Option<EngineError>) -> Vec<u64> {
    let meter = Arc::new(Counted::default());
    let provider = metered(Arc::new(Broken { written, end }), meter.clone());
    let request = ChatRequest {
        model: "m".into(),
        system: "s".repeat(4000),
        messages: vec![],
        tools: vec![],
        effort: Effort::Auto,
        max_tokens: 100,
    };
    let cancel = CancellationToken::new();
    // Dropped after a moment, as a run that the person stops is.
    let _ = tokio::time::timeout(Duration::from_millis(100), provider.stream(&request, &|_| {}, &cancel)).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    meter.0.lock().unwrap().clone()
}

#[tokio::test]
async fn a_stopped_or_broken_answer_is_counted_as_an_estimate() {
    let lost = || Some(EngineError::Unreachable { provider: "Broken".into() });
    // About four characters to a token: what was read, and what was written so far.
    let stopped = counted(400, None).await;
    assert!(matches!(stopped[..], [1100..=1110]), "{stopped:?}");
    let cancelled = counted(0, Some(EngineError::Cancelled)).await;
    assert!(matches!(cancelled[..], [1000..=1010]), "{cancelled:?}");
    let broken = counted(400, lost()).await;
    assert!(matches!(broken[..], [1100..=1110]), "{broken:?}");
    // Refused or never reached: nothing to bill.
    assert!(counted(0, lost()).await.is_empty());
}
