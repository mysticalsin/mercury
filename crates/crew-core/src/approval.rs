//! What one waiting call would do, worked out by code from the tool and the arguments that will be
//! sent, never from the model's words. Also what the person allowed ahead of time for a connected
//! app, and what already went out, so that a retry does not send it again.

use std::sync::LazyLock;

use agent_engine::{Risk, Verdict};
use regex::Regex;
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};

use crate::actions::{self, Act};
use crate::authority;
use crate::module::Tool;
use crate::{Ctx, Entry, Result, now, require};

pub const HIDDEN: &str = "•••• hidden";
pub const SECRET: &str = "This holds something that looks like a secret, so it can only be declined.";
pub const ALREADY: &str = "This exact call already went out in an earlier attempt, so it was not repeated.";

/// How one call is named and what kind of thing it does.
#[derive(Debug, Default)]
pub struct Effect {
    /// The yes button.
    pub verb: String,
    /// The same, once it happened.
    pub done: String,
    pub pays: bool,
    pub sends: bool,
    /// Also cancels or voids something.
    pub deletes: bool,
    /// What the person should know about the amount.
    pub note: &'static str,
}

impl Effect {
    /// Sending, paying and deleting are answered one at a time, and never ahead of time.
    pub fn grave(&self) -> bool {
        self.always_asks() || self.sends
    }

    /// Paying and deleting ask at every level, "Just do it" included.
    pub fn always_asks(&self) -> bool {
        self.pays || self.deletes
    }
}

/// The words of a tool's own name, without the connection's prefix.
pub(crate) fn words(name: &str) -> Vec<String> {
    split(name.rsplit("__").next().unwrap_or(name))
}

/// The words of a name in camel, snake or any other case, in small letters.
fn split(name: &str) -> Vec<String> {
    let mut found = vec![String::new()];
    let mut small = false;
    for c in name.chars() {
        if !c.is_ascii_alphanumeric() || (c.is_ascii_uppercase() && small) {
            found.push(String::new());
        }
        small = c.is_ascii_lowercase() || c.is_ascii_digit();
        if c.is_ascii_alphanumeric() {
            found.last_mut().expect("one word").push(c.to_ascii_lowercase());
        }
    }
    found.retain(|word| !word.is_empty());
    found
}

const LOOKING: [&str; 8] = ["get", "list", "search", "read", "find", "fetch", "look", "check"];
// Money and messages are looked for anywhere in a name, so that a service's prefix hides neither.
const MONEY: [&str; 19] = ["pay", "pays", "payment", "payments", "payout", "payouts", "charge", "charges",
    "refund", "refunds", "transfer", "transfers", "wire", "buy", "purchase", "checkout", "withdraw",
    "donate", "money"];
const SHIFTING: [&str; 6] = ["modify", "move", "untrash", "archive", "mark", "star"];
const DELETING: [&str; 9] =
    ["delete", "deletes", "remove", "destroy", "trash", "purge", "erase", "wipe", "drop"];
const ENDING: [&str; 2] = ["cancel", "void"];
const SENDING: [&str; 4] = ["send", "reply", "forward", "sendmail"];
const PUBLIC: [&str; 6] = ["post", "publish", "comment", "tweet", "announce", "share"];
const MESSAGES: [&str; 8] = ["email", "emails", "message", "messages", "sms", "dm", "invite", "invites"];
/// A change that only files or words something, so a message named after it is not sent by it.
const FILING: [&str; 11] =
    ["update", "edit", "set", "rename", "label", "tag", "mark", "move", "archive", "modify", "star"];
/// The only changes that can be allowed ahead of time or all at once. An unknown name is asked about.
const HARMLESS: [&str; 13] = ["create", "add", "update", "edit", "set", "rename", "change", "save",
    "draft", "label", "tag", "mark", "assign"];

/// A request to an app's own API carries its method and path.
fn request(input: &Value) -> Option<(&str, &str)> {
    Some((input["method"].as_str()?, input["path"].as_str()?))
}

/// Whether a connected app's tool is one of the known harmless changes. A request can be anything.
fn harmless(name: &str, input: &Value) -> bool {
    request(input).is_none()
        && !effect(name, input).grave()
        && words(name).first().is_some_and(|first| HARMLESS.contains(&first.as_str()))
}

