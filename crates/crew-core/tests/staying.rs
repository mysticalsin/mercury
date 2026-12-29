//! Staying true: lines that disagree or say the same, old lines, "Still true?", a page as it was
//! known on a day, and "Forget about ...".

use crate::jobs_base;

use std::sync::{Arc, RwLock};

use crew_core::brain::{Add, SourceType};
use crew_core::{Config, Store, note_locks_changed};
use jobs_base::{Crew, FIXTURE, OWNER};
use serde_json::{Value, json};
use workspace_core::{NoteEdit, WorkspaceVault};

const YEAR: i64 = 365 * 86_400_000;

fn with_notes() -> (Crew, WorkspaceVault) {
    let mut c = Crew::new();
    let vault = WorkspaceVault::open_or_init(c.dir.path().join("vault"), "Notes").unwrap();
    let notebook = Arc::new(RwLock::new(vault.clone()));
    let config = Config { user: OWNER.into(), notebook: Some(notebook), ..Config::default() };
    *config.models.write().unwrap() = vec!["Local tools".into(), FIXTURE.into()];
    c.store = Store::open(c.store.path(), Arc::new(config)).unwrap();
    c.restart();
    (c, vault)
}

fn write(vault: &WorkspaceVault, title: &str, body: &str) -> String {
    let edit = NoteEdit { title: Some(title.into()), body: Some(body.into()), ..NoteEdit::default() };
    vault.save_note(edit).unwrap().id
}

fn rewrite(vault: &WorkspaceVault, id: &str, body: &str) {
    let edit = NoteEdit { id: Some(id.into()), body: Some(body.into()), ..NoteEdit::default() };
    vault.save_note(edit).unwrap();
}

fn list(c: &Crew) -> Value {
    c.act("records.list", json!({})).unwrap()
}

fn page(c: &Crew, name: &str, on: &str) -> Value {
    let found = list(c);
    let id = found["records"].as_array().unwrap().iter().find(|r| r["name"] == name);
    let id = id.unwrap_or_else(|| panic!("{name} in {found}"))["id"].clone();
    c.act("records.page", json!({"id": id, "on": on})).unwrap()
}

fn texts(list: &Value) -> Vec<&str> {
    let mut texts: Vec<&str> = list.as_array().unwrap().iter().map(|c| c["text"].as_str().unwrap()).collect();
    texts.sort_unstable();
    texts
}

fn len(list: &Value) -> usize {
    list.as_array().unwrap().len()
}

fn count(c: &Crew, sql: &str) -> i64 {
    c.store.read(|db| Ok(db.query_row(sql, [], |r| r.get(0))?)).unwrap()
}

/// The questions that need the owner.
fn cards(c: &Crew) -> Vec<Value> {
    let entries = c.snapshot(&c.wid, OWNER)["entries"].take();
    entries.as_array().unwrap().iter().filter(|e| e["kind"] == "stillTrue").cloned().collect()
}

#[test]
fn money_dates_and_roles_that_differ_between_two_sources_are_shown_without_a_model() {
    let (c, vault) = with_notes();
    write(&vault, "First", "Project Falcon costs 40 euros.\nProject Aurore launches on 3 April 2026.\n\
        Claire Dubois is the CFO of Acme.");
    write(&vault, "Second", "Project Falcon costs 55 euros.\nProject Aurore launches on 5 May 2026.\n\
        Claire Dubois is the CEO of Acme.\nProject Falcon costs 9 dollars a day in Boston.");
    // The same value said another way is no disagreement.
    write(&vault, "Third", "Project Falcon costs 40 euros.");
    let found = list(&c);
    let pairs = found["disagreements"].as_array().unwrap();
    let both: Vec<String> =
        pairs.iter().map(|p| format!("{} / {}", p["a"]["text"].as_str().unwrap(), p["b"]["text"].as_str().unwrap())).collect();
    for word in ["55 euros", "5 May", "CEO"] {
        assert!(both.iter().any(|pair| pair.contains(word)), "{word} in {both:?}");
    }
    assert!(!both.iter().any(|pair| pair.contains("Boston")), "{both:?}");
    let money = pairs.iter().find(|p| p["a"]["text"].as_str().unwrap().contains("euros")).unwrap();
    assert_ne!(money["a"]["source"], money["b"]["source"]);
    assert!(money["a"]["statedOn"].as_i64().unwrap() > 0 && money["b"]["statedOn"].as_i64().unwrap() > 0);
}

