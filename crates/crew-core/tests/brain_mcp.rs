//! The read-only server for a local Brain client.

use crate::jobs_base;

use std::io::Cursor;

use crew_core::brain_mcp::{BrainServer, MAX_LINE};
use crew_core::catalog::SKILLS;
use crew_core::Entry;
use crew_core::workspaces::create_workspace;
use jobs_base::{Crew, OTHER, OWNER, rev};
use serde_json::{Value, json};

const ADMIN: &str = "admin@example.invalid";

fn rpc(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
}

fn client_for(c: &Crew, actor: &str, wid: &str) -> BrainServer {
    let mut server = BrainServer::new(c.store.path().to_path_buf(), wid, actor).unwrap();
    let hello = server.respond(&rpc("initialize", json!({"protocolVersion": "2025-06-18"}))).unwrap();
    assert!(hello.get("result").is_some(), "{hello}");
    assert!(server.respond(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
    server
}

fn client(c: &Crew) -> BrainServer {
    client_for(c, OWNER, &c.wid)
}

fn call(server: &mut BrainServer, name: &str, arguments: Value) -> Value {
    server.respond(&rpc("tools/call", json!({"name": name, "arguments": arguments}))).unwrap()
}

fn tool(c: &Crew, name: &str, arguments: Value) -> Value {
    let reply = call(&mut client(c), name, arguments)["result"].take();
    assert_eq!(reply["isError"], false, "{reply}");
    let text: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text, reply["structuredContent"]);
    reply["structuredContent"].clone()
}

fn add(c: &Crew, data: Value) -> Entry {
    c.entry(c.act("brain.add", data))
}

#[test]
fn only_approved_enabled_shared_material_is_readable_and_revocation_is_immediate() {
    let c = Crew::new();
    c.join();
    c.sql("INSERT INTO accounts(address,name) VALUES(?,'x')", [ADMIN]);
    c.sql("INSERT INTO members(workspace,address,role) VALUES(?,?,'admin')", [c.wid.as_str(), ADMIN]);
    let (scout, _) = c.hire("Scout", json!({"shared": true}));
    let (room, _) = c.room(&[&scout]);
    add(&c, json!({"text": "Ref internal room", "scope": "room", "room": room.id}));
    add(&c, json!({"text": "Ref internal private"}));
    add(&c, json!({"text": "Ref internal specialist", "scope": "workspace", "agent": scout.id}));
    let off = add(&c, json!({"text": "Ref internal disabled", "scope": "workspace"}));
    c.act("source.toggle", rev(&c.load(off.text("source")), json!({"enabled": false}))).unwrap();
    let imported = |text: &str| add(&c, json!({"text": text, "scope": "workspace", "sourceType": "Imported"}));
    let pending = imported("Ref internal unreviewed");
    let rejected = imported("Ref internal rejected");
    c.act("brain.review", rev(&rejected, json!({"decision": "rejected"}))).unwrap();
    let note = add(&c, json!({"text": "Ref published", "scope": "workspace"}));

    let mut admin = client_for(&c, ADMIN, &c.wid);
    for request in [
        rpc("tools/call", json!({"name": "list_memories"})),
        rpc("tools/call", json!({"name": "search", "arguments": {"query": "Ref"}})),
        rpc("prompts/get", json!({"name": "catch_me_up"})),
        rpc("prompts/get", json!({"name": "company_context"})),
        rpc("prompts/get", json!({"name": "recall", "arguments": {"topic": "Ref"}})),
    ] {
        let reply = admin.respond(&request).unwrap().to_string();
        assert!(!reply.contains("internal") && reply.contains("published"), "{request} {reply}");
    }
    assert_eq!(tool(&c, "list_memories", json!({}))["memories"].as_array().unwrap().len(), 1);
    c.act("brain.review", rev(&pending, json!({"decision": "approved"}))).unwrap();
    let hits = tool(&c, "search", json!({"query": "Ref"}))["matches"].clone();
    let mut ids: Vec<&str> = hits.as_array().unwrap().iter().map(|h| h["itemId"].as_str().unwrap()).collect();
    ids.sort_unstable();
    let mut wanted = [note.id.as_str(), pending.id.as_str()];
    wanted.sort_unstable();
    assert_eq!(ids, wanted);
    assert_eq!(tool(&c, "list_memories", json!({}))["memories"].as_array().unwrap().len(), 1);

    c.act("source.access", rev(&c.load(note.text("source")), json!({"scope": "private"}))).unwrap();
    let reply = call(&mut admin, "read_memory", json!({"itemId": note.id}));
    assert_eq!(reply["result"]["isError"], true);
    assert!(!reply.to_string().contains("published"));
    c.act("people.role", json!({"address": ADMIN, "role": "member"})).unwrap();
    assert_eq!(admin.respond(&rpc("tools/list", json!({}))).unwrap()["error"]["code"], -32001);

    let second = c.store.write(|db| create_workspace(db, &c.store.config, OWNER, "Second")).unwrap();
    let mut other = client_for(&c, OWNER, &second);
    assert_eq!(call(&mut other, "list_memories", json!({}))["result"]["structuredContent"]["memories"], json!([]));
    for actor in [ADMIN, OTHER] {
        let mut refused = BrainServer::new(c.store.path().to_path_buf(), &second, actor).unwrap();
        assert_eq!(refused.respond(&rpc("initialize", json!({}))).unwrap()["error"]["code"], -32001);
    }
}

#[test]
fn a_search_hit_and_a_note_carry_their_passage_source_path_revision_and_dates() {
    let c = Crew::new();
    let first = add(&c, json!({"text": "Ref opening hours", "scope": "workspace", "title": "Opening hours"}));
    add(&c, json!({"text": "Ref closing hours", "scope": "workspace"}));
    let hits = tool(&c, "search", json!({"query": "opening", "limit": 1}))["matches"].clone();
    let [hit] = hits.as_array().unwrap().as_slice() else { panic!("{hits}") };
    assert_eq!(hit["itemId"], first.id.as_str());
    assert!(hit["passage"].as_str().unwrap().contains("opening"), "{hit}");
    assert!(hit["score"].as_f64().unwrap() > 0.0, "{hit}");
    assert_eq!(hit["source"]["type"], "Memory");
    for date in [&hit["createdAt"], &hit["updatedAt"], &hit["source"]["savedAt"]] {
        assert!(chrono::DateTime::parse_from_rfc3339(date.as_str().unwrap()).is_ok(), "{hit}");
    }
    let note = tool(&c, "read_memory", json!({"itemId": first.id}));
    assert_eq!(note["path"], format!("/opening-hours-{}.md", &first.id[..8]));
    assert_eq!(note["revision"], first.version);
    assert_eq!(note["content"], "Ref opening hours");
    assert!(chrono::DateTime::parse_from_rfc3339(note["updatedAt"].as_str().unwrap()).is_ok(), "{note}");
    let listed = tool(&c, "list_memories", json!({}))["memories"].clone();
    assert!(listed.as_array().unwrap().iter().any(|m| m["path"] == note["path"]), "{listed}");
}

#[test]
fn skills_follow_the_current_workspace_switches() {
    let c = Crew::new();
    let (key, instructions) = (SKILLS[0].name, SKILLS[0].instructions);
    c.create("skill", json!({"name": "Personal", "instructions": "Local only."}));
    let shared = |ctx: &crew_core::Ctx| {
        ctx.create("skill", json!({"name": key, "instructions": "Review orders."}), "workspace")
    };
    let copy = c.store.edit(&c.wid, OWNER, shared).unwrap();
    let switch = |key: &str, previous: bool, enabled: bool| {
        c.act("skill.set", json!({"key": key, "previous": previous, "enabled": enabled})).unwrap();
    };
    switch(key, false, true);
    switch(&copy.id, false, true);
    assert_eq!(tool(&c, "list_skills", json!({}))["skills"].as_array().unwrap().len(), 2);
    assert_eq!(tool(&c, "get_skill", json!({"name": key, "format": "json"}))["id"], key);
    assert_eq!(tool(&c, "get_skill", json!({"id": key, "format": "json"}))["instructions"], instructions);
    let body = tool(&c, "get_skill", json!({"id": copy.id}));
    assert_eq!(body["filename"], "SKILL.md");
    let content = body["content"].as_str().unwrap();
    assert!(content.starts_with("---\nname: \"") && content.contains("Review orders."), "{content}");
    let prompts = client(&c).respond(&rpc("prompts/list", json!({}))).unwrap()["result"]["prompts"].clone();
    assert!(!prompts.to_string().contains("Personal"));
    assert_eq!(prompts.as_array().unwrap().len(), 5);
    switch(&copy.id, true, false);
    assert_eq!(tool(&c, "list_skills", json!({}))["skills"].as_array().unwrap().len(), 1);
    assert_eq!(call(&mut client(&c), "get_skill", json!({"id": copy.id}))["result"]["isError"], true);
}

#[test]
fn bad_arguments_and_broken_lines_are_refused_and_the_stream_recovers() {
    let c = Crew::new();
    let mut server = client(&c);
    for arguments in [
        json!({"query": ""}),
        json!({"query": "x", "limit": 51}),
        json!({"query": "x", "limit": true}),
        json!({"query": "x", "workspace": "other"}),
        json!(["x"]),
    ] {
        assert_eq!(call(&mut server, "search", arguments.clone())["error"]["code"], -32602, "{arguments}");
    }
    assert_eq!(call(&mut server, "forget", json!({}))["error"]["code"], -32602);
    let mut data = b"{\n".to_vec();
    data.extend(vec![b'x'; MAX_LINE + 20]);
    data.push(b'\n');
    data.extend(rpc("ping", json!({})).to_string().into_bytes());
    let mut out = Vec::new();
    server.serve(Cursor::new(data), &mut out).unwrap();
    let replies: Vec<Value> =
        String::from_utf8(out).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(replies[0]["error"]["code"], -32700);
    assert_eq!(replies[1]["error"]["code"], -32600);
    assert_eq!(replies.last().unwrap()["result"], json!({}));
    assert!(BrainServer::new(c.store.path().with_extension("missing"), &c.wid, OWNER).is_err());
}
