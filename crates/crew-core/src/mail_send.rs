//! Sending a mail card from the person's own account, and what is known about how it went.
//!
//! A card carries `delivery`. A press puts it on record and marks it `queued`; an errand then
//! takes it (`sending`) and reports `sent`, `saved` (a draft there), `failed` (certainly not sent)
//! or `unsure` (the answer was lost). Nothing here is ever sent a second time on its own: after a
//! restart or a lost answer Mercury only looks in Sent (`checking`). The message id is Mercury's
//! own, so that it can be found there.

use std::sync::Arc;

use app_directory::directory::Values;
use app_directory::{Connection as Account, Place};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::{self, Act};
use crate::apps::Hub;
use crate::entry::clip;
use crate::fields::{Id, Version, parse};
use crate::jobs::{self, finish, proposed, step, validate_job};
use crate::mail::message_file;
use crate::module::{Action, Errand, Memory, Module};
use crate::{Config, Ctx, Entry, Error, Result, Store, require, uid, valid};

pub static MODULE: Module = Module {
    name: "mail_send",
    actions: &[
        Action { name: "mail.send", run: send },
        Action { name: "mail.check", run: check },
        Action { name: "mail.sent", run: mark_sent },
        Action { name: "mail.close", run: close },
    ],
    errand: Some(next),
    present: Some(|ctx, items| present(ctx, items)),
    ..Module::NONE
};

/// A press that was not acted on within this time is not acted on later.
const STALE: i64 = 2 * 60 * 1000;
const RESTS: &str = "Nothing is sent while this server rests after a restore. The owner starts it under Settings, This server.";
const ON_ITS_WAY: &str = "This mail is on its way. Wait for the answer.";
const UNSURE: &str = "It is not certain whether this mail went. Look in Sent, then choose It was sent or Send again.";
const NOT_FOUND: &str = "Mercury did not find it in Sent yet. It can take a moment to appear there.";
const CANNOT_LOOK: &str = "This connection can only send, so Mercury cannot look in Sent.";
const GONE_LOOK: &str = "The mail account is not available, so Mercury could not look in Sent.";
const CLOSED: &str = "Closed by you.";
const DRAFT_LOST: &str = "The answer was lost, so a draft may be there already. Look in your drafts before saving again.";

/// One of the person's mail accounts and what it may be asked to do.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Mailbox {
    pub id: String,
    pub app: String,
    pub address: String,
    send: bool,
    /// Can keep a draft there.
    draft: bool,
    /// Can read, so Sent can be looked in and a reply stays in its thread.
    pub(crate) look: bool,
}

pub(crate) fn mailbox(account: Account) -> Mailbox {
    let app = match &account.place {
        Place::App { app, .. } => app.clone(),
        _ => String::new(),
    };
    // An account that names no permissions was connected with a key, which has them all.
    let may = |any: &[&str]| {
        let named = |scope: &String| {
            let name = scope.trim_end_matches('/').rsplit('/').next().unwrap_or("");
            any.iter().any(|wanted| wanted.eq_ignore_ascii_case(name))
        };
        account.scopes.is_empty() || account.scopes.iter().any(named)
    };
    let gmail = app == "Gmail";
    let (send, draft, look): (&[&str], &[&str], &[&str]) = if gmail {
        (
            &["mail.google.com", "gmail.modify", "gmail.compose", "gmail.send"],
            &["mail.google.com", "gmail.modify", "gmail.compose"],
            &["mail.google.com", "gmail.modify", "gmail.readonly"],
        )
    } else {
        (&["Mail.Send"], &["Mail.ReadWrite"], &["Mail.ReadWrite", "Mail.Read"])
    };
    Mailbox {
        send: may(send),
        draft: may(draft),
        look: may(look),
        address: account.account.clone().unwrap_or_default(),
        id: account.id,
        app,
    }
}

