//! Lets the reference's own tests judge this code. One JSON request per line on stdin, one JSON
//! reply per line on stdout. The protocol is described beside the `conform` command.
//!
//! `oracle-worker`, `oracle-exports` and `oracle-search` switch on the parts that need those modules.
#![forbid(unsafe_code)]

use std::io::{BufRead, Write, stdin, stdout};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crew_core::{Config, Error, Result, Store, execute, module, now};
use serde_json::{Map, Value, json};

const OPS: &[&str] = &[
    "hello",
    "open",
    "act",
    "tick",
    #[cfg(feature = "oracle-search")]
    "search",
    #[cfg(feature = "oracle-worker")]
    "worker.new",
    #[cfg(feature = "oracle-worker")]
    "worker.tick",
    #[cfg(feature = "oracle-worker")]
    "worker.close",
    #[cfg(all(feature = "oracle-worker", feature = "oracle-exports"))]
    "export.tick",
];

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn text<'a>(request: &'a Value, key: &str) -> &'a str {
    request[key].as_str().unwrap_or("")
}

fn list(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(Value::as_str).map(Into::into).collect()
}

/// A handle is a position in its table, counted from one.
fn find<T: Clone>(table: &Mutex<Vec<T>>, request: &Value, key: &str) -> Result<T> {
    let handle = request[key].as_u64().unwrap_or(0) as usize;
    let found = lock(table).get(handle.wrapping_sub(1)).cloned();
    found.ok_or_else(|| Error::new(500, format!("There is no {key} {handle}.")))
}

fn keep<T>(table: &Mutex<Vec<T>>, value: T) -> Value {
    let mut table = lock(table);
    table.push(value);
    json!(table.len())
}

fn send(message: &Value) {
    let mut out = stdout().lock();
    // A closed pipe means the test run is over.
    let _ = writeln!(out, "{message}").and_then(|()| out.flush());
}

#[derive(Default)]
struct Oracle {
    stores: Mutex<Vec<Arc<Store>>>,
    #[cfg(feature = "oracle-worker")]
    workers: Mutex<Vec<worker::Slot>>,
    #[cfg(feature = "oracle-worker")]
    callbacks: Arc<worker::Callbacks>,
}

impl Oracle {
    fn store(&self, request: &Value) -> Result<Arc<Store>> {
        let store = find(&self.stores, request, "store")?;
        if request["models"].is_array() {
            *store.config.models.write().unwrap_or_else(PoisonError::into_inner) = list(&request["models"]);
        }
        Ok(store)
    }

    fn open(&self, request: &Value) -> Result<Value> {
        let config = &request["config"];
        let folders = config["folders"].as_object().into_iter().flatten();
        let mut sites = list(&config["sites"]);
        if sites.is_empty() {
            // An empty list allows none in the reference and any in `Config`.
            sites.push("none".into());
        }
        let store = Store::open(
            text(request, "db"),
            Arc::new(Config {
                sites,
                agent_origins: list(&config["agents"]),
                tool_urls: list(&config["tools"]),
                folders: std::sync::RwLock::new(
                    folders.map(|(name, path)| (name.clone(), path.as_str().unwrap_or("").into())).collect(),
                ),
                save_folders: std::sync::RwLock::new(list(&config["save"])),
                user: text(config, "user").into(),
                ..Config::default()
            }),
        )?;
        if let [address, instance, session] = request["identity"].as_array().map_or(&[][..], Vec::as_slice) {
            let part = |value: &Value| value.as_str().unwrap_or("").to_string();
            store.bind(&part(address), &part(instance), session.as_i64().unwrap_or(0));
        }
        Ok(keep(&self.stores, store))
    }

    fn act(&self, request: &Value) -> Result<Value> {
        self.store(request)?.edit(text(request, "workspace"), text(request, "actor"), |ctx| {
            execute(ctx, text(request, "operation"), request["data"].clone())
        })
    }

    /// `None` when the module does not exist yet or does nothing on a clock.
    fn tick(&self, request: &Value) -> Option<Result<Value>> {
        let tick = module::all().find(|m| m.name == text(request, "module"))?.tick?;
        let at = request["now"].as_i64().unwrap_or_else(now);
        Some(self.store(request).and_then(|store| store.write(|db| tick(db, &store.config, at))).map(|()| Value::Null))
    }

