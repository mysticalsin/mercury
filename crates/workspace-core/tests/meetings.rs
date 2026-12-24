//! Transcripts of other tools, what the fixed rules find in them, and the file beside a meeting note.

use workspace_core::{CreateMeetingInput, MeetingEdit, MeetingRecord, WorkspaceVault};

fn vault() -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
    (dir, vault)
}

fn add(vault: &WorkspaceVault, date: &str, transcript: &str) -> MeetingRecord {
    let input = serde_json::json!({ "title": "Sync", "date": date, "transcript": transcript });
    vault.create_meeting(serde_json::from_value::<CreateMeetingInput>(input).unwrap()).unwrap()
}

/// No tag, arrow, cue number or time of another tool is left in what a person reads.
fn clean(meeting: &MeetingRecord) {
    for text in [&meeting.summary, &meeting.transcript] {
        assert!(!text.contains("-->") && !text.contains('<') && !text.contains("WEBVTT"), "{text}");
    }
    assert!(!meeting.summary.contains("00:") && !meeting.summary.contains('['), "{}", meeting.summary);
}

const VTT: &str = "WEBVTT\n\n1\n00:00:01.000 --> 00:00:04.000\n<v Marc Dupont>We decided to ship in May.</v>\n\n2\n00:03:12.000 --> 00:03:15.000\n<v.loud Sarah Cole>Action: Sarah will send the plan by Friday.</v>\n";
const SRT: &str = "1\n00:00:01,000 --> 00:00:04,000\nMarc Dupont: We decided to ship in May.\n\n2\n00:03:12,000 --> 00:03:15,000\nSarah Cole: Action: Sarah will send the plan by Friday.\n";
const ZOOM: &str = "[Marc Dupont] 00:00:01\nWe decided to ship in May.\n\n[Sarah Cole] 00:03:12\nAction: Sarah will send the plan by Friday.\n";
/// The words of a Teams `.docx`, as the reader of Word files hands them over.
const TEAMS: &str = "Marc Dupont   0:01\nWe decided to ship in May.\nSarah Cole   3:12\nAction: Sarah will send the plan by Friday.\n";
const MEET: &str = "Sync (2026-12-21)\nAttendees\nMarc Dupont, Sarah Cole, Lee Wong\nTranscript\n00:00:01\nMarc Dupont: We decided to ship in May.\n00:03:12\nSarah Cole: Action: Sarah will send the plan by Friday.\nMeeting ended after 00:30:00\n";

#[test]
fn a_transcript_of_each_tool_keeps_its_people_and_times() {
    for (tool, file) in [("vtt", VTT), ("srt", SRT), ("zoom", ZOOM), ("teams", TEAMS), ("meet", MEET)] {
        let (_dir, vault) = vault();
        // A Monday.
        let meeting = add(&vault, "2026-12-21", file);
        assert_eq!(
            meeting.transcript,
            "[00:01] Marc Dupont: We decided to ship in May.\n[03:12] Sarah Cole: Action: Sarah will send the plan by Friday.",
            "{tool}"
        );
        assert!(meeting.attendees.starts_with(&["Marc Dupont".into(), "Sarah Cole".into()]), "{tool}: {:?}", meeting.attendees);
        assert_eq!(meeting.decisions.len(), 1, "{tool}: {:?}", meeting.decisions);
        let action = &meeting.action_items[0];
        assert_eq!((action.owner.as_deref(), action.due_day.as_deref()), (Some("Sarah"), Some("2026-12-25")), "{tool}");
        clean(&meeting);
        let spoken = vault.spoken(&meeting.id).unwrap();
        assert_eq!(spoken.lines.len(), 2, "{tool}");
        assert_eq!(spoken.lines[1].start, 192.0, "{tool}");
        assert_eq!(spoken.meta.speakers[&spoken.lines[1].speaker], "Sarah Cole", "{tool}");
        assert_eq!(spoken.meta.source, if tool == "vtt" { "vtt" } else { "import" }, "{tool}");
    }
}

#[test]
fn times_of_day_are_counted_from_the_first_line() {
    let (_dir, vault) = vault();
    let meeting = add(&vault, "2026-12-21", "[Marc Dupont] 10:00:01\nHello everyone.\n\n[Sarah Cole] 10:03:12\nHello Marc.\n");
    assert_eq!(meeting.transcript, "[00:00] Marc Dupont: Hello everyone.\n[03:11] Sarah Cole: Hello Marc.");
}

