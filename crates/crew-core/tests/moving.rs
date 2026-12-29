//! A workspace that moves from a Mac to a company's server, between two databases of this test.

use std::sync::{Arc, RwLock};

use crew_core::keep::moving;
use crew_core::{Config, Ctx, Store};
use serde_json::{Value, json};
use workspace_core::{NoteEdit, WorkspaceVault};

use crate::jobs_base::{Crew, OTHER, OWNER};

const THERE: &str = "robin@example.invalid";

fn desk() -> Crew {
    Crew::with(Config { user: OWNER.into(), ..Config::default() })
}

fn server() -> (tempfile::TempDir, Arc<Store>) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("server.sqlite"), Arc::new(Config::default())).unwrap();
    store.write(|db| Ok(db.execute("INSERT INTO accounts(address,name) VALUES(?,'Robin')", [THERE])?)).unwrap();
    (dir, store)
}

fn everything(store: &Store, wid: &str, who: &str) -> Vec<(String, String, String, String)> {
    let all = store.view(wid, who, |ctx: &Ctx| ctx.everything()).unwrap();
    let mut all: Vec<_> = all.into_iter().map(|e| (e.id.clone(), e.kind.clone(), e.scope.clone(), e.owner)).collect();
    all.sort();
    all
}

#[test]
fn a_workspace_arrives_whole_once_with_private_things_private_and_schedules_paused() {
    let crew = desk();
    let note = crew.note("A private rule of my agent", &crew.lead.id);
    let file = crew.file("offer.txt", "Forty thousand");
    let schedule = crew.schedule("Every day");
    let job = crew.send("Still waiting");
    crew.create("toolServer", json!({"name": "Office tools", "key": "keychain:abc"}));
    let folder = crew.create("folder", json!({"name": "Contracts"}));

    let plan = moving::plan(&crew.store, &crew.wid).unwrap();
    let stays = plan.stays.join("\n");
    for named in ["Folders of this Mac", "Outside tool servers", "Sign-ins of connected apps", "Model plans", "notes folder"] {
        assert!(stays.contains(named), "{named} in {stays}");
    }
    let packed = moving::pack(&crew.store, &crew.wid).unwrap();

    let (_dir, there) = server();
    // The first answer got lost, so it is sent again.
    let first = moving::take_in(&there, THERE, &packed.data).unwrap();
    let again = moving::take_in(&there, THERE, &packed.data).unwrap();
    assert_eq!((first, again), (packed.counts, packed.counts));
    let arrived = everything(&there, &crew.wid, THERE);
    assert_eq!(arrived.len(), packed.counts.records, "no doubles");
    let ids: Vec<&str> = arrived.iter().map(|item| item.0.as_str()).collect();
    for item in [&note, &file, &schedule, &job] {
        assert!(ids.contains(&item.id.as_str()), "{}", item.kind);
    }
    assert!(!ids.contains(&folder.id.as_str()));
    assert!(!arrived.iter().any(|item| item.1 == "toolServer"));
    let before = everything(&crew.store, &crew.wid, OWNER);
    for (id, _, scope, owner) in &arrived {
        assert_eq!(owner, THERE);
        assert_eq!(Some(scope), before.iter().find(|item| &item.0 == id).map(|item| &item.2), "private stays private");
    }
    there.view(&crew.wid, THERE, |ctx: &Ctx| {
        assert_eq!(ctx.find(&schedule.id)?.get("enabled"), false);
        assert_eq!(ctx.find(&job.id)?.text("status"), "cancelled");
        Ok(())
    })
    .unwrap();
}

#[test]
fn somebody_elses_workspace_is_not_written_into() {
    let crew = desk();
    let packed = moving::pack(&crew.store, &crew.wid).unwrap();
    let (_dir, there) = server();
    moving::take_in(&there, THERE, &packed.data).unwrap();
    there.write(|db| Ok(db.execute("INSERT INTO accounts(address,name) VALUES(?,'Sam')", [OTHER])?)).unwrap();
    assert_eq!(moving::take_in(&there, OTHER, &packed.data).unwrap_err().status, 409);
    assert_eq!(moving::take_in(&there, THERE, b"cut off").unwrap_err().status, 422);
}

#[test]
fn a_workspace_with_other_people_is_not_moved_by_one_of_them() {
    let crew = desk();
    crew.join();
    assert_eq!(moving::pack(&crew.store, &crew.wid).err().unwrap().status, 409);
}