    #[cfg(feature = "oracle-search")]
    fn search(&self, request: &Value) -> Result<Value> {
        self.store(request)?.view(text(request, "workspace"), text(request, "actor"), |ctx| {
            let room = ctx.load(text(request, "room"))?;
            let limit = request["limit"].as_u64().unwrap_or(6) as usize;
            let folders = request["folders"] != false;
            crew_core::brain::search(ctx, text(request, "query"), text(request, "agent"), room.as_ref(), limit, folders)
                .map(Value::from)
        })
    }

    fn hello() -> Value {
        let actions: Vec<_> = module::all().flat_map(|m| m.actions).map(|a| a.name).collect();
        json!({ "name": "mercury", "ops": OPS, "actions": actions, "now": now() })
    }

    /// `Err` names what this build does not have.
    fn answer(&self, request: &Value) -> std::result::Result<Result<Value>, String> {
        let op = text(request, "op");
        Ok(match op {
            "hello" => Ok(Self::hello()),
            "open" => self.open(request),
            "act" => self.act(request),
            "tick" => self.tick(request).ok_or_else(|| format!("clock tick of module {}", text(request, "module")))?,
            #[cfg(feature = "oracle-search")]
            "search" => self.search(request),
            #[cfg(feature = "oracle-worker")]
            "worker.new" => self.worker_new(request),
            #[cfg(feature = "oracle-worker")]
            "worker.tick" => self.worker_tick(request),
            #[cfg(feature = "oracle-worker")]
            "worker.close" => self.worker_close(request),
            #[cfg(all(feature = "oracle-worker", feature = "oracle-exports"))]
            "export.tick" => self.export_tick(request),
            _ => return Err(format!("oracle operation {op}")),
        })
    }

    fn reply(&self, request: &Value) -> Value {
        let mut reply = Map::from_iter([("id".to_string(), request["id"].clone())]);
        let answer = catch_unwind(AssertUnwindSafe(|| self.answer(request)));
        let (key, value) = match answer {
            Ok(Ok(Ok(value))) => ("result", value),
            Ok(Ok(Err(error))) => {
                ("error", json!({ "status": error.status, "message": error.message, "ended": error.ended }))
            }
            Ok(Err(missing)) => ("error", json!({ "missing": missing })),
            Err(_) => ("error", json!({ "status": 500, "message": "The code panicked. See the log." })),
        };
        reply.insert(key.into(), value);
        reply.into()
    }
}

#[cfg(feature = "oracle-worker")]
mod worker {
    use std::collections::HashMap;

    use agent_engine::{Block, ChatRequest, Delta, EngineError, Message, ModelInfo, Provider, Role, Stop, Turn, Usage};
    use async_trait::async_trait;
    use crew_core::{Models, Worker};
    use tokio::sync::oneshot;
    use tokio_util::sync::CancellationToken;

    use super::*;

    #[derive(Clone)]
    pub struct Slot {
        store: Arc<Store>,
        worker: Option<Arc<Worker>>,
    }

    /// Model calls that wait for the test process to answer.
    #[derive(Default)]
    pub struct Callbacks {
        last: Mutex<u64>,
        waiting: Mutex<HashMap<u64, oneshot::Sender<Value>>>,
    }

    impl Callbacks {
        pub fn returned(&self, message: &Value) {
            let waiting = message["return"].as_u64().and_then(|key| lock(&self.waiting).remove(&key));
            // The run may have been stopped meanwhile.
            let _ = waiting.map(|sender| sender.send(message.clone()));
        }

        async fn ask(&self, worker: usize, payload: Value) -> Option<Value> {
            let (sender, receiver) = oneshot::channel();
            let key = {
                let mut last = lock(&self.last);
                *last += 1;
                *last
            };
            lock(&self.waiting).insert(key, sender);
            send(&json!({ "call": key, "worker": worker, "payload": payload }));
            receiver.await.ok()
        }
    }

