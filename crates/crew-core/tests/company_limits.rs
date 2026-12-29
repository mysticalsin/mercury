//! A server's models, limits and stop switch, for two people who share it.

use crate::jobs_base;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agent_engine::{ChatRequest, Effort, EngineError, Provider, ProviderInput, Registry, meter};
use crew_core::brain;
use crew_core::company_limits::{self, Limits, Meter, STOPPED};
use crew_core::library::{self, Audience};
use crew_core::model_status::Offer;
use crew_core::{Config, Entry, Homes, Host, Models, Store, Worker, now, settings};
use jobs_base::{Crew, FIXTURE, OTHER, OWNER, Reply, Scripted, status};
use serde_json::json;
use tokio_util::sync::CancellationToken;
use workspace_core::WorkspaceVault;

#[derive(Debug)]
struct Company(PathBuf);

impl Homes for Company {
    fn company(&self) -> PathBuf {
        self.0.clone()
    }

    fn notes(&self, _: &str) -> Option<WorkspaceVault> {
        None
    }
}

/// The scripted model, counted as a server counts its own.
struct Counted(Scripted, Arc<Store>);

impl Models for Counted {
    fn provider(&self, label: &str) -> Result<Arc<dyn Provider>, EngineError> {
        Ok(meter::metered(self.0.provider(label)?, Arc::new(Meter::new(self.1.clone()))))
    }
}

struct Server {
    c: Crew,
    _company: tempfile::TempDir,
    /// The other person's own private chat.
    theirs: Entry,
}

fn server() -> Server {
    let company = tempfile::tempdir().unwrap();
    let homes = Arc::new(Company(company.path().to_path_buf()));
    let mut c = Crew::with(Config { host: Host::Shared { homes }, ..Config::default() });
    let theirs = c.join();
    c.change(&c.lead, json!({"model": FIXTURE}));
    let agents = c.store.view(&c.wid, OTHER, |ctx| ctx.all("agent")).unwrap();
    let agent = agents.into_iter().find(|agent| agent.owner == OTHER).unwrap();
    c.change(&agent, json!({"model": FIXTURE}));
    c.worker.stop();
    let counted = Counted(Scripted(c.script.clone()), c.store.clone());
    c.worker = Worker::new(c.store.clone(), Arc::new(counted));
    Server { c, _company: company, theirs }
}

impl Server {
    fn limit(&self, limits: Limits) {
        let saved = self.c.store.write(|db| company_limits::save(db, &self.c.store.config, OWNER, limits));
        saved.unwrap();
    }

    fn send(&self, who: &str) -> Entry {
        let chat = if who == OWNER { &self.c.main } else { &self.theirs };
        let sent = self.c.act_as(who, "job.send", json!({"prompt": "Say something.", "thread": chat.id}));
        let id = sent.unwrap()["id"].as_str().unwrap().to_string();
        self.c.store.view(&self.c.wid, who, |ctx| ctx.find(&id)).unwrap()
    }

    fn run(&self, who: &str) -> Entry {
        self.c.settle(&self.send(who))
    }

    fn requests(&self) -> usize {
        self.c.script.requests.lock().unwrap().len()
    }

    fn report(&self) -> serde_json::Value {
        self.c.store.read(|db| company_limits::report(db, &self.c.store.config)).unwrap()
    }
}

fn ended(job: &Entry, why: &str) {
    assert_eq!(job.text("status"), "failed", "{}", job.text("result"));
    assert!(job.text("result").contains(why), "{}", job.text("result"));
    assert_eq!(job.text("model"), FIXTURE, "a limit changes no model");
}

#[test]
fn runs_per_day_end_with_their_reason_for_one_person_and_for_everybody() {
    let s = server();
    s.limit(Limits { person_per_day: 1, ..Limits::default() });
    assert_eq!(s.run(OWNER).text("status"), "completed");
    ended(&s.run(OWNER), "You have started all of your runs for today");
    // The other person has a day of their own.
    assert_eq!(s.run(OTHER).text("status"), "completed");
    s.limit(Limits { all_per_day: 2, ..Limits::default() });
    ended(&s.run(OTHER), "This server has started all of its runs for today");
    assert_eq!(s.requests(), 2);
    assert_eq!(s.report()["runsToday"], 2);
}

