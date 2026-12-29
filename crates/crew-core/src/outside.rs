//! Agents hosted elsewhere, reached with text-only A2A messages.
//! No earlier messages or tools leave this computer. A key leaves it only for the address it was
//! entered for, sealed until then.

use std::path::Path;

use std::time::Duration;

use guard::secrets;
use reqwest::header::{HeaderName, HeaderValue};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{self, Act};
use crate::entry::truthy;
use crate::error::{Error, Result, require, valid};
use crate::fields::{Edit, Text, parse};
use crate::module::{Action, Module};
use crate::store::{Config, Ctx, uid};
use crate::web::{canonical, validate_address};

const LIMIT: usize = 800_000;
const UNREADABLE: &str = "Couldn’t read the outside agent’s response. Check the address.";
const ASKS_KEY: &str = "This agent asks for a key. Choose how to sign in and paste it.";
const NOT_BUILT: &str = "This agent asks for a way to sign in that Mercury does not have.";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub url: Text<1, 2048>,
    #[serde(default)]
    pub operator: Text<0, 100>,
    /// The person said yes to this address on a card.
    #[serde(default)]
    pub allow: bool,
    /// `bearer` or `apiKey`, with its `key`. Empty for an agent that asks for none.
    #[serde(default)]
    pub method: Text<0, 10>,
    #[serde(default)]
    pub key: Text<0, 4096>,
}

/// What the person allowed for one agent. An empty one allows only what the start option named.
#[derive(Default)]
pub struct Access {
    /// The origin the person said yes to.
    pub yes: String,
    /// The header that signs Mercury in, and its value.
    pub sign_in: Option<(HeaderName, HeaderValue)>,
}

/// What another server says about itself.
pub struct About {
    pub name: String,
    pub endpoint: String,
    pub description: String,
    /// The ways to sign in it names: `bearer`, `apiKey`, or `key` when it does not say which.
    pub wants: Vec<&'static str>,
    header: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub prompt: Text<1, 6000>,
}

/// The origin of an address the person or the start option allowed.
fn check(config: &Config, url: &str, yes: &str) -> Result<String> {
    valid(url.len() <= 2048, "Missing agent endpoint.")?;
    let origin = validate_address(url)?;
    let enabled = origin == yes || config.agent_origins.contains(&origin);
    require(enabled, 403, "This Agent Card origin is not enabled by the local operator.")?;
    canonical(url, &origin, "Use the canonical server origin.")?;
    Ok(origin)
}

/// `leaving` runs once every check has passed, right before the request goes. An error stops it.
async fn request(
    config: &Config,
    url: &str,
    message: Option<Value>,
    access: &Access,
    leaving: impl FnOnce() -> Result<()>,
) -> Result<Value> {
    let origin = check(config, url, &access.yes)?;
    let unreadable = || Error::new(422, UNREADABLE);
    // An outside agent is a server the person added, and both calls are theirs.
    let (root, refuse) = (config.root(), |why: guard::policy::Refused| Error::new(403, why.message));
    guard::policy::Policy::current(root.as_deref()).custom_server().map_err(refuse)?;
    guard::policy::outbound(root.as_deref(), url, true).map_err(refuse)?;
    guard::net::validate_outbound_url_ssrf(url, origin.starts_with("http://"))
        .await
        .map_err(|_| Error::new(422, "This address points to a private network."))?;
    // Checked again when the name is looked up, so its answer cannot change to a private address.
    let client = guard::net::client_builder()
        .no_proxy()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| unreadable())?;
    leaving()?;
    let mut call = match &message {
        Some(body) => client.post(url).json(body),
        None => client.get(url),
    };
    // Redirects are refused above, so this goes to the checked address and nowhere else.
    if let Some((name, value)) = &access.sign_in {
        call = call.header(name, value);
    }
    let mut reply = call.header("Accept", "application/json").send().await.map_err(|why| {
        let said = if why.is_timeout() {
            "The outside agent did not answer in 15 seconds. Try again."
        } else {
            "Could not reach the outside agent. Check that it is running, then try again."
        };
        Error::new(422, said)
    })?;
    let status = reply.status().as_u16();
    valid(status == 200, &format!("Outside agent returned HTTP {status}."))?;
    let mut data = vec![];
    while let Some(chunk) = reply.chunk().await.map_err(|_| unreadable())? {
        data.extend_from_slice(&chunk);
        valid(data.len() <= LIMIT, "Agent response is too large.")?;
    }
    let reply: Value = serde_json::from_slice(&data).map_err(|_| unreadable())?;
    valid(reply.is_object(), "Expected an Agent Card or message response.")?;
    Ok(reply)
}

