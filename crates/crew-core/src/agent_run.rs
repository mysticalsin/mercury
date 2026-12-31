//! An agent's own work with tools. The engine's loop runs outside any transaction, and every look
//! at the store and every change goes through a transaction that rechecks the job first.
//!
//! A run that needs the person is saved on the job as `run`, so an approval still fits after a
//! restart. It makes exactly the call that was shown.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use agent_engine::{ASK_USER, Block, SLEEP, RunEvent, Risk, ToolCall, ToolHost, ToolReply, ToolSpec, Transcript, Verdict, ask_user_tool};
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::{authority, own_cards};
use crate::entry::clip;
use crate::fields::parse;
use crate::jobs::{self, Respond, Scope, Target, step, validate_job, waiting};
use crate::model_run::{self, Decision, screened};
use crate::module::{self, Action, Exact, Hook, Module, Next, Phase, Tool, ToolContext, ToolOutput, hooks};
use crate::{Ctx, Entry, Error, Event, Result, Store, agent_tools, approval, apps, computer, now, require, sleeping, uid, valid};

pub static MODULE: Module = Module {
    name: "agent_run",
    actions: &[Action { name: "job.undo", run: undo }],
    hooks: &[Hook {
        on: |job| job.has("run"),
        choices: &["approve", "chat", "always", "edit"],
        approved: Some(approved),
        plan: Some(resume),
        apply: Some(&Phase { name: "", run: |_, ctx, job| hold(ctx, job), done: released }),
        ..Hook::NONE
    }],
    ..Module::NONE
};

/// How long an approved send waits, so that it can be undone.
const HOLD: i64 = 5_000;
const NOTHING_SENT: &str = "Mercury closed before this was sent. Nothing was sent.";
/// Tells this start of Mercury from any other, so that a send that waited across a quit never goes.
static BOOT: LazyLock<String> = LazyLock::new(uid);

/// What a suspended run needs besides the job itself.
#[derive(Serialize, Deserialize)]
struct Saved {
    system: String,
    transcript: Transcript,
}

/// The tools `agent` may use for `job` right now. A tool it could never run is not shown to the model.
pub fn offered(ctx: &Ctx, job: &Entry, agent: &Entry) -> Result<Vec<Tool>> {
    // A feature that reads the reply itself expects one answer, not a run.
    if hooks(job).iter().any(|h| h.reply.is_some()) {
        return Ok(vec![]);
    }
    let mut found = Vec::new();
    for list in module::all().filter_map(|m| m.tools) {
        found.extend(list(ctx, agent, job)?);
    }
    let mut names = HashSet::from([ASK_USER.to_string(), SLEEP.to_string()]);
    // The run that only looks for what there is changes nothing, whatever the agent may do elsewhere.
    let permission = if job.has("batchFind") { "Read only" } else { job.text("permission") };
    found.retain(|tool| {
        !matches!(verdict(permission, tool.spec.risk), Verdict::Refuse(_))
            && names.insert(tool.spec.name.clone())
    });
    Ok(found)
}

/// The same list as the model sees it.
pub fn specs(ctx: &Ctx, job: &Entry, agent: &Entry) -> Result<Vec<ToolSpec>> {
    let mut specs: Vec<ToolSpec> = offered(ctx, job, agent)?.into_iter().map(|tool| tool.spec).collect();
    if !specs.is_empty() {
        specs.push(ask_user_tool());
        if sleeping::may(job) {
            specs.push(sleeping::tool());
        }
    }
    Ok(specs)
}

/// The table under "Agent permissions" in CONTRACTS.md. An unknown setting is the strictest one.
fn verdict(permission: &str, risk: Risk) -> Verdict {
    match (permission, risk) {
        (_, Risk::Read) | ("Just do it", Risk::Write) => Verdict::Run,
        ("Ask me first" | "Just do it", _) => Verdict::Ask,
        _ => Verdict::Refuse("This agent may only read. Say what you would have done instead.".into()),
    }
}

fn risk(ctx: &Ctx, job: &Entry, tool: &Tool, input: &Value) -> Risk {
    tool.weigh.as_ref().map_or(tool.spec.risk, |weigh| weigh(ctx, job, input))
}

