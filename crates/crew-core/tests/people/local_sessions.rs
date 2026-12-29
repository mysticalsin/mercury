use crew_core::local_sessions::{Contact, end, listing, start, stop};
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, denied};

#[test]
fn a_failed_second_launch_never_evicts_the_real_listener() {
    let case = Case::new();
    let begin = |actor: &str, port| case.store.write(|db| start(db, actor, port)).unwrap();
    let rows = |current| case.store.read(|db| listing(db, OWNER, current)).unwrap();
    let first = begin(OWNER, 4100);
    Contact::default().touch(&case.store, OWNER, &first).unwrap();
    // Another launch on the same port that never answers a request.
    let second = begin(OWNER, 4100);
    assert_eq!(rows(second.id).len(), 2);
    stop(&case.store, &second).unwrap();
    assert_eq!(rows(first.id).len(), 1);
    // A launch that does answer proves the old process is gone.
    let third = begin(OWNER, 4100);
    Contact::default().touch(&case.store, OWNER, &third).unwrap();
    assert_eq!(rows(third.id).iter().map(|r| r["id"].as_i64().unwrap()).collect::<Vec<_>>(), [third.id]);
}

#[test]
fn a_session_can_end_itself_or_reviewed_others() {
    let case = Case::new();
    let begin = |actor: &str, port| {
        let client = case.store.write(|db| start(db, actor, port)).unwrap();
        Contact::default().touch(&case.store, actor, &client).unwrap();
        client
    };
    let (me, peer, other) = (begin(OWNER, 4100), begin(OWNER, 4101), begin(OTHER, 4102));
    let finish = |mode: &str, targets: Value, confirm: &str| {
        let request = json!({"current": me.id, "mode": mode, "targets": targets, "confirm": confirm});
        case.store.write(|db| end(db, OWNER, me.id, &serde_json::from_value(request).unwrap()))
    };
    let message = denied(422, finish("other", json!([peer.id]), OTHER));
    assert_eq!(message, "Type your local account address to confirm.");
    denied(422, finish("here", json!([me.id]), OWNER));
    denied(422, finish("other", json!([peer.id, peer.id]), OWNER));
    denied(409, finish("other", json!([other.id]), OWNER));
    denied(409, finish("elsewhere", json!([peer.id, other.id]), OWNER));
    assert_eq!(finish("elsewhere", json!([peer.id]), OWNER).unwrap(), json!({"here": false, "ended": 1}));
    denied(409, finish("other", json!([peer.id]), OWNER));
    assert_eq!(finish("here", json!([]), "").unwrap(), json!({"here": true, "ended": 1}));
    let again = begin(OWNER, 4100);
    assert_eq!((me.epoch, again.epoch), (0, me.id));
}
