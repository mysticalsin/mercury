//! A person makes a key, an outside program uses it over the local address, and it can be taken back.

use std::sync::Arc;

use crew_core::apps::Hub;
use crew_core::{Config, Store, actions, workspaces};
use local_brain_server::{AppState, build_router};
use reqwest::{Client, Method, Response};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use workspace_core::WorkspaceVault;

#[path = "../../app-directory/tests/common/mod.rs"]
mod vendor;

const OWNER: &str = "owner@example.invalid";

struct Mac {
    _dir: tempfile::TempDir,
    vault: WorkspaceVault,
    store: Arc<Store>,
    wid: String,
    base: String,
    http: Client,
}

impl Mac {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
        let config = Config::default();
        config.apps.set(Hub::open(app_directory::Settings::new(dir.path(), || false)).unwrap()).unwrap();
        let store = Store::open(dir.path().join("workspace.sqlite"), Arc::new(config)).unwrap();
        let wid = store
            .write(|db| {
                db.execute("INSERT INTO accounts(address,name) VALUES(?,'Olive')", [OWNER])?;
                workspaces::create_workspace(db, &store.config, OWNER, "Studio")
            })
            .unwrap();
        actions::follow(vault.root(), store.path(), OWNER);
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let state = AppState::new(vault.clone(), "/Applications/Mercury".into(), base.clone());
        state.share_workspace(store.clone(), OWNER);
        let app = build_router(state, None);
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { _dir: dir, vault, store, wid, base, http: Client::builder().no_proxy().build().unwrap() }
    }

    async fn window(&self, method: Method, path: &str, body: Value) -> (u16, Value) {
        let request = self.http.request(method, format!("{}{path}", self.base)).header("x-mercury", "local");
        let request = if body.is_null() { request } else { request.json(&body) };
        let reply = request.send().await.unwrap();
        (reply.status().as_u16(), reply.json().await.unwrap_or_default())
    }

    async fn add(&self, body: Value) -> (String, String) {
        let (status, made) = self.window(Method::POST, "/api/connect/clients", body).await;
        assert_eq!(status, 201, "{made}");
        (made["client"]["id"].as_str().unwrap().into(), made["token"].as_str().unwrap().into())
    }

    async fn send(&self, token: &str, method: &str, params: Value) -> Response {
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        self.http.post(format!("{}/mcp", self.base)).bearer_auth(token).json(&message).send().await.unwrap()
    }

    async fn call(&self, token: &str, name: &str, arguments: Value) -> Value {
        let reply: Value = self.send(token, "tools/call", json!({"name": name, "arguments": arguments})).await.json().await.unwrap();
        reply["result"].clone()
    }

    async fn tools(&self, token: &str) -> Vec<String> {
        let reply: Value = self.send(token, "tools/list", json!({})).await.json().await.unwrap();
        reply["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
    }
}

