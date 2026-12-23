use crew_core::brain;
use serde_json::json;

use crate::case::{OTHER, OWNER};
use crate::run::{Run, Team, edit, rev};

#[test]
fn a_local_member_request_waits_for_the_owner_and_feedback_stays_in_the_room() {
    let mut team = Team::new();
    let job = team.send(OTHER, &team.thread, "/draft Guidelines | Use B6 stock.");
    assert_eq!(job.text("wait"), "room");
    assert_eq!(team.fresh(&team.room).text("goal"), job.text("prompt"));
    assert_eq!(team.advance(&job).int("started"), 0);
    team.fails(403, OTHER, "job.respond", edit(&job, json!({"choice": "approve"})));
    team.respond(OWNER, &job, "approve", json!({}));
    team.run.restart();
    let draft = team.advance(&job);
    assert_eq!(draft.text("wait"), "approval", "{}", draft.text("result"));
    team.fails(403, OWNER, "job.respond", edit(&draft, json!({"choice": "approve"})));
    let declined = team.respond(OTHER, &draft, "deny", json!({}));
    let lesson = edit(&declined, json!({"text": "Choose recycled stock."}));
    let note = team.does(OTHER, "room.feedback", lesson);
    assert_eq!(note.text("room"), team.room.id);
    assert!(team.items("artifact").is_empty());
    let outside = team.open(OWNER, |ctx| brain::search(ctx, "recycled", &team.doer.id, None, 6, true)).unwrap();
    assert!(outside.is_empty());
    let inside = team
        .open(OWNER, |ctx| {
            let room = ctx.get(&team.room.id, "room")?;
            brain::search(ctx, "recycled", &team.doer.id, Some(&room), 6, true)
        })
        .unwrap();
    assert_eq!(inside.len(), 1);
    assert_eq!(inside[0]["id"], note.id.as_str());
    let again = team.fresh(&declined);
    let message = team.fails(422, OTHER, "room.feedback", edit(&again, json!({"text": "Twice."})));
    assert_eq!(message, "You already shared feedback on this decision.");
    team.change(json!({"members": [], "shared": false}));
    crate::case::denied(404, team.try_get(OTHER, &note.id));
}

#[test]
fn a_declined_room_run_needs_a_fresh_decision_and_a_stricter_room_cancels_it() {
    let mut team = Team::new();
    let job = team.send(OTHER, &team.thread, "/today");
    let stopped = team.respond(OWNER, &job, "deny", json!({}));
    assert_eq!(stopped.text("status"), "denied");
    let attempt = team.does(OTHER, "job.retry", json!({"id": job.id}));
    assert_eq!(attempt.text("wait"), "room");
    team.change(json!({"permission": "Read only"}));
    assert_eq!(team.fresh(&attempt).text("status"), "cancelled");
    team.fails(409, OWNER, "job.respond", edit(&attempt, json!({"choice": "approve"})));
    let result = team.advance(&team.send(OWNER, &team.thread, "/page Now | text"));
    assert_eq!(result.text("status"), "failed");
    assert!(result.text("result").contains("Read only"));
    let current = team.fresh(&team.room);
    let mut data = edit(&current, team.options.clone());
    data["permission"] = "Just do it".into();
    team.fails(422, OWNER, "room.save", data);
}

#[test]
fn leaving_and_deleting_a_room_stop_its_work_and_need_the_right_person() {
    let team = Team::new();
    let message = team.fails(403, OWNER, "room.leave", rev(&team.room));
    assert_eq!(message, "The room’s owner can delete it instead.");
    let waiting = team.send(OTHER, &team.thread, "/today");
    team.act_as(OTHER, "room.leave", rev(&team.fresh(&team.room)));
    assert_eq!(team.fresh(&team.room).strings("members"), Vec::<String>::new());
    assert_eq!(team.try_get(OWNER, &waiting.id).unwrap().text("status"), "cancelled");
    crate::case::denied(404, team.try_get(OTHER, &waiting.id));
    let current = team.fresh(&team.room);
    team.fails(422, OWNER, "room.delete", edit(&current, json!({"name": "study"})));
    team.act("room.delete", edit(&current, json!({"name": "Study"})));
    assert!(team.items("room").is_empty());
    assert!(team.items("thread").iter().all(|t| t.text("room").is_empty()));
}

