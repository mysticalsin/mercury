//! Room approval cards authorize one exact room change.

use crew_core::{Entry, jobs, now};
use serde_json::{Value, json};

use crate::case::{ADMIN, OTHER, OWNER};
use crate::run::{Run, edit, rev};

fn send(run: &Run, prompt: &str) -> Entry {
    run.send(OWNER, &run.main, prompt)
}

fn ask_in(run: &Run, actor: &str, thread: &Entry, prompt: &str) -> Entry {
    let card = run.advance(&run.send(actor, thread, prompt));
    assert_eq!((card.text("status"), card.text("wait")), ("waiting", "approval"), "{}", card.text("result"));
    card
}

fn ask(run: &Run, prompt: &str) -> Entry {
    ask_in(run, OWNER, &run.main, prompt)
}

fn yes(run: &Run, card: &Entry) -> Entry {
    run.respond(OWNER, card, "approve", json!({}))
}

fn refused(run: &Run, code: u16, actor: &str, card: &Entry, more: Value) {
    run.fails(code, actor, "job.respond", edit(card, more));
}

fn failed(run: &Run, actor: &str, thread: &Entry, prompt: &str) {
    let job = run.advance(&run.send(actor, thread, prompt));
    assert_eq!(job.text("status"), "failed", "{prompt}: {}", job.text("result"));
}

fn text(card: &Entry) -> String {
    card.get("proposal")["text"].as_str().unwrap().into()
}

#[test]
fn a_reviewed_room_is_created_once_and_its_brief_is_posted_as_the_requester() {
    let mut run = Run::new();
    run.hire("Analyst", json!({"permission": "Just do it"}));
    let prompt = "/room Board prep | Analyst, Mercury | /page Findings | First draft";
    let card = ask(&run, prompt);
    assert!(run.items("room").is_empty());
    assert!(text(&card).contains("Lead · Analyst") && text(&card).contains("First draft"));
    refused(&run, 422, OWNER, &card, json!({"choice": "edit", "name": "Second", "text": "Something else"}));
    refused(&run, 422, OWNER, &card, json!({"choice": "answer", "text": "Yes"}));
    run.respond(OWNER, &card, "deny", json!({}));
    assert!(run.items("room").is_empty());
    let retry = run.advance(&run.does(OWNER, "job.retry", json!({"id": card.id})));
    let approved = yes(&run, &retry);
    run.restart();
    let result = run.advance(&approved);
    assert_eq!(result.text("status"), "completed", "{}", result.text("result"));
    let room = run.get(result.text("roomLink"));
    assert_eq!((room.text("name"), room.text("goal")), ("Board prep", "/page Findings | First draft"));
    let first = run.advance(&run.get(result.text("briefJob")));
    assert_eq!(
        (first.owner.as_str(), first.text("room"), first.text("agent"), first.text("status")),
        (OWNER, room.id.as_str(), room.text("lead"), "waiting")
    );
    assert!(run.items("artifact").is_empty());
    run.advance(&yes(&run, &first));
    assert_eq!(run.items("artifact")[0].text("room"), room.id);
    refused(&run, 409, OWNER, &retry, json!({"choice": "approve"}));
    assert_eq!(run.items("room").len(), 1);
    failed(&run, OWNER, &run.main, prompt);
}

#[test]
fn natural_phrases_pick_unique_names_and_show_a_link_to_open() {
    let run = Run::new();
    run.hire("Marketing", json!({}));
    run.hire("Research", json!({}));
    let card = ask(&run, "Get marketing and research on the launch plan");
    assert_eq!(card.get("proposal")["name"], "Launch plan");
    assert!(text(&card).contains("Mercury, Marketing, Research"));
    let result = run.advance(&yes(&run, &card));
    let link = run.advance(&send(&run, "Open room Launch plan"));
    assert_eq!(link.text("roomLink"), result.text("roomLink"));
    let data = json!({"thread": run.main.id, "prompt": "Other topic", "handoff": link.id});
    run.fails(422, OWNER, "job.send", data);
    failed(&run, OWNER, &run.main, "Get marketing and payments on the launch plan two");
}

#[test]
fn an_out_of_date_review_is_refused_before_and_after_consent() {
    let run = Run::new();
    let analyst = run.hire("Analyst", json!({}));
    let change = |agent: &Entry, title: &str| {
        run.does(OWNER, "agent.change", edit(agent, json!({"changes": {"title": title}})))
    };
    let prompt = "/room Board prep | Analyst | /today";
    let card = ask(&run, prompt);
    let analyst = change(&analyst, "One");
    refused(&run, 409, OWNER, &card, json!({"choice": "approve"}));
    run.respond(OWNER, &card, "deny", json!({}));
    let approved = yes(&run, &ask(&run, prompt));
    change(&analyst, "Two");
    assert_eq!(run.advance(&approved).text("status"), "failed");
    assert!(run.items("room").is_empty());
}