#[tokio::test]
async fn a_key_reads_both_and_shows_what_it_read_until_it_is_removed() {
    let mac = Mac::start().await;
    mac.store.edit(&mac.wid, OWNER, |ctx| crew_core::execute(ctx, "brain.add", json!({"title": "Alpha", "text": "Refunds take 30 days.", "scope": "workspace"}))).unwrap();
    let (_, listed) = mac.window(Method::GET, "/api/connect/clients", Value::Null).await;
    assert_eq!((listed["workspaces"][0]["name"].as_str(), listed["workspaces"][0]["role"].as_str()), (Some("Studio"), Some("owner")));
    assert_eq!((listed["url"].as_str(), listed["max"].as_u64()), (Some(format!("{}/mcp", mac.base).as_str()), Some(10)));

    let (id, token) = mac.add(json!({"name": "Claude Code", "program": "claude-code", "brain": mac.wid})).await;
    let tools = mac.tools(&token).await;
    for wanted in ["search_notes", "company_search", "company_read_item", "company_newest", "company_people", "company_related"] {
        assert!(tools.contains(&wanted.to_string()), "{wanted} in {tools:?}");
    }
    for changing in ["write_note", "save_page", "save_conversation", "send_agent", "company_write_item", "company_forget_item"] {
        assert!(!tools.contains(&changing.to_string()), "a new key only reads: {changing}");
    }
    let found = mac.call(&token, "company_search", json!({"query": "refunds"})).await;
    assert_eq!(found["structuredContent"]["matches"][0]["title"], "Alpha", "{found}");
    let denied = mac.call(&token, "save_page", json!({"title": "A", "content": "b"})).await;
    assert_eq!(denied["isError"], true, "{denied}");

    let (_, listed) = mac.window(Method::GET, "/api/connect/clients", Value::Null).await;
    let key = &listed["clients"][0];
    assert_eq!((key["access"].as_str(), key["brain"]["workspace"].as_str()), (Some("read"), Some(mac.wid.as_str())));
    assert!(key["lastUsed"].is_string());
    assert_eq!(key["reads"].as_object().unwrap().values().next().unwrap(), &json!({"Brain searches": 1}));
    assert!(!listed.to_string().contains(&token) && !listed.to_string().contains("refunds"), "{listed}");

    let (status, _) = mac.window(Method::DELETE, &format!("/api/connect/clients/{id}"), Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!(mac.send(&token, "tools/list", json!({})).await.status(), 401, "removed at once");
    let rows: Vec<String> = mac
        .store
        .read(|db| {
            let mut rows = db.prepare("SELECT kind||' '||destination||' '||outcome FROM action_record ORDER BY seq")?;
            Ok(rows.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
        })
        .unwrap();
    let rows = rows.join("\n");
    assert!(rows.contains("setting outside tool access key added. Read only: My notes and Company Brain"), "{rows}");
    assert!(rows.contains("assistant call company_search asked") && rows.contains("disconnect outside tool access key removed"), "{rows}");
}

#[tokio::test]
async fn changing_a_key_and_the_switch_above_it_count_from_the_next_request() {
    let mac = Mac::start().await;
    let (id, token) = mac.add(json!({"name": "Cursor", "brain": mac.wid, "notes": false, "access": "full"})).await;
    let path = format!("/api/connect/clients/{id}");
    let tools = mac.tools(&token).await;
    assert!(!tools.contains(&"search_notes".to_string()) && tools.contains(&"save_page".to_string()));
    assert!(!tools.contains(&"company_write_item".to_string()), "the switch that only allows adding is the upper limit");

    let (status, _) = mac.window(Method::POST, "/api/privacy", json!({"storageMode": "this_mac", "modelMode": "on_device_only", "mcpSafeAppendOnly": false})).await;
    assert_eq!(status, 200);
    assert!(mac.tools(&token).await.contains(&"company_write_item".to_string()));
    let made = mac.call(&token, "company_write_item", json!({"title": "Fees", "content": "The fee is 4."})).await;
    assert_eq!(made["structuredContent"]["waitsForReview"], false, "{made}");

    let page = mac.call(&token, "save_page", json!({"title": "Long", "content": "x".repeat(2 * 1024 * 1024)})).await;
    assert!(page["structuredContent"]["pageId"].is_string(), "a page of 2 MB arrives: {page}");

    let (status, changed) = mac.window(Method::PATCH, &path, json!({"access": "read", "brain": ""})).await;
    assert_eq!(status, 400, "a key has to reach something: {changed}");
    let (status, changed) = mac.window(Method::PATCH, &path, json!({"access": "read", "notes": true, "brain": ""})).await;
    assert_eq!(status, 200, "{changed}");
    let tools = mac.tools(&token).await;
    assert!(tools.iter().all(|t| !t.starts_with("company_") && t != "save_page"), "{tools:?}");
    let (status, _) = mac.window(Method::POST, "/api/connect/clients", json!({"name": "x", "brain": "not-mine"})).await;
    assert_eq!(status, 422);
}

#[tokio::test]
async fn too_many_requests_are_refused_with_the_time_to_wait() {
    let mac = Mac::start().await;
    let (_, token) = mac.add(json!({"name": "Eager"})).await;
    for _ in 0..120 {
        assert_eq!(mac.send(&token, "ping", json!({})).await.status(), 200);
    }
    let refused = mac.send(&token, "ping", json!({})).await;
    assert_eq!(refused.status(), 429);
    assert!(refused.headers().contains_key("retry-after"));
}

#[tokio::test]
async fn the_program_on_standard_streams_reads_the_brain_and_writes_nothing() {
    let mac = Mac::start().await;
    mac.store.edit(&mac.wid, OWNER, |ctx| crew_core::execute(ctx, "brain.add", json!({"title": "Alpha", "text": "Refunds take 30 days.", "scope": "workspace"}))).unwrap();
    let (_, token) = mac.add(json!({"name": "Claude Desktop", "brain": mac.wid, "access": "append"})).await;
    let file = mac.store.path().to_path_buf();
    let (vault, lines) = (mac.vault.clone(), [json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}), json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "company_search", "arguments": {"query": "refunds"}}}), json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "save_conversation", "arguments": {"title": "T", "summary": "S"}}})]);
    let out = tokio::task::spawn_blocking(move || {
        let input = lines.map(|l| l.to_string()).join("\n");
        let mut out = Vec::new();
        local_brain_server::shared_tools::serve_reading(&vault, Some(file), &token, input.as_bytes(), &mut out).unwrap();
        String::from_utf8(out).unwrap()
    })
    .await
    .unwrap();
    let rows: Vec<Value> = out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let tools = rows[0]["result"]["tools"].to_string();
    assert!(tools.contains("company_search") && !tools.contains("save_page"), "{tools}");
    assert_eq!(rows[1]["result"]["structuredContent"]["matches"][0]["title"], "Alpha", "{out}");
    let refused = rows[2]["result"].to_string();
    assert!(refused.contains("can only be read") && !refused.contains("Settings > Connections"), "the reason is the connection, not the key: {refused}");
}

