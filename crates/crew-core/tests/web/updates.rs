use crew_core::web::{self, Cadence, DAY, ImportPage};
use crew_core::{Entry, now, updates};
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, denied, rev, with};

fn fetch(case: &Case, url: &str) -> crew_core::Result<web::Page> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(web::fetch(&case.store.config, url)).map_err(Into::into)
}

/// A page imported with a daily check, and its source.
fn add(case: &Case, actor: &str) -> (Entry, Entry) {
    let url = case.site.url("/page");
    let input: ImportPage =
        serde_json::from_value(json!({"url": url, "sourceType": "Webpage", "cadence": Cadence::Daily.name()})).unwrap();
    let page = fetch(case, &url).unwrap();
    let item = case.open(actor, |ctx| web::webpage(ctx, &input, &page)).unwrap();
    let source = case.try_get(actor, item.text("source")).unwrap();
    (item, source)
}

fn website(case: &Case, url: &str) {
    case.act("settings", json!({"group": "workspace", "values": {"website": url}}));
}

fn daily(case: &Case, actor: &str, fields: Value) -> crew_core::Result<Value> {
    case.try_act_as(actor, "site.daily", fields)
}

/// Starts what is due at `stamp` and records it.
fn check(case: &Case, stamp: i64) {
    let before = case.site.count();
    case.tick(stamp);
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while case.site.count() == before {
        assert!(std::time::Instant::now() < limit, "nothing was read");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    std::thread::sleep(std::time::Duration::from_millis(60));
    case.tick(stamp + 1);
}

#[test]
fn a_daily_check_catches_up_once_after_a_restart_through_failure_and_recovery() {
    let mut case = Case::new();
    case.join("member");
    let url = case.site.url("/page");
    website(&case, &url);
    denied(403, daily(&case, OTHER, json!({"url": url, "enabled": true})));
    denied(409, daily(&case, OWNER, json!({"url": case.site.url("/x"), "enabled": true})));
    case.tick(now() + DAY);
    assert_eq!(case.site.count(), 0);
    let plan = case.entry(&daily(&case, OWNER, json!({"url": url, "enabled": true})).unwrap());
    denied(409, daily(&case, OWNER, json!({"url": url, "enabled": true})));
    case.restart();
    let due = plan.int("webDue") + 3 * DAY;
    check(&case, due);
    let audits = case.items("audit");
    assert_eq!(audits.len(), 1);
    assert!(audits[0].has("automatic") && audits[0].int("length") > 40);
    assert!(audits[0].get("checks").as_object().unwrap().values().all(|v| *v == true));
    assert!(!case.get(&plan.id).has("webError"));
    case.site.status(503);
    case.restart();
    let due = case.get(&plan.id).int("webDue");
    case.tick(due - 9000);
    assert_eq!(case.site.count(), 1);
    check(&case, due);
    assert!(case.get(&plan.id).text("webError").contains("HTTP 503"));
    assert_eq!(case.items("audit").len(), 1);
    case.site.status(200);
    let due = case.get(&plan.id).int("webDue");
    check(&case, due + 5000);
    assert_eq!(case.items("audit").len(), 2);
    assert!(!case.get(&plan.id).has("webError"));
    website(&case, &case.site.url("/page2"));
    assert!(case.items("auditPlan").is_empty());
    case.tick(due + 2 * DAY);
    std::thread::sleep(std::time::Duration::from_millis(60));
    assert_eq!(case.site.count(), 3);
}

#[test]
fn a_changed_page_keeps_history_waits_for_review_and_stops_when_disabled() {
    let case = Case::new();
    let (item, source) = add(&case, OWNER);
    assert_eq!((item.text("state"), source.text("cadence")), ("pending", "Daily"));
    let due = source.int("webDue");
    case.tick(due);
    assert_eq!(case.site.count(), 1, "text waiting for review is not read again");
    let approved = case.entry(&case.act("brain.review", with(&item, json!({"decision": "approved"}))));
    check(&case, due + 4000);
    assert_eq!(case.get(&item.id).version, approved.version);
    case.site.note("Ridge opens on Friday.");
    check(&case, case.get(&source.id).int("webDue"));
    let next = case.get(&item.id);
    assert_eq!(next.text("state"), "pending");
    assert!(next.text("text").contains("Friday"));
    let found = |case: &Case| {
        case.open(OWNER, |ctx| crew_core::brain::search(ctx, "Friday", &case.lead.id, None, 5, true)).unwrap().len()
    };
    assert_eq!(found(&case), 0);
    let kept = case
        .store
        .read(|db| {
            let sql = "SELECT data FROM revisions WHERE entry=? ORDER BY version DESC LIMIT 1";
            Ok(db.query_row(sql, [&source.id], |r| r.get::<_, String>(0))?)
        })
        .unwrap();
    assert!(kept.contains("Thursday"));
    case.act("brain.review", with(&next, json!({"decision": "approved"})));
    assert_eq!(found(&case), 1);
    let source = case.get(&source.id);
    let disabled = case.entry(&case.act("source.toggle", with(&source, json!({"enabled": false}))));
    assert_eq!(disabled.int("webDue"), 0);
    let requests = case.site.count();
    case.tick(due + DAY * 9);
    std::thread::sleep(std::time::Duration::from_millis(60));
    assert_eq!(case.site.count(), requests);
}

#[test]
fn a_read_in_flight_never_replaces_an_edit_or_outlives_its_source() {
    let case = Case::new();
    let (item, source) = add(&case, OWNER);
    let item = case.entry(&case.act("brain.review", with(&item, json!({"decision": "approved"}))));
    let target = case.open(OWNER, |ctx| updates::prepare(ctx, &ctx.find(&source.id)?, "")).unwrap();
    case.site.note("New trail");
    let page = fetch(&case, &case.site.url("/page")).unwrap();
    case.act("brain.edit", with(&item, json!({"text": "A deliberate correction"})));
    denied(422, case.open(OWNER, |ctx| updates::finish(ctx, &target, Some(&page), now(), "", "")));
    assert_eq!(case.get(&item.id).text("text"), "A deliberate correction");
    case.act("source.delete", rev(&case.get(&source.id)));
    denied(404, case.open(OWNER, |ctx| updates::finish(ctx, &target, Some(&page), now(), "", "")));
    assert!(case.items("source").is_empty());
}

#[test]
fn turning_a_plan_off_discards_its_delayed_reply() {
    let case = Case::new();
    let url = case.site.url("/slow");
    website(&case, &url);
    let plan = case.entry(&daily(&case, OWNER, json!({"url": url, "enabled": true})).unwrap());
    let stamp = now() + 1000;
    case.tick(stamp);
    case.site.wait_for_slow();
    daily(&case, OWNER, json!({"url": url, "previous": plan.id, "enabled": false})).unwrap();
    case.site.release();
    std::thread::sleep(std::time::Duration::from_millis(100));
    case.tick(stamp + 1100);
    assert!(case.items("audit").is_empty() && case.items("auditPlan").is_empty());
}

#[test]
fn losing_the_role_or_membership_clears_checks_and_cadence() {
    let case = Case::new();
    case.join("admin");
    let url = case.site.url("/page");
    website(&case, &url);
    daily(&case, OTHER, json!({"url": url, "enabled": true})).unwrap();
    let (item, source) = add(&case, OTHER);
    case.act_as(OTHER, "brain.review", with(&item, json!({"decision": "approved"})));
    case.act("people.role", json!({"address": OTHER, "role": "member"}));
    assert!(case.items("auditPlan").is_empty());
    case.act("people.remove", json!({"address": OTHER}));
    case.tick(now() + 2 * DAY);
    std::thread::sleep(std::time::Duration::from_millis(60));
    assert_eq!(case.site.count(), 1);
    case.join("member");
    assert_eq!(case.try_get(OTHER, &source.id).unwrap().int("webDue"), 0);
}

#[test]
fn frequency_is_only_changed_by_the_owner_of_an_enabled_webpage() {
    let case = Case::new();
    let (_, source) = add(&case, OWNER);
    let weekly = case.entry(&case.act("source.cadence", with(&source, json!({"cadence": "Weekly"}))));
    assert!(weekly.int("webDue") > now() + DAY);
    denied(409, case.try_act("source.cadence", with(&source, json!({"cadence": "Daily"}))));
    denied(422, case.try_act("source.cadence", with(&weekly, json!({"cadence": "Hourly"}))));
    case.join("admin");
    denied(404, case.try_act_as(OTHER, "source.cadence", with(&weekly, json!({"cadence": "Daily"}))));
}

#[test]
fn the_reader_collects_same_origin_links_and_never_follows_a_redirect() {
    let case = Case::new();
    let page = fetch(&case, &case.site.url("/page")).unwrap();
    assert_eq!(page.links, [case.site.url("/second"), case.site.url("/other")]);
    assert!(!page.text.contains("ignoredPrint"));
    denied(422, fetch(&case, &case.site.url("/redirect")));
    assert_eq!(case.site.paths(), ["/page", "/redirect"]);
}

#[test]
fn large_and_unsupported_documents_are_refused() {
    let case = Case::new();
    case.site.html("/big", &"a".repeat(2_000_001));
    case.site.route("/binary", 200, "application/pdf", "%PDF");
    case.site.route("/members", 401, "text/plain", "Access refused");
    assert_eq!(fetch(&case, &case.site.url("/big")).unwrap_err().message, "Choose a page under 2 MB.");
    assert_eq!(fetch(&case, &case.site.url("/binary")).unwrap_err().message, "Choose HTML or plain text.");
    assert_eq!(fetch(&case, &case.site.url("/members")).unwrap_err().message, "The website returned HTTP 401.");
}

#[test]
fn a_web_page_added_again_stays_one_source() {
    let case = Case::new();
    let url = case.site.url("/offer");
    let input: ImportPage = serde_json::from_value(json!({"url": url, "sourceType": "Webpage"})).unwrap();
    let import = || {
        let page = fetch(&case, &url).unwrap();
        case.open(OWNER, |ctx| web::webpage(ctx, &input, &page)).unwrap()
    };
    case.site.route("/offer", 200, "text/plain", "Open Monday.");
    let first = import();
    let again = import();
    assert_eq!((&again.id, again.text("added")), (&first.id, "same"));
    case.site.route("/offer", 200, "text/plain", "Open Friday.");
    let changed = import();
    assert_eq!((&changed.id, changed.text("added"), changed.text("text")), (&first.id, "changed", "Open Friday."));
    assert_eq!(changed.text("state"), "pending");
    assert_eq!((case.items("source").len(), case.items("knowledge").len()), (1, 1));
    assert_eq!(case.items("source")[0].text("original"), "Open Friday.");
}