#[test]
fn a_room_name_with_invisible_characters_never_reaches_a_card() {
    let run = Run::new();
    run.hire("Analyst", json!({}));
    for name in ["Board\u{200b} prep", "\u{202e}perp draoB"] {
        let answer = run.advance(&send(&run, &format!("/room {name} | Analyst | /today")));
        assert_eq!((answer.text("status"), answer.has("proposal")), ("failed", false), "{name:?}");
        assert!(answer.text("result").contains("room name up to 100 characters"));
    }
}

#[test]
fn a_failed_brief_leaves_no_room_behind() {
    let run = Run::new();
    run.hire("Analyst", json!({}));
    let approved = yes(&run, &ask(&run, "/room Board prep | Analyst | /today"));
    // Posting the brief creates a job. Refuse exactly that insert.
    run.open(OWNER, |ctx| {
        ctx.db.execute_batch(
            "CREATE TRIGGER no_brief BEFORE INSERT ON entries WHEN new.kind='job' \
             BEGIN SELECT RAISE(ABORT, 'interrupted'); END",
        )?;
        Ok(())
    })
    .unwrap();
    assert_eq!(run.advance(&approved).text("status"), "failed");
    assert!(run.items("room").is_empty());
    assert!(run.items("thread").iter().all(|t| t.text("room").is_empty()));
}

#[test]
fn owner_changes_keep_other_fields_and_never_widen_access_by_themselves() {
    let run = Run::new();
    let research = run.shared_hire("Research");
    let scout = run.shared_hire("Scout");
    let data = json!({"name": "Launch", "agents": [research.id], "rules": "Preserve these"});
    let room = run.does(OWNER, "room.save", data);
    for invalid in [
        "remove Research | add Scout",
        "access Just do it",
        "add Unknown",
        "lead Scout",
        "remove Research",
        "location Cloud",
        "name Twice | name Again",
    ] {
        failed(&run, OWNER, &run.main, &format!("/change-room Launch | {invalid}"));
    }
    let card = ask(&run, "Make Scout the lead of the Launch room and add Scout");
    let changed = run.advance(&yes(&run, &card));
    assert_eq!(changed.text("status"), "completed", "{}", changed.text("result"));
    let room = run.fresh(&room);
    assert_eq!((room.text("lead"), room.text("rules")), (scout.id.as_str(), "Preserve these"));
    let more = ask(&run, "/change-room Launch | name North | location Local | access Read only | goal Ship in June");
    run.advance(&yes(&run, &more));
    let done = run.fresh(&room);
    assert_eq!(
        ["name", "location", "permission", "goal", "rules"].map(|k| done.text(k)),
        ["North", "Local", "Read only", "Ship in June", "Preserve these"]
    );
}

#[test]
fn a_member_may_rename_and_add_agents_but_not_override_lead_or_scope() {
    let run = Run::new();
    run.join(OTHER, "member");
    let leader = run.shared_hire("Reviewer");
    let scout = run.shared_hire("Scout");
    let data = json!({"name": "Draft", "agents": [leader.id], "members": [OTHER], "goal": "Collect notes"});
    let room = run.does(OWNER, "room.save", data);
    let thread = run.thread_of(&room);
    for command in ["private", "goal Change", "lead Reviewer", "access Read only", "remove Reviewer"] {
        failed(&run, OTHER, &thread, &format!("/change-room this | {command}"));
    }
    let card = ask_in(&run, OTHER, &thread, "/change-room this | name Board | add Scout");
    refused(&run, 403, OWNER, &card, json!({"choice": "approve"}));
    let queued = run.respond(OTHER, &card, "approve", json!({}));
    let finished = run.advance(&queued);
    assert_eq!(finished.text("status"), "completed", "{}", finished.text("result"));
    let updated = run.fresh(&room);
    assert!(updated.contains("agents", &scout.id));
    assert_eq!((updated.text("name"), updated.owner.as_str()), ("Board", OWNER));
    let bypass = edit(&updated, json!({"name": "Bypass", "agents": updated.strings("agents")}));
    run.fails(403, OTHER, "room.save", bypass);
    for prompt in ["/open-room Hidden", "/change-room Other | name Wrong", "/delete-room Board",
        "/room Another | Reviewer | /today"]
    {
        failed(&run, OTHER, &thread, prompt);
    }
    failed(&run, OTHER, &thread, "@Scout /change-room this | name Test");
}

#[test]
fn sharing_needs_current_history_eligible_agents_and_current_members() {
    let run = Run::new();
    run.join(OTHER, "member");
    run.join(ADMIN, "member");
    let leader = run.shared_hire("Reviewer");
    let data = json!({"name": "Notes", "agents": [leader.id], "goal": "No changes"});
    let room = run.does(OWNER, "room.save", data);
    let prompt = format!("/change-room Notes | share | invite {OTHER}");
    let plan = ask(&run, &prompt);
    assert!(text(&plan).contains("New members will see"));
    run.act("room.assign", edit(&room, json!({"assignee": OWNER, "title": "New history"})));
    refused(&run, 409, OWNER, &plan, json!({"choice": "approve"}));
    run.respond(OWNER, &plan, "deny", json!({}));
    run.advance(&yes(&run, &ask(&run, &prompt)));
    assert_eq!(run.try_get(OTHER, &room.id).unwrap().strings("members"), [OTHER]);
    let approved = yes(&run, &ask(&run, &format!("/change-room Notes | invite {ADMIN}")));
    run.act("people.remove", json!({"address": ADMIN}));
    assert_eq!(run.advance(&approved).text("status"), "failed");
    assert_eq!(run.fresh(&room).strings("members"), [OTHER]);
    run.advance(&yes(&run, &ask(&run, "/change-room Notes | private")));
    crate::case::denied(404, run.try_get(OTHER, &room.id));
}