/// The accounts of the person who asks. Nobody sees another's.
pub(crate) fn accounts(ctx: &Ctx) -> Vec<Mailbox> {
    let Some(hub) = ctx.config.apps.get() else { return vec![] };
    hub.mail_accounts(&ctx.actor).into_iter().map(mailbox).collect()
}

/// An account's own id of a message. It becomes part of an address, so nothing else may be in it.
pub(crate) fn message_id(id: &str) -> bool {
    id.len() <= 512 && id.chars().all(|c| c.is_ascii_alphanumeric() || "_-=+".contains(c))
}

pub(crate) fn state(job: &Entry) -> &str {
    job.get("delivery")["state"].as_str().unwrap_or("")
}

/// Refuses every other answer to a card while its mail may be on its way.
pub(crate) fn held(job: &Entry) -> Result<()> {
    let why = match state(job) {
        "queued" | "sending" | "checking" => ON_ITS_WAY,
        "unsure" => UNSURE,
        _ => return Ok(()),
    };
    Err(Error::new(409, why))
}

/// A new attempt of a card starts without its history, so one that may have left has none.
pub(crate) fn again(job: &Entry) -> Result<()> {
    let closed = state(job) == "unsure" && !jobs::is_active(job);
    require(!closed, 409, "It is not certain whether this mail went. Look in Sent, then ask for a new one if it did not.")?;
    held(job)?;
    valid(state(job) != "sent", "This mail was sent.")
}

/// A card that is closed from elsewhere keeps what is certain about its mail.
pub(crate) fn ended(_: &Ctx, job: &mut Entry) -> Result<()> {
    let (next, why) = match state(job) {
        "queued" => ("failed", "Stopped before it left."),
        "sending" | "checking" => ("unsure", "Stopped before the answer arrived."),
        _ => return Ok(()),
    };
    set(job, next, why);
    Ok(())
}

/// What a card may claim. A draft sends nothing, so a lost answer there is only a draft that may
/// not have been saved. After an earlier try that may have gone, a later failure settles nothing.
fn honest(delivery: &mut Value) {
    let why = delivery["why"].as_str().unwrap_or("").to_string();
    if delivery["mode"] == "draft" && delivery["state"] == "unsure" {
        delivery["state"] = "failed".into();
        delivery["why"] = DRAFT_LOST.into();
    } else if delivery["maybe"] == true && delivery["state"] == "failed" {
        delivery["state"] = "unsure".into();
        delivery["why"] = format!("This try did not go. {why} An earlier one may have.").into();
    }
}

fn set(job: &mut Entry, state: &str, why: &str) {
    let mut delivery = job.get("delivery").clone();
    delivery["state"] = state.into();
    delivery["why"] = why.into();
    honest(&mut delivery);
    job.set("delivery", delivery);
}

