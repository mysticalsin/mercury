//! An agent's own browser: tools to open a page, look at it, press, type, choose, scroll and go back.
//! The host owns the windows and only loads an address or runs a script in one, see [`Pages`].
//! Without a host that does both, no tool here is offered. Everything a page says is data.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Duration;

use agent_engine::Risk;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use url::{Host, Url};
use workspace_core::defense::scrub_secrets;

use crate::actions::{self, Act};
use crate::entry::clip;
use crate::module::{self, Action, Exact, Hook, Module, Tool, ToolContext, ToolOutput};
use crate::store::Config;
use crate::{Ctx, Entry, Error, Result, approval, jobs, now, require, valid};

pub static MODULE: Module = Module {
    name: "browser_tools",
    tools: Some(tools),
    actions: &[
        Action { name: "browser.state", run: state },
        Action { name: "browser.hold", run: hold },
        Action { name: "browser.without", run: without },
    ],
    hooks: &[Hook { on: |job| job.has("agentPage"), failed: Some(let_go), ..Hook::NONE }],
    ..Module::NONE
};

/// An answer from the host's window. The error is in words for the person.
pub type Answer<T> = Pin<Box<dyn Future<Output = std::result::Result<T, String>> + Send>>;

/// The host's windows, one for each agent with its own cookies.
pub trait Pages: Send + Sync {
    /// Loads `url` in the agent's window without bringing it forward.
    fn open(&self, agent: &str, url: &str) -> Answer<()>;
    /// Runs `script` in the page that is open and gives back its value as JSON.
    fn run(&self, agent: &str, script: String) -> Answer<String>;
    /// While the agent drives, its window loads https pages of these websites only, or of any public
    /// one when the list is empty. `None` once the person has it.
    fn fence(&self, agent: &str, sites: Option<Vec<String>>);
    /// Refuses an address whose name leads to this computer or the local network.
    fn reachable(&self, url: &str) -> Answer<()>;
}

/// The one handle the host sets, with what is only true while this process runs.
pub struct Browser {
    pages: Arc<dyn Pages>,
    agents: Mutex<HashMap<String, Seen>>,
}

#[derive(Default)]
struct Seen {
    /// The person has the browser, so the agent waits.
    held: bool,
    /// The last look, which the numbers and the cards speak about.
    page: Option<Arc<Snapshot>>,
}

impl std::fmt::Debug for Browser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Browser")
    }
}

impl Browser {
    pub fn new(pages: Arc<dyn Pages>) -> Self {
        Self { pages, agents: Mutex::default() }
    }

    fn agents(&self) -> MutexGuard<'_, HashMap<String, Seen>> {
        self.agents.lock().unwrap_or_else(|held| held.into_inner())
    }

    fn held(&self, agent: &str) -> bool {
        self.agents().get(agent).is_some_and(|seen| seen.held)
    }

    fn page(&self, agent: &str) -> Option<Arc<Snapshot>> {
        self.agents().get(agent)?.page.clone()
    }

    fn keep(&self, agent: &str, page: Option<Arc<Snapshot>>) {
        self.agents().entry(agent.into()).or_default().page = page;
    }
}

