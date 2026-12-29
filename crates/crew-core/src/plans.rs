//! Read-only planning conversations. Chat text can never approve a change.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

use crate::extract::filename;
use crate::jobs::{LOCAL, Send, Submit, Target, finish, step, submit, validate_job};
use crate::module::{self, Hook};
use crate::{Action, Command, Ctx, Entry, Error, Module, Next, Result, history, input, valid};

pub static MODULE: Module = Module {
    name: "plans",
    actions: &[Action { name: "job.review-file", run: review }],
    commands: &[Command { name: "room", run: room }, Command { name: "check-file", run: file }],
    hooks: &[Hook {
        on: |job| job.has("plan"),
        carry: Some(|_, old, new| {
            new.set("plan", old.get("plan").clone());
            ask_first(new);
            Ok(())
        }),
        ..Hook::NONE
    }],
    literal: Some(literal),
    ..Module::NONE
};

fn ask_first(job: &mut Entry) {
    if job.text("permission") == "Just do it" {
        job.set("permission", "Ask me first");
    }
}

/// A plan, never a write, for an explicit quoted request. Quoted content is never treated as an
/// instruction, path or approval.
fn literal_request(text: &str) -> Option<(&'static str, String)> {
    static REQUEST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)^(?:please\s+)?(?:create|prepare|plan|write)\s+(?:a\s+)?(?:new\s+)?",
            r#"(?:(?:text\s+)?file\s+(?:called|named)\s+["“]?"#,
            r#"(?P<name>[\w][\w .()-]{0,170}\.txt)["”]?|(?P<draft>(?:local\s+)?draft))"#,
            r"(?:\s+in\s+(?:my\s+)?(?:private\s+)?artifacts)?",
            r"\s+(?:containing|with(?:\s+the\s+text)?)\s+(?:only\s+)?",
            r#"(?:"(?P<straight>[^"\r\n]+)"|“(?P<curly>[^”\r\n]+)”)[:.!?]?"#,
            r"(?:\s+(?:please\s+)?ask (?:me|for (?:my )?(?:approval|review)) ",
            r"before (?:saving|creating|writing)(?: it)?[.!]?)?",
            r"(?:\s+do not (?:change|overwrite|modify) any (?:other )?files?[.!]?)?$",
        ))
        .expect("request")
    });
    let found = REQUEST.captures(text)?;
    let content = found.name("straight").or(found.name("curly"))?.as_str();
    if content.trim().is_empty() {
        return None;
    }
    Some(match found.name("name") {
        Some(name) => ("check-file", format!("{} | {content}", name.as_str())),
        None => ("draft", format!("Untitled draft | {content}")),
    })
}

fn literal(ctx: &Ctx, job: &mut Entry, _: &Entry, arg: &str) -> Result<Option<(&'static str, String)>> {
    let extras = ["room", "schedule", "attachments", "handoff", "skill"];
    if job.text("model") != LOCAL || extras.iter().any(|key| job.has(key)) || followup(ctx, job, arg)? {
        return Ok(None);
    }
    let request = literal_request(arg);
    if request.as_ref().is_some_and(|(tool, _)| *tool == "draft") {
        // Ordinary prose cannot opt into an automatic write.
        ask_first(job);
    }
    Ok(request)
}

fn room(ctx: &Ctx, job: &mut Entry, agent: &Entry, name: &str) -> Result<Next> {
    if name.contains('|') {
        let create = module::command("create-room");
        let create = create.ok_or_else(|| Error::new(422, "Unknown tool. Use /help to list local tools."))?;
        return (create.run)(ctx, job, agent, name);
    }
    valid(
        !job.has("room") && !job.has("schedule") && agent.has("lead"),
        "Plan a room in a private conversation with Mercury.",
    )?;
    valid(name.chars().count() <= 100, "Use up to 100 characters in a room name.")?;
    job.set("roomPlan", name);
    step(job, "Prepared a participant checklist", "Rooms");
    let text = "I can help set up a room. Let’s decide a few details together.\n\n\
        1. Which agents should join? You can include Mercury or choose specialists.\n\
        2. Who should lead the conversation?\n\
        3. Will you use this computer? Cloud execution is disconnected here.\n\
        4. Which goals and rules should the room follow?\n\n\
        Choose the members and review the room before you create it.";
    finish(ctx, job, "completed", text)?;
    Ok(Next::Rest)
}

