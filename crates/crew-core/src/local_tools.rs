//! Private, operator-enabled local tool lists and single-use reviewed calls.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::fields::{Edit, Id, Line, Text, Version, parse};
use crate::jobs::{self, Respond, Send, Submit, step, validate_job};
use crate::module::{Action, Hook, Module, Next, Phase};
use crate::store::{Ctx, Store, now};
use crate::{Entry, Error, Result, allow, computer, require, tool_protocol, valid, worker};

const INTERRUPTED: &str = "The local read was interrupted. Review and retry.";

pub static MODULE: Module = Module {
    name: "local_tools",
    actions: &[
        Action { name: "tool.review", run: |c, v| Ok(propose(c, &parse(v)?, "")?.view()) },
        Action { name: "tool.switch", run: |c, v| Ok(switch(c, parse(v)?)?.view()) },
        Action { name: "tool.disconnect", run: |c, v| disconnect(c, parse(v)?).map(|()| Value::Null) },
    ],
    present: Some(|ctx, items| {
        for item in items.iter_mut().filter(|item| item["kind"] == "toolServer") {
            let url = item["url"].as_str().unwrap_or("");
            let enabled = ctx.config.tool_addresses().iter().any(|u| u == url);
            item["available"] = (enabled && ctx.config.at_desk(&ctx.actor)).into();
        }
        Ok(())
    }),
    hooks: &[Hook {
        on: is_call,
        retry: Some(|ctx, job| propose(ctx, &stored(job)?, &job.id)),
        decide: Some(decide),
        // A model, schedule or typed command never plans a reviewed call.
        plan: Some(|_, _| Err(Error::new(422, "Review and approve the tool request first."))),
        apply: Some(&Phase { name: "", run: read, done: received }),
        stopped: "A request already sent to the local server may still finish.",
        ..Hook::NONE
    }],
    ..Module::NONE
};

/// A job made by [`propose`]. A model's own tool approval is in `modelCall`.
pub fn is_call(job: &Entry) -> bool {
    job.has("toolCall")
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connect {
    pub name: Text<1, 80>,
    pub url: Text<1, 255>,
}

/// A new service, or a fresh look at one the person already connected.
#[derive(Clone, Debug)]
pub enum Listing {
    Connect(Connect),
    Refresh { id: String, version: i64 },
}

fn permit(ctx: &Ctx, url: &str) -> Result<()> {
    tool_protocol::allowed(&ctx.config.tool_addresses(), url)?;
    require(ctx.config.at_desk(&ctx.actor), 403, "This local service belongs to a different operator.")
}

/// The address to read, once this member may do so. Discovery happens outside any transaction,
/// and [`publish`] checks all of this again.
pub fn plan(ctx: &Ctx, listing: &Listing) -> Result<String> {
    let url = match listing {
        Listing::Refresh { id, version } => ctx.own_at(id, "toolServer", *version)?.text("url").to_string(),
        Listing::Connect(new) => {
            let current = ctx.all("toolServer")?;
            valid(current.len() < 12, "Disconnect a service before adding another.")?;
            let name = new.name.to_lowercase();
            let taken = current.iter().any(|s| s.text("url") == &*new.url || s.text("name").to_lowercase() == name);
            valid(!taken, "Choose a different name and address.")?;
            new.url.to_string()
        }
    };
    permit(ctx, &url)?;
    Ok(url)
}

/// Stores what discovery found. A failed refresh is kept on the record, a failed connect is not.
pub fn publish(ctx: &Ctx, listing: &Listing, found: Result<Vec<Value>>) -> Result<Entry> {
    plan(ctx, listing)?;
    match listing {
        Listing::Connect(new) => {
            let data = json!({"name": new.name, "url": new.url, "checked": now(), "enabled": [],
                "tools": found?, "failure": ""});
            ctx.create("toolServer", data, "private")
        }
        Listing::Refresh { id, version } => {
            let mut server = ctx.own_at(id, "toolServer", *version)?;
            let (specs, failure) = match found {
                Ok(specs) => (specs, String::new()),
                Err(error) => (Vec::new(), error.message),
            };
            invalidate(ctx, &server)?;
            // Never re-enable a changed or newly discovered tool by name alone.
            let kept = |spec: &&Value| {
                server.items("tools").contains(spec) && server.contains("enabled", spec["name"].as_str().unwrap_or(""))
            };
            let enabled: Vec<Value> = specs.iter().filter(kept).map(|spec| spec["name"].clone()).collect();
            server.update(json!({"tools": specs, "enabled": enabled, "failure": failure, "checked": now()}));
            ctx.save(&mut server)?;
            Ok(server)
        }
    }
}

/// [`plan`], discovery and [`publish`] for one member. No database lock spans discovery.
pub async fn catalog(store: Arc<Store>, workspace: String, actor: String, listing: Listing) -> Result<Entry> {
    let (first, space, who, wanted) = (store.clone(), workspace.clone(), actor.clone(), listing.clone());
    let url = blocking(move || first.view(&space, &who, |ctx| plan(ctx, &wanted))).await?;
    let found = tool_protocol::list(&store.config.tool_addresses(), &url).await;
    blocking(move || store.edit(&workspace, &actor, |ctx| publish(ctx, &listing, found))).await
}

async fn blocking<T: std::marker::Send + 'static>(
    work: impl FnOnce() -> Result<T> + std::marker::Send + 'static,
) -> Result<T> {
    let done = tokio::task::spawn_blocking(work).await;
    done.unwrap_or_else(|_| Err(Error::new(500, "Something went wrong. Try again.")))
}

