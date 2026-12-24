//! One approved, new file in a connected folder. Saving never overwrites, is off until the local
//! operator enables it and is never repeated when the outcome is unknown.

use std::sync::{Arc, LazyLock};

use regex::Regex;
use serde_json::{Value, json};

use crate::folder_io::{self, Publish};
use crate::jobs::{self, Respond};
use crate::{
    Command, Ctx, Entry, Error, Hook, Module, Next, Phase, Result, Store, documents, require, valid,
};

const UNCERTAIN: &str = "The app stopped before it could confirm this file. Check the destination first. \
                         This attempt will not be repeated.";
const USAGE: &str = "Choose a connected folder in the Brain. Use /save Folder | name.txt | contents";
const LIMIT: usize = 50_000;

fn check_name(name: &str) -> Result<()> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?i:\w[\w .()\-]{0,169}\.(?:txt|md|pdf|docx))$").expect("file name")
    });
    let fine = NAME.is_match(name) && name.len() <= 240 && !folder_io::hidden(name);
    valid(fine, "Use a new .txt, .md, .pdf or .docx name without a path.")
}

/// Only a person's own private agent in their own chat may write to their disk.
pub(crate) fn allowed(ctx: &Ctx, job: &Entry, agent: &Entry) -> Result<()> {
    let outside = ["room", "schedule", "delegatedBy", "planJob", "handoff", "skill"].iter().any(|key| job.has(key));
    let own = job.owner == ctx.actor && agent.owner == ctx.actor;
    let private = job.scope == "private" && agent.scope == "private";
    let may = own && private && !outside && agent.contains("tools", "Artifacts");
    require(
        may && job.text("permission") != "Read only",
        403,
        "Use your own private agent with permission to create Artifacts.",
    )
}

fn pinned<'a>(job: &'a Entry, key: &str) -> &'a str {
    job.get("folderTarget")[key].as_str().unwrap_or("")
}

fn proposed_text<'a>(job: &'a Entry, key: &str) -> &'a str {
    job.get("proposal")[key].as_str().unwrap_or("")
}

/// The folder the person approved, still enabled for saving, unchanged and the same directory.
fn destination(ctx: &Ctx, job: &Entry) -> Result<Entry> {
    let folder = ctx.own(pinned(job, "id"), "folder")?;
    let enabled = ctx.config.save_folders.iter().any(|name| name == folder.text("name"));
    require(enabled, 403, "Saving to this folder is off. The local operator must enable it separately.")?;
    let control = job.get("folderTarget")["control"].as_i64() == Some(folder.int("control"));
    let same = !folder.has("paused") && control && pinned(job, "name") == folder.text("name");
    require(same, 409, "Folder settings changed. Start another request.")?;
    let path = folder_io::location(ctx, folder.text("name"))?;
    require(folder_io::binding(&path)? == folder.text("binding"), 409, folder_io::UNAVAILABLE)?;
    let name = proposed_text(job, "name");
    check_name(name)?;
    let selected = folder_io::selected(folder.get("rules"), name);
    valid(selected, "Select this file or the whole folder in the Brain before saving.")?;
    Ok(folder)
}

fn propose(ctx: &Ctx, job: &mut Entry, agent: &Entry, arg: &str) -> Result<Next> {
    allowed(ctx, job, agent)?;
    let mut parts = arg.splitn(3, '|').map(str::trim);
    let (label, name) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let mut text = parts.next().unwrap_or("").to_string();
    check_name(name)?;
    let folder = ctx.all("folder")?.into_iter().find(|f| f.owner == ctx.actor && f.text("name") == label);
    let folder = folder.ok_or_else(|| Error::new(422, USAGE))?;
    if text.is_empty() {
        text = job.text("answer").into();
    }
    if text.is_empty() {
        let files = jobs::validate_job(ctx, job)?.files;
        let docs: Vec<String> =
            files.iter().map(|f| format!("{}\n{}", f.text("name"), f.text("text"))).collect();
        text = docs.join("\n\n");
    }
    let target = json!({"id": folder.id, "name": folder.text("name"), "control": folder.int("control")});
    job.set("folderTarget", target).set("permission", "Ask me first");
    job.set("proposal", json!({"name": name, "tool": "save", "text": text}));
    destination(ctx, job)?;
    if text.is_empty() {
        job.remove("folderTarget");
        job.set("proposal", Value::Null);
        jobs::waiting(ctx, job, "question", "What text should the new file contain?")?;
        return Ok(Next::Rest);
    }
    valid(text.chars().count() <= LIMIT && !text.contains('\0'), "Use up to 50,000 characters of plain text.")?;
    jobs::step(job, "Prepared a new file. An existing item cannot be replaced.", "Folders");
    jobs::waiting(ctx, job, "approval", &format!("Create {name} in {}?", folder.text("name")))?;
    Ok(Next::Rest)
}

