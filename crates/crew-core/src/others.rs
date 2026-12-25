//! Words somebody else wrote that no admin approved for the workspace. A run that is given them holds
//! outside words, so everything above reading asks first, and their writer is named where they are read.

use crate::entry::clip;
use crate::{Ctx, Entry, Result, public_links, readers};

/// Who wrote `item`, when a run of `reader` has to take its words as somebody else's.
pub(crate) fn writer(ctx: &Ctx, item: &Entry, reader: &str) -> Result<Option<String>> {
    if !matches!(item.kind.as_str(), "knowledge" | "artifact") || item.owner == reader {
        return Ok(None);
    }
    // An admin accepts what the whole workspace knows. A file or page has no review, so there it takes
    // an admin to have written it.
    let approved = item.scope == "workspace"
        && (item.kind == "knowledge" && item.text("state") == "approved"
            || ctx.member(&item.owner)?.is_some_and(|(role, _)| role != "member"));
    Ok(if approved { None } else { Some(name(ctx, &item.owner)) })
}

/// The person's name as it stands beside their words: one short line.
pub(crate) fn name(ctx: &Ctx, address: &str) -> String {
    let found: rusqlite::Result<String> =
        ctx.db.query_row("SELECT name FROM accounts WHERE address=?", [address], |r| r.get(0));
    let found = found.ok().filter(|name| !name.trim().is_empty()).unwrap_or_else(|| address.into());
    clip(&found.split_whitespace().collect::<Vec<_>>().join(" "), 80)
}

/// Marks a run that was given somebody else's words. A shared room asks about every change already,
/// and there the mark for a stranger's words would also keep the run from the room's own schedules.
pub(crate) fn hold(job: &mut Entry) {
    job.set("readOutside", true);
    if !job.has("room") || job.text("permission") == "Just do it" {
        public_links::outside_words(job);
    }
}

/// Looks at everything `job` was given. Every run is saved after it reads, so this is asked there.
pub(crate) fn mark(ctx: &Ctx, job: &mut Entry) -> Result<()> {
    if job.has("outsideWords") {
        return Ok(());
    }
    for id in readers::given(job) {
        if let Some(item) = ctx.load(&id)?
            && writer(ctx, &item, &job.owner)?.is_some()
        {
            hold(job);
            break;
        }
    }
    Ok(())
}
