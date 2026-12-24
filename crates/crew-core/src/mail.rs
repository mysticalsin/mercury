//! Email cards: what an agent or the person wrote, waiting for the person. Nothing here connects to
//! a mail service; sending after a press is `mail_send`.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use agent_engine::Risk;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::agent_tools::{self, Locks};
use crate::entry::clip;
use crate::fields::{Edit, Id, Line, List, Raw, Text, Version, parse};
use crate::jobs::{self, LOCAL, Send, Submit, finish, step, submit, validate_job};
use crate::module::{Action, Hook, Module, Next, Phase, Tool, ToolContext, ToolOutput};
use crate::{Ctx, Entry, Error, Result, Store, computer, history, mail_send, require, todos, valid};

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
            failed: Some(mail_send::ended),
            apply: Some(&Phase { name: "", run: keep, done: |_, _, _| Ok(Next::Rest) }),
            ..Hook::NONE
        },
        Hook {
            on: |job| job.has("followupFor"),
            check: Some(|ctx, job| check_followup(ctx, job).map(drop)),
            ..Hook::NONE
        },
    ],
    tools: Some(tools),
    ..Module::NONE
};

/// The text of a draft as a person wrote it.
#[derive(Default)]
pub(crate) struct Message {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub text: String,
    /// The account's own id of the mail being answered, so that the reply stays in its thread.
    pub reply_to: String,
    /// The connection the card was written for. The person may choose another.
    pub account: String,
    /// The connection `reply_to` was read from, when the writer named it. Only it knows that id.
    pub reply_account: String,
}

fn message(
    to: List<Line, 1, 25>,
    cc: List<Line, 0, 25>,
    bcc: List<Line, 0, 25>,
    subject: Text<1, 180>,
    text: Raw<50000>,
) -> Result<Message> {
    let text = text.0;
    valid(!text.is_empty(), "Text: String should have at least 1 character")?;
    let strings = |items: Vec<Line>| items.into_iter().map(Line::into_string).collect();
    let (to, cc, bcc) = (strings(to.0), strings(cc.0), strings(bcc.0));
    Ok(Message { to, cc, bcc, subject: subject.into_string(), text, ..Message::default() })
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
    let recipients: Vec<&String> = m.to.iter().chain(&m.cc).chain(&m.bcc).collect();
    valid(recipients.iter().all(|a| mailbox(a)), "Enter simple email addresses without display names.")?;
    let unique: HashSet<String> = recipients.iter().map(|a| a.to_lowercase()).collect();
    valid(unique.len() == recipients.len(), "List each recipient only once across To, Cc and Bcc.")?;
    let breaks = |c: char| matches!(c, '\0'..='\x1f' | '\x7f' | '\u{2028}' | '\u{2029}');
    valid(!m.subject.chars().any(breaks), "Use a single line for the subject.")?;
    valid(!m.text.trim().is_empty() && !m.text.contains('\0'), "Write the message body.")?;
    let mut spec = json!({"tool": "email", "name": m.subject, "text": m.text, "to": m.to, "cc": m.cc});
    if !m.bcc.is_empty() {
        spec["bcc"] = json!(m.bcc);
    }
    let told = [("replyTo", &m.reply_to), ("account", &m.account), ("replyAccount", &m.reply_account)];
    for (key, value) in told {
        if !value.is_empty() {
            spec[key] = value.as_str().into();
        }
    }
    Ok(spec)
}

/// The draft a card holds.
fn held(spec: &Value) -> Message {
    let list = |key: &str| {
        spec[key].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect()
    };
    let word = |key: &str| spec[key].as_str().unwrap_or("").to_string();
    Message {
        to: list("to"),
        cc: list("cc"),
        bcc: list("bcc"),
        subject: word("name"),
        text: word("text"),
        reply_to: word("replyTo"),
        account: word("account"),
        reply_account: word("replyAccount"),
    }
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
    #[serde(default)]
    bcc: List<Line, 0, 25>,
    subject: Text<1, 180>,
    text: Raw<50000>,
}

fn prepare(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Prepare = parse(data)?;
    let m = message(p.to, p.cc, p.bcc, p.subject, p.text)?;
    Ok(begin(ctx, &p.thread, &m, "")?.view())
}

/// A card whose words are hidden now is not copied, changed, brought back or sent.
pub(crate) fn readable(ctx: &Ctx, job: &Entry) -> Result<()> {
    match Locks::new(ctx.config).hidden(&job.owner, &job.data) {
        Some(why) => Err(Error::new(422, why)),
        None => Ok(()),
    }
}

/// A card an agent wrote. Its subject is the agent's, so the request line, which a lock does not
/// hide, never holds it.
fn by_agent(job: &mut Entry) {
    job.set("prompt", "Email").set("written", true);
}