/// The origin of `url`, to remember the person's yes by.
pub fn origin(url: &str) -> Result<String> {
    validate_address(url)
}

/// The ways to sign in a card names, and the header of its API key scheme.
fn signing(card: &Value) -> Result<(Vec<&'static str>, String)> {
    let (mut wants, mut header) = (vec![], String::new());
    let schemes = card["securitySchemes"].as_object();
    for scheme in schemes.into_iter().flat_map(|all| all.values()) {
        let text = |key: &str| scheme[key].as_str().unwrap_or("");
        if text("type") == "apiKey" && text("in") == "header" {
            header = text("name").into();
            wants.push("apiKey");
        } else if text("type") == "http" && text("scheme").eq_ignore_ascii_case("bearer") {
            wants.push("bearer");
        }
    }
    let locked = truthy(&card["security"]) || truthy(&card["authentication"]);
    if wants.is_empty() && schemes.is_some_and(|all| !all.is_empty()) {
        require(!locked, 422, NOT_BUILT)?;
    } else if wants.is_empty() && locked {
        wants.push("key");
    }
    Ok((if locked { wants } else { vec![] }, header))
}

/// Read the Agent Card at `p.url`. No key goes with this request. `leaving` is the one of `request`.
pub async fn look(config: &Config, p: &Card, leaving: impl FnOnce() -> Result<()>) -> Result<About> {
    let yes = if p.allow { origin(&p.url)? } else { String::new() };
    let access = Access { yes, sign_in: None };
    let card = request(config, &p.url, None, &access, leaving).await?;
    let (wants, header) = signing(&card)?;
    let endpoint = card["url"].as_str().ok_or_else(|| Error::new(422, "Missing agent endpoint."))?;
    let same = check(config, endpoint, &access.yes)? == check(config, &p.url, &access.yes)?;
    valid(same, "The agent must use the same origin as its card.")?;
    let name = card["name"].as_str().filter(|n| !n.trim().is_empty() && n.trim().chars().count() <= 100);
    let name = name.ok_or_else(|| Error::new(422, "Missing agent name."))?;
    let transport = card.get("preferredTransport").is_none_or(|t| t == "JSONRPC");
    valid(transport, "Only JSON-RPC Agent Cards are supported.")?;
    let description = card["description"].as_str().unwrap_or("").chars().take(1800).collect();
    Ok(About { name: name.into(), endpoint: endpoint.into(), description, wants, header })
}

/// The header for the key the person entered, if they entered one.
pub fn sign_in(method: &str, header: &str, key: &str) -> Result<Option<(HeaderName, HeaderValue)>> {
    let key = key.trim();
    if method.is_empty() {
        valid(key.is_empty(), "Choose how the key signs you in.")?;
        return Ok(None);
    }
    valid(!key.is_empty(), "Paste the key.")?;
    let (name, value) = match method {
        "bearer" => ("authorization", format!("Bearer {key}")),
        "apiKey" => (if header.is_empty() { "x-api-key" } else { header }, key.into()),
        _ => return Err(Error::new(422, NOT_BUILT)),
    };
    // The card names the header, so it may not name one that changes where or how the request goes.
    let unusable = || Error::new(422, NOT_BUILT);
    let name = HeaderName::try_from(name).map_err(|_| unusable())?;
    valid(!["host", "cookie", "content-length", "content-type", "transfer-encoding", "connection"].contains(&name.as_str()), NOT_BUILT)?;
    let mut value = HeaderValue::from_str(&value).map_err(|_| Error::new(422, "This key has characters a key cannot have."))?;
    value.set_sensitive(true);
    Ok(Some((name, value)))
}

/// A way to sign in that the card does not name would fail with every message.
fn asked_for(wants: &[&str], method: &str) -> Result<()> {
    let mut named = vec![];
    for (way, words) in [("apiKey", "an API key"), ("bearer", "a bearer token")] {
        if wants.contains(&way) {
            named.push((way, words));
        }
    }
    if named.is_empty() || named.iter().any(|(way, _)| *way == method) {
        return Ok(());
    }
    let words = named.iter().map(|(_, words)| *words).collect::<Vec<_>>().join(" or ");
    let why = format!("This agent asks for {words}. Choose that under How it signs you in.");
    Err(Error::new(422, why))
}

/// Read the card and make the data of an `outside` entry, without its key.
pub async fn load_card(config: &Config, p: &Card) -> Result<Value> {
    entry(look(config, p, || Ok(())).await?, p)
}

