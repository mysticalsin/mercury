//! Every feature area registers here. Adding one means one line in [`MODULES`].

use std::collections::HashMap;
use std::sync::Arc;

use agent_engine::{Risk, ToolSpec};
use futures::future::BoxFuture;
use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::entry::Entry;
use crate::error::{Error, Result, valid};
use crate::jobs::{Respond, Scope};
use crate::model_run::Ask;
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
    /// After a restart `done` receives an error with [`crate::worker::INTERRUPTED`] instead.
    Spawn(BoxFuture<'static, Result<Value>>),
    /// The job's model, with its tools, until it answers or needs the person. The result goes to
    /// [`crate::model_run::received`].
    Model(Box<Ask>),
}

/// One state of the job machine, selected by the job's `phase` field.
pub struct Phase {
    pub name: &'static str,
    pub run: fn(&Arc<Store>, &Ctx, &mut Entry) -> Result<Next>,
    pub done: fn(&Ctx, &mut Entry, Result<Value>) -> Result<Next>,
}

/// Values a module keeps between its errands, for as long as this process runs the worker.
pub type Memory = HashMap<String, Value>;

/// Takes the result of an errand in a new transaction. `i64` is the time of that tick.
pub type Done = Box<dyn FnOnce(&Connection, &Arc<Config>, i64, &mut Memory, Result<Value>) -> Result<()> + Send>;

/// Slow work that belongs to no job, such as a website check. A module has at most one out.
pub struct Errand {
    pub work: BoxFuture<'static, Result<Value>>,
    pub done: Done,
}

/// A slash command that works without any model.
pub struct Command {
    pub name: &'static str,
    pub run: fn(&Ctx, &mut Entry, &Entry, &str) -> Result<Next>,
}

/// What a feature adds to the jobs it marks. `jobs`, `runner` and `worker` never name a feature.
/// Matching hooks run in [`MODULES`] order. Write `Hook { on, ..Hook::NONE }`.
#[allow(clippy::type_complexity)]
pub struct Hook {
    /// Selects jobs by the fields the feature stored on them.
    pub on: fn(&Entry) -> bool,
    /// Rechecked with every other permission immediately before an effect.
    pub check: Option<fn(&Ctx, &mut Entry) -> Result<()>>,
    /// Runs before a job ends without completing.
    pub failed: Option<fn(&Ctx, &mut Entry) -> Result<()>>,
    /// Creates the next attempt in place of the standard retry.
    pub retry: Option<fn(&Ctx, &Entry) -> Result<Entry>>,
    /// Copies pinned targets from an old job to its standard retry.
    pub carry: Option<fn(&Ctx, &mut Entry, &mut Entry) -> Result<()>>,
    /// Decisions offered in place of `approve` and `edit`. Empty keeps those two.
    pub choices: &'static [&'static str],
    /// Refuses a decision that no longer fits what was shown.
    pub decide: Option<fn(&Ctx, &mut Entry, &Respond) -> Result<()>>,
    /// Runs once an approval is accepted. Unlike [`Hook::decide`] it rechecks nothing first, so a
    /// run whose inputs changed still ends where it always did.
    pub approved: Option<fn(&Ctx, &mut Entry, &Respond) -> Result<()>>,
    /// Replaces the planning phase.
    pub plan: Option<fn(&Ctx, &mut Entry) -> Result<Next>>,
    /// Text the job was started with, added to its attachments.
    pub material: Option<fn(&Ctx, &mut Entry) -> Result<String>>,
    /// Runs a built-in skill that needs no model.
    pub skill: Option<fn(&Ctx, &mut Entry, &Scope, &str) -> Result<Next>>,
    /// Applies an approved proposal in place of saving a page, draft or memory.
    pub apply: Option<&'static Phase>,
    /// Uses a model's reply in place of finishing with it.
    pub reply: Option<fn(&Ctx, &mut Entry, &str) -> Result<()>>,
    /// Added to `Stopped by you.` while a request is already on its way.
    pub stopped: &'static str,
}

impl Hook {
    pub const NONE: Hook = Hook {
        on: |_| false,
        check: None,
        failed: None,
        retry: None,
        carry: None,
        choices: &[],
        decide: None,
        approved: None,
        plan: None,
        material: None,
        skill: None,
        apply: None,
        reply: None,
        stopped: "",
    };
}

