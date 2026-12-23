use crew_core::{Entry, now};
use serde_json::{Value, json};

use crate::case::{OTHER, OWNER};
use crate::run::{Team, edit, rev};

struct Standing {
    team: Team,
    spec: Value,
    knowledge: Entry,
}

impl std::ops::Deref for Standing {
    type Target = Team;
    fn deref(&self) -> &Team {
        &self.team
    }
}

impl Standing {
    fn new() -> Self {
        let team = Team::new();
        let spec = json!({"workers": [team.doer.id, team.leader.id], "reviewer": team.reviewer.id, "parallel": 2});
        let knowledge = team.does(OWNER, "brain.add", json!({"scope": "workspace", "text": "Ridge trail is open. Bring water."}));
        team.act("brain.add", json!({"text": "Private ridge account."}));
        team.act(
            "brain.add",
            json!({"scope": "room", "room": team.room.id, "agent": team.doer.id,
                "text": "Only the analyst may read the ridge password."}),
        );
        Self { team, spec, knowledge }
    }

    fn proposal(&self, version: i64, more: Value) -> Value {
        let mut data = json!({"room": self.room.id, "revision": version});
        data.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        data
    }

    fn propose(&self, version: i64, more: Value) -> Entry {
        self.does(OWNER, "workflow.propose", self.proposal(version, more))
    }

    fn decide(&self, plan: &Entry) -> Entry {
        self.does(OWNER, "workflow.decide", edit(plan, json!({"accept": true})))
    }

    fn start(&self, spec: Value) -> Entry {
        self.decide(&self.propose(0, json!({ "spec": spec })))
    }

    fn work(&self, actor: &str, prompt: &str) -> Entry {
        self.send(actor, &self.thread, prompt)
    }

    fn statuses(&self) -> Vec<String> {
        self.items("job").iter().map(|j| j.text("status").to_string()).collect()
    }
}

#[test]
fn proposals_versions_pause_restore_and_stale_decisions() {
    let mut work = Standing::new();
    let spec = work.spec.clone();
    work.fails(403, OTHER, "workflow.propose", work.proposal(0, json!({ "spec": spec })));
    let mut bad = spec.clone();
    bad["reviewer"] = work.doer.id.as_str().into();
    work.fails(422, OWNER, "workflow.propose", work.proposal(0, json!({ "spec": bad })));
    let proposal = work.propose(0, json!({ "spec": spec }));
    assert!(work.items("workflow").is_empty());
    assert_eq!(work.needs(OWNER), std::slice::from_ref(&proposal.id));
    assert!(work.needs(OTHER).is_empty());
    work.fails(403, OTHER, "workflow.decide", edit(&proposal, json!({"accept": true})));
    work.team.change(json!({"name": "Study 2"}));
    work.fails(422, OWNER, "workflow.decide", edit(&proposal, json!({"accept": true})));
    work.act("workflow.decide", edit(&proposal, json!({"accept": false})));
    let first = work.start(spec.clone());
    let mut slower = spec.clone();
    slower["parallel"] = 1.into();
    let second = work.decide(&work.propose(first.version, json!({ "spec": slower })));
    assert_eq!(second.get("spec")["parallel"], 1);
    work.fails(403, OTHER, "workflow.pause", rev(&second));
    let paused = work.does(OWNER, "workflow.pause", rev(&second));
    assert!(paused.has("paused"));
    assert_eq!(work.advance(&work.work(OWNER, "/work Ridge")).text("status"), "failed");
    let older = work.decide(&work.propose(paused.version, json!({"restore": first.get("revision")})));
    assert!(older.has("paused"));
    assert_eq!(older.get("spec")["parallel"], 2);
    let active = work.decide(&work.propose(older.version, json!({"resume": true})));
    assert_eq!(active.int("number"), 4);
    assert!(!active.has("paused"));
    assert_eq!(work.items_as(OTHER, "workflowVersion").len(), 4);
}