/// What the words of `from` were read from goes with them to `to`, so that a lock hides both.
fn inherit(from: &Entry, to: &mut Entry) {
    if from.has("notes") {
        agent_tools::note_read(to, from.strings("notes"));
    }
    if let Some(read) = from.get("evidence").as_object() {
        let mut all = to.get("evidence").as_object().cloned().unwrap_or_default();
        all.extend(read.clone());
        to.set("evidence", all);
    }
    crate::readers::was_given(to, crate::readers::given(from));
    for site in from.strings("sitesRead") {
        if !to.contains("sitesRead", &site) {
            to.push("sitesRead", site);
        }
    }
    for key in ["readPrivate", "readOutside", "vault"] {
        if from.has(key) {
            to.set(key, from.get(key).clone());
        }
    }
}

/// A new draft with the same addresses and words.
fn retry(ctx: &Ctx, job: &Entry) -> Result<Entry> {
    mail_send::again(job)?;
    readable(ctx, job)?;
    let item = if job.has("followupFor") { Some(check_followup(ctx, job)?) } else { None };
    let mut next = begin(ctx, job.text("thread"), &held(job.get("proposal")), &job.id)?;
    inherit(job, &mut next);
    if job.has("written") {
        by_agent(&mut next);
    }
    ctx.save(&mut next)?;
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
    mail_send::held(&job)?;
    readable(ctx, &job)?;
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
    /// Left out keeps what the card has.
    #[serde(default)]
    bcc: Option<List<Line, 0, 25>>,
    #[serde(default)]
    account: Option<String>,
    subject: Text<1, 180>,
    text: Raw<50000>,
}

/// The new words, with what the form leaves alone taken from the card.
fn revised(p: Change, old: &Value) -> Result<Message> {
    let kept = held(old);
    let account = p.account.unwrap_or(kept.account);
    valid(account.chars().count() <= 100, "Choose a connected mail account.")?;
    let given = p.bcc.is_some();
    let m = message(p.to, p.cc, p.bcc.unwrap_or_else(|| List(vec![])), p.subject, p.text)?;
    let bcc = if given { m.bcc } else { kept.bcc };
    Ok(Message { bcc, reply_to: kept.reply_to, reply_account: kept.reply_account, account, ..m })
}

fn change(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Change = parse(data)?;
    let mut job = pending(ctx, &p.id, p.version.0)?;
    let m = revised(p, job.get("proposal"))?;
    job.set("proposal", proposal(&m)?).set("question", m.subject).set("edited", true);
    // What the last attempt said was about other words.
    job.remove("delivery");
    step(&mut job, "You updated the draft", "Drafts");
    ctx.save(&mut job)?;
    Ok(job.view())
}

fn replace(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Change = parse(data)?;
    let mut old = pending(ctx, &p.id, p.version.0)?;
    let m = revised(p, old.get("proposal"))?;
    let mut new = begin(ctx, old.text("thread"), &m, "")?;
    supersede(ctx, &mut old, &mut new)?;
    Ok(new.view())
}

/// Closes `old` as replaced by `new`, which takes over what it was for.
fn supersede(ctx: &Ctx, old: &mut Entry, new: &mut Entry) -> Result<()> {
    new.set("revises", old.id.as_str());
    inherit(old, new);
    if old.has("written") {
        by_agent(new);
    }
    if old.has("invoiceRequest") {
        crate::invoices::carry(ctx, old, new)?;
    } else if old.has("followupFor") {
        let mut item = check_followup(ctx, old)?;
        link(ctx, new, &mut item)?;
    } else {
        ctx.save(new)?;
    }
    old.set("decision", "replaced").set("replacedBy", new.id.as_str());
    finish(ctx, old, "cancelled", "Replaced by a newer draft. Not sent.")
}

fn defer(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Edit = parse(data)?;
    let mut job = ctx.own_at(&p.id, "job", p.version.0)?;
    let waiting = job.text("status") == "waiting" && job.text("wait") == "draft" && jobs::proposed(&job) == "email";
    valid(waiting, "This email is no longer waiting.")?;
    mail_send::held(&job)?;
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
    readable(ctx, &job)?;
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
    let mut head = json!({"to": spec["to"], "cc": spec["cc"], "subject": spec["name"]});
    if spec["bcc"].is_array() {
        head["bcc"] = spec["bcc"].clone();
    }
    item.set("mail", head);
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
    #[serde(default)]
    bcc: List<Line, 0, 25>,
    subject: Text<1, 180>,
    text: Raw<50000>,
}

/// An editable review in the owner's chat, without any way to deliver it.
fn follow_up(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: FollowUp = parse(data)?;
    let m = message(p.to, p.cc, p.bcc, p.subject, p.text)?;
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
    message_file("X-Unsent: 1\r\n", item.get("mail"), item.text("text"))
}