#[test]
fn a_listed_team_is_hired_with_chosen_roles_and_paused_schedules() {
    let run = Run::new();
    let proposal = run.advance(&run.send(OWNER, &run.main, "/team Finance team"));
    let agent = run.hire("Books", json!({}));
    let data = |choices: serde_json::Value| {
        json!({"template": "Finance team", "name": "Finance", "proposal": proposal.id,
            "names": {"Ledger": "Payments"}, "schedules": ["Monday’s numbers", "Overdue invoices"],
            "choices": choices})
    };
    // Skipping the role a chosen schedule needs refuses the whole hire.
    run.fails(422, OWNER, "team.hire", data(json!({"Weekly numbers": "skip"})));
    assert_eq!(run.items("agent").len(), 2);
    assert!(run.items("room").is_empty());
    let result = run.act("team.hire", data(json!({"Bookkeeper": agent.id})));
    assert_eq!(run.get(result["roster"]["Ledger"].as_str().unwrap()).text("name"), "Payments");
    assert_eq!(result["roster"]["Bookkeeper"], agent.id.as_str());
    let schedules = run.items("schedule");
    assert_eq!(schedules.len(), 2);
    assert!(schedules.iter().all(|s| !s.has("enabled") && !s.has("room")));
}

#[test]
fn a_hired_team_gets_its_own_apps_a_listing_under_the_room_and_a_word_from_its_lead() {
    let run = Run::new();
    let data = |access: serde_json::Value| json!({"template": "Sales team", "name": "Sales", "access": access});
    run.fails(422, OWNER, "team.hire", data(json!({"Prospector": {"Stripe": "read"}})));
    run.fails(422, OWNER, "team.hire", data(json!({"Nobody": {}})));
    let result = run.act("team.hire", data(json!({"Prospector": {"HubSpot": "ask"}, "Deal desk": {"HubSpot": "none"}})));
    let room = run.get(result["room"]["id"].as_str().unwrap());
    let member = |role: &str| run.get(result["roster"][role].as_str().unwrap());
    let prospector = member("Prospector");
    assert_eq!(*prospector.get("apps"), json!([{"name": "HubSpot", "access": "ask"}]));
    assert_eq!(*member("Deal desk").get("apps"), json!([{"name": "HubSpot", "access": "none"}]));
    assert_eq!((prospector.text("team"), prospector.text("setup")), (&*room.id, "apps"));
    assert!(prospector.text("rules").contains("Give a reason and a source"));
    let intro = room.get("intro");
    assert_eq!(intro["lead"], result["roster"]["Sales lead"]);
    assert_eq!(intro["members"].as_array().unwrap().len(), 5);
    assert_eq!(intro["members"][1]["does"], "Finds companies that fit and says why.");
}

#[test]
fn a_shared_team_needs_its_listed_lead_and_stays_private_until_people_join() {
    let run = Run::new();
    run.join(OTHER, "member");
    let private = json!({"name": "Private", "agents": [run.lead.id], "members": [OTHER]});
    run.fails(422, OWNER, "room.save", private);
    run.fails(422, OWNER, "team.hire", json!({"template": "Sales team", "name": "Sales", "lead": "Unlisted"}));
    assert_eq!(run.items("agent").len(), 1);
    let room = run.act(
        "team.hire",
        json!({"template": "Sales team", "name": "Sales", "shared": true, "choices": {"Prospector": "skip"}}),
    )["room"]
        .clone();
    assert_eq!(room["agents"].as_array().unwrap().len(), 4);
    let id = room["id"].as_str().unwrap();
    crate::case::denied(404, run.try_get(OTHER, id));
    let current = run.get(id);
    let invite = json!({"name": "Sales", "members": [OTHER], "agents": room["agents"]});
    run.act("room.save", edit(&current, invite));
    assert!(run.try_get(OTHER, id).unwrap().has("shared"));
    let lead = run.get(room["lead"].as_str().unwrap());
    run.fails(422, OWNER, "agent.change", edit(&lead, json!({"changes": {"scope": "private"}})));
}

#[test]
fn a_room_plan_makes_one_room_for_the_person_who_planned_it() {
    let run = Run::new();
    let plan = run.advance(&run.send(OWNER, &run.main, "Set up a room called River"));
    assert_eq!(plan.text("roomPlan"), "River", "{}", plan.text("result"));
    run.join(OTHER, "member");
    let theirs = run.items_as(OTHER, "agent").into_iter().find(|a| a.owner == OTHER).unwrap();
    let other = json!({"name": "Someone else’s room", "plan": plan.id, "agents": [theirs.id]});
    run.fails(404, OTHER, "room.save", other);
    let args = json!({"name": "River", "plan": plan.id, "agents": [run.lead.id]});
    let room = run.act("room.save", args.clone());
    assert_eq!(run.items("roomSetup")[0].text("target"), room["id"].as_str().unwrap());
    run.fails(422, OWNER, "room.save", args);
    assert!(run.items_as(OTHER, "roomSetup").is_empty());
}
