use crew_core::settings::personal;
use crew_core::{org, workspaces};
use serde_json::json;

use crate::case::{ADMIN, Case, OTHER, OWNER, denied, edit, rev};

#[test]
fn entitlement_and_invitations() {
    let case = Case::new();
    case.act("people.invite", json!({"address": OTHER}));
    denied(404, case.open(OTHER, |ctx| ctx.all("agent")));
    let config = &case.store.config;
    denied(404, case.store.write(|db| workspaces::answer_invite(db, config, ADMIN, &case.wid, true)));
    case.join(OTHER, "member");
    case.join(ADMIN, "admin");
    assert_ne!(case.items_as(OTHER, "agent")[0].id, case.lead.id);
    let missing = "missing@example.invalid";
    denied(403, case.try_act("people.invite", OTHER, json!({"address": missing})));
    denied(403, case.try_act("people.invite", ADMIN, json!({"address": missing, "role": "admin"})));
    denied(403, case.try_act("people.role", ADMIN, json!({"address": OTHER, "role": "admin"})));
    denied(422, case.try_act("people.invite", OWNER, json!({"address": "nobody"})));
    denied(422, case.try_act("people.invite", OWNER, json!({"address": OTHER})));
    case.act("people.role", json!({"address": OTHER, "role": "owner"}));
    denied(403, case.try_act("people.role", OWNER, json!({"address": OTHER, "role": "member"})));
    case.act_as(OTHER, "people.role", json!({"address": ADMIN, "role": "member"}));
    assert_eq!(case.count("SELECT count(*) FROM members WHERE role='owner'"), 1);
}

#[test]
fn an_invitation_can_be_revoked_or_declined() {
    let case = Case::new();
    case.join(ADMIN, "admin");
    case.act("people.invite", json!({"address": OTHER, "role": "admin"}));
    denied(403, case.try_act("people.revoke", ADMIN, json!({"address": OTHER})));
    case.act("people.revoke", json!({"address": OTHER}));
    denied(403, case.try_act("people.revoke", OWNER, json!({"address": OTHER})));
    case.act("people.invite", json!({"address": OTHER}));
    let config = &case.store.config;
    case.store.write(|db| workspaces::answer_invite(db, config, OTHER, &case.wid, false)).unwrap();
    denied(404, case.open(OTHER, |ctx| ctx.all("agent")));
    denied(404, case.store.write(|db| workspaces::answer_invite(db, config, OTHER, &case.wid, true)));
}

#[test]
fn personal_settings_workspace_boundaries_and_conflicts() {
    let case = Case::new();
    case.join(OTHER, "member");
    let set = |actor, group: &str, values| case.try_act("settings", actor, json!({"group": group, "values": values}));
    set(OWNER, "personal", json!({"look": "Light"})).unwrap();
    set(OWNER, "member", json!({"panelWidth": 520})).unwrap();
    let stale = json!({"group": "personal", "values": {"look": "Dusk"}, "previous": {"look": "Graphite"}});
    denied(409, case.try_act("settings", OWNER, stale));
    denied(422, set(OWNER, "personal", json!({"look": "Invalid"})));
    denied(403, set(OTHER, "workspace", json!({"parallel": 5})));
    let second = case.store.write(|db| workspaces::create_workspace(db, &case.store.config, OWNER, "Other")).unwrap();
    case.store
        .edit(&second, OWNER, |ctx| {
            assert_eq!(personal(ctx)?["look"], "Light");
            assert!(ctx.prefs.is_empty());
            denied(404, ctx.find(&case.lead.id));
            Ok(())
        })
        .unwrap();
    assert_eq!(case.open(OTHER, personal).unwrap()["look"], "Graphite");
}

