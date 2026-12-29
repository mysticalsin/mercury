//! A copy in Files of something an agent wrote with a file change. It only copies words the agent
//! wrote itself, so keeping a file never lets it read anything new.

use std::path::Path;

use serde_json::{Value, json};

use super::look::hex;
use super::place::Place;
use super::{database, permitted};
use crate::extract::{Purpose, inspect};
use crate::fields::{Target, parse};
use crate::library::{self, Audience};
use crate::module::{ToolContext, ToolOutput};
use crate::{Ctx, Entry, Error, Result, require, valid};

/// The copy of what `change` wrote. An agent gets it only while the file still holds its own words.
fn copy(ctx: &Ctx, change: &mut Entry, as_written: bool) -> Result<Entry> {
    let target = Path::new(change.text("target")).to_path_buf();
    let changed = "The file was changed or moved since, so it was not copied.";
    permitted(ctx, false, &target)?;
    let data = Place::of(&target).and_then(|place| place.held())?;
    let data = data.ok_or_else(|| Error::new(409, changed))?;
    require(!as_written || hex(&data) == change.text("after"), 409, changed)?;
    let name = target.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    // Copied before and not changed since: the same copy.
    if let Some(kept) = ctx.load(change.text("kept"))?
        && kept.kind == "artifact"
        && library::content(ctx, &kept.id)? == data
    {
        return Ok(kept);
    }
    let details = inspect(&name, &data, Purpose::Library)?;
    let job = ctx.load(change.text("job"))?;
    let agent = job.as_ref().map_or("", |job| job.text("agent"));
    let private = Audience { scope: "private".into(), ..Audience::default() };
    let more = json!({"maker": agent, "job": change.text("job"), "thread": change.text("thread")});
    let kept = library::store_upload(ctx, &private, &name, &data, &details, more)?;
    change.set("kept", kept.id.as_str());
    ctx.save(change)?;
    Ok(kept)
}

/// "Keep in Files", pressed by the person.
pub(super) fn keep(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Target = parse(data)?;
    require(ctx.config.at_desk(&ctx.actor), 403, "Files are kept for the person at this computer only.")?;
    let mut change = ctx.own(&p.id, "change")?;
    valid(change.text("status") == "done", "This change was undone.")?;
    Ok(copy(ctx, &mut change, false)?.view())
}

/// The agent's own way to do the same.
pub(super) async fn keep_file(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let asked = input["path"].as_str().unwrap_or("").to_string();
    ctx.edit(move |ctx, job, scope| {
        let base = Path::new(&database(ctx)?).parent().unwrap_or(Path::new(".")).join("agent-folders");
        let path = base.join(&scope.agent.id).join(&asked);
        let folder = path.parent().and_then(|folder| folder.canonicalize().ok());
        let target = folder.zip(path.file_name()).map(|(folder, name)| json!(folder.join(name)));
        let mut changes = ctx.all("change")?;
        changes.retain(|change| {
            change.owner == ctx.actor
                && change.text("thread") == job.text("thread")
                && change.text("status") == "done"
                && Some(change.get("target")) == target.as_ref()
        });
        changes.sort_by_key(|change| change.created);
        let only = "Only a file you wrote in this chat with change_file can be kept.";
        let mut change = changes.pop().ok_or_else(|| Error::new(403, only))?;
        let kept = copy(ctx, &mut change, true)?;
        let text = format!("Kept a copy of {} in Files.", kept.text("name"));
        Ok(ToolOutput { text, artifacts: vec![kept.id], ..ToolOutput::default() })
    })
    .await
}