/// Keeps the run on the job and shows the call that waits for a decision.
pub fn ask_approval(ctx: &Ctx, job: &mut Entry, call: &ToolCall, system: &str, transcript: Transcript) -> Result<Next> {
    let agent = ctx.get(job.text("agent"), "agent")?;
    let tool = offered(ctx, job, &agent)?.into_iter().find(|tool| tool.spec.name == call.name);
    let tool = tool.ok_or_else(|| Error::new(422, "This tool is no longer available to the agent."))?;
    let exact = look(ctx, job, &tool, &call.input)?;
    // The yes holds for this definition of the tool, and for what the call would do now.
    let to = tool.aim.and_then(|aim| aim(&call.input)).unwrap_or_else(|| tool.to.clone());
    job.set(
        "modelCall",
        json!({"id": call.id, "name": call.name, "pin": promise(&tool, exact.as_ref()), "to": to}),
    );
    let shown = approval::masked(&call.input);
    let secret = shown != call.input
        || exact.as_ref().is_some_and(|e| approval::masked_text(&e.card) != e.card);
    let effect = approval::effect(&call.name, &call.input);
    // What the rules of who decides what look at.
    authority::note(job, &tool, &call.input);
    let ruled = matches!(authority::of_call(ctx, job, &tool, &call.input)?, Some(authority::Goes::To { .. }));
    let offer = computer::may_grant(ctx, job) && !secret;
    // A connected app: only a change inside it that does not send, pay or delete.
    let remember = approval::may_remember(ctx, job, &tool, &call.input);
    let chat = remember || offer && exact.as_ref().is_some_and(|e| e.chat);
    let always = offer && exact.as_ref().is_some_and(|e| e.always.is_some());
    // What Allow all may answer: an ordinary change that is shown whole.
    let bulk = !secret && !ruled && !effect.grave() && tool.spec.risk == Risk::Write && exact.is_none()
        && approval::together(&tool, &call.input);
    // The app's own answer to a change is words from elsewhere too, and it does not end this yes.
    let note = if remember && effect.note.is_empty() {
        "A saved yes covers this same change with other details, but never one that names people or changes who \
         can see something. Allow in this chat lasts until something else is read. The app’s answers to this same \
         change do not end it."
    } else {
        effect.note
    };
    let view = approval::app(&tool).then(|| approval::layout(&shown));
    // Mercury's own changes read like a card, not like a list of fields.
    let own = own_cards::card(&call.name, &shown).filter(|_| exact.is_none() && !approval::app(&tool));
    let editable = own.is_some() && !secret;
    let edit_values = editable.then(|| own_cards::editable_values(&call.name, &call.input)).flatten();
    let (ask, body, fields) = match own {
        Some(card) => (Some(card.ask), Some(card.text), card.fields),
        None => (None, None, Vec::new()),
    };
    let text = body.unwrap_or_else(|| {
        exact.map_or_else(|| written(&shown), |exact| approval::masked_text(&exact.card))
    });
    let label = tool.label;
    let title = ask.clone().unwrap_or_else(|| format!("Allow {}?", label.to_lowercase()));
    let mut proposal = json!({"tool": call.name, "name": label, "text": text, "chat": chat, "always": always, "stop": remember,
        "verb": effect.verb, "note": note, "secret": secret, "bulk": bulk, "view": view, "ask": ask,
        "fields": fields});
    if let Some((edit_title, edit_body)) = edit_values {
        proposal["editable"] = json!(true);
        proposal["title"] = json!(edit_title);
        proposal["body"] = json!(edit_body);
    }
    job.set("proposal", proposal);
    keep(job, system, transcript);
    waiting(ctx, job, "approval", &title)?;
    Ok(Next::Rest)
}