/// The board looks at its cards once a second. What it notes there is nobody's change of the room.
#[test]
fn a_room_is_deleted_and_shared_also_when_the_board_has_just_followed_a_task() {
    let run = Run::new();
    run.join(OTHER, "member");
    let leader = run.shared_hire("Reviewer");
    let room = run.does(OWNER, "room.save", json!({"name": "Monthly", "agents": [leader.id]}));
    run.worker.tick(now()).unwrap();
    for (request, choice, more) in [
        (format!("/change-room Monthly | share | invite {OTHER}"), "approve", json!({})),
        ("/delete-room Monthly".into(), "delete-room", json!({"name": "Monthly"})),
    ] {
        run.act("room.assign", edit(&run.fresh(&room), json!({"title": "Check totals", "assignee": OWNER})));
        let card = run.respond(OWNER, &ask(&run, &request), choice, more);
        run.worker.tick(now() + 2_000).unwrap();
        let done = run.advance(&card);
        assert_eq!(done.text("status"), "completed", "{request}: {}", done.text("result"));
    }
}

#[test]
fn full_access_rooms_take_no_new_agents_and_schedules_cannot_request() {
    let run = Run::new();
    run.hire("Scout", json!({}));
    run.act("room.save", json!({"name": "Unsafe", "agents": [run.lead.id], "permission": "Just do it"}));
    for changes in ["add Scout", "access Ask me first | add Scout"] {
        failed(&run, OWNER, &run.main, &format!("/change-room Unsafe | {changes}"));
    }
    let action = run
        .open(OWNER, |ctx| {
            let send = jobs::Send { thread: run.main.id.clone(), prompt: "/delete-room Unsafe".into(), ..Default::default() };
            jobs::submit(ctx, send, jobs::Submit { schedule: "periodic".into(), ..Default::default() })
        })
        .unwrap();
    assert_eq!(run.advance(&action).text("status"), "failed");
    assert_eq!(run.items("room").len(), 1);
}

#[test]
fn deletion_needs_the_typed_name_current_contents_and_happens_once() {
    let run = Run::new();
    let room = run.does(OWNER, "room.save", json!({"name": "Monthly", "agents": [run.lead.id]}));
    let task = run.does(OWNER, "room.assign", edit(&room, json!({"title": "Check totals", "assignee": OWNER})));
    let review = ask(&run, "/delete-room Monthly");
    assert!(text(&review).contains("cannot undo"));
    refused(&run, 422, OWNER, &review, json!({"choice": "approve"}));
    refused(&run, 422, OWNER, &review, json!({"choice": "delete-room", "name": "Other"}));
    let typed = json!({"name": "Monthly"});
    let queued = run.respond(OWNER, &review, "delete-room", typed.clone());
    run.act("room.task", edit(&task, json!({"operation": "complete", "note": "OK"})));
    assert_eq!(run.advance(&queued).text("status"), "failed");
    assert_eq!(run.items("room").len(), 1);
    let again = run.advance(&run.does(OWNER, "job.retry", json!({"id": review.id})));
    let removed = run.advance(&run.respond(OWNER, &again, "delete-room", typed));
    assert_eq!(removed.text("status"), "completed", "{}", removed.text("result"));
    assert!(run.items("roomTask").is_empty() && run.items("room").is_empty());
    failed(&run, OWNER, &run.main, "/open-room Monthly");
    let _ = rev(&run.main);
}

#[test]
fn a_team_proposal_is_hired_only_once() {
    let run = Run::new();
    let proposal = run.advance(&send(&run, "/team finance team"));
    assert_eq!(proposal.text("teamProposal"), "Finance team", "{}", proposal.text("result"));
    let data = json!({"name": "Money", "template": "Finance team", "proposal": proposal.id,
        "schedules": ["Overdue invoices"], "zone": "UTC"});
    let hired = run.act("team.hire", data.clone());
    assert_eq!(hired["room"]["template"], "Finance team");
    let schedules = run.items("schedule");
    assert_eq!(schedules.len(), 1);
    assert!(!schedules[0].has("enabled"));
    assert_eq!(schedules[0].text("agent"), hired["roster"]["Ledger"].as_str().unwrap());
    assert_eq!(run.fails(422, OWNER, "team.hire", data), "This team was already hired.");
    failed(&run, OWNER, &run.main, "/team nobody");
}
