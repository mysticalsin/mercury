//! The life of a request: queue, question, approval, receipt, retry and refusal.

use crate::jobs_base;

use crew_core::{Entry, now};
use jobs_base::{Crew, OTHER, OWNER, rev, status};
use serde_json::json;

#[test]
fn delegation_question_approval_edit_and_restart_leave_one_receipt() {
    let mut c = Crew::new();
    let (a, _) = c.hire("Specialist", json!({}));
    let job = c.send_with("/file Example.txt", json!({"delegate": a.id}));
    assert_eq!(job.text("status"), "queued");
    assert_eq!(job.text("delegatedBy"), c.lead.id);
    c.tick();
    assert_eq!(c.get(&job).text("status"), "running");
    c.restart();
    c.tick();
    let waiting = c.get(&job);
    assert_eq!((waiting.text("wait"), waiting.text("question")), ("question", "What text should I use?"));
    assert_eq!(status(c.respond(&waiting, "approve", json!({}))), 422);
    c.respond(&waiting, "answer", json!({"text": "First version"})).unwrap();
    let approval = c.advance(&job);
    assert_eq!((approval.text("wait"), approval.text("asked")), ("approval", "What text should I use?"));
    assert_eq!(approval.get("proposal"), &json!({"tool": "file", "name": "Example.txt", "text": "First version"}));
    assert!(c.items("artifact").is_empty());
    c.restart();
    let edited = json!({"text": "The revision", "name": "Report.txt"});
    let revised = c.entry(c.respond(&approval, "edit", edited));
    assert_eq!((revised.text("status"), revised.text("question")), ("waiting", "Save Report.txt?"));
    assert_eq!(status(c.respond(&approval, "approve", json!({}))), 409);
    c.respond(&revised, "approve", json!({})).unwrap();
    c.tick();
    assert_eq!(c.get(&job).text("phase"), "apply");
    c.restart();
    let done = c.settle(&job);
    assert_eq!((done.text("status"), done.text("result")), ("completed", "Saved Report.txt in Text and code."));
    assert!(done.has("ended") && done.has("started"));
    let file = c.load(done.text("output"));
    assert_eq!(
        (file.text("text"), file.text("maker"), file.text("job")),
        ("The revision", a.id.as_str(), job.id.as_str())
    );
    assert_eq!(c.items("artifact").len(), 1);
    let steps: Vec<&str> = done.items("steps").iter().filter_map(|s| s["text"].as_str()).collect();
    assert_eq!(
        steps,
        [
            "Queued",
            "Mercury → Specialist",
            "Thinking",
            "Waiting for an answer",
            "Answer received",
            "Thinking",
            "Prepared Example.txt",
            "Waiting for approval",
            "Proposal edited. Awaiting a new decision.",
            "Approved by the requester",
            "Checking before saving",
            "Created Report.txt",
            "Completed"
        ]
    );
}

#[test]
fn a_memory_waits_for_review_and_citations_follow_the_note() {
    let c = Crew::new();
    let memory = c.advance(&c.send("Remember that Aurora sells bicycle wheels"));
    assert_eq!(memory.text("question"), "Add this to the Brain review queue?");
    let saved = c.approve(&memory);
    let note = c.load(saved.text("output"));
    assert_eq!((note.text("state"), note.text("text")), ("pending", "Aurora sells bicycle wheels"));
    assert!(c.advance(&c.send("/search Aurora")).items("citations").is_empty());
    c.change(&note, json!({"state": "approved"}));
    let found = c.advance(&c.send("@Mercury /search Aurora"));
    assert_eq!(found.items("citations")[0]["id"], note.id.as_str());
    assert!(found.items("citations")[0].get("excerpt").is_none());
    assert!(found.text("result").contains("bicycle wheels"));
}

