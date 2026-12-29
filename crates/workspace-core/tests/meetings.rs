//! Transcripts of other tools, what the fixed rules find in them, and the file beside a meeting note.

use workspace_core::meetings::words;
use workspace_core::{CreateMeetingInput, MeetingEdit, MeetingRecord, SourceText, WorkspaceVault, brief, save_account_items};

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

fn with(vault: &WorkspaceVault, title: &str, date: &str, people: &[&str]) -> MeetingRecord {
    let input = serde_json::json!({ "title": title, "date": date, "attendees": people, "transcript": "Decision: Go." });
    vault.create_meeting(serde_json::from_value::<CreateMeetingInput>(input).unwrap()).unwrap()
}

fn source(title: &str, category: &'static str, body: &str) -> SourceText {
    SourceText { title: title.into(), folder: "In".into(), body: body.into(), tags: vec![], category, created: None, updated: None }
}

fn copy(vault: &WorkspaceVault, app: &str, items: Vec<SourceText>) {
    let items = items.into_iter().enumerate().map(|(i, text)| (format!("{app}/{i}"), "1".into(), text)).collect();
    save_account_items(vault, app, app, items, &[]).unwrap();
}

/// 2026-12-24 12:00 UTC.
const NOW: i64 = 1_798_113_600_000;
const HOUR: i64 = 3_600_000;

#[test]
fn events_of_connected_calendars_come_up_in_order_and_without_one_nothing_does() {
    let (_dir, vault) = vault();
    let none = brief::upcoming(&vault, false, NOW);
    assert!(none.events.is_empty() && !none.mac && none.problem.is_empty());

    let event = |title: &str, starts: &str| source(title, "calendar", &format!("**Starts:** {starts}  \n**With:** Claire Dubois <claire@acme.example>, bo@acme.example  \n\nAgenda."));
    copy(&vault, "google_calendar", vec![
        event("Later", "2026-12-26 09:00 (UTC+01:00)"),
        event("Soon", "2026-12-24 14:00 (UTC+01:00)"),
        event("Over", "2026-12-24 09:00 (UTC+00:00)"),
        event("Next month", "2027-02-01 09:00 (UTC+00:00)"),
        event("Today, all day", "2026-12-24"),
    ]);
    copy(&vault, "calendar_file", vec![source("From a file", "event", "Starts: 2026-12-24 15:00 UTC\nPeople: Omar Reef")]);
    // A note of the person's own that begins with the same words is not an event.
    copy(&vault, "files", vec![source("Mine", "note", "Starts: 2026-12-24 16:00 UTC")]);

    let events = brief::upcoming(&vault, false, NOW).events;
    let titles: Vec<&str> = events.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles, ["Today, all day", "Soon", "From a file", "Later"]);
    let soon = &events[1];
    assert_eq!((soon.start, soon.from.as_str()), (NOW + HOUR, "Google Calendar"));
    assert_eq!(soon.invited, ["Claire Dubois", "bo@acme.example"]);
}

#[test]
fn earlier_meetings_and_notes_are_found_by_series_and_people() {
    let (_dir, vault) = vault();
    with(&vault, "Harbour works review 3", "2026-12-01", &[]);
    with(&vault, "Catch up", "2026-12-08", &["Claire Dubois"]);
    with(&vault, "Budget", "2026-12-15", &["Claire Marsh"]);
    copy(&vault, "files", vec![
        source("Claire", "note", "Claire Dubois likes short agendas."),
        source("Another Claire", "note", "Claire said hello."),
        source("Invite", "calendar", "**Starts:** 2026-12-24  \n**With:** Claire Dubois"),
    ]);

    // No invitation: the title alone finds the series.
    let found = brief::earlier(&vault, "Harbour works review", &[]);
    assert_eq!(found.iter().map(|m| (m.title.as_str(), m.why)).collect::<Vec<_>>(), [("Harbour works review 3", "series")]);
    let found = brief::earlier(&vault, "", &["Claire Dubois <claire@acme.example>".into()]);
    assert_eq!(found.iter().map(|m| (m.title.as_str(), m.why)).collect::<Vec<_>>(), [("Catch up", "people")]);
    // A first name may be either of them.
    assert_eq!(brief::earlier(&vault, "", &["Claire".into()]).len(), 2);

    let notes = brief::related_notes(&vault, "", &["Claire Dubois".into()]);
    assert_eq!(notes.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["Claire"]);
    assert!(brief::related_notes(&vault, "Sync", &["Claire".into()]).is_empty());
}