#[test]
fn the_line_that_was_not_chosen_is_kept_as_replaced() {
    let (c, vault) = with_notes();
    write(&vault, "First", "Project Falcon costs 40 euros.");
    let second = write(&vault, "Second", "Project Falcon costs 55 euros.");
    let found = list(&c);
    let pair = &found["disagreements"][0];
    let (a, b) = (&pair["a"], &pair["b"]);
    let newer = if a["source"] == second.as_str() { "a" } else { "b" };
    c.act("claims.choose", json!({"a": a["id"], "b": b["id"], "choice": newer})).unwrap();
    assert_eq!(len(&list(&c)["disagreements"]), 0);
    let shown = page(&c, "Falcon", "");
    assert_eq!(texts(&shown["claims"]), ["Project Falcon costs 55 euros."]);
    assert_eq!(texts(&shown["replaced"]), ["Project Falcon costs 40 euros."]);
    assert_eq!(shown["replaced"][0]["replacedBy"], "Project Falcon costs 55 euros.");
    // The note is read again after a change elsewhere in it. The choice holds.
    rewrite(&vault, &second, "A new first line.\nProject Falcon costs 55 euros.");
    assert_eq!(len(&list(&c)["disagreements"]), 0);
    assert_eq!(texts(&page(&c, "Falcon", "")["claims"]), ["Project Falcon costs 55 euros."]);
}

#[test]
fn joining_the_same_line_keeps_both_sources() {
    let (c, vault) = with_notes();
    write(&vault, "First", "Project Falcon costs 40 euros.");
    write(&vault, "Second", "Project Falcon costs 40 euros.");
    let found = list(&c);
    assert_eq!(len(&found["twice"]), 1, "{found}");
    assert_eq!(len(&page(&c, "Falcon", "")["claims"]), 2);
    let pair = &found["twice"][0];
    c.act("claims.join", json!({"a": pair["a"]["id"], "b": pair["b"]["id"], "same": true})).unwrap();
    assert_eq!(len(&list(&c)["twice"]), 0);
    let claims = page(&c, "Falcon", "")["claims"].clone();
    assert_eq!(len(&claims), 1, "{claims}");
    let other = claims[0]["also"][0]["title"].as_str().unwrap();
    let mut titles = [claims[0]["title"].as_str().unwrap(), other];
    titles.sort_unstable();
    assert_eq!(titles, ["First", "Second"]);
}

#[test]
fn old_prices_show_their_age_come_last_and_are_asked_about_three_a_day() {
    let (mut c, vault) = with_notes();
    for (project, price) in [("Falcon", 40), ("Aurore", 50), ("Boreal", 60), ("Cobalt", 70), ("Dorado", 80)] {
        write(&vault, project, &format!("Project {project} costs {price} euros."));
    }
    list(&c);
    assert_eq!(page(&c, "Falcon", "")["claims"][0]["old"], false);
    c.sql("UPDATE claims SET stated_on=stated_on-?1, confirmed_on=confirmed_on-?1", [YEAR]);
    assert_eq!(page(&c, "Falcon", "")["claims"][0]["old"], true);
    c.tick();
    c.tick();
    let asked = cards(&c);
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert_eq!(c.inbox(OWNER)["ids"].as_array().unwrap().len(), 3);
    let first = asked[0]["id"].clone();
    c.act("still.answer", json!({"id": first, "choice": "yes"})).unwrap();
    let kept = asked[0]["title"].as_str().unwrap();
    let project = ["Falcon", "Aurore", "Boreal", "Cobalt", "Dorado"].into_iter().find(|p| kept.contains(p)).unwrap();
    assert_eq!(page(&c, project, "")["claims"][0]["old"], false);
    // No is kept as replaced. The same day brings no fourth question.
    c.act("still.answer", json!({"id": asked[1]["id"], "choice": "no"})).unwrap();
    c.restart();
    c.tick();
    assert_eq!(cards(&c).len(), 1);
    assert_eq!(count(&c, "SELECT count(*) FROM still_cards"), 3);
    assert_eq!(count(&c, "SELECT count(*) FROM claim_verdicts WHERE verdict='replaced'"), 1);
}