#[test]
fn an_ordinary_yes_cannot_approve_and_nothing_is_overwritten() {
    let c = Crew::new();
    let approval = c.advance(&c.send("/page Example | First"));
    c.advance(&c.send("Yes"));
    assert_eq!(c.get(&approval).text("status"), "waiting");
    assert!(c.items("artifact").is_empty());
    assert_eq!(c.approve(&approval).text("status"), "completed");
    let duplicate = c.advance(&c.send("/page example | Second"));
    let failed = c.approve(&duplicate);
    assert_eq!(failed.text("result"), "An item with this name already exists. Nothing was overwritten.");
    let texts: Vec<String> = c.items("artifact").iter().map(|a| a.text("text").into()).collect();
    assert_eq!(texts, ["First"]);
}

#[test]
fn stop_denial_and_retry_never_leave_a_late_effect() {
    let c = Crew::new();
    let job = c.send("/draft Sample | draft");
    let stopped = c.entry(c.act("job.stop", rev(&job, json!({}))));
    assert_eq!((stopped.text("status"), stopped.text("result")), ("cancelled", "Stopped by you."));
    let retry = c.entry(c.act("job.retry", json!({"id": job.id})));
    assert_eq!(retry.text("retryOf"), job.id);
    let wait = c.advance(&retry);
    let denied = c.entry(c.respond(&wait, "deny", json!({"text": "hold"})));
    assert_eq!((denied.text("status"), denied.text("feedback")), ("denied", "hold"));
    assert_eq!(denied.text("result"), "Declined. No changes were made.");
    assert_eq!(status(c.respond(&wait, "deny", json!({}))), 409);
    let another = c.advance(&c.entry(c.act("job.retry", json!({"id": retry.id}))));
    c.respond(&another, "approve", json!({})).unwrap();
    c.tick();
    c.act("job.stop", rev(&another, json!({}))).unwrap();
    assert_eq!(c.advance(&another).text("status"), "cancelled");
    assert!(c.items("artifact").is_empty());
    let done = c.advance(&c.send("/today"));
    assert_eq!(status(c.act("job.retry", json!({"id": done.id}))), 422);
    let mut future = rev(&done, json!({}));
    future["version"] = (done.version + 1).into();
    assert_eq!(status(c.act("job.stop", future)), 403);
    assert_eq!(c.entry(c.act("job.stop", rev(&done, json!({})))), done);
}

#[test]
fn a_source_withdrawn_after_approval_stops_the_save() {
    let c = Crew::new();
    let note = c.note("Silver wheels have twelve spokes", "");
    let approval = c.advance(&c.send("/brief Silver wheels"));
    assert!(approval.get("proposal")["text"].as_str().unwrap().contains("twelve spokes"));
    c.change(&c.load(note.text("source")), json!({"enabled": false}));
    let failed = c.approve(&approval);
    assert_eq!(failed.text("result"), "A source changed or was withdrawn. Review the latest source before retrying.");
    assert!(c.items("artifact").is_empty());
}

#[test]
fn delegation_never_raises_a_permission() {
    let c = Crew::new();
    let (a, own) = c.hire("Specialist", json!({"permission": "Just do it"}));
    let approval = c.advance(&c.send_with("/page Delegated | Contents", json!({"delegate": a.id})));
    assert_eq!((approval.text("status"), approval.text("permission")), ("waiting", "Ask me first"));
    c.change(&c.lead, json!({"permission": "Read only"}));
    assert_eq!(c.approve(&approval).text("result"), "Sender settings changed. Please retry.");
    let failed = c.advance(&c.send_with("/page Blocked | Contents", json!({"delegate": a.id})));
    assert_eq!(failed.text("result"), "Read only prevents saving. No changes were made.");
    let own = c.send_with("/draft Local | Ok", json!({"thread": own.id}));
    let done = c.settle(&own);
    assert_eq!((done.text("status"), done.text("decision")), ("completed", "policy"));
}

#[test]
fn an_agent_that_changed_or_left_ends_its_waiting_work() {
    let c = Crew::new();
    let (a, _) = c.hire("Specialist", json!({}));
    let approval = c.advance(&c.send_with("/page Notes | Text", json!({"delegate": a.id})));
    c.change(&a, json!({"purpose": "Something else"}));
    assert_eq!(c.approve(&approval).text("result"), "Agent settings changed. Please retry.");
    c.change(&a, json!({"archived": true}));
    assert_eq!(status(c.try_send("/today", json!({"delegate": a.id}))), 422);
}