#[test]
fn a_locked_note_is_in_no_brief() {
    let (_dir, vault) = vault();
    copy(&vault, "files", vec![source("Pay of Claire", "note", "Claire Dubois asks for more.")]);
    let note = vault.load_notes().remove(0);
    let people = ["Claire Dubois".to_string()];
    assert_eq!(brief::related_notes(&vault, "", &people).len(), 1);
    vault.lock_note(&note.id, "a long passphrase").unwrap();
    assert!(brief::related_notes(&vault, "", &people).is_empty());
}

#[test]
fn a_meeting_goes_out_in_the_chosen_parts_and_without_the_transcript() {
    let (_dir, vault) = vault();
    let meeting = add(&vault, "2026-12-24", "Sam: Quietly, the harbour.\nDecision: Dredge in May.\nAction: @sam will send the plan by Friday.");
    let usual = words::document(&meeting, &words::USUAL, true);
    assert!(usual.starts_with("# Sync\n\n2026-12-24\n\n## Summary"), "{usual}");
    assert!(usual.contains("## Decisions\n\n- Dredge in May.") && usual.contains("## Actions\n\n- "), "{usual}");
    assert!(!usual.contains("Transcript") && !usual.contains("Open questions"), "{usual}");
    let only = words::text_of(&meeting, &[words::Part::Transcript], false);
    assert!(only.starts_with("Transcript\n\n") && only.contains("Quietly"), "{only}");
}

#[test]
fn a_point_left_open_stays_when_a_models_minutes_are_accepted_unless_the_person_took_it_off() {
    let (_dir, vault) = vault();
    let meeting = add(&vault, "2026-12-24", "Sam: Quietly, the harbour.");
    let edit: MeetingEdit = serde_json::from_value(serde_json::json!({ "stillOpen": ["Budget", "budget"] })).unwrap();
    let meeting = vault.update_meeting(&meeting.id, edit).unwrap();
    assert_eq!(meeting.questions, ["Budget"]);
    let accept = |meeting: &MeetingRecord| {
        vault.set_minutes_draft(&meeting.id, Some(Default::default())).unwrap();
        let sheet = serde_json::json!({ "questions": [{ "text": "Who pays?" }], "version": meeting.version });
        vault.accept_minutes(&meeting.id, &serde_json::from_value(sheet).unwrap()).unwrap().0
    };
    let accepted = accept(&meeting);
    assert_eq!(accepted.questions, ["Who pays?", "Budget"]);
    let edit = MeetingEdit { questions: Some(vec!["Who pays?".into()]), ..Default::default() };
    let without = vault.update_meeting(&meeting.id, edit).unwrap();
    assert_eq!(accept(&without).questions, ["Who pays?"]);
}