const PAGE: &str = include_str!("browser_page.js");
const SETTLE: Duration = Duration::from_millis(250);
/// Characters an agent types in one go, all of which a card can show.
const TYPED: usize = 2000;
const SECRET: &str = "Mercury never types passwords, codes, card or bank numbers. If the page needs a sign-in, call \
                      web_sign_in.";

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Snapshot {
    url: String,
    title: String,
    text: String,
    more: bool,
    loading: bool,
    /// Still the document from before the last move.
    old: bool,
    sign_in: bool,
    items: Vec<Item>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Item {
    kind: String,
    name: String,
    /// The words the control shows, when it has any.
    shown: String,
    /// Part of a dialog, where a plain "Yes" may do anything.
    dialog: bool,
    href: String,
    /// A link with a script or another role of its own, so pressing it may do anything.
    scripted: bool,
    value: String,
    input: String,
    options: Vec<String>,
    checked: bool,
    sends: bool,
    secret: bool,
    disabled: bool,
    form: Vec<Sent>,
    /// The form holds more than a card can show.
    too_much: bool,
    sig: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Sent {
    name: String,
    value: String,
    hidden: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Open,
    Look,
    Press,
    Type,
    Choose,
    Scroll,
    Back,
    SignIn,
}

impl Step {
    fn word(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Look => "look",
            Self::Press => "press",
            Self::Type => "type",
            Self::Choose => "choose",
            Self::Scroll => "scroll",
            Self::Back => "back",
            Self::SignIn => "sign in",
        }
    }
}

/// The person's own private agent with Browser on, in their own private chat, while things may
/// leave this computer.
fn tools(ctx: &Ctx, agent: &Entry, job: &Entry) -> Result<Vec<Tool>> {
    let Some(browser) = ctx.config.browser.get() else { return Ok(vec![]) };
    let elsewhere = ["room", "pageTarget", "schedule", "delegatedBy", "parentJob", "planJob", "folderEvent", "handoff",
        "browser"];
    if !owned(ctx, agent)
        || job.owner != ctx.actor
        || job.scope != "private"
        || elsewhere.iter().any(|key| job.has(key))
        || guard::policy::on_device_only(ctx.config.root().as_deref())
    {
        return Ok(vec![]);
    }
    let looking = job.text("permission") == "Read only";
    let host = browser.page(&agent.id).and_then(|page| host(&page.url)).unwrap_or_else(|| "A website".into());
    let number = json!({"type": "integer", "description": "Number from the last look"});
    let text = |about: &str| json!({"type": "string", "description": about});
    let object = |fields: Value, required: &[&str]| json!({"type": "object", "properties": fields, "required": required});
    let mut all = vec![
        (Step::Open, "web_open", "Open a website", "Open a public https address in your own browser.",
            object(json!({"url": text("The whole address")}), &["url"])),
        (Step::Look, "web_look", "Look at the page",
            "The open page's text and a numbered list of its links, buttons and fields.", object(json!({}), &[])),
        (Step::Press, "web_press", "Press on a website", "Press a numbered link, button or box.",
            object(json!({"number": number}), &["number"])),
        (Step::Scroll, "web_scroll", "Scroll the page", "Scroll down, or up, to load more of the page.",
            object(json!({"direction": {"type": "string", "enum": ["down", "up"]}}), &[])),
        (Step::Back, "web_back", "Go back a page", "Go back to the page before.", object(json!({}), &[])),
    ];
    if !looking {
        all.push((Step::Type, "web_type", "Type on a website",
            "Replace what a numbered field holds. Dates are YYYY-MM-DD. Never a password, code, card or bank number.",
            object(json!({"number": number, "text": text("The text")}), &["number", "text"])));
        all.push((Step::Choose, "web_choose", "Choose on a website", "Choose an option in a numbered list.",
            object(json!({"number": number, "option": text("The option's words")}), &["number", "option"])));
        all.push((Step::SignIn, "web_sign_in", "Ask you to sign in",
            "Ask the person to sign in themselves on the open page. Use it when a page needs a sign-in.",
            object(json!({}), &[])));
    }
    let tool = |(step, name, label, about, schema): (Step, &str, &str, &str, Value)| {
        // Looking runs side by side only where nothing else can be done.
        let risk = if looking { Risk::Read } else { Risk::Write };
        let mut tool = Tool::new(name, label, risk, about, schema, move |ctx: ToolContext, input: Value| {
            act(step, ctx, input)
        });
        tool.to = host.clone();
        if step == Step::Open {
            // The record of a yes or a no names the website asked for, not the one that is open.
            tool.aim = Some(|input| crate::browser_tools::host(input["url"].as_str()?.trim()));
        }
        tool.outward = step == Step::Press;
        let (id, id_too) = (agent.id.clone(), agent.id.clone());
        tool.weigh = Some(Arc::new(move |ctx: &Ctx, job: &Entry, input: &Value| weigh(ctx, job, &id, step, input)));
        tool.exact = Some(Arc::new(move |ctx: &Ctx, job: &Entry, input: &Value| {
            let mut exact = exact(ctx.config, &id_too, step, input)?;
            if step == Step::Press {
                earlier(job, &mut exact, press_risk(ctx.config, &id_too, input))?;
            }
            Ok(exact)
        }));
        tool
    };
    Ok(all.into_iter().map(tool).collect())
}

fn owned(ctx: &Ctx, agent: &Entry) -> bool {
    agent.owner == ctx.actor
        && ctx.config.at_desk(&ctx.actor)
        && agent.scope == "private"
        && agent.contains("tools", "Browser")
}

fn host(url: &str) -> Option<String> {
    Url::parse(url).ok()?.host_str().map(str::to_owned)
}

/// A public https website that the workspace allows. No numbers, local names or sign-ins in it.
fn website(config: &Config, address: &str) -> Result<Url> {
    let refused = || Error::new(422, "Only public https websites can be opened.");
    let url = Url::parse(address).map_err(|_| refused())?;
    let Some(Host::Domain(name)) = url.host() else { return Err(refused()) };
    let name = name.trim_end_matches('.');
    let public = name.contains('.') && !name.ends_with(".localhost") && !name.ends_with(".local");
    let plain = url.username().is_empty() && url.password().is_none() && address.len() <= 2048;
    if url.scheme() != "https" || !public || !plain {
        return Err(refused());
    }
    let origin = url.origin().ascii_serialization();
    require(
        config.sites.is_empty() || config.sites.contains(&origin),
        403,
        "This website isn’t allowed in this workspace.",
    )?;
    Ok(url)
}

/// Whether a control's words say that pressing it does something that cannot be taken back.
fn consequential(name: &str) -> bool {
    static WORDS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(send|submit|post|publish|buy|purchase|pay|order|check ?out|place|delete|remove|erase|trash|destroy|purge|wipe|drop|discard|revoke|disconnect|follow|unfollow|connect|join|leave|confirm|book|reserve|subscribe|unsubscribe|donate|transfer|sign ?up|register|apply|accept|agree|cancel|save|update|share|reply|comment|invite|yes|ok|okay|withdraw|sell|deactivate|terminate|close (?:(?:my|your|the|this) )?account|upgrade|downgrade|bid|redeem|renew|trade|envoyer|soumettre|publier|acheter|payer|commander|supprimer|confirmer|réserver|s.abonner|enregistrer|oui|retirer|vendre|résilier|désactiver)\b",
        )
        .expect("words")
    });
    WORDS.is_match(name)
}

