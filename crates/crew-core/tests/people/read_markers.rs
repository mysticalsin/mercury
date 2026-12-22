use crew_core::Entry;
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, denied, rev};

fn replies(jobs: &[&Entry]) -> Value {
    json!({"replies": jobs.iter().map(|j| rev(j)).collect::<Vec<_>>()})
}

impl Case {
    fn mark(&self, jobs: &[&Entry]) -> bool {
        self.act("dock.read", replies(jobs))["changed"].as_bool().unwrap()
    }
    fn receipts(&self) -> Value {
        self.open(OWNER, |ctx| Ok(ctx.prefs.get("read").cloned().unwrap_or(json!({})))).unwrap()
    }
    fn answered(&self, thread: &Entry, at: i64) -> Entry {
        let job = self.job(OWNER, thread, json!({"status": "completed", "ended": at, "result": "Done"}));
        self.store.write(|db| Ok(db.execute("UPDATE entries SET updated=? WHERE id=?", (at, &job.id))?)).unwrap();
        self.get(&job.id)
    }
}

#[test]
fn read_progress_merges_and_cannot_acknowledge_unseen_edits() {
    let case = Case::new();
    let first = case.answered(&case.main, 1000);
    let later = case.job(OWNER, &case.main, json!({"status": "waiting", "wait": "approval"}));
    let agent = case.hire("Specialist", json!({}));
    let thread = case.entry(&case.act("thread.main", json!({"id": agent.id})));
    let second = case.answered(&thread, 2000);
    assert!(case.mark(&[&first, &second]));
    assert!(!case.mark(&[&first]));
    let mut edited = case.get(&later.id);
    case.open(OWNER, |ctx| {
        edited.set("result", "Updated");
        ctx.save(&mut edited)
    })
    .unwrap();
    assert!(!case.mark(&[&later]));
    assert_eq!(case.receipts()[&case.main.id], 1000);
    assert!(case.mark(&[&edited]));
    assert!(!case.mark(&[&first]));
    assert_eq!(case.receipts(), json!({&thread.id: 2000, &case.main.id: edited.updated}));
    assert_eq!(case.get(&edited.id).text("status"), "waiting");
}

#[test]
fn room_branch_unfinished_and_foreign_markers_do_not_advance() {
    let case = Case::new();
    case.join(OTHER, "member");
    let queued = case.job(OWNER, &case.main, json!({}));
    let refuse = |jobs: &[&Entry]| denied(422, case.try_act("dock.read", OWNER, replies(jobs)));
    assert_eq!(refuse(&[&queued]), "There is no reply yet.");
    let valid = case.answered(&case.main, 1000);
    denied(404, case.try_act("dock.read", OTHER, replies(&[&valid])));
    let branch = case.entry(&case.act("thread.new", json!({"parent": case.main.id})));
    let answer = case.answered(&branch, 1000);
    assert_eq!(refuse(&[&valid, &answer]), "Open a personal main conversation.");
    let (_, thread) = case.room(OWNER, "Library", &case.lead, &[]);
    refuse(&[&case.answered(&thread, 1000)]);
    assert_eq!(case.receipts(), json!({}));
}