#[test]
fn an_open_question_without_a_model_is_refused_with_directions() {
    let c = Crew::new();
    let job = c.advance(&c.send("How should we price the new plan?"));
    assert_eq!(job.text("status"), "failed");
    assert_eq!(
        job.text("result"),
        "Local tools found no matching knowledge. Use /help for available actions or select a configured chat model."
    );
    assert!(c.script.requests.lock().unwrap().is_empty());
    let unknown = c.advance(&c.send("/launch now"));
    assert_eq!(unknown.text("result"), "Unknown tool. Use /help to list local tools.");
    c.note("Our plan price is 20 euros", "");
    assert!(c.advance(&c.send("What is the price of the plan?")).text("result").contains("20 euros"));
}

#[test]
fn summaries_and_next_steps_quote_the_attached_file() {
    let c = Crew::new();
    let file = c.file("Notes", "The bridge opened. Rae will check the path.\nLunch was good! Please book a room.");
    let with = json!({"attachments": [file.id]});
    let actions = c.advance(&c.send_with("next steps", with.clone()));
    assert_eq!(actions.text("result"), "• Rae will check the path.\n• Please book a room.");
    let summary = c.advance(&c.send_with("/summary bridge", with.clone()));
    assert!(summary.text("result").starts_with("• Notes\n• The bridge opened."));
    let low = c.change(&c.lead, json!({"effort": "Low"}));
    let short = c.advance(&c.send_with("/summary bridge lunch", with));
    assert_eq!(short.text("result"), "• Notes\n• The bridge opened.\n• Lunch was good!");
    assert_eq!(short.int("configVersion"), low.version);
    assert_eq!(
        c.advance(&c.send("/summary")).text("result"),
        "No readable input. Attach a document or supply an approved source."
    );
    let empty = c.file("Scan", "");
    let failed = c.advance(&c.send_with("/summary", json!({"attachments": [empty.id]})));
    assert_eq!(failed.text("result"), "Scan has no readable text. Send your message again without it.");
}

#[test]
fn today_counts_this_chat_scope_and_needs_lists_decisions() {
    let c = Crew::new();
    let quiet = c.advance(&c.send("What needs me?"));
    assert_eq!(quiet.text("result"), "Nothing needs you yet.");
    let pending = c.advance(&c.send("/page Trail | First"));
    let schedule = c.schedule("/draft Weekly | Review");
    c.change(&schedule, json!({"next": now()}));
    let today = c.advance(&c.send("Brief me on today"));
    let text = today.text("result");
    assert!(text.starts_with("Today · "), "{text}");
    for line in ["1. 1 waiting for a decision.", "• /page Trail | First", "2. 1 completed today.", "• Repeat"] {
        assert!(text.contains(line), "{text}");
    }
    assert!(text.contains("3. 1 scheduled later today."), "{text}");
    let needs = c.advance(&c.send("/needs"));
    assert_eq!(needs.text("result"), "1 waiting on you\n\n1. Approval · Mercury");
    assert!(needs.has("inboxReport"));
    let (a, thread) = c.hire("Specialist", json!({}));
    let refused = c.advance(&c.send_with("/needs", json!({"thread": thread.id})));
    assert_eq!((refused.text("agent"), refused.text("result")), (a.id.as_str(), "Ask Mercury in your private chat."));
    assert_eq!(c.get(&pending).text("status"), "waiting");
}

#[test]
fn help_lists_only_commands_that_exist() {
    let c = Crew::new();
    let help = c.advance(&c.send("/help"));
    let text = help.text("result");
    for line in ["/today", "/draft title | body", "/check-file new.txt | contents", "/room name (Mercury)"] {
        assert!(text.contains(line), "{text}");
    }
    for name in text.lines().filter_map(|l| l.strip_prefix('/')).filter_map(|l| l.split(' ').next()) {
        let tried = c.advance(&c.send(&format!("/{name}")));
        assert!(!tried.text("result").starts_with("Unknown tool"), "/{name} is listed but unknown");
        if tried.text("status") == "waiting" {
            c.respond(&tried, "deny", json!({})).unwrap();
        }
    }
}