fn whole(verb: &str, done: &str) -> Effect {
    Effect { verb: verb.into(), done: done.into(), ..Effect::default() }
}

fn sends(verb: &str, done: &str) -> Effect {
    Effect { sends: true, ..whole(verb, done) }
}

/// `name` is the tool's name and `input` what will be sent.
pub fn effect(name: &str, input: &Value) -> Effect {
    // A step on this Mac is allowed one at a time, and a plan is only shown.
    if name.starts_with("mac_") {
        return if name == "mac_plan" { whole("Start", "Started") } else { whole("One time", "Done") };
    }
    // Mercury's own changes. A connected app's tool always carries its connection's name in front.
    match name {
        "save_page" => return whole("Save page", "Saved page"),
        "save_draft" => return whole("Save draft", "Draft saved"),
        "make_file" => return whole("Make the file", "Made the file"),
        "remember" => return whole("Submit for review", "Submitted for review"),
        "add_note" => return whole("Add note", "Added note"),
        "add_task" => return whole("Add task", "Added task"),
        _ => {}
    }
    if let Some((method, path)) = request(input) {
        return requested(method, path, input);
    }
    let said = words(name);
    let Some(first) = said.first().map(String::as_str) else { return plain() };
    let has = |any: &[&str]| said.iter().any(|word| any.contains(&word.as_str()));
    // A look, also behind a service's name such as `stripe_list_payments`.
    let second = said.get(1).map(String::as_str);
    let acts = [&MONEY[..], &DELETING, &SENDING].iter().any(|any| any.contains(&first));
    if LOOKING.contains(&first) || first == "run" || !acts && second.is_some_and(|w| LOOKING[..6].contains(&w)) {
        return plain();
    }
    let thing = said.iter().skip(1).filter(|word| !["a", "an", "the", "new"].contains(&word.as_str()));
    let thing: String = thing.take(3).map(|word| format!(" {word}")).collect();
    let named = |verb: &str, done: &str| whole(&format!("{verb}{thing}"), &format!("{done}{thing}"));
    let delete = || Effect { deletes: true, ..named("Delete", "Deleted") };
    if DELETING.contains(&first) {
        return delete();
    }
    if ENDING.contains(&first) {
        return Effect { deletes: true, ..named("Cancel", "Cancelled") };
    }
    let buys = has(&["order", "orders"]) && has(&["place", "submit", "create", "new"])
        || has(&["invoice"]) && has(&["capture"]);
    if has(&MONEY) || buys {
        return paying(&said, input);
    }
    if has(&DELETING) {
        return delete();
    }
    if has(&SENDING) {
        return sends("Send", "Sent");
    }
    // Cancelling is just as final when the name puts it after the thing.
    if let Some(at) = said.iter().position(|word| ENDING.contains(&word.as_str())) {
        let of = if at + 1 < said.len() { &said[at + 1..] } else { &said[..at] };
        let of = of.join(" ");
        return Effect { deletes: true, ..whole(&format!("Cancel {of}"), &format!("Cancelled {of}")) };
    }
    if has(&["draft"]) && !has(&["publish", "post"]) {
        return whole("Save draft", "Draft saved");
    }
    let filing = FILING.contains(&first);
    if PUBLIC.contains(&first) || !filing && has(&PUBLIC) {
        return sends("Post", "Posted");
    }
    if !filing && has(&MESSAGES) {
        return sends("Send", "Sent");
    }
    match first {
        "create" | "add" | "open" => named("Create", "Created"),
        "update" | "edit" | "set" | "change" | "rename" => named("Update", "Updated"),
        "save" => named("Save", "Saved"),
        _ => plain(),
    }
}

