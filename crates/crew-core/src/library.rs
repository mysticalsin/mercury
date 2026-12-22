// STUB: replaced at merge
use serde_json::json;

use crate::extract::filename;
use crate::{Ctx, Entry, Result, valid};

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub scope: String,
    pub room: String,
    pub agent: String,
    pub name: String,
    pub text: String,
    /// `Pages`, `Text and code` or `Drafts`.
    pub kind: String,
    pub working: bool,
}

pub fn author(ctx: &Ctx, page: Page, job: Option<&Entry>) -> Result<Entry> {
    let name = filename(&page.name)?;
    if job.is_some() {
        for item in ctx.all("artifact")? {
            let same = item.text("name").to_lowercase() == name.to_lowercase()
                && item.scope == page.scope
                && item.text("room") == page.room;
            valid(!same, "An item with this name already exists. Nothing was overwritten.")?;
        }
    }
    let from = |key: &str| job.map_or("", |j| if key == "id" { &j.id } else { j.text(key) });
    let fields = json!({
        "name": name, "room": page.room, "agent": page.agent, "type": page.kind, "text": page.text,
        "mime": "text/plain", "uploaded": false, "size": page.text.len(), "maker": from("agent"),
        "job": from("id"), "thread": from("thread"), "notice": "", "working": page.working,
    });
    ctx.create("artifact", fields, &page.scope)
}
