use std::path::Path;

use crew_core::{Entry, storage, workspaces};
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER};

impl Case {
    fn measured(&self, database: &Path) -> Value {
        let report = self.open(OWNER, |ctx| storage::measure(ctx, database)).unwrap();
        let sum: i64 = report["sizes"].as_object().unwrap().values().map(|v| v.as_i64().unwrap()).sum();
        assert_eq!(report["total"], sum);
        report
    }
    fn uploaded(&self, actor: &str, name: &str, content: &[u8], scope: &str, room: &str) -> Entry {
        let data = json!({"name": name, "uploaded": true, "room": room, "text": "", "type": "Documents"});
        self.open(actor, |ctx| {
            let file = ctx.create("artifact", data, scope)?;
            ctx.db.execute("INSERT INTO binaries VALUES(?,?)", (&file.id, content))?;
            Ok(file)
        })
        .unwrap()
    }
}

#[test]
fn size_counts_blobs_and_revisions_without_leaking_other_owners() {
    let case = Case::new();
    case.join(OTHER, "member");
    let measure = || case.measured(&case.path());
    let before = measure();
    assert_eq!(before["sizes"]["uploads"], 0);
    for scope in ["workspace", "private"] {
        case.uploaded(OTHER, "Trial.txt", b"abc", scope, "");
    }
    case.store.write(|db| workspaces::create_workspace(db, &case.store.config, OTHER, "Separate")).unwrap();
    assert_eq!(before["total"], measure()["total"]);
    let mut item = case.uploaded(OWNER, "Draft.txt", b"first", "private", "");
    case.open(OWNER, |ctx| {
        item.set("name", "Change.txt");
        ctx.save_with_history(&mut item)
    })
    .unwrap();
    let result = measure();
    assert!(result["sizes"]["library"].as_i64() > Some(0));
    assert!(result["sizes"]["revisions"].as_i64() > Some(0));
    assert_eq!(result["sizes"]["uploads"], 5);
    assert_eq!(result["count"].as_i64().unwrap(), before["count"].as_i64().unwrap() + 1);
    assert!(result["free"].as_i64() > Some(0));
    case.open(OWNER, |ctx| ctx.delete(&item)).unwrap();
    assert_eq!(before["total"], measure()["total"]);
}

#[test]
fn free_disk_unavailable_and_room_expiry() {
    let case = Case::new();
    case.join(OTHER, "member");
    let mut room = case.seed(OTHER, "room", json!({"members": [OTHER, OWNER]}), "private");
    let before = case.measured(&case.path());
    case.uploaded(OWNER, "Note.md", b"test", "room", &room.id);
    assert_eq!(case.measured(&case.path())["sizes"]["uploads"], 4);
    case.open(OTHER, |ctx| {
        room.set("members", json!([OTHER]));
        ctx.save(&mut room)
    })
    .unwrap();
    let result = case.measured(Path::new("/no such volume/workspace.sqlite"));
    assert_eq!(before["total"], result["total"]);
    assert_eq!(result["free"], Value::Null);
}
