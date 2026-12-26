//! The card of a change one of Mercury's own tools would make, in the person's words: what is asked,
//! the text shown as text, and every other field named plainly.

use serde_json::Value;

use crate::entry::clip;

pub struct Card {
    pub ask: String,
    pub text: String,
    pub fields: Vec<[String; 2]>,
}

/// What to tell the model when a call of one of these tools has a field the tool does not know.
/// Such a field would stand on the card although nothing uses it.
pub fn unknown(tool: &str, schema: &Value, input: &Value) -> Option<String> {
    card(tool, input)?;
    let known = schema["properties"].as_object()?;
    let extra: Vec<&str> = input.as_object()?.keys().filter(|key| !known.contains_key(*key)).map(String::as_str).collect();
    let names: Vec<&str> = known.keys().map(String::as_str).collect();
    (!extra.is_empty()).then(|| {
        format!("This tool has no field {}. Send the call again with only: {}.", extra.join(", "), names.join(", "))
    })
}

/// Title and body input keys for Mercury's own page, note, task and memory cards that the person
/// may correct before approving.
pub fn editable_keys(tool: &str) -> Option<(&'static str, &'static str)> {
    match tool {
        "save_page" | "save_draft" => Some(("name", "text")),
        "remember" => Some(("title", "text")),
        "add_note" => Some(("title", "text")),
        "add_task" => Some(("title", "details")),
        _ => None,
    }
}

/// Raw title and body strings for pre-filling the edit dialog on an editable card.
pub fn editable_values(tool: &str, input: &Value) -> Option<(String, String)> {
    let (title_key, body_key) = editable_keys(tool)?;
    let fields = input.as_object()?;
    let plain = |value: &Value| value.as_str().map_or_else(|| value.to_string(), str::to_owned);
    let title = fields.get(title_key).map(plain).unwrap_or_default();
    let body = fields.get(body_key).map(plain).unwrap_or_default();
    Some((title, body))
}

/// `input` is what will be shown, with secrets already hidden. `None` for a tool that is not one of these.
pub fn card(tool: &str, input: &Value) -> Option<Card> {
    let (title, body, before, after): (&str, &str, &str, &str) = match tool {
        "save_page" | "save_draft" => ("name", "text", "Save ", ""),
        "make_file" => ("title", "content", "Make ", ""),
        "remember" => ("title", "text", "Remember ", ""),
        "add_note" => ("title", "text", "Add the note ", ""),
        "add_task" => ("title", "details", "Add the task ", ""),
        _ => return None,
    };
    let plain = |value: &Value| value.as_str().map_or_else(|| value.to_string(), str::to_owned);
    let fields = input.as_object()?;
    let name = clip(fields.get(title).map(plain).unwrap_or_default().trim(), 120);
    let mut rows = Vec::new();
    for (key, value) in fields {
        if key == title || key == body || value.is_null() || value.as_str() == Some("") {
            continue;
        }
        let value = plain(value);
        rows.push(match key.as_str() {
            "kind" if tool == "make_file" => [
                "File".into(),
                match value.as_str() {
                    "word" => "Word file".into(),
                    "spreadsheet" => "Spreadsheet".into(),
                    "slides" => "Slides".into(),
                    "pdf" => "PDF".into(),
                    _ => value,
                },
            ],
            "due" => ["Due".into(), value],
            other => {
                let words = other.replace('_', " ");
                let mut first = words.chars();
                let label = first.next().map(|c| c.to_uppercase().collect::<String>() + first.as_str());
                [label.unwrap_or_default(), value]
            }
        });
    }
    if tool == "remember" {
        rows.push(["Goes to".into(), "To review in the Brain. Nobody uses it before you accept it.".into()]);
    }
    let text = fields.get(body).map(plain).unwrap_or_default();
    // A task can be only a title, and the card still shows what would be added.
    let text = if text.is_empty() { name.clone() } else { text };
    let what = if name.is_empty() { "this" } else { &name };
    Some(Card { ask: format!("{before}{what}{after}?"), text, fields: rows })
}