/// The data of an `outside` entry for what a server said about itself.
pub fn entry(about: About, p: &Card) -> Result<Value> {
    valid(about.wants.is_empty() || !p.method.is_empty(), ASKS_KEY)?;
    asked_for(&about.wants, &p.method)?;
    let mut saved = json!({
        "name": about.name, "url": &*p.url, "operator": &*p.operator, "endpoint": about.endpoint,
        "description": about.description,
    });
    if p.allow {
        saved["allowed"] = origin(&p.url)?.into();
    }
    if sign_in(&p.method, &about.header, &p.key)?.is_some() {
        saved["method"] = (*p.method).into();
        saved["header"] = about.header.into();
    }
    Ok(saved)
}

/// Seals the key of one agent for its server, next to the database in `folder`. Returns the name it
/// is kept under and what to store.
pub fn seal(folder: &Path, key: &str, endpoint: &str) -> Result<(String, String)> {
    let field = format!("outside_{}", uid());
    let account = secrets::vault_account(folder, &field);
    let sealed = secrets::seal_bound(folder, &account, key.trim(), endpoint).map_err(|why| Error::new(500, why))?;
    Ok((field, sealed))
}

#[cfg(test)]
thread_local! {
    /// Tests run without the Keychain, so they note which keys were given up.
    static FORGOTTEN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(vec![]) };
}

/// Forgets a sealed key.
pub fn forget(field: &str, sealed: &str) {
    #[cfg(test)]
    FORGOTTEN.with_borrow_mut(|all| all.push(field.into()));
    secrets::delete_sealed(field, sealed);
}

