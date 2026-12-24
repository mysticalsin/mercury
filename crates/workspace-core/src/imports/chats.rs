//! `conversations.json` from a ChatGPT or a Claude export: one note for each conversation.

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;

use super::{File, Found, Item, folder, hash, invalid, title};
use super::Result;

struct Turn {
    who: &'static str,
    text: String,
}

fn stamp(value: &Value) -> Option<DateTime<Utc>> {
    match value {
        Value::Number(seconds) => DateTime::from_timestamp(seconds.as_f64()? as i64, 0),
        Value::String(text) => DateTime::parse_from_rfc3339(text).ok().map(|t| t.to_utc()),
        _ => None,
    }
}

/// The messages of ChatGPT form a tree. The branch the person ended on is the conversation.
fn chatgpt(talk: &Value) -> Vec<Turn> {
    let mapping = &talk["mapping"];
    let mut at = talk["current_node"].as_str().map(str::to_string);
    if at.is_none() {
        // Without one, the last message that nothing follows.
        let leaves = mapping.as_object().into_iter().flatten().filter(|(_, node)| node["children"].as_array().is_none_or(Vec::is_empty));
        at = leaves
            .max_by(|a, b| a.1["message"]["create_time"].as_f64().unwrap_or(0.0).total_cmp(&b.1["message"]["create_time"].as_f64().unwrap_or(0.0)))
            .map(|(id, _)| id.clone());
    }
    let mut turns = Vec::new();
    let mut steps = 0;
    while let Some(node) = at.as_deref().map(|id| &mapping[id]).filter(|node| !node.is_null() && steps < 20_000) {
        steps += 1;
        let message = &node["message"];
        let who = match message["author"]["role"].as_str() {
            Some("user") => Some("You"),
            Some("assistant") => Some("ChatGPT"),
            _ => None,
        };
        let hidden = message["metadata"]["is_visually_hidden_from_conversation"] == true;
        let parts = message["content"]["parts"].as_array().into_iter().flatten();
        let text: Vec<&str> = parts.filter_map(|p| p.as_str().or_else(|| p["text"].as_str())).collect();
        let text = text.join("\n").trim().to_string();
        if let Some(who) = who.filter(|_| !hidden && !text.is_empty()) {
            turns.push(Turn { who, text });
        }
        at = node["parent"].as_str().map(str::to_string);
    }
    turns.reverse();
    turns
}

fn claude(talk: &Value) -> Vec<Turn> {
    let messages = talk["chat_messages"].as_array().into_iter().flatten();
    messages
        .filter_map(|message| {
            let who = match message["sender"].as_str() {
                Some("human") => "You",
                Some("assistant") => "Claude",
                _ => return None,
            };
            let blocks = message["content"].as_array().into_iter().flatten();
            let mut text: Vec<String> = blocks.filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str().map(str::to_string)).collect();
            if text.is_empty() {
                text.extend(message["text"].as_str().map(str::to_string));
            }
            for file in message["attachments"].as_array().into_iter().flatten() {
                let name = file["file_name"].as_str().unwrap_or("a file");
                if let Some(words) = file["extracted_content"].as_str().filter(|w| !w.trim().is_empty()) {
                    text.push(format!("Attached {name}:\n{words}"));
                }
            }
            let text = text.join("\n\n").trim().to_string();
            (!text.is_empty()).then_some(Turn { who, text })
        })
        .collect()
}

pub(super) fn read(files: &[File]) -> Result<Option<Found>> {
    let named = |f: &&File| f.path.rsplit('/').next() == Some("conversations.json");
    let alone = files.len() == 1 && files[0].path.to_ascii_lowercase().ends_with(".json");
    let Some(file) = files.iter().find(named).or_else(|| alone.then(|| &files[0])) else { return Ok(None) };
    let talks: Value = match serde_json::from_slice(&file.data) {
        Ok(talks) => talks,
        Err(_) => return invalid("The conversations file is not readable. Export it again."),
    };
    let talks = talks.as_array().map(Vec::as_slice).unwrap_or_default();
    let kind = match talks.first() {
        Some(talk) if talk.get("mapping").is_some() => "ChatGPT",
        Some(talk) if talk.get("chat_messages").is_some() => "Claude",
        _ => return invalid("This file holds no ChatGPT or Claude conversations."),
    };
    let mut found = Found { kind, ..Found::default() };
    let mut empty = 0;
    for talk in talks {
        let turns = if kind == "ChatGPT" { chatgpt(talk) } else { claude(talk) };
        if turns.is_empty() {
            empty += 1;
            continue;
        }
        let name = talk["title"].as_str().or_else(|| talk["name"].as_str()).unwrap_or_default();
        let name = title(name, &title(&turns[0].text, "Conversation"));
        let created = stamp(&talk["create_time"]).or_else(|| stamp(&talk["created_at"]));
        let updated = stamp(&talk["update_time"]).or_else(|| stamp(&talk["updated_at"])).or(created);
        let id = ["conversation_id", "id", "uuid"].iter().find_map(|key| talk[*key].as_str().filter(|v| !v.is_empty()));
        let day = created.map(|d| format!("Conversation with {kind}, begun {}.\n\n", d.format("%Y-%m-%d"))).unwrap_or_default();
        let body = turns.iter().map(|t| format!("## {}\n\n{}\n", t.who, t.text)).collect::<Vec<_>>().join("\n");
        let written = |d: DateTime<Utc>| d.to_rfc3339_opts(SecondsFormat::Secs, true);
        found.items.push(Item {
            key: id.map_or_else(|| hash(&format!("{name}\n{body}")), str::to_string),
            title: name,
            folder: folder(&[kind]),
            body: format!("{day}{body}"),
            category: "conversation",
            tags: vec![kind.to_ascii_lowercase()],
            created: created.map(written),
            updated: updated.map(written),
            files: Vec::new(),
            ..Item::default()
        });
    }
    if empty > 0 {
        found.skipped.push(format!("{empty} conversations with no messages were left out."));
    }
    Ok(Some(found))
}