fn record(ctx: &Ctx, job: &Entry, kind: &str, decision: &str, outcome: &str) -> Result<()> {
    let delivery = job.get("delivery");
    let part = |key: &str| delivery[key].as_str().unwrap_or("");
    // The service and the account, so that two accounts of one service are told apart.
    let named = format!("{} {}", part("app"), part("from")).trim_end().to_string();
    let act = Act {
        kind,
        agent: job.text("agentName"),
        model: job.text("model"),
        destination: &named,
        arguments: Some(job.get("proposal")),
        decision,
        outcome,
        ..Act::default()
    };
    actions::add(ctx, &act)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Go {
    id: Id,
    version: Version,
    account: String,
    /// Keep it in the account's drafts and send nothing.
    #[serde(default)]
    draft: bool,
    /// Send again although an earlier attempt may have gone.
    #[serde(default)]
    again: bool,
}

/// The person's press. Only this starts a sending, and only at the version they saw.
fn send(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Go = parse(data)?;
    // The card would say "on its way" and never go.
    require(!crate::keep::server::resting(ctx.db)?, 409, RESTS)?;
    let mut job = ctx.own_at(&p.id, "job", p.version.0)?;
    let open = job.text("status") == "waiting" && job.text("wait") == "draft" && proposed(&job) == "email";
    require(open, 409, "This card has already been answered.")?;
    match state(&job) {
        "queued" | "sending" | "checking" => return Err(Error::new(409, ON_ITS_WAY)),
        // Saving a draft would close the card as not sent, which nobody knows.
        "unsure" => require(p.again && !p.draft, 409, UNSURE)?,
        _ => {}
    }
    let maybe = state(&job) == "unsure";
    crate::mail::readable(ctx, &job)?;
    validate_job(ctx, &mut job)?;
    let found = accounts(ctx).into_iter().find(|a| a.id == p.account);
    let account = found.ok_or_else(|| Error::new(422, "This mail account is not connected or not allowed now."))?;
    valid(!p.draft || account.draft, "This connection can only send. It cannot save a draft there.")?;
    valid(p.draft || account.send, "This connection may not send mail.")?;
    // The same id for every attempt of this card, so that any of them is found in Sent.
    let message = job.get("delivery")["id"].as_str().map(String::from).unwrap_or_else(|| {
        let domain = account.address.rsplit_once('@').map_or("mercury.local", |(_, domain)| domain);
        format!("<mercury.{}@{domain}>", uid())
    });
    let mode = if p.draft { "draft" } else { "send" };
    job.set(
        "delivery",
        json!({"state": "queued", "mode": mode, "account": account.id, "app": account.app,
            "from": account.address, "id": message, "at": crate::now(), "maybe": maybe}),
    );
    record(ctx, &job, "send", "approved", "started")?;
    let line = if p.draft { "You asked to save it as a draft there" } else { "You pressed Send" };
    step(&mut job, line, "Drafts");
    ctx.save(&mut job)?;
    Ok(job.view())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Card {
    id: Id,
    version: Version,
}

/// A card whose mail may or may not have gone.
fn unsure(ctx: &Ctx, data: Value) -> Result<Entry> {
    let p: Card = parse(data)?;
    let job = ctx.own_at(&p.id, "job", p.version.0)?;
    require(state(&job) == "unsure", 409, "There is nothing left to check on this card.")?;
    Ok(job)
}

fn check(ctx: &Ctx, data: Value) -> Result<Value> {
    let mut job = unsure(ctx, data)?;
    let account = job.get("delivery")["account"].clone();
    let found = accounts(ctx).into_iter().find(|a| account == a.id.as_str());
    let found = found.ok_or_else(|| Error::new(422, GONE_LOOK))?;
    valid(found.look, CANNOT_LOOK)?;
    record(ctx, &job, "web read", "approved", "started")?;
    set(&mut job, "checking", "");
    ctx.save(&mut job)?;
    Ok(job.view())
}

/// The person looked, and it is there.
fn mark_sent(ctx: &Ctx, data: Value) -> Result<Value> {
    let mut job = unsure(ctx, data)?;
    set(&mut job, "sent", "");
    record(ctx, &job, "confirmed", "marked as sent", "sent")?;
    if jobs::is_active(&job) {
        step(&mut job, "You marked it as sent", "Drafts");
        finish(ctx, &mut job, "completed", "Sent. You confirmed it.")?;
    } else {
        job.set("result", "Sent. You confirmed it.");
        ctx.save(&mut job)?;
    }
    Ok(job.view())
}

/// Puts the card away while nobody knows whether its mail went. It claims neither.
fn close(ctx: &Ctx, data: Value) -> Result<Value> {
    let mut job = unsure(ctx, data)?;
    require(jobs::is_active(&job), 409, "This card is already closed.")?;
    step(&mut job, "You closed it without knowing whether it was sent", "Drafts");
    finish(ctx, &mut job, "cancelled", CLOSED)?;
    Ok(job.view())
}

/// Tells a waiting card which accounts it can go from.
fn present(ctx: &Ctx, items: &mut [Value]) -> Result<()> {
    let waits = |item: &Value| {
        item["kind"] == "job"
            && item["status"] == "waiting"
            && item["owner"] == ctx.actor.as_str()
            && item["proposal"]["tool"] == "email"
    };
    if !items.iter().any(waits) {
        return Ok(());
    }
    let senders = json!(accounts(ctx));
    // A connected account that may not be used now is not one to connect.
    let barred = ctx.config.apps.get().and_then(|hub| hub.mail_barred(&ctx.actor));
    for item in items.iter_mut().filter(|item| waits(item)) {
        item["senders"] = senders.clone();
        if let Some(why) = &barred {
            item["barred"] = why.as_str().into();
        }
    }
    Ok(())
}

/// Takes the oldest card that waits for the network.
fn next(store: &Arc<Store>, db: &Connection, now: i64, _: &mut Memory) -> Result<Option<Errand>> {
    let sql = "SELECT id,owner,workspace FROM entries WHERE kind='job' \
               AND json_extract(data,'$.delivery.state') IN ('queued','sending','checking') ORDER BY rowid LIMIT 1";
    let row = |r: &rusqlite::Row| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?));
    let Some((id, owner, workspace)) = db.query_row(sql, [], row).optional()? else { return Ok(None) };
    let ctx = Ctx::new(db, &workspace, &owner, &store.config)?;
    let Some(mut job) = ctx.load(&id)? else { return Ok(None) };
    let delivery = job.get("delivery").clone();
    let hub = store.config.apps.get().cloned();
    let account = hub.as_ref().and_then(|_| accounts(&ctx).into_iter().find(|a| delivery["account"] == a.id.as_str()));
    let queued = state(&job) == "queued";
    let late = now - delivery["at"].as_i64().unwrap_or(0) > STALE;
    let (Some(hub), Some(account)) = (hub, account) else {
        // Nothing has left for a card that was only queued.
        let (next, why) = if queued { ("failed", "The mail account is not available.") } else { ("unsure", GONE_LOOK) };
        set(&mut job, next, why);
        ctx.save(&mut job)?;
        return Ok(None);
    };
    if queued && (late || job.text("status") != "waiting") {
        set(&mut job, "failed", "It waited too long to leave, so Mercury did not send it.");
        ctx.save(&mut job)?;
        return Ok(None);
    }
    // Found in the middle of a sending, so Mercury stopped before the answer. It only looks, and a
    // draft cut off this way is not in Sent.
    if !queued && delivery["mode"] == "draft" {
        set(&mut job, "unsure", "");
        ctx.save(&mut job)?;
        return Ok(None);
    }
    let looking = !queued;
    set(&mut job, if looking { "checking" } else { "sending" }, "");
    ctx.save(&mut job)?;
    let letter = Letter {
        hub,
        owner: owner.clone(),
        account,
        id: delivery["id"].as_str().unwrap_or("").into(),
        draft: delivery["mode"] == "draft",
        spec: job.get("proposal").clone(),
    };
    let message = letter.id.clone();
    let work = Box::pin(async move { Ok(if looking { letter.look().await } else { letter.deliver().await }) });
    let done = move |db: &Connection, config: &Arc<Config>, _: i64, _: &mut Memory, result: Result<Value>| {
        let ctx = Ctx::new(db, &workspace, &owner, config)?;
        settle(&ctx, &id, &message, result.unwrap_or_else(|_| outcome("unsure", "No answer arrived in time.")))
    };
    Ok(Some(Errand { work, done: Box::new(done) }))
}