#[test]
fn french_is_understood_and_days_are_counted_from_the_meeting() {
    let (_dir, vault) = vault();
    let meeting = add(
        &vault,
        "2026-12-21",
        "Décision : on garde la salle.\nMarc va envoyer le plan avant le 30.\nAction : Léa réserve la salle d'ici vendredi.\nRisque : le réseau peut manquer.\nQuestion : qui paie ?\nSam will book the movers next week.\nWe need room for 15 people.",
    );
    assert_eq!(meeting.decisions, ["on garde la salle."]);
    let found: Vec<_> = meeting.action_items.iter().map(|a| (a.owner.as_deref(), a.due_day.as_deref())).collect();
    assert_eq!(found[0], (Some("Marc"), Some("2026-12-30")), "{:?}", meeting.action_items);
    assert_eq!(found[1].1, Some("2026-12-25"), "{:?}", meeting.action_items);
    assert_eq!(meeting.risks, ["le réseau peut manquer."]);
    assert_eq!(meeting.questions, ["qui paie ?"]);
    // "pour 15 personnes" is a count, not a day.
    let none = add(&vault, "2026-12-21", "Action: Marc will set the table pour 15 personnes.");
    assert_eq!(none.action_items[0].due_day, None);
}

#[test]
fn a_day_is_shown_for_confirmation_and_the_task_follows_it() {
    let (_dir, vault) = vault();
    let meeting = add(&vault, "2026-12-21", "Action: Sarah will send the plan by Friday.");
    assert_eq!(vault.tasks_from_actions(&meeting.id).unwrap().len(), 1);
    assert_eq!(vault.load_tasks()[0].due, None, "a day nobody confirmed is not written into the task");
    let meeting = vault.meeting(&meeting.id).unwrap();
    let text = format!("{} (due 2026-12-25)", meeting.action_items[0].text);
    let edit = serde_json::json!({ "actionItems": [{ "text": text, "done": false }], "version": meeting.version });
    let saved = vault.update_meeting(&meeting.id, serde_json::from_value::<MeetingEdit>(edit).unwrap()).unwrap();
    assert_eq!(saved.action_items[0].due.as_deref(), Some("2026-12-25"));
    let tasks = vault.load_tasks();
    assert_eq!((tasks.len(), tasks[0].due.as_deref()), (1, Some("2026-12-25")));
}

#[test]
fn the_file_beside_a_note_follows_an_edit_and_the_trash() {
    let (dir, vault) = vault();
    let meeting = add(&vault, "2026-12-21", VTT);
    let beside = dir.path().join(format!(".rain/meetings/{}.jsonl", meeting.id));
    assert!(beside.is_file());
    let meeting = vault.meeting(&meeting.id).unwrap();
    let transcript = meeting.transcript.replace("in May", "in June");
    let edit = serde_json::json!({ "title": "Renamed", "transcript": transcript, "version": meeting.version });
    let saved = vault.update_meeting(&meeting.id, serde_json::from_value::<MeetingEdit>(edit).unwrap()).unwrap();
    assert!(saved.transcript.contains("in June"));
    let spoken = vault.spoken(&saved.id).unwrap();
    assert_eq!((spoken.lines[0].text.as_str(), spoken.lines[0].start, spoken.lines[0].end), ("We decided to ship in June.", 1.0, 4.0));

    assert!(vault.delete_meeting(&saved.id).unwrap());
    assert!(!beside.exists(), "what was said goes with the note");
    let item = vault.list_trash().remove(0);
    vault.restore(&item.id).unwrap();
    assert_eq!(vault.spoken(&saved.id).unwrap().lines[0].text, "We decided to ship in June.");
}

#[test]
fn a_meeting_from_before_opens_as_before() {
    let (dir, vault) = vault();
    std::fs::create_dir_all(dir.path().join("Meetings")).unwrap();
    let old = "---\nid: \"mtg_old\"\ntitle: \"Old\"\ndate: \"2024-02-01\"\n---\n# Old\n\n## Summary\nWe met.\n\n## Decisions\n- Decision: Keep it.\n\n## Transcript\nYou: Shall we keep it?\n";
    std::fs::write(dir.path().join("Meetings/Old.md"), old).unwrap();
    let meeting = vault.meeting("mtg_old").unwrap();
    assert_eq!((meeting.summary.as_str(), meeting.decisions.len(), meeting.transcript.as_str()), ("We met.", 1, "You: Shall we keep it?"));
    assert!(meeting.questions.is_empty() && vault.spoken("mtg_old").is_none());
}

#[test]
fn typed_notes_with_times_in_them_are_kept_whole() {
    for notes in [
        "Decision: ship Friday\nReview 10:00\nCheck numbers\nLunch 12:00\nBack at it",
        "Review 10:00\nCheck numbers\nLunch 12:00\nBack at it",
        "Decision: ship Friday\n10:00 --> 11:00\nReview\nBack at it",
        "Decision: ship Friday\n10:00:00\nSam: check numbers\nMeeting ended\nBack at it",
        "Review   10:00\nLunch   12:00",
    ] {
        let (_dir, vault) = vault();
        let meeting = add(&vault, "2026-12-21", notes);
        assert_eq!(meeting.transcript, notes);
        assert!(!meeting.attendees.iter().any(|a| a == "Review" || a == "Lunch"), "{notes}: {:?}", meeting.attendees);
    }
}