#[test]
fn sharing_is_independent_of_conversations() {
    let case = Case::new();
    case.join(OTHER, "member");
    denied(403, case.try_act("agent.hire", OTHER, json!({"name": "A", "purpose": "B", "scope": "workspace"})));
    let agent = case.hire("Specialist", json!({"scope": "workspace"}));
    assert_eq!(case.try_get(OTHER, &agent.id).unwrap().owner, OWNER);
    let another = case.act_as(OTHER, "thread.main", json!({"id": agent.id}));
    let mine = case.act("thread.main", json!({"id": agent.id}));
    assert_ne!(mine["id"], another["id"]);
    denied(404, case.try_get(OTHER, mine["id"].as_str().unwrap()));
    let change = |actor, changes| case.try_act("agent.change", actor, edit(&agent, json!({"changes": changes})));
    denied(403, change(OTHER, json!({"name": "Overwritten"})));
    denied(422, change(OWNER, json!({"permission": "Just do it"})));
    denied(422, change(OWNER, json!({"lead": true})));
    change(OWNER, json!({"title": "Writer"})).unwrap();
    denied(409, change(OWNER, json!({"title": "Research"})));
    let history = "SELECT count(*) FROM revisions WHERE json_extract(data,'$.name')='Specialist'";
    assert_eq!(case.count(history), 1);
}

#[test]
fn a_shared_room_keeps_its_agents_shared() {
    let case = Case::new();
    case.join(OTHER, "member");
    let agent = case.hire("Specialist", json!({"scope": "workspace"}));
    let (room, _) = case.room(OWNER, "Sales", &agent, &[OTHER]);
    assert!(case.try_get(OTHER, &room.id).unwrap().has("shared"));
    let private = edit(&agent, json!({"changes": {"scope": "private"}}));
    let message = denied(422, case.try_act("agent.change", OWNER, private));
    assert_eq!(message, "Remove this agent from shared or other people’s rooms first.");
}

#[test]
fn org_history_cycle_and_revocation() {
    let case = Case::new();
    case.join(OTHER, "member");
    case.act("people.report", json!({"address": OTHER, "manager": OWNER}));
    case.hire("Private", json!({}));
    let visible = case.hire("Shared", json!({"scope": "workspace", "reports": OTHER}));
    // Everything so far happened last month.
    case.store.write(|db| Ok(db.execute("UPDATE organization SET month=month-1", [])?)).unwrap();
    denied(422, case.try_act("people.report", OWNER, json!({"address": OWNER, "manager": OTHER})));
    let past = |actor| case.open(actor, org::history).unwrap()["past"].as_array().unwrap().clone();
    let months = past(OTHER);
    assert_eq!(months.len(), 1);
    let agents = months[0]["agents"].as_array().unwrap();
    assert_eq!(agents.len(), 2);
    assert!(agents.iter().any(|a| a["id"] == visible.id));
    assert!(agents.iter().all(|a| a["name"] != "Private"));
    case.act("agent.change", edit(&visible, json!({"changes": {"scope": "private"}})));
    assert_eq!(past(OTHER)[0]["agents"].as_array().unwrap().len(), 1);
    case.act("people.remove", json!({"address": OTHER}));
    assert!(!case.get(&visible.id).has("reports"));
}

#[test]
fn people_and_roles() {
    let case = Case::new();
    case.join(OTHER, "member");
    let group = case.entry(&case.act("group.save", json!({"name": "People", "people": [OTHER, OWNER]})));
    let renamed = case.act("group.save", edit(&group, json!({"name": "Team", "people": [OWNER, OWNER]})));
    assert_eq!((&renamed["name"], &renamed["people"]), (&json!("Team"), &json!([OWNER])));
    denied(422, case.try_act("group.save", OWNER, json!({"name": "People", "people": [ADMIN]})));
    case.act("people.report", json!({"address": OTHER, "manager": OWNER}));
    denied(422, case.try_act("people.report", OWNER, json!({"address": OWNER, "manager": OTHER})));
    denied(422, case.try_act("people.report", OWNER, json!({"address": OWNER, "manager": ADMIN})));
    let group = case.entry(&renamed);
    denied(403, case.try_act("group.delete", OTHER, rev(&group)));
    case.act("group.delete", rev(&group));
    assert!(case.items("group").is_empty());
}

