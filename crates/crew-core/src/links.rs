//! What this area needs from features that live in modules of their own.
//!
//! Each function does the real work on the shared records. When the owning module lands, its
//! function replaces the body here and callers stay as they are.

use std::collections::HashSet;

use serde_json::json;
use url::Url;

use crate::entry::Entry;
use crate::error::{Result, require, valid};
use crate::store::{Ctx, now, uid};
use crate::web;

/// `updates::cancel_audits`. Drops the daily website check, for one owner or for everyone.
pub fn cancel_audits(ctx: &Ctx, owner: Option<&str>) -> Result<()> {
    for plan in ctx.all("auditPlan")? {
        if owner.is_none_or(|owner| owner == plan.owner) {
            ctx.delete(&plan)?;
        }
    }
    Ok(())
}

/// `sites::cancel`. The caller saves the record.
pub fn cancel_website(website: &mut Entry, reason: &str) {
    website.update(json!({
        "status": "cancelled", "todo": [], "cadence": "By hand", "due": 0, "nextRead": 0, "error": reason,
    }));
}

/// `site_policy::public_link`. Skips account actions and binary downloads.
fn public_link(address: &str) -> bool {
    const ACTIONS: &[&str] = &[
        "login", "logout", "signin", "signout", "sign-in", "sign-out", "unsubscribe", "account", "admin", "delete",
        "remove", "session", "oauth",
    ];
    const FILES: &[&str] = &[
        ".jpg", ".jpeg", ".gif", ".png", ".webp", ".svg", ".ico", ".pdf", ".css", ".js", ".zip", ".mp3", ".mp4",
        ".mov",
    ];
    let Ok(url) = Url::parse(address) else { return false };
    // An encoded separator could hide a different path from this check.
    let path = url.path().to_lowercase();
    let hidden = ["%3f", "%23", "%5c", "%3b", "%0a", "%0d", "%00", ";"].iter().any(|mark| path.contains(mark));
    address.len() <= 2048
        && !hidden
        && !path.split('/').any(|part| ACTIONS.contains(&part))
        && !FILES.iter().any(|end| path.ends_with(end))
}

/// `sites::add` for the whole workspace. Queues one reading pass of a company website.
pub fn add_website(ctx: &Ctx, address: &str) -> Result<String> {
    let origin = web::checked_origin(ctx.config, address)?;
    valid(public_link(address), "Choose a public HTML page without account actions.")?;
    require(ctx.admin, 403, "Only owners and admins can add a website for the workspace.")?;
    let url = if address.len() == origin.len() { format!("{origin}/") } else { address.to_string() };
    let mine: Vec<_> = ctx.all("website")?.into_iter().filter(|site| site.owner == ctx.actor).collect();
    let same = |site: &Entry| {
        site.text("url") == url && site.scope == "workspace" && !site.has("agent") && !site.has("room")
    };
    valid(!mine.iter().any(same), "You already have this website. Open it in Sources.")?;
    valid(mine.len() < 20, "Disconnect an existing website before adding another.")?;
    let (at, host) = (now(), origin.split("://").nth(1).unwrap_or(""));
    let data = json!({
        "room": "", "agent": "", "url": url, "title": host, "description": "", "area": "Business", "slot": "",
        "cadence": "By hand", "addresses": [url], "checked": 0, "excluded": [], "passes": 0, "status": "queued",
        "todo": [url], "report": [], "error": "", "capped": false, "started": at, "nextRead": at, "due": 0,
        "passId": uid(),
    });
    Ok(ctx.create("website", data, "workspace")?.id)
}

/// `imports::control` with `cancel`.
pub fn cancel_import(ctx: &Ctx, import: &mut Entry) -> Result<()> {
    ctx.db.execute("DELETE FROM import_chunks WHERE entry=?", [&import.id])?;
    import.set("status", "cancelled").set("error", "");
    ctx.save(import)
}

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

/// `sites::forget_page`. A page someone deleted stays out of the next check. Its address stays
/// reserved, so other links cannot take its place.
pub fn forget_page(ctx: &Ctx, source: &Entry) -> Result<()> {
    if !source.has("site") {
        return Ok(());
    }
    let mut website = ctx.get(source.text("site"), "website")?;
    if !website.contains("excluded", source.text("url")) {
        website.push("excluded", source.text("url"));
    }
    ctx.save(&mut website)
}

/// `workflows::paused`. The owner of a room can pause all of its standing work.
pub fn paused(ctx: &Ctx, room: &str) -> Result<bool> {
    Ok(ctx.all("workflow")?.iter().any(|flow| flow.text("room") == room && flow.has("paused")))
}
