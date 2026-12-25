//! The model providers behind agents. Settings and every other model user share the same registry.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use agent_engine::registry::State;
use agent_engine::{EngineError, Provider, Registry};
use crew_core::model_run::Models;
use crew_core::model_status::Offer;
use crew_core::{Config, Store, model_status, now};

/// The providers of the open vault, and which vault that is.
type Open = dyn Fn() -> Result<(Option<String>, Arc<Registry>), String> + Send + Sync;

pub struct Providers(Box<Open>);

/// How long runs whose model is not known wait at most for the first look after a start. A look ends
/// by itself before that.
const FIRST_LOOK: i64 = 60_000;

impl Providers {
    pub fn new(open: impl Fn() -> Result<(Option<String>, Arc<Registry>), String> + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self(Box::new(open)))
    }

    /// Looks for the models of a start. Call this before the work begins: a run that is due at once
    /// waits for the end of it when its model is not known.
    pub(crate) fn first_look(self: &Arc<Self>, store: &Arc<Store>) {
        store.config.looking_until.store(now() + FIRST_LOOK, Ordering::Relaxed);
        let (providers, store) = (self.clone(), store.clone());
        tokio::spawn(async move { providers.refresh(&store.config).await });
    }

    /// Offers every model that answers now. Models named in the environment replace this search: then it is `false`.
    pub async fn refresh(&self, config: &Config) -> bool {
        let looked = self.look(config).await;
        config.looking_until.store(0, Ordering::Relaxed);
        looked
    }

    async fn look(&self, config: &Config) -> bool {
        if super::launch::named_models().is_some() {
            return false;
        }
        let (statuses, providers) = match (self.0)() {
            Ok((_, registry)) => (registry.statuses().await, registry.list()),
            Err(error) => {
                tracing::error!("model providers: {error}");
                return true;
            }
        };
        let stopped = statuses.iter().filter(|status| matches!(status.state, State::WrongKey | State::SignedOut | State::Limited));
        *config.stopped.write().expect("stopped lock") = stopped.map(|status| status.name.clone()).collect();
        let found: Vec<_> = statuses.into_iter().flat_map(|status| status.models).collect();
        let mut seen = std::collections::HashSet::new();
        let twins = found.iter().filter(|model| {
            let provider = providers.iter().find(|provider| provider.name == model.provider);
            provider.is_some_and(|provider| !seen.insert((service(&provider.endpoint), model.model.clone())))
        });
        *config.twins.write().expect("twins lock") = twins.map(|model| model.label.clone()).collect();
        let offers = found.iter().filter_map(|model| {
            let provider = providers.iter().find(|provider| provider.name == model.provider)?;
            Some((model.label.clone(), Offer::new(model, provider)))
        });
        *config.offers.write().expect("offers lock") = offers.collect();
        let labels = std::iter::once(model_status::LOCAL.to_string()).chain(found.into_iter().map(|model| model.label));
        *config.models.write().expect("models lock") = labels.collect();
        true
    }
}

/// An address as the service behind it: `localhost` is this computer's own address.
fn service(address: &str) -> String {
    address.trim_end_matches('/').to_lowercase().replacen("//localhost", "//127.0.0.1", 1)
}

impl Providers {
    /// The providers of the open vault.
    pub fn registry(&self) -> Result<Arc<Registry>, String> {
        (self.0)().map(|(_, registry)| registry)
    }

    /// Brings what each model says about its plan up to date. Nothing is asked of any provider.
    pub fn refresh_limits(&self, config: &Config) {
        let Ok(registry) = self.registry() else { return };
        let providers = registry.list();
        for offer in config.offers.write().expect("offers lock").values_mut() {
            if let Some(provider) = providers.iter().find(|provider| provider.name == offer.provider) {
                offer.windows.clone_from(&provider.health.windows);
            }
        }
    }

    fn lookup(&self, label: &str, vault: Option<&str>) -> Result<Arc<dyn Provider>, EngineError> {
        let refused = |message: &str| EngineError::Provider {
            provider: "Mercury".into(),
            message: message.trim_end_matches('.').into(),
            retryable: false,
        };
        let (open, registry) = (self.0)().map_err(|message| refused(&message))?;
        if vault.is_some() && vault != open.as_deref() {
            return Err(refused("The notes folder was changed after this run started. Start it again."));
        }
        registry.provider(label).map(|(provider, _)| provider)
    }
}

impl Models for Providers {
    fn provider(&self, label: &str) -> Result<Arc<dyn Provider>, EngineError> {
        self.lookup(label, None)
    }

    fn provider_in(&self, label: &str, vault: Option<&str>) -> Result<Arc<dyn Provider>, EngineError> {
        self.lookup(label, vault)
    }
}