/// As a recognizer writes it, with the sides of a call, and as a person types it.
#[test]
fn what_people_say_in_plain_words_becomes_decisions_actions_and_open_questions() {
    let (_dir, vault) = vault();
    let call = "[00:02] Anna: Good morning Daniel. Thanks for joining. Today we talk about the new oven for the bakery.\n\
        [00:08] Daniel: Good morning Anna. Yes, the old oven broke twice last month.\n\
        [00:31] Anna: They promised delivery on 20 January. Let us decide. We buy the oven from Contoso.\n\
        [00:38] Daniel: Agreed. I will call Contoso on Monday and sign the offer.\n\
        [00:43] Anna: Great, I'll send the budget to Maria by Friday, she has to approve it.\n\
        [00:48] Daniel: One more question, who trains the night shift on the new oven?\n\
        [00:52] Anna: Good question, we leave that open until the oven is here.\n\
        [00:58] Daniel: Perfect, thank you Anna, goodbye.";
    let meeting = add(&vault, "2026-12-24", call);
    let actions: Vec<_> = meeting.action_items.iter().map(|a| (a.text.as_str(), a.owner.as_deref(), a.due_day.as_deref())).collect();
    assert_eq!(meeting.decisions, ["Anna: We buy the oven from Contoso."]);
    assert_eq!(actions, [
        ("Daniel: I will call Contoso on Monday and sign the offer.", Some("Daniel"), Some("2026-12-28")),
        ("Anna: I'll send the budget to Maria by Friday, she has to approve it.", Some("Anna"), Some("2026-12-25")),
    ]);
    assert_eq!(meeting.questions, ["Daniel: Who trains the night shift on the new oven?"]);
    for said in ["new oven for the bakery", "broke twice"] {
        assert!(meeting.summary.contains(said), "{}", meeting.summary);
    }
    for polite in ["morning", "Thanks", "goodbye"] {
        assert!(!meeting.summary.contains(polite), "{}", meeting.summary);
    }

    // One breath, as a recognizer often writes it, and nobody named.
    let one = add(&vault, "2026-12-24", "[00:31] They promised delivery on 20 January, let us decide, we buy the oven from Contoso.");
    assert_eq!(one.decisions, ["We buy the oven from Contoso."]);
    let soft = "If we go with Contoso we save money. I think we go with Northwind. Let us decide on Friday. Let us go with green doors.";
    assert_eq!(add(&vault, "2026-12-24", soft).decisions, ["Let us go with green doors."]);

    let french = "[00:01] Léa: Bonjour à tous. On part sur Contoso pour le four.\n\
        [00:09] Marc: D'accord, je vais appeler Contoso avant vendredi. Nous allons former l'équipe de nuit plus tard.\n\
        [00:20] Léa: Qui paie la livraison ?\n[00:24] Marc: On laisse ça ouvert pour l'instant.";
    let french = add(&vault, "2026-12-21", french);
    assert_eq!(french.decisions, ["Léa: On part sur Contoso pour le four."]);
    let actions: Vec<_> = french.action_items.iter().map(|a| (a.text.as_str(), a.owner.as_deref(), a.due_day.as_deref())).collect();
    assert_eq!(actions, [("Marc: Je vais appeler Contoso avant vendredi.", Some("Marc"), Some("2026-12-25"))]);
    assert_eq!(french.questions, ["Léa: Qui paie la livraison ?"]);

    let nothing = "It will be sunny tomorrow. We have not decided yet. I will be late on Monday. That will cost nine thousand.\n\
        Can they send it before February? The machine will check the weight by itself. I will not call them.\n\
        Have we decided on the color? Mr. Smith will be there at 12.30.";
    let nothing = add(&vault, "2026-12-24", nothing);
    assert_eq!((nothing.decisions.len(), nothing.action_items.len(), nothing.questions.len()), (0, 0, 0), "{:?} {:?}", nothing.decisions, nothing.action_items);
}

#[test]
fn a_series_the_person_named_is_on_the_overview_too() {
    let (_dir, vault) = vault();
    for title in ["Status", "Stand-up"] {
        let meeting = with(&vault, title, "2026-12-21", &[]);
        let edit: MeetingEdit = serde_json::from_value(serde_json::json!({ "series": "Billing migration", "version": meeting.version })).unwrap();
        vault.update_meeting(&meeting.id, edit).unwrap();
    }
    let seen: Vec<_> = vault.overview(false).meetings.into_iter().map(|m| m.series).collect();
    assert_eq!(seen, vec![Some("Billing migration".to_string()); 2]);
}

#[test]
fn a_clock_time_makes_no_person() {
    let (_dir, vault) = vault();
    let meeting = add(&vault, "2026-12-21", "We start at 10:00 on Monday.\nAnna Dupont 0:03\nHello.\nPeter Novak 0:15\nHello Anna.");
    assert!(meeting.attendees.is_empty(), "{:?}", meeting.attendees);
}

#[test]
fn a_promise_belongs_to_the_voice_that_made_it() {
    let (_dir, vault) = vault();
    let meeting = add(
        &vault,
        "2026-12-21",
        "You: Great, I will send the budget to Marc.\nSophie: We will send you the case study.\nWe will call the client.\nOthers: I will book the room.",
    );
    let owners: Vec<_> = meeting.action_items.iter().map(|a| (a.text.as_str(), a.owner.as_deref())).collect();
    let owner = |part: &str| owners.iter().find(|(text, _)| text.contains(part)).unwrap_or_else(|| panic!("{part}: {owners:?}")).1;
    assert_eq!(owner("budget"), Some("You"), "{owners:?}");
    assert_eq!(owner("case study"), Some("Sophie"), "{owners:?}");
    assert_eq!(owner("client"), None, "{owners:?}");
    // It is still so when the note is read back from its file.
    let read = vault.meeting(&meeting.id).unwrap();
    assert!(read.action_items.iter().any(|a| a.owner.as_deref() == Some("You")), "{:?}", read.action_items);
    let sent = words::document(&read, &words::USUAL, false);
    assert!(!sent.contains("owner: You"), "{sent}");
}

#[test]
fn a_finished_action_is_marked_in_what_goes_out() {
    let (_dir, vault) = vault();
    let meeting = add(&vault, "2026-12-21", "- [x] Book the follow-up\n- [ ] Send the plan");
    let sent = words::document(&meeting, &words::USUAL, false);
    assert!(sent.contains("- Book the follow-up (done)\n") && !sent.contains("plan (done)"), "{sent}");
}