#[tokio::test]
async fn a_server_added_under_mind_moves_into_the_one_list_and_no_agent_has_it_yet() {
    let mac = Mac::start().await;
    let server = vendor::Vendor::start(vendor::Era::Modern).await;
    server.mock().open = true;
    let address = format!("{}/mcp", server.base);
    let add = |name: &str| mac.window(Method::POST, "/api/custom-mcp", json!({"name": name, "url": address}));
    let listed = || mac.window(Method::GET, "/api/custom-mcp", Value::Null);
    let old = add("Wiki").await.1["server"]["id"].as_str().unwrap().to_string();
    let (status, moved) = mac.window(Method::POST, &format!("/api/custom-mcp/{old}/move"), json!({})).await;
    assert_eq!(status, 200, "{moved}");
    assert_eq!((moved["connection"]["name"].as_str(), moved["connection"]["agents"].as_u64()), (Some("Wiki"), Some(0)));
    assert_eq!(listed().await.1["servers"], json!([]));

    // One that now wants a sign-in is not dropped before the sign-in is done.
    let waiting = add("Desk").await.1["server"]["id"].as_str().unwrap().to_string();
    server.mock().open = false;
    let (_, started) = mac.window(Method::POST, &format!("/api/custom-mcp/{waiting}/move"), json!({})).await;
    assert!(started["signIn"]["url"].is_string(), "{started}");
    assert_eq!(listed().await.1["servers"].as_array().unwrap().len(), 1);
}

