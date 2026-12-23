use crew_core::sites::LIMIT;
use crew_core::web::DAY;
use crew_core::{Entry, now};
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, denied, rev, with};

fn add(case: &Case, path: &str, fields: Value) -> Entry {
    let mut data = json!({"url": case.site.url(path)});
    data.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    case.entry(&case.act("website.add", data))
}

fn current(case: &Case, item: &Entry) -> Entry {
    case.try_get(&item.owner, &item.id).unwrap()
}

#[track_caller]
fn finish(case: &mut Case, item: &Entry) -> Entry {
    for _ in 0..(20 * LIMIT) {
        case.step();
        let found = current(case, item);
        if !["queued", "reading"].contains(&found.text("status")) {
            return found;
        }
    }
    panic!("the website did not reach an idle state: {:?}", current(case, item).data);
}

#[track_caller]
fn step_until(case: &mut Case, done: impl Fn(&Case) -> bool) {
    for _ in 0..200 {
        if done(case) {
            return;
        }
        case.step();
    }
    panic!("the worker never got there");
}

fn decide(case: &Case, item: &Entry, operation: &str, fields: Value) -> Entry {
    let mut data = with(&current(case, item), json!({"operation": operation}));
    data.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    case.entry(&case.act("website.control", data))
}

fn outcomes(site: &Entry) -> Vec<String> {
    let mut found: Vec<String> =
        site.items("report").iter().map(|row| row["outcome"].as_str().unwrap().to_string()).collect();
    found.sort();
    found
}

fn titled(case: &Case, title: &str) -> Entry {
    case.items("knowledge").into_iter().find(|item| item.text("title") == title).unwrap()
}

fn found(case: &Case, query: &str) -> usize {
    case.open(OWNER, |ctx| crew_core::brain::search(ctx, query, &case.lead.id, None, 5, true)).unwrap().len()
}

#[test]
fn a_linked_import_keeps_provenance_exclusions_review_refresh_and_removal() {
    let mut case = Case::new();
    case.site.guide();
    let item = add(&case, "/", json!({"cadence": "Daily"}));
    step_until(&mut case, |case| !case.items("source").is_empty());
    assert_eq!(case.items("source").len(), 1);
    case.restart();
    let last = finish(&mut case, &item);
    assert_eq!((last.text("status"), last.int("passes")), ("partial", 1));
    assert_eq!(last.int("due"), last.int("checked") + DAY);
    assert_eq!(
        outcomes(&last),
        ["Added", "Added", "Added", "Failed", "Failed", "Indexing declined", "Restricted by website"]
    );
    let paths = case.site.paths();
    assert_eq!(paths.iter().filter(|p| *p == "/").count(), 1);
    assert_eq!(paths.iter().filter(|p| *p == "/robots.txt").count(), 2);
    for path in &paths {
        assert!(["/robots.txt", "/", "/fern", "/lake", "/down", "/locked", "/redirect"].contains(&&**path), "{path}");
    }
    for (_, headers) in case.site.state.requests.lock().unwrap().iter() {
        assert!(!headers.contains("cookie:") && !headers.contains("referer:") && !headers.contains("authorization:"));
        assert!(headers.contains("user-agent: mercurylocal/1.0"), "{headers}");
    }
    assert!(case.items("knowledge").iter().all(|k| k.text("state") == "pending"));
    let lake = titled(&case, "Lake");
    assert_eq!(case.get(lake.text("source")).text("url"), case.site.url("/lake"));
    assert_eq!(found(&case, "grove"), 0);
    let fern = titled(&case, "Fern path");
    let fern = case.entry(&case.act("brain.review", with(&fern, json!({"decision": "approved"}))));
    assert_eq!(found(&case, "grove"), 1);
    case.act("brain.delete", rev(&lake));
    case.site.clear();
    case.site.html("/fern", "<title>Fern path</title><p>The grove closes on Sunday.</p>");
    case.clock = last.int("due");
    let refreshed = finish(&mut case, &item);
    assert_eq!(refreshed.int("passes"), 2);
    assert_eq!(case.items("source").len(), 2);
    let fern = case.get(&fern.id);
    assert_eq!(fern.text("state"), "pending");
    assert!(fern.text("text").contains("Sunday"));
    assert_eq!(found(&case, "grove"), 0);
    let results = outcomes(&refreshed);
    assert!(["Review first", "Changed", "Removed"].iter().all(|r| results.iter().any(|o| o == r)), "{results:?}");
    let paths = case.site.paths();
    assert!(!paths.iter().any(|p| p == "/" || p == "/lake"), "{paths:?}");
    let source = case.get(fern.text("source"));
    denied(422, case.try_act("source.cadence", with(&source, json!({"cadence": "Weekly"}))));
    denied(422, case.try_act("source.access", with(&source, json!({"scope": "workspace"}))));
    case.act("website.control", with(&current(&case, &item), json!({"operation": "disconnect"})));
    assert!(case.items("website").is_empty());
    assert!(!case.get(&source.id).has("site"));
}