#[test]
fn two_parallel_cards_are_reviewed_and_saved_only_after_a_person_approves() {
    let mut work = Standing::new();
    let mut spec = work.spec.clone();
    spec["delivery"] = "Review a page".into();
    let flow = work.start(spec);
    let job = work.work(OWNER, "/work Ridge\nWater");
    let job = work.ticks(&job, 3);
    assert_eq!(job.text("phase"), "coordinate", "{}", job.text("result"));
    for card in job.items("cards") {
        let child = work.get(card["work"].as_str().unwrap());
        assert_eq!(child.text("status"), "queued");
        assert_eq!(child.text("permission"), "Read only");
    }
    work.act("workflow.pause", rev(&flow));
    work.team.run.restart();
    let proposal = work.ticks(&job, 8);
    assert_eq!(proposal.text("wait"), "approval", "{}", proposal.text("result"));
    assert!(work.items("artifact").is_empty());
    let text = proposal.get("proposal")["text"].as_str().unwrap().to_string();
    assert!(text.contains("Verbatim check"));
    assert!(!text.contains("Private ridge") && !text.contains("password"));
    for card in proposal.items("cards") {
        let (done, review) =
            (work.get(card["work"].as_str().unwrap()), work.get(card["review"].as_str().unwrap()));
        assert_ne!(done.text("agent"), review.text("agent"));
        assert_eq!(done.text("parentJob"), job.id);
        assert_eq!((done.text("status"), review.text("status")), ("completed", "completed"));
    }
    work.respond(OWNER, &proposal, "approve", json!({}));
    work.team.run.restart();
    let done = work.advance(&job);
    assert_eq!(done.text("status"), "completed", "{}", done.text("result"));
    let pages = work.items_as(OTHER, "artifact");
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].text("room"), work.room.id);
    assert_eq!(pages[0].text("text"), text);
}

#[test]
fn stopping_cascades_to_cards_and_a_withdrawn_source_stops_the_write() {
    let work = Standing::new();
    let mut spec = work.spec.clone();
    spec["delivery"] = "Review a page".into();
    work.start(spec);
    let job = work.ticks(&work.work(OWNER, "/work Ridge\nRidge two"), 3);
    work.act("job.stop", rev(&job));
    assert!(work.statuses().iter().all(|s| s == "cancelled"), "{:?}", work.statuses());
    let retry = work.does(OWNER, "job.retry", json!({"id": job.id}));
    let another = work.ticks(&retry, 14);
    assert_eq!(another.text("wait"), "approval", "{}", another.text("result"));
    let child = another.items("cards")[0]["work"].as_str().unwrap().to_string();
    let message = work.fails(422, OWNER, "job.retry", json!({"id": child}));
    assert_eq!(message, "Retry the whole workflow from the lead’s receipt.");
    work.respond(OWNER, &another, "approve", json!({}));
    let source = work.get(work.knowledge.text("source"));
    work.act("source.toggle", edit(&source, json!({"enabled": false})));
    assert_eq!(work.advance(&another).text("status"), "failed");
    assert!(work.items("artifact").is_empty());
}

#[test]
fn removing_a_member_stops_their_cards_and_a_pause_skips_the_schedule() {
    let work = Standing::new();
    let flow = work.start(work.spec.clone());
    let job = work.work(OTHER, "/work Ridge");
    work.respond(OWNER, &job, "approve", json!({}));
    work.ticks(&job, 3);
    work.act("people.remove", json!({"address": OTHER}));
    let left = work.open(OWNER, |ctx| {
        let mut statement = ctx.db.prepare("SELECT json_extract(data,'$.status') FROM entries WHERE kind='job'")?;
        Ok(statement.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?)
    });
    let left = left.unwrap();
    assert!(left.len() > 1 && left.iter().all(|s| s == "cancelled"), "{left:?}");
    let schedule = work.does(
        OWNER,
        "schedule.save",
        json!({"agent": work.leader.id, "room": work.room.id, "name": "Weekly", "prompt": "/work Ridge",
            "at": "14:00"}),
    );
    let current = work.fresh(&flow);
    work.act("workflow.pause", rev(&current));
    work.worker.tick(schedule.int("next").max(now())).unwrap();
    let updated = work.fresh(&schedule);
    assert_eq!(updated.int("skipped"), 1);
    assert!(!updated.has("last"));
}

#[test]
fn a_card_without_shared_evidence_is_an_explicit_failure() {
    let work = Standing::new();
    work.start(work.spec.clone());
    let job = work.ticks(&work.work(OWNER, "/work Nonexistent"), 14);
    assert_eq!(job.text("status"), "failed", "{}", job.text("phase"));
    let card = work.get(job.items("cards")[0]["work"].as_str().unwrap());
    assert!(card.text("result").contains("No shared evidence"), "{}", card.text("result"));
    assert!(work.items("artifact").is_empty());
}

#[test]
fn work_without_cards_asks_what_to_do_and_accepts_the_answer() {
    let work = Standing::new();
    work.start(work.spec.clone());
    let asked = work.advance(&work.work(OWNER, "/work"));
    assert_eq!(asked.text("wait"), "question");
    work.respond(OWNER, &asked, "answer", json!({"text": "Ridge"}));
    let done = work.ticks(&asked, 10);
    assert_eq!(done.text("status"), "completed", "{}", done.text("result"));
    assert!(done.text("result").contains("Ridge") && done.text("result").contains("Review"));
}
