use crew_core::{Entry, browsing};
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, denied, rev, with};

/// A case whose lead may browse, read only.
fn setup() -> Case {
    let mut case = Case::new();
    case.site.guide();
    case.site.route("/members", 403, "text/plain", "Access refused");
    let mut tools = case.lead.strings("tools");
    tools.push("Browser".into());
    let changes = json!({"tools": tools, "permission": "Read only"});
    case.lead = case.entry(&case.act("agent.change", with(&case.lead, json!({"changes": changes}))));
    case
}

fn run(case: &Case, paths: &[&str], phrase: &str, options: Value) -> Entry {
    let addresses: Vec<String> = paths.iter().map(|path| case.site.url(path)).collect();
    let mut prompt = format!("/browse {}", addresses.join(" "));
    if !phrase.is_empty() {
        prompt = format!("{prompt} | {phrase}");
    }
    let job = case.send(&prompt, options);
    start(case, &job)
}

/// Picks the run up and lets its command do its checks, before any request.
fn start(case: &Case, job: &Entry) -> Entry {
    advance(case, job);
    advance(case, job)
}

fn advance(case: &Case, job: &Entry) -> Entry {
    case.tick(crew_core::now());
    case.try_get(&job.owner, &job.id).unwrap()
}

/// Lets the politeness delay pass, sends the next request and takes its reply.
fn tick(case: &Case, job: &Entry) -> Entry {
    case.sql("UPDATE entries SET data=json_set(data,'$.browser.due',0) WHERE json_extract(data,'$.browser') IS NOT NULL");
    let mut item = advance(case, job);
    for _ in 0..400 {
        if !item.has("claim") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        item = advance(case, job);
    }
    item
}

/// Sends the next request without waiting for it.
fn begin_read(case: &Case, job: &Entry) -> Entry {
    case.sql("UPDATE entries SET data=json_set(data,'$.browser.due',0) WHERE json_extract(data,'$.browser') IS NOT NULL");
    advance(case, job)
}

fn control(case: &Case, job: &Entry, command: &str, fields: Value) -> crew_core::Result<Entry> {
    let mut data = with(job, json!({"generation": job.get("browser")["generation"], "command": command}));
    data.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    Ok(case.entry(&case.try_act("browser.control", data)?))
}

fn count(job: &Entry) -> usize {
    job.get("browser")["pages"].as_array().unwrap().len()
}

#[test]
fn a_read_only_run_keeps_a_receipt_and_waits_between_requests() {
    let case = setup();
    let job = run(&case, &["/", "/fern"], "grove", json!({}));
    assert_eq!(job.text("status"), "running");
    let job = tick(&case, &job);
    assert_eq!(case.site.paths(), ["/robots.txt"]);
    let waiting = advance(&case, &job);
    assert_eq!((case.site.count(), waiting.has("claim")), (1, false), "the site asked for a delay");
    let job = tick(&case, &job);
    assert_eq!(count(&job), 1);
    let job = tick(&case, &job);
    assert_eq!(job.text("status"), "completed");
    let result = job.text("result");
    assert!(result.contains("Read 2 of 2") && result.contains("No match") && result.contains("The grove is green"));
    assert_eq!(case.site.paths(), ["/robots.txt", "/", "/fern"]);
    assert!(!format!("{:?}", case.site.state.requests.lock().unwrap()).contains("grove"));
    assert!(case.items("artifact").is_empty() && case.items("knowledge").is_empty());
    denied(422, control(&case, &job, "take", json!({})));
}

#[test]
fn the_operator_the_agent_and_every_address_are_checked() {
    let mut case = setup();
    let origin = case.site.origin.clone();
    case.reopen(vec![origin.clone()], OTHER);
    assert!(run(&case, &["/"], "", json!({})).text("result").contains("operator"));
    case.reopen(vec!["https://site.invalid".into()], OWNER);
    assert!(run(&case, &["/"], "", json!({})).text("result").contains("enabled"));
    case.reopen(vec![origin], OWNER);
    for path in ["/account", "/login", "/test?query", "/redirect#item", "/file.zip"] {
        assert_eq!(run(&case, &[path], "", json!({})).text("status"), "failed", "{path}");
    }
    assert_eq!(run(&case, &["/page", "/page"], "", json!({})).text("status"), "failed");
    let many = ["/0", "/1", "/2", "/3", "/4", "/5", "/6"];
    assert_eq!(run(&case, &many, "", json!({})).text("status"), "failed");
    let elsewhere = case.send("/browse https://example.invalid/", json!({}));
    assert_eq!(start(&case, &elsewhere).text("status"), "failed");
    assert_eq!(case.site.count(), 0);
    let first = run(&case, &["/page"], "", json!({}));
    let job = tick(&case, &first);
    case.act("agent.change", with(&case.get(&case.lead.id), json!({"changes": {"tools": []}})));
    assert!(tick(&case, &job).text("result").contains("settings changed"));
    assert!(run(&case, &["/"], "", json!({})).text("result").contains("Enable Browser"));
    assert_eq!(case.site.paths(), ["/robots.txt"]);
}

