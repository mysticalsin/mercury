//! Secrets an agent may use: a name, the one address it belongs to, and which agents and connected
//! apps may use it. The value is sealed for that address (`guard::secrets`). A model writes
//! `{{secret:Name}}`, and the value is put in only as the call leaves for that address.

use std::path::{Path, PathBuf};

use guard::secrets;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{self, Act};
use crate::entry::Entry;
use crate::error::{Error, Result, require, valid};
use crate::fields::{Edit, Text, parse};
use crate::module::{Action, Module};
use crate::store::{Ctx, uid};

const KIND: &str = "secret";
const OPEN: &str = "{{secret:";
/// Shorter values could not be taken out of a reply again without mangling it.
const SHORTEST: usize = 8;
const IN_ADDRESS: &str = "A secret cannot go in the path. Put it in the query or the body.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Kept {
    #[serde(default)]
    id: String,
    #[serde(default)]
    version: i64,
    name: Text<1, 60>,
    #[serde(default)]
    value: Text<0, 4096>,
    address: Text<1, 2048>,
    #[serde(default)]
    agents: Vec<String>,
    #[serde(default)]
    apps: Vec<String>,
}

fn folder(ctx: &Ctx) -> PathBuf {
    ctx.db.path().and_then(|path| Path::new(path).parent()).unwrap_or(Path::new(".")).to_path_buf()
}

/// Scheme, host and port of an https address, or of one on this computer.
fn origin(address: &str) -> Result<String> {
    let bad = || Error::new(422, "Enter an https address, such as https://api.example.com.");
    let url = url::Url::parse(address).map_err(|_| bad())?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let safe = url.scheme() == "https" || (local && url.scheme() == "http");
    valid(safe && url.username().is_empty() && url.password().is_none() && url.origin().is_tuple(), &bad().message)?;
    Ok(url.origin().ascii_serialization())
}

fn mine(ctx: &Ctx) -> Result<Vec<Entry>> {
    Ok(ctx.all(KIND)?.into_iter().filter(|secret| secret.owner == ctx.actor).collect())
}

fn keep(ctx: &Ctx, p: Kept, current: Option<Entry>) -> Result<Value> {
    let name = &*p.name;
    let plain = name.chars().all(|c| c.is_alphanumeric() || " _.-".contains(c));
    valid(plain, "A name has letters, numbers, spaces, dots, dashes and underscores.")?;
    let taken = mine(ctx)?.iter().any(|other| {
        other.text("name").eq_ignore_ascii_case(name) && current.as_ref().is_none_or(|kept| kept.id != other.id)
    });
    require(!taken, 409, "You already have a secret with this name.")?;
    let address = origin(&p.address)?;
    let mut agents = Vec::new();
    for id in &p.agents {
        let agent = ctx.get(id, "agent")?;
        require(agent.owner == ctx.actor, 403, "Only your own agents can use your secrets.")?;
        agents.push(agent.text("name").to_string());
    }
    let connected = ctx.config.apps.get().map(|hub| hub.all_of(&ctx.actor)).unwrap_or_default();
    let mut apps = Vec::new();
    for id in &p.apps {
        let app = connected.iter().find(|app| &app.id == id);
        apps.push(app.ok_or_else(|| Error::new(422, "Choose one of your connected apps."))?.name.clone());
    }
    let value = &*p.value;
    let held = current.as_ref().filter(|kept| !kept.text("key").is_empty() && kept.text("address") == address);
    if value.is_empty() {
        valid(held.is_some(), "Enter the value. It is kept for one address only.")?;
    } else {
        valid(value.chars().count() >= SHORTEST, "A secret has at least 8 characters.")?;
        valid(!value.contains(char::is_control), "A secret is one line.")?;
    }
    let mut data = json!({"name": name, "address": address, "agents": p.agents, "apps": p.apps});
    let old = current.as_ref().map(|kept| (kept.text("keyField").to_string(), kept.text("key").to_string()));
    let (field, sealed) = if value.is_empty() {
        old.clone().unwrap_or_default()
    } else {
        let folder = folder(ctx);
        let field = format!("secret_{}", uid());
        let account = secrets::vault_account(&folder, &field);
        let sealed = secrets::seal_bound(&folder, &account, value, &address).map_err(|why| Error::new(500, why))?;
        (field, sealed)
    };
    data["keyField"] = field.into();
    data["key"] = sealed.into();
    record(ctx, &address, &json!({"secret": name, "agents": agents, "apps": apps}))?;
    let id = match current {
        Some(mut kept) => {
            kept.data = data.as_object().cloned().unwrap_or_default();
            ctx.save(&mut kept)?;
            if let Some((field, sealed)) = old.filter(|_| !value.is_empty()) {
                secrets::delete_sealed(&field, &sealed);
            }
            kept.id
        }
        None => ctx.create(KIND, data, "private")?.id,
    };
    Ok(json!({"id": id}))
}