/// A link with a web address and a name, which the card can show.
fn leads(item: &Item) -> bool {
    item.kind == "link" && (item.href.starts_with("https://") || item.href.starts_with("http://")) && !item.name.is_empty()
}

/// An address without the part after `#`.
fn document(url: &str) -> &str {
    url.split('#').next().unwrap_or("")
}

/// How risky pressing this control of the page at `from` is. Only a link that just leads to another
/// page reads.
fn pressing(item: &Item, from: &str) -> Risk {
    if item.sends
        || item.name.is_empty()
        || consequential(&item.name)
        || consequential(&item.shown)
        || item.dialog && item.kind == "button"
    {
        Risk::High
    } else if leads(item) && !item.scripted && document(&item.href) != document(from) {
        Risk::Read
    } else {
        Risk::Write
    }
}

/// The same for the page the agent has open now.
fn press_risk(config: &Config, agent: &str, input: &Value) -> Risk {
    let page = config.browser.get().and_then(|browser| browser.page(agent));
    let found = page.as_deref().and_then(|page| Some(pressing(item(page, input).ok()?.1, &page.url)));
    found.unwrap_or(Risk::High)
}

/// What an earlier attempt pressed. A press that sends, buys or deletes and is known to have arrived
/// is not repeated. The card of a later one says that something may have gone already. Opening a tab
/// or showing more is neither.
fn earlier(job: &Entry, exact: &mut Exact, risk: Risk) -> Result<()> {
    let key = approval::sent_key(&json!(exact.pin));
    let pressed = || job.items("priorSent").iter().filter(|sent| sent["tool"] == "web_press");
    let arrived = pressed().any(|sent| sent["args"] == key.as_str() && sent["uncertain"] != true);
    require(!arrived || risk != Risk::High, 409, approval::ALREADY)?;
    if let Some(last) = pressed().rfind(|sent| sent["uncertain"] == true || sent["grave"] == true) {
        let said = |key: &str| last[key].as_str().unwrap_or("").to_string();
        exact.card += &format!(
            "\nAn earlier attempt already pressed on {}, so this may have gone already: {}",
            said("to"),
            said("done")
        );
    }
    Ok(())
}

fn number(input: &Value) -> Option<usize> {
    let value = &input["number"];
    // Models also send numbers as text.
    let number = value.as_u64().or_else(|| value.as_str()?.trim().parse().ok())?;
    usize::try_from(number).ok()
}

fn item<'a>(page: &'a Snapshot, input: &Value) -> Result<(usize, &'a Item)> {
    let found = number(input).and_then(|n| Some((n, page.items.get(n.checked_sub(1)?)?)));
    found.ok_or_else(|| Error::new(422, "There is no control with this number. Look at the page again."))
}

/// Whether this run has read something of the person's that an address or a field could carry away.
/// `readPrivate` marks what came from files, apps and the computer.
pub(crate) fn private_material(job: &Entry) -> bool {
    ["readPrivate", "notes", "evidence", "citations", "attachments"].iter().any(|key| match job.get(key) {
        Value::Bool(read) => *read,
        Value::Array(list) => !list.is_empty(),
        Value::Object(map) => !map.is_empty(),
        _ => false,
    })
}

/// Whether a page of another website was read. A signed-in page is as private as a note, and Mercury
/// cannot tell which pages are.
fn read_elsewhere(job: &Entry, site: &str) -> bool {
    job.strings("sitesRead").iter().any(|read| read != site)
}