/// Saves a person's edits to an editable Mercury proposal (page, note, task or memory) before approval.
pub(crate) fn edit(ctx: &Ctx, job: &mut Entry, p: &Respond) -> Result<()> {
    require(job.get("proposal")["secret"] != true, 409, approval::SECRET)?;
    require(job.get("proposal")["editable"] == true, 422, "This proposal cannot be edited directly.")?;
    let scope = validate_job(ctx, job)?;
    let mut saved: Saved =
        serde_json::from_value(job.get("run").clone()).map_err(|_| Error::new(422, jobs::UNSUPPORTED))?;
    let call = saved.transcript.pending.first_mut().ok_or_else(|| Error::new(422, jobs::UNSUPPORTED))?;
    valid(job.get("modelCall")["id"] == call.id.as_str(), "This request changed. Review the latest card.")?;
    let (title_key, body_key) = own_cards::editable_keys(&call.name)
        .ok_or_else(|| Error::new(422, "This proposal cannot be edited directly."))?;
    let new_title = p.name.trim();
    let new_body = p.text.as_str();
    valid(!new_title.is_empty() && (call.name == "add_task" || !new_body.trim().is_empty()), "Review the title and contents.")?;
    let fields = call.input.as_object_mut().ok_or_else(|| Error::new(422, jobs::UNSUPPORTED))?;
    fields.insert(title_key.into(), Value::String(new_title.into()));
    if call.name == "add_task" && new_body.trim().is_empty() {
        fields.remove(body_key);
    } else {
        fields.insert(body_key.into(), Value::String(new_body.into()));
    }
    let updated_input = call.input.clone();
    let call_id = call.id.clone();
    let call_name = call.name.clone();
    // Keep the matching assistant tool-use block aligned so later model turns see what was actually saved.
    for msg in saved.transcript.messages.iter_mut().rev() {
        let mut matched = false;
        for block in &mut msg.blocks {
            if let Block::ToolUse { id, input, .. } = block
                && *id == call_id
            {
                *input = updated_input.clone();
                matched = true;
            }
        }
        if matched {
            break;
        }
    }
    let tool = offered(ctx, job, &scope.agent)?
        .into_iter()
        .find(|t| t.spec.name == call_name)
        .ok_or_else(|| Error::new(422, "This tool is no longer available to the agent."))?;
    let shown = approval::masked(&updated_input);
    let secret = shown != updated_input;
    require(!secret, 409, approval::SECRET)?;
    let card = own_cards::card(&call_name, &shown).ok_or_else(|| Error::new(422, jobs::UNSUPPORTED))?;
    authority::note(job, &tool, &updated_input);
    if let Some(Value::Object(proposal)) = job.data.get_mut("proposal") {
        proposal.insert("text".into(), card.text.into());
        proposal.insert("ask".into(), card.ask.clone().into());
        proposal.insert("fields".into(), json!(card.fields));
        proposal.insert("title".into(), new_title.into());
        proposal.insert("body".into(), new_body.into());
    }
    job.set("question", card.ask.as_str());
    job.set("edited", true);
    keep(job, &saved.system, saved.transcript);
    step(job, "Proposal edited. Awaiting a new decision.", "");
    Ok(())
}

fn look(ctx: &Ctx, job: &Entry, tool: &Tool, input: &Value) -> Result<Option<Exact>> {
    tool.exact.as_ref().map(|exact| exact(ctx, job, input)).transpose()
}

/// What a yes is for.
fn promise(tool: &Tool, exact: Option<&Exact>) -> String {
    apps::approval(tool) + exact.map_or("", |exact| exact.pin.as_str())
}