/// A request to an app's API. The last step of its path can name the action, and it outranks the
/// method: a POST can delete, pay or only keep a draft.
fn requested(method: &str, path: &str, input: &Value) -> Effect {
    if ["GET", "HEAD"].contains(&method) {
        return plain();
    }
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let segments: Vec<&str> = path.split('/').filter(|segment| !segment.is_empty()).collect();
    let last = segments.last().copied().unwrap_or_default();
    let action = words(last.strip_suffix(".json").unwrap_or(last));
    let does = |any: &[&str]| action.iter().any(|word| any.contains(&word.as_str()));
    let mut parts: Vec<String> = segments.iter().flat_map(|s| s.split('.')).flat_map(words).collect();
    parts.retain(|part| !part.chars().any(|c| c.is_ascii_digit()) || part.len() < 3);
    let skipped = ["v1", "v2", "v3", "api", "json", "batch"];
    let thing = parts.iter().rev().find(|p| ![&skipped[..], &DELETING, &SHIFTING].iter().any(|any| any.contains(&p.as_str())));
    let thing = thing.map_or(String::new(), |p| format!(" {}", p.strip_suffix('s').unwrap_or(p)));
    let named = |verb: &str, done: &str| whole(&format!("{verb}{thing}"), &format!("{done}{thing}"));
    if method == "DELETE" || does(&DELETING) {
        return Effect { deletes: true, ..named("Delete", "Deleted") };
    }
    if does(&MONEY) || parts.iter().any(|part| MONEY.contains(&part.as_str())) {
        if does(&ENDING) {
            return Effect { pays: true, ..whole("Cancel payment", "Cancelled payment") };
        }
        return paying(&parts, input);
    }
    if let Some(ending) = action.iter().find(|word| ENDING.contains(&word.as_str())) {
        // The thing is the last earlier step of the path that is not an id or a version.
        let earlier = &segments[..segments.len().saturating_sub(1)];
        let of = earlier.iter().rev().find(|s| *s != &"api" && !s.chars().any(|c| c.is_ascii_digit()));
        let of = of.map_or(String::new(), |s| format!(" {}", words(s).join(" ").trim_end_matches('s')));
        let (verb, done) = if ending == "void" { ("Void", "Voided") } else { ("Cancel", "Cancelled") };
        return Effect { deletes: true, ..whole(&format!("{verb}{of}"), &format!("{done}{of}")) };
    }
    if method == "POST" {
        let only = |nouns: &[&str]| action.len() == 1 && nouns.contains(&action[0].as_str());
        // Outlook keeps a draft when something is posted to a mailbox rather than sent from it.
        let at = |back: usize| segments.len().checked_sub(back).map(|i| segments[i]);
        let mailbox = at(2) == Some("me") || at(3) == Some("users") || segments.contains(&"mailFolders");
        if does(&["create"]) && does(&["reply", "forward"]) {
            return whole("Save draft", "Draft saved");
        }
        if only(&["messages"]) && mailbox {
            let gmail = segments.first() == Some(&"gmail");
            return if gmail { named("Create", "Created") } else { whole("Save draft", "Draft saved") };
        }
        if only(&["comments", "posts", "tweets"]) {
            return sends("Post", "Posted");
        }
        if does(&SENDING) || does(&["post", "schedule", "replies"]) && does(&["message", "ephemeral", "replies"])
            || only(&["messages", "emails", "sms"])
            || parts.iter().any(|part| part == "send")
        {
            return sends("Send", "Sent");
        }
    }
    if method == "POST" && !does(&SHIFTING) {
        named("Create", "Created")
    } else {
        named("Update", "Updated")
    }
}

fn plain() -> Effect {
    Effect { verb: "Allow once".into(), done: "Ran".into(), ..Effect::default() }
}

fn paying(said: &[String], input: &Value) -> Effect {
    let has = |word: &str| said.iter().any(|w| w.starts_with(word));
    let (verb, done) = match () {
        () if has("refund") => ("Refund", "Refunded"),
        () if has("transfer") || has("payout") => ("Transfer", "Transferred"),
        () => ("Pay", "Paid"),
    };
    let mut note = "";
    let sum = match amount(input) {
        Some((number, currency, cents)) => {
            if !cents && !number.contains('.') {
                note = "The amount is shown as the app receives it. Some apps count it in cents.";
            }
            let unit = if cents { " cents" } else { "" };
            match currency {
                Some(currency) => format!(" {number} {currency}{unit}"),
                None => format!(" {number}{unit}, currency not given"),
            }
        }
        None => ", amount unknown".into(),
    };
    Effect { verb: format!("{verb}{sum}"), done: format!("{done}{sum}"), pays: true, note, ..Effect::default() }
}

fn plain_key(key: &str) -> String {
    key.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase()
}

