//! Private, unsent email drafts. Nothing here connects to a mail service or sends anything.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::entry::clip;
use crate::fields::{Edit, Id, Line, List, Raw, Text, Version, parse};
use crate::jobs::{self, LOCAL, Send, Submit, finish, step, submit, validate_job};
use crate::module::{Action, Hook, Module, Next, Phase};
use crate::{Ctx, Entry, Error, Result, Store, require, todos, valid};

pub static MODULE: Module = Module {
    name: "mail",
    actions: &[
        Action { name: "mail.prepare", run: prepare },
        Action { name: "mail.edit", run: change },
        Action { name: "mail.replace", run: replace },
        Action { name: "mail.defer", run: defer },
        Action { name: "mail.restore", run: restore },
        Action { name: "todo.followup", run: follow_up },
    ],
    hooks: &[
        Hook {
            on: |job| jobs::proposed(job) == "email",
            retry: Some(retry),
            apply: Some(&Phase { name: "", run: keep, done: |_, _, _| Ok(Next::Rest) }),
            ..Hook::NONE
        },
        Hook {
            on: |job| job.has("followupFor"),
            check: Some(|ctx, job| check_followup(ctx, job).map(drop)),
            ..Hook::NONE
        },
    ],
    ..Module::NONE
};

/// The text of a draft as a person wrote it.
pub(crate) struct Message {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub text: String,
}

fn message(
    to: List<Line, 1, 25>,
    cc: List<Line, 0, 25>,
    subject: Text<1, 180>,
    text: Raw<50000>,
) -> Result<Message> {
    let text = text.0;
    valid(!text.is_empty(), "Text: String should have at least 1 character")?;
    let strings = |items: Vec<Line>| items.into_iter().map(Line::into_string).collect();
    Ok(Message { to: strings(to.0), cc: strings(cc.0), subject: subject.into_string(), text })
}

/// Simple mailbox addresses only: no display names, lists or headers.
pub(crate) fn mailbox(address: &str) -> bool {
    static MAILBOX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^[A-Za-z0-9_+%'-]+(?:\.[A-Za-z0-9_+%'-]+)*@",
            r"[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?",
            r"(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)+$",
        ))
        .expect("mailbox")
    });
    address.len() <= 254 && address.split('@').next().unwrap_or("").len() <= 64 && MAILBOX.is_match(address)
}

fn proposal(m: &Message) -> Result<Value> {
    let recipients: Vec<&String> = m.to.iter().chain(&m.cc).collect();
    valid(recipients.iter().all(|a| mailbox(a)), "Enter simple email addresses without display names.")?;
    let unique: HashSet<String> = recipients.iter().map(|a| a.to_lowercase()).collect();
    valid(unique.len() == recipients.len(), "List each recipient only once across To and Cc.")?;
    let breaks = |c: char| matches!(c, '\0'..='\x1f' | '\x7f' | '\u{2028}' | '\u{2029}');
    valid(!m.subject.chars().any(breaks), "Use a single line for the subject.")?;
    valid(!m.text.trim().is_empty() && !m.text.contains('\0'), "Write the message body.")?;
    Ok(json!({"tool": "email", "name": m.subject, "text": m.text, "to": m.to, "cc": m.cc}))
}