/// Keeps what the person chose beyond "once", and starts the wait of a send.
fn approved(ctx: &Ctx, job: &mut Entry, p: &Respond) -> Result<()> {
    if !job.has("modelCall") {
        return Ok(());
    }
    require(job.get("proposal")["secret"] != true, 409, approval::SECRET)?;
    let agent = ctx.get(job.text("agent"), "agent")?;
    let name = job.get("modelCall")["name"].as_str().unwrap_or("").to_string();
    computer::usable(ctx, &name)?;
    let Some(tool) = offered(ctx, job, &agent)?.into_iter().find(|tool| tool.spec.name == name) else {
        return Ok(());
    };
    if matches!(p.choice.as_str(), "chat" | "always") {
        validate_job(ctx, job)?;
        let saved: Saved =
            serde_json::from_value(job.get("run").clone()).map_err(|_| Error::new(422, jobs::UNSUPPORTED))?;
        let call = saved.transcript.pending.first().ok_or_else(|| Error::new(422, jobs::UNSUPPORTED))?;
        let exact = look(ctx, job, &tool, &call.input)?;
        let seen = job.get("modelCall")["pin"] == promise(&tool, exact.as_ref()).as_str();
        require(seen, 409, "Something changed since this was shown. Choose Allow once to see it again.")?;
        // Kept only once the call starts: Undo, Stop or a quit in between keep nothing.
        let pin = if approval::app(&tool) {
            require(approval::may_remember(ctx, job, &tool, &call.input), 403, "This can only be allowed once.")?;
            approval::kind_key(&tool)
        } else {
            let exact = exact.ok_or_else(|| Error::new(422, "This can only be allowed once."))?;
            computer::may(ctx, job, &exact, &p.choice)?;
            exact.pin
        };
        job.set("grant", json!({"lasts": p.choice, "pin": pin}));
    } else {
        job.remove("grant");
    }
    if tool.outward {
        job.set("sendAt", now() + HOLD).set("sendBoot", BOOT.as_str());
    }
    Ok(())
}

/// An approved send waits here. Stop, Undo or a quit in the meantime means that nothing leaves.
fn hold(ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    if !job.has("sendAt") {
        return resume(ctx, job);
    }
    if job.text("sendBoot") != BOOT.as_str() {
        jobs::finish(ctx, job, "cancelled", NOTHING_SENT)?;
        return Ok(Next::Rest);
    }
    let wait = u64::try_from(job.int("sendAt") - now()).unwrap_or(0).min(HOLD as u64);
    Ok(Next::Spawn(Box::pin(async move {
        tokio::time::sleep(Duration::from_millis(wait)).await;
        Ok(Value::Null)
    })))
}

/// The wait is over. From here on it can no longer be undone.
fn released(ctx: &Ctx, job: &mut Entry, waited: Result<Value>) -> Result<Next> {
    if waited.is_err() {
        jobs::finish(ctx, job, "cancelled", NOTHING_SENT)?;
        return Ok(Next::Rest);
    }
    job.remove("sendAt");
    job.remove("sendBoot");
    resume(ctx, job)
}

/// Takes an approval back while the send still waits. The card returns.
fn undo(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Target = parse(data)?;
    let mut job = ctx.own(&p.id, "job")?;
    let waiting_to_go = job.has("sendAt") && matches!(job.text("status"), "queued" | "running");
    require(waiting_to_go, 409, "It was already sent, or this run has ended.")?;
    for key in ["sendAt", "sendBoot", "claim"] {
        job.remove(key);
    }
    job.remove("grant");
    jobs::record(ctx, &job, "refusal", "taken back")?;
    // The yes no longer stands, so it is not counted.
    let mut decisions = job.items("decisions").to_vec();
    decisions.pop();
    job.set("decisions", decisions);
    job.set("decision", "");
    step(&mut job, "Undone before anything was sent", "");
    let proposal = job.get("proposal");
    let title = proposal["ask"].as_str().map_or_else(
        || format!("Allow {}?", proposal["name"].as_str().unwrap_or("this").to_lowercase()),
        str::to_owned,
    );
    waiting(ctx, &mut job, "approval", &title)?;
    Ok(job.view())
}

pub fn ask_question(
    ctx: &Ctx,
    job: &mut Entry,
    question: &str,
    options: &[String],
    system: &str,
    transcript: Transcript,
) -> Result<Next> {
    keep(job, system, transcript);
    if options.is_empty() {
        job.remove("options");
    } else {
        job.set("options", json!(options));
    }
    waiting(ctx, job, "question", &clip(question, 2000))?;
    Ok(Next::Rest)
}

/// The run keeps what it knows and waits for a time or an event.
pub fn sleep(ctx: &Ctx, job: &mut Entry, input: &Value, system: &str, transcript: Transcript) -> Result<Next> {
    keep(job, system, transcript);
    sleeping::begin(ctx, job, input)?;
    Ok(Next::Rest)
}

fn keep(job: &mut Entry, system: &str, transcript: Transcript) {
    job.set("run", json!(Saved { system: system.into(), transcript }));
}