/// The one sum of money in the arguments: the number as written, its currency and whether the name
/// says cents. Two different sums, or a quantity beside a price, are unknown.
pub(crate) fn amount(input: &Value) -> Option<(String, Option<String>, bool)> {
    #[derive(Default)]
    struct Found {
        sums: Vec<(String, bool)>,
        currencies: Vec<String>,
        unclear: bool,
    }
    fn number(value: &Value) -> Option<String> {
        let text = match value {
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            _ => return None,
        };
        let fine = !text.is_empty()
            && text.len() <= 15
            && text.chars().all(|c| c.is_ascii_digit() || c == '.')
            && text.parse::<f64>().is_ok();
        fine.then_some(text)
    }
    fn walk(value: &Value, inside: bool, found: &mut Found) {
        match value {
            Value::Array(items) => items.iter().for_each(|item| walk(item, inside, found)),
            Value::Object(fields) => {
                for (key, value) in fields {
                    let key = plain_key(key);
                    let sum = ["amount", "totalamount", "amounttotal", "total", "price", "unitamount",
                        "amountcents", "amountincents", "amountminor"];
                    if ["currency", "currencycode"].contains(&key.as_str()) {
                        match value.as_str().filter(|c| c.len() == 3 && c.chars().all(|c| c.is_ascii_alphabetic())) {
                            Some(c) => found.currencies.push(c.to_ascii_uppercase()),
                            None => found.unclear = true,
                        }
                    } else if key == "quantity" {
                        found.unclear = true;
                    } else if sum.contains(&key.as_str()) || (inside && key == "value") {
                        match number(value) {
                            Some(n) => found.sums.push((n, key.contains("cents") || key.contains("minor"))),
                            None if value.is_object() => walk(value, true, found),
                            None => found.unclear = true,
                        }
                    } else {
                        walk(value, false, found);
                    }
                }
            }
            _ => {}
        }
    }
    let mut found = Found::default();
    walk(input, false, &mut found);
    found.currencies.sort();
    found.currencies.dedup();
    if found.unclear || found.sums.len() != 1 || found.currencies.len() > 1 {
        return None;
    }
    let (number, cents) = found.sums.pop()?;
    Some((number, found.currencies.pop(), cents))
}

static SECRETS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        // A key starts a word of its own and has an unbroken run, which words joined by hyphens lack.
        r"\bsk-[A-Za-z0-9_-]*?[A-Za-z0-9]{16,}[A-Za-z0-9_-]*",
        r"|\b[sr]k_(?:live|test)_[A-Za-z0-9]{16,}|\bgh[pousr]_[A-Za-z0-9]{30,}",
        r"|\bgithub_pat_[A-Za-z0-9_]{30,}|\bAKIA[0-9A-Z]{16}|\bxox[abprs]-[A-Za-z0-9-]{10,}|\bAIza[0-9A-Za-z_-]{35}",
        r"|\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
        r"|-----BEGIN [A-Z ]*PRIVATE KEY-----(?s:.*?)(?:-----END [A-Z ]*-----|\z)",
        r"|\bBearer [A-Za-z0-9._~+/=-]{20,}",
        r#"|(?i:password|passwd|api[_-]?key|client[_-]?secret)\s*[:=]\s*[^\s"']{8,}"#,
    ))
    .expect("secret patterns")
});

const SECRET_NAMES: [&str; 10] = ["password", "passwd", "secret", "token", "apikey", "authorization",
    "privatekey", "clientsecret", "accesstoken", "refreshtoken"];