/// A message as mail services read it. `head` holds the first header lines, `fields` the addresses
/// and the subject.
pub(crate) fn message_file(head: &str, fields: &Value, text: &str) -> Vec<u8> {
    let list = |key: &str| {
        let all = fields[key].as_array().into_iter().flatten().filter_map(|address| address.as_str());
        all.map(header).collect::<Vec<_>>().join(",\r\n ")
    };
    let mut out = format!("{head}To: {}\r\n", list("to"));
    for (name, key) in [("Cc", "cc"), ("Bcc", "bcc")] {
        let copies = list(key);
        if !copies.is_empty() {
            out += &format!("{name}: {copies}\r\n");
        }
    }
    let subject = fields["subject"].as_str().unwrap_or("");
    out += &format!("Subject: {}\r\nMIME-Version: 1.0\r\n", header(subject));
    out += "Content-Type: text/plain; charset=\"utf-8\"\r\n";
    let mut body: String = text.lines().flat_map(|line| [line, "\r\n"]).collect();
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

// ---- The card an agent writes ----

const ABOUT: &str = "Put an email on a card for the person. They read it, may change it, and only they can send it, \
    so never say it was sent. Do not send mail through a connected app's own tools. To answer a mail, give its id as \
    the app gave it in reply_to, and in account the mail app you read it in. To reply to all, list everybody in to and cc. To write a new version of a card that \
    waits, start from the words on it and give its id in replaces.";

/// Whether this run is the person's own chat with their own agent: no room, page or hand over.
pub(crate) fn own_chat(ctx: &Ctx, agent: &Entry, job: &Entry) -> Result<bool> {
    let elsewhere = ["room", "delegatedBy", "parentJob", "pageTarget"].iter().any(|key| job.has(key));
    let own = agent.owner == ctx.actor && job.owner == ctx.actor && job.scope == "private" && !elsewhere;
    if !own {
        return Ok(false);
    }
    let chat = ctx.own(job.text("thread"), "thread")?;
    Ok(chat.text("type") != "page" && chat.text("target") == agent.id)
}

/// Only in the person's own chat with this agent.
fn tools(ctx: &Ctx, agent: &Entry, job: &Entry) -> Result<Vec<Tool>> {
    if !agent.contains("tools", "Drafts") || !own_chat(ctx, agent, job)? {
        return Ok(vec![]);
    }
    let list = json!({"type": "array", "items": {"type": "string"}});
    let line = |about: &str| json!({"type": "string", "description": about});
    let fields = json!({"type": "object", "required": ["to", "subject", "text"], "properties": {
        "to": list, "cc": list, "bcc": list, "subject": line("One line"), "text": line("The whole message"),
        "reply_to": line("Id of the mail being answered"), "account": line("Gmail, Outlook or the address to send from"),
        "replaces": line("Id of the waiting card this is a new version of")}});
    let mut tool = Tool::new("write_email", "Write an email", Risk::Write, ABOUT, fields, |ctx, input| {
        Box::pin(write(ctx, input))
    });
    // Only fills a card: nothing leaves, and only Mercury's own words come back.
    (tool.outside, tool.drafts) = (false, true);
    Ok(vec![tool])
}

/// Models also give a list as one text with commas.
fn addresses(value: &Value) -> Vec<Value> {
    match value {
        Value::Array(items) => items.clone(),
        Value::String(text) => text.split([',', ';']).map(str::trim).filter(|a| !a.is_empty()).map(Value::from).collect(),
        _ => vec![],
    }
}

/// What the card says, from what the model gave.
fn written(input: &Value, old: Option<&Entry>, accounts: &[mail_send::Mailbox]) -> Result<Message> {
    let kept = old.map(|old| held(old.get("proposal"))).unwrap_or_default();
    let word = |key: &str| input[key].as_str().map(str::trim).unwrap_or("").to_string();
    // What a new version leaves out stays as the person had it.
    let list = |key: &str, kept: &[String]| match input.get(key) {
        Some(value) => Value::Array(addresses(value)),
        None => json!(kept),
    };
    let fields: Prepare = parse(json!({"thread": "", "to": list("to", &kept.to), "cc": list("cc", &kept.cc),
        "bcc": list("bcc", &kept.bcc), "subject": word("subject"), "text": word("text")}))?;
    let m = message(fields.to, fields.cc, fields.bcc, fields.subject, fields.text)?;
    let or = |new: String, old: String| if new.is_empty() { old } else { new };
    let reply_to = or(word("reply_to"), kept.reply_to);
    valid(reply_to.is_empty() || mail_send::message_id(&reply_to), "Give reply_to as the id the app gave.")?;
    let wanted = word("account").to_lowercase();
    let chosen = accounts.iter().find(|a| {
        !wanted.is_empty() && [&a.id, &a.app, &a.address].iter().any(|name| name.to_lowercase() == wanted)
    });
    let named = chosen.map(|a| a.id.clone()).unwrap_or_default();
    let reply_account = if reply_to.is_empty() { String::new() } else { or(named.clone(), kept.reply_account) };
    let account = or(named, kept.account);
    Ok(Message { reply_to, reply_account, account, ..m })
}

async fn write(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    ctx.edit(move |ctx, job, scope| {
        let new = card(ctx, job, &scope.agent.id, &input)?;
        let text = format!("The mail waits on a card (id {}) for the person. It is not sent.", new.id);
        Ok(ToolOutput { text, ..ToolOutput::default() })
    })
    .await
}

/// Puts what a model wrote on a mail card, or on a new version of one that waits.
pub(crate) fn card(ctx: &Ctx, job: &mut Entry, agent: &str, input: &Value) -> Result<Entry> {
    let waits = |card: &Entry| {
        card.kind == "job" && card.text("status") == "waiting" && card.text("wait") == "draft"
    };
    let named = input["replaces"].as_str().map(str::trim).unwrap_or("");
    let mut old = if named.is_empty() {
        // The same subject to the same people is a new version of that mail.
        let to = addresses(&input["to"]);
        let subject = input["subject"].as_str().unwrap_or("").trim();
        cards(ctx, job, agent)?.into_iter().rev().find(|card| {
            let spec = card.get("proposal");
            waits(card) && spec["name"] == subject && spec["to"] == Value::Array(to.clone())
        })
    } else {
        let card = ctx.load(named)?.filter(|card| {
            waits(card) && card.text("thread") == job.text("thread") && card.text("agent") == agent
        });
        Some(card.ok_or_else(|| Error::new(422, "No card with this id waits in this chat."))?)
    };
    if let Some(old) = &old {
        mail_send::held(old)?;
    }
    let m = written(input, old.as_ref(), &mail_send::accounts(ctx))?;
    let mut new = begin(ctx, job.text("thread"), &m, "")?;
    inherit(job, &mut new);
    by_agent(&mut new);
    match &mut old {
        Some(old) => supersede(ctx, old, &mut new)?,
        None => ctx.save(&mut new)?,
    }
    Ok(new)
}

/// The newest mail cards of this chat, oldest first.
fn cards(ctx: &Ctx, job: &Entry, agent: &str) -> Result<Vec<Entry>> {
    let mut found = ctx.select(
        "workspace=?1 AND kind='job' AND json_extract(data,'$.thread')=?2 AND json_extract(data,'$.agent')=?3 \
         AND json_extract(data,'$.proposal.tool')='email' AND id<>?4 ORDER BY rowid DESC LIMIT 3",
        rusqlite::params![ctx.wid, job.text("thread"), agent, job.id],
    )?;
    found.reverse();
    Ok(found)
}

/// The mail cards of this chat as they stand, with the person's own changes, for the next turn of
/// the agent that wrote them.
pub(crate) fn on_cards(ctx: &Ctx, job: &mut Entry, agent: &Entry, room: Option<&Entry>) -> Result<String> {
    let mut shown = String::new();
    if room.is_some() || ["delegatedBy", "parentJob", "pageTarget"].iter().any(|key| job.has(key)) {
        return Ok(shown);
    }
    for card in cards(ctx, job, &agent.id)? {
        let state = match (card.text("status"), mail_send::state(&card)) {
            ("waiting", "unsure") => "not certain whether it was sent",
            ("waiting", "failed") => "not sent, still waiting",
            ("waiting", "") => "waiting for the person, not sent",
            ("waiting", _) => "on its way",
            ("completed", "sent") => "sent",
            ("cancelled", "unsure") => "closed, not certain whether it was sent",
            _ => continue,
        };
        if !ctx.visible(&card)? || !history::take_over(ctx, job, &card, agent, room)? {
            continue;
        }
        if card.has("readOutside") {
            computer::outside(ctx, job, None)?;
        }
        let m = held(card.get("proposal"));
        let mut lines = vec![format!("Card {} ({state})", card.id), format!("To: {}", m.to.join(", "))];
        for (name, list) in [("Cc", &m.cc), ("Bcc", &m.bcc)] {
            if !list.is_empty() {
                lines.push(format!("{name}: {}", list.join(", ")));
            }
        }
        lines.push(format!("Subject: {}\n{}", m.subject, clip(&m.text, 4000)));
        shown = format!("{shown}\n\n{}", lines.join("\n"));
    }
    Ok(shown)
}