fn settle(ctx: &Ctx, id: &str, message: &str, result: Value) -> Result<()> {
    let Some(mut job) = ctx.load(id)? else { return Ok(()) };
    let next = result["state"].as_str().unwrap_or("unsure").to_string();
    let open = matches!(state(&job), "sending" | "checking") || state(&job) == "unsure" && next == "sent";
    if job.get("delivery")["id"] != message || !open {
        return Ok(());
    }
    let mut delivery = job.get("delivery").clone();
    for key in ["state", "why", "link"] {
        delivery[key] = result[key].clone();
    }
    honest(&mut delivery);
    let next = delivery["state"].as_str().unwrap_or("unsure").to_string();
    job.set("delivery", delivery.clone());
    let (app, from) = (delivery["app"].as_str().unwrap_or(""), delivery["from"].as_str().unwrap_or(""));
    record(ctx, &job, "send", "approved", &next)?;
    let done = match next.as_str() {
        "sent" => format!("Sent from {}.", if from.is_empty() { app } else { from }),
        "saved" => format!("Saved in your {app} drafts. Not sent."),
        _ => return ctx.save(&mut job),
    };
    if !jobs::is_active(&job) {
        return ctx.save(&mut job);
    }
    step(&mut job, &done, "Drafts");
    finish(ctx, &mut job, "completed", &done)
}