/// Arguments as a person reads them, complete and in the order the model gave them.
fn written(input: &Value) -> String {
    let plain = |value: &Value| value.as_str().map_or_else(|| format!("{value:#}"), str::to_owned);
    let Some(fields) = input.as_object().filter(|fields| !fields.is_empty()) else { return "No arguments".into() };
    let line = |(name, value): (&String, &Value)| {
        let text = plain(value);
        format!("{name}:{}{text}", if text.contains('\n') { "\n" } else { " " })
    };
    fields.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// Continue after a yes or an answer.
fn resume(ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let scope = validate_job(ctx, job)?;
    let open = agent_tools::notes_open(ctx, job, &scope.agent, scope.room.as_ref());
    valid(open, agent_tools::GONE)?;
    let saved = serde_json::from_value(job.remove("run"));
    let Saved { system, transcript } = saved.map_err(|_| Error::new(422, jobs::UNSUPPORTED))?;
    let call = transcript.pending.first().ok_or_else(|| Error::new(422, jobs::UNSUPPORTED))?;
    // A yes given before commands were switched off ends the run here.
    computer::usable(ctx, &call.name)?;
    let mut approved = None;
    let decision = if call.name == ASK_USER || call.name == SLEEP {
        Decision::Answer(call.id.clone(), job.text("answer").into())
    } else {
        let shown = job.get("modelCall")["id"] == call.id.as_str();
        valid(shown && job.text("decision") == "approved", "Approval required.")?;
        let now = offered(ctx, job, &scope.agent)?.into_iter().find(|tool| tool.spec.name == call.name);
        let seen = job.get("modelCall")["pin"].as_str().map(str::to_owned);
        let changed = match now.zip(seen.as_ref()) {
            // A call that is now refused outright goes on, and the model is told why.
            Some((tool, seen)) => look(ctx, job, &tool, &call.input)
                .is_ok_and(|exact| *seen != promise(&tool, exact.as_ref())),
            None => false,
        };
        // Who decides may have changed since the yes: then the new person is asked.
        let tool = offered(ctx, job, &scope.agent)?.into_iter().find(|tool| tool.spec.name == call.name);
        let uncleared = match tool {
            Some(tool) => !authority::cleared(ctx, job, &tool, &call.input, &call.id)?,
            None => false,
        };
        if changed || uncleared {
            job.remove("modelCall");
            job.set("decision", "").set("phase", "plan");
            let call = call.clone();
            return ask_approval(ctx, job, &call, &system, transcript);
        }
        approved = seen;
        Decision::Approve(call.id.clone())
    };
    // The next call needs a decision of its own.
    job.remove("modelCall");
    // A later question starts a deadline of its own, or none.
    job.remove("askUntil");
    job.set("proposal", Value::Null).set("decision", "").set("phase", "plan");
    let mut next = model_run::ask(ctx, job, &scope, system, transcript, Some(decision))?;
    if let Next::Model(ask) = &mut next {
        ask.approved = approved;
    }
    Ok(next)
}

/// Gives the engine the tools of one job.
#[derive(Clone)]
pub struct Host {
    pub store: Arc<Store>,
    pub workspace: String,
    pub owner: String,
    pub job: String,
    pub tools: Vec<ToolSpec>,
    pub cancel: CancellationToken,
    /// The call the person said yes to, with the definition they saw. Spent on first use.
    pub approved: Arc<Mutex<Option<(String, String)>>>,
    /// The run's model, for its helpers. A helper has none, so it starts no helpers.
    pub model: Option<crate::delegation::Model>,
    /// Stands before the steps of a helper.
    pub prefix: String,
    /// The job is in a room with other people.
    pub shared: bool,
}

impl Host {
    /// Reads or writes as the job's owner while the job is still running with unchanged settings.
    pub(crate) async fn with_job<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Ctx, &mut Entry, &Scope) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        within(self.store.clone(), self.workspace.clone(), self.owner.clone(), self.job.clone(), f).await
    }

    async fn find(&self, name: &str) -> Result<Tool> {
        let name = name.to_string();
        self.with_job(move |ctx, job, scope| {
            let found = offered(ctx, job, &scope.agent)?.into_iter().find(|tool| tool.spec.name == name);
            found.ok_or_else(|| Error::new(422, "This tool is no longer available."))
        })
        .await
    }

    async fn make(&self, call: &ToolCall) -> Result<ToolReply> {
        let tool = self.find(&call.name).await?;
        let approved = self.approved.lock().unwrap_or_else(|held| held.into_inner()).take_if(|(id, _)| *id == call.id);
        let (seen, shown) = (approved.map(|(_, seen)| seen), tool.clone());
        let approved = seen.is_some();
        let (input, id) = (call.input.clone(), call.id.clone());
        // The last look before the effect: what was allowed, by a yes or a rule, and what the
        // call reads from elsewhere.
        let (pin, weight, lasts) = self
            .with_job(move |ctx, job, _| {
                let exact = look(ctx, job, &shown, &input)?;
                let now = promise(&shown, exact.as_ref());
                let weight = risk(ctx, job, &shown, &input);
                let free = shown.weigh.is_some() && matches!(verdict(job.text("permission"), weight), Verdict::Run);
                require(seen.as_ref().is_none_or(|seen| *seen == now), 409, apps::CHANGED)?;
                if let Some(exact) = &exact {
                    let allowed = seen.is_some() || free || computer::covers(ctx, job, exact)?;
                    require(allowed, 409, "This changed since it was allowed. Call it again to ask the person.")?;
                }
                let pin = exact.map(|exact| exact.pin);
                let (mut kind, mut lasts) = (None, None);
                if approval::app(&shown) {
                    let level = verdict(job.text("permission"), weight);
                    let judged = approval::judge(ctx, job, &shown, &input, level)?;
                    // A yes covers asking, never a refusal.
                    if let Verdict::Refuse(why) = &judged {
                        return Err(Error::new(409, why.clone()));
                    }
                    let allowed = seen.is_some() || judged == Verdict::Run;
                    require(allowed, 409, "This changed since it was allowed. Call it again to ask the person.")?;
                    // The limit is checked here, where the effect happens.
                    let cleared = authority::cleared(ctx, job, &shown, &input, &id)?;
                    require(cleared, 409, "Somebody else has to say yes to this now. Call it again to ask them.")?;
                    if seen.is_some() && job.get("grant")["pin"] == approval::kind_key(&shown).as_str() {
                        lasts = job.remove("grant")["lasts"].as_str().map(str::to_owned);
                    }
                    kind = Some(approval::kind_key(&shown));
                }
                if shown.outside {
                    computer::outside(ctx, job, pin.as_deref().or(kind.as_deref()))?;
                    job.set("readOutside", true);
                    crate::command_safety::mark_tainted(job, "tool");
                }
                // The line the running reply shows before its first step is done.
                if !job.has("about") {
                    job.set("about", shown.label.as_str());
                }
                ctx.save(job)?;
                Ok((pin, weight, lasts))
            })
            .await?;
        let agent = self.with_job(|_, _, scope| Ok(scope.agent.id.clone())).await?;
        let context = ToolContext {
            store: self.store.clone(),
            workspace: self.workspace.clone(),
            actor: self.owner.clone(),
            job: self.job.clone(),
            agent,
            writes: weight != Risk::Read && !tool.drafts,
            approved,
            pin,
        };
        let started = now();
        let made = match call.name == crate::delegation::HELPERS {
            true => crate::delegation::helpers(self, &call.input, &self.cancel).await,
            false => (tool.run)(context, call.input.clone()).await,
        };
        let ToolOutput { text, citations, artifacts } = made?;
        // A standing yes is kept only for a change that went through.
        if let Some(lasts) = lasts {
            let (tool, input) = (tool.clone(), call.input.clone());
            self.with_job(move |ctx, job, _| {
                if approval::may_remember(ctx, job, &tool, &input) {
                    approval::remember(ctx, job, &tool, &input, &lasts)?;
                }
                Ok(())
            })
            .await?;
        }
        let took = now() - started;
        // Words from files, apps or the computer. A browser notes the websites it reads itself.
        let private = tool.outside && tool.weigh.is_none();
        let mut removed = 0;
        let content = screened(&text, &mut removed);
        let label = format!("{}{}", self.prefix, tool.label);
        self.with_job(move |ctx, job, _| {
            job.push("steps", json!({"at": now(), "text": label, "tool": "Tool", "took": took}));
            if private {
                job.set("readPrivate", true);
            }
            for citation in citations {
                if !job.items("citations").iter().any(|known| known["id"] == citation["id"]) {
                    job.push("citations", citation);
                }
            }
            if let Some(id) = artifacts.last() {
                let item = ctx.get(id, "artifact")?;
                job.set("output", item.id).set("outputVersion", item.version);
            }
            if removed > 0 {
                step(job, &format!("Kept {removed} unsafe passage{} out", if removed == 1 { "" } else { "s" }), "Safety");
            }
            ctx.save(job)
        })
        .await?;
        Ok(ToolReply { content, is_error: false })
    }
}

