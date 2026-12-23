//! Writing into a connected folder when the person asks in plain words. It is the change of a file
//! with the same card, the same record and the same Undo, held to the folders that may be written.

use std::sync::Arc;

use agent_engine::Risk;
use serde_json::{Value, json};

use super::{HERE, change_file, look};
use crate::module::{Tool, ToolContext};
use crate::{Ctx, Entry, Result, folder_io, folder_output, require, valid};

const TEXT: &[&str] = &["txt", "md", "csv", "tsv", "json", "yaml", "yml", "html"];

/// Connected folders this person may have written to.
fn writable(ctx: &Ctx) -> Result<Vec<Entry>> {
    let mut folders = ctx.all("folder")?;
    folders.retain(|folder| {
        let enabled = ctx.config.save_folders.iter().any(|name| name == folder.text("name"));
        folder.owner == ctx.actor && enabled && !folder.has("paused")
    });
    Ok(folders)
}

/// The same call as a change of one file, by its whole path.
fn whole(ctx: &Ctx, job: &Entry, input: &Value) -> Result<Value> {
    let agent = ctx.get(job.text("agent"), "agent")?;
    folder_output::allowed(ctx, job, &agent)?;
    let text = |key: &str| input[key].as_str().unwrap_or("");
    let name = text("name");
    let folder = writable(ctx)?.into_iter().find(|folder| folder.text("name") == text("folder"));
    let folder = folder.ok_or_else(|| crate::Error::new(422, "There is no connected folder of that name to write to."))?;
    let parts = name.split('/').all(|part| !part.is_empty() && !folder_io::hidden(part));
    let ending = crate::extract::extension(name);
    valid(
        parts && TEXT.contains(&ending.as_str()),
        "Use a text file name such as notes.md. PDF and Word files are made with /save.",
    )?;
    let selected = folder_io::selected(folder.get("rules"), name);
    valid(selected, "This file is not part of what the Brain syncs from that folder.")?;
    let root = folder_io::location(ctx, folder.text("name"))?;
    require(folder_io::binding(&root)? == folder.text("binding"), 409, folder_io::UNAVAILABLE)?;
    let path = root.canonicalize().unwrap_or(root).join(name);
    Ok(json!({"path": path, "text": text("text"), "why": text("why")}))
}

/// Offered to the person's own private agent that may make files, when there is a folder to write to.
pub(super) fn tool(ctx: &Ctx, agent: &Entry, job: &Entry) -> Result<Option<Tool>> {
    if ctx.actor != ctx.config.user || folder_output::allowed(ctx, job, agent).is_err() {
        return Ok(None);
    }
    let names: Vec<String> = writable(ctx)?.iter().map(|folder| folder.text("name").to_string()).collect();
    if names.is_empty() {
        return Ok(None);
    }
    let text = |about: &str| json!({"type": "string", "description": about});
    let fields = json!({"type": "object", "required": ["folder", "name", "text", "why"], "properties": {
        "folder": {"type": "string", "enum": names, "description": "A connected folder."},
        "name": text("File name inside the folder, such as notes.md."),
        "text": text("The whole contents of the file."),
        "why": text("Why, in one sentence for the person."),
    }});
    let mut tool = Tool::new(
        "save_in_folder",
        "Write in a folder",
        Risk::High,
        "Create or replace one text file in a connected folder, when the person asks for it.",
        fields,
        save,
    );
    tool.exact = Some(Arc::new(|ctx: &Ctx, job: &Entry, input: &Value| look::file(ctx, job, &whole(ctx, job, input)?)));
    tool.to = HERE.into();
    tool.outward = true;
    tool.outside = false;
    Ok(Some(tool))
}

async fn save(ctx: ToolContext, input: Value) -> Result<crate::ToolOutput> {
    let mapped = ctx.edit(move |ctx, job, _| whole(ctx, job, &input)).await?;
    change_file(ctx, mapped).await
}
