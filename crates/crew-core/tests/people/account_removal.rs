//! Account retirement must never turn a private object into inherited work.

use crew_core::account_removal::{self, Confirmation, DELETED};
use crew_core::{Entry, Result, agents, exports, workspaces};
use serde_json::{Value, json};

use crate::case::{ADMIN, Case, OTHER, OWNER, denied};

impl Case {
    fn preview(&self, actor: &str) -> Value {
        self.store.read(|db| account_removal::preview(db, actor)).unwrap()
    }
    fn retire_with(&self, actor: &str, address: &str, review: Value) -> Result<Value> {
        let request: Confirmation = serde_json::from_value(json!({"email": address, "review": review})).unwrap();
        self.store.write(|db| account_removal::remove(db, &self.store.config, actor, &request))
    }
    fn retire(&self, actor: &str) {
        let review = self.preview(actor);
        assert_eq!(self.retire_with(actor, actor, review).unwrap(), json!({"deleted": true}));
    }
    fn page(&self, actor: &str, name: &str, text: &str, scope: &str) -> Entry {
        self.seed(actor, "artifact", json!({"name": name, "type": "Pages", "text": text}), scope)
    }
    /// A schedule as another feature would have saved it.
    fn schedule(&self, actor: &str, agent: &Entry, room: &str, name: &str, scope: &str) -> Entry {
        let thread = self.open(actor, |ctx| {
            let target = if room.is_empty() { agent.clone() } else { ctx.find(room)? };
            agents::main(ctx, &target)
        });
        let data = json!({
            "agent": agent.id, "room": room, "prompt": "/today", "name": name, "enabled": true, "notify": true,
            "ask": false, "zone": "UTC", "at": "09:00", "frequency": "Every day", "days": [0], "monthDay": 1,
            "onDate": "", "interval": 1, "endHour": 0, "skipWeekends": false, "away": "Skip", "leadJob": false,
            "thread": thread.unwrap().id, "next": 99, "reason": "", "last": "private-run", "skipped": 2,
            "rules": "Private rules",
        });
        self.seed(actor, "schedule", data, scope)
    }
    fn missing(&self, sql: &str) {
        let found = self.store.read(|db| Ok(db.prepare(sql)?.exists([])?)).unwrap();
        assert!(!found, "{sql}");
    }
}

#[test]
fn wrong_address_stale_preview_and_ownership_block_without_side_effects() {
    let case = Case::new();
    let first = case.preview(OWNER);
    denied(422, case.retire_with(OWNER, OTHER, first.clone()));
    case.join(OTHER, "member");
    denied(409, case.retire_with(OWNER, OWNER, first));
    let blocked = case.preview(OWNER);
    assert_eq!((&blocked["blocked"], &blocked["spaces"][0]["action"]), (&json!(true), &json!("blocked")));
    denied(409, case.retire_with(OWNER, OWNER, blocked.clone()));
    assert_eq!(blocked, case.preview(OWNER));
    case.act("people.role", json!({"address": OTHER, "role": "owner"}));
    denied(409, case.retire_with(OWNER, OWNER, case.preview(OTHER)));
    case.retire(OWNER);
    let role = case.store.read(|db| workspaces::session(db, OTHER)).unwrap()["workspaces"][0]["role"].clone();
    assert_eq!(role, "owner");
}

#[test]
fn solo_cascades_and_an_old_process_stays_closed_after_address_reuse() {
    let case = Case::new();
    let old = case.preview(OWNER);
    let instance = old["instance"].as_str().unwrap();
    let session = case.store.write(|db| crew_core::local_sessions::start(db, OWNER, 4100)).unwrap();
    case.store.bind(OWNER, instance, session.id);
    case.seed(OWNER, "knowledge", json!({"text": "Personal note"}), "private");
    case.act("people.invite", json!({"address": OTHER}));
    case.store.write(|db| exports::request(db, OWNER, "")).unwrap();
    denied(409, case.retire_with(OWNER, OWNER, old.clone()));
    case.retire(OWNER);
    let gone = case.open(OWNER, |ctx| ctx.all("job")).unwrap_err();
    assert_eq!((gone.status, gone.ended), (410, Some("deleted")));
    // A new process with the same address does not reopen the old one.
    let again = crew_core::Store::open(case.path(), case.store.config.clone()).unwrap();
    for table in ["workspaces", "members", "personal_exports", "entries", "organization", "invitations"] {
        let empty = again.read(|db| Ok(!db.prepare(&format!("SELECT 1 FROM {table}"))?.exists([])?)).unwrap();
        assert!(empty, "{table}");
    }
    again.write(|db| workspaces::introduce(db, OWNER)).unwrap();
    let fresh = again.read(|db| account_removal::preview(db, OWNER)).unwrap();
    assert_ne!(fresh["instance"], instance);
    assert_eq!(fresh["spaces"], json!([]));
    assert_eq!(case.store.read(|_| Ok(())).unwrap_err().ended, Some("deleted"));
}