#[test]
fn the_old_workspace_is_read_only_until_the_person_takes_that_back() {
    let crew = desk();
    let note = crew.note("Before", &crew.lead.id);
    let daily = json!({"zone": "UTC", "at": "07:00", "frequency": "Daily"});
    let schedule = crew.change(&crew.schedule("Every day"), daily);
    let was = moving::pack(&crew.store, &crew.wid).unwrap().was;
    moving::mark(&crew.store, &crew.wid, "https://company.invalid", &was).unwrap();
    let refused = crew.try_send("Anything", json!({})).unwrap_err();
    assert!(refused.message.contains("moved"), "{}", refused.message);
    assert_eq!(refused.status, 409);
    let change = |ctx: &Ctx| ctx.create("todo", json!({}), "private");
    assert_eq!(crew.store.edit(&crew.wid, OWNER, change).unwrap_err().status, 409);
    assert_eq!(crew.get(&schedule).get("enabled"), false);
    assert_eq!(crew.get(&note).text("text"), "Before", "still readable");
    assert_eq!(moving::away(&crew.store).unwrap().len(), 1);

    moving::back(&crew.store, &crew.wid).unwrap();
    assert_eq!(crew.get(&schedule).get("enabled"), true);
    crew.store.edit(&crew.wid, OWNER, change).unwrap();
    assert!(moving::away(&crew.store).unwrap().is_empty());
}

fn texts(store: &Store, wid: &str) -> Vec<String> {
    let all = store.view(wid, THERE, |ctx: &Ctx| ctx.all("knowledge")).unwrap();
    let mut texts: Vec<String> = all.iter().map(|item| item.text("text").to_string()).collect();
    texts.sort();
    texts
}

#[test]
fn moving_again_after_a_change_here_brings_the_server_up_to_date() {
    let crew = desk();
    let changed = crew.note("Old words", &crew.lead.id);
    let (helper, _) = crew.hire("Ada", json!({}));
    let deleted = crew.note("To be deleted", &crew.lead.id);
    let (_dir, there) = server();
    moving::take_in(&there, THERE, &moving::pack(&crew.store, &crew.wid).unwrap().data).unwrap();

    crew.change(&changed, json!({"text": "New words"}));
    // Two agents changed: each one marks the organization chart of the workspace.
    crew.change(&helper, json!({"role": "Research"}));
    crew.change(&crew.lead, json!({"role": "Lead"}));
    crew.store.edit(&crew.wid, OWNER, |ctx: &Ctx| ctx.delete(&ctx.find(&deleted.id)?)).unwrap();
    let packed = moving::pack(&crew.store, &crew.wid).unwrap();
    assert_eq!(moving::take_in(&there, THERE, &packed.data).unwrap(), packed.counts);
    assert_eq!(everything(&there, &crew.wid, THERE).len(), packed.counts.records);
    assert_eq!(texts(&there, &crew.wid), ["New words"]);
}

#[test]
fn what_was_changed_on_the_server_is_not_written_over() {
    let crew = desk();
    let note = crew.note("Old words", &crew.lead.id);
    let (_dir, there) = server();
    let first = moving::pack(&crew.store, &crew.wid).unwrap();
    moving::take_in(&there, THERE, &first.data).unwrap();
    there
        .edit(&crew.wid, THERE, |ctx: &Ctx| {
            let mut item = ctx.find(&note.id)?;
            item.set("text", "Written there");
            ctx.save(&mut item)
        })
        .unwrap();
    // The same send again changes nothing and is still answered.
    assert_eq!(moving::take_in(&there, THERE, &first.data).unwrap(), first.counts);
    crew.change(&note, json!({"text": "Written here"}));
    let refused = moving::take_in(&there, THERE, &moving::pack(&crew.store, &crew.wid).unwrap().data).unwrap_err();
    assert_eq!(refused.status, 409);
    assert_eq!(texts(&there, &crew.wid), ["Written there"]);
}

#[test]
fn what_was_written_while_it_was_copied_keeps_the_workspace_here_open() {
    let crew = desk();
    let note = crew.note("Before", &crew.lead.id);
    let packed = moving::pack(&crew.store, &crew.wid).unwrap();
    crew.change(&note, json!({"text": "Written during the copy"}));
    let refused = moving::mark(&crew.store, &crew.wid, "https://company.invalid", &packed.was).unwrap_err();
    assert_eq!(refused.status, 409);
    assert!(moving::away(&crew.store).unwrap().is_empty());
}

#[test]
fn a_moved_workspace_can_still_be_read() {
    let crew = desk();
    let was = moving::pack(&crew.store, &crew.wid).unwrap().was;
    moving::mark(&crew.store, &crew.wid, "https://company.invalid", &was).unwrap();
    let ask = |op: &str, data: serde_json::Value| {
        crew.store.edit(&crew.wid, OWNER, |ctx: &Ctx| crew_core::module::execute(ctx, op, data))
    };
    ask("today.read", json!({"zone": "UTC"})).unwrap();
    ask("today.week", json!({"zone": "UTC"})).unwrap();
    ask("dock.read", json!({"replies": [{"id": "0", "version": 1}]})).map_err(|why| assert_ne!(why.status, 409)).ok();
    ask("settings", json!({"group": "personal", "values": {"look": "Dusk"}})).unwrap();
    let refused = ask("settings", json!({"group": "workspace", "values": {"website": ""}})).unwrap_err();
    assert_eq!(refused.status, 409);
}