/// One fact stands in a note only and one in the Brain only. Ask, the search field and both search
/// tools of an outside program find each of them.
#[tokio::test]
async fn a_fact_of_either_store_is_found_by_ask_the_search_field_and_outside_tools() {
    let mac = Mac::start().await;
    let fact = json!({"title": "Refunds", "text": "Refunds take 30 days.", "scope": "workspace"});
    mac.store.edit(&mac.wid, OWNER, |ctx| crew_core::execute(ctx, "brain.add", fact)).unwrap();
    let note = json!({"title": "Boat", "body": "The mooring fee is paid in April."});
    let (status, made) = mac.window(Method::POST, "/api/notes", note).await;
    assert!(status < 300, "{made}");
    let (_, token) = mac.add(json!({"name": "Claude Code", "program": "claude-code", "brain": mac.wid})).await;
    let asked = [("How long do refunds take?", "Refunds", "knowledge", "30 days"), ("mooring fee", "Boat", "note", "April")];
    for (question, title, store, words) in asked {
        let (status, answered) = mac.window(Method::POST, "/api/agent/ask", json!({"prompt": question})).await;
        let cited = &answered["reply"]["citations"][0];
        assert_eq!((status, cited["title"].as_str(), cited["kind"].as_str()), (200, Some(title), Some(store)), "{answered}");
        assert!(cited["passage"].as_str().unwrap().contains(words), "{cited}");

        let query = question.replace(' ', "+").replace('?', "");
        let (_, found) = mac.window(Method::GET, &format!("/api/search?q={query}"), Value::Null).await;
        let first = &found["results"][0];
        assert_eq!((first["title"].as_str(), first["kind"].as_str()), (Some(title), Some(store)), "{found}");

        for (tool, list) in [("search_notes", "results"), ("ask_mind", "citations")] {
            let found = mac.call(&token, tool, json!({"query": question})).await;
            let first = &found["structuredContent"][list][0];
            assert_eq!((first["title"].as_str(), first["kind"].as_str()), (Some(title), Some(store)), "{found}");
        }
    }

    let (_, answered) = mac.window(Method::POST, "/api/agent/ask", json!({"prompt": "Who is the Zanzibar account manager?"})).await;
    assert_eq!(answered["reply"]["citations"], json!([]), "{answered}");
    assert!(answered["reply"]["text"].as_str().unwrap().starts_with("I did not find this."), "{answered}");

    // Beside a note: what else shares its words.
    let harbour = json!({"title": "Harbour", "body": "The boat shed is by the harbour."});
    mac.window(Method::POST, "/api/notes", harbour).await;
    let id = made["note"]["id"].as_str().unwrap();
    let (status, near) = mac.window(Method::GET, &format!("/api/notes/{id}/related"), Value::Null).await;
    assert_eq!((status, near["related"][0]["title"].as_str()), (200, Some("Harbour")), "{near}");
}

#[tokio::test]
async fn the_weights_a_person_sets_also_order_what_an_outside_tool_finds() {
    let mac = Mac::start().await;
    let fact = json!({"title": "Harbour rules", "text": "The mooring fee is set by the harbour.", "scope": "workspace"});
    mac.store.edit(&mac.wid, OWNER, |ctx| crew_core::execute(ctx, "brain.add", fact)).unwrap();
    mac.window(Method::POST, "/api/notes", json!({"title": "Shed", "body": "The mooring rope is in the shed."})).await;
    let (_, token) = mac.add(json!({"name": "Claude Code", "program": "claude-code", "brain": mac.wid})).await;
    let first = |found: Value| found["structuredContent"]["results"][0]["title"].clone();
    assert_eq!(first(mac.call(&token, "search_notes", json!({"query": "mooring fee"})).await), "Harbour rules");
    let off = json!({"group": "personal", "values": {"searchWords": 0}});
    mac.store.edit(&mac.wid, OWNER, |ctx| crew_core::execute(ctx, "settings", off)).unwrap();
    assert_eq!(first(mac.call(&token, "search_notes", json!({"query": "mooring fee"})).await), "Shed");
}

#[tokio::test]
async fn a_key_can_still_be_changed_after_one_of_its_rooms_is_deleted() {
    let mac = Mac::start().await;
    let ((launch, _), (payroll, _)) = (mac.room("Launch"), mac.room("Payroll"));
    let (id, _) = mac.add(json!({"name": "Codex", "notes": false, "rooms": [launch, payroll]})).await;
    mac.store
        .edit(&mac.wid, OWNER, |ctx| {
            let room = ctx.find(&payroll)?;
            crew_core::execute(ctx, "room.delete", json!({"id": payroll, "version": room.version, "name": "Payroll"}))
        })
        .unwrap();
    let (_, listed) = mac.window(Method::GET, "/api/connect/clients", Value::Null).await;
    let seats = |listed: &Value| listed["clients"][0]["rooms"].as_array().unwrap().iter().map(|seat| seat["room"].clone()).collect::<Vec<_>>();
    assert_eq!(seats(&listed), [json!(launch)], "a deleted room is not counted");

    // A window opened before the room went still names it.
    let path = format!("/api/connect/clients/{id}");
    let (status, changed) = mac.window(Method::PATCH, &path, json!({"access": "append", "rooms": [launch, payroll]})).await;
    assert_eq!(status, 200, "{changed}");
    let (_, listed) = mac.window(Method::GET, "/api/connect/clients", Value::Null).await;
    assert_eq!(seats(&listed), [json!(launch)]);
}

