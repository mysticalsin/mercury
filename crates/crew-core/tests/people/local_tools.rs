//! Reviewed tool calls are local, deliberately initiated and never automatic.

use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

use agent_engine::{EngineError, Provider};
use crew_core::local_tools::{Connect, Listing, catalog};
use crew_core::{Config, Entry, Models, Result, Worker, now, tool_protocol};
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, config, denied, edit, rev};
use crate::mcp_fixture::{Service, service};

struct NoModels;

impl Models for NoModels {
    fn provider(&self, _: &str) -> std::result::Result<Arc<dyn Provider>, EngineError> {
        Err(EngineError::Unreachable { provider: "none".into() })
    }
}

struct Tools {
    case: Case,
    service: Service,
    worker: Arc<Worker>,
    runtime: tokio::runtime::Runtime,
}

impl Tools {
    fn new() -> Self {
        let service = service();
        let case = Case::with(Config { user: OWNER.into(), tool_urls: vec![service.url.clone()], ..config() });
        let worker = Worker::new(case.store.clone(), Arc::new(NoModels));
        let runtime = tokio::runtime::Runtime::new().unwrap();
        Self { case, service, worker, runtime }
    }

    fn read(&self, actor: &str, listing: Listing) -> Result<Entry> {
        let case = &self.case;
        self.runtime.block_on(catalog(case.store.clone(), case.wid.clone(), actor.into(), listing))
    }

    fn connect(&self, name: &str, url: &str) -> Result<Entry> {
        self.read(OWNER, Listing::Connect(serde_json::from_value::<Connect>(json!({"name": name, "url": url})).unwrap()))
    }

    fn refresh(&self, server: &Entry) -> Entry {
        self.read(OWNER, Listing::Refresh { id: server.id.clone(), version: server.version }).unwrap()
    }

    fn enable(&self) -> Entry {
        let server = self.connect("Directory", &self.service.url).unwrap();
        assert!(server.strings("enabled").is_empty());
        let usable: Vec<bool> = server.items("tools").iter().map(|t| t["unavailable"] == "").collect();
        assert_eq!(usable, [true, false, false]);
        let done = self.case.act("tool.switch", edit(&server, json!({"name": "directory", "enabled": true})));
        self.case.entry(&done)
    }

    fn review(&self, server: &Entry, thread: &str, arguments: Value) -> Result<Value> {
        let data = edit(server, json!({"name": "directory", "thread": thread, "arguments": arguments}));
        self.case.try_act("tool.review", OWNER, data)
    }

    fn prepare(&self, server: &Entry) -> Entry {
        let done = self.review(server, &self.case.main.id, json!({"topic": "returns"})).unwrap();
        self.case.entry(&done)
    }

    fn approve(&self, job: &Entry) -> Entry {
        let done = self.case.act("job.respond", edit(job, json!({"choice": "approve"})));
        self.case.entry(&done)
    }

    fn tick(&self) {
        self.worker.tick(now()).unwrap();
    }

