//! Removing a person, joining again, and invitations that lapse.

use crew_core::{agents, handover, now, workspaces};
use serde_json::{Value, json};

use crate::case::{ADMIN, Case, OTHER, OWNER, denied};

impl Case {
    fn card(&self) -> Value {
        self.act("people.shared", json!({"address": OTHER}))["shared"].clone()
    }
    /// Everything the departing member shares, and two private things.
    fn belongings(&self) -> [String; 6] {
        self.join(OTHER, "admin");
        let agent = self.open(OTHER, |ctx| {
            agents::create(ctx, json!({"name": "Scout", "purpose": "Look around.", "scope": "workspace"}))
        });
        let agent = agent.unwrap();
        self.act("people.role", json!({"address": OTHER, "role": "member"}));
        let (room, thread) = self.room(OTHER, "Launch", &agent, &[OWNER]);
        let page = self.seed(OTHER, "artifact", json!({"name": "Plan", "type": "Pages", "text": "Ours"}), "workspace");
        let data = json!({
            "agent": agent.id, "room": room.id, "prompt": "/today", "name": "Morning", "enabled": true, "notify": true,
            "ask": false, "zone": "UTC", "at": "09:00", "frequency": "Every day", "days": [0], "monthDay": 1,
            "onDate": "", "interval": 1, "endHour": 0, "skipWeekends": false, "away": "Skip", "leadJob": false,
            "thread": thread.id, "next": 99, "reason": "", "last": "", "skipped": 0, "rules": "",
        });
        let schedule = self.open(OTHER, |ctx| ctx.create("schedule", data, "room")).unwrap();
        let note = self.seed(OTHER, "knowledge", json!({"title": "Mine", "text": "Private"}), "private");
        let run = self.job(OTHER, &thread, json!({"status": "queued"}));
        [agent.id, room.id, page.id, schedule.id, note.id, run.id]
    }
}

#[test]
fn removing_a_person_shows_what_they_share_and_hands_it_over() {
    let case = Case::new();
    let [agent, room, page, schedule, note, run] = case.belongings();
    let card = case.card();
    assert_eq!(card["rooms"], json!({"count": 1, "names": ["Launch"]}));
    assert_eq!(card["agents"], json!({"count": 1, "names": ["Scout"]}));
    assert_eq!(card["pages"], json!({"count": 1, "names": ["Plan"]}));
    assert_eq!(card["schedules"], json!({"count": 1, "names": ["Morning"]}));

    case.act("people.remove", json!({"address": OTHER}));
    assert_eq!(case.try_get(OTHER, &room).unwrap_err().status, 404, "access ends at once");
    let kept = case.get(&room);
    assert_eq!((kept.owner.as_str(), kept.strings("members").len(), kept.has("shared")), (OWNER, 0, true));
    assert_eq!(case.get(&agent).owner, OWNER);
    assert_eq!(case.get(&page).owner, OWNER);
    let moved = case.get(&schedule);
    assert_eq!((moved.owner.as_str(), moved.has("enabled")), (OWNER, false));
    assert!(moved.text("reason").contains("left the workspace"), "{}", moved.text("reason"));
    assert_eq!(case.get(&run).text("status"), "cancelled");
    // Nobody else can read what was private.
    assert_eq!(case.try_get(OWNER, &note).unwrap_err().status, 404);
    assert_eq!(case.count("SELECT count(*) FROM action_record WHERE destination='Workspace membership'"), 1);
}

#[test]
fn an_admin_chosen_on_the_card_takes_over_and_a_stranger_cannot() {
    let case = Case::new();
    let [_, room, page, ..] = case.belongings();
    case.join(ADMIN, "admin");
    let takers = case.act("people.shared", json!({"address": OTHER}))["takers"].clone();
    assert_eq!(takers, json!([OWNER, ADMIN]));
    let chosen = json!({"address": OTHER, "takeover": OTHER});
    denied(422, case.try_act("people.remove", OWNER, chosen));
    case.act("people.remove", json!({"address": OTHER, "takeover": ADMIN}));
    assert_eq!(case.try_get(ADMIN, &room).unwrap().owner, ADMIN);
    assert_eq!(case.get(&page).owner, ADMIN);
}

#[test]
fn private_work_comes_back_within_thirty_days_and_is_deleted_after() {
    let case = Case::new();
    let [_, room, _, _, note, _] = case.belongings();
    case.act("people.remove", json!({"address": OTHER}));
    let purge = |at: i64| case.store.write(|db| handover::purge(db, at)).unwrap();
    purge(now() + handover::KEPT - 60_000);
    case.join(OTHER, "member");
    assert_eq!(case.try_get(OTHER, &note).unwrap().text("text"), "Private");
    assert_eq!(case.try_get(OTHER, &room).unwrap_err().status, 404, "shared things stay with who took over");

    case.act("people.remove", json!({"address": OTHER}));
    purge(now() + handover::KEPT + 60_000);
    case.join(OTHER, "member");
    assert_eq!(case.try_get(OTHER, &note).unwrap_err().status, 404);
    assert_eq!(case.count("SELECT count(*) FROM departures"), 0);
}