#[test]
fn submissions_are_checked_before_anything_is_saved() {
    let c = Crew::new();
    let (a, _) = c.hire("Specialist", json!({}));
    let file = c.file("Notes", "Text");
    for (prompt, options) in [
        ("", json!({})),
        ("  ", json!({})),
        (&*"x".repeat(32_001), json!({})),
        ("/summary", json!({"attachments": [file.id, file.id]})),
        ("@Nobody hello", json!({})),
        ("/today", json!({"pageVersion": 1})),
        ("/today", json!({"surprise": 1})),
        ("/today", json!({"skill": "Revenue report"})),
    ] {
        assert_eq!(status(c.try_send(prompt, options)), 422);
    }
    assert_eq!(status(c.try_send("/today", json!({"thread": "missing"}))), 404);
    c.change(&c.main, json!({"closed": true}));
    assert_eq!(status(c.try_send("/today", json!({}))), 422);
    c.change(&c.main, json!({"closed": false}));
    c.change(&c.lead, json!({"tools": ["Brain"]}));
    assert_eq!(status(c.try_send("/today", json!({"delegate": a.id}))), 422);
    assert_eq!(status(c.try_send("/summary", json!({"attachments": [file.id]}))), 422);
    assert!(c.items("job").is_empty());
}

#[test]
fn a_mention_reaches_one_agent_by_its_exact_name() {
    let c = Crew::new();
    let (a, _) = c.hire("Data (North)", json!({}));
    c.hire("Dat", json!({}));
    let job = c.send("@data (north), /today");
    assert_eq!(job.text("agent"), a.id);
    assert_eq!(c.advance(&job).text("status"), "completed");
    c.hire("dat", json!({}));
    assert_eq!(status(c.try_send("@Dat /today", json!({}))), 422);
}

#[test]
fn a_file_plan_is_saved_only_after_its_own_review() {
    let c = Crew::new();
    c.change(&c.lead, json!({"permission": "Just do it"}));
    let idea = c.advance(&c.send("/check-file Field.txt | green"));
    let answer = c.advance(&c.send("Yes, only if it does not exist."));
    assert_eq!(answer.text("replyTo"), idea.id);
    assert!(answer.text("result").starts_with("Nothing was saved. Use Review file"));
    assert!(c.items("artifact").is_empty());
    assert_eq!(idea.text("status"), "completed");
    assert_eq!(status(c.respond(&idea, "approve", json!({}))), 422);
    let request = c.entry(c.act("job.review-file", json!({"id": idea.id})));
    assert_eq!(c.entry(c.act("job.review-file", json!({"id": idea.id}))).id, request.id);
    let waiting = c.advance(&request);
    assert_eq!(waiting.text("wait"), "approval");
    c.respond(&waiting, "deny", json!({})).unwrap();
    let retry = c.entry(c.act("job.retry", json!({"id": request.id})));
    assert_eq!((retry.text("plan"), retry.text("permission")), (idea.id.as_str(), "Ask me first"));
    let again = c.advance(&retry);
    assert_eq!(again.text("wait"), "approval");
    c.respond(&again, "approve", json!({})).unwrap();
    c.file("field.TXT", "existing");
    assert_eq!(c.advance(&retry).text("status"), "failed");
    let texts: Vec<String> = c.items("artifact").iter().map(|a| a.text("text").into()).collect();
    assert_eq!(texts, ["existing"]);
    assert_eq!(c.advance(&c.send("/check-file docs/sample.txt | hello")).text("status"), "failed");
}

#[test]
fn a_file_review_needs_the_same_agent_and_permission() {
    let mut c = Crew::new();
    let plan = c.advance(&c.send("/check-file Field.txt | First line"));
    c.change(&c.lead, json!({"permission": "Read only"}));
    c.restart();
    assert!(c.advance(&c.send("Yes")).text("result").contains("permissions"));
    assert_eq!(status(c.act("job.review-file", json!({"id": plan.id}))), 422);
    for fields in [json!({"permission": "Read only"}), json!({"permission": "Ask me first", "tools": ["Brain"]})] {
        c.change(&c.lead, fields);
        let idea = c.advance(&c.send("Create a file named Handout.txt with \"Just text.\""));
        assert_eq!(idea.text("status"), "completed");
        assert!(idea.text("result").contains("cannot create files"), "{}", idea.text("result"));
        assert!(c.advance(&c.send("Yes, please.")).text("result").contains("permissions"));
        assert_eq!(status(c.act("job.review-file", json!({"id": idea.id}))), 422);
    }
    assert!(c.items("artifact").is_empty());
}