impl Mac {
    /// A room led by Mercury, and its main chat.
    fn room(&self, name: &str) -> (String, String) {
        self.store
            .edit(&self.wid, OWNER, |ctx| {
                let lead = ctx.all("agent")?.remove(0).id;
                let room = crew_core::execute(ctx, "room.save", json!({"name": name, "agents": [lead]}))?;
                let thread = ctx.all("thread")?.into_iter().find(|t| t.text("room") == room["id"].as_str().unwrap());
                Ok((room["id"].as_str().unwrap().into(), thread.unwrap().id))
            })
            .unwrap()
    }

    fn say(&self, thread: &str, words: &str) {
        self.store.edit(&self.wid, OWNER, |ctx| crew_core::execute(ctx, "job.send", json!({"thread": thread, "prompt": words}))).unwrap();
    }
}

#[tokio::test]
async fn a_room_key_sees_its_room_from_the_day_it_was_let_in_and_nothing_else() {
    let mac = Mac::start().await;
    let ((launch, chat), (payroll, other)) = (mac.room("Launch"), mac.room("Payroll"));
    mac.say(&chat, "Said before the key.");
    mac.say(&other, "Salaries are private.");
    let (_, listed) = mac.window(Method::GET, "/api/connect/clients", Value::Null).await;
    assert_eq!(listed["rooms"].as_array().unwrap().len(), 2, "{listed}");
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;

    let (id, token) = mac.add(json!({"name": "Codex", "notes": false, "rooms": [launch], "access": "append"})).await;
    assert_eq!(mac.tools(&token).await, ["room_list", "room_read", "room_write"]);
    let rooms = mac.call(&token, "room_list", json!({})).await;
    assert_eq!(rooms["structuredContent"]["rooms"], json!([{"id": launch, "name": "Launch"}]), "{rooms}");
    mac.say(&chat, "Ship on Friday.");
    let read = mac.call(&token, "room_read", json!({"room": launch})).await.to_string();
    assert!(read.contains("Ship on Friday.") && !read.contains("before the key"), "{read}");

    for refused in [
        mac.call(&token, "room_read", json!({"room": payroll})).await,
        mac.call(&token, "room_write", json!({"room": payroll, "text": "Hello"})).await,
        mac.call(&token, "search_notes", json!({"query": "salaries"})).await,
        mac.call(&token, "company_search", json!({"query": "salaries"})).await,
    ] {
        assert!(refused["isError"] == true && !refused.to_string().contains("Salaries are"), "{refused}");
    }

    let wrote = mac.call(&token, "room_write", json!({"room": launch, "text": "Friday works."})).await;
    assert_eq!(wrote["structuredContent"]["ok"], true, "{wrote}");
    let posts = mac.store.view(&mac.wid, OWNER, |ctx| ctx.all("roomPost")).unwrap();
    assert_eq!((posts.len(), posts[0].text("name"), posts[0].text("text"), posts[0].text("thread")), (1, "Olive, with Codex", "Friday works.", chat.as_str()));
    assert_eq!(mac.store.view(&mac.wid, OWNER, |ctx| ctx.all("job")).unwrap().len(), 3, "it starts no run");
    let read = mac.call(&token, "room_read", json!({"room": launch})).await.to_string();
    assert!(read.contains("Olive, with Codex (outside Mercury)") && read.contains("Friday works."), "{read}");

    // Read only reads and does not write. The room it already had keeps its day.
    let path = format!("/api/connect/clients/{id}");
    let (status, _) = mac.window(Method::PATCH, &path, json!({"access": "read", "rooms": [launch, payroll]})).await;
    assert_eq!(status, 200);
    assert_eq!(mac.tools(&token).await, ["room_list", "room_read"]);
    assert_eq!(mac.call(&token, "room_write", json!({"room": launch, "text": "No"})).await["isError"], true);
    let added = mac.call(&token, "room_read", json!({"room": payroll})).await.to_string();
    assert!(!added.contains("Salaries"), "{added}");
    assert!(mac.call(&token, "room_read", json!({"room": launch})).await.to_string().contains("Ship on Friday."));

    let (status, _) = mac.window(Method::DELETE, &path, Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!(mac.send(&token, "tools/call", json!({"name": "room_read", "arguments": {"room": launch}})).await.status(), 401);
    let (status, _) = mac.window(Method::POST, "/api/connect/clients", json!({"name": "x", "notes": false, "rooms": ["not-mine"]})).await;
    assert_eq!(status, 422);
}
