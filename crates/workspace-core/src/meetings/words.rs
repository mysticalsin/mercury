//! A meeting as words to copy, save, mail or share. Only the parts asked for are in them, and the
//! transcript is in none unless it is one of them.

use serde::Deserialize;

use super::MeetingRecord;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Summary,
    Decisions,
    Actions,
    Questions,
    Risks,
    Transcript,
}

/// What goes out unless the person says otherwise.
pub const USUAL: [Part; 4] = [Part::Summary, Part::Decisions, Part::Actions, Part::Questions];

/// The chosen parts under their headings, in a fixed order. A part with nothing in it is left out.
/// `marks` writes Markdown; without it the headings are lines of their own.
pub fn text_of(meeting: &MeetingRecord, parts: &[Part], marks: bool) -> String {
    let actions = meeting.action_items.iter().map(|action| {
        let mut line = action.text.clone();
        // "You" is whoever sends these words, so a reader is not told "owner: You".
        if let Some(owner) = action.owner.as_deref().filter(|owner| *owner != "You" && !line.contains(owner)) {
            line += &format!(" (owner: {owner})");
        }
        if let Some(due) = action.due.as_deref().filter(|due| !line.to_lowercase().contains(&due.to_lowercase())) {
            line += &format!(" (due {due})");
        }
        if action.done {
            line += " (done)";
        }
        line
    });
    let list = |items: Vec<String>| items.iter().map(|item| format!("- {item}")).collect::<Vec<_>>().join("\n");
    let all = [
        (Part::Summary, "Summary", meeting.summary.trim().to_string()),
        (Part::Decisions, "Decisions", list(meeting.decisions.clone())),
        (Part::Actions, "Actions", list(actions.collect())),
        (Part::Questions, "Open questions", list(meeting.questions.clone())),
        (Part::Risks, "Risks", list(meeting.risks.clone())),
        (Part::Transcript, "Transcript", meeting.transcript.trim().to_string()),
    ];
    let heading = |title: &str| if marks { format!("## {title}") } else { title.to_string() };
    let body = all.into_iter().filter(|(part, _, text)| parts.contains(part) && !text.is_empty());
    body.map(|(_, title, text)| format!("{}\n\n{text}", heading(title))).collect::<Vec<_>>().join("\n\n")
}

/// The whole document: the title and the day above the parts.
pub fn document(meeting: &MeetingRecord, parts: &[Part], marks: bool) -> String {
    let title = if marks { format!("# {}", meeting.title) } else { meeting.title.clone() };
    format!("{title}\n\n{}\n\n{}", meeting.date, text_of(meeting, parts, marks)).trim_end().to_string()
}