#[test]
fn a_question_goes_when_its_source_changes_or_is_removed() {
    let (c, vault) = with_notes();
    let note = write(&vault, "Price", "Project Falcon costs 40 euros.");
    list(&c);
    c.sql("UPDATE claims SET stated_on=stated_on-?1, confirmed_on=confirmed_on-?1", [YEAR]);
    c.tick();
    c.tick();
    assert_eq!(cards(&c).len(), 1);
    vault.delete_note(&note).unwrap();
    assert!(cards(&c).is_empty());
}

#[test]
fn a_page_can_be_set_to_a_day_and_says_what_was_known_then() {
    let (c, vault) = with_notes();
    let note = write(&vault, "Price", "Project Falcon costs 40 euros.");
    list(&c);
    // It was said a year ago.
    c.sql("UPDATE claims SET stated_on=stated_on-?1, confirmed_on=confirmed_on-?1", [YEAR]);
    rewrite(&vault, &note, "Project Falcon costs 55 euros.");
    assert_eq!(texts(&page(&c, "Falcon", "")["claims"]), ["Project Falcon costs 55 euros."]);
    let then = chrono::Utc::now() - chrono::Duration::days(100);
    let known = page(&c, "Falcon", &then.format("%Y-%m-%d").to_string());
    assert_eq!(texts(&known["claims"]), ["Project Falcon costs 40 euros."]);
    assert_eq!(known["on"], then.format("%Y-%m-%d").to_string());
    // The words stay also when the old versions of the note are cleared.
    let edit = NoteEdit { id: Some(note.clone()), body: Some("Project Falcon costs 60 euros.".into()), ..NoteEdit::default() };
    vault.save_note(edit).unwrap();
    let known = page(&c, "Falcon", &then.format("%Y-%m-%d").to_string());
    assert_eq!(texts(&known["claims"]), ["Project Falcon costs 40 euros."]);
    vault.delete_note(&note).unwrap();
    list(&c);
    assert_eq!(count(&c, "SELECT count(*) FROM claim_past"), 0);
}

/// Knowledge a source brought in, as an import or a connected app does.
fn imported(c: &Crew, title: &str, text: &str) -> String {
    let add = Add { scope: "private".into(), area: crew_core::catalog::AREAS[0].into(), title: title.into(), text: text.into(),
        kind: SourceType::Imported, ..Add::default() };
    c.store.edit(&c.wid, OWNER, |ctx| crew_core::brain::add(ctx, add, None)).unwrap().id
}

#[test]
fn locking_a_note_removes_the_older_words_it_held() {
    let (c, vault) = with_notes();
    let note = write(&vault, "Price", "Project Falcon costs 40 euros.");
    list(&c);
    rewrite(&vault, &note, "Nothing to say.");
    list(&c);
    assert_eq!(count(&c, "SELECT count(*) FROM claim_past"), 1);
    assert_eq!(count(&c, "SELECT count(*) FROM claims"), 0);
    vault.lock_note(&note, "a long passphrase").unwrap();
    note_locks_changed(&c.store).unwrap();
    assert_eq!(count(&c, "SELECT count(*) FROM claim_past"), 0);
}

fn places(found: &Value) -> Vec<String> {
    found["places"].as_array().unwrap().iter().map(|p| p["key"].as_str().unwrap().to_string()).collect()
}

fn everything_stored(c: &Crew) -> String {
    c.store
        .read(|db| {
            let mut out = String::new();
            for sql in ["SELECT data FROM entries", "SELECT data FROM revisions", "SELECT text FROM claims",
                "SELECT text FROM claim_past", "SELECT name FROM records", "SELECT data FROM deleted_knowledge"]
            {
                let mut statement = db.prepare(sql)?;
                for row in statement.query_map([], |r| r.get::<_, String>(0))? {
                    out.push_str(&row?);
                    out.push('\n');
                }
            }
            Ok(out)
        })
        .unwrap()
}