/// Every text of an archive, unpacked.
fn unpacked(data: &[u8]) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
    let mut all = String::new();
    for at in 0..zip.len() {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut zip.by_index(at).unwrap(), &mut bytes).unwrap();
        all += &String::from_utf8_lossy(&bytes);
    }
    all
}

fn held(store: &Store, wid: &str) -> String {
    let all = store.view(wid, THERE, |ctx: &Ctx| ctx.everything()).unwrap();
    all.iter().map(|entry| Value::Object(entry.data.clone()).to_string()).collect()
}

#[test]
fn the_saved_conversation_of_a_run_stays_on_this_mac() {
    let crew = desk();
    let conversation = |marker: &str| json!({"system": "", "transcript": {"messages": [{"role": "user", "text": marker}]}});
    for (status, marker) in [("waiting", "NOTEBODY-WAITING"), ("completed", "NOTEBODY-DONE")] {
        let job = crew.create("job", json!({"status": status, "run": conversation(marker), "claim": "CLAIM-TOKEN"}));
        // An earlier version of the run holds it as well.
        crew.store.edit(&crew.wid, OWNER, |ctx: &Ctx| ctx.save_with_history(&mut ctx.find(&job.id)?)).unwrap();
    }
    let packed = moving::pack(&crew.store, &crew.wid).unwrap();
    let sent = unpacked(&packed.data);
    assert!(!sent.contains("NOTEBODY") && !sent.contains("CLAIM-TOKEN"), "{sent}");
    let (_dir, there) = server();
    moving::take_in(&there, THERE, &packed.data).unwrap();
    assert!(!held(&there, &crew.wid).contains("NOTEBODY"));
}

#[test]
fn what_an_agent_wrote_from_a_note_that_is_locked_now_stays_and_is_named() {
    let folder = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(folder.path().join("notes"), "Mine").unwrap();
    let edit = NoteEdit { title: Some("Falcon Layoff Plan".into()), body: Some("SECRETBODY".into()), ..NoteEdit::default() };
    let note = vault.save_note(edit).unwrap().id;
    let notebook = Arc::new(RwLock::new(vault.clone()));
    let crew = Crew::with(Config { user: OWNER.into(), notebook: Some(notebook), ..Config::default() });
    let read = crew.create("job", json!({"status": "completed", "notes": [note]}));
    let page = |name: &str, text: &str, job: &str| {
        crew.create("artifact", json!({"name": name, "text": text, "type": "Pages", "size": text.len(), "room": "",
            "agent": "", "uploaded": false, "maker": "", "job": job}))
    };
    let headcount = page("Headcount", "SECRETBODY-PAGE forty people", &read.id);
    // A record the person made of that page holds its words too.
    let copied = crew.create("source", json!({"title": "From the page", "type": "File", "original": "SECRETBODY-COPIED",
        "enabled": true, "agent": "", "room": "", "folder": "", "job": "", "artifact": headcount.id}));
    crew.create("knowledge", json!({"source": copied.id, "area": "Business", "slot": "", "title": "From the page",
        "text": "SECRETBODY-COPIED", "description": "", "room": "", "agent": "", "inferred": false, "state": "approved"}));
    let source = crew.create("source", json!({"title": "Headcount record", "type": "Memory", "original": "SECRETBODY-SOURCE",
        "enabled": true, "agent": "", "room": "", "folder": "", "job": read.id}));
    crew.create("knowledge", json!({"source": source.id, "area": "Business", "slot": "", "title": "Headcount record",
        "text": "SECRETBODY-RECORD", "description": "", "room": "", "agent": "", "inferred": true, "state": "pending"}));
    // A run that is gone cannot be checked. Its page is not held back for that.
    page("Old page", "ORDINARY words", "no-such-run");

    let open = unpacked(&moving::pack(&crew.store, &crew.wid).unwrap().data);
    assert!(open.contains("SECRETBODY-PAGE") && open.contains("SECRETBODY-RECORD"), "open notes hold nothing back");

    vault.lock_note(&note, "a long passphrase").unwrap();
    let plan = moving::plan(&crew.store, &crew.wid).unwrap();
    let stays = plan.stays.join("\n");
    assert!(stays.contains("locked") && stays.contains("Headcount") && stays.contains("Headcount record"), "{stays}");
    assert!(!stays.contains("Falcon"), "{stays}");
    let packed = moving::pack(&crew.store, &crew.wid).unwrap();
    let sent = unpacked(&packed.data);
    assert!(!sent.contains("SECRETBODY") && sent.contains("ORDINARY"), "{sent}");
    let (_dir, there) = server();
    assert_eq!(moving::take_in(&there, THERE, &packed.data).unwrap(), packed.counts);
}