/// Forgets every key kept for the agents whose `column` is `value`, before their records are
/// deleted. Afterwards nothing would name the keys, and they would stay for good.
pub(crate) fn forget_all(db: &Connection, column: &str, value: &str) -> Result<()> {
    let sql = format!(
        "SELECT COALESCE(json_extract(data,'$.keyField'),''),COALESCE(json_extract(data,'$.key'),'') \
         FROM entries WHERE kind IN ('outside','secret') AND {column}=?"
    );
    let mut rows = db.prepare(&sql)?;
    let kept = rows.query_map([value], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in kept {
        let (field, sealed) = row?;
        if !field.is_empty() {
            forget(&field, &sealed);
        }
    }
    Ok(())
}

/// What the person allowed for the agent stored as `agent`, with its key opened for its own server.
pub fn access(folder: &Path, agent: &Value) -> Result<Access> {
    let text = |key: &str| agent[key].as_str().unwrap_or("");
    let mut access = Access { yes: text("allowed").into(), sign_in: None };
    if !text("method").is_empty() {
        let key = secrets::open_bound(folder, text("keyField"), text("key"), text("endpoint"), &[])
            .map_err(|why| Error::new(422, why.to_string()))?;
        access.sign_in = sign_in(text("method"), text("header"), &key)?;
    }
    Ok(access)
}

/// Send one message and return the direct text reply.
pub async fn ask(
    config: &Config,
    endpoint: &str,
    p: &Message,
    access: &Access,
    leaving: impl FnOnce() -> Result<()>,
) -> Result<String> {
    let id = uid();
    let message = json!({"role": "user", "messageId": uid(), "parts": [{"kind": "text", "text": p.prompt}]});
    let body = json!({"jsonrpc": "2.0", "method": "message/send", "id": id, "params": {"message": message}});
    let reply = request(config, endpoint, Some(body), access, leaving).await?;
    let confirmed = reply["id"] == id && !truthy(&reply["error"]);
    valid(confirmed, "The outside agent did not confirm this request.")?;
    let result = &reply["result"];
    valid(
        result["kind"] == "message" && result["role"] == "agent",
        "Only direct text replies are supported. The agent may have received the message.",
    )?;
    let part = |part: &Value| part["text"].as_str().filter(|_| part["kind"] == "text").map(String::from);
    let parts: Option<Vec<_>> = result["parts"].as_array().and_then(|parts| parts.iter().map(part).collect());
    let parts = parts.filter(|parts| !parts.is_empty());
    let text = parts.ok_or_else(|| Error::new(422, "Unsupported reply format."))?.join("\n");
    valid(!text.trim().is_empty(), "The agent returned an empty message.")?;
    Ok(text.chars().take(50_000).collect())
}

fn disconnect(ctx: &Ctx, p: Edit) -> Result<Value> {
    let agent = ctx.own_at(&p.id, "outside", p.version.0)?;
    for turn in ctx.all("outsideTurn")? {
        if turn.text("agent") == agent.id {
            ctx.delete(&turn)?;
        }
    }
    crate::room_guests::removed(ctx, &agent.id)?;
    ctx.delete(&agent)?;
    let act = Act { kind: "disconnect", agent: agent.text("name"), destination: agent.text("endpoint"), ..Act::default() };
    actions::append(ctx.db, &ctx.actor, &Act { decision: "asked by you", outcome: "done", ..act })?;
    forget(agent.text("keyField"), agent.text("key"));
    Ok(Value::Null)
}

/// The sealed key never reaches a window or a download.
pub fn hide_key(item: &mut Value) {
    if item["kind"] == "outside"
        && let Some(item) = item.as_object_mut()
    {
        item.shift_remove("key");
        item.shift_remove("keyField");
    }
}

#[allow(clippy::ptr_arg)] // The type is the hook's.
fn present(_: &Ctx, items: &mut Vec<Value>) -> Result<()> {
    items.iter_mut().for_each(hide_key);
    Ok(())
}

pub static MODULE: Module = Module {
    name: "outside",
    present: Some(present),
    actions: &[Action { name: "outside.remove", run: |ctx, data| disconnect(ctx, parse(data)?) }],
    ..Module::NONE
};

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::account_removal::{self, Confirmation};
    use crate::module::execute;
    use crate::{Store, workspaces};

    const OWNER: &str = "owner@example.invalid";
    const OTHER: &str = "other@example.invalid";

    /// A workspace of the owner's with one outside agent of theirs and one of a former member's.
    fn studio(store: &Store, name: &str, keys: [&str; 2]) -> String {
        let wid = store.write(|db| workspaces::create_workspace(db, &store.config, OWNER, name)).unwrap();
        for (actor, field) in [OWNER, OTHER].into_iter().zip(keys) {
            let data = json!({"name": "Echo", "keyField": field, "key": format!("sealed-{field}")});
            let add = |db: &Connection| {
                Ctx::new(db, &wid, actor, &store.config)?.create("outside", data, "private").map(drop)
            };
            let member = "INSERT OR IGNORE INTO members(workspace,address,role) VALUES(?,?,'member')";
            store.write(|db| {
                db.execute(member, [wid.as_str(), actor])?;
                add(db)
            })
            .unwrap();
        }
        wid
    }

    fn store() -> (tempfile::TempDir, Arc<Store>) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("workspace.sqlite"), Arc::new(Config::default())).unwrap();
        store
            .write(|db| {
                workspaces::introduce(db, OWNER)?;
                workspaces::introduce(db, OTHER)
            })
            .unwrap();
        (dir, store)
    }

    fn forgotten() -> Vec<String> {
        let mut all = FORGOTTEN.with_borrow_mut(std::mem::take);
        all.sort();
        all
    }

    #[test]
    fn deleting_a_workspace_forgets_every_key_kept_for_it() {
        let (_dir, store) = store();
        let wid = studio(&store, "Studio", ["outside_a", "outside_b"]);
        studio(&store, "Kept", ["outside_c", "outside_d"]);
        store
            .edit(&wid, OWNER, |ctx| {
                execute(ctx, "workspace.delete", json!({"name": "Studio", "revision": ctx.revision}))
            })
            .unwrap();
        assert_eq!(forgotten(), ["outside_a", "outside_b"]);
    }

    #[test]
    fn deleting_an_account_forgets_the_keys_that_go_with_it() {
        let (_dir, store) = store();
        let joined = studio(&store, "Theirs", ["outside_a", "outside_b"]);
        // The other person owns it, so only the leaver's own agent goes.
        let swap = "UPDATE members SET role=CASE address WHEN ?2 THEN 'owner' ELSE 'member' END WHERE workspace=?1";
        store.write(|db| Ok(db.execute(swap, [joined.as_str(), OTHER]).map(drop)?)).unwrap();
        studio(&store, "Mine", ["outside_c", "outside_d"]);
        store.write(|db| Ok(db.execute("DELETE FROM members WHERE role='member' AND address=?", [OTHER]).map(drop)?)).unwrap();
        store
            .write(|db| {
                let review = account_removal::preview(db, OWNER)?.as_object().cloned().unwrap_or_default();
                let email = serde_json::from_value(json!(OWNER))?;
                account_removal::remove(db, &store.config, OWNER, &Confirmation { email, review })
            })
            .unwrap();
        // "Mine" goes whole, with the former member's key. In "Theirs" only the leaver's own goes.
        assert_eq!(forgotten(), ["outside_a", "outside_c", "outside_d"]);
    }
}