pub struct ToolContext {
    pub store: Arc<Store>,
    pub workspace: String,
    pub actor: String,
    pub job: String,
    pub agent: String,
    pub writes: bool,
    /// The person said yes to this very call.
    pub approved: bool,
    /// For a tool with [`Tool::exact`]: the fingerprint of the call that was allowed. The tool
    /// checks it again right before it acts.
    pub pin: Option<String>,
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
    /// What an approval holds for beyond the definition, such as a connection and its sign-in.
    pub bound: String,
    pub run: ToolRun,
    /// The app or computer a call goes to, for the record of actions.
    pub to: String,
    /// Where one call goes, when only its arguments say.
    pub aim: Option<fn(&Value) -> Option<String>>,
    /// An approved call can leave this computer, so it waits a few seconds and can be undone.
    pub outward: bool,
    /// Its result can carry words from elsewhere. Reading it ends what was allowed for the chat.
    pub outside: bool,
    /// Looks at what one call would really do. A tool that has this never runs without a yes,
    /// or a rule, for exactly that.
    pub exact: Option<Look>,
    /// Why one call with these arguments is refused in every mode, when it is.
    pub barred: Option<Barred>,
    /// How risky this very call is, where that depends on what it would do. Without it, the
    /// definition's risk. A call weighed as one that may run alone needs no yes for its [`Exact`].
    pub weigh: Option<Weigh>,
    /// Only fills the card of the request. It runs without a question, one after another in the order
    /// the model gave, and counts as having changed nothing.
    pub drafts: bool,
}

pub type Barred = Arc<dyn Fn(&Value) -> Option<String> + Send + Sync>;

pub type Weigh = Arc<dyn Fn(&Ctx, &Entry, &Value) -> Risk + Send + Sync>;

pub type Look = Arc<dyn Fn(&Ctx, &Entry, &Value) -> Result<Exact> + Send + Sync>;

/// One call, as the person is asked about it.
#[derive(Debug)]
pub struct Exact {
    /// What, where and why, in the person's words.
    pub card: String,
    /// Changes with anything that changes what the call does.
    pub pin: String,
    /// May be allowed for the rest of a chat.
    pub chat: bool,
    /// May be allowed every time: a project script, with the folder and file it covers.
    pub always: Option<(String, String)>,
    /// The script the call runs, when one was found.
    pub script: String,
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
            bound: String::new(),
            to: String::new(),
            aim: None,
            run: Arc::new(move |ctx, input| Box::pin(run(ctx, input))),
            outward: false,
            outside: true,
            exact: None,
            barred: None,
            weigh: None,
            drafts: false,
        }
    }
}

#[derive(Default)]
#[allow(clippy::type_complexity)]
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
    /// Picks the next errand about once a second, when none is out.
    #[allow(clippy::type_complexity)]
    pub errand: Option<fn(&Arc<Store>, &Connection, i64, &mut Memory) -> Result<Option<Errand>>>,
    /// Runs before every commit of a write.
    pub before_commit: Option<fn(&Connection) -> Result<()>>,
    /// Adjusts the workspace snapshot before it is sent to the interface.
    pub present: Option<fn(&Ctx, &mut Vec<Value>) -> Result<()>>,
    pub hooks: &'static [Hook],
    /// Turns a plain sentence into one of the registered commands. The first match wins.
    /// It may also finish the job itself.
    pub literal: Option<fn(&Ctx, &mut Entry, &Entry, &str) -> Result<Option<(&'static str, String)>>>,
    /// Pins the page behind a `page` thread to a new job. Arguments: job, thread, agent, page version.
    pub attach: Option<fn(&Ctx, &mut Entry, &Entry, &Entry, Option<i64>) -> Result<()>>,
    /// A one-line label when this entry waits for a decision by the current member.
    pub needs: Option<fn(&Ctx, &Entry) -> Result<Option<String>>>,
    /// Cards for Needs you that are computed instead of stored.
    pub notices: Option<fn(&Ctx, &[Entry]) -> Result<Vec<Entry>>>,
}

impl Module {
    /// For statics, where `Default` is not available: `Module { name: "jobs", ..Module::NONE }`.
    pub const NONE: Module = Module {
        name: "",
        migrations: &[],
        actions: &[],
        phases: &[],
        commands: &[],
        tools: None,
        tick: None,
        errand: None,
        before_commit: None,
        present: None,
        hooks: &[],
        literal: None,
        attach: None,
        needs: None,
        notices: None,
    };
}