#[test]
fn a_pause_targets_the_same_pass_even_while_the_cursor_moves() {
    let mut case = Case::new();
    case.site.guide();
    let plan = add(&case, "/", json!({}));
    case.step();
    let paused = json!({"id": plan.id, "version": plan.version, "operation": "pause", "passId": plan.text("passId")});
    let held = case.entry(&case.act("website.control", paused.clone()));
    assert_eq!(held.text("status"), "paused");
    decide(&case, &held, "resume", json!({}));
    denied(409, case.try_act("website.control", paused));
    assert_eq!(finish(&mut case, &plan).text("status"), "partial");
    assert_eq!(case.items("source").len(), 3);
}

#[test]
fn skipped_pages_are_reported_and_never_requested() {
    let mut case = Case::new();
    case.site.guide();
    for path in ["/hidden", "/locked"] {
        let plan = add(&case, path, json!({}));
        assert_eq!(finish(&mut case, &plan).text("status"), "partial");
    }
    assert!(case.items("source").is_empty());
    assert!(!case.site.paths().contains(&"/hidden".to_string()));
}

#[test]
fn a_late_reply_after_pause_or_cancel_is_discarded_and_check_now_reads_again() {
    let mut case = Case::new();
    case.site.guide();
    case.site.html("/slow", "<p>Read slowly.</p>");
    let item = add(&case, "/slow", json!({}));
    step_until(&mut case, |case| case.site.paths().contains(&"/slow".to_string()));
    let held = decide(&case, &item, "pause", json!({}));
    case.site.release();
    case.step();
    case.step();
    assert_eq!(current(&case, &item).text("status"), "paused");
    assert!(case.items("source").is_empty());
    decide(&case, &held, "resume", json!({}));
    case.step();
    decide(&case, &item, "cancel", json!({}));
    case.step();
    assert!(case.items("source").is_empty());
    let again = decide(&case, &item, "refresh", json!({}));
    assert_eq!(finish(&mut case, &again).text("status"), "completed");
    assert_eq!(case.items("source").len(), 1);
    let weekly = decide(&case, &item, "cadence", json!({"cadence": "Weekly"}));
    assert!(weekly.int("due") > now());
    assert_eq!(decide(&case, &item, "cadence", json!({"cadence": "By hand"})).int("due"), 0);
}

#[test]
fn unknown_origins_unreadable_rules_and_the_page_limit_are_enforced() {
    let mut case = Case::new();
    denied(403, case.try_act("website.add", json!({"url": "http://127.0.0.1:9/"})));
    denied(422, case.try_act("website.add", json!({"url": "http://example.invalid/"})));
    denied(422, case.try_act("website.add", json!({"url": case.site.url("/account")})));
    case.site.route("/robots.txt", 403, "text/plain", "forbidden");
    let plan = add(&case, "/", json!({}));
    let failed = finish(&mut case, &plan);
    assert_eq!(failed.text("status"), "failed");
    assert_eq!(case.site.paths(), ["/robots.txt"]);
    assert!(case.items("source").is_empty());
    case.site.route("/robots.txt", 404, "text/plain", "");
    let chapters: Vec<String> = (0..2 * LIMIT).map(|i| format!("/chapter/{i}")).collect();
    let links: String = chapters.iter().map(|path| format!("<a href=\"{path}\">Read</a>")).collect();
    case.site.html("/", &format!("Contents{links}"));
    for path in &chapters {
        case.site.html(path, &format!("Page {path}"));
    }
    let again = decide(&case, &plan, "refresh", json!({}));
    let done = finish(&mut case, &again);
    assert!(done.has("capped"));
    assert_eq!(done.items("report").len(), LIMIT);
    assert_eq!(case.items("source").len(), LIMIT);
    denied(422, case.try_act("website.add", json!({"url": case.site.url("/")})));
}