#[test]
fn forgetting_lists_every_place_removes_what_is_ticked_and_keeps_it_from_coming_back() {
    let (c, vault) = with_notes();
    let note = write(&vault, "Team", "Claire Dubois is the CFO of Acme.\nThe office opens on 3 April 2026.");
    let secret = write(&vault, "Claire Dubois salary", "Claire Dubois earns 90000 euros.");
    vault.lock_note(&secret, "a long passphrase").unwrap();
    let item = imported(&c, "Weekly", "Claire Dubois signs.\nRent is due.");
    let found = c.act("forget.find", json!({"about": "Claire Dubois"})).unwrap();
    let keys = places(&found);
    assert!(keys.contains(&format!("vault:note:{note}")), "{found}");
    assert!(keys.contains(&format!("entry:{item}")), "{found}");
    assert!(keys.contains(&"records:".to_string()), "{found}");
    // A locked note is only counted, never named or opened.
    assert!(!found.to_string().contains("salary"), "{found}");
    assert!(found["cannot"].to_string().contains("A locked note"), "{found}");
    // Nothing is gone before it is ticked.
    assert!(vault.note(&note).unwrap().body.contains("Claire"));
    let done = c.act("forget.remove", json!({"about": "Claire Dubois", "keys": keys})).unwrap();
    assert_eq!(done["failed"], json!([]));
    assert_eq!(vault.note(&note).unwrap().body.trim(), "The office opens on 3 April 2026.");
    let stored = everything_stored(&c);
    assert!(!stored.contains("Claire"), "{stored}");
    assert!(stored.contains("Rent is due."), "{stored}");
    let marks: String = c.store.read(|db| Ok(db.query_row("SELECT mark FROM forgotten_marks", [], |r| r.get(0))?)).unwrap();
    assert!(!marks.to_lowercase().contains("claire") && !marks.to_lowercase().contains("dubois"), "{marks}");
    // The next copy of the same source says it again, and it does not come back.
    imported(&c, "Again", "Claire Dubois signs.\nRent is paid.");
    let stored = everything_stored(&c);
    assert!(!stored.contains("Claire"), "{stored}");
    assert!(stored.contains("Rent is paid."), "{stored}");
    write(&vault, "Later", "Claire Dubois is the CEO of Globex SAS.");
    assert!(!list(&c).to_string().contains("Claire"));
}

#[test]
fn what_is_not_ticked_stays() {
    let (c, vault) = with_notes();
    let first = write(&vault, "First", "Claire Dubois is the CFO of Acme.");
    let second = write(&vault, "Second", "Claire Dubois signs.");
    let key = format!("vault:note:{first}");
    c.act("forget.remove", json!({"about": "Claire Dubois", "keys": [key]})).unwrap();
    assert!(vault.note(&second).unwrap().body.contains("Claire"));
    assert!(vault.note(&first).map_or(true, |n| !n.body.contains("Claire")));
    let refused = c.act("forget.remove", json!({"about": "Claire Dubois", "keys": ["entry:nothing"]}));
    assert_eq!(refused.unwrap_err().status, 409);
}

#[test]
fn a_large_folder_is_read_outside_the_write_lock_a_step_at_a_time() {
    let (c, vault) = with_notes();
    for n in 0..90 {
        write(&vault, &format!("Note {n}"), &format!("Project Number{n} costs {n} euros."));
    }
    // What the tick itself does reads nothing of the folder.
    c.tick();
    let mut seen = Vec::new();
    for _ in 0..80 {
        seen.push(count(&c, "SELECT count(DISTINCT source) FROM claims"));
        if seen.last() == Some(&90) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        c.tick();
    }
    assert_eq!(seen.last(), Some(&90), "{seen:?}");
    assert_eq!(seen[0], 0, "{seen:?}");
}