fn record(ctx: &Ctx, address: &str, what: &Value) -> Result<()> {
    let act = Act { kind: "setting", destination: address, arguments: Some(what), ..Act::default() };
    actions::add(ctx, &Act { decision: "asked by you", outcome: "done", ..act })
}

fn add(ctx: &Ctx, p: Kept) -> Result<Value> {
    keep(ctx, p, None)
}

fn change(ctx: &Ctx, p: Kept) -> Result<Value> {
    let current = ctx.own_at(&p.id, KIND, p.version)?;
    keep(ctx, p, Some(current))
}

fn remove(ctx: &Ctx, p: Edit) -> Result<Value> {
    let secret = ctx.own_at(&p.id, KIND, p.version.0)?;
    ctx.delete(&secret)?;
    record(ctx, secret.text("address"), &json!({"removed": secret.text("name")}))?;
    secrets::delete_sealed(secret.text("keyField"), secret.text("key"));
    Ok(Value::Null)
}

/// A window learns that a value is there, never what or where it is kept.
#[allow(clippy::ptr_arg)] // The type is the hook's.
fn present(_: &Ctx, items: &mut Vec<Value>) -> Result<()> {
    for item in items.iter_mut().filter(|item| item["kind"] == KIND) {
        if let Some(item) = item.as_object_mut() {
            let here = item.shift_remove("key").is_some_and(|key| key.as_str().is_some_and(|key| !key.is_empty()));
            item.shift_remove("keyField");
            item.insert("here".into(), here.into());
        }
    }
    Ok(())
}

pub static MODULE: Module = Module {
    name: "secrets",
    present: Some(present),
    actions: &[
        Action { name: "secret.add", run: |ctx, data| add(ctx, parse(data)?) },
        Action { name: "secret.change", run: |ctx, data| change(ctx, parse(data)?) },
        Action { name: "secret.remove", run: |ctx, data| remove(ctx, parse(data)?) },
    ],
    ..Module::NONE
};

fn usable(secret: &Entry, agent: &str, app: &str) -> bool {
    let has = |key: &str, id: &str| secret.strings(key).iter().any(|named| *named == id);
    has("agents", agent) && has("apps", app)
}

/// What the model is told about the secrets it may use with one app: their names and addresses.
pub(crate) fn offered(ctx: &Ctx, agent: &str, app: &str) -> Result<String> {
    let found: Vec<String> = mine(ctx)?
        .iter()
        .filter(|secret| usable(secret, agent, app))
        .map(|secret| format!("{OPEN}{}}}}} (only for {})", secret.text("name"), secret.text("address")))
        .collect();
    if found.is_empty() {
        return Ok(String::new());
    }
    let list = found.join(", ");
    Ok(format!(" Secrets you may use here: {list}. Write the mark where the value belongs. You never see the value."))
}

