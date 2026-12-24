//! Who a request to a model is made for, and whoever counts what it used. A server counts here,
//! because every request to a model goes through a provider the registry handed out.

use std::sync::Arc;

use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

use crate::types::*;

pub trait Meter: Send + Sync {
    /// Refuses a request before it is sent, in words for the person.
    fn allow(&self, person: Option<&str>) -> Result<(), String>;
    /// What one answer used, as the provider reported it.
    fn used(&self, person: Option<&str>, tokens: u64);
}

tokio::task_local! {
    static PERSON: String;
}

/// Whatever `work` asks a model is counted for `person`. Tasks it starts are not.
pub async fn for_person<F: Future>(person: String, work: F) -> F::Output {
    PERSON.scope(person, work).await
}

/// `inner`, asking `meter` before every request and telling it what the answer used.
pub fn metered(inner: Arc<dyn Provider>, meter: Arc<dyn Meter>) -> Arc<dyn Provider> {
    Arc::new(Metered { inner, meter })
}

struct Metered {
    inner: Arc<dyn Provider>,
    meter: Arc<dyn Meter>,
}

#[async_trait]
impl Provider for Metered {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn on_device(&self) -> bool {
        self.inner.on_device()
    }

    async fn model_on_device(&self, model: &str) -> Result<bool, EngineError> {
        self.inner.model_on_device(model).await
    }

    async fn can_see(&self, model: &str) -> Result<bool, EngineError> {
        self.inner.can_see(model).await
    }

    async fn can_use_tools(&self, model: &str) -> Result<bool, EngineError> {
        self.inner.can_use_tools(model).await
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, EngineError> {
        self.inner.models().await
    }

    async fn stream(
        &self,
        request: &ChatRequest,
        sink: &(dyn Fn(Delta) + Send + Sync),
        cancel: &CancellationToken,
    ) -> Result<Turn, EngineError> {
        let person = PERSON.try_with(Clone::clone).ok();
        let (meter, who) = (self.meter.clone(), person.clone());
        // The meter reads and writes a database.
        let allowed = tokio::task::spawn_blocking(move || meter.allow(who.as_deref())).await;
        let allowed = allowed.unwrap_or_else(|_| Err("Mercury could not check the limits, so nothing was sent.".into()));
        allowed.map_err(|message| EngineError::Limit { message })?;
        let turn = self.inner.stream(request, sink, cancel).await?;
        let tokens = turn.usage.input + turn.usage.output;
        if tokens > 0 {
            let meter = self.meter.clone();
            let _ = tokio::task::spawn_blocking(move || meter.used(person.as_deref(), tokens)).await;
        }
        Ok(turn)
    }
}