#[test]
fn a_room_plan_only_starts_a_checklist() {
    let c = Crew::new();
    let plan = c.advance(&c.send("Set up a room called River"));
    assert_eq!((plan.text("roomPlan"), plan.text("status")), ("River", "completed"));
    assert!(c.items("room").is_empty());
    let (_, thread) = c.hire("Specialist", json!({}));
    let refused = c.advance(&c.send_with("/room River", json!({"thread": thread.id})));
    assert_eq!(refused.text("result"), "Plan a room in a private conversation with Mercury.");
}

#[test]
fn literal_requests_wait_for_review_even_under_just_do_it() {
    let mut c = Crew::new();
    c.change(&c.lead, json!({"permission": "Just do it"}));
    let idea = c.advance(&c.send(
        "Please create a new text file named Field.txt in my private Artifacts \
         containing only “The lake is green.” Ask me before writing. Do not change any other file.",
    ));
    assert_eq!(idea.get("filePlan"), &json!({"name": "Field.txt", "text": "The lake is green."}));
    assert!(idea.get("proposal").is_null());
    c.restart();
    assert_eq!(c.advance(&c.send("yes")).text("replyTo"), idea.id);
    assert_eq!(c.advance(&c.send("no")).data.get("replyTo"), None);
    let draft = c.advance(&c.send("Prepare a draft with the text \"Check the map\""));
    assert_eq!((draft.text("permission"), draft.text("wait")), ("Ask me first", "approval"));
    assert_eq!(draft.get("proposal")["text"], "Check the map");
    c.respond(&draft, "deny", json!({})).unwrap();
    for prompt in [
        "Create a text file named folder/Field.txt with \"safe\"",
        "Create a file called Private.txt in my Desktop containing \"data\"",
        "Create a file called Story.txt with \"text\" and send it to another person.",
        "Create a draft with \"first\" and \"second\"",
        "Create a draft with \"    \"",
    ] {
        let answer = c.advance(&c.send(prompt));
        assert!(!answer.has("filePlan") && !answer.has("proposal"), "{prompt}");
    }
    c.change(&c.lead, json!({"permission": "Read only"}));
    assert_eq!(c.advance(&c.send("Create a draft with \"Contents\"")).text("status"), "failed");
    assert!(c.items("artifact").is_empty());
}

#[test]
fn a_member_runs_in_a_local_room_only_after_the_owner_allows_it() {
    let c = Crew::new();
    c.join();
    let (a, _) = c.hire("Reader", json!({"shared": true}));
    let (room, thread) = c.room(&[&a]);
    let prompt = json!({"thread": thread.id, "prompt": "/draft Guidelines | Use B6 stock."});
    let gate = c.entry(c.act_as(OTHER, "job.send", prompt.clone()));
    assert_eq!((gate.text("wait"), gate.text("roomApprover")), ("room", OWNER));
    assert_eq!(c.get(&room).text("goal"), "/draft Guidelines | Use B6 stock.");
    assert_eq!(c.advance(&gate).int("started"), 0);
    let approve = rev(&gate, json!({"choice": "approve"}));
    assert_eq!(status(c.act_as(OTHER, "job.respond", approve.clone())), 403);
    assert_eq!(status(c.act("job.respond", rev(&gate, json!({"choice": "answer", "text": "x"})))), 422);
    c.act("job.respond", approve).unwrap();
    let draft = c.advance(&gate);
    assert_eq!((draft.text("wait"), draft.owner.as_str()), ("approval", OTHER));
    assert_eq!(status(c.act("job.respond", rev(&draft, json!({"choice": "approve"})))), 403);
    c.change(&room, json!({"agents": []}));
    assert_eq!(c.approve(&draft).text("result"), "Room participants changed.");
    c.change(&room, json!({"agents": [a.id]}));
    let second = c.entry(c.act_as(OTHER, "job.send", prompt));
    let denied = c.entry(c.act("job.respond", rev(&second, json!({"choice": "deny"}))));
    assert_eq!(denied.text("result"), "The room owner declined this run.");
    let own = c.advance(&c.send_with("/today", json!({"thread": thread.id})));
    assert_eq!(own.text("status"), "completed");
}