/// One transaction as the job's owner. Refused once the job was stopped or its inputs changed, so
/// nothing takes effect late.
async fn within<T: Send + 'static>(
    store: Arc<Store>,
    workspace: String,
    actor: String,
    job: String,
    f: impl FnOnce(&Ctx, &mut Entry, &Scope) -> Result<T> + Send + 'static,
) -> Result<T> {
    let work = move || {
        store.edit(&workspace, &actor, |ctx| {
            let mut job = ctx.own(&job, "job")?;
            require(job.text("status") == "running", 409, "This run has ended.")?;
            let scope = validate_job(ctx, &mut job)?;
            f(ctx, &mut job, &scope)
        })
    };
    let done = tokio::task::spawn_blocking(work).await;
    done.unwrap_or_else(|_| Err(Error::new(500, "The local tool could not complete this request.")))
}

impl ToolContext {
    /// The only way a tool reads or changes the workspace. See [`within`]. A change and the note on
    /// the job that something was changed are saved together.
    pub async fn edit<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Ctx, &mut Entry, &Scope) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let writes = self.writes;
        let work = move |ctx: &Ctx, job: &mut Entry, scope: &Scope| {
            let done = f(ctx, job, scope)?;
            if writes && !job.has("acted") {
                job.set("acted", true);
                ctx.save(job)?;
            }
            Ok(done)
        };
        within(self.store.clone(), self.workspace.clone(), self.actor.clone(), self.job.clone(), work).await
    }

    /// [`Self::edit`] for what has to be on record before a change is made. It does not count as a
    /// change that the run made.
    pub async fn announce<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Ctx, &mut Entry, &Scope) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        within(self.store.clone(), self.workspace.clone(), self.actor.clone(), self.job.clone(), f).await
    }
}

