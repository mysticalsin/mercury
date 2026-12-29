//! Email drafts, to-dos, money reports and page chats. One module per reference test file.

#[path = "../jobs_base/mod.rs"]
mod jobs_base;

mod invoices;
mod mail;
mod mail_send;
mod page_edits;
mod revenue;
mod statements;
mod todos;

use crew_core::{Entry, attention};
use jobs_base::{Crew, OWNER, rev};
use serde_json::{Value, json};

/// The ids in the member's Needs you.
pub fn queue(c: &Crew, actor: &str) -> Vec<String> {
    let view = c.store.view(&c.wid, actor, |ctx| {
        let mut entries = ctx.everything()?;
        entries.extend(attention::notices(ctx, &entries)?);
        attention::summary(ctx, &entries)
    });
    view.unwrap()["ids"].as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_string()).collect()
}

/// `{"id", "version"}` with more fields.
pub fn at(item: &Entry, more: Value) -> Value {
    rev(item, more)
}

#[track_caller]
pub fn act(c: &Crew, op: &str, data: Value) -> Entry {
    let result = c.act(op, data).unwrap_or_else(|e| panic!("{op}: {} {e}", e.status));
    c.load(result["id"].as_str().unwrap())
}

#[track_caller]
pub fn refused<T: std::fmt::Debug>(code: u16, result: crew_core::Result<T>) -> String {
    let error = result.expect_err("a refusal");
    assert_eq!(error.status, code, "{}", error.message);
    error.message
}

pub fn page(c: &Crew, name: &str, text: &str) -> Entry {
    act(c, "artifact.create", json!({"name": name, "text": text}))
}

pub fn text_file(c: &Crew, name: &str, text: &str) -> Entry {
    act(c, "artifact.create", json!({"name": name, "text": text, "type": "Text and code"}))
}

pub fn own_items(c: &Crew, kind: &str) -> Vec<Entry> {
    c.store.view(&c.wid, OWNER, |ctx| ctx.all(kind)).unwrap()
}