fn keys_of(c: &Crew, who: &str, about: &str) -> (Vec<String>, Value) {
    let found = c.act_as(who, "forget.find", json!({"about": about})).unwrap();
    (places(&found), found)
}

#[test]
fn forgetting_leaves_the_lines_of_other_people_and_only_hides_them() {
    use jobs_base::OTHER;
    let (c, _vault) = with_notes();
    c.join();
    let add = |who: &str, scope: &str, title: &str, text: &str| {
        c.act_as(who, "brain.add", json!({"scope": scope, "area": crew_core::catalog::AREAS[0], "title": title, "text": text})).unwrap()
    };
    add(OWNER, "private", "Mine", "Acme Ltd charges 500 euros.");
    add(OWNER, "workspace", "Ours", "Acme Ltd signs on 3 April 2026.");
    add(OTHER, "private", "Theirs", "Acme Ltd owes 70 euros.");
    c.act("records.list", json!({})).unwrap();
    let listed = c.act_as(OTHER, "records.list", json!({})).unwrap().to_string();
    assert!(listed.contains("signs on 3 April"), "{listed}");
    let (keys, _) = keys_of(&c, OTHER, "Acme");
    c.act_as(OTHER, "forget.remove", json!({"about": "Acme", "keys": keys})).unwrap();
    let after = c.act_as(OTHER, "records.list", json!({})).unwrap().to_string();
    assert!(!after.contains("Acme"), "{after}");
    let theirs = page(&c, "Acme Ltd", "").to_string();
    assert!(theirs.contains("charges 500 euros") && theirs.contains("signs on 3 April"), "{theirs}");
    assert_eq!(count(&c, "SELECT count(*) FROM forgotten_marks WHERE owner=''"), 0);
}

#[test]
fn forgetting_a_name_leaves_who_is_in_a_room_and_says_so() {
    use jobs_base::OTHER;
    let (c, _vault) = with_notes();
    c.join();
    let (_, agent) = c.hire("Ada", json!({}));
    let (room, _) = c.room(&[&agent]);
    c.change(&room, json!({"members": [OTHER], "goal": "Plan the week.\nTell member@example.invalid first."}));
    let (keys, found) = keys_of(&c, OWNER, OTHER);
    assert!(found["cannot"].to_string().contains("Change these yourself"), "{found}");
    c.act("forget.remove", json!({"about": OTHER, "keys": keys})).unwrap();
    let room = c.get(&room);
    assert_eq!(room.strings("members"), [OTHER]);
    assert_eq!(room.text("goal"), "Plan the week.");
}

#[test]
fn forgetting_reaches_what_a_person_wrote_around_a_meeting() {
    let (c, vault) = with_notes();
    let meeting = vault
        .create_meeting(workspace_core::CreateMeetingInput {
            title: "Weekly".into(),
            transcript: "We talked about rent and the office for a while.".into(),
            attendees: vec![],
            department: None,
            duration_minutes: None,
            date: None,
            recording: None,
        })
        .unwrap();
    let path = vault.root().join(&meeting.path);
    let raw = std::fs::read_to_string(&path).unwrap();
    let raw = raw.replace("## Summary", "Claire Dubois is leaving.\n\n## Summary");
    let raw = raw.replace("## Transcript", "## Aside\n- Ask Claire Dubois.\n- Book the room.\n\n## Transcript");
    std::fs::write(&path, raw).unwrap();
    let (keys, _) = keys_of(&c, OWNER, "Claire Dubois");
    let done = c.act("forget.remove", json!({"about": "Claire Dubois", "keys": keys})).unwrap();
    assert_eq!(done["failed"], json!([]));
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(!raw.contains("Claire"), "{raw}");
    assert!(raw.contains("Book the room."), "{raw}");
}

#[test]
fn forgetting_reaches_lines_a_source_no_longer_holds() {
    let (c, vault) = with_notes();
    let note = write(&vault, "Price", "Claire Dubois agreed 500 euros with Acme Ltd.");
    list(&c);
    rewrite(&vault, &note, "Acme Ltd called.");
    list(&c);
    assert!(everything_stored(&c).contains("Claire"));
    let (keys, _) = keys_of(&c, OWNER, "Claire Dubois");
    assert!(keys.contains(&"records:".to_string()), "{keys:?}");
    c.act("forget.remove", json!({"about": "Claire Dubois", "keys": keys})).unwrap();
    let stored = everything_stored(&c);
    assert!(!stored.contains("Claire"), "{stored}");
}