#[test]
fn a_retry_keeps_its_files_delegate_and_schedule() {
    let c = Crew::new();
    let file = c.file("Notes", "The bridge opened.");
    let (a, _) = c.hire("Specialist", json!({}));
    let job = c.send_with("/summary", json!({"delegate": a.id, "attachments": [file.id]}));
    c.act("job.stop", rev(&job, json!({}))).unwrap();
    let again = c.entry(c.act("job.retry", json!({"id": job.id})));
    assert_eq!((again.text("agent"), again.strings("attachments")), (a.id.as_str(), vec![file.id.clone()]));
    let schedule = c.schedule("/draft Note | Review");
    let run = c.occurrence(&schedule, None);
    c.act("job.stop", rev(&run, json!({}))).unwrap();
    let retry = c.entry(c.act("job.retry", json!({"id": run.id})));
    assert_eq!((retry.text("schedule"), retry.text("trigger")), (schedule.id.as_str(), "Retry"));
    assert_eq!(c.get(&schedule).text("last"), retry.id);
    assert_eq!(status(c.act("job.retry", json!({"id": run.id}))), 422);
    let card = c.change(&c.send("/today"), json!({"parentJob": job.id, "status": "failed"}));
    assert_eq!(status(c.act("job.retry", json!({"id": card.id}))), 422);
    let lost: Entry = c.change(&card, json!({"parentJob": "", "unconfirmed": true}));
    assert_eq!(status(c.act("job.retry", json!({"id": lost.id}))), 422);
}

#[test]
fn a_shared_room_always_asks_and_may_be_stricter() {
    let c = Crew::new();
    let (a, _) = c.hire("Reader", json!({"shared": true, "permission": "Just do it"}));
    let (room, thread) = c.room(&[&a]);
    let send = || c.send_with("/draft Notes | Text", json!({"thread": thread.id}));
    for (saved, expected) in [("Just do it", "Ask me first"), ("Read only", "Read only"), ("Odd", "Read only")] {
        c.change(&room, json!({"permission": saved}));
        assert_eq!(send().text("permission"), expected);
    }
    let private = c.hire("Private", json!({})).0;
    c.change(&room, json!({"agents": [a.id, private.id]}));
    assert_eq!(status(c.try_send("/today", json!({"thread": thread.id, "delegate": private.id}))), 422);
}

#[test]
fn attachments_stay_with_their_room_recipient_and_version() {
    let c = Crew::new();
    let (a, _) = c.hire("Reader", json!({"shared": true}));
    let (_, thread) = c.room(&[&a]);
    let file = c.file("Notes", "The bridge opened.");
    let attach = |to: &Entry| c.try_send("/summary", json!({"thread": to.id, "attachments": [file.id]}));
    assert_eq!(attach(&thread).unwrap_err().message, "Add a room copy to share this file.");
    for (fields, message) in [
        (json!({"room": thread.text("room")}), "That file belongs to another room."),
        (json!({"room": "", "agent": a.id}), "Choose a file available to the recipient."),
        (json!({"agent": "", "size": 10_000_001}), "Chat files are limited to 10 MB or 5 MB for images."),
        (json!({"type": "Images", "size": 5_000_001}), "Chat files are limited to 10 MB or 5 MB for images."),
    ] {
        c.change(&file, fields);
        assert_eq!(attach(&c.main).unwrap_err().message, message);
    }
    c.change(&file, json!({"type": "Pages", "size": 10_000_000}));
    let job = c.entry(attach(&c.main));
    c.change(&file, json!({"text": "The bridge closed."}));
    assert_eq!(c.advance(&job).text("result"), "An attachment changed. Review the latest file and retry.");
}
