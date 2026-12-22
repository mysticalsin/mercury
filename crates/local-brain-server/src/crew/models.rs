//! The model providers behind agents. Settings and every other model user share the same registry.

use std::sync::Arc;

use agent_engine::{EngineError, Provider, Registry};
use crew_core::model_run::Models;
use crew_core::{Config, model_status};

type Open = dyn Fn() -> Result<Arc<Registry>, String> + Send + Sync;

pub struct Providers(Box<Open>);

impl Providers {
    pub fn new(open: impl Fn() -> Result<Arc<Registry>, String> + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self(Box::new(open)))
    }

    /// Offers every model that answers now. Models named in the environment replace this search.
    pub async fn refresh(&self, config: &Config) {
        if super::launch::named_models().is_some() {
            return;
        }
        let found = match (self.0)() {
            Ok(registry) => registry.models().await,
            Err(error) => return tracing::error!("model providers: {error}"),
        };
        let labels = std::iter::once(model_status::LOCAL.to_string()).chain(found.into_iter().map(|model| model.label));
        *config.models.write().expect("models lock") = labels.collect();
    }
}

impl Models for Providers {
    fn provider(&self, label: &str) -> Result<Arc<dyn Provider>, EngineError> {
        let registry = (self.0)().map_err(|message| EngineError::Provider {
            provider: "Mercury".into(),
            message: message.trim_end_matches('.').into(),
            retryable: false,
        })?;
        registry.provider(label).map(|(provider, _)| provider)
    }
}