#[test]
fn a_blocked_page_waits_across_a_restart_while_other_runs_continue() {
    let mut case = setup();
    case.join("member");
    let first = run(&case, &["/members", "/fern"], "", json!({}));
    let job = tick(&case, &tick(&case, &first));
    assert_eq!((job.text("status"), job.text("wait")), ("waiting", "browser"));
    assert!(job.text("question").contains("403"));
    assert!(!format!("{:?}", job.data).contains("Access refused"));
    case.restart();
    assert_eq!(advance(&case, &job), job);
    let today = case.send("/today", json!({}));
    assert_eq!(start(&case, &today).text("status"), "completed");
    denied(422, case.try_act("job.respond", with(&job, json!({"choice": "approve"}))));
    denied(422, control(&case, &job, "resume", json!({})));
    let data = with(&job, json!({"generation": job.get("browser")["generation"], "command": "skip"}));
    denied(404, case.try_act_as(OTHER, "browser.control", data));
    let side = case.act("thread.new", json!({"parent": case.main.id}));
    let second = run(&case, &["/lake"], "", json!({"thread": side["id"]}));
    assert!(second.text("result").contains("already has a run"), "{}", second.text("result"));
    let back = control(&case, &job, "skip", json!({})).unwrap();
    assert_eq!(back.text("status"), "queued");
    denied(409, control(&case, &job, "skip", json!({})));
    let done = tick(&case, &tick(&case, &tick(&case, &back)));
    assert_eq!(done.text("status"), "completed", "{}", done.text("result"));
    let result = done.text("result");
    assert!(result.contains("Left out") && result.contains("403") && result.contains("grove"));
}

#[test]
fn excluded_and_unindexable_pages_are_never_stored() {
    let case = setup();
    let first = run(&case, &["/hidden", "/locked"], "", json!({}));
    let job = tick(&case, &tick(&case, &first));
    assert!(job.text("question").contains("excludes"), "{}", job.text("question"));
    let back = control(&case, &job, "skip", json!({})).unwrap();
    let job = tick(&case, &tick(&case, &tick(&case, &back)));
    assert!(job.text("question").contains("saving text"), "{}", job.text("question"));
    let done = control(&case, &job, "skip", json!({})).unwrap();
    assert_eq!(done.text("status"), "failed");
    assert!(done.text("result").contains("Read 0 of 2"));
    assert!(!format!("{:?}", done.data).contains("Excluded."));
    assert!(!case.site.paths().iter().any(|p| p == "/hidden" || p == "/hidden-child"));
}

#[test]
fn a_reply_arriving_after_take_over_is_ignored_and_the_address_can_be_replaced() {
    let case = setup();
    let first = run(&case, &["/slow"], "", json!({}));
    let job = tick(&case, &first);
    let running = begin_read(&case, &job);
    case.site.wait_for_slow();
    let held = control(&case, &running, "take", json!({})).unwrap();
    case.site.release();
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(advance(&case, &job), held);
    assert!(!format!("{:?}", held.data).contains("Thursday"));
    denied(409, control(&case, &running, "take", json!({})));
    denied(403, control(&case, &held, "replace", json!({"url": "https://other.invalid/"})));
    denied(422, control(&case, &held, "replace", json!({"url": case.site.url("/account")})));
    denied(422, control(&case, &held, "skip", json!({"url": case.site.url("/fern")})));
    let back = control(&case, &held, "replace", json!({"url": case.site.url("/fern")})).unwrap();
    let done = tick(&case, &tick(&case, &tick(&case, &back)));
    assert_eq!(done.text("status"), "completed");
    assert!(done.text("result").contains("grove") && !done.text("result").contains("Thursday"));
}

#[test]
fn stop_prevents_the_next_request_and_discards_a_late_reply() {
    let case = setup();
    let first = run(&case, &["/slow", "/fern"], "", json!({}));
    let job = tick(&case, &first);
    let running = begin_read(&case, &job);
    case.site.wait_for_slow();
    let stopped = case.entry(&case.act("job.stop", rev(&running)));
    case.site.release();
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(stopped.text("status"), "cancelled");
    assert!(stopped.text("result").contains("discarded"));
    assert_eq!(tick(&case, &job), stopped);
    assert_eq!(case.site.paths(), ["/robots.txt", "/slow"]);
}