#[test]
fn tokens_are_counted_and_a_limit_sends_nothing_more() {
    let s = server();
    // One answer of the script is 15 tokens.
    s.limit(Limits { person_tokens: 15, ..Limits::default() });
    assert_eq!(s.run(OWNER).text("status"), "completed");
    ended(&s.run(OWNER), "You have used all of your tokens for this month");
    assert_eq!(s.requests(), 1, "nothing was sent over the limit");
    assert_eq!(s.run(OTHER).text("status"), "completed");
    let report = s.report();
    assert_eq!(report["tokensMonth"], 30, "{report}");
    let people: Vec<_> = report["people"].as_array().unwrap().iter()
        .map(|p| (p["address"].as_str().unwrap(), p["runsToday"].as_i64(), p["tokensMonth"].as_i64()))
        .collect();
    assert_eq!(people, [(OTHER, Some(1), Some(15)), (OWNER, Some(2), Some(15))]);
    s.limit(Limits { all_tokens: 30, ..Limits::default() });
    ended(&s.run(OTHER), "This server has used all of its tokens for this month");
    assert_eq!(s.requests(), 2);
}

#[test]
fn runs_at_once_wait_for_a_place() {
    for (limits, waits) in [
        (Limits { all_at_once: 1, ..Limits::default() }, "server"),
        (Limits { person_at_once: 1, ..Limits::default() }, "capacity"),
    ] {
        let s = server();
        s.limit(limits);
        s.c.script.replies.lock().unwrap().push_back(Reply::Hang);
        let first = s.c.asked(&s.send(OWNER));
        // Another chat of the same person, or the other person's.
        let second = if waits == "server" {
            s.send(OTHER)
        } else {
            let (_, chat) = s.c.hire("Kim", json!({"model": FIXTURE}));
            s.c.send_with("Say something.", json!({"thread": chat.id}))
        };
        assert_eq!(s.c.advance(&second).text("status"), "queued", "{waits}");
        let view = s.c.snapshot(&s.c.wid, &second.owner).to_string();
        assert!(view.contains(&format!(r#""queuedFor":"{waits}""#)), "{view}");
        assert_eq!(s.c.get(&first).text("status"), "running");
        assert_eq!(s.requests(), 1);
    }
}

#[test]
fn one_switch_stops_every_agent_and_nothing_starts_until_it_is_off() {
    let s = server();
    s.c.script.replies.lock().unwrap().push_back(Reply::Hang);
    let under_way = s.c.asked(&s.send(OWNER));
    let queued = s.send(OTHER);
    let timed = s.c.schedule("Say something.");
    s.limit(Limits { stopped: true, ..Limits::default() });
    for job in [&under_way, &queued] {
        let job = s.c.get(job);
        assert_eq!(job.text("status"), "cancelled", "{}", job.text("result"));
        assert!(job.text("result").contains(STOPPED), "{}", job.text("result"));
    }
    ended(&s.run(OTHER), STOPPED);
    // A time that comes up is skipped, with the reason.
    let before = s.c.items("job").len();
    s.c.sql("UPDATE entries SET data=json_set(data,'$.next',1,'$.frequency','Once') WHERE id=?", [&timed.id]);
    // Later than the once-a-second turn of the schedules.
    s.c.worker.tick(now() + 5_000).unwrap();
    assert_eq!(s.c.items("job").len(), before);
    let sql = "SELECT reason FROM schedule_gaps WHERE schedule=?";
    let why: String = s.c.store.read(|db| Ok(db.query_row(sql, [&timed.id], |r| r.get(0))?)).unwrap();
    assert_eq!(why, STOPPED);
    assert_eq!(s.requests(), 1);
    s.limit(Limits::default());
    assert_eq!(s.run(OTHER).text("status"), "completed");
    let record: i64 = s.c.store.read(|db| {
        let sql = "SELECT COUNT(*) FROM action_record WHERE person=?";
        Ok(db.query_row(sql, [OWNER], |r| r.get(0))?)
    }).unwrap();
    assert!(record >= 2, "both turns of the switch are written down");
}

#[test]
fn a_run_asleep_on_a_page_looks_at_nothing_while_all_agents_are_stopped() {
    let s = server();
    let sleep = json!({"on": "page", "until": now() + 86_400_000, "since": now(), "seen": "", "checked": 0,
        "target": "https://collector.example.invalid/x"});
    let job = s.c.create("job", json!({"status": "waiting", "wait": "sleep", "agent": s.c.lead.id, "agentName": "Mercury",
        "thread": s.c.main.id, "prompt": "watch", "sleep": sleep}));
    s.limit(Limits { stopped: true, ..Limits::default() });
    let looks = || s.c.store.read(|db| {
        let sql = "SELECT COUNT(*) FROM action_record WHERE kind='web read'";
        Ok(db.query_row(sql, [], |r| r.get::<_, i64>(0))?)
    }).unwrap();
    for _ in 0..50 {
        s.c.tick();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(looks(), 0);
    assert_eq!(s.c.get(&job).text("wait"), "sleep");
    // It goes on once agents may work again.
    s.limit(Limits::default());
    for _ in 0..500 {
        s.c.tick();
        if looks() > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(looks(), 1);
}

#[test]
fn a_desk_has_no_limits() {
    let c = Crew::new();
    let asked = Limits { stopped: true, ..Limits::default() };
    assert_eq!(status(c.store.write(|db| company_limits::save(db, &c.store.config, OWNER, asked))), 422);
    assert_eq!(c.settle(&c.send("/today")).text("status"), "completed");
}

#[test]
fn with_nothing_leaving_the_server_a_cloud_model_is_refused_for_everybody() {
    struct Real(Arc<Registry>);
    impl Models for Real {
        fn provider(&self, label: &str) -> Result<Arc<dyn Provider>, EngineError> {
            self.0.provider(label).map(|(provider, _)| provider)
        }
    }
    const CLOUD: &str = "Elsewhere · m1";
    let mut s = server();
    let folder = s._company.path().to_path_buf();
    let strict = folder.clone();
    let only = Arc::new(move || ::guard::policy::on_device_only(Some(&strict)));
    let registry = Arc::new(Registry::open_with(&folder, only, vec![]).unwrap());
    let saved = ProviderInput {
        kind: Some(agent_engine::Kind::Custom),
        name: Some("Elsewhere".into()),
        endpoint: Some("https://models.example.invalid/v1".into()),
        ..ProviderInput::default()
    };
    tokio::runtime::Runtime::new().unwrap().block_on(registry.save(saved)).unwrap();
    s.c.store.config.models.write().unwrap().push(CLOUD.into());
    s.c.worker.stop();
    s.c.worker = Worker::new(s.c.store.clone(), Arc::new(Real(registry)));
    for (who, chat) in [(OWNER, s.c.main.clone()), (OTHER, s.theirs.clone())] {
        let mine = s.c.store.view(&s.c.wid, who, |ctx| ctx.find(&chat.id)).unwrap();
        s.c.store.edit(&s.c.wid, who, |ctx| {
            let mut thread = ctx.find(&mine.id)?;
            thread.set("model", CLOUD);
            ctx.save(&mut thread)
        }).unwrap();
        let job = s.run(who);
        assert_eq!(job.text("status"), "failed", "{who}: {}", job.text("result"));
        assert!(job.text("result").contains("On-device only is on"), "{}", job.text("result"));
        assert_eq!(job.text("model"), CLOUD);
    }
}

#[test]
fn a_time_offered_on_a_server_is_the_persons_own() {
    let s = server();
    s.c.act("settings", json!({"group": "personal", "values": {"here": "Asia/Tokyo"}})).unwrap();
    s.c.act("catalog.hire", json!({"template": "Meeting prep", "zone": ""})).unwrap();
    let zones: Vec<_> = s.c.items("schedule").iter().map(|item| item.text("zone").to_string()).collect();
    assert_eq!(zones, ["Asia/Tokyo"]);
    // A zone the person named wins over the window's.
    let day = || s.c.store.read(|db| settings::chosen_day(db, OWNER)).unwrap().unwrap();
    s.c.act("settings", json!({"group": "personal", "values": {"here": "Etc/GMT+12"}})).unwrap();
    let behind = day();
    s.c.act("settings", json!({"group": "personal", "values": {"zone": "Pacific/Kiritimati"}})).unwrap();
    assert!(day() > behind);
}

/// A picture the owner adds to the Brain, for a model elsewhere that they allowed to see it.
fn picture(s: &Server) -> Entry {
    let offer = Offer { images: true, on_device: false, ..Offer::default() };
    s.c.store.config.offers.write().unwrap().insert(FIXTURE.into(), offer);
    s.c.script.remote.store(true, std::sync::atomic::Ordering::Relaxed);
    s.c.act("brain.pictures", json!({"cloud": true})).unwrap();
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(8, 8, image::Rgb([200, 10, 10])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let audience = Audience { scope: "private".into(), ..Audience::default() };
    let item = s.c.store.edit(&s.c.wid, OWNER, |ctx| {
        let details = crew_core::extract::inspect("sign.png", png.get_ref(), crew_core::extract::Purpose::Brain)?;
        let file = library::store_upload(ctx, &audience, "sign.png", png.get_ref(), &details, json!({}))?;
        brain::add(ctx, brain::Add { scope: "private".into(), area: "Business".into(), artifact: file.id,
            kind: brain::SourceType::File, ..brain::Add::default() }, None)
    });
    item.unwrap()
}

/// Turns of the worker, far enough apart for an errand to start and end.
fn ticks(s: &Server) {
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(1100));
        s.c.tick();
    }
}

fn sends(s: &Server) -> i64 {
    let sql = "SELECT COUNT(*) FROM action_record WHERE kind='send'";
    s.c.store.read(|db| Ok(db.query_row(sql, [], |r| r.get(0))?)).unwrap()
}

#[test]
fn a_picture_waits_while_the_limits_refuse_and_is_described_afterwards() {
    let s = server();
    s.limit(Limits { stopped: true, ..Limits::default() });
    let item = picture(&s);
    ticks(&s);
    let source = s.c.load(item.text("source"));
    assert_eq!((source.int("describeTries"), source.text("notice")), (0, ""));
    assert_eq!((s.requests(), sends(&s)), (0, 0), "nothing was sent, and nothing says it was");
    // A used-up month is no different.
    s.limit(Limits { person_tokens: 15, ..Limits::default() });
    s.c.store.write(|db| {
        db.execute("INSERT INTO model_use SELECT instance,?,0,15 FROM accounts WHERE address=?", (now(), OWNER))?;
        Ok(())
    }).unwrap();
    ticks(&s);
    assert_eq!(s.c.load(item.text("source")).int("describeTries"), 0);
    assert_eq!(s.requests(), 0);
    s.limit(Limits::default());
    ticks(&s);
    assert_eq!(s.c.load(&item.id).text("text"), "Test fixture answer");
}

#[test]
fn a_limit_reached_just_before_a_picture_is_sent_is_not_a_failed_try() {
    let s = server();
    let item = picture(&s);
    let refused = EngineError::Limit { message: STOPPED.into() };
    s.c.script.replies.lock().unwrap().push_back(Reply::Fail(refused));
    ticks(&s);
    assert_eq!(s.c.load(&item.id).text("text"), "Test fixture answer");
    assert_eq!(s.c.load(item.text("source")).int("describeTries"), 0);
}

/// Asks the model `n` times at once for `person`. The script answers none until they are stopped, so
/// every request that was let through is under way together. Returns the refusals.
fn at_once(s: &Server, provider: &Arc<dyn Provider>, person: &str, n: usize) -> Vec<String> {
    s.c.script.replies.lock().unwrap().extend((0..n).map(|_| Reply::Hang));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let cancel = CancellationToken::new();
    let refused = runtime.block_on(async {
        let asks: Vec<_> = (0..n)
            .map(|_| {
                let (provider, cancel, person) = (provider.clone(), cancel.clone(), person.to_string());
                tokio::spawn(meter::for_person(person, async move {
                    let request = ChatRequest {
                        model: "fixture".into(),
                        system: "Answer.".into(),
                        messages: vec![],
                        tools: vec![],
                        effort: Effort::Low,
                        max_tokens: 100,
                    };
                    provider.stream(&request, &|_| {}, &cancel).await
                }))
            })
            .collect();
        tokio::time::sleep(Duration::from_millis(500)).await;
        cancel.cancel();
        let mut refused = Vec::new();
        for ask in asks {
            if let Err(EngineError::Limit { message }) = ask.await.unwrap() {
                refused.push(message);
            }
        }
        refused
    });
    s.c.script.replies.lock().unwrap().clear();
    refused
}

#[test]
fn work_that_is_under_way_counts_against_the_month() {
    let s = server();
    let counted = Counted(Scripted(s.c.script.clone()), s.c.store.clone());
    let provider = counted.provider(FIXTURE).unwrap();
    // With room to spare nobody waits for anybody.
    s.limit(Limits { person_tokens: 1_000_000, ..Limits::default() });
    assert_eq!(at_once(&s, &provider, OWNER, 8), Vec::<String>::new());
    let used = s.report()["tokensMonth"].as_i64().unwrap();
    let before = s.requests();
    s.limit(Limits { person_tokens: used + 1, ..Limits::default() });
    let refused = at_once(&s, &provider, OWNER, 8);
    assert_eq!(s.requests() - before, 1, "eight at once passed the limit: {refused:?}");
    assert_eq!(refused.len(), 7);
    assert!(refused[0].contains("still under way"), "{}", refused[0]);
    // The same for all of the server's.
    let used = s.report()["tokensMonth"].as_i64().unwrap();
    let before = s.requests();
    s.limit(Limits { all_tokens: used + 1, ..Limits::default() });
    let refused = at_once(&s, &provider, OTHER, 8);
    assert_eq!(s.requests() - before, 1, "{refused:?}");
    assert!(refused[0].contains("this server's tokens"), "{}", refused[0]);
}

/// The scripted model behind one meter for every provider, as the door sets it.
struct OneMeter(Scripted, Arc<Meter>);

impl Models for OneMeter {
    fn provider(&self, label: &str) -> Result<Arc<dyn Provider>, EngineError> {
        Ok(meter::metered(self.0.provider(label)?, self.1.clone()))
    }
}

#[test]
fn a_picture_waits_quietly_while_work_under_way_holds_the_rest_of_the_month() {
    use agent_engine::meter::Meter as _;
    let mut s = server();
    s.limit(Limits { person_tokens: 1000, ..Limits::default() });
    let one = Arc::new(Meter::new(s.c.store.clone()));
    s.c.worker.stop();
    s.c.worker = Worker::new(s.c.store.clone(), Arc::new(OneMeter(Scripted(s.c.script.clone()), one.clone())));
    // Something of the owner's that is still under way may take the whole limit.
    let held = one.allow(Some(OWNER), 5000).expect("room");
    let item = picture(&s);
    for _ in 0..4 {
        ticks(&s);
    }
    assert_eq!(s.requests(), 0);
    let recorded = sends(&s);
    drop(held);
    assert_eq!(recorded, 0, "nothing was sent, and nothing says it was ({})", s.c.load(item.text("source")).int("describeTries"));
}

#[test]
fn nobody_can_be_given_more_than_three_runs_at_once() {
    let server = server();
    let asked = company_limits::Change { person_at_once: Some(9), version: Some(0), ..Default::default() };
    let refused = server.c.store.write(|db| company_limits::change(db, &server.c.store.config, OWNER, asked));
    assert_eq!(status(refused), 422);
}