fn weigh(ctx: &Ctx, job: &Entry, agent: &str, step: Step, input: &Value) -> Risk {
    let page = ctx.config.browser.get().and_then(|browser| browser.page(agent));
    match step {
        Step::Look | Step::Scroll | Step::Back => Risk::Read,
        Step::SignIn => Risk::High,
        Step::Open => {
            let url = input["url"].as_str().unwrap_or("").trim();
            let carries = private_material(job) || read_elsewhere(job, &host(url).unwrap_or_default());
            // Only an address a person typed is theirs: a task a model wrote may carry anything in one.
            let written = ["beside", "handedBy", "planJob"].iter().any(|key| job.has(key));
            if carries && (written || !job.text("prompt").contains(url)) { Risk::High } else { Risk::Read }
        }
        Step::Type | Step::Choose => {
            let site = page.and_then(|page| host(&page.url)).unwrap_or_default();
            if private_material(job) || read_elsewhere(job, &site) { Risk::High } else { Risk::Write }
        }
        Step::Press => {
            let risk = press_risk(ctx.config, agent, input);
            // Something an earlier attempt pressed may have gone, so nothing more is pressed without a yes.
            let unsure = |sent: &Value| sent["tool"] == "web_press" && sent["uncertain"] == true;
            if risk != Risk::Read && job.items("priorSent").iter().any(unsure) { Risk::High } else { risk }
        }
    }
}

fn card_digits(text: &str) -> bool {
    static RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d(?:[ -]?\d){12,18}").expect("digits"));
    RUN.find_iter(text).any(|found| {
        let digits = found.as_str().chars().filter_map(|c| c.to_digit(10)).rev().enumerate();
        digits.map(|(i, d)| if i % 2 == 1 { d * 2 / 10 + d * 2 % 10 } else { d }).sum::<u32>() % 10 == 0
    })
}

pub(crate) fn secret_text(text: &str) -> bool {
    static IBAN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){3,7}(?: ?[A-Z0-9]{1,3})?\b").expect("iban"));
    card_digits(text) || IBAN.is_match(text) || scrub_secrets(text).redacted_count > 0
}

const REFUSERS: [&str; 4] = ["accounts.google.com", "google.com", "appleid.apple.com", "login.microsoftonline.com"];

/// What one call would do, in the person's words. The pin changes with anything that changes it.
fn exact(config: &Config, agent: &str, step: Step, input: &Value) -> Result<Exact> {
    let page = config.browser.get().and_then(|browser| browser.page(agent));
    let open = || page.clone().ok_or_else(|| Error::new(422, "Look at the page first."));
    let said = |key: &str| input[key].as_str().unwrap_or("");
    let (card, pin) = match step {
        Step::Look | Step::Scroll | Step::Back => (step.word().to_string(), step.word().to_string()),
        Step::Open => {
            let url = website(config, said("url").trim())?;
            (format!("Open: {url}"), url.to_string())
        }
        Step::SignIn => {
            let page = open()?;
            let site = host(&page.url).unwrap_or_default();
            let mut card = format!(
                "Website: {site}\nSign in yourself in this agent’s browser, then press Continue. Mercury never types \
                 your password or codes.\nGo on without it, and the answer says what was left out."
            );
            if REFUSERS.contains(&site.as_str()) {
                card += "\nThis site often refuses sign-in inside built-in browsers. If it does, connect the account \
                         under Settings, Connections, or go on without it.";
            }
            (card, format!("sign in {site}"))
        }
        Step::Press => {
            let page = open()?;
            let (_, item) = item(&page, input)?;
            require(
                !item.too_much,
                422,
                "This form holds more than a card can show. Ask the person to send it in the browser.",
            )?;
            if (item.sends && !item.href.is_empty()) || leads(item) {
                website(config, &item.href)?;
            }
            let name = if item.name.is_empty() { "(a control without a name)" } else { &item.name };
            let shown = if item.shown.is_empty() { name } else { &item.shown };
            let mut card = format!("Website: {}\nPress: {shown}", host(&page.url).unwrap_or_default());
            if shown != name && !item.name.is_empty() {
                card += &format!("\nThe page also calls it: {name}");
            }
            if item.sends {
                if !item.href.is_empty() {
                    card += &format!("\nIt goes to: {}", item.href);
                }
                card += "\nIt sends this form:";
                for sent in &item.form {
                    let by = if sent.hidden { " (set by the page)" } else { "" };
                    card += &format!("\n{}{by}: {}", sent.name, sent.value);
                }
                if item.form.is_empty() {
                    card += "\n(no values)";
                }
            } else if leads(item) {
                card += &format!("\nIt opens: {}", item.href);
            }
            (card, json!([page.url, item.sig]).to_string())
        }
        Step::Type | Step::Choose => {
            let page = open()?;
            let (_, item) = item(&page, input)?;
            let key = if step == Step::Type { "text" } else { "option" };
            let text = input[key].as_str().ok_or_else(|| Error::new(422, format!("{key} must be a text.")))?;
            require(!item.secret && !secret_text(text), 403, SECRET)?;
            valid(text.chars().count() <= TYPED, "Type up to 2,000 characters at a time.")?;
            let what = if step == Step::Type { "Type into" } else { "Choose in" };
            let card = format!("Website: {}\n{what}: {}\n{text}", host(&page.url).unwrap_or_default(), item.name);
            (card, json!([page.url, item.sig, text]).to_string())
        }
    };
    Ok(Exact { card, pin, chat: false, always: None, script: String::new() })
}

