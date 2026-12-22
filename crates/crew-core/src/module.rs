//! Every feature area registers here. Adding one means one line in [`MODULES`].

use std::sync::Arc;

use agent_engine::{Risk, ToolSpec};
use futures::future::BoxFuture;
use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::entry::Entry;
use crate::error::{Error, Result};
use crate::store::{Config, Ctx, Store};

/// A typed write that the interface or another agent can request by name.
pub struct Action {
    pub name: &'static str,
    pub run: fn(&Ctx, Value) -> Result<Value>,
}

/// What the worker does after a phase handler returns.
pub enum Next {
    /// The job was saved as waiting, finished or queued for a later tick.
    Rest,
    /// Work outside a transaction. Its result goes to [`Phase::done`] in a new transaction.
    Spawn(BoxFuture<'static, Result<Value>>),
}

/// One state of the job machine, selected by the job's `phase` field.
pub struct Phase {
    pub name: &'static str,
    pub run: fn(&Arc<Store>, &Ctx, &mut Entry) -> Result<Next>,
    pub done: fn(&Ctx, &mut Entry, Result<Value>) -> Result<Next>,
}

/// A slash command that works without any model.
pub struct Command {
    pub name: &'static str,
    pub run: fn(&Ctx, &mut Entry, &Entry, &str) -> Result<Next>,
}

pub struct ToolContext {
    pub store: Arc<Store>,
    pub workspace: String,
    pub actor: String,
    pub job: String,
    pub agent: String,
}

#[derive(Debug, Default)]
pub struct ToolOutput {
    pub text: String,
    /// `{id, version, title, source}` of every Brain item used.
    pub citations: Vec<Value>,
    /// Artifact ids created or changed.
    pub artifacts: Vec<String>,
}

pub type ToolRun = Arc<dyn Fn(ToolContext, Value) -> BoxFuture<'static, Result<ToolOutput>> + Send + Sync>;

/// Something a model may call. Listed per agent, so tools a person switched off never reach the model.
#[derive(Clone)]
pub struct Tool {
    pub spec: ToolSpec,
    /// Shown in the step list, for example `Brain` or `GitHub`.
    pub label: String,
    pub run: ToolRun,
}

impl Tool {
    pub fn new<F, Fut>(name: &str, label: &str, risk: Risk, description: &str, input_schema: Value, run: F) -> Self
    where
        F: Fn(ToolContext, Value) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<ToolOutput>> + Send + 'static,
    {
        Self {
            spec: ToolSpec { name: name.into(), description: description.into(), input_schema, risk },
            label: label.into(),
            run: Arc::new(move |ctx, input| Box::pin(run(ctx, input))),
        }
    }
}

#[derive(Default)]
pub struct Module {
    pub name: &'static str,
    pub migrations: &'static [(&'static str, &'static str)],
    pub actions: &'static [Action],
    pub phases: &'static [Phase],
    pub commands: &'static [Command],
    /// Tools offered to `agent` while it works on `job`.
    pub tools: Option<fn(&Ctx, &Entry, &Entry) -> Result<Vec<Tool>>>,
    /// Runs about once a second inside a write transaction. `now` is explicit so tests can move time.
    pub tick: Option<fn(&Connection, &Arc<Config>, i64) -> Result<()>>,
    /// Runs before every commit of a write.
    pub before_commit: Option<fn(&Connection) -> Result<()>>,
    /// Adjusts the workspace snapshot before it is sent to the interface.
    pub present: Option<fn(&Ctx, &mut Vec<Value>) -> Result<()>>,
}

impl Module {
    /// Base for `Module { name, actions, ..Module::EMPTY }`.
    pub const EMPTY: Module = Module {
        name: "",
        migrations: &[],
        actions: &[],
        phases: &[],
        commands: &[],
        tools: None,
        tick: None,
        before_commit: None,
        present: None,
    };
}

pub static MODULES: &[&Module] = &[
    &crate::agents::MODULE,
    &crate::first_run::MODULE,
    &crate::org::MODULE,
    &crate::outside::MODULE,
    &crate::read_markers::MODULE,
    &crate::settings::MODULE,
    &crate::skills::MODULE,
    &crate::workspaces::MODULE,
];

pub fn all() -> impl Iterator<Item = &'static Module> {
    MODULES.iter().copied()
}

/// Decode action input. Unknown and missing fields are refused with 422.
pub fn input<T: DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|error| Error::new(422, format!("Check the request: {error}.")))
}

pub fn execute(ctx: &Ctx, name: &str, data: Value) -> Result<Value> {
    let action = all().flat_map(|m| m.actions).find(|a| a.name == name);
    let Some(action) = action else { return Err(Error::new(422, "Unknown operation.")) };
    let result = (action.run)(ctx, data)?;
    Ok(if result.is_null() { serde_json::json!({}) } else { result })
}
