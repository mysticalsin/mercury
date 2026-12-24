//! One decision, well put: what a card that the rules of who decides what are about says besides
//! the call itself. The words of the agent that asks, and, when the person presses for it, what
//! other agents say for and against, each under their own name. The other agents get only what the
//! card shows, are offered no tools and decide nothing. A rule for next time is offered only where
//! it would really let this agent go ahead.

use agent_engine::{Block, Role, Transcript};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::agent_tools::Locks;
use crate::entry::clip;
use crate::jobs::{self, LOCAL, Send, Submit, submit};
use crate::module::{Action, Module};
use crate::{Ctx, Entry, Result, agents, authority, fields, history, stale, valid};

/// Two views are enough to weigh, and each costs a model's answer.
const ASKED: usize = 2;

pub static MODULE: Module = Module {
    name: "weighing",
    actions: &[Action { name: "decision.ask", run: |c, v| ask(c, fields::parse(v)?) }],
    present: Some(|ctx, items| present(ctx, items)),
    ..Module::NONE
};

fn call(job: &Entry) -> &str {
    job.get("modelCall")["id"].as_str().unwrap_or("")
}

/// Who would be asked: up to two other agents this person has, the lead first and then one with a
/// model that neither the asker nor the first one runs on.
fn others(ctx: &Ctx, job: &Entry) -> Result<Vec<Entry>> {
    let mut found = Vec::new();
    for agent in ctx.all("agent")? {
        let model = agent.text("model");
        let usable = agent.id != job.text("agent")
            && (agent.owner == ctx.actor || agent.scope == "workspace")
            && ctx.visible(&agent)?
            && !agent.has("archived")
            && model != LOCAL
            && ctx.config.may_run(model);
        // Somebody else's run is shown as its card shows it. One's own may rest on notes and files.
        if usable && (job.owner != ctx.actor || history::may_receive(ctx, job, &agent, None)?) {
            found.push(agent);
        }
    }
    found.sort_by_key(|agent| (!agent.has("lead"), agent.text("model") == job.text("model")));
    let mut chosen: Vec<Entry> = Vec::new();
    while chosen.len() < ASKED && !found.is_empty() {
        let new = found.iter().position(|a| chosen.iter().all(|c| c.text("model") != a.text("model")));
        chosen.push(found.remove(new.unwrap_or(0)));
    }
    Ok(chosen)
}

/// The runs that were asked about the call that waits now.
fn opinions(ctx: &Ctx, job: &Entry) -> Result<Vec<Entry>> {
    ctx.select(
        "workspace=?1 AND kind='job' AND owner=?2 AND json_extract(data,'$.opinionOn')=?3 \
         AND json_extract(data,'$.opinionCall')=?4 ORDER BY rowid",
        rusqlite::params![ctx.wid, ctx.actor, job.id, call(job)],
    )
}

/// A view that was asked for and never came.
fn failed(run: &Entry) -> bool {
    !jobs::is_active(run) && run.text("status") != "completed"
}

/// `for`, `against` or `unclear`, and the words after it. "For now I would not" is a sentence, not a
/// yes: the first word counts in capitals, or when it stands by itself.
fn stance(reply: &str) -> (&'static str, &str) {
    let reply = reply.trim().trim_start_matches(['*', '#', ' ']);
    let end = reply.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(reply.len());
    let (first, rest) = reply.split_at(end);
    let alone = rest.is_empty() || rest.starts_with([':', '.', ',', ';', '!', '*', '\n', '\r']) || rest.starts_with(" -");
    if !alone && first != first.to_ascii_uppercase() {
        return ("unclear", reply);
    }
    let rest = rest.trim_start_matches(['*', ':', '.', ',', '-', ' ', '\n']);
    match first.to_ascii_uppercase().as_str() {
        "FOR" => ("for", rest),
        "AGAINST" => ("against", rest),
        _ => ("unclear", reply),
    }
}

