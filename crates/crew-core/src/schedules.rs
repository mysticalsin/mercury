// STUB: replaced at merge
use crate::{Ctx, Entry, Result, agents, valid};

pub fn check_manual(ctx: &Ctx, item: &Entry) -> Result<()> {
    agents::available(ctx, item.text("agent"))?;
    let busy = ctx.all("job")?.iter().any(|j| {
        j.text("schedule") == item.id && !j.has("parentJob") && matches!(j.text("status"), "queued" | "running")
    });
    valid(!busy, "This schedule already has a run in progress.")
}

pub fn mark_job(
    ctx: &Ctx,
    item: &mut Entry,
    job: &mut Entry,
    stamp: i64,
    source: &str,
    replace: Option<&Entry>,
) -> Result<()> {
    job.set("scheduledFor", stamp).set("trigger", source);
    if let Some(older) = replace {
        job.set("previousAsk", older.id.as_str());
    }
    if (replace.is_some() || item.has("ask")) && job.text("permission") == "Just do it" {
        job.set("permission", "Ask me first");
    }
    ctx.save(job)?;
    item.set("last", job.id.as_str()).set("reason", "");
    Ok(())
}