/// The bytes the approved text becomes in the chosen format.
fn encoded(name: &str, text: &str) -> Result<Vec<u8>> {
    let size = text.chars().count();
    valid(size > 0 && size <= LIMIT && !text.contains('\0'), "Check the file contents.")?;
    let (title, ending) = name.rsplit_once('.').unwrap_or((name, ""));
    match ending.to_lowercase().as_str() {
        "docx" => documents::word(title, text),
        "pdf" => {
            let shown = |c: char| matches!(c, '\n' | '\r' | '\t' | ' '..='\u{ff}');
            let fits = title.chars().chain(text.chars()).all(shown);
            valid(fits, "This PDF font cannot display some characters. Try Word or plain text.")?;
            documents::pdf(title, text)
        }
        _ => Ok(text.as_bytes().to_vec()),
    }
}

fn check(ctx: &Ctx, job: &mut Entry) -> Result<()> {
    if proposed_text(job, "tool") != "save" {
        return Ok(());
    }
    allowed(ctx, job, &ctx.get(job.text("agent"), "agent")?)?;
    destination(ctx, job).map(|_| ())
}

fn decide(_: &Ctx, job: &mut Entry, p: &Respond) -> Result<()> {
    if p.choice == "edit" {
        let same = p.name == proposed_text(job, "name") && !p.text.contains('\0');
        valid(same, "Only change the contents. Start again to choose a different file.")?;
    }
    Ok(())
}

/// Writes outside the transaction. A restart while this runs leaves the job unconfirmed, because
/// the worker never starts the same attempt twice.
fn apply(_: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let folder = destination(ctx, job)?;
    require(job.text("decision") == "approved", 403, "Review and approve this file first.")?;
    let path = folder_io::location(ctx, folder.text("name"))?;
    let (binding, name) = (folder.text("binding").to_string(), proposed_text(job, "name").to_string());
    let data = encoded(&name, proposed_text(job, "text"))?;
    let attempt = job.id.clone();
    job.set("writing", true);
    Ok(Next::Spawn(Box::pin(async move {
        let size = data.len();
        let write = move || folder_io::publish(&path, &binding, &name, &data, &attempt);
        Ok(match tokio::task::spawn_blocking(write).await {
            Ok(Ok(signature)) => json!({"signature": signature, "bytes": size}),
            Ok(Err(Publish::Failed(error))) => json!({"refused": error.message}),
            Ok(Err(Publish::Unconfirmed)) | Err(_) => Value::Null,
        })
    })))
}

fn applied(ctx: &Ctx, job: &mut Entry, result: Result<Value>) -> Result<Next> {
    let result = result.unwrap_or_default();
    if let Some(why) = result["refused"].as_str() {
        job.remove("writing");
        jobs::finish(ctx, job, "failed", why)?;
        return Ok(Next::Rest);
    }
    let Some(signature) = result["signature"].as_str() else {
        jobs::finish(ctx, job, "failed", UNCERTAIN)?;
        return Ok(Next::Rest);
    };
    let (name, bytes) = (proposed_text(job, "name").to_string(), result["bytes"].as_i64().unwrap_or(0));
    job.remove("writing");
    job.set("fileResult", json!({"bytes": bytes, "at": crate::now(), "name": name}));
    if let Some(mut folder) = ctx.load(pinned(job, "id"))? {
        let mut saved = folder.items("saved").to_vec();
        saved.push(json!({"job": job.id, "path": name, "signature": signature}));
        saved.drain(..saved.len().saturating_sub(100));
        folder.set("saved", saved).set("next", 0);
        if !folder.has("paused") {
            folder.set("status", "Syncing");
        }
        ctx.save(&mut folder)?;
    }
    jobs::step(job, &format!("Created {name} · {bytes} bytes"), "Folders");
    let done = format!("Created {name} in {}. The next sync checks it for review.", pinned(job, "name"));
    jobs::finish(ctx, job, "completed", &done)?;
    Ok(Next::Rest)
}

/// A run that ends while its write may have happened says so and cannot be retried.
fn unconfirmed(_: &Ctx, job: &mut Entry) -> Result<()> {
    if job.has("writing") {
        job.set("unconfirmed", true).set("decision", "unconfirmed");
    }
    Ok(())
}

pub static MODULE: Module = Module {
    name: "folder_output",
    commands: &[Command { name: "save", run: propose }],
    hooks: &[Hook {
        on: |job| job.has("folderTarget"),
        check: Some(check),
        decide: Some(decide),
        failed: Some(unconfirmed),
        apply: Some(&Phase { name: "", run: apply, done: applied }),
        stopped: "The file may already have been created. Check the destination.",
        ..Hook::NONE
    }],
    ..Module::NONE
};