fn marked(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains(OPEN),
        Value::Array(items) => items.iter().any(marked),
        Value::Object(fields) => fields.values().any(marked),
        _ => false,
    }
}

/// Whether a call asks for a secret.
pub(crate) fn asked(input: &Value) -> Result<bool> {
    require(!marked(&input["path"]), 422, IN_ADDRESS)?;
    Ok(marked(input))
}

/// Every value the owner keeps here, to take out of whatever comes back from an app.
pub(crate) struct Hidden(Vec<String>);

impl Hidden {
    pub(crate) fn scrub(&self, text: &str) -> String {
        self.0.iter().fold(text.to_string(), |text, value| {
            // As it is, as JSON writes it, and as an address writes it.
            let quoted = Value::from(value.as_str()).to_string();
            let encoded: String = url::form_urlencoded::byte_serialize(value.as_bytes()).collect();
            [value.as_str(), &quoted[1..quoted.len() - 1], &encoded]
                .iter()
                .fold(text, |text, form| text.replace(form, "[secret]"))
        })
    }
}

/// All of them, not only those one call asks for: a value an earlier call stored outside can come back
/// in any later reply. One that cannot be opened could not be taken out, so then nothing is called.
fn every(folder: &Path, all: &[Entry]) -> Result<Hidden> {
    let mut values = Vec::new();
    for secret in all.iter().filter(|secret| !secret.text("key").is_empty()) {
        let (field, sealed) = (secret.text("keyField"), secret.text("key"));
        let value = secrets::open_bound(folder, field, sealed, secret.text("address"), &[])
            .map_err(|why| Error::new(403, format!("{}: {why}", secret.text("name"))))?;
        values.push(value);
    }
    // The longest first, so that a value holding a shorter one goes whole.
    values.sort_by_key(|value| std::cmp::Reverse(value.len()));
    Ok(Hidden(values))
}

/// The call as it leaves for `address`. A secret that may not go there stops the whole call.
pub(crate) fn fill(ctx: &Ctx, agent: &str, app: &str, address: Option<&str>, input: &Value) -> Result<(Value, Hidden)> {
    let all = mine(ctx)?;
    let folder = folder(ctx);
    let hidden = every(&folder, &all)?;
    let mut open = |name: &str| -> Result<String> {
        let secret = all.iter().find(|secret| secret.text("name") == name);
        let secret = secret.ok_or_else(|| Error::new(422, format!("There is no secret named {name}.")))?;
        require(usable(secret, agent, app), 403, &format!("{name} may not be used by this agent with this app."))?;
        let Some(address) = address else {
            let only = secret.text("address");
            return Err(Error::new(403, format!("{name} only goes to {only}. This app has no web address.")));
        };
        require(!secret.text("key").is_empty(), 422, &format!("The value of {name} is not saved on this computer."))?;
        let value = secrets::open_bound(&folder, secret.text("keyField"), secret.text("key"), address, &[])
            .map_err(|why| Error::new(403, format!("{name}: {why}")))?;
        Ok(value)
    };
    let filled = put(input, &mut open)?;
    Ok((filled, hidden))
}

fn put(value: &Value, open: &mut impl FnMut(&str) -> Result<String>) -> Result<Value> {
    Ok(match value {
        Value::String(text) => {
            let (mut done, mut rest) = (String::new(), text.as_str());
            while let Some((before, after)) = rest.split_once(OPEN) {
                let Some((name, after)) = after.split_once("}}") else { break };
                done.push_str(before);
                done.push_str(&open(name)?);
                rest = after;
            }
            done.push_str(rest);
            done.into()
        }
        Value::Array(items) => Value::Array(items.iter().map(|item| put(item, open)).collect::<Result<_>>()?),
        Value::Object(fields) => Value::Object(
            fields.iter().map(|(key, item)| Ok((key.clone(), put(item, open)?))).collect::<Result<_>>()?,
        ),
        other => other.clone(),
    })
}