#[test]
fn what_stands_around_a_transcript_is_kept_without_a_time() {
    let (_dir, vault) = vault();
    let meeting = add(&vault, "2026-12-21", "Weekly sync\nMarc Dupont   0:01\nHello.\nSarah Cole   3:12\nHi.\n");
    assert_eq!(meeting.transcript, "Weekly sync\n[00:01] Marc Dupont: Hello.\n[03:12] Sarah Cole: Hi.");
    let meeting = add(&vault, "2026-12-21", &format!("{MEET}Remember the budget\n"));
    assert!(meeting.transcript.ends_with("Remember the budget"), "{}", meeting.transcript);
}

#[test]
fn words_taken_out_of_a_transcript_with_its_times_leave_the_file_beside_it() {
    let (dir, vault) = vault();
    let meeting = add(&vault, "2026-12-21", VTT);
    let meeting = vault.meeting(&meeting.id).unwrap();
    let edit = serde_json::json!({ "transcript": "Nothing more to say.", "version": meeting.version });
    vault.update_meeting(&meeting.id, serde_json::from_value::<MeetingEdit>(edit).unwrap()).unwrap();
    let beside = std::fs::read_to_string(dir.path().join(format!(".rain/meetings/{}.jsonl", meeting.id))).unwrap();
    for gone in ["in May", "send the plan", "Sarah Cole"] {
        assert!(!beside.contains(gone), "{gone}: {beside}");
    }
    assert!(beside.contains("Nothing more to say."), "{beside}");
}

#[test]
fn meetings_of_one_title_and_people_are_a_series_until_the_person_says_otherwise() {
    let (_dir, vault) = vault();
    let make = |title: &str, date: &str, people: &[&str]| {
        let input = serde_json::json!({ "title": title, "date": date, "transcript": "Hello.", "attendees": people });
        vault.create_meeting(serde_json::from_value::<CreateMeetingInput>(input).unwrap()).unwrap().id
    };
    let first = make("Weekly sync", "2026-12-07", &["Ada", "Ben"]);
    let second = make("Weekly sync", "2026-12-14", &["Ada", "Ben", "Cleo"]);
    let other = make("Weekly sync", "2026-12-15", &["Dana", "Eli"]);
    let odd = make("Catch up", "2026-12-21", &["Ada"]);
    let series = |id: &str| vault.load_meetings().into_iter().find(|m| m.id == id).unwrap().series;
    assert_eq!(series(&first).as_deref(), Some("Weekly sync"));
    assert_eq!(series(&second), series(&first));
    assert_eq!((series(&other), series(&odd)), (None, None));

    let say = |id: &str, name: &str| {
        let version = vault.meeting(id).unwrap().version;
        let edit = serde_json::json!({ "series": name, "version": version });
        vault.update_meeting(id, serde_json::from_value::<MeetingEdit>(edit).unwrap()).unwrap();
    };
    say(&odd, "weekly sync");
    say(&second, "-");
    assert_eq!(series(&odd), series(&first));
    assert!(series(&odd).is_some());
    assert_eq!(series(&second), None);
    say(&second, "");
    assert_eq!(series(&second), series(&first));
}

#[test]
fn a_passage_of_a_transcript_names_the_minute_it_was_said() {
    let (_dir, vault) = vault();
    let said = "[00:05] Ada: Good morning.\n[41:10] Ben: The kiln budget is nine thousand.";
    let text = add(&vault, "2026-12-21", said).search_text();
    let at = |words: &str| {
        let byte = text.find(words).unwrap();
        workspace_core::transcript::minute_at(&text, text[..byte].chars().count())
    };
    assert_eq!(at("kiln budget").as_deref(), Some("41:10"));
    assert_eq!(at("Good morning").as_deref(), Some("00:05"));
}

#[test]
fn a_locked_meeting_travels_sealed_with_an_export() {
    let (_dir, vault) = vault();
    let meeting = add(&vault, "2026-12-21", "[00:05] Ada: The kiln budget is nine thousand.");
    vault.lock_meeting(&meeting.id, "four grey herons", None).unwrap();
    assert!(vault.load_meetings().is_empty());
    let archive = vault.export_zip().unwrap().content;
    let (_other, there) = self::vault();
    there.import_zip(&archive).unwrap();
    assert_eq!(there.locked_meetings()[0].id, meeting.id);
    assert!(there.unlock_meeting(&meeting.id, "another passphrase").is_err());
    let (back, _) = there.unlock_meeting(&meeting.id, "four grey herons").unwrap();
    assert_eq!((back.title, back.transcript), (meeting.title, meeting.transcript));
    assert_eq!(there.spoken(&meeting.id).unwrap().lines.len(), 1);
}