#[test]
fn skills_and_branch() {
    let case = Case::new();
    let skill = case.entry(&case.act("skill.save", json!({"name": "Outline", "instructions": "Group by date."})));
    case.hire("Specialist", json!({"skills": [skill.id]}));
    denied(422, case.try_act("skill.remove", OWNER, rev(&skill)));
    let done = case.job(OWNER, &case.main, json!({"status": "completed", "ended": 5}));
    case.job(OWNER, &case.main, json!({"status": "failed", "ended": 6}));
    let branch = case.entry(&case.act("thread.new", json!({"parent": case.main.id})));
    assert_eq!((branch.text("type"), branch.text("name")), ("side", "Side chat"));
    assert_eq!(*branch.get("fork"), json!([done.id]));
    denied(422, case.try_act("thread.new", OWNER, json!({"parent": branch.id})));
    case.act("thread.change", edit(&branch, json!({"changes": {"closed": true}})));
    assert!(case.get(&branch.id).has("closed"));
    let first = case.act("thread.new", json!({"parent": case.main.id, "type": "job", "job": done.id}));
    let again = case.act("thread.new", json!({"parent": case.main.id, "type": "job", "job": done.id}));
    assert_eq!(first["id"], again["id"]);
    let closed = edit(&case.main, json!({"changes": {"closed": true}}));
    denied(422, case.try_act("thread.change", OWNER, closed));
}

#[test]
fn skill_switches_limits_and_routing() {
    use crew_core::skills;
    let case = Case::new();
    let on = |key: &str, enabled: bool| json!({"key": key, "enabled": enabled, "previous": !enabled});
    denied(422, case.try_act("agent.hire", OWNER, json!({"name": "A", "purpose": "B", "skills": ["Revenue report"]})));
    case.act("skill.set", on("Revenue report", true));
    denied(409, case.try_act("skill.set", OWNER, on("Revenue report", true)));
    case.join(OTHER, "member");
    denied(403, case.try_act("skill.set", OTHER, on("inbox-triage", true)));
    let agent = case.hire("Analyst", json!({"skills": ["Revenue report"]}));
    let select = |prompt: &str, skill: &str, model: &str| {
        case.open(OWNER, |ctx| skills::select(ctx, &agent, prompt, skill, model, false))
    };
    let (key, pinned) = select("@analyst: /revenue-report for May", "", "Local tools").unwrap();
    assert_eq!((&*key, &pinned["version"]), ("Revenue report", &json!(1)));
    assert_eq!(select("How did revenue do in May?", "", "Local tools").unwrap().0, "Revenue report");
    assert_eq!(select("How did revenue do in May?", "", "Ollama · x").unwrap(), (String::new(), json!({})));
    denied(422, select("Hello", "inbox-triage", "Local tools"));
    let mut job = case.job(OWNER, &case.main, json!({"skill": key, "skillRevision": pinned}));
    case.open(OWNER, |ctx| skills::validate(ctx, &job)).unwrap();
    case.act("skill.set", on("Revenue report", false));
    denied(422, case.open(OWNER, |ctx| skills::validate(ctx, &job)));
    case.act("skill.set", on("Revenue report", true));
    denied(422, case.open(OWNER, |ctx| skills::validate(ctx, &job)));
    job.set("skill", "");
    case.open(OWNER, |ctx| skills::validate(ctx, &job)).unwrap();
    for number in 0..24 {
        case.act("skill.save", json!({"name": format!("Skill {number}"), "instructions": "Text"}));
    }
    let message = denied(422, case.try_act("skill.set", OWNER, on("inbox-triage", true)));
    assert_eq!(message, "Up to 25 skills can be on. Turn another skill off first.");
}