impl Host {
    /// Collects the words of the reply, and writes them down a few times a second.
    fn keep(&self, words: &str) {
        let due = {
            let mut replies = self.store.config.partial.lock().expect("partial");
            let (said, saved) = replies.entry(self.job.clone()).or_default();
            said.push_str(words);
            let due = now() - *saved >= 250;
            due.then(|| {
                *saved = now();
                said.clone()
            })
        };
        if let Some(said) = due
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let (store, job) = (self.store.clone(), self.job.clone());
            runtime.spawn_blocking(move || store.keep_partial(&job, &said));
        }
    }
}

#[async_trait::async_trait]
impl ToolHost for Host {
    fn tools(&self) -> Vec<ToolSpec> {
        self.tools.clone()
    }

    async fn judge(&self, call: &ToolCall) -> Verdict {
        let (name, input) = (call.name.clone(), call.input.clone());
        let judged = self.with_job(move |ctx, job, scope| {
            let tools = offered(ctx, job, &scope.agent)?;
            let tool = tools.iter().find(|tool| tool.spec.name == name);
            let tool = tool.ok_or_else(|| Error::new(422, "This tool is no longer available."))?;
            let verdict = verdict(job.text("permission"), risk(ctx, job, tool, &input));
            if matches!(verdict, Verdict::Refuse(_)) {
                return Ok(verdict);
            }
            if let Some(why) = own_cards::unknown(&tool.spec.name, &tool.spec.input_schema, &input) {
                return Ok(Verdict::Refuse(why));
            }
            if let Some(why) = tool.barred.as_ref().and_then(|barred| barred(&input)) {
                return Ok(Verdict::Refuse(why));
            }
            if tool.drafts {
                return Ok(Verdict::Run);
            }
            match look(ctx, job, tool, &input) {
                Ok(Some(exact)) if computer::covers(ctx, job, &exact)? => Ok(Verdict::Run),
                Ok(_) if approval::app(tool) => {
                    let judged = approval::judge(ctx, job, tool, &input, verdict)?;
                    if let Verdict::Refuse(why) = &judged {
                        approval::refused(job, why, &tool.label, "limit");
                        approval::undone(job, &tool.label, &tool.to, "repeat");
                        ctx.save(job)?;
                    }
                    Ok(judged)
                }
                Ok(_) => Ok(verdict),
                // Refused in every mode, and the step says why.
                Err(error) => {
                    approval::refused(job, &error.message, &tool.label, "limit");
                    if tool.spec.risk != Risk::Read {
                        let why = if error.message == approval::ALREADY { "repeat" } else { "limit" };
                        approval::undone(job, &tool.label, &tool.to, why);
                    }
                    ctx.save(job)?;
                    Ok(Verdict::Refuse(error.message))
                }
            }
        });
        judged.await.unwrap_or_else(|error| Verdict::Refuse(error.message))
    }

