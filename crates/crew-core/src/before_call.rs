//! The brief before a meeting, by rules alone: earlier meetings, promises still open both ways,
//! decisions and notes, each with its source. It is the person's own: no agent is given it.

use std::collections::HashSet;

use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::brief::{closed_notes, earlier, related_notes, same_person};

use crate::fields::{Line, List, Text, parse};
use crate::records::{self, Claim};
use crate::{Action, Ctx, Module, Result};

/// Lines of one sort in a brief.
const MOST: usize = 10;

pub static MODULE: Module = Module {
    name: "before_call",
    actions: &[Action { name: "meeting.brief", run: brief }],
    ..Module::NONE
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wanted {
    #[serde(default)]
    title: Text<0, 200>,
    #[serde(default)]
    people: List<Line, 0, 50>,
}

/// A meeting is prepared from what the person typed. No invitation is needed.
fn brief(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Wanted = parse(data)?;
    let title = p.title.into_string();
    let people: Vec<String> = p.people.0.into_iter().map(Line::into_string).filter(|name| !name.trim().is_empty()).collect();
    let Some(vault) = ctx.config.notes_of(&ctx.actor) else {
        return Ok(json!({"earlier": [], "mine": [], "theirs": [], "decisions": [], "notes": []}));
    };
    let before = earlier(&vault, &title, &people);
    let notes = related_notes(&vault, &title, &people);

    // What is closed to agents stays out of the brief, which the person may have a model word. It is
    // counted, and so are the locked notes, which nobody can look into.
    let closed = vault.closed_ids();
    let shut = |claim: &Claim| claim.store == "note" && closed.as_ref().is_none_or(|closed| closed.contains(&claim.source));
    let mut left_out: HashSet<String> = closed_notes(&vault, &title, &people).into_iter().collect();
    let locked = vault.load_notes().iter().filter(|note| note.locked).count();

    records::fresh(ctx)?;
    let claims = records::visible(ctx)?;
    let there = |name: &str| people.iter().any(|person| same_person(person, name));
    let among = |claim: &Claim| claim.store == "meeting" && before.iter().any(|meeting| meeting.id == claim.source);
    let about = |claim: &Claim| claim.record.as_ref().is_some_and(|record| there(&record.2));
    let open = |claim: &&Claim| claim.kind == "promise" && claim.value != "done";
    let mine = |claim: &Claim| claim.speaker == "me" && claim.owner == ctx.actor || same_person(&claim.speaker, &ctx.name);
    let kept = || claims.iter().filter(|claim| claim.state == "kept");
    let mut lines = |found: Vec<&Claim>| -> Vec<Value> {
        let mut seen = HashSet::new();
        let (kept_out, found): (Vec<&Claim>, Vec<&Claim>) = found.into_iter().partition(|claim| shut(claim));
        left_out.extend(kept_out.into_iter().map(|claim| claim.source.clone()));
        found
            .into_iter()
            .filter(|claim| seen.insert((claim.source.clone(), claim.text.clone())))
            .take(MOST)
            .map(|claim| {
                json!({"store": claim.store, "source": claim.source, "title": claim.title, "text": claim.text,
                    "who": claim.speaker, "due": claim.value, "due_date": claim.date})
            })
            .collect()
    };
    let owed = lines(kept().filter(open).filter(|c| mine(c) && (about(c) || among(c) || there(&c.speaker))).collect());
    let due = lines(kept().filter(open).filter(|c| !mine(c) && !matches!(c.speaker.as_str(), "me" | "us") && (among(c) || there(&c.speaker))).collect());
    let decided = lines(kept().filter(|c| c.kind == "decision" && (among(c) || about(c))).collect());
    Ok(json!({"earlier": before, "mine": owed, "theirs": due, "decisions": decided, "notes": notes,
        "leftOut": {"closed": left_out.len(), "locked": locked}}))
}