/// The same arguments with everything that looks like a secret hidden.
pub fn masked(input: &Value) -> Value {
    match input {
        Value::String(text) => Value::String(SECRETS.replace_all(text, HIDDEN).into_owned()),
        Value::Array(items) => items.iter().map(masked).collect(),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, value)| {
                    let named = SECRET_NAMES.contains(&plain_key(key).as_str());
                    let held = value.as_str().is_some_and(|text| text.len() >= 6);
                    let value = if named && held { HIDDEN.into() } else { masked(value) };
                    (key.clone(), value)
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

pub fn masked_text(text: &str) -> String {
    SECRETS.replace_all(text, HIDDEN).into_owned()
}

/// A call to a connected app the way it arrives: every argument, the familiar ones first and under
/// their usual names, and the long text last. Values are exactly the ones sent.
pub fn layout(input: &Value) -> Value {
    const KNOWN: [(&str, &str, usize); 17] = [
        ("to", "To", 0), ("recipient", "To", 0), ("recipients", "To", 0), ("cc", "Copy", 1),
        ("bcc", "Hidden copy", 2), ("from", "From", 3), ("channel", "Channel", 4),
        ("channelid", "Channel", 4), ("subject", "Subject", 5), ("title", "Title", 6),
        ("summary", "Summary", 7), ("description", "Description", 9), ("text", "Text", 10),
        ("body", "Text", 10), ("message", "Text", 10), ("content", "Text", 10), ("markdown", "Text", 10),
    ];
    fn shown(value: &Value) -> String {
        match value {
            Value::String(text) => text.clone(),
            Value::Array(items) if items.iter().all(Value::is_string) => {
                items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")
            }
            other => format!("{other:#}"),
        }
    }
    let mut rows: Vec<(usize, String, String)> = Vec::new();
    let mut fields: Vec<(&String, &Value)> = Vec::new();
    for (name, value) in input.as_object().into_iter().flatten() {
        match value.as_object() {
            // The fields of a request's body are what arrives.
            Some(inner) if request(input).is_some() && name == "body" => fields.extend(inner),
            _ => fields.push((name, value)),
        }
    }
    for (name, value) in fields {
        let found = KNOWN.iter().find(|known| known.0 == plain_key(name));
        let (label, place) = found.map_or_else(|| (name.clone(), 8), |known| (known.1.into(), known.2));
        rows.push((place, label, shown(value)));
    }
    rows.sort_by_key(|row| row.0);
    rows.into_iter().map(|(_, label, value)| json!([label, value])).collect()
}

/// A tool of a connected app. Its calls leave this computer.
pub fn app(tool: &Tool) -> bool {
    tool.exact.is_none() && !tool.to.is_empty()
}

/// Whether Allow all may answer this call of a connected app.
pub fn together(tool: &Tool, input: &Value) -> bool {
    !app(tool) || harmless(&tool.spec.name, input)
}

/// Which one kind of change a standing yes is for.
pub fn kind_key(tool: &Tool) -> String {
    let whole = json!([tool.spec.name, crate::apps::approval(tool)]).to_string();
    format!("app:{}", hash(&whole))
}

/// Whether the name of a tool or of an argument is about people, or about who can see something.
fn peopled(name: &str) -> bool {
    const WORDS: [&str; 25] = ["cc", "bcc", "guest", "guests", "member", "members", "share", "shares", "shared",
        "sharing", "access", "role", "roles", "public", "notify", "email", "emails", "user", "users", "username",
        "usernames", "assign", "unassign", "watcher", "watchers"];
    // Also found inside a name written as one word.
    const STEMS: [&str; 18] = ["recipient", "attendee", "participant", "invite", "invitation", "visibility",
        "permission", "collaborator", "assignee", "reviewer", "follower", "webhook", "callback", "sendupdate",
        "notification", "sharedwith", "sharewith", "ispublic"];
    let flat = plain_key(name);
    split(name).iter().any(|word| WORDS.contains(&word.as_str())) || STEMS.iter().any(|stem| flat.contains(stem))
}

/// Whether the arguments name people to reach, or change who can see something, at any depth.
fn reaches(input: &Value) -> bool {
    match input {
        Value::Array(items) => items.iter().any(reaches),
        Value::Object(fields) => fields.iter().any(|(name, value)| {
            // Only an argument: a tool that adds to a list is called "add_to_list".
            split(name).iter().any(|word| word == "to") || peopled(name) || reaches(value)
        }),
        _ => false,
    }
}

/// Whether the person may stop being asked about this call: a change inside a connected app that
/// does not send, pay or delete, names nobody to reach and leaves alone who can see something, in
/// their own private chat and on their own word. A request to an app's API can be anything, so it is
/// always asked.
pub fn may_remember(ctx: &Ctx, job: &Entry, tool: &Tool, input: &Value) -> bool {
    let other = ["room", "schedule", "delegatedBy", "parentJob", "planJob", "pageTarget", "handoff", "folderEvent",
        "beside", "handedBy", "outsideWords"]
        .iter()
        .any(|key| job.has(key));
    app(tool)
        && tool.spec.risk == Risk::Write
        && harmless(&tool.spec.name, input)
        && !peopled(tool.spec.name.rsplit("__").next().unwrap_or_default())
        && !reaches(input)
        && masked(input) == *input
        && !other
        && job.scope == "private"
        && job.text("permission") != "Read only"
        && ctx.config.at_desk(&ctx.actor)
        // What a rule gives to somebody is answered each time.
        && matches!(authority::of_call(ctx, job, tool, input), Ok(None | Some(authority::Goes::Free)))
}

fn remembered(ctx: &Ctx, job: &Entry, tool: &Tool, input: &Value) -> Result<bool> {
    if !may_remember(ctx, job, tool, input) {
        return Ok(false);
    }
    let pin = kind_key(tool);
    let found = ctx.all("allowance")?.into_iter().any(|item| {
        item.owner == ctx.actor
            && item.text("agent") == job.text("agent")
            && item.text("pin") == pin
            && (item.text("lasts") == "agent"
                || (item.text("lasts") == "chat" && item.text("thread") == job.text("thread")))
    });
    Ok(found)
}

/// Keeps the standing yes the person chose for this call.
pub fn remember(ctx: &Ctx, job: &Entry, tool: &Tool, input: &Value, lasts: &str) -> Result<()> {
    require(may_remember(ctx, job, tool, input), 403, "This can only be allowed once.")?;
    let lasts = if lasts == "always" { "agent" } else { "chat" };
    let pin = kind_key(tool);
    let fields = json!({
        "lasts": lasts, "app": true, "agent": job.text("agent"), "thread": job.text("thread"), "pin": pin,
        "label": tool.label, "folder": "", "script": "",
    });
    ctx.create("allowance", fields, "private")?;
    let pin = json!(pin);
    let act = Act {
        kind: "setting",
        agent: job.text("agentName"),
        model: job.text("model"),
        destination: &tool.to,
        arguments: Some(&pin),
        decision: lasts,
        outcome: "A change may run without asking",
        ..Act::default()
    };
    actions::add(ctx, &act)
}

fn hash(text: &str) -> String {
    digest(&SHA256, text.as_bytes()).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// One call, as it is compared with what went out before. Only its hash is kept.
pub fn sent_key(input: &Value) -> String {
    hash(&crate::apps::canonical(input))
}

fn went(job: &Entry, tool: &str, input: Option<&Value>) -> bool {
    let key = input.map(sent_key);
    job.items("priorSent").iter().any(|sent| {
        // A call that got an error may or may not have happened, so it is asked about, not refused.
        let same = |key: &String| sent["args"] == key.as_str() && sent["uncertain"] != true;
        sent["tool"] == tool && key.as_ref().is_none_or(same)
    })
}

/// The last word on a call to a connected app, after the agent's level. `verdict` is what the level
/// says.
pub fn judge(ctx: &Ctx, job: &Entry, tool: &Tool, input: &Value, verdict: Verdict) -> Result<Verdict> {
    if tool.spec.risk == Risk::Read || matches!(verdict, Verdict::Refuse(_)) {
        return Ok(verdict);
    }
    if went(job, &tool.spec.name, Some(input)) {
        return Ok(Verdict::Refuse(ALREADY.into()));
    }
    if matches!(authority::of_call(ctx, job, tool, input)?, Some(authority::Goes::To { .. })) {
        return Ok(Verdict::Ask);
    }
    // And so does anything like what an earlier attempt already did.
    if effect(&tool.spec.name, input).always_asks() || went(job, &tool.spec.name, None) {
        return Ok(Verdict::Ask);
    }
    Ok(match verdict {
        Verdict::Ask if remembered(ctx, job, tool, input)? => Verdict::Run,
        other => other,
    })
}

/// A step that says why something was not done: `limit`, `no` or `failed`.
pub fn refused(job: &mut Entry, text: &str, tool: &str, why: &str) {
    job.push("steps", json!({"at": now(), "text": text, "tool": tool, "why": why}));
}

/// Something that was asked for and did not happen. The interface writes its own line from this.
pub fn undone(job: &mut Entry, name: &str, to: &str, why: &str) {
    let line = json!({"name": name, "to": to, "why": why});
    if !job.items("undone").contains(&line) {
        job.push("undone", line);
    }
}

/// A run that ends while a call still waits says that the call was not made.
pub fn left_undone(job: &mut Entry, status: &str) {
    if status == "completed" || !job.has("modelCall") {
        return;
    }
    let why = match status {
        "denied" => "no",
        "cancelled" if job.text("decision") == "redirected" => "replaced",
        "cancelled" => "stopped",
        _ => "failed",
    };
    let name = job.get("proposal")["name"].as_str().unwrap_or("").to_string();
    let to = job.get("modelCall")["to"].as_str().unwrap_or("").to_string();
    if !name.is_empty() {
        undone(job, &name, &to, why);
    }
}

/// A retry knows what already went out, so that it is not done twice.
pub fn carry(job: &Entry, attempt: &mut Entry) {
    let mut before = job.items("priorSent").to_vec();
    for sent in job.items("sent") {
        // A press on a website that was never seen to arrive may or may not have happened.
        let uncertain = sent["state"] == "failed" || sent["tool"] == "web_press" && sent["state"] != "done";
        before.push(json!({"tool": sent["tool"], "args": sent["args"], "done": sent["done"],
            "to": sent["to"], "at": sent["at"], "uncertain": uncertain, "grave": sent["grave"]}));
    }
    if !before.is_empty() {
        attempt.set("priorSent", before);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_is_named_by_the_tool_and_money_carries_its_amount() {
        let verb = |name: &str, input: Value| effect(name, &input).verb;
        for (name, expected) in [
            ("mail__send_email", "Send"),
            ("desk__createIssue", "Create issue"),
            ("chat__post_message", "Post"),
            ("mail__create_draft", "Save draft"),
            ("mail__send_draft", "Send"),
            ("desk__delete_all", "Delete all"),
            ("desk__list_payments", "Allow once"),
            ("desk__unannotated", "Allow once"),
        ] {
            assert_eq!(verb(name, json!({})), expected, "{name}");
        }
        assert_eq!(verb("bank__create_payment", json!({"amount": "120.00", "currency": "eur"})), "Pay 120.00 EUR");
        assert_eq!(verb("shop__refund", json!({"amount_cents": 500, "currency": "usd"})), "Refund 500 USD cents");
        assert_eq!(verb("bank__pay", json!({"amount": {"value": "7", "currency_code": "GBP"}})), "Pay 7 GBP");
        assert_eq!(verb("bank__pay", json!({"invoice": "7"})), "Pay, amount unknown");
        assert_eq!(verb("bank__pay", json!({"amount": 1, "total": 2, "currency": "EUR"})), "Pay, amount unknown");
        assert_eq!(verb("bank__pay", json!({"price": 3, "quantity": 2})), "Pay, amount unknown");
        let request = json!({"method": "POST", "path": "/v1/refunds", "body": {"amount": 500, "currency": "eur"}});
        let effect = effect("pay__change", &request);
        assert_eq!((effect.verb.as_str(), effect.pays), ("Refund 500 EUR", true));
        assert!(effect.note.contains("cents"));
        assert_eq!(verb("x__change", json!({"method": "DELETE", "path": "/v1/issues/123456"})), "Delete issue");
    }

    #[test]
    fn what_looks_like_a_secret_is_hidden_and_ordinary_words_are_not() {
        let input = json!({"text": "key sk-abcdefghijklmnopqrstuvwx and more", "password": "hunter2hunter",
            "page_token": "next-page-of-results", "note": "The password is long."});
        let shown = masked(&input);
        assert_eq!(shown["text"], format!("key {HIDDEN} and more"));
        assert_eq!(shown["password"], HIDDEN);
        assert_eq!((&shown["page_token"], &shown["note"]), (&input["page_token"], &input["note"]));
    }

    #[test]
    fn a_call_is_laid_out_whole_and_unchanged() {
        let input = json!({"body": "Hi,\n  two spaces", "subject": "Plan", "to": ["a@x.example", "b@x.example"], "priority": 2});
        assert_eq!(
            layout(&input),
            json!([["To", "a@x.example, b@x.example"], ["Subject", "Plan"], ["priority", "2"], ["Text", "Hi,\n  two spaces"]])
        );
    }

    #[test]
    fn money_messages_and_posts_are_found_behind_a_service_name() {
        for name in ["process_refund", "approve_payment", "stripe_create_refund", "wire_transfer", "payments_create"] {
            let effect = effect(name, &json!({}));
            assert!(effect.pays && effect.verb.ends_with("amount unknown"), "{name}: {effect:?}");
        }
        for (name, verb) in [
            ("slack_post_message", "Post"),
            ("slack_message_channel", "Send"),
            ("gmail_send_email", "Send"),
            ("mail__create_email_draft", "Save draft"),
            ("stripe_list_payments", "Allow once"),
            ("mail__label_message", "Allow once"),
        ] {
            assert_eq!(effect(name, &json!({})).verb, verb, "{name}");
        }
    }

    #[test]
    fn a_request_is_named_by_the_last_step_of_its_path() {
        for (method, path, verb, grave) in [
            ("POST", "/gmail/v1/users/me/messages/batchDelete", "Delete message", true),
            ("POST", "/gmail/v1/users/me/messages/18c2f/trash", "Delete message", true),
            ("POST", "/gmail/v1/users/me/messages/18c2f/modify", "Update message", false),
            ("POST", "/gmail/v1/users/me/messages/send", "Send", true),
            ("POST", "/me/messages", "Save draft", false),
            ("POST", "/me/messages/AAMk1/createReply", "Save draft", false),
            ("POST", "/me/sendMail", "Send", true),
            ("POST", "/teams/T1/channels/C1/messages", "Send", true),
            ("POST", "/chat.scheduleMessage", "Send", true),
            ("POST", "/2010-04-01/Accounts/AC1/Messages.json", "Send", true),
            ("POST", "/v1/invoices/in_1/pay", "Pay, amount unknown", true),
            ("POST", "/v1/charges", "Pay, amount unknown", true),
        ] {
            let effect = effect("app_change", &json!({"method": method, "path": path}));
            assert_eq!((effect.verb.as_str(), effect.grave()), (verb, grave), "{method} {path}");
        }
    }

    #[test]
    fn cancelling_and_ordering_are_found_however_the_name_is_worded() {
        for (name, verb) in [
            ("subscriptions_cancel", "Cancel subscriptions"),
            ("stripe_cancel_subscription", "Cancel subscription"),
            ("invoice_void", "Cancel invoice"),
        ] {
            let effect = effect(name, &json!({}));
            assert_eq!((effect.verb.as_str(), effect.deletes), (verb, true), "{name}");
        }
        for name in ["create_order", "createNewOrder", "new_order"] {
            assert!(effect(name, &json!({})).pays, "{name}");
        }
        assert!(!effect("list_cancel_reasons", &json!({})).grave());
        for (path, verb) in [
            ("/v1/subscriptions/sub_1/cancel", "Cancel subscription"),
            ("/v1/invoices/in_1/void", "Void invoice"),
        ] {
            let effect = effect("app_change", &json!({"method": "POST", "path": path}));
            assert_eq!((effect.verb.as_str(), effect.deletes), (verb, true), "{path}");
        }
    }

    #[test]
    fn names_that_reach_people_or_open_things_are_found_in_any_spelling() {
        for name in ["to", "cc", "BCC", "recipients", "toRecipients", "attendee_emails", "guestList", "participants",
            "invitees", "members", "share_with", "sharedWith", "visibility", "accessLevel", "permissions", "role",
            "isPublic", "ispublic", "notify", "sendUpdates", "send_updates", "sendNotifications", "webhookUrl",
            "callback_url", "email", "userIds", "username", "assigneeId", "requested_reviewers"] {
            assert!(reaches(&json!({"event": [{name: "x"}]})), "{name}");
        }
        for name in ["add_member", "addCollaborator", "update_permissions", "share_file", "assign_issue", "set_role"] {
            assert!(peopled(name), "{name}");
        }
        for name in ["create_issue", "add_to_list", "append_row", "update_page", "remember_this"] {
            assert!(!peopled(name), "{name}");
        }
        for name in ["title", "description", "text", "start", "total", "location", "priority", "accessory", "remember"] {
            assert!(!reaches(&json!({name: "x"})), "{name}");
        }
    }

    #[test]
    fn two_lines_of_the_same_price_are_not_one_amount() {
        let input = json!({"currency": "usd", "line_items": [{"unit_amount": 500}, {"unit_amount": 500}]});
        assert_eq!(effect("shop__pay", &input).verb, "Pay, amount unknown");
    }

    #[test]
    fn words_joined_by_hyphens_are_not_a_key() {
        let input = json!({"text": "https://x.example/risk-assessment-for-the-new-vendor and \
            task-management-and-planning-notes and sk-translation-of-the-whole-page"});
        assert_eq!(masked(&input), input);
        let key = json!({"text": "sk-proj-Ab3dEf6hIj9kLm2nOp5q_Rs8t"});
        assert_eq!(masked(&key)["text"], HIDDEN);
    }
}
