//! Real dispatch of repeating work, late recovery and what sharing a schedule shows.

use std::sync::Arc;

use chrono::{TimeZone, Utc};
use crew_core::schedules::{calendar, upcoming};
use crew_core::{Entry, Error, Models, Worker, module, schedule_log};
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, denied, edit, rev};

const HOUR: i64 = 3_600_000;

struct NoModels;

impl Models for NoModels {
    fn provider(&self, label: &str) -> Result<Arc<dyn agent_engine::Provider>, agent_engine::EngineError> {
        Err(agent_engine::EngineError::NotConfigured { label: label.into() })
    }
}

struct Run {
    case: Case,
    worker: Arc<Worker>,
}

impl std::ops::Deref for Run {
    type Target = Case;
    fn deref(&self) -> &Case {
        &self.case
    }
}

impl Run {
    fn new() -> Self {
        let case = Case::new();
        let worker = Worker::new(case.store.clone(), Arc::new(NoModels));
        Self { case, worker }
    }

    fn spec(&self, more: Value) -> Value {
        let mut data = json!({"agent": self.lead.id, "name": "Daily rounds", "prompt": "/today",
            "frequency": "Hourly", "at": "00:00", "endHour": 23});
        data.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        data
    }

    fn create(&self, more: Value) -> Entry {
        self.entry(&self.act("schedule.save", self.spec(more)))
    }

    /// A tick at `now`, on a worker that has not looked at the clock yet.
    fn tick(&self, now: i64) {
        Worker::new(self.store.clone(), Arc::new(NoModels)).tick(now).unwrap();
    }

    fn finish(&self, job: &str) -> Entry {
        self.worker.tick(0).unwrap();
        self.worker.tick(0).unwrap();
        self.get(job)
    }

    fn does(&self, op: &str, item: &Entry, more: Value) -> Entry {
        self.entry(&self.act(op, edit(item, more)))
    }

    fn shown(&self, actor: &str, item: &Entry) -> crew_core::Result<Value> {
        self.open(actor, |ctx| {
            let mut items = vec![ctx.find(&item.id)?.view()];
            for hook in module::all().filter_map(|m| m.present) {
                hook(ctx, &mut items)?;
            }
            Ok(items.remove(0))
        })
    }
}

fn at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
    Utc.with_ymd_and_hms(year, month, day, hour, minute, 0).unwrap().timestamp_millis()
}

fn next(spec: Value, after: i64) -> i64 {
    upcoming(spec.as_object().unwrap(), after)
}

#[test]
fn clocks_that_change_and_short_months_keep_their_time() {
    let daily = json!({"frequency": "Daily", "at": "02:30", "zone": "America/New_York"});
    // On 8 March 2026 the clock jumps from 2:00 to 3:00. The skipped time moves forward.
    assert_eq!(next(daily.clone(), at(2026, 3, 7, 12, 0)), at(2026, 3, 8, 7, 30));
    assert_eq!(next(daily, at(2026, 3, 8, 12, 0)), at(2026, 3, 9, 6, 30));
    // On 1 November 2026 1:30 happens twice. Only the first one counts.
    let early = json!({"frequency": "Daily", "at": "01:30", "zone": "America/New_York"});
    let first = next(early.clone(), at(2026, 11, 1, 0, 0));
    assert_eq!(first, at(2026, 11, 1, 5, 30));
    assert_eq!(next(early, first), at(2026, 11, 2, 6, 30));
    let monthly = json!({"frequency": "Monthly", "at": "09:00", "zone": "UTC", "monthDay": 31});
    assert_eq!(next(monthly, at(2027, 2, 1, 0, 0)), at(2027, 2, 28, 9, 0));
    let hourly = json!({"frequency": "Hourly", "at": "08:15", "zone": "UTC", "interval": 4, "endHour": 17});
    assert_eq!(next(hourly.clone(), at(2026, 5, 1, 12, 15)), at(2026, 5, 1, 16, 15));
    assert_eq!(next(hourly, at(2026, 5, 1, 16, 15)), at(2026, 5, 2, 8, 15));
    let once = json!({"frequency": "Once", "at": "10:00", "zone": "UTC", "onDate": "2026-05-01"});
    assert_eq!(next(once.clone(), at(2026, 5, 1, 9, 0)), at(2026, 5, 1, 10, 0));
    assert_eq!(next(once, at(2026, 5, 1, 10, 0)), 0);
    assert_eq!(next(json!({}), 0), 0);
}