/// What the person sees while the agent works.
fn doing(step: Step, site: &str) -> String {
    match step {
        Step::Open => format!("Opening {site}"),
        Step::Look | Step::Scroll | Step::Back | Step::SignIn => format!("Reading {site}"),
        Step::Press => format!("Pressing on {site}"),
        Step::Type | Step::Choose => format!("Filling in on {site}"),
    }
}

async fn show(ctx: &ToolContext, doing: String) -> Result<()> {
    let agent = ctx.agent.clone();
    ctx.edit(move |ctx, job, _| {
        job.set("agentPage", json!({"agent": agent, "doing": doing}));
        ctx.save(job)
    })
    .await
}

fn browser(config: &Config) -> Result<&Browser> {
    config.browser.get().ok_or_else(|| Error::new(422, "There is no browser here."))
}

/// Waits while the person has the browser. A stop ends the wait with the run.
async fn wait_turn(ctx: &ToolContext) -> Result<()> {
    let browser = browser(&ctx.store.config)?;
    let mut told = false;
    while browser.held(&ctx.agent) {
        if !told {
            show(ctx, "Waiting while you use the browser".into()).await?;
            told = true;
        }
        tokio::time::sleep(SETTLE).await;
        ctx.edit(|_, _, _| Ok(())).await?;
    }
    Ok(())
}

async fn script(browser: &Browser, agent: &str, request: Value) -> Result<Value> {
    let ran = browser.pages.run(agent, format!("({PAGE})({request})")).await.map_err(|why| Error::new(422, why))?;
    let unreadable = || Error::new(422, "The page did not answer.");
    let mut value: Value = serde_json::from_str(&ran).map_err(|_| unreadable())?;
    // Some hosts hand the value back as a text of its own.
    if let Value::String(inner) = &value {
        value = serde_json::from_str(inner).map_err(|_| unreadable())?;
    }
    require(value["ok"].is_boolean(), 422, "The page did not answer.")?;
    Ok(value)
}

/// Whether this step loads another document.
fn moves(step: Step, before: Option<&Snapshot>, input: &Value) -> bool {
    match step {
        Step::Open | Step::Back => true,
        Step::Press => before.is_some_and(|page| {
            item(page, input).is_ok_and(|(_, item)| leads(item) && document(&item.href) != document(&page.url))
        }),
        _ => false,
    }
}

/// Looks until the page has loaded, and after a move from the address `from` until it is another
/// page. A page the workspace does not allow, or one inside the local network, is closed again unread.
async fn look(ctx: &ToolContext, from: Option<&str>) -> Result<Arc<Snapshot>> {
    let browser = browser(&ctx.store.config)?;
    let mut tries = 0;
    let page = loop {
        let looked = script(browser, &ctx.agent, json!({"op": "look"})).await;
        let page = looked.and_then(|value| {
            serde_json::from_value::<Snapshot>(value).map_err(|_| Error::new(422, "Mercury could not read this page."))
        });
        tries += 1;
        // A single-page website changes its address and keeps the document, mark and all.
        let waits = |page: &Snapshot| {
            page.loading || from.is_some_and(|from| page.url == "about:blank" || page.old && page.url == from)
        };
        match page {
            Ok(page) if tries >= 40 || !waits(&page) => break page,
            Err(error) if tries >= 8 => {
                browser.keep(&ctx.agent, None);
                return Err(error);
            }
            _ => tokio::time::sleep(SETTLE).await,
        }
    };
    if page.url != "about:blank" {
        let allowed = match website(&ctx.store.config, &page.url) {
            // A redirect or a page's own script can end up anywhere.
            Ok(_) => browser.pages.reachable(&page.url).await.map_err(|why| Error::new(422, why)),
            Err(error) => Err(error),
        };
        if let Err(error) = allowed {
            browser.keep(&ctx.agent, None);
            let _ = browser.pages.open(&ctx.agent, "about:blank").await;
            return Err(error);
        }
        let site = host(&page.url).unwrap_or_default();
        ctx.edit(move |ctx, job, _| {
            if !job.contains("sitesRead", &site) {
                job.push("sitesRead", site);
                ctx.save(job)?;
            }
            Ok(())
        })
        .await?;
    }
    let page = Arc::new(page);
    browser.keep(&ctx.agent, Some(page.clone()));
    Ok(page)
}