/// What all who answered say, and nothing while somebody still has to.
fn agreed(views: &[Value], waiting: usize) -> String {
    if views.is_empty() || waiting > 0 || views.iter().any(|view| view["stance"] == "unclear") {
        return String::new();
    }
    let names: Vec<&str> = views.iter().filter_map(|view| view["who"].as_str()).collect();
    let names = names.join(" and ");
    if views.iter().all(|view| view["stance"] == "for") {
        format!("{names} would say yes.")
    } else if views.iter().all(|view| view["stance"] == "against") {
        format!("{names} would say no.")
    } else {
        "They do not agree.".into()
    }
}

/// What the agent said in the turn that made the call.
fn said(job: &Entry) -> String {
    let transcript = serde_json::from_value::<Transcript>(job.get("run")["transcript"].clone());
    let Ok(transcript) = transcript else { return String::new() };
    let Some(turn) = transcript.messages.iter().rev().find(|message| message.role == Role::Assistant) else {
        return String::new();
    };
    let words: Vec<&str> = turn
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Text { text } => Some(text.trim()),
            _ => None,
        })
        .collect();
    clip(words.join(" ").trim(), 600)
}

/// A rule that would let this agent go ahead the next time: only for one kind with a size that was
/// read, a change that does not ask at every level anyway, and an agent that is on Just do it.
fn may(ctx: &Ctx, job: &Entry) -> Result<Value> {
    let [item] = job.items("ruled") else { return Ok(Value::Null) };
    let Some(agent) = ctx.load(job.text("agent"))? else { return Ok(Value::Null) };
    let kind = item["of"].as_str().unwrap_or("");
    let unit = item["unit"].as_str().unwrap_or("");
    let own = ctx.admin
        && item["alone"] == true
        && !authority::PEOPLE_ONLY.contains(&kind)
        && job.text("permission") == "Just do it"
        && agent.text("permission") == "Just do it"
        && ctx.visible(&agent)?;
    let figure = item["figure"].as_f64().filter(|_| own && !unit.is_empty());
    Ok(figure.map_or(Value::Null, |limit| {
        json!({"of": kind, "limit": limit, "unit": unit, "agent": agent.id, "name": agent.text("name")})
    }))
}