#[test]
fn after_a_long_gap_only_the_latest_time_runs() {
    let c = Run::new();
    let item = c.create(json!({}));
    let base = item.int("next");
    c.tick(base + 149 * HOUR + 41_000);
    let item = c.get(&item.id);
    assert_eq!((item.int("next"), item.int("skipped")), (base + 150 * HOUR, 149));
    let jobs = c.items("job");
    assert_eq!(jobs.len(), 1);
    assert_eq!((jobs[0].int("scheduledFor"), jobs[0].text("trigger")), (base + 149 * HOUR, "Scheduled"));
    let shown = c.shown(OWNER, &item).unwrap();
    let gap = &shown["gaps"][0];
    assert_eq!((&gap["count"], shown["gaps"].as_array().unwrap().len()), (&json!(149), 1));
    let page = |before| c.open(OWNER, |ctx| schedule_log::page(ctx, &item.id, gap["id"].as_i64().unwrap(), before));
    let first = page(0).unwrap();
    assert_eq!(first["times"].as_array().unwrap().len(), 100);
    let second = page(first["before"].as_i64().unwrap()).unwrap();
    assert_eq!(second["before"], 0);
    let times = [&first, &second].map(|page| page["times"].as_array().unwrap().clone()).concat();
    assert_eq!(times, (0..149).rev().map(|i| json!(base + i * HOUR)).collect::<Vec<_>>());
    c.act("schedule.delete", rev(&item));
    denied(404, page(0));
    assert_eq!(c.count("SELECT count(*) FROM skipped_times") + c.count("SELECT count(*) FROM schedule_gaps"), 0);
    assert_eq!(c.get(&jobs[0].id).text("schedule"), item.id);
}

#[test]
fn skipped_times_are_grouped_and_never_made_up_for() {
    let c = Run::new();
    let item = c.create(json!({"away": "Skip"}));
    let base = item.int("next");
    let recent = || c.open(OWNER, |ctx| schedule_log::recent(ctx, &item.id)).unwrap();
    c.tick(base + 3 * HOUR + 60_000);
    c.tick(base + 4 * HOUR + 61_000);
    assert!(c.items("job").is_empty());
    let gap = recent().remove(0);
    assert_eq!((&gap["first"], &gap["last"], &gap["count"]), (&json!(base), &json!(base + 4 * HOUR), &json!(5)));
    c.tick(base + 5 * HOUR + 59_999);
    let latest = c.items("job").remove(0);
    assert_eq!(latest.int("scheduledFor"), base + 5 * HOUR);
    c.tick(base + 6 * HOUR + 60_000);
    let rows = recent();
    assert_eq!(rows.iter().map(|row| row["count"].as_i64().unwrap()).collect::<Vec<_>>(), [1, 5]);
    assert_eq!(rows[0]["preceding"], latest.id.as_str());
    assert_eq!(c.items("job").len(), 1);
}

#[test]
fn a_run_by_hand_leaves_an_open_question_and_retries_run_one_at_a_time() {
    let c = Run::new();
    let item = c.create(json!({"prompt": "/page Notes"}));
    let first = c.does("schedule.run", &item, json!({}));
    denied(422, c.try_act("schedule.run", OWNER, rev(&first)));
    let question = c.finish(first.text("last"));
    assert_eq!(question.text("wait"), "question");
    let again = c.does("schedule.run", &first, json!({}));
    let completed = c.finish(again.text("last"));
    assert_eq!(completed.text("trigger"), "Run now");
    assert_ne!(question.id, completed.id);
    let dismissed = c.does("job.respond", &completed, json!({"choice": "deny"}));
    let retry = c.entry(&c.act("job.retry", json!({"id": dismissed.id})));
    assert_eq!(c.get(&item.id).text("last"), retry.id);
    assert_eq!(retry.text("trigger"), "Retry");
    denied(422, c.try_act("job.retry", OWNER, json!({"id": dismissed.id})));
    c.act("job.stop", rev(&c.get(&retry.id)));
    c.tick(item.int("next"));
    assert!(c.get(&item.id).text("reason").contains("answer"));
    assert_eq!(c.get(&question.id).text("status"), "waiting");
    assert_eq!(c.items("job").len(), 3);
    c.does("job.respond", &c.get(&question.id), json!({"choice": "deny"}));
    c.tick(c.get(&item.id).int("next"));
    assert!(!c.get(&item.id).has("reason"));
    assert_eq!(c.items("job").len(), 4);
}

#[test]
fn weekends_impossible_times_and_an_extra_review() {
    let c = Run::new();
    let item = c.create(json!({"skipWeekends": true, "frequency": "Daily", "at": "07:00"}));
    assert_eq!(upcoming(&item.data, at(2026, 7, 17, 7, 0)), at(2026, 7, 20, 7, 0));
    for wrong in [
        json!({"skipWeekends": true, "frequency": "Weekdays", "days": [5, 6]}),
        json!({"skipWeekends": true, "frequency": "Once", "onDate": "2030-01-06"}),
        json!({"frequency": "Weekdays", "days": []}),
        json!({"frequency": "Weekdays", "days": [7]}),
        json!({"frequency": "Once", "onDate": "2020-01-06"}),
        json!({"frequency": "Once", "onDate": "2030-02-30"}),
        json!({"at": "24:00"}),
        json!({"at": "18:00", "endHour": 9}),
        json!({"interval": 5}),
        json!({"zone": "Mars/Base"}),
    ] {
        let refused = c.try_act("schedule.save", OWNER, c.spec(wrong.clone()));
        assert_eq!(refused.map_err(|error: Error| error.status), Err(422), "{wrong}");
    }
    c.act("agent.change", edit(&c.lead, json!({"changes": {"permission": "Just do it"}})));
    let item = c.create(json!({"prompt": "/page Review | Review me", "ask": true}));
    let started = c.does("schedule.run", &item, json!({}));
    assert_eq!(c.finish(started.text("last")).text("wait"), "approval");
    assert!(c.items("artifact").is_empty());
}