fn may_review(job: &Entry, agent: &Entry) -> bool {
    agent.contains("tools", "Artifacts") && job.text("permission") != "Read only"
}

fn file(ctx: &Ctx, job: &mut Entry, agent: &Entry, arg: &str) -> Result<Next> {
    let (title, text) = arg.split_once('|').unwrap_or((arg, ""));
    let (title, text) = (title.trim(), text.trim());
    let complete = !title.is_empty() && !text.is_empty() && arg.chars().count() <= 31_990;
    valid(complete, "Use /check-file name.txt | contents")?;
    let title = filename(title)?;
    valid(title.to_lowercase().ends_with(".txt"), "Choose a .txt name without folders.")?;
    valid(!job.has("room") && !job.has("schedule"), "Prepare files in your own chat.")?;
    job.set("filePlan", json!({"name": title, "text": text}));
    step(job, "Prepared text in chat. No files were changed.", "Plan");
    let reply = if may_review(job, agent) {
        format!(
            "Would you like to create **{title}** in your private Artifacts with this text?\n“{text}”\n\
             I can save a new item after your review. An existing file with that name will stay intact."
        )
    } else {
        format!(
            "Proposed text for **{title}**\n“{text}”\n\
             This agent cannot create files with its current permissions. Nothing was saved."
        )
    };
    finish(ctx, job, "completed", &reply)?;
    Ok(Next::Rest)
}

/// An ordinary response to the immediately preceding plan stays ordinary. True when answered.
fn followup(ctx: &Ctx, job: &mut Entry, arg: &str) -> Result<bool> {
    static ANSWER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(yes|no|ok|okay|confirm|go ahead)\b").expect("answer"));
    let Some(answer) = ANSWER.find(arg) else { return Ok(false) };
    let Some(previous) = history::previous(ctx, job)? else { return Ok(false) };
    if !previous.has("filePlan") || previous.text("agent") != job.text("agent") {
        return Ok(false);
    }
    job.set("replyTo", previous.id.as_str());
    step(job, "Chat replies carry no write permission", "Plan");
    let agent = ctx.get(job.text("agent"), "agent")?;
    let same = may_review(&previous, &agent)
        && agent.version == previous.int("configVersion")
        && previous.int("senderVersion") == job.int("senderVersion")
        && previous.text("delegatedBy") == job.text("delegatedBy");
    let reply = if answer.as_str().eq_ignore_ascii_case("no") {
        "Nothing was saved."
    } else if same {
        "Nothing was saved. Use Review file on the earlier message to inspect the \
         name and text. Saving will stop if that name is already in use."
    } else {
        "Nothing was saved. Check the agent’s permissions and ask again for a new file plan."
    };
    finish(ctx, job, "completed", reply)?;
    Ok(true)
}

fn review(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Target = input(data)?;
    let mut plan = ctx.own(&p.id, "job")?;
    valid(plan.has("filePlan") && plan.text("status") == "completed", "Choose a file plan.")?;
    let scope = validate_job(ctx, &mut plan)?;
    valid(may_review(&plan, &scope.agent), "This agent cannot save files.")?;
    if let Some(job) = ctx.all("job")?.into_iter().find(|job| job.text("plan") == p.id) {
        return Ok(job.view());
    }
    let idea = plan.get("filePlan");
    let field = |key: &str| idea[key].as_str().unwrap_or("");
    let send = Send {
        thread: plan.text("thread").into(),
        prompt: format!("/file {} | {}", field("name"), field("text")),
        delegate: plan.text("agent").into(),
        ..Send::default()
    };
    let mut job = submit(ctx, send, Submit::default())?;
    // Its words are the plan's, which a model wrote.
    job.set("plan", p.id).set("permission", "Ask me first").set("typed", "");
    step(&mut job, "Requested a separate review of the planned file", "Plan");
    ctx.save(&mut job)?;
    Ok(job.view())
}