/// The row written before anything goes to a website: the site and the step, never typed words.
async fn record(ctx: &ToolContext, step: Step, address: String) -> Result<()> {
    let approved = ctx.approved;
    ctx.edit(move |ctx, job, _| {
        let act = Act {
            kind: "browser",
            agent: job.text("agentName"),
            model: job.text("model"),
            destination: &address,
            decision: if approved { "approved" } else { "allowed without asking" },
            outcome: step.word(),
            ..Act::default()
        };
        actions::add(ctx, &act)
    })
    .await
}

/// Written before a press goes, in the shape a connected app's call has, so that the reply and a
/// retry read it the same way. It stays "started", an unknown outcome, until the page was read.
async fn leaving(ctx: &ToolContext, press: &Exact, site: String, shown: &str, grave: bool) -> Result<()> {
    let args = approval::sent_key(&json!(press.pin));
    let card = approval::masked_text(&press.card);
    let done = approval::masked_text(&format!("Pressed {shown}"));
    ctx.edit(move |ctx, job, _| {
        job.push("sent", json!({"tool": "web_press", "args": args, "to": site, "at": now(), "done": done,
            "state": "started", "grave": grave, "view": [["What was pressed", card]], "raw": card}));
        ctx.save(job)
    })
    .await
}

/// The press that was just written down arrived, or else never reached the page and is taken back.
async fn ended(ctx: &ToolContext, arrived: bool) {
    // Once the run has ended there is nothing to change, and the row reads as unknown.
    let _ = ctx
        .edit(move |ctx, job, _| {
            if let Some(Value::Array(sent)) = job.data.get_mut("sent")
                && let Some(at) = sent.iter().rposition(|row| row["tool"] == "web_press" && row["state"] == "started")
            {
                if arrived {
                    sent[at]["state"] = "done".into();
                } else {
                    sent.remove(at);
                }
            }
            ctx.save(job)
        })
        .await;
}

/// A press that went, or may have, is never reported as not done.
fn unsure(error: &Error) -> ToolOutput {
    said_text(format!(
        "The control was pressed, or may have been, but what happened next could not be read: {} Whether it took \
         effect is not certain. Do not press it again unless the person asks you to.",
        error.message
    ))
}

fn told(page: &Snapshot, before: Option<&Snapshot>) -> String {
    let change = match before {
        None => "",
        Some(old) if old.url != page.url => "The address changed.\n",
        Some(old) if old.text != page.text || old.items.len() != page.items.len() => "The page changed.\n",
        Some(old) if old.items.iter().zip(&page.items).any(|(a, b)| a.value != b.value || a.checked != b.checked) => {
            "A value on the page changed.\n"
        }
        Some(_) => "Nothing you can see on the page changed.\n",
    };
    let mut out = format!("{change}Address: {}\nTitle: {}\n", page.url, page.title);
    if page.sign_in {
        out += "This page asks for a sign-in. Leave its fields empty and call web_sign_in.\n";
    }
    out += "\nControls:\n";
    for (i, item) in page.items.iter().enumerate() {
        let kind = match item.input.as_str() {
            "date" | "time" | "datetime-local" => format!("{} field", item.input),
            _ => item.kind.clone(),
        };
        out += &format!("{} {kind} \"{}\"", i + 1, item.name);
        if !item.shown.is_empty() && item.shown != item.name {
            out += &format!(" shows \"{}\"", item.shown);
        }
        if !item.value.is_empty() {
            out += &format!(" = \"{}\"", item.value);
        }
        if matches!(item.kind.as_str(), "checkbox" | "radio") {
            out += if item.checked { " (ticked)" } else { " (not ticked)" };
        }
        if !item.options.is_empty() {
            out += &format!(" options: {}", item.options.join(" | "));
        }
        if item.sends {
            out += " (sends the form)";
        }
        if item.secret {
            out += " (only the person may fill this)";
        }
        if item.disabled {
            out += " (switched off)";
        }
        out.push('\n');
    }
    let more = if page.more { "\n[More on the page than is shown. Scroll or follow a link.]" } else { "" };
    format!("{out}\nPage text:\n{}{more}", page.text)
}