fn outcome(state: &str, why: &str) -> Value {
    json!({"state": state, "why": why})
}

fn linked(state: &str, link: Option<String>) -> Value {
    json!({"state": state, "why": "", "link": link.filter(|l| l.starts_with("https://") || l.starts_with("http://"))})
}

/// How one request failed.
enum Fail {
    /// The account turned it down, or it never left.
    No(String),
    /// It left and nothing usable came back.
    Lost,
}

/// Looks in Sent for the mail of a card, so that it can count as proof. It is on record before
/// anything leaves. `None` when this connection cannot look.
pub(crate) fn look_in_sent(ctx: &Ctx, job: &Entry) -> Result<Option<futures::future::BoxFuture<'static, Value>>> {
    let delivery = job.get("delivery");
    let account = accounts(ctx).into_iter().find(|a| delivery["account"] == a.id.as_str() && a.look);
    let (Some(hub), Some(account)) = (ctx.config.apps.get().cloned(), account) else { return Ok(None) };
    record(ctx, job, "web read", "approved", "started")?;
    let letter = Letter {
        hub,
        owner: ctx.actor.clone(),
        account,
        id: delivery["id"].as_str().unwrap_or("").into(),
        draft: false,
        spec: job.get("proposal").clone(),
    };
    Ok(Some(Box::pin(async move { letter.look().await })))
}

/// One card on its way to one account.
struct Letter {
    hub: Arc<Hub>,
    owner: String,
    account: Mailbox,
    /// Mercury's own message id.
    id: String,
    draft: bool,
    /// What the card showed.
    spec: Value,
}

impl Letter {
    async fn call(&self, verb: &str, path: &str, query: &[(&str, &str)], body: Option<Value>) -> std::result::Result<Value, Fail> {
        use app_directory::Error as E;
        let query: Values = query.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let answer = self.hub.mail_request(&self.owner, &self.account.id, verb, path, &query, body).await;
        let answer = answer.map_err(|error| match error {
            E::Timeout(_) | E::Unreachable(_) | E::Redirected(_) | E::TooLarge(_) | E::Unread(_) => Fail::Lost,
            other => Fail::No(other.to_string()),
        })?;
        let value: Value = serde_json::from_str(&answer.body).unwrap_or_default();
        match answer.status {
            200..300 => Ok(value),
            408 | 409 | 500.. => Err(Fail::Lost),
            status => {
                let said = value["error"]["message"].as_str().map(|said| format!(": {}", clip(said, 200)));
                let said = said.unwrap_or_default();
                Err(Fail::No(format!("{} answered {status}{said}", self.account.app)))
            }
        }
    }

    fn gmail(&self) -> bool {
        self.account.app == "Gmail"
    }

    fn text(&self, key: &str) -> &str {
        self.spec[key].as_str().unwrap_or("")
    }

    /// The mail being answered, when this account can find it. Its ids mean nothing to another one.
    fn answered(&self) -> Option<&str> {
        let same = matches!(self.text("replyAccount"), "") || self.text("replyAccount") == self.account.id;
        Some(self.text("replyTo")).filter(|id| !id.is_empty() && message_id(id) && same && self.account.look)
    }

