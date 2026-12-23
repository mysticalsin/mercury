//! The read-only Brain server as a separate program on standard streams.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Arc;

use crew_core::{Config, Store, workspaces};
use rusqlite::params;
use serde_json::{Value, json};

const OWNER: &str = "owner@example.invalid";

fn rpc(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
}

#[test]
fn the_program_handshakes_reads_and_refuses_every_change() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    let store = Store::open(&path, Arc::new(Config::default())).unwrap();
    let wid = store
        .write(|db| {
            db.execute("INSERT INTO accounts(address,name) VALUES(?,'x')", [OWNER])?;
            workspaces::create_workspace(db, &store.config, OWNER, "Studio")
        })
        .unwrap();
    let note = store
        .edit(&wid, OWNER, |ctx| {
            let data = json!({"title": "Alpha", "text": "Refund period 30 days.", "scope": "workspace"});
            crew_core::execute(ctx, "brain.add", data)
        })
        .unwrap();
    let id = note["id"].as_str().unwrap();
    let call = |name: &str, arguments: Value| rpc("tools/call", json!({"name": name, "arguments": arguments}));
    let lines = [
        rpc("tools/list", json!({})),
        rpc("initialize", json!({"protocolVersion": "2025-03-26"})),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        rpc("ping", json!({})),
        rpc("tools/list", json!({})),
        call("read_memory", json!({"itemId": id})),
        call("forget", json!({"itemId": id})),
        call("remember", json!({"content": "unexpected"})),
        call("save_page", json!({})),
        call("search", json!({"query": "Refund"})),
    ];
    let mut child = Command::new(env!("CARGO_BIN_EXE_local-brain"))
        .args(["brain-mcp", "--db"])
        .arg(&path)
        .args(["--user", OWNER, "--workspace", &wid, "--shared-read-only"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for line in &lines {
        writeln!(input, "{line}").unwrap();
    }
    drop(input);
    let done = child.wait_with_output().unwrap();
    assert!(done.status.success() && done.stderr.is_empty(), "{}", String::from_utf8_lossy(&done.stderr));
    let rows: Vec<Value> =
        String::from_utf8(done.stdout).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(rows.len(), 9);
    assert_eq!(rows[0]["error"]["code"], -32002);
    assert_eq!(rows[1]["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(rows[2]["result"], json!({}));
    let tools = rows[3]["result"]["tools"].as_array().unwrap();
    assert!(tools.len() == 9 && tools.iter().all(|t| t["annotations"]["readOnlyHint"] == true));
    let body = &rows[4]["result"]["structuredContent"];
    assert_eq!((&body["content"], &body["revision"]), (&json!("Refund period 30 days."), &json!(1)));
    assert!(body["path"].as_str().unwrap().ends_with(".md"));
    assert!(rows[5..8].iter().all(|r| r["error"]["code"] == -32602));
    let hit = &rows[8]["result"]["structuredContent"]["matches"][0];
    assert_eq!((&hit["itemId"], &hit["source"]["id"]), (&note["id"], &note["source"]));
    assert!(hit["score"].as_u64().unwrap() > 0);
    let kept: i64 = store
        .read(|db| Ok(db.query_row("SELECT count(*) FROM entries WHERE kind='knowledge' AND version=1", params![], |r| r.get(0))?))
        .unwrap();
    assert_eq!(kept, 1);
}