#[test]
fn a_shared_schedule_shows_its_plan_and_nothing_else() {
    let c = Run::new();
    c.join(OTHER, "member");
    let private = c.create(json!({"prompt": "/page Personal | Check this"}));
    c.tick(private.int("next") + HOUR);
    let full = c.get(&private.id);
    let plan = |actor| c.open(actor, calendar).unwrap();
    denied(404, c.shown(OTHER, &private));
    let item = c.does("schedule.options", &full, json!({"shared": true, "notify": false}));
    let shared = c.shown(OTHER, &item).unwrap();
    assert_eq!((&shared["scope"], &shared["prompt"], &shared["summary"]), (&json!("workspace"), item.get("prompt"), &json!(true)));
    assert!(["gaps", "thread", "notify"].iter().all(|key| shared.get(key).is_none()));
    assert!(!shared["occurrences"].as_array().unwrap().is_empty());
    assert!(plan(OTHER).contains(item.text("name")));
    for hidden in ["last", "thread", "agent"] {
        assert!(!item.text(hidden).is_empty() && !shared.to_string().contains(item.text(hidden)), "{hidden}");
    }
    let gap = c.shown(OWNER, &item).unwrap()["gaps"][0]["id"].as_i64().unwrap();
    denied(403, c.open(OTHER, |ctx| schedule_log::page(ctx, &item.id, gap, 0)));
    for (op, more) in [
        ("schedule.run", json!({})),
        ("schedule.options", json!({"notify": true})),
        ("schedule.delete", json!({})),
        ("schedule.enable", json!({"enabled": false})),
    ] {
        denied(403, c.try_act(op, OTHER, edit(&item, more)));
    }
    let item = c.does("schedule.options", &item, json!({"shared": false}));
    denied(404, c.shown(OTHER, &item));
    assert!(!plan(OTHER).contains(item.text("name")));
}

#[test]
fn a_room_schedule_follows_the_lead_and_a_missing_owner_stops_nobody_else() {
    let c = Run::new();
    c.join(OTHER, "member");
    let (a, b) = (c.hire("Writer", json!({"scope": "workspace"})), c.hire("Reviewer", json!({"scope": "workspace"})));
    let (room, _) = c.room(OWNER, "Editorial", &a, &[OTHER]);
    let set = |fields: Value| {
        c.open(OWNER, |ctx| {
            let mut room = ctx.find(&room.id)?;
            room.update(fields);
            ctx.save(&mut room)
        })
        .unwrap();
    };
    set(json!({"agents": [a.id, b.id]}));
    let wanted = json!({"agent": b.id, "room": room.id, "leadJob": true});
    denied(422, c.try_act("schedule.save", OWNER, c.spec(wanted)));
    let plan = c.create(json!({"agent": a.id, "room": room.id, "leadJob": true}));
    assert!(!plan.has("notify"));
    denied(422, c.try_act("schedule.options", OWNER, edit(&plan, json!({"shared": true}))));
    assert_eq!(c.try_get(OTHER, &plan.id).unwrap().text("thread"), plan.text("thread"));
    set(json!({"lead": b.id}));
    denied(422, c.try_act("schedule.run", OWNER, rev(&plan)));
    c.tick(plan.int("next"));
    let plan = c.get(&plan.id);
    assert!(!plan.has("enabled") && plan.text("reason").contains("lead changed"));
    denied(422, c.try_act("schedule.enable", OWNER, edit(&plan, json!({"enabled": true}))));
    let normal = c.create(json!({}));
    let old = c.act_as(OTHER, "schedule.save", c.spec(json!({"room": room.id, "agent": b.id, "name": "Old"})));
    c.store.write(|db| Ok(db.execute("DELETE FROM members WHERE address=?", [OTHER])?)).unwrap();
    c.tick(normal.int("next"));
    assert!(!c.get(old["id"].as_str().unwrap()).has("enabled"));
    assert!(c.get(&normal.id).has("last"));
}

#[test]
fn a_calendar_file_keeps_text_in_its_place() {
    let c = Run::new();
    let name = format!("Plan, review; done {}", "é".repeat(60));
    c.create(json!({"frequency": "Daily", "name": name}));
    let text = c.open(OWNER, calendar).unwrap();
    assert!(text.lines().all(|line| line.len() <= 75), "{text}");
    assert!(text.replace("\r\n ", "").contains("SUMMARY:Plan\\, review\\; done é"));
    assert_eq!(text.matches("BEGIN:VEVENT").count(), 60);
}
