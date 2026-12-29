//! Private `/meeting-prep` read-only briefs: explicit attachments, approved Brain citations,
//! interactive follow-up question when topic is omitted, and rejection in rooms before saving a goal.

use serde_json::json;

use crate::jobs_base::{Crew, rev, status};

#[test]
fn meeting_prep_builds_cited_private_brief_from_attachments_and_approved_brain_notes() {
    let c = Crew::new();
    let (agent, thread) = c.hire(
        "Meeting prep",
        json!({"template": "Meeting prep", "tools": ["Brain", "Attachments"]}),
    );

    // Approved Brain note matching ALL terms ("juniper", "renewal") + unrelated account note ("other renewal").
    c.act(
        "brain.add",
        json!({
            "scope": "private",
            "area": "Customers",
            "title": "Juniper renewal notes",
            "text": "Juniper renewal is set for Q3 with a pricing budget of $42,000 and open legal review."
        }),
    )
    .unwrap();
    c.act(
        "brain.add",
        json!({
            "scope": "private",
            "area": "Customers",
            "title": "Acme renewal notes",
            "text": "Acme renewal is completely unrelated and must not appear in this brief."
        }),
    )
    .unwrap();

    let file = c.file(
        "agenda.txt",
        "1. Welcome\n2. Juniper renewal pricing and risk review\n3. Next steps",
    );
    let job = c.send_with(
        "/meeting-prep Juniper renewal | Ada and Bo | Confirm Q3 pricing",
        json!({"thread": thread.id, "attachments": [file.id]}),
    );
    let done = c.advance(&job);
    assert_eq!(done.text("status"), "completed");
    assert_eq!(done.text("model"), "Local tools");
    assert!(done.has("meetingBrief"));

    let text = done.text("result");
    assert!(text.contains("Meeting brief · Juniper renewal"), "{text}");
    assert!(text.contains("Participants · Ada and Bo"), "{text}");
    assert!(text.contains("Goal · Confirm Q3 pricing"), "{text}");
    assert!(text.contains("Attachment · agenda.txt"), "{text}");
    assert!(text.contains("• Line 2 · 2. Juniper renewal pricing and risk review"), "{text}");
    assert!(text.contains("Juniper renewal notes"), "{text}");
    assert!(!text.contains("Acme renewal"), "unrelated account note leaked into brief: {text}");
    assert!(text.contains("Which costs are approved and which still need sign-off?"), "{text}");

    let citations = done.get("citations").as_array().unwrap();
    assert_eq!(citations.len(), 1);
    assert_eq!(citations[0]["title"], "Juniper renewal notes");
    assert_eq!(done.text("agent"), agent.id);
}

#[test]
fn meeting_prep_asks_for_topic_when_omitted_and_rejects_room_usage_before_saving_goal() {
    let c = Crew::new();
    let (agent, thread) = c.hire(
        "Meeting prep",
        json!({"template": "Meeting prep", "tools": ["Brain", "Attachments"]}),
    );

    // 1. Omitting the topic pauses with a question card and completes after answering.
    let job = c.send_with("/meeting-prep", json!({"thread": thread.id}));
    let paused = c.advance(&job);
    assert_eq!(paused.text("status"), "waiting");
    assert_eq!(paused.text("wait"), "question");
    assert!(paused.text("question").contains("Which meeting should I prepare for?"));

    c.act(
        "job.respond",
        rev(&paused, json!({"choice": "answer", "text": "Orchid kickoff | Maya | Align milestones"})),
    )
    .unwrap();
    let done = c.advance(&paused);
    assert_eq!(done.text("status"), "completed");
    assert!(done.has("meetingBrief"));
    assert!(done.text("result").contains("Meeting brief · Orchid kickoff"));
    assert!(done.text("result").contains("Participants · Maya"));

    // 2. Sending /meeting-prep inside a room is rejected at submission time BEFORE saving a room goal.
    let (room, room_thread) = c.room(&[&c.lead, &agent]);
    assert_eq!(room.text("goal"), "");
    assert_eq!(
        status(c.try_send("/meeting-prep Secret deal | Ada | Close", json!({"thread": room_thread.id}))),
        422
    );
    assert_eq!(c.get(&room).text("goal"), "", "rejected /meeting-prep must never become the room goal");
}
