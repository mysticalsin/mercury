//! What one waiting call would do, worked out by code from the tool and the arguments that will be
//! sent, never from the model's words. Also what the person allowed ahead of time for a connected
//! app, and what already went out, so that a retry does not send it again.

use std::sync::LazyLock;

use agent_engine::{Risk, Verdict};
use regex::Regex;
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};

use crate::actions::{self, Act};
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
    pub deletes: bool,
    /// What the person should know about the amount.
    pub note: &'static str,
}

impl Effect {
    /// Sending, paying and deleting are answered one at a time, and never ahead of time.
    pub fn grave(&self) -> bool {
        self.pays || self.sends || self.deletes
    }
}

/// The words of a tool's own name, without the connection's prefix.
fn words(name: &str) -> Vec<String> {
    let name = name.rsplit("__").next().unwrap_or(name);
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
const PAYING: [&str; 9] =
    ["pay", "charge", "refund", "transfer", "buy", "purchase", "checkout", "withdraw", "donate"];
const MONEY: [&str; 8] =
    ["payment", "payments", "payout", "payouts", "transfer", "refund", "charge", "money"];
const MAKING: [&str; 11] =
    ["create", "make", "send", "submit", "add", "new", "place", "capture", "confirm", "issue", "execute"];

/// A request to an app's own API carries its method and path.
fn request(input: &Value) -> Option<(&str, &str)> {
    Some((input["method"].as_str()?, input["path"].as_str()?))
}

/// `name` is the tool's name and `input` what will be sent.
pub fn effect(name: &str, input: &Value) -> Effect {
    let mut said = words(name);
    if let Some((method, path)) = request(input) {
        let mut parts: Vec<String> = path.split(['/', '.', '?']).flat_map(words).collect();
        parts.retain(|part| !part.chars().any(|c| c.is_ascii_digit()) || part.len() < 3);
        let verb = match method {
            "DELETE" => "delete",
            "POST" => "create",
            "PUT" | "PATCH" => "update",
            _ => "read",
        };
        let speaks = parts.iter().any(|part| ["send", "messages", "postmessage"].contains(&part.as_str()))
            || path.to_ascii_lowercase().contains("postmessage");
        said = if verb == "create" && speaks {
            vec!["send".into()]
        } else {
            let thing = parts.iter().rev().find(|part| !["v1", "v2", "v3", "api"].contains(&part.as_str()));
            let thing = thing.map(|part| part.strip_suffix('s').unwrap_or(part).to_string());
            let money = verb != "read" && parts.iter().any(|part| MONEY.contains(&part.as_str()));
            let paid = money.then(|| "payment".to_string());
            [verb.to_string()].into_iter().chain(paid.or(thing)).collect()
        };
    }
    let Some(first) = said.first().map(String::as_str) else { return plain() };
    if LOOKING.contains(&first) || first == "run" {
        return plain();
    }
    let has = |any: &[&str]| said.iter().any(|word| any.contains(&word.as_str()));
    let pays = PAYING.contains(&first)
        || (MAKING.contains(&first) && said[1..].iter().any(|word| MONEY.contains(&word.as_str())))
        || (["place", "submit"].contains(&first) && has(&["order"]));
    if pays {
        return paying(&said, input);
    }
    let thing = |skip: &str| {
        let rest = said.iter().skip(1).filter(|word| !["a", "an", "the", "new", skip].contains(&word.as_str()));
        rest.take(3).map(|word| format!(" {word}")).collect::<String>()
    };
    let named = |verb: &str, done: &str| Effect {
        verb: format!("{verb}{}", thing("")),
        done: format!("{done}{}", thing("")),
        ..Effect::default()
    };
    let whole = |verb: &str, done: &str| Effect { verb: verb.into(), done: done.into(), ..Effect::default() };
    if has(&["delete", "remove", "destroy", "trash", "purge"]) {
        return Effect { deletes: true, ..named("Delete", "Deleted") };
    }
    let sending = has(&["send", "reply", "forward"]) || ["email", "message", "invite"].contains(&first);
    if sending {
        return Effect { sends: true, ..whole("Send", "Sent") };
    }
    if has(&["draft"]) && !has(&["publish", "post"]) {
        return whole("Save draft", "Draft saved");
    }
    if ["post", "publish", "comment", "tweet", "announce", "share"].contains(&first) {
        return Effect { sends: true, ..whole("Post", "Posted") };
    }
    match first {
        "create" | "add" | "open" => named("Create", "Created"),
        "update" | "edit" | "set" | "change" | "rename" => named("Update", "Updated"),
        "save" => named("Save", "Saved"),
        _ => plain(),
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
fn amount(input: &Value) -> Option<(String, Option<String>, bool)> {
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
    found.sums.dedup();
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
        r"sk-[A-Za-z0-9_-]{20,}|[sr]k_(?:live|test)_[A-Za-z0-9]{16,}|gh[pousr]_[A-Za-z0-9]{30,}",
        r"|github_pat_[A-Za-z0-9_]{30,}|AKIA[0-9A-Z]{16}|xox[abprs]-[A-Za-z0-9-]{10,}|AIza[0-9A-Za-z_-]{35}",
        r"|eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
        r"|-----BEGIN [A-Z ]*PRIVATE KEY-----(?s:.*?)(?:-----END [A-Z ]*-----|\z)",
        r"|Bearer [A-Za-z0-9._~+/=-]{20,}",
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

/// Which one kind of change a standing yes is for.
pub fn kind_key(tool: &Tool) -> String {
    let whole = json!([tool.spec.name, crate::apps::approval(tool)]).to_string();
    format!("app:{}", hash(&whole))
}

/// Whether the person may stop being asked about this call: a change inside a connected app that
/// does not send, pay or delete, in their own private chat and on their own word. A request to an
/// app's API can be anything, so it is always asked.
pub fn may_remember(ctx: &Ctx, job: &Entry, tool: &Tool, input: &Value) -> bool {
    let other = ["room", "schedule", "delegatedBy", "parentJob", "pageTarget"].iter().any(|key| job.has(key));
    app(tool)
        && tool.spec.risk == Risk::Write
        && request(input).is_none()
        && !effect(&tool.spec.name, input).grave()
        && masked(input) == *input
        && !other
        && job.scope == "private"
        && job.text("permission") != "Read only"
        && ctx.actor == ctx.config.user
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
        sent["tool"] == tool && key.as_ref().is_none_or(|key| sent["args"] == key.as_str())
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
    // Money always asks, and so does anything like what an earlier attempt already did.
    if effect(&tool.spec.name, input).pays || went(job, &tool.spec.name, None) {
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
    for sent in job.items("sent").iter().filter(|sent| sent["state"] != "failed") {
        before.push(json!({"tool": sent["tool"], "args": sent["args"], "done": sent["done"],
            "to": sent["to"], "at": sent["at"]}));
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
}