/// Adds what there is to weigh to the person's own waiting cards and to those a rule gave them.
fn present(ctx: &Ctx, items: &mut [Value]) -> Result<()> {
    let locks = Locks::new(ctx.config);
    for item in items.iter_mut() {
        let colleague = item["kind"] == "decision";
        let own = item["kind"] == "job"
            && item["status"] == "waiting"
            && item["wait"] == "approval"
            && item["owner"] == ctx.actor.as_str()
            && !item["ruled"].is_null();
        if !own && !colleague {
            continue;
        }
        let id = item[if colleague { "job" } else { "id" }].as_str().unwrap_or("");
        let Some(job) = ctx.load(id)? else { continue };
        // A card that shows no request came from something its owner keeps private.
        let private = colleague && (item["hidden"] == true || item["asked"] == "");
        let (mut views, mut waiting) = (Vec::new(), Vec::new());
        // This reads the stored runs, so what a locked note keeps off a card is kept off here too.
        let kept = locks.hidden(&job.owner, &job.data).is_some();
        let asked = if kept { Vec::new() } else { opinions(ctx, &job)? };
        for run in &asked {
            let who = run.text("agentName");
            if jobs::is_active(run) {
                waiting.push(who.to_string());
                continue;
            }
            let (stance, words) = if let Some(why) = locks.hidden(&run.owner, &run.data) {
                ("unclear", why)
            } else if failed(run) {
                ("unclear", "Did not answer.")
            } else {
                stance(run.text("result"))
            };
            views.push(json!({"who": who, "stance": stance, "text": clip(words, 600), "job": run.id}));
        }
        let secret = item["secret"] == true || item["proposal"]["secret"] == true;
        let can = asked.iter().all(failed) && !kept && !secret && item["hidden"] != true;
        let ask: Vec<String> = if can {
            others(ctx, &job)?.iter().map(|agent| agent.text("name").to_string()).collect()
        } else {
            Vec::new()
        };
        let suggestion = agreed(&views, waiting.len());
        item["weigh"] = json!({
            "words": if private || kept { String::new() } else { said(&job) }, "views": views, "waiting": waiting,
            "suggestion": suggestion, "ask": ask, "may": may(ctx, &job)?,
        });
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    id: fields::Line,
    version: i64,
}

/// "Ask them". The answers are runs of the person who pressed, in their own chats.
fn ask(ctx: &Ctx, p: Ask) -> Result<Value> {
    let gone = "This request isn’t waiting for you.";
    let job = ctx.load(&p.id)?.filter(|job| job.kind == "job");
    let job = match job {
        Some(job) if authority::concerns(ctx, &job)? => job,
        _ => return Err(crate::Error::new(404, gone)),
    };
    if job.version != p.version {
        return stale();
    }
    let earlier = opinions(ctx, &job)?;
    valid(earlier.iter().all(failed), "They were already asked.")?;
    let proposal = job.get("proposal");
    let hidden = Locks::new(ctx.config).hidden(&job.owner, &job.data).is_some();
    valid(!hidden && proposal["secret"] != true, "What this would do is hidden, so nobody else can be asked.")?;
    let others = others(ctx, &job)?;
    valid(!others.is_empty(), "There is no other agent with a connected model to ask.")?;
    let prompt = format!(
        "A decision waits, and I want your view before I answer it: {}\nAnswer FOR or AGAINST as the first word, \
         then one or two sentences why. Your answer does nothing by itself.",
        job.text("question"),
    );
    let text = proposal["text"].as_str().unwrap_or("");
    let given = format!("What would be done, by {}:\n{}", job.text("agentName"), clip(text, 6000));
    // Views that never came leave the card when they are asked for again.
    for mut run in earlier {
        run.set("opinionCall", "");
        ctx.save(&mut run)?;
    }
    for agent in others {
        let thread = agents::main(ctx, &agent)?.id;
        let send = Send { thread, delegate: agent.id.clone(), prompt: prompt.clone(), ..Send::default() };
        let mut run = submit(ctx, send, Submit { aside: true, ..Submit::default() })?;
        // Like a check of a plan: it reads what it is given and answers once, with no tools.
        run.set("permission", "Read only").set("planCheck", true).set("handedBy", "A decision");
        run.set("opinionOn", job.id.as_str()).set("opinionCall", call(&job)).set("given", given.as_str());
        if job.owner == ctx.actor {
            history::carry(ctx, &mut run, &job)?;
        }
        ctx.save(&mut run)?;
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_counts_only_when_it_says_which_way() {
        assert_eq!(stance("FOR: it is small."), ("for", "it is small."));
        assert_eq!(stance("**Against** - too much"), ("against", "too much"));
        assert_eq!(stance("Format is fine"), ("unclear", "Format is fine"));
        assert_eq!(stance("for, it is small."), ("for", "it is small."));
        assert_eq!(stance("**For**\nIt is small."), ("for", "It is small."));
        for sentence in ["For now I would not approve this.", "For safety, reject it.", "Against my advice, do it."] {
            assert_eq!(stance(sentence), ("unclear", sentence));
        }
        let view = |who: &str, stance: &str| json!({"who": who, "stance": stance});
        assert_eq!(agreed(&[view("A", "for"), view("B", "for")], 0), "A and B would say yes.");
        assert_eq!(agreed(&[view("A", "against")], 0), "A would say no.");
        assert_eq!(agreed(&[view("A", "for"), view("B", "against")], 0), "They do not agree.");
        assert_eq!(agreed(&[view("A", "for")], 1), "");
    }
}