    async fn call(&self, call: &ToolCall, cancel: &CancellationToken) -> ToolReply {
        let work: BoxFuture<Result<ToolReply>> = Box::pin(self.make(call));
        let made = tokio::select! {
            biased;
            () = cancel.cancelled() => Err(Error::new(409, "This run has ended.")),
            made = work => made,
        };
        match made {
            Ok(reply) => reply,
            Err(error) => {
                let message = screened(&error.message, &mut 0);
                let text = format!("A tool did not work: {}", clip(&message, 300));
                let failed = self.find(&call.name).await.ok().filter(|tool| tool.spec.risk != Risk::Read);
                let input = approval::sent_key(&call.input);
                // The run may be over. Then there is nothing to add this to.
                let _ = self
                    .with_job(move |ctx, job, _| {
                        approval::refused(job, &text, "Tool", "failed");
                        // A call that left has a line of its own that says how it ended.
                        let left = job.items("sent").iter().any(|sent| sent["args"] == input.as_str());
                        if let Some(tool) = failed.filter(|_| !left) {
                            approval::undone(job, &tool.label, &tool.to, "failed");
                        }
                        ctx.save(job)
                    })
                    .await;
                ToolReply { content: message, is_error: true }
            }
        }
    }

    fn event(&self, event: RunEvent) {
        let RunEvent::Delta(delta) = event else { return };
        if self.cancel.is_cancelled() {
            return;
        }
        let (thinking, text) = match delta {
            agent_engine::Delta::Text(text) => (false, text),
            agent_engine::Delta::Thinking(text) => (true, text),
        };
        if !thinking {
            self.keep(&text);
        }
        let (workspace, owner, job) = (self.workspace.clone(), self.owner.clone(), self.job.clone());
        // Nobody has to be watching.
        let _ = self.store.events.send(Event::Delta { workspace, owner, job, shared: self.shared, thinking, text });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_follow_the_contract() {
        let refused = |v: Verdict| matches!(v, Verdict::Refuse(_));
        for permission in ["Read only", "Ask me first", "Just do it", "", "something else"] {
            assert_eq!(verdict(permission, Risk::Read), Verdict::Run);
        }
        for permission in ["Read only", "", "something else"] {
            assert!(refused(verdict(permission, Risk::Write)) && refused(verdict(permission, Risk::High)));
        }
        assert_eq!(verdict("Ask me first", Risk::Write), Verdict::Ask);
        assert_eq!(verdict("Ask me first", Risk::High), Verdict::Ask);
        assert_eq!(verdict("Just do it", Risk::Write), Verdict::Run);
        assert_eq!(verdict("Just do it", Risk::High), Verdict::Ask);
    }

    #[test]
    fn arguments_are_shown_whole() {
        let input = json!({"name": "Plan", "text": "One\nTwo", "count": 2});
        assert_eq!(written(&input), "name: Plan\ntext:\nOne\nTwo\ncount: 2");
        assert_eq!(written(&json!({})), "No arguments");
    }
}