#[test]
fn archiving_stops_dependent_work_and_mercury_stays() {
    let case = Case::new();
    denied(422, case.try_act("agent.archive", OWNER, edit(&case.lead, json!({"archived": true}))));
    let changes = json!({"changes": {"name": "Someone"}});
    denied(422, case.try_act("agent.change", OWNER, edit(&case.lead, changes)));
    let agent = case.hire("Specialist", json!({}));
    let thread = case.entry(&case.act("thread.main", json!({"id": agent.id})));
    let running = case.job(OWNER, &thread, json!({"status": "running", "claim": "worker"}));
    let finished = case.job(OWNER, &thread, json!({"status": "completed", "result": "Done"}));
    let schedule = case.seed(OWNER, "schedule", json!({"agent": agent.id, "enabled": true, "next": 1}), "private");
    let site = case.seed(OWNER, "website", json!({"agent": agent.id, "status": "queued", "todo": ["a"]}), "private");
    case.act("agent.archive", edit(&agent, json!({"archived": true})));
    let stopped = case.get(&running.id);
    assert_eq!((stopped.text("status"), stopped.text("result")), ("cancelled", "Agent archived."));
    assert!(!stopped.has("claim") && stopped.has("ended"));
    assert_eq!(case.get(&finished.id), finished);
    assert!(!case.get(&schedule.id).has("enabled"));
    assert_eq!(case.get(&site.id).text("status"), "cancelled");
    denied(422, case.try_act("thread.main", OWNER, json!({"id": agent.id})));
    case.act("agent.archive", edit(&case.get(&agent.id), json!({"archived": false})));
    assert!(!case.get(&agent.id).has("archived"));
    assert!(!case.get(&schedule.id).has("enabled"), "a restored agent's schedules stay paused");
    case.act("thread.main", json!({"id": agent.id}));
}

#[test]
fn removing_a_member_ends_private_work_and_hands_nothing_over() {
    let case = Case::new();
    case.join(OTHER, "admin");
    let agent = case.entry(&case.act_as(OTHER, "agent.hire", json!({"name": "Mine", "purpose": "Private"})));
    let thread = case.entry(&case.act_as(OTHER, "thread.main", json!({"id": agent.id})));
    let job = case.job(OTHER, &thread, json!({"status": "waiting", "wait": "approval"}));
    case.seed(OTHER, "welcome", json!({"site": "", "apps": ["Slack"], "agents": []}), "private");
    let import = case.seed(OTHER, "import", json!({"status": "queued", "error": ""}), "private");
    let folder = case.seed(OTHER, "folder", json!({"paused": false, "control": 2, "schedule": "x"}), "private");
    let source = case.seed(OTHER, "source", json!({"webDue": 9, "cadence": "Daily"}), "private");
    case.store
        .write(|db| Ok(db.execute("INSERT INTO import_chunks VALUES(?,0,'[]')", [&import.id])?))
        .unwrap();
    let shared = case.hire("Shared", json!({"scope": "workspace"}));
    let (room, _) = case.room(OWNER, "Studio", &shared, &[OTHER]);
    let task = json!({
        "room": room.id, "assignee": OTHER, "state": "open", "events": [], "nudges": 0, "next": 9, "title": "Check",
    });
    let task = case.seed(OWNER, "roomTask", task, "room");
    case.act("people.role", json!({"address": OTHER, "role": "member"}));
    case.act("people.remove", json!({"address": OTHER}));
    denied(404, case.open(OTHER, |ctx| ctx.all("job")));
    assert!(case.get(&room.id).strings("members").is_empty());
    let task = case.get(&task.id);
    assert_eq!((task.text("state"), task.int("next")), ("cancelled", 0));
    assert_eq!(task.items("events")[0]["note"], "A participant left this room.");
    assert_eq!(case.count("SELECT count(*) FROM entries WHERE kind='welcome'"), 0);
    assert_eq!(case.count("SELECT count(*) FROM import_chunks"), 0);
    // The person may return. Nothing of theirs is still running.
    case.join(OTHER, "member");
    let read = |id: &str| case.try_get(OTHER, id).unwrap();
    assert_eq!(read(&job.id).text("result"), "Membership ended.");
    assert_eq!(read(&import.id).text("status"), "cancelled");
    assert_eq!((read(&folder.id).int("control"), read(&folder.id).has("paused")), (3, true));
    assert_eq!((read(&source.id).int("webDue"), read(&source.id).text("cadence")), (0, "By hand"));
}