#[test]
fn a_request_interrupted_by_restart_fails_and_a_retry_reads_again() {
    let mut case = setup();
    let job = run(&case, &["/down"], "", json!({}));
    begin_read(&case, &job);
    case.restart();
    let failed = advance(&case, &job);
    assert!(failed.text("result").contains("interrupted by restart"), "{}", failed.text("result"));
    let retry = start(&case, &case.entry(&case.act("job.retry", json!({"id": job.id}))));
    let failed = tick(&case, &tick(&case, &retry));
    assert!(failed.text("result").contains("503"), "{}", failed.text("result"));
    case.site.html("/down", "Recovered");
    let again = start(&case, &case.entry(&case.act("job.retry", json!({"id": retry.id}))));
    let done = tick(&case, &tick(&case, &again));
    assert!(done.text("result").contains("Recovered"));
    assert_eq!(done.text("retryOf"), retry.id);
}

#[test]
fn excerpts_keep_exact_spelling_within_bounds() {
    let text = format!("{} Aster [link] /save page{}", "a".repeat(300), "b".repeat(1000));
    let found = browsing::excerpt(&text, "aster");
    assert!(found.contains("Aster [link] /save page") && found.chars().count() <= 622);
    assert!(browsing::excerpt("", "").contains("No readable"));
}

#[test]
fn a_room_member_reads_the_receipt_but_cannot_operate_the_owners_reader() {
    let case = setup();
    case.join("member");
    let hire = json!({"name": "Rover", "purpose": "Read.", "scope": "workspace", "tools": ["Browser"]});
    let rover = case.entry(&case.act("agent.hire", hire));
    let data = json!({"name": "Observatory", "members": [OTHER], "agents": [rover.id], "lead": rover.id,
        "shared": false, "location": "Local"});
    let thread = case
        .open(OWNER, |ctx| {
            let room = ctx.create("room", data, "private")?;
            crew_core::agents::main(ctx, &room)
        })
        .unwrap();
    let job = run(&case, &["/page"], "", json!({"thread": thread.id}));
    let as_other = with(&job, json!({"generation": 0, "command": "take"}));
    denied(403, case.try_act_as(OTHER, "browser.control", as_other));
    let held = control(&case, &job, "take", json!({})).unwrap();
    let back = control(&case, &held, "resume", json!({})).unwrap();
    let done = tick(&case, &tick(&case, &tick(&case, &back)));
    assert!(case.try_get(OTHER, &done.id).unwrap().text("result").contains("Thursday"), "{:?}", done.data);
    let requests = case.site.count();
    let prompt = json!({"prompt": format!("/browse {}", case.site.url("/page")), "thread": thread.id});
    let message = case.entry(&case.act_as(OTHER, "job.send", prompt));
    let blocked = start(&case, &message);
    assert_eq!(blocked.text("status"), "failed");
    assert!(blocked.text("result").contains("operator"), "{}", blocked.text("result"));
    assert_eq!(case.site.count(), requests);
}

#[test]
fn a_withdrawn_browser_tool_discards_the_page_in_flight() {
    let case = setup();
    let first = run(&case, &["/slow"], "", json!({}));
    let job = tick(&case, &first);
    begin_read(&case, &job);
    case.site.wait_for_slow();
    case.act("agent.change", with(&case.get(&case.lead.id), json!({"changes": {"tools": []}})));
    case.site.release();
    let changed = tick(&case, &job);
    assert_eq!(changed.text("status"), "failed");
    assert!(!format!("{:?}", changed.data).contains("Thursday"));
}

#[test]
fn a_page_that_was_read_ends_what_was_allowed_for_the_chat() {
    let case = setup();
    let allowance = json!({"lasts": "chat", "thread": case.main.id, "agent": case.lead.id, "pin": "x"});
    case.store.edit(&case.wid, OWNER, |ctx| ctx.create("allowance", allowance, "private")).unwrap();
    let left = || case.store.view(&case.wid, OWNER, |ctx| ctx.all("allowance")).unwrap().len();
    let mut job = run(&case, &["/", "/fern"], "grove", json!({}));
    assert_eq!(left(), 1);
    while count(&job) == 0 {
        job = tick(&case, &job);
    }
    // Already while the run goes on, so Stop keeps nothing either.
    assert_eq!((job.text("status"), left()), ("running", 0));
}

#[test]
fn a_read_the_on_device_setting_refuses_is_recorded_as_refused() {
    let mut case = setup();
    // A vault with no privacy choice keeps everything on this computer.
    let vault = tempfile::tempdir().unwrap();
    case.reopen_in(vec!["https://site.invalid".into()], OWNER, Some(vault.path().into()));
    let job = case.send("/browse https://site.invalid/", json!({}));
    tick(&case, &start(&case, &job));
    let sql = "SELECT outcome FROM action_record WHERE kind='web read'";
    let outcomes: Vec<String> = case
        .store
        .read(|db| {
            let mut found = db.prepare(sql)?;
            let rows = found.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
            Ok(rows)
        })
        .unwrap();
    assert_eq!(outcomes, ["refused by the setting"]);
}