async fn act(step: Step, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let config = ctx.store.config.clone();
    let browser = browser(&config)?;
    wait_turn(&ctx).await?;
    require(
        !guard::policy::on_device_only(config.root().as_deref()),
        403,
        "On-device only is on, so nothing was sent.",
    )?;
    let before = browser.page(&ctx.agent);
    let said = |key: &str| input[key].as_str().unwrap_or("").to_string();
    if step == Step::SignIn {
        let without = ctx
            .edit(|ctx, job, _| {
                let chosen = job.remove("withoutSignIn") == json!(true);
                ctx.save(job)?;
                Ok(chosen)
            })
            .await?;
        if without {
            return Ok(said_text(
                "The person chose to go on without signing in. Do what can be done without it, and say in your \
                 answer what you left out."
                    .into(),
            ));
        }
    }
    let address = match step {
        Step::Open => website(&config, said("url").trim())?.to_string(),
        _ => before.as_ref().map(|page| page.url.clone()).unwrap_or_default(),
    };
    let site = host(&address).unwrap_or_else(|| "a website".into());
    // The yes, or the rule, was for exactly what the last look showed.
    let mut press = None;
    if matches!(step, Step::Press | Step::Type | Step::Choose) {
        let now = exact(&config, &ctx.agent, step, &input)?;
        require(
            ctx.pin.as_deref() == Some(now.pin.as_str()),
            409,
            "The page changed after this was allowed. Nothing was done. Look at it again.",
        )?;
        // A press that can change something is written down, like a call to a connected app.
        let changes = before.as_deref().filter(|_| step == Step::Press).and_then(|page| {
            let (_, item) = item(page, &input).ok()?;
            let shown = if item.shown.is_empty() { &item.name } else { &item.shown };
            let risk = pressing(item, &page.url);
            (risk != Risk::Read).then(|| (shown.clone(), risk == Risk::High))
        });
        press = changes.map(|(shown, grave)| (now, shown, grave));
    }
    show(&ctx, doing(step, &site)).await?;
    // Held for as long as the run lasts, see `let_go`.
    browser.pages.fence(&ctx.agent, Some(config.sites.clone()));
    if !matches!(step, Step::Look | Step::SignIn) {
        record(&ctx, step, address.clone()).await?;
    }
    let moved = moves(step, before.as_deref(), &input);
    let mut from = String::new();
    if moved {
        // There may be no page yet to mark.
        let marked = script(browser, &ctx.agent, json!({"op": "mark"})).await.unwrap_or_default();
        from = marked["url"].as_str().unwrap_or_default().into();
    }
    let request = match step {
        Step::Open => {
            browser.pages.open(&ctx.agent, &address).await.map_err(|why| Error::new(422, why))?;
            None
        }
        Step::Look | Step::SignIn => None,
        Step::Scroll => Some(json!({"op": "scroll", "down": said("direction") != "up"})),
        Step::Back => Some(json!({"op": "back"})),
        Step::Press | Step::Type | Step::Choose => {
            let page = before.as_deref().ok_or_else(|| Error::new(422, "Look at the page first."))?;
            let (n, item) = item(page, &input)?;
            if step == Step::Press && item.href.starts_with("http") {
                browser.pages.reachable(&item.href).await.map_err(|why| Error::new(422, why))?;
            }
            let op = match step {
                Step::Press => "press",
                Step::Type => "type",
                _ => "choose",
            };
            Some(json!({"op": op, "n": n, "sig": item.sig, "text": said("text"), "option": said("option")}))
        }
    };
    if let Some(request) = request {
        if let Some((now, shown, grave)) = &press {
            leaving(&ctx, now, site.clone(), shown, *grave).await?;
        }
        let done = match script(browser, &ctx.agent, request).await {
            Ok(done) => done,
            Err(error) if press.is_some() => return Ok(unsure(&error)),
            Err(error) => return Err(error),
        };
        if done["ok"] != true {
            if press.is_some() {
                ended(&ctx, false).await;
            }
            return Err(Error::new(422, clip(done["why"].as_str().unwrap_or("It did not reach the page."), 200)));
        }
    }
    // A press or a new address may still be loading.
    if step != Step::Look {
        tokio::time::sleep(SETTLE).await;
    }
    let page = match look(&ctx, moved.then_some(from.as_str())).await {
        Ok(page) => page,
        Err(error) if press.is_some() => return Ok(unsure(&error)),
        Err(error) => return Err(error),
    };
    if press.is_some() {
        ended(&ctx, true).await;
    }
    show(&ctx, doing(Step::Look, &host(&page.url).unwrap_or_else(|| site.clone()))).await?;
    let mut out = told(&page, before.as_deref().filter(|_| step != Step::Look));
    if moved && page.url == "about:blank" {
        out = format!("The page did not load. It may lead to a website that is not allowed.\n{out}");
    } else if moved && page.old && page.url == from && before.as_ref().is_some_and(|old| old.text == page.text) {
        out = format!("The new page has not loaded. This is still the old one.\n{out}");
    }
    Ok(said_text(out))
}