#[test]
fn roles_membership_and_audience_are_rechecked_while_the_worker_reads() {
    let mut case = Case::new();
    case.site.guide();
    case.join("admin");
    let shared = json!({"url": case.site.url("/"), "scope": "workspace", "cadence": "Weekly"});
    let shared = case.entry(&case.act_as(OTHER, "website.add", shared));
    case.step();
    case.step();
    case.step();
    case.act("people.role", json!({"address": OTHER, "role": "member"}));
    case.step();
    assert_eq!(current(&case, &shared).text("status"), "cancelled");
    let saved = case.items("source").len();
    case.step();
    assert_eq!(case.items("source").len(), saved);
    denied(403, case.try_act_as(OTHER, "website.add", json!({"url": case.site.url("/"), "scope": "workspace"})));
    let personal = case.entry(&case.act_as(OTHER, "website.add", json!({"url": case.site.url("/lake")})));
    denied(404, case.try_get(OWNER, &personal.id));
    case.act("people.remove", json!({"address": OTHER}));
    case.join("member");
    assert_eq!(current(&case, &personal).text("status"), "cancelled");
}

#[test]
fn disabled_pages_stay_disabled_and_a_withdrawn_origin_stops_the_read() {
    let mut case = Case::new();
    case.site.guide();
    let plan = add(&case, "/lake", json!({}));
    finish(&mut case, &plan);
    let source = case.items("source").remove(0);
    case.act("source.toggle", with(&source, json!({"enabled": false})));
    case.site.clear();
    let again = decide(&case, &plan, "refresh", json!({}));
    let checked = finish(&mut case, &again);
    assert_eq!(checked.items("report")[0]["outcome"], "Disabled");
    assert_eq!(case.site.count(), 0);
    decide(&case, &plan, "refresh", json!({}));
    case.reopen(vec!["https://site.invalid".into()], OWNER);
    case.step();
    let stopped = current(&case, &plan);
    assert_eq!(stopped.text("status"), "cancelled");
    assert_eq!(stopped.text("error"), "The site or its audience is no longer available.");
    assert_eq!(case.site.count(), 0);
}

#[test]
fn a_page_that_cannot_be_saved_is_reported_and_the_reading_goes_on() {
    let mut case = Case::new();
    case.site.guide();
    case.sql(
        "CREATE TRIGGER no_fern BEFORE INSERT ON entries WHEN NEW.kind='knowledge' AND \
         json_extract(NEW.data,'$.title')='Fern path' BEGIN SELECT RAISE(ABORT,'no room'); END",
    );
    let plan = add(&case, "/", json!({}));
    let done = finish(&mut case, &plan);
    assert_eq!(done.text("status"), "partial");
    assert_eq!(case.site.paths().iter().filter(|p| *p == "/fern").count(), 1);
    assert!(case.site.paths().contains(&"/redirect".to_string()), "the pages after it were still read");
}

#[test]
fn pause_and_resume_do_not_skip_the_delay_the_site_asked_for() {
    let mut case = Case::new();
    case.site.route("/robots.txt", 200, "text/plain", "User-agent: *\nCrawl-delay: 60");
    case.site.html("/slow", "<title>Slow</title><p>Takes its time.</p>");
    let plan = add(&case, "/slow", json!({}));
    step_until(&mut case, |case| case.site.paths().contains(&"/robots.txt".to_string()));
    case.step();
    case.clock += 60_000;
    step_until(&mut case, |case| case.site.paths().contains(&"/slow".to_string()));
    let held = decide(&case, &plan, "pause", json!({}));
    case.site.release();
    case.step();
    case.step();
    decide(&case, &held, "resume", json!({}));
    let asked = case.site.count();
    for _ in 0..4 {
        case.step();
    }
    assert_eq!(case.site.count(), asked, "{:?}", case.site.paths());
}
