//! What this area needs from features that live in modules of their own.
//!
//! Each function does the real work on the shared records. When the owning module lands, its
//! function replaces the body here and callers stay as they are.

use std::collections::HashSet;

use serde_json::json;

use crate::entry::Entry;
use crate::error::{Result, valid};
use crate::store::{Ctx, now};

/// `folders::pause`, plus the schedule and trigger that would start it again.
pub fn pause_folder(ctx: &Ctx, folder: &mut Entry) -> Result<()> {
    let control = folder.int("control") + 1;
    folder.update(json!({
        "paused": true, "status": "Paused", "next": 0, "triggerDue": 0, "control": control, "schedule": "",
        "triggerChoice": {},
    }));
    ctx.save(folder)
}

/// `room_tasks::retire`. Closes open tasks that involve people who are leaving the room.
/// Call it while the departing member can still read the room.
pub fn retire_tasks(ctx: &Ctx, room: &Entry, leaving: &HashSet<String>) -> Result<()> {
    for mut task in ctx.all("roomTask")? {
        let open = ["open", "blocked"].contains(&task.text("state"));
        let involved = leaving.contains(task.text("assignee")) || leaving.contains(&task.owner);
        if task.text("room") != room.id || !open || !involved {
            continue;
        }
        let event = json!({
            "event": "Cancelled", "by": "", "at": now(), "note": "A participant left this room.",
            "assignee": task.get("assignee"), "count": task.get("nudges"),
        });
        task.set("state", "cancelled").set("next", 0).push("events", event);
        if let Some(extra) = task.items("events").len().checked_sub(100).filter(|extra| *extra > 0) {
            let kept = task.items("events")[extra..].to_vec();
            task.set("events", kept).set("trimmed", true);
        }
        ctx.save(&mut task)?;
    }
    Ok(())
}

/// `folders::forget`. A deleted file stays out of the next pass over its folder.
pub fn forget_file(ctx: &Ctx, source: &Entry) -> Result<()> {
    if !source.has("folderId") {
        return Ok(());
    }
    let mut folder = ctx.own(source.text("folderId"), "folder")?;
    let relative = source.text("relative");
    let entry = folder.get("manifest")[relative].clone();
    valid(entry["source"] == source.id, "Open the latest version of this file.")?;
    let (mut rules, mut manifest) = (folder.get("rules").clone(), folder.get("manifest").clone());
    if !rules.is_object() {
        rules = json!({});
    }
    rules[relative] = false.into();
    manifest.as_object_mut().and_then(|files| files.shift_remove(relative));
    let control = folder.int("control") + 1;
    folder.update(json!({"control": control, "rules": rules, "manifest": manifest}));
    ctx.save(&mut folder)?;
    let mut file = ctx.own(entry["artifact"].as_str().unwrap_or(""), "artifact")?;
    file.remove("folderId");
    ctx.save(&mut file)
}

/// `workflows::paused`. The owner of a room can pause all of its standing work.
pub fn paused(ctx: &Ctx, room: &str) -> Result<bool> {
    Ok(ctx.all("workflow")?.iter().any(|flow| flow.text("room") == room && flow.has("paused")))
}
