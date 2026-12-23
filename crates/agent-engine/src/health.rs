//! What has gone wrong with a provider lately, and what a program said about the plan behind it.
//! Kept beside the provider list so it survives a restart. It holds no key and no words.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::types::{EngineError, Window};

const FILE: &str = ".rain/model-health.json";
/// How long a report that named no time of return is believed, in seconds.
const UNTIMED: u64 = 3600;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Health {
    /// The provider did not accept the saved key the last time it was sent.
    #[serde(default)]
    pub refused: bool,
    #[serde(default)]
    pub windows: Vec<Window>,
}

pub(crate) struct Records {
    path: PathBuf,
    all: Mutex<HashMap<String, Health>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

/// A limit whose reset time has passed says nothing any more, and neither does an old report that
/// named none.
fn current(mut health: Health) -> Health {
    let now = now();
    health.windows.retain(|window| window.resets_at.map_or(window.seen + UNTIMED > now, |at| at > now));
    health
}

impl Records {
    pub fn open(root: &Path) -> Self {
        let path = root.join(FILE);
        let all = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Self { path, all: Mutex::new(all.unwrap_or_default()) }
    }

    pub fn get(&self, id: &str) -> Health {
        current(self.all.lock().expect("health").get(id).cloned().unwrap_or_default())
    }

    fn change(&self, id: &str, change: impl FnOnce(&mut Health)) {
        let mut all = self.all.lock().expect("health");
        let before = all.get(id).cloned().unwrap_or_default();
        let mut after = current(before.clone());
        change(&mut after);
        if after == before {
            return;
        }
        all.insert(id.into(), after);
        let written = serde_json::to_vec(&*all).map_err(std::io::Error::other);
        let written = written.and_then(|bytes| {
            std::fs::create_dir_all(self.path.parent().expect("inside the workspace"))?;
            std::fs::write(&self.path, bytes)
        });
        if let Err(error) = written {
            tracing::warn!("the state of a model provider could not be saved: {error}");
        }
    }

    pub fn window(&self, id: &str, mut window: Window) {
        window.seen = now();
        self.change(id, |health| {
            health.windows.retain(|known| known.name != window.name);
            health.windows.push(window);
        });
    }

    /// What one answer, or its failure, says about the provider.
    pub fn saw<T>(&self, id: &str, answer: &Result<T, EngineError>) {
        match answer {
            Ok(_) => self.change(id, |health| {
                health.refused = false;
                health.windows.iter_mut().for_each(|window| window.out = false);
            }),
            Err(EngineError::Auth { .. }) => self.change(id, |health| health.refused = true),
            // A limit that was already reported with its share and time keeps them.
            Err(EngineError::UsedUp { window, resets_at, .. }) => self.change(id, |health| {
                match health.windows.iter_mut().find(|known| known.name == *window) {
                    Some(known) => {
                        known.out = true;
                        known.seen = now();
                        known.resets_at = resets_at.or(known.resets_at);
                    }
                    None => health.windows.push(Window { name: window.clone(), used: None, resets_at: *resets_at, out: true, seen: now() }),
                }
            }),
            Err(_) => {}
        }
    }

    pub fn forget(&self, id: &str) {
        self.change(id, |health| *health = Health::default());
    }
}