fn said_text(text: String) -> ToolOutput {
    ToolOutput { text, ..ToolOutput::default() }
}

/// The fence a step set around the agent's window ends with the run, so that the window is not left
/// closed to the person. Another run of the same agent that still goes on keeps it.
pub(crate) fn let_go(ctx: &Ctx, job: &mut Entry) -> Result<()> {
    let Some(browser) = ctx.config.browser.get() else { return Ok(()) };
    let page = job.get("agentPage");
    let Some(agent) = page["agent"].as_str() else { return Ok(()) };
    let others = ctx.all("job")?;
    let goes_on = others.iter().any(|other| {
        other.id != job.id && jobs::is_active(other) && other.get("agentPage")["agent"] == agent
    });
    if !goes_on {
        browser.pages.fence(agent, None);
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Of {
    agent: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hold {
    agent: String,
    held: bool,
}

/// The person's own agent, at this computer.
fn mine(ctx: &Ctx, agent: &str) -> Result<()> {
    let agent = ctx.own(agent, "agent")?;
    require(ctx.config.at_desk(&ctx.actor) && agent.owner == ctx.actor, 403, "This browser belongs to someone else.")
}

fn state(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Of = module::input(data)?;
    mine(ctx, &p.agent)?;
    let browser = ctx.config.browser.get();
    let held = browser.is_some_and(|browser| browser.held(&p.agent));
    Ok(json!({"available": browser.is_some(), "held": held}))
}

/// The person takes the browser, or gives it back.
fn hold(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Hold = module::input(data)?;
    mine(ctx, &p.agent)?;
    let browser = browser(ctx.config)?;
    if p.held {
        browser.pages.fence(&p.agent, None);
    }
    browser.agents().entry(p.agent).or_default().held = p.held;
    Ok(json!({"available": true, "held": p.held}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Without {
    id: String,
    version: i64,
}

/// Answers a sign-in card with "go on without it". The run goes on and is told.
fn without(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Without = module::input(data)?;
    let mut job = ctx.at(&p.id, "job", p.version)?;
    require(job.owner == ctx.actor, 403, "This request belongs to someone else.")?;
    valid(
        job.text("status") == "waiting" && crate::jobs::proposed(&job) == "web_sign_in",
        "This request is no longer waiting.",
    )?;
    job.set("withoutSignIn", true);
    ctx.save(&mut job)?;
    module::execute(ctx, "job.respond", json!({"id": job.id, "version": job.version, "choice": "approve"}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_https_websites_open() {
        let config = Config::default();
        assert!(website(&config, "https://example.com/search?q=a#b").is_ok());
        for bad in [
            "http://example.com/", "https://127.0.0.1/", "https://[::1]/", "https://10.0.0.1/", "https://2130706433/",
            "https://printer.local/", "https://localhost/", "https://router/", "https://me:pw@example.com/",
            "file:///etc/passwd", "javascript:alert(1)", "not an address",
        ] {
            assert!(website(&config, bad).is_err(), "{bad}");
        }
        let config = Config { sites: vec!["https://example.com".into()], ..Config::default() };
        assert!(website(&config, "https://example.com/a").is_ok());
        assert_eq!(website(&config, "https://other.example.org/").unwrap_err().status, 403);
    }

    #[test]
    fn what_looks_like_sending_or_paying_is_told_apart() {
        for name in ["Send", "Buy now", "Pay $20", "Delete account", "Publish", "Confirm order", "Envoyer", "Check out", "Yes", "OK", "Withdraw", "Sell", "Deactivate account",
            "Close account", "Close my account", "Upgrade plan", "Place bid", "Bid", "Move to Trash", "Empty trash", "Discard",
            "Destroy", "Purge", "Wipe all data", "Revoke", "Disconnect", "Follow", "Connect", "Join", "Leave group"] {
            assert!(consequential(name), "{name}");
        }
        for name in ["Close", "Close banner", "Yesterday", "Next", "Show more", "Prices", "Search", "Menu", "Sender details"] {
            assert!(!consequential(name), "{name}");
        }
    }

    #[test]
    fn card_bank_and_key_numbers_are_never_typed() {
        for text in ["4242 4242 4242 4242", "card 4111-1111-1111-1111", "DE89 3704 0044 0532 0130 00", "sk-ant-api03-abcdefghijklmnopqrstuvwxyz012345"] {
            assert!(secret_text(text), "{text}");
        }
        for text in ["Montreal, 2027-03-01", "Order 1234567890123", "+1 514 555 0199"] {
            assert!(!secret_text(text), "{text}");
        }
    }
}