    async fn deliver(&self) -> Value {
        let done = if self.gmail() { self.by_gmail().await } else { self.by_outlook().await };
        match done {
            Ok(done) => done,
            Err(Fail::No(why)) => outcome("failed", &why),
            Err(Fail::Lost) if self.draft => outcome("failed", DRAFT_LOST),
            // Nothing is sent again. One look in Sent may settle it.
            Err(Fail::Lost) => {
                let looked = self.look().await;
                if looked["state"] == "sent" {
                    return looked;
                }
                outcome("unsure", "The answer was lost on the way back.")
            }
        }
    }

    /// Before anything is sent, so a failure here is certain.
    fn before(fail: Fail) -> Fail {
        match fail {
            Fail::Lost => Fail::No("The account did not answer before anything was sent.".into()),
            no => no,
        }
    }

    async fn by_gmail(&self) -> std::result::Result<Value, Fail> {
        const MAIL: &str = "/gmail/v1/users/me";
        let mut head = format!("Message-ID: {}\r\n", self.id);
        let mut thread = None;
        if let Some(answered) = self.answered() {
            let query = [("format", "metadata"), ("metadataHeaders", "Message-ID")];
            let found = self.call("GET", &format!("{MAIL}/messages/{answered}"), &query, None).await;
            let found = found.map_err(Self::before)?;
            thread = found["threadId"].as_str().map(String::from);
            let headers = found["payload"]["headers"].as_array().into_iter().flatten();
            let earlier = headers
                .filter(|h| h["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("message-id")))
                .find_map(|h| h["value"].as_str())
                .filter(|v| v.len() < 900 && v.bytes().all(|b| (b' '..=b'~').contains(&b)));
            if let Some(earlier) = earlier {
                head += &format!("In-Reply-To: {earlier}\r\nReferences: {earlier}\r\n");
            }
        }
        let mut fields = self.spec.clone();
        fields["subject"] = self.spec["name"].clone();
        let mut message = json!({"raw": URL_SAFE.encode(message_file(&head, &fields, self.text("text")))});
        if let Some(thread) = thread {
            message["threadId"] = thread.into();
        }
        let page = |place: &str, id: Option<&str>| {
            let user = url::form_urlencoded::byte_serialize(self.account.address.as_bytes()).collect::<String>();
            id.filter(|id| message_id(id)).map(|id| format!("https://mail.google.com/mail/?authuser={user}#{place}/{id}"))
        };
        if self.draft {
            let made = self.call("POST", &format!("{MAIL}/drafts"), &[], Some(json!({"message": message}))).await?;
            return Ok(linked("saved", page("drafts", made["message"]["id"].as_str())));
        }
        let made = self.call("POST", &format!("{MAIL}/messages/send"), &[], Some(message)).await?;
        Ok(linked("sent", page("all", made["id"].as_str())))
    }

    async fn by_outlook(&self) -> std::result::Result<Value, Fail> {
        let people = |key: &str| {
            let list = self.spec[key].as_array().into_iter().flatten();
            list.map(|address| json!({"emailAddress": {"address": address}})).collect::<Vec<_>>()
        };
        // Every list is given, so that a reply goes to exactly who the card shows.
        let message = json!({"subject": self.text("name"), "body": {"contentType": "Text", "content": self.text("text")},
            "toRecipients": people("to"), "ccRecipients": people("cc"), "bccRecipients": people("bcc"),
            "internetMessageId": self.id});
        if !self.account.draft {
            self.call("POST", "/me/sendMail", &[], Some(json!({"message": message}))).await?;
            return Ok(linked("sent", None));
        }
        // A draft first: it carries Mercury's id, and making it sends nothing.
        let made = async {
            let Some(answered) = self.answered() else {
                return self.call("POST", "/me/messages", &[], Some(message.clone())).await;
            };
            let reply = self.call("POST", &format!("/me/messages/{answered}/createReply"), &[], Some(json!({}))).await?;
            let id = reply["id"].as_str().filter(|id| message_id(id));
            let id = id.ok_or_else(|| Fail::No("Outlook did not give the reply an id.".into()))?;
            self.call("PATCH", &format!("/me/messages/{id}"), &[], Some(message.clone())).await
        };
        let made = made.await;
        let made = if self.draft { made? } else { made.map_err(Self::before)? };
        let link = made["webLink"].as_str().map(String::from);
        if self.draft {
            return Ok(linked("saved", link));
        }
        let id = made["id"].as_str().filter(|id| message_id(id));
        let id = id.ok_or_else(|| Fail::No("Outlook did not give the mail an id.".into()))?;
        self.call("POST", &format!("/me/messages/{id}/send"), &[], None).await?;
        // The link of a draft ends when it is sent, so the one in Sent is asked for.
        let link = self.find().await.ok().flatten().flatten();
        Ok(linked("sent", link))
    }

    /// The mail with Mercury's id among the sent ones: `Some(link)` when it is there.
    async fn find(&self) -> std::result::Result<Option<Option<String>>, Fail> {
        if self.gmail() {
            let query = format!("rfc822msgid:{} in:sent", self.id.trim_matches(['<', '>']));
            let found = self.call("GET", "/gmail/v1/users/me/messages", &[("q", &query)], None).await?;
            let user = url::form_urlencoded::byte_serialize(self.account.address.as_bytes()).collect::<String>();
            return Ok(found["messages"][0]["id"].as_str().map(|id| {
                Some(format!("https://mail.google.com/mail/?authuser={user}#all/{id}")).filter(|_| message_id(id))
            }));
        }
        let filter = format!("internetMessageId eq '{}'", self.id.replace('\'', "''"));
        let query = [("$filter", filter.as_str()), ("$select", "id,webLink")];
        let found = self.call("GET", "/me/mailFolders/sentitems/messages", &query, None).await?;
        let first = found["value"].as_array().and_then(|list| list.first());
        Ok(first.map(|mail| mail["webLink"].as_str().map(String::from)))
    }

    /// Only reads. Not finding it never says that it was not sent.
    async fn look(&self) -> Value {
        if !self.account.look {
            return outcome("unsure", CANNOT_LOOK);
        }
        match self.find().await {
            Ok(Some(link)) => linked("sent", link),
            Ok(None) => outcome("unsure", NOT_FOUND),
            Err(Fail::No(why)) => outcome("unsure", &format!("Mercury could not look in Sent. {why}")),
            Err(Fail::Lost) => outcome("unsure", "Mercury could not reach the account to look in Sent."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(app: &str, scopes: &[&str]) -> (bool, bool, bool) {
        let account = json!({"id": "c", "owner": "me", "name": app, "handle": "h", "account": "me@example.invalid",
            "place": {"type": "app", "app": app, "method": "sign-in"}, "status": "connected", "scopes": scopes,
            "connected": 1});
        let found = mailbox(serde_json::from_value(account).unwrap());
        (found.send, found.draft, found.look)
    }

    #[test]
    fn a_connection_that_can_only_send_is_known() {
        assert_eq!(with("Gmail", &["https://www.googleapis.com/auth/gmail.send"]), (true, false, false));
        assert_eq!(with("Outlook", &["https://graph.microsoft.com/Mail.Send", "offline_access"]), (true, false, false));
        assert_eq!(with("Gmail", &["https://www.googleapis.com/auth/gmail.modify"]), (true, true, true));
        assert_eq!(with("Outlook", &["Mail.ReadWrite", "Mail.Send"]), (true, true, true));
        assert_eq!(with("Outlook", &["Mail.Read"]), (false, false, true));
        assert_eq!(with("Gmail", &[]), (true, true, true));
    }
}