fn invalidate(ctx: &Ctx, server: &Entry) -> Result<()> {
    for mut job in ctx.all("job")? {
        if job.get("toolCall")["id"] == server.id.as_str() {
            jobs::interrupt(ctx, &mut job, "The local service changed. Any request already sent may still finish.")?;
        }
    }
    Ok(())
}

/// The connected service and one of its supported tools.
fn current(ctx: &Ctx, id: &str, version: i64, name: &str) -> Result<(Entry, Value)> {
    let server = ctx.own_at(id, "toolServer", version)?;
    permit(ctx, server.text("url"))?;
    valid(!server.has("failure"), "Refresh tools to check this connection first.")?;
    let spec = server.items("tools").iter().find(|spec| spec["name"] == name);
    let spec = spec.filter(|spec| spec["unavailable"] == "").cloned();
    let spec = spec.ok_or_else(|| Error::new(422, "Only supported read-only tools can be chosen."))?;
    Ok((server, spec))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Toggle {
    id: Id,
    version: Version,
    name: Line,
    enabled: bool,
}

fn switch(ctx: &Ctx, p: Toggle) -> Result<Entry> {
    let (mut server, _) = current(ctx, &p.id, p.version.0, &p.name)?;
    if server.contains("enabled", &p.name) == p.enabled {
        return Ok(server);
    }
    let mut enabled = server.strings("enabled");
    if p.enabled {
        enabled.push(p.name.into_string());
    } else {
        enabled.retain(|name| *name != *p.name);
    }
    server.set("enabled", enabled);
    invalidate(ctx, &server)?;
    ctx.save(&mut server)?;
    Ok(server)
}

fn disconnect(ctx: &Ctx, p: Edit) -> Result<()> {
    let server = ctx.own_at(&p.id, "toolServer", p.version.0)?;
    invalidate(ctx, &server)?;
    ctx.delete(&server)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolCall {
    id: Id,
    version: Version,
    name: Line,
    thread: Line,
    #[serde(default)]
    arguments: Map<String, Value>,
}

impl ToolCall {
    fn record(&self) -> Value {
        json!({"id": self.id, "version": self.version.0, "name": self.name, "thread": self.thread,
            "arguments": self.arguments})
    }
}

fn stored(job: &Entry) -> Result<ToolCall> {
    parse(job.get("toolCall").clone())
}

/// Everything a call needs, and the arguments as they are shown.
fn check_call(ctx: &Ctx, p: &ToolCall) -> Result<(Entry, Value, String)> {
    valid(p.arguments.len() <= 18, "Only listed fields can be sent to a tool.")?;
    let (server, spec) = current(ctx, &p.id, p.version.0, &p.name)?;
    valid(server.contains("enabled", &p.name), "Turn on this read tool in Connections first.")?;
    let thread = ctx.get(&p.thread, "thread")?;
    allow(thread.owner == ctx.actor)?;
    let private = thread.scope == "private" && thread.text("type") != "page";
    valid(private && !thread.has("room") && !thread.has("closed"), "Use your own open chat outside a room.")?;
    let agent = ctx.own(thread.text("target"), "agent")?;
    valid(agent.text("permission") != "Read only", "This agent cannot use a local server in Read only mode.")?;
    let text = tool_protocol::validate_args(&spec, &p.arguments)?;
    Ok((server, spec, text))
}

fn propose(ctx: &Ctx, p: &ToolCall, retry: &str) -> Result<Entry> {
    let (server, spec, text) = check_call(ctx, p)?;
    let name = spec["name"].as_str().unwrap_or("");
    let label = format!("{} · {name}", server.text("name"));
    let send = Send { thread: p.thread.to_string(), prompt: format!("Use {label}"), ..Send::default() };
    let mut attempt = jobs::submit(ctx, send, Submit { retry: retry.into(), ..Submit::default() })?;
    // Enter review in the same transaction. A model, schedule or typed command cannot consent to
    // a call, even when the agent uses Just do it.
    let shown = format!("{}\n{}\n{text}", server.text("url"), &*p.name);
    attempt.update(json!({"status": "waiting", "wait": "approval", "model": jobs::LOCAL, "toolCall": p.record(),
        "question": format!("Allow {name} once?"), "proposal": {"tool": "MCP", "name": label, "text": shown}}));
    step(&mut attempt, "Only the listed arguments will leave this chat. Waiting for your approval.", "MCP");
    ctx.save(&mut attempt)?;
    Ok(attempt)
}

fn decide(ctx: &Ctx, job: &mut Entry, p: &Respond) -> Result<()> {
    valid(p.choice == "approve", "Decline first and review a new tool request to change the arguments.")?;
    check_call(ctx, &stored(job)?)?;
    Ok(())
}

fn checked_request(ctx: &Ctx, job: &mut Entry) -> Result<tool_protocol::Call> {
    let approved = job.text("decision") == "approved" && job.text("phase") == "apply" && job.text("status") == "running";
    valid(approved, "Review and approve the tool request first.")?;
    validate_job(ctx, job)?;
    let p = stored(job)?;
    let (server, spec, _) = check_call(ctx, &p)?;
    let direct = job.text("thread") == &*p.thread && !job.has("schedule") && !job.has("parentJob");
    valid(direct, "Use a private chat to review a tool request.")?;
    Ok(tool_protocol::Call {
        url: server.text("url").into(),
        name: p.name.into_string(),
        spec,
        arguments: p.arguments,
    })
}

/// Sends the approved call, checking the approval again around discovery.
fn read(store: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let request = checked_request(ctx, job)?;
    step(job, "Checking tool details before one local read", "MCP");
    let (store, workspace, actor, id) = (store.clone(), ctx.wid.clone(), ctx.actor.clone(), job.id.clone());
    Ok(Next::Spawn(Box::pin(async move {
        let shown = request.clone();
        let (view, urls) = (store.clone(), store.config.clone());
        let still_approved = move || -> futures::future::BoxFuture<'static, Result<bool>> {
            let (store, workspace, actor, id) = (view.clone(), workspace.clone(), actor.clone(), id.clone());
            let shown = shown.clone();
            Box::pin(blocking(move || {
                store.view(&workspace, &actor, |ctx| {
                    let mut job = ctx.own(&id, "job")?;
                    Ok(job.has("claim") && checked_request(ctx, &mut job)? == shown)
                })
            }))
        };
        let text = tool_protocol::call(&urls.tool_addresses(), &request, still_approved).await?;
        Ok(json!(text))
    })))
}

fn received(ctx: &Ctx, job: &mut Entry, result: Result<Value>) -> Result<Next> {
    let reply = match result {
        Err(error) if error.message == worker::INTERRUPTED => return Err(Error::new(409, INTERRUPTED)),
        other => other?,
    };
    checked_request(ctx, job)?;
    let text = reply.as_str().ok_or_else(|| Error::new(409, INTERRUPTED))?;
    computer::outside(ctx, job, None)?;
    crate::command_safety::mark_tainted(job, "mcp");
    step(job, "Received a text result", "MCP");
    jobs::finish(ctx, job, "completed", text)?;
    Ok(Next::Rest)
}