#[test]
fn departed_private_history_and_profile_are_removed_but_shared_work_stays() {
    let case = Case::new();
    case.join(OTHER, "admin");
    let profile = json!({"group": "personal", "values": {"name": "Old profile", "title": "Former role"}});
    case.act_as(OTHER, "settings", profile);
    case.act_as(OTHER, "people.invite", json!({"address": ADMIN}));
    let private = case.page(OTHER, "Notes", "Personal page", "private");
    let mut shared = case.page(OTHER, "Guide", "Earlier private draft", "private");
    case.open(OTHER, |ctx| {
        shared.set("text", "Approved copy").set("lastEdit", "x").set("job", "private-job");
        shared.scope = "workspace".into();
        ctx.save_with_history(&mut shared)
    })
    .unwrap();
    case.act("group.save", json!({"name": "Editors", "people": [OWNER, OTHER]}));
    case.act("people.report", json!({"address": OWNER, "manager": OTHER}));
    case.open(OTHER, |ctx| {
        ctx.db.execute("UPDATE organization SET month=month-1", [])?;
        ctx.db.execute("INSERT INTO binaries VALUES(?,?)", (&private.id, b"temporary"))?;
        ctx.db.execute("INSERT INTO submissions VALUES(?,?,?,?)", (&ctx.wid, OTHER, "test-id", &private.id))?;
        Ok(())
    })
    .unwrap();
    case.act("people.remove", json!({"address": OTHER}));
    case.act("people.invite", json!({"address": OTHER}));
    // Only the new invitation is left. The one they had sent went when they were removed.
    let review = case.preview(OTHER);
    assert_eq!((&review["spaces"], &review["invitations"]), (&json!([]), &json!(1)));
    assert!(review["counts"]["private"].as_i64() > Some(0));
    case.retire(OTHER);
    case.missing(&format!("SELECT 1 FROM entries WHERE id='{}'", private.id));
    case.missing("SELECT 1 FROM binaries");
    case.missing("SELECT 1 FROM submissions");
    case.missing("SELECT 1 FROM invitations");
    case.missing(&format!("SELECT 1 FROM revisions WHERE entry='{}'", shared.id));
    for term in [OTHER, "Old profile", "Former role"] {
        case.missing(&format!("SELECT 1 FROM organization WHERE instr(chart,'{term}')"));
    }
    case.missing("PRAGMA foreign_key_check");
    let kept = case.get(&shared.id);
    // Removal already handed the shared page to the owner, without its links to private work.
    assert_eq!((kept.text("text"), &*kept.owner, kept.text("job")), ("Approved copy", OWNER, ""));
    assert!(!kept.data.contains_key("lastEdit"));
    assert_eq!(case.items("group")[0].strings("people"), [OWNER]);
    denied(422, case.try_act("people.invite", OWNER, json!({"address": DELETED})));
    // The same address starts over with no claim on the old work.
    case.store.write(|db| workspaces::introduce(db, OTHER)).unwrap();
    case.join(OTHER, "member");
    denied(403, case.open(OTHER, |ctx| ctx.own(&shared.id, "artifact")));
    assert_eq!(case.items_as(OTHER, "artifact").len(), 1);
    assert!(case.items_as(OTHER, "knowledge").is_empty());
}

#[test]
fn room_keeps_only_existing_audience_and_pauses_shared_work() {
    let case = Case::new();
    case.join(OTHER, "admin");
    case.join(ADMIN, "member");
    let data = json!({"name": "Editor", "purpose": "Proofread", "scope": "workspace"});
    let agent = case.entry(&case.act_as(OTHER, "agent.hire", data));
    let (shared, thread) = case.room(OTHER, "Newsroom", &agent, &[ADMIN]);
    let (private, closed) = case.room(OTHER, "Studio", &agent, &[]);
    let job = case.job(OTHER, &thread, json!({"room": shared.id}));
    let scheduled = case.schedule(OTHER, &agent, &shared.id, "Each day", "room");
    case.retire(OTHER);
    let read = |id: &str| case.try_get(ADMIN, id).unwrap();
    assert_eq!(read(&shared.id).owner, ADMIN);
    assert!(read(&shared.id).strings("members").is_empty());
    assert_eq!((read(&job.id).text("status"), &*read(&job.id).owner), ("cancelled", DELETED));
    let moved = read(&scheduled.id);
    assert_eq!((moved.has("enabled"), &*moved.owner), (false, ADMIN));
    assert_eq!(moved.text("reason"), "The creator deleted their account. Check the schedule before resuming.");
    assert_eq!(case.get(&agent.id).owner, DELETED);
    for hidden in [&shared, &thread, &job, &private, &scheduled] {
        denied(404, case.try_get(OWNER, &hidden.id));
    }
    for gone in [&closed, &private] {
        case.missing(&format!("SELECT 1 FROM entries WHERE id='{}'", gone.id));
    }
}