    /// The model function of a test, in the shape of a chat provider.
    struct Function {
        worker: usize,
        callbacks: Arc<Callbacks>,
    }

    struct Functions(Option<Arc<Function>>);

    impl Models for Functions {
        fn provider(&self, label: &str) -> std::result::Result<Arc<dyn Provider>, EngineError> {
            let missing = || EngineError::Unreachable { provider: label.into() };
            Ok(self.0.clone().ok_or_else(missing)?)
        }
    }

    fn content(message: &Message) -> String {
        let parts = message.blocks.iter().filter_map(|block| match block {
            Block::Text { text } => Some(text.as_str()),
            Block::ToolResult { content, .. } => Some(content.as_str()),
            _ => None,
        });
        parts.collect::<Vec<_>>().join("\n")
    }

    /// The tests check the body of an Ollama chat request.
    fn payload(request: &ChatRequest) -> Value {
        let system = json!({ "role": "system", "content": request.system });
        let turns = request.messages.iter().map(|message| {
            let role = if message.role == Role::User { "user" } else { "assistant" };
            json!({ "role": role, "content": content(message) })
        });
        json!({
            "model": request.model.trim_start_matches("Ollama · "),
            "stream": false,
            "messages": std::iter::once(system).chain(turns).collect::<Vec<_>>(),
            "options": { "num_predict": request.max_tokens },
        })
    }

    #[async_trait]
    impl Provider for Function {
        fn name(&self) -> &str {
            "Ollama"
        }

        fn on_device(&self) -> bool {
            true
        }

        async fn models(&self) -> std::result::Result<Vec<ModelInfo>, EngineError> {
            Ok(vec![])
        }

        async fn stream(
            &self,
            request: &ChatRequest,
            _sink: &(dyn Fn(Delta) + Send + Sync),
            cancel: &CancellationToken,
        ) -> std::result::Result<Turn, EngineError> {
            let answer = tokio::select! {
                () = cancel.cancelled() => return Err(EngineError::Cancelled),
                answer = self.callbacks.ask(self.worker, payload(request)) => answer.unwrap_or(Value::Null),
            };
            let Some(text) = answer["result"][0].as_str() else {
                let message = answer["error"].as_str().unwrap_or("no answer").to_string();
                return Err(EngineError::Provider { provider: "Ollama".into(), message, retryable: false });
            };
            let count = |key: &str| answer["result"][1][key].as_u64().unwrap_or(0);
            Ok(Turn {
                blocks: vec![Block::Text { text: text.into() }],
                stop: Stop::End,
                usage: Usage { input: count("prompt_eval_count"), output: count("eval_count"), cached: 0 },
            })
        }
    }

    impl Oracle {
        pub fn worker_new(&self, request: &Value) -> Result<Value> {
            let store = self.store(request)?;
            let mut workers = lock(&self.workers);
            let id = workers.len() + 1;
            let function = Function { worker: id, callbacks: self.callbacks.clone() };
            let models = Functions((request["model"] == true).then(|| function.into()));
            workers.push(Slot { store: store.clone(), worker: Some(Worker::new(store, Arc::new(models))) });
            Ok(json!(id))
        }

        pub fn worker_tick(&self, request: &Value) -> Result<Value> {
            self.store(request)?;
            let worker = find(&self.workers, request, "worker")?.worker;
            let worker = worker.ok_or_else(|| Error::new(500, "This worker was closed."))?;
            Ok(json!(worker.tick(request["now"].as_i64().unwrap_or_else(now))?))
        }

        pub fn worker_close(&self, request: &Value) -> Result<Value> {
            let slot = find(&self.workers, request, "worker")?;
            let handle = request["worker"].as_u64().unwrap_or(0) as usize;
            lock(&self.workers)[handle - 1].worker = None;
            if let Some(worker) = slot.worker {
                worker.stop();
            }
            Ok(Value::Null)
        }

