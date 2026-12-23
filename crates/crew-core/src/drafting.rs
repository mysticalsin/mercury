//! One sentence becomes a draft agent, written by the person's chosen model. The reply is data: it
//! is read field by field, anything unknown is dropped and named, and nothing is hired here.

use std::sync::LazyLock;
use std::time::Duration;

use agent_engine::{Block, ChatRequest, Effort, Message, Provider, Role};
use regex::Regex;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::catalog::CATALOG;
use crate::entry::clip;
use crate::model_run::screened;
use crate::{Error, Result};

const TOOLS: [&str; 7] = ["Brain", "Attachments", "Artifacts", "Drafts", "Memory", "Delegation", "Browser"];
const WAIT: Duration = Duration::from_secs(90);
const UNREADABLE: &str = "The model did not answer with a draft Mercury can read.";

static CLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([01]\d|2[0-3]):[0-5]\d$").expect("clock"));

/// The apps a draft may name: those Mercury lists.
fn listed() -> Vec<&'static str> {
    let apps = CATALOG["apps"].as_array().into_iter().flatten();
    apps.filter(|a| a["status"] == "listed").filter_map(|a| a["name"].as_str()).collect()
}

fn instructions() -> String {
    format!(
        "You write the job description of a new assistant from one sentence by the person who hires it. Answer with \
         one JSON object and nothing else, in the language of the sentence:\n\
         {{\"name\": short name, \"title\": job title, \"purpose\": one or two sentences, \
         \"rules\": 3 to 6 short working rules, \"apps\": [{{\"name\": app, \"access\": \"read\" or \"ask\"}}], \
         \"tools\": [tool], \"schedules\": [{{\"name\": short name, \"at\": \"HH:MM\", \"days\": [0 for Monday to 6], \
         \"prompt\": what to do each time}}], \"stops\": moments where it must stop for a yes}}\n\
         At most 5 apps, only ones the job needs, with \"read\" unless it has to change something there. \
         At most 3 schedules, none if the job has no rhythm. 1 to 6 stops, always including anything that sends, \
         posts, pays, deletes or changes something outside.\n\
         Tools: {}.\nApps: {}.",
        TOOLS.join(", "),
        listed().join(", ")
    )
}

fn text(value: &Value, max: usize) -> String {
    clip(screened(value.as_str().unwrap_or("").trim(), &mut 0).trim(), max)
}

fn lines(value: &Value, most: usize, max: usize) -> Vec<String> {
    let list = value.as_array().into_iter().flatten();
    list.map(|line| text(line, max)).filter(|line| !line.is_empty()).take(most).collect()
}

/// Reads the model's reply into the fields of a hire. `dropped` names what was left out.
pub fn read(reply: &str) -> Result<Value> {
    let unreadable = || Error::new(422, UNREADABLE);
    let (from, to) = (reply.find('{').ok_or_else(unreadable)?, reply.rfind('}').ok_or_else(unreadable)?);
    let draft: Value = serde_json::from_str(reply.get(from..=to).ok_or_else(unreadable)?).map_err(|_| unreadable())?;
    let (name, purpose) = (text(&draft["name"], 64), text(&draft["purpose"], 1800));
    if name.is_empty() || purpose.is_empty() {
        return Err(unreadable());
    }
    let mut dropped: Vec<String> = Vec::new();
    let mut apps: Vec<Value> = Vec::new();
    for app in draft["apps"].as_array().into_iter().flatten() {
        let wanted = text(app.get("name").unwrap_or(app), 80);
        let known = listed().into_iter().find(|known| known.eq_ignore_ascii_case(&wanted));
        match known {
            _ if wanted.is_empty() => {}
            Some(known) if apps.iter().any(|a| a["name"] == known) => {}
            Some(known) if apps.len() < 5 => {
                let access = if app["access"] == "ask" || app["access"] == "write" { "ask" } else { "read" };
                apps.push(json!({"name": known, "access": access}));
            }
            _ => dropped.push(wanted),
        }
    }
    let mut tools: Vec<&str> = Vec::new();
    for tool in lines(&draft["tools"], 12, 40) {
        match TOOLS.iter().find(|known| known.eq_ignore_ascii_case(&tool)) {
            Some(known) if !tools.contains(known) => tools.push(known),
            Some(_) => {}
            None => dropped.push(tool),
        }
    }
    if tools.is_empty() {
        // What a new agent has anyway.
        tools = TOOLS[..6].to_vec();
    }
    let mut schedules = Vec::new();
    for plan in draft["schedules"].as_array().into_iter().flatten() {
        let (name, at, prompt) = (text(&plan["name"], 120), text(&plan["at"], 5), text(&plan["prompt"], 2000));
        let days: std::collections::BTreeSet<i64> =
            plan["days"].as_array().into_iter().flatten().filter_map(Value::as_i64).filter(|d| (0..7).contains(d)).collect();
        if name.is_empty() || prompt.is_empty() || days.is_empty() || !CLOCK.is_match(&at) || schedules.len() == 3 {
            dropped.push(if name.is_empty() { "a schedule".into() } else { name });
            continue;
        }
        schedules.push(json!({"name": name, "at": at, "days": days, "prompt": prompt}));
    }
    let title = text(&draft["title"], 90);
    Ok(json!({
        "name": name, "title": if title.is_empty() { "Specialist" } else { &title }, "purpose": purpose,
        "rules": lines(&draft["rules"], 6, 300), "apps": apps, "tools": tools, "schedules": schedules,
        "stops": lines(&draft["stops"], 10, 200), "dropped": dropped,
    }))
}

/// Ask `model` for a draft of the job `sentence` describes. No tools, no history, nothing else.
pub async fn draft(provider: &dyn Provider, model: &str, sentence: &str) -> Result<Value> {
    let request = ChatRequest {
        model: model.into(),
        system: instructions(),
        messages: vec![Message::text(Role::User, sentence)],
        tools: vec![],
        effort: Effort::Low,
        max_tokens: 2048,
    };
    let cancel = CancellationToken::new();
    let turn = tokio::time::timeout(WAIT, provider.stream(&request, &|_| {}, &cancel)).await;
    let turn = turn.map_err(|_| Error::new(502, "The model took too long to answer."))?;
    let turn = turn.map_err(|error| Error::new(502, error.to_string()))?;
    let reply: String = turn
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    read(&reply)
}
