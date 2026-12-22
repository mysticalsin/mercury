// STUB: replaced at merge
use crate::{Ctx, Entry, Result, valid};

pub fn available(ctx: &Ctx, id: &str) -> Result<Entry> {
    let agent = ctx.get(id, "agent")?;
    valid(!agent.has("archived"), "This agent is archived.")?;
    Ok(agent)
}