    fn finish(&self, job: &Entry) -> Entry {
        for _ in 0..600 {
            self.tick();
            let item = self.case.get(&job.id);
            if !matches!(item.text("status"), "queued" | "running") {
                return item;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("Local test request did not finish.");
    }

    /// Start an approved job and stop inside the service's reply to `method`.
    fn held(&self, job: &Entry, method: &'static str) {
        *self.service.hold.lock().unwrap() = method;
        self.service.working.store(false, SeqCst);
        self.service.release.store(false, SeqCst);
        self.tick();
        self.tick();
        self.service.wait_until_held();
        assert_eq!(self.case.get(&job.id).text("status"), "running");
    }
}

#[test]
fn a_call_is_reviewed_denied_retried_and_sends_only_the_listed_arguments() {
    let t = Tools::new();
    let c = &t.case;
    c.act("brain.add", json!({"text": "Context marker"}));
    let today = c.entry(&c.act("job.send", json!({"thread": c.main.id, "prompt": "/today"})));
    t.finish(&today);
    let server = t.enable();
    let proposal = t.prepare(&server);
    assert_eq!((proposal.text("status"), proposal.text("wait")), ("waiting", "approval"));
    assert_eq!((proposal.text("model"), proposal.text("question")), ("Local tools", "Allow directory once?"));
    let shown = proposal.get("proposal")["text"].as_str().unwrap();
    assert_eq!(shown, format!("{}\ndirectory\n{{\n  \"topic\": \"returns\"\n}}", t.service.url));
    let other = edit(&proposal, json!({"choice": "edit", "name": "Unexpected", "text": "Different"}));
    assert_eq!(
        denied(422, c.try_act("job.respond", OWNER, other)),
        "Decline first and review a new tool request to change the arguments."
    );
    denied(422, c.try_act("job.redirect", OWNER, edit(&proposal, json!({"text": "/today"}))));
    c.act("job.respond", edit(&proposal, json!({"choice": "deny"})));
    denied(409, c.try_act("job.respond", OWNER, edit(&proposal, json!({"choice": "approve"}))));
    let retry = c.entry(&c.act("job.retry", json!({"id": proposal.id})));
    assert_eq!(retry.text("status"), "waiting");
    t.tick();
    assert!(t.service.calls().is_empty());
    t.approve(&retry);
    let saved = t.finish(&retry);
    assert_eq!(saved.text("status"), "completed", "{}", saved.text("result"));
    assert_eq!(saved.text("result"), "Directory result for returns");
    assert_eq!((saved.text("decision"), saved.text("retryOf")), ("approved", proposal.id.as_str()));
    assert_eq!(t.service.calls(), [json!({"name": "directory", "arguments": {"topic": "returns"}})]);
    let sent = serde_json::to_string(&*t.service.envelopes.lock().unwrap()).unwrap();
    for private in ["Context marker", &c.wid, &c.main.id, OWNER, "/today", c.lead.text("name")] {
        assert!(!sent.contains(private), "{private}");
    }
    let headers = t.service.headers.lock().unwrap();
    assert!(headers.iter().all(|h| h["accept-encoding"] == "identity" && !h.contains_key("cookie")));
    assert_eq!(headers.last().unwrap()["mcp-protocol-version"], "2025-06-18");
    drop(headers);
    let handoff = json!({"thread": c.main.id, "prompt": "use it", "handoff": saved.id});
    denied(422, c.try_act("job.send", OWNER, handoff));
    // A later turn does not carry the reply along.
    let next = c.entry(&c.act("job.send", json!({"thread": c.main.id, "prompt": "/today"})));
    let ids = c.open(OWNER, |ctx| {
        let mut job = ctx.get(&next.id, "job")?;
        crew_core::history::turns(ctx, &c.main, &mut job, &c.lead, None)?;
        Ok(job.strings("historyIds"))
    });
    assert!(!ids.unwrap().contains(&saved.id));
}

#[test]
fn fields_private_access_and_permission_are_checked_before_anything_is_sent() {
    let t = Tools::new();
    let c = &t.case;
    let server = t.enable();
    for arguments in [
        json!({}),
        json!({"topic": []}),
        json!({"topic": "", "count": 1}),
        json!({"topic": "a", "extra": 2}),
        json!({"topic": "a", "count": true}),
        json!({"topic": "a", "count": 6}),
        json!({"topic": "a", "format": "No"}),
    ] {
        denied(422, t.review(&server, &c.main.id, arguments));
    }
    for name in ["change", "online", "missing"] {
        denied(422, c.try_act("tool.switch", OWNER, edit(&server, json!({"name": name, "enabled": true}))));
    }
    c.join(OTHER, "member");
    denied(404, c.try_act("tool.disconnect", OTHER, rev(&server)));
    denied(403, t.read(OTHER, Listing::Connect(Connect { name: text("Mine"), url: url(&t.service.url) })));
    let (_, thread) = c.room(OWNER, "Reports", &c.lead, &[]);
    assert_eq!(
        denied(422, t.review(&server, &thread.id, json!({"topic": "a"}))),
        "Use your own open chat outside a room."
    );
    let off = edit(&server, json!({"name": "directory", "enabled": false}));
    let server = c.entry(&c.act("tool.switch", off));
    assert_eq!(
        denied(422, t.review(&server, &c.main.id, json!({"topic": "a"}))),
        "Turn on this read tool in Connections first."
    );
    let server = c.entry(&c.act("tool.switch", edit(&server, json!({"name": "directory", "enabled": true}))));
    c.act("agent.change", edit(&c.lead, json!({"changes": {"permission": "Read only"}})));
    denied(422, t.review(&server, &c.main.id, json!({"topic": "returns"})));
    assert!(t.service.calls().is_empty());
}

fn text(value: &str) -> crew_core::fields::Text<1, 80> {
    crew_core::fields::Text::new(value)
}

fn url(value: &str) -> crew_core::fields::Text<1, 255> {
    crew_core::fields::Text::new(value)
}

#[test]
fn a_changed_description_closes_pending_requests_and_needs_enabling_again() {
    let t = Tools::new();
    let c = &t.case;
    let server = t.enable();
    let job = t.prepare(&server);
    t.service.tools.lock().unwrap()[0]["description"] = "Changed".into();
    t.approve(&job);
    let failed = t.finish(&job);
    assert_eq!(failed.text("status"), "failed");
    assert!(failed.text("result").contains("details changed"), "{}", failed.text("result"));
    let second = c.entry(&c.act("job.retry", json!({"id": job.id})));
    let updated = t.refresh(&server);
    assert!(updated.strings("enabled").is_empty());
    assert_eq!(c.get(&second.id).text("status"), "cancelled");
    assert!(t.service.calls().is_empty());
    t.service.failure.store(401, SeqCst);
    let error = t.refresh(&updated);
    assert!(error.text("failure").contains("sign-in"));
    assert!(error.items("tools").is_empty());
    let switch = edit(&error, json!({"name": "directory", "enabled": true}));
    assert_eq!(denied(422, c.try_act("tool.switch", OWNER, switch)), "Refresh tools to check this connection first.");
    t.service.failure.store(0, SeqCst);
    let success = t.refresh(&error);
    assert!(success.text("failure").is_empty() && !success.items("tools").is_empty());
}

#[test]
fn stopping_during_discovery_sends_no_call() {
    let t = Tools::new();
    let job = t.approve(&t.prepare(&t.enable()));
    t.held(&job, "tools/list");
    let stopped = t.case.act("job.stop", rev(&t.case.get(&job.id)));
    assert!(stopped["result"].as_str().unwrap().contains("may still finish"));
    t.tick();
    t.service.release.store(true, SeqCst);
    std::thread::sleep(Duration::from_millis(100));
    assert!(t.service.calls().is_empty());
    assert_eq!(t.case.get(&job.id).text("status"), "cancelled");
}

#[test]
fn a_disconnect_drops_the_reply_and_a_restart_never_repeats_a_call() {
    let t = Tools::new();
    let server = t.enable();
    let job = t.approve(&t.prepare(&server));
    t.held(&job, "tools/call");
    t.case.act("tool.disconnect", rev(&server));
    t.tick();
    t.service.release.store(true, SeqCst);
    let stopped = t.case.get(&job.id);
    assert_eq!(stopped.text("status"), "cancelled");
    assert!(!stopped.text("result").contains("Directory result"));
    assert!(t.case.items("toolServer").is_empty());

    let job = t.approve(&t.prepare(&t.enable()));
    t.held(&job, "tools/call");
    t.worker.stop();
    let other = Worker::new(t.case.store.clone(), Arc::new(NoModels));
    other.tick(now()).unwrap();
    other.tick(now()).unwrap();
    t.service.release.store(true, SeqCst);
    let result = t.case.get(&job.id);
    assert_eq!(result.text("result"), "The local read was interrupted. Review and retry.");
    assert_eq!(t.service.calls().len(), 2);
}

#[test]
fn only_the_exact_enabled_address_and_plain_replies_are_accepted() {
    let t = Tools::new();
    let good = t.service.url.clone();
    for bad in [
        "https://example.invalid/mcp".into(),
        format!("{good}?key=value"),
        format!("{good}/.."),
        "http://user@127.0.0.1:1234/mcp".into(),
        "http://127.0.0.1:80/mcp".into(),
    ] {
        denied(422, tool_protocol::endpoint(&bad));
    }
    denied(403, t.connect("Other", &format!("{good}a")));
    assert!(t.service.envelopes.lock().unwrap().is_empty());
    for code in [302, 401, 502] {
        t.service.failure.store(code, SeqCst);
        denied(422, t.connect("Directory", &good));
    }
    t.service.failure.store(0, SeqCst);
    for (twist, message) in [
        ("session", "Use a stateless MCP server."),
        ("stream", "This host needs stateless JSON responses. Streaming responses are unavailable."),
        ("gzip", "Compressed replies are not supported."),
        ("large", "Tool response exceeds 512 KB."),
        ("wrong-id", "The local server could not confirm this request."),
    ] {
        *t.service.twist.lock().unwrap() = twist;
        assert_eq!(denied(422, t.connect("Directory", &good)), message);
    }
    *t.service.twist.lock().unwrap() = "";
    let many: Vec<Value> = (0..65).map(|i| json!({"name": format!("t{i}")})).collect();
    *t.service.tools.lock().unwrap() = many.into();
    assert_eq!(denied(422, t.connect("Directory", &good)), "This service has more than 64 tools.");
    *t.service.tools.lock().unwrap() = json!([{"name": "a"}, {"name": "a"}]);
    assert_eq!(denied(422, t.connect("Directory", &good)), "The service listed a tool twice.");
    assert!(t.case.items("toolServer").is_empty());
    *t.service.tools.lock().unwrap() = crate::mcp_fixture::examples();
    t.service.tool_error.store(true, SeqCst);
    let server = t.enable();
    assert_eq!(denied(422, t.connect("directory", &good)), "Choose a different name and address.");
    let job = t.approve(&t.prepare(&server));
    let job = t.finish(&job);
    assert_eq!(job.text("status"), "failed");
    assert!(job.text("result").contains("reported an error"));
}