/// Order matters for hooks, ticks and [`Module::literal`]. Page edits come first, then statements,
/// note requests, room requests and plans.
pub static MODULES: &[&Module] = &[
    &crate::jobs::MODULE,
    &crate::actions::MODULE,
    &crate::queueing::MODULE,
    &crate::runner::MODULE,
    &crate::schedule_review::MODULE,
    &crate::schedules::MODULE,
    &crate::watch::MODULE,
    &crate::sleeping::MODULE,
    &crate::calendar_link::MODULE,
    &crate::before_call::MODULE,
    &crate::after_call::MODULE,
    &crate::inbox_marks::MODULE,
    &crate::inbox::MODULE,
    &crate::attention::MODULE,
    &crate::notch::MODULE,
    // The unit tests stand in for the page feature, so theirs attaches first.
    #[cfg(test)]
    &crate::hook_tests::MODULE,
    &crate::page_chats::MODULE,
    &crate::page_folders::MODULE,
    &crate::statements::MODULE,
    &crate::note_requests::MODULE,
    &crate::room_requests::MODULE,
    &crate::invoices::MODULE,
    &crate::meeting_brief::MODULE,
    &crate::mail::MODULE,
    &crate::mail_send::MODULE,
    &crate::computer::MODULE,
    &crate::browser_tools::MODULE,
    &crate::mac_tools::MODULE,
    &crate::todos::MODULE,
    &crate::tasks::MODULE,
    &crate::recap::MODULE,
    &crate::revenue::MODULE,
    &crate::plans::MODULE,
    &crate::agent_run::MODULE,
    &crate::agent_tools::MODULE,
    &crate::screens::MODULE,
    &crate::lead::MODULE,
    &crate::ready::MODULE,
    &crate::apps::MODULE,
    &crate::agents::MODULE,
    &crate::agent_imports::MODULE,
    &crate::discovery::MODULE,
    &crate::room_tasks::MODULE,
    &crate::rooms::MODULE,
    &crate::workflows::MODULE,
    &crate::delegation::MODULE,
    &crate::work_plan::MODULE,
    &crate::authority::MODULE,
    &crate::weighing::MODULE,
    &crate::for_every::MODULE,
    &crate::beside::MODULE,
    &crate::board::MODULE,
    &crate::room_guests::MODULE,
    &crate::room_rules::MODULE,
    &crate::ways::MODULE,
    &crate::brain::MODULE,
    &crate::command_safety::MODULE,
    &crate::brain_draft::MODULE,
    &crate::distill::MODULE,
    &crate::company::MODULE,
    &crate::recall::MODULE,
    &crate::records::MODULE,
    &crate::record_reading::MODULE,
    // After records, so that what was just read is judged.
    &crate::staying::MODULE,
    &crate::forgetting::MODULE,
    &crate::brain_keeping::MODULE,
    // After forgetting, so that the files are written from what is left.
    &crate::brain_files::MODULE,
    &crate::pictures::MODULE,
    &crate::exports::MODULE,
    &crate::first_run::MODULE,
    &crate::folder_output::MODULE,
    &crate::folders::MODULE,
    &crate::browsing::MODULE,
    &crate::imports::MODULE,
    &crate::library::MODULE,
    &crate::local_tools::MODULE,
    &crate::note_checks::MODULE,
    &crate::org::MODULE,
    &crate::outside::MODULE,
    &crate::held_secrets::MODULE,
    &crate::read_markers::MODULE,
    &crate::received::MODULE,
    &crate::sent::MODULE,
    &crate::keep::moving::MODULE,
    &crate::settings::MODULE,
    &crate::site_reader::MODULE,
    &crate::sites::MODULE,
    &crate::skills::MODULE,
    &crate::transcription::MODULE,
    &crate::updates::MODULE,
    &crate::workspaces::MODULE,
    &crate::handover::MODULE,
    &crate::proof::MODULE,
    &crate::sign_in::MODULE,
    &crate::model_status::MODULE,
    &crate::company_limits::MODULE,
    &crate::public_links::MODULE,
    &crate::tenancy::MODULE,
    // After the sign-in: its triggers watch those tables too.
    &crate::keep::server::MODULE,
];

pub fn all() -> impl Iterator<Item = &'static Module> {
    MODULES.iter().copied()
}

pub fn hooks(job: &Entry) -> Vec<&'static Hook> {
    all().flat_map(|m| m.hooks).filter(|hook| (hook.on)(job)).collect()
}

pub fn phase(name: &str) -> Option<&'static Phase> {
    all().flat_map(|m| m.phases).find(|p| p.name == name)
}

pub fn command(name: &str) -> Option<&'static Command> {
    all().flat_map(|m| m.commands).find(|c| c.name == name)
}

/// Decode action input. Unknown and missing fields are refused with 422.
pub fn input<T: DeserializeOwned>(value: Value) -> Result<T> {
    // A list would fill the fields by position.
    valid(!value.is_array(), "Check the required fields and try again.")?;
    serde_json::from_value(value).map_err(|error| Error::new(422, format!("Check the request: {error}.")))
}

pub fn execute(ctx: &Ctx, name: &str, data: Value) -> Result<Value> {
    let action = all().flat_map(|m| m.actions).find(|a| a.name == name);
    let Some(action) = action else { return Err(Error::new(422, "Unknown operation.")) };
    // A workspace that moved away is only read here. It can still be deleted, and what only reads or
    // is the person's own way of looking at it goes on.
    let reads = matches!(name, "workspace.delete" | "today.read" | "today.week" | "today.opened" | "dock.read")
        || (name == "settings" && matches!(data["group"].as_str(), Some("personal" | "member")));
    if !reads {
        crate::keep::moving::writable(ctx.db, &ctx.wid)?;
    }
    let result = (action.run)(ctx, data)?;
    Ok(if result.is_null() { serde_json::json!({}) } else { result })
}