#[test]
fn what_was_left_unticked_is_not_changed_later() {
    let (c, vault) = with_notes();
    let first = write(&vault, "First", "Claire Dubois is the CFO of Acme.");
    let second = write(&vault, "Second", "Claire Dubois signs for Globex Ltd.");
    imported(&c, "Weekly", "Claire Dubois signs.\nRent is due.");
    list(&c);
    c.act("forget.remove", json!({"about": "Claire Dubois", "keys": [format!("vault:note:{first}")]})).unwrap();
    // The note that stayed is read again, and its line is still there.
    rewrite(&vault, &second, "Claire Dubois signs for Globex Ltd.\nA new line.");
    assert!(list(&c).to_string().contains("Claire"));
    // The source of the item that stayed is brought in again.
    let paid = "Claire Dubois signs.\nRent is paid.";
    c.sql("UPDATE entries SET data=json_set(data,'$.original',?) WHERE kind='source'", [paid]);
    // Any change by Mercury runs what is run before a change is saved.
    imported(&c, "Other", "Nothing about anybody.");
    let stored = everything_stored(&c);
    // Stored as JSON, where the line break is written out.
    assert!(stored.contains("Claire Dubois signs.\\nRent is paid."), "{stored}");
}

#[test]
fn what_a_person_writes_after_forgetting_is_theirs() {
    let (c, _vault) = with_notes();
    let item = imported(&c, "Weekly", "Acme Ltd signs.\nRent is due.");
    let (keys, _) = keys_of(&c, OWNER, "Acme");
    c.act("forget.remove", json!({"about": "Acme", "keys": keys})).unwrap();
    let kept = c.load(&item);
    assert_eq!(kept.text("text"), "Rent is due.");
    c.act("brain.edit", json!({"id": item, "version": kept.version, "area": kept.text("area"), "title": "Weekly",
        "text": "Rent is due.\nAcme Ltd is back."}))
        .unwrap();
    assert_eq!(c.load(&item).text("text"), "Rent is due.\nAcme Ltd is back.");
    // Approving it changes no words, so none are taken out.
    let version = c.load(&item).version;
    c.act("brain.review", json!({"id": item, "version": version, "decision": "approved"})).unwrap();
    assert_eq!(c.load(&item).text("text"), "Rent is due.\nAcme Ltd is back.");
}

#[test]
fn a_name_over_two_lines_takes_out_those_lines_only() {
    let (c, vault) = with_notes();
    let note = write(&vault, "Long", "The first line.\nWe spoke with Claire\nDubois about rent.\nThe last line.");
    let (keys, _) = keys_of(&c, OWNER, "Claire Dubois");
    c.act("forget.remove", json!({"about": "Claire Dubois", "keys": keys})).unwrap();
    assert_eq!(vault.note(&note).unwrap().body.trim(), "The first line.\nThe last line.");
}

#[test]
fn a_replaced_line_without_a_record_is_listed_and_can_be_put_back() {
    let (c, vault) = with_notes();
    write(&vault, "First", "the monthly rent costs 40 euros.");
    write(&vault, "Second", "the monthly rent costs 55 euros.");
    let found = list(&c);
    let pair = &found["disagreements"][0];
    assert!(pair["a"]["record"].is_null(), "{pair}");
    c.act("claims.choose", json!({"a": pair["a"]["id"], "b": pair["b"]["id"], "choice": "a"})).unwrap();
    let after = list(&c);
    assert_eq!(texts(&after["replaced"]), [pair["b"]["text"].as_str().unwrap()]);
    c.act("claims.restore", json!({"id": after["replaced"][0]["id"]})).unwrap();
    let back = list(&c);
    assert_eq!(len(&back["replaced"]), 0);
    assert_eq!(len(&back["disagreements"]), 1);
}

