//! The inner app of each person: the two routers of the Mac, on the store that everybody shares. It
//! is built on the person's first request and kept, up to a limit.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use axum::Router;
use crew_core::sign_in::Person;
use crew_core::{Error, Result};
use tokio::sync::OnceCell;

use super::Inner;
use crate::crew::{self, CrewState};
use crate::{AppState, api_router, hand, step_routes};

struct Kept {
    app: Arc<OnceCell<Router>>,
    used: u64,
}

pub(super) struct Members {
    /// By `accounts.instance`, so that a new account at an old address gets an app of its own.
    open: Mutex<(HashMap<String, Kept>, u64)>,
    limit: usize,
}

impl Members {
    pub(super) fn new(limit: usize) -> Self {
        Self { open: Mutex::default(), limit: limit.max(1) }
    }

    fn lock(&self) -> MutexGuard<'_, (HashMap<String, Kept>, u64)> {
        self.open.lock().unwrap_or_else(|held| held.into_inner())
    }

    /// The place of this account's app. The one used longest ago makes room. A request or a stream
    /// that still holds it goes on.
    fn place(&self, account: &str) -> Arc<OnceCell<Router>> {
        let mut open = self.lock();
        let (apps, turn) = &mut *open;
        *turn += 1;
        if !apps.contains_key(account) && apps.len() >= self.limit {
            let oldest = apps.iter().min_by_key(|(_, kept)| kept.used).map(|(account, _)| account.clone());
            if let Some(oldest) = oldest {
                apps.remove(&oldest);
            }
        }
        let kept = apps.entry(account.into()).or_insert_with(|| Kept { app: Arc::default(), used: 0 });
        kept.used = *turn;
        kept.app.clone()
    }

    pub(super) fn forget(&self, account: &str) {
        self.lock().0.remove(account);
    }
}

impl Inner {
    pub(super) async fn app(self: &Arc<Self>, person: &Person) -> Result<Router> {
        let place = self.members.place(&person.account);
        let (address, account) = (person.address.clone(), person.account.clone());
        let built = place.get_or_try_init(|| self.run(move |door| door.build(address, account))).await;
        built.cloned()
    }

    fn build(&self, address: String, account: String) -> Result<Router> {
        let unopened = || Error::new(500, "Your notes could not be opened.");
        let vault = self.store.config.notes_of(&address).ok_or_else(unopened)?;
        // The record of actions of this person, for what happens outside the workspace.
        crew_core::actions::follow(vault.root(), self.store.path(), &address);
        let state = CrewState::of_person(&self.opened, address.clone(), account)?;
        state.answer_with(self.providers.clone());
        let program = std::env::current_exe().map(|path| path.display().to_string()).unwrap_or_default();
        let app = AppState::new(vault, program, self.address.clone());
        // The person's own workspaces and rooms, so that keys for AI tools can be given them.
        app.share_workspace(self.store.clone(), &address);
        // The company's models and privacy setting, not ones kept beside somebody's notes.
        if let Some(company) = self.store.config.settings_root() {
            app.use_settings(company);
        }
        match self.providers.registry() {
            Ok(registry) => app.use_registry(registry),
            Err(why) => tracing::warn!("model providers: {why}"),
        }
        let store = self.store.clone();
        let tell = move || crew_core::note_locks_changed(&store).map_err(|error| error.message);
        if let Err(why) = tell() {
            tracing::warn!("Runs that read locked notes could not be checked: {why}");
        }
        let _ = app.note_locks.set(Box::new(tell));
        let (store, person) = (self.store.clone(), address);
        let _ = app.chosen_day.set(Box::new(move || store.read(|db| crew_core::settings::chosen_day(db, &person)).ok().flatten()));
        let routes = api_router(app.clone()).merge(step_routes::router(app)).merge(crew::behind_door(state));
        Ok(routes.layer(axum::middleware::from_fn(hand::by_hand)))
    }
}