#[test]
fn renaming_and_deleting_a_workspace_need_what_the_person_saw() {
    let case = Case::new();
    denied(409, case.try_act("workspace.rename", OWNER, json!({"name": "New", "previous": "Old"})));
    case.act("workspace.rename", json!({"name": " New ", "previous": "Studio"}));
    let revision = case.open(OWNER, |ctx| Ok((ctx.name.clone(), ctx.revision))).unwrap();
    assert_eq!(revision.0, "New");
    denied(422, case.try_act("workspace.delete", OWNER, json!({"name": "Studio", "revision": revision.1})));
    denied(409, case.try_act("workspace.delete", OWNER, json!({"name": "New", "revision": revision.1 - 1})));
    case.act("workspace.delete", json!({"name": "New", "revision": revision.1}));
    assert_eq!(case.count("SELECT count(*) FROM entries"), 0);
}

#[test]
fn every_template_offers_a_private_first_task_without_a_run() {
    let case = Case::new();
    case.join(OTHER, "member");
    for spec in crew_core::catalog::SPECIALISTS.iter() {
        let mut agent = case.entry(&case.act("catalog.hire", json!({"template": spec.name})));
        assert_eq!(case.act("catalog.hire", json!({"template": spec.name}))["id"], agent.id);
        let stages: &[_] = if spec.apps.is_empty() { &["schedule", "checks"] } else { &["apps", "schedule", "checks"] };
        for stage in stages {
            assert_eq!(agent.text("setup"), *stage);
            let step = edit(&agent, json!({"stage": stage}));
            agent = case.entry(&case.act("agent.setup", step));
        }
        let thread = case.items("thread").into_iter().find(|t| t.text("target") == agent.id).unwrap();
        assert_eq!((thread.text("firstJob"), &*thread.scope), (&*spec.name, "private"));
    }
    assert!(case.items_as(OTHER, "thread").iter().all(|t| !t.has("firstJob")));
    assert!(case.items("job").is_empty());
    // Suggested times are added paused. Nothing runs without a yes.
    assert!(case.items("schedule").iter().all(|s| !s.has("enabled")));
    let thread = case.items("thread").pop().unwrap();
    case.act("thread.dismiss-first-job", rev(&thread));
    assert!(!case.get(&thread.id).has("firstJob"));
    denied(409, case.try_act("thread.dismiss-first-job", OWNER, rev(&thread)));
}

#[test]
fn an_effort_that_is_named_must_be_a_real_one() {
    let case = Case::new();
    let hire = json!({"name": "Writer", "purpose": "Writes", "effort": null});
    denied(422, case.try_act("agent.hire", OWNER, hire));
    let change = json!({"changes": {"effort": null}});
    denied(422, case.try_act("agent.change", OWNER, edit(&case.lead, change)));
    assert_eq!(case.get(&case.lead.id).text("effort"), "Auto");
}

#[test]
fn an_invitation_is_worth_what_its_maker_may_do_when_it_is_accepted() {
    let case = Case::new();
    let config = &case.store.config;
    let accept = |who: &str| case.store.write(|db| workspaces::answer_invite(db, config, who, &case.wid, true));
    case.join(ADMIN, "admin");
    case.act_as(ADMIN, "people.invite", json!({"address": OTHER}));
    case.act("people.role", json!({"address": ADMIN, "role": "member"}));
    // Nor is it offered to them any longer, or listed as open.
    let session = case.store.read(|db| workspaces::session(db, OTHER)).unwrap();
    assert_eq!(session["invitations"], json!([]));
    assert!(case.open(OWNER, workspaces::invitations).unwrap().is_empty());
    assert!(denied(404, accept(OTHER)).contains("may have been withdrawn"));
    // An owner who handed the workspace over is an admin, who may invite members only.
    case.act("people.invite", json!({"address": OTHER, "role": "admin"}));
    case.act("people.role", json!({"address": ADMIN, "role": "owner"}));
    accept(OTHER).unwrap();
    let sql = "SELECT count(*) FROM members WHERE address='member@example.invalid' AND role='member'";
    assert_eq!(case.count(sql), 1);
}
