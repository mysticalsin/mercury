//! Who a request to a model is made for, and whoever counts what it used. A server counts here,
//! because every request to a model goes through a provider the registry handed out.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

use crate::types::*;

/// What a meter has set aside for one request. It gives it back when dropped, which is after what the
/// answer used was counted, or when nothing was.
pub type Held = Box<dyn Send>;

pub trait Meter: Send + Sync {
    /// Refuses a request before it is sent, in words for the person. `most` is the tokens it can take:
    /// what is sent, as guessed, and the longest answer it allows.
    fn allow(&self, person: Option<&str>, most: u64) -> Result<Held, String>;
    /// What one answer used, as the provider reported it. A guess for one that was stopped or broke
    /// off before the provider could say.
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

/// A request that was sent and has not reported. Dropped like that, as a stopped run drops it, a
/// guess of what was read and written is counted.
struct Owed<'a> {
    meter: Arc<dyn Meter>,
    person: Option<String>,
    request: &'a ChatRequest,
    /// Bytes of the answer so far.
    written: &'a AtomicUsize,
    settled: bool,
    held: Option<Held>,
}

impl Drop for Owed<'_> {
    fn drop(&mut self) {
        if self.settled {
            return;
        }
        let tokens = crate::run::guess(self.request, &[]) + self.written.load(Ordering::Relaxed) as u64 / 4;
        let (meter, person, held) = (self.meter.clone(), self.person.take(), self.held.take());
        let count = move || {
            meter.used(person.as_deref(), tokens);
            drop(held);
        };
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => drop(runtime.spawn_blocking(count)),
            Err(_) => count(),
        }
    }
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
        let most = crate::run::guess(request, &[]).saturating_add(request.max_tokens.into());
        // The meter reads and writes a database.
        let allowed = tokio::task::spawn_blocking(move || meter.allow(who.as_deref(), most)).await;
        let allowed = allowed.unwrap_or_else(|_| Err("Mercury could not check the limits, so nothing was sent.".into()));
        let held = allowed.map_err(|message| EngineError::Limit { message })?;
        let written = AtomicUsize::new(0);
        let counting = |delta: Delta| {
            let (Delta::Text(text) | Delta::Thinking(text)) = &delta;
            written.fetch_add(text.len(), Ordering::Relaxed);
            sink(delta);
        };
        let mut owed = Owed {
            meter: self.meter.clone(),
            person: person.clone(),
            request,
            written: &written,
            settled: false,
            held: Some(held),
        };
        let turn = self.inner.stream(request, &counting, cancel).await;
        // A failure before any of the answer is a request that was refused or never arrived.
        owed.settled = match &turn {
            Ok(_) => true,
            Err(EngineError::Cancelled) => false,
            Err(_) => written.load(Ordering::Relaxed) == 0,
        };
        let turn = turn?;
        let tokens = turn.usage.input + turn.usage.output;
        if tokens > 0 {
            let (meter, held) = (self.meter.clone(), owed.held.take());
            let count = move || {
                meter.used(person.as_deref(), tokens);
                drop(held);
            };
            let _ = tokio::task::spawn_blocking(count).await;
        }
        Ok(turn)
    }
}