#[test]
fn workspace_schedule_inherits_summary_only_and_a_failure_changes_nothing() {
    let case = Case::new();
    case.join(OTHER, "member");
    let data = json!({"name": "Private specialist", "purpose": "Private"});
    let agent = case.entry(&case.act_as(OTHER, "agent.hire", data));
    let schedule = case.schedule(OTHER, &agent, "", "Daily check", "workspace");
    case.schedule(OTHER, &agent, "", "Private schedule", "private");
    case.store.write(|db| workspaces::create_workspace(db, &case.store.config, OTHER, "Private solo")).unwrap();
    // The last step fails.
    let sql = |sql: &str| case.store.write(|db| Ok(db.execute_batch(sql)?)).unwrap();
    sql("CREATE TRIGGER interrupt BEFORE DELETE ON accounts BEGIN SELECT RAISE(ABORT,'Interrupt'); END");
    let before = case.preview(OTHER);
    assert!(case.retire_with(OTHER, OTHER, before.clone()).is_err());
    assert_eq!(case.preview(OTHER), before);
    assert_eq!(case.try_get(OTHER, &schedule.id).unwrap().text("agent"), agent.id);
    sql("DROP TRIGGER interrupt");
    case.retire(OTHER);
    let [inherited] = &case.items("schedule")[..] else { panic!("one shared schedule") };
    assert_eq!(inherited.id, schedule.id);
    assert!(!inherited.has("enabled") && inherited.has("ask"));
    assert_eq!((inherited.text("prompt"), &*inherited.owner), ("/today", OWNER));
    assert_eq!((inherited.text("thread"), inherited.text("agent")), (&*case.main.id, &*case.lead.id));
    let saved = serde_json::to_string(&inherited.data).unwrap();
    for hidden in [&agent.id, schedule.text("thread"), "Private rules", "private-run"] {
        assert!(!saved.contains(hidden), "{hidden}");
    }
    case.missing("SELECT 1 FROM workspaces WHERE name='Private solo'");
    case.missing("PRAGMA foreign_key_check");
}

#[test]
fn room_task_attribution_is_retired_and_reminders_cancelled() {
    let case = Case::new();
    case.join(OTHER, "member");
    let leader = case.hire("Specialist", json!({"scope": "workspace"}));
    let (room, _) = case.room(OWNER, "Studio", &leader, &[OTHER]);
    let event = |event: &str, by: &str, note: &str| {
        json!({"event": event, "by": by, "at": 1, "note": note, "assignee": OTHER, "count": 0})
    };
    let task = json!({
        "room": room.id, "assignee": OTHER, "title": "Check a figure", "cadence": "Daily", "state": "open",
        "events": [event("Assigned", OWNER, ""), event("Progress", OTHER, "Checking.")], "nudges": 0, "next": 9,
    });
    let task = case.seed(OWNER, "roomTask", task, "room");
    case.retire(OTHER);
    let record = case.get(&task.id);
    assert_eq!((record.text("state"), record.int("next")), ("cancelled", 0));
    assert!(!serde_json::to_string(&record.view()).unwrap().contains(OTHER));
    assert_eq!(record.items("events")[1]["note"], "Checking.");
}

#[test]
fn a_deleted_address_leaves_the_room_proposals_of_others() {
    let case = Case::new();
    case.join(OTHER, "member");
    case.join(ADMIN, "admin");
    let data = json!({"name": "Editor", "purpose": "Proofread", "scope": "workspace"});
    let agent = case.entry(&case.act_as(ADMIN, "agent.hire", data));
    let (_, thread) = case.room(ADMIN, "Studio", &agent, &[OTHER]);
    let asked = format!("Studio | exclude {OTHER} | goal Write to {OTHER}");
    let text = format!("Goal · None → Write to {OTHER}\nRemove person · {OTHER}");
    let proposal = json!({"tool": "change-room", "name": "Studio", "text": text});
    let job = case.job(ADMIN, &thread, json!({"proposal": proposal, "roomArgument": asked}));

    case.retire(OTHER);
    let job = case.open(ADMIN, |ctx| ctx.find(&job.id)).unwrap();
    // The goal is what a person wrote and stays.
    let expected = format!("Goal · None → Write to {OTHER}\nRemove person · {DELETED}");
    assert_eq!(job.get("proposal")["text"], expected.as_str());
    assert_eq!(job.text("roomArgument"), format!("Studio | exclude {DELETED} | goal Write to {OTHER}"));
}