#[test]
fn an_invitation_is_valid_for_seven_days_and_can_be_renewed() {
    let case = Case::new();
    case.act("people.invite", json!({"address": OTHER}));
    let mine = || case.store.read(|db| workspaces::session(db, OTHER)).unwrap()["invitations"][0].clone();
    let fresh = mine();
    assert_eq!(fresh["expires"].as_i64().unwrap() - fresh["created"].as_i64().unwrap(), 7 * 86_400_000);
    assert_eq!(fresh["expired"], false);
    let age = "UPDATE invitations SET created=created-?";
    case.store.write(|db| Ok(db.execute(age, [workspaces::INVITED_FOR])?)).unwrap();
    assert_eq!(mine()["expired"], true);
    let listed = case.open(OWNER, workspaces::invitations).unwrap();
    assert_eq!(listed[0]["expired"], true);
    let answer = |actor: &str, accept| {
        case.store.write(|db| workspaces::answer_invite(db, &case.store.config, actor, &case.wid, accept))
    };
    assert!(denied(410, answer(OTHER, true)).contains("expired"));
    assert!(denied(404, answer(ADMIN, true)).contains("no invitation here for your address"));
    case.act("people.invite", json!({"address": OTHER}));
    answer(OTHER, true).unwrap();
}

#[test]
fn what_sits_in_a_private_room_is_not_listed_and_what_sits_in_anothers_room_stays_there() {
    let case = Case::new();
    let [agent, ..] = case.belongings();
    let agent = case.get(&agent);
    let (own, _) = case.room(OTHER, "Desk", &agent, &[]);
    let (theirs, _) = case.room(OWNER, "Team", &agent, &[OTHER]);
    let file = |name: &str, room: &str| {
        case.seed(OTHER, "artifact", json!({"name": name, "type": "Files", "room": room}), "room")
    };
    let kept_private = file("Draft", &own.id);
    let stays = file("Minutes", &theirs.id);
    let card = case.card();
    assert_eq!(card["files"], json!({"count": 0, "names": []}), "{card}");
    assert_eq!(card["theirs"], json!({"count": 1, "names": ["Minutes"]}), "{card}");

    case.join(ADMIN, "admin");
    case.act("people.remove", json!({"address": OTHER, "takeover": ADMIN}));
    assert_eq!(case.get(&stays.id).owner, OWNER, "with the room's owner, not the person chosen");
    assert_eq!(case.count(&format!("SELECT count(*) FROM entries WHERE id='{}' AND owner='{OTHER}'", kept_private.id)), 1);
}

#[test]
fn handing_over_keeps_the_history_from_the_time_a_thing_was_shared() {
    let case = Case::new();
    case.join(OTHER, "member");
    let write = |id: &str, text: &str, scope: &str| {
        case.open(OTHER, |ctx| {
            let mut page = ctx.find(id)?;
            page.scope = scope.into();
            page.set("text", text);
            ctx.save_with_history(&mut page)
        })
        .unwrap()
    };
    let always = case.seed(OTHER, "artifact", json!({"name": "A", "type": "Pages", "text": "one"}), "workspace");
    write(&always.id, "two", "workspace");
    let later = case.seed(OTHER, "artifact", json!({"name": "B", "type": "Pages", "text": "secret"}), "private");
    write(&later.id, "still secret", "private");
    write(&later.id, "published", "workspace");
    write(&later.id, "edited", "workspace");

    case.act("people.remove", json!({"address": OTHER}));
    let history = |id: &str| {
        let sql = "SELECT coalesce(group_concat(json_extract(data,'$.text')),'') FROM \
                   (SELECT data FROM revisions WHERE entry=? ORDER BY version)";
        case.store.read(|db| Ok(db.query_row(sql, [id], |r| r.get::<_, String>(0))?)).unwrap()
    };
    assert_eq!(history(&always.id), "one");
    assert_eq!(history(&later.id), "published");
}

#[test]
fn an_invitation_sent_within_thirty_days_keeps_the_private_work_until_it_is_answered() {
    let case = Case::new();
    let [_, _, _, _, note, _] = case.belongings();
    case.act("people.remove", json!({"address": OTHER}));
    // Removed 31 days ago and invited again 3 days ago.
    let day = 86_400_000_i64;
    case.act("people.invite", json!({"address": OTHER}));
    case.store
        .write(|db| {
            db.execute("UPDATE departures SET at=?", [now() - 31 * day])?;
            db.execute("UPDATE invitations SET created=?", [now() - 3 * day])?;
            handover::purge(db, now())
        })
        .unwrap();
    case.store.write(|db| workspaces::answer_invite(db, &case.store.config, OTHER, &case.wid, true)).unwrap();
    assert_eq!(case.try_get(OTHER, &note).unwrap().text("text"), "Private");

    // An invitation sent after the thirty days brings nothing back.
    case.act("people.remove", json!({"address": OTHER}));
    case.store.write(|db| Ok(db.execute("UPDATE departures SET at=?", [now() - 31 * day])?)).unwrap();
    case.join(OTHER, "member");
    assert_eq!(case.try_get(OTHER, &note).unwrap_err().status, 404);
}

#[test]
fn what_a_removed_person_invited_others_to_closes_with_them() {
    let case = Case::new();
    case.join(ADMIN, "admin");
    case.act_as(ADMIN, "people.invite", json!({"address": OTHER}));
    case.act("people.remove", json!({"address": ADMIN}));
    let answer = case.store.write(|db| workspaces::answer_invite(db, &case.store.config, OTHER, &case.wid, true));
    assert!(denied(404, answer).contains("may have been withdrawn"));
}