/// A room of the owner's that the other person, an admin of the workspace, is not in.
fn closed_room(c: &Crew) -> String {
    let (room, _) = c.room(&[&c.lead]);
    c.sql("UPDATE entries SET data=json_set(data,'$.members',json('[]')) WHERE id=?", [&room.id]);
    c.sql("UPDATE members SET role='admin' WHERE address=?", [jobs_base::OTHER]);
    room.id
}

#[test]
fn forgetting_never_looks_into_a_room_the_person_is_not_in() {
    use jobs_base::OTHER;
    let c = Crew::new();
    c.join();
    let room = closed_room(&c);
    let item = c.act("brain.add", json!({"scope": "room", "room": room, "title": "ZSECRET Heron",
        "text": "Heron: 40 people leave in March."})).unwrap();
    c.act("brain.delete", json!({"id": item["id"], "version": item["version"]})).unwrap();
    let (keys, found) = keys_of(&c, OTHER, "40 people leave");
    assert!(keys.is_empty() && !found.to_string().contains("ZSECRET"), "{found}");
    assert!(found["cannot"].to_string().contains("1 room you are not in was not looked into"), "{found}");
    let data = json!({"about": "40 people leave", "keys": [format!("deleted:{}", item["id"].as_str().unwrap())]});
    assert_eq!(c.act_as(OTHER, "forget.remove", data).unwrap_err().status, 409);
    c.act("brain.restore", json!({"id": item["id"]})).unwrap();
}

#[test]
fn forgetting_leaves_what_the_person_wrote_in_a_room_they_have_left() {
    use jobs_base::OTHER;
    let c = Crew::new();
    c.join();
    let (room, _) = c.room(&[&c.lead]);
    let item = c.act_as(OTHER, "brain.add", json!({"scope": "room", "room": room.id, "title": "Rates",
        "text": "Acme Ltd charges 500 euros."})).unwrap();
    c.act_as(OTHER, "records.list", json!({})).unwrap();
    c.sql("UPDATE entries SET data=json_set(data,'$.members',json('[]')) WHERE id=?", [&room.id]);
    let (keys, found) = keys_of(&c, OTHER, "Acme");
    assert!(keys.is_empty(), "{found}");
    assert_eq!(c.load(item["id"].as_str().unwrap()).text("text"), "Acme Ltd charges 500 euros.");
}

#[test]
fn forgetting_a_person_also_takes_the_spellings_that_were_joined_to_them() {
    let (c, vault) = with_notes();
    let note = write(&vault, "Umbrella", "Sophie Laurent is the director of Umbrella Ltd.\nMrs. Laurent wants the invoice split in two.\nThe coffee is good.");
    let found = list(&c);
    let id = |name: &str| found["records"].as_array().unwrap().iter().find(|r| r["name"] == name).unwrap_or_else(|| panic!("{found}"))["id"].clone();
    c.act("records.join", json!({"from": id("Laurent"), "to": id("Sophie Laurent")})).unwrap();
    let places = c.act("forget.find", json!({"about": "Sophie Laurent"})).unwrap();
    assert_eq!(places["also"], json!(["laurent"]), "{places}");
    let keys: Vec<&str> = places["places"].as_array().unwrap().iter().map(|p| p["key"].as_str().unwrap()).collect();
    c.act("forget.remove", json!({"about": "Sophie Laurent", "keys": keys})).unwrap();
    assert_eq!(vault.note(&note).unwrap().body.trim(), "The coffee is good.");
    assert!(!list(&c)["records"].to_string().contains("Laurent"));
    assert_eq!(count(&c, "SELECT COUNT(*) FROM record_joins"), 0);
}

#[test]
fn a_day_before_anything_was_known_keeps_the_name_and_shows_no_lines() {
    let (c, vault) = with_notes();
    write(&vault, "Call", "Claire Martin is the CFO of Acme.");
    let then = page(&c, "Claire Martin", "2020-01-01");
    assert_eq!((then["name"].as_str(), len(&then["claims"])), (Some("Claire Martin"), 0), "{then}");
}