        /// An archive is built at once here, so nothing is left to wait for.
        #[cfg(feature = "oracle-exports")]
        pub fn export_tick(&self, request: &Value) -> Result<Value> {
            use crew_core::exports::{ARCHIVE_LIMIT, step};
            let slot = find(&self.workers, request, "worker")?;
            if let Some(at) = request["now"].as_i64() {
                step(&slot.store, at, ARCHIVE_LIMIT, &false.into())?;
            }
            Ok(json!(0))
        }
    }
}

fn main() {
    let oracle = Arc::new(Oracle::default());
    for line in stdin().lock().lines().map_while(std::result::Result::ok) {
        let request: Value = serde_json::from_str(&line).expect("one JSON request per line");
        #[cfg(feature = "oracle-worker")]
        if !request["return"].is_null() {
            oracle.callbacks.returned(&request);
            continue;
        }
        let oracle = oracle.clone();
        std::thread::spawn(move || send(&oracle.reply(&request)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened() -> (tempfile::TempDir, Oracle) {
        let folder = tempfile::tempdir().unwrap();
        let oracle = Oracle::default();
        let db = folder.path().join("test.sqlite");
        let config =
            json!({ "sites": ["https://a.invalid"], "folders": { "Board": "/tmp/board" }, "user": "a@b.invalid" });
        let reply = oracle.reply(&json!({ "id": 1, "op": "open", "db": db, "config": config }));
        assert_eq!(reply, json!({ "id": 1, "result": 1 }));
        (folder, oracle)
    }

    #[test]
    fn a_store_is_opened_with_the_settings_of_the_test() {
        let (folder, oracle) = opened();
        let store = oracle.store(&json!({ "store": 1, "models": ["Local tools", "Ollama · x"] })).unwrap();
        assert_eq!(store.config.sites, ["https://a.invalid"]);
        assert_eq!(store.config.folder("Board").as_deref(), Some(std::path::Path::new("/tmp/board")));
        assert_eq!(store.config.user, "a@b.invalid");
        let closed =
            oracle.reply(&json!({ "id": 2, "op": "open", "db": folder.path().join("none.sqlite"), "config": {} }));
        assert_eq!(oracle.store(&json!({ "store": closed["result"] })).unwrap().config.sites, ["none"]);
        assert_eq!(store.config.models(), ["Local tools", "Ollama · x"]);
    }

    #[test]
    fn refusals_carry_their_status_and_message() {
        let (_folder, oracle) = opened();
        let request = json!({ "id": 7, "op": "act", "store": 1, "workspace": "none", "actor": "a@b.invalid",
            "operation": "agent.hire", "data": {} });
        let reply = oracle.reply(&request);
        assert_eq!(reply["id"], 7);
        assert_eq!(reply["error"]["status"], 404);
        assert_eq!(reply["error"]["message"], "This workspace isn’t available.");
    }

    #[test]
    fn an_action_runs_for_the_named_member_and_an_unknown_one_is_refused() {
        let (_folder, oracle) = opened();
        let store = oracle.store(&json!({ "store": 1 })).unwrap();
        store
            .write(|db| {
                db.execute_batch(
                    "INSERT INTO accounts(address,name) VALUES('a@b.invalid','A');
                     INSERT INTO workspaces(id,name,created) VALUES('w','Studio',1);
                     INSERT INTO members(workspace,address,role) VALUES('w','a@b.invalid','owner');",
                )?;
                Ok(())
            })
            .unwrap();
        let request = json!({ "id": 2, "op": "act", "store": 1, "workspace": "w", "actor": "a@b.invalid",
            "operation": "no.such", "data": {} });
        assert_eq!(
            oracle.reply(&request)["error"],
            json!({ "status": 422, "message": "Unknown operation.", "ended": null })
        );
    }

    #[test]
    fn a_missing_part_is_named_instead_of_answered_with_an_error() {
        let (_folder, oracle) = opened();
        let reply = oracle.reply(&json!({ "id": 3, "op": "folders.scan", "store": 1 }));
        assert_eq!(reply["error"], json!({ "missing": "oracle operation folders.scan" }));
        let reply = oracle.reply(&json!({ "id": 4, "op": "tick", "store": 1, "module": "none", "now": 5 }));
        assert_eq!(reply["error"], json!({ "missing": "clock tick of module none" }));
    }
}