/// A waiting draft in the member's own private chat.
pub(crate) fn begin(ctx: &Ctx, thread: &str, m: &Message, retry: &str) -> Result<Entry> {
    let spec = proposal(m)?;
    let chat = ctx.own(thread, "thread")?;
    let personal = chat.scope == "private" && chat.text("type") != "page" && !chat.has("room");
    valid(personal, "Use a personal chat for email drafts.")?;
    let agent = ctx.own(chat.text("target"), "agent")?;
    valid(agent.contains("tools", "Drafts"), "Drafts are off for this agent.")?;
    valid(agent.text("permission") != "Read only", "Read only prevents draft creation.")?;
    let send = Send {
        thread: thread.into(),
        prompt: format!("Prepare email draft · {}", m.subject),
        ..Send::default()
    };
    let mut job = submit(ctx, send, Submit { retry: retry.into(), ..Submit::default() })?;
    job.set("status", "waiting").set("wait", "draft").set("model", LOCAL).set("proposal", spec);
    job.set("question", m.subject.as_str());
    step(&mut job, "Checked recipients and prepared a local draft. Waiting for review.", "Drafts");
    ctx.save(&mut job)?;
    Ok(job)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prepare {
    thread: Line,
    to: List<Line, 1, 25>,
    #[serde(default)]
    cc: List<Line, 0, 25>,
    subject: Text<1, 180>,
    text: Raw<50000>,
}

fn prepare(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Prepare = parse(data)?;
    let m = message(p.to, p.cc, p.subject, p.text)?;
    Ok(begin(ctx, &p.thread, &m, "")?.view())
}

/// A new draft with the same addresses and words.
fn retry(ctx: &Ctx, job: &Entry) -> Result<Entry> {
    let spec = job.get("proposal");
    let strings = |key: &str| {
        spec[key].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect()
    };
    let item = if job.has("followupFor") { Some(check_followup(ctx, job)?) } else { None };
    let m = Message {
        to: strings("to"),
        cc: strings("cc"),
        subject: spec["name"].as_str().unwrap_or("").into(),
        text: spec["text"].as_str().unwrap_or("").into(),
    };
    let mut next = begin(ctx, job.text("thread"), &m, &job.id)?;
    if job.has("invoiceRequest") {
        crate::invoices::carry(ctx, job, &mut next)?;
    } else if let Some(mut item) = item {
        link(ctx, &mut next, &mut item)?;
    }
    Ok(next)
}

/// The draft the member saw, still open.
fn pending(ctx: &Ctx, id: &str, version: i64) -> Result<Entry> {
    let mut job = ctx.own_at(id, "job", version)?;
    let open = job.text("status") == "waiting" && job.text("wait") == "draft";
    valid(open, "This draft has already been closed.")?;
    validate_job(ctx, &mut job)?;
    Ok(job)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    id: Id,
    version: Version,
    to: List<Line, 1, 25>,
    #[serde(default)]
    cc: List<Line, 0, 25>,
    subject: Text<1, 180>,
    text: Raw<50000>,
}

fn change(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Change = parse(data)?;
    let m = message(p.to, p.cc, p.subject, p.text)?;
    let mut job = pending(ctx, &p.id, p.version.0)?;
    job.set("proposal", proposal(&m)?).set("question", m.subject).set("edited", true);
    step(&mut job, "You updated the draft", "Drafts");
    ctx.save(&mut job)?;
    Ok(job.view())
}

fn replace(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Change = parse(data)?;
    let m = message(p.to, p.cc, p.subject, p.text)?;
    let mut old = pending(ctx, &p.id, p.version.0)?;
    let mut new = begin(ctx, old.text("thread"), &m, "")?;
    new.set("revises", old.id.as_str());
    if old.has("invoiceRequest") {
        crate::invoices::carry(ctx, &old, &mut new)?;
    } else if old.has("followupFor") {
        let mut item = check_followup(ctx, &old)?;
        link(ctx, &mut new, &mut item)?;
    } else {
        ctx.save(&mut new)?;
    }
    old.set("decision", "replaced").set("replacedBy", new.id.as_str());
    finish(ctx, &mut old, "cancelled", "Replaced by a newer draft. Not sent.")?;
    Ok(new.view())
}

fn defer(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Edit = parse(data)?;
    let mut job = ctx.own_at(&p.id, "job", p.version.0)?;
    let waiting = job.text("status") == "waiting" && job.text("wait") == "draft" && jobs::proposed(&job) == "email";
    valid(waiting, "This email is no longer waiting.")?;
    job.set("decision", "deferred");
    step(&mut job, "You set this draft aside", "Drafts");
    finish(ctx, &mut job, "cancelled", "Not sent. Set aside for later.")?;
    Ok(job.view())
}

fn restore(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Edit = parse(data)?;
    let mut job = ctx.own_at(&p.id, "job", p.version.0)?;
    let aside = job.text("status") == "cancelled"
        && job.text("decision") == "deferred"
        && jobs::proposed(&job) == "email";
    valid(aside, "Only a draft set aside can be restored.")?;
    // Explicitly bring this draft back for a new review. Never reuse an earlier approval or let a
    // change to the agent bypass its current policy.
    let thread = ctx.own(job.text("thread"), "thread")?;
    let agent = ctx.own(thread.text("target"), "agent")?;
    let allowed = agent.id == job.text("agent")
        && agent.text("permission") != "Read only"
        && agent.contains("tools", "Drafts");
    valid(allowed, "Allow local drafts on this agent first.")?;
    job.set("configVersion", agent.version).set("senderVersion", agent.version);
    job.set("permission", agent.get("permission").clone());
    validate_job(ctx, &mut job)?;
    job.set("status", "waiting").set("wait", "draft").set("ended", 0).set("decision", "");
    job.set("result", "").set("phase", "plan");
    step(&mut job, "Restored for another review. Not sent.", "Drafts");
    ctx.save(&mut job)?;
    Ok(job.view())
}

/// Saves an approved draft as a private file. Nothing is sent.
fn keep(_: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let approved = job.owner == ctx.actor && job.scope == "private" && job.text("decision") == "approved";
    require(approved, 403, "You don’t have permission for this action.")?;
    let spec = job.get("proposal").clone();
    let addressed = spec["to"].as_array().is_some_and(|to| !to.is_empty());
    valid(addressed, "This version of Mercury cannot continue this run.")?;
    let field = |key: &str| spec[key].as_str().unwrap_or("").to_string();
    // Two drafts may have the same subject. Keep both without replacing a file, and keep the real
    // subject apart from the local file name.
    let cleaned = clip(&field("name").replace(['/', '\\'], "-"), 166);
    let base = cleaned.trim_matches(['.', ' ']);
    let base = if base.is_empty() { "Email draft" } else { base };
    let existing: HashSet<String> = ctx.all("artifact")?.iter().map(|i| i.text("name").to_lowercase()).collect();
    let mut label = base.to_string();
    let mut seq = 2;
    while existing.contains(&label.to_lowercase()) {
        label = format!("{base} ({seq})");
        seq += 1;
    }
    let page = crate::library::Page {
        scope: "private".into(),
        name: label,
        text: field("text"),
        agent: job.text("agent").into(),
        kind: "Drafts".into(),
        ..Default::default()
    };
    let mut item = crate::library::author(ctx, page, Some(job))?;
    item.set("mail", json!({"to": spec["to"], "cc": spec["cc"], "subject": spec["name"]}));
    item.set("mime", "message/rfc822");
    item.set("size", encode(&item).len());
    ctx.save(&mut item)?;
    job.set("output", item.id);
    step(job, "Saved a private email draft. No provider was contacted.", "Drafts");
    finish(ctx, job, "completed", "Saved locally in Drafts. Not sent.")?;
    Ok(Next::Rest)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FollowUp {
    id: Id,
    version: Version,
    to: List<Line, 1, 25>,
    #[serde(default)]
    cc: List<Line, 0, 25>,
    subject: Text<1, 180>,
    text: Raw<50000>,
}

/// An editable review in the owner's chat, without any way to deliver it.
fn follow_up(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: FollowUp = parse(data)?;
    let m = message(p.to, p.cc, p.subject, p.text)?;
    let mut item = todos::live(ctx, &p.id, p.version.0)?;
    let owed = item.text("type") == "theirs" && item.text("state") == "open";
    valid(owed, "Choose an overdue promise to you.")?;
    let prior = ctx.load(item.text("followup"))?;
    valid(!prior.is_some_and(|job| jobs::is_active(&job)), "Review the existing draft first.")?;
    let mut job = begin(ctx, item.text("thread"), &m, "")?;
    link(ctx, &mut job, &mut item)?;
    Ok(job.view())
}

/// Ties a draft to the promise it follows up, at the version that now names it.
fn link(ctx: &Ctx, job: &mut Entry, item: &mut Entry) -> Result<()> {
    item.set("followup", job.id.as_str());
    ctx.save(item)?;
    job.set("followupFor", item.id.as_str()).set("followupVersion", item.version);
    ctx.save(job)
}

fn check_followup(ctx: &Ctx, job: &Entry) -> Result<Entry> {
    let item = ctx.own(job.text("followupFor"), "todo")?;
    let same = item.version == job.int("followupVersion")
        && item.text("state") == "open"
        && item.text("followup") == job.id
        && todos::current(ctx, &item)?;
    if !same {
        let why = "This promise changed. Dismiss the old draft and start again from the current card.";
        return Err(Error::new(422, why));
    }
    Ok(item)
}

/// A header value on one line. Other letters than ASCII are written as encoded words.
fn header(value: &str) -> String {
    let plain = value.bytes().all(|byte| (b' '..=b'~').contains(&byte)) && !value.contains("=?");
    if plain && value.len() <= 900 {
        return value.into();
    }
    let (mut words, mut part) = (vec![], String::new());
    for c in value.chars() {
        if part.len() + c.len_utf8() > 45 {
            words.push(std::mem::take(&mut part));
        }
        part.push(if c.is_control() { ' ' } else { c });
    }
    words.push(part);
    let encoded: Vec<_> = words.iter().map(|word| format!("=?utf-8?B?{}?=", STANDARD.encode(word))).collect();
    encoded.join("\r\n ")
}

/// A saved draft as a message file that mail apps open as unsent.
pub fn encode(item: &Entry) -> Vec<u8> {
    let mail = item.get("mail");
    let list = |key: &str| {
        let all = mail[key].as_array().into_iter().flatten().filter_map(|address| address.as_str());
        all.map(header).collect::<Vec<_>>().join(",\r\n ")
    };
    let mut out = format!("X-Unsent: 1\r\nTo: {}\r\n", list("to"));
    let copies = list("cc");
    if !copies.is_empty() {
        out += &format!("Cc: {copies}\r\n");
    }
    out += &format!("Subject: {}\r\nMIME-Version: 1.0\r\n", header(mail["subject"].as_str().unwrap_or("")));
    out += "Content-Type: text/plain; charset=\"utf-8\"\r\n";
    let mut body: String = item.text("text").lines().flat_map(|line| [line, "\r\n"]).collect();
    let plain = body.lines().all(|line| line.len() <= 990 && line.bytes().all(|b| (b' '..=b'~').contains(&b) || b == b'\t'));
    if plain {
        out += "Content-Transfer-Encoding: 7bit\r\n\r\n";
    } else {
        out += "Content-Transfer-Encoding: base64\r\n\r\n";
        let encoded = STANDARD.encode(&body);
        body = encoded.as_bytes().chunks(76).flat_map(|line| [std::str::from_utf8(line).unwrap_or(""), "\r\n"]).collect();
    }
    (out + &body).into_bytes()
}
