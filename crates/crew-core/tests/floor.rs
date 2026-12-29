//! A server reads no folder and reaches no tool on its own machine, also when the settings it was
//! started with name one. One test, because the floor is for the whole process and the folder is
//! connected before it is switched on.

#![cfg(unix)]

mod jobs_base;

use std::fs;

use crew_core::{Config, folder_io, folder_sync, now, tool_protocol};
use jobs_base::{Crew, OWNER, status};
use serde_json::json;

#[test]
fn a_server_reads_no_folder_and_reaches_no_local_tool() {
    let disk = tempfile::tempdir().unwrap();
    let root = disk.path().join("reading");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("Costs.txt"), "Pier entry is three pounds.").unwrap();
    let mut config = Config::default();
    config.folders.insert("Board".into(), root.clone());
    config.user = OWNER.into();
    let crew = Crew::with(config);
    let rules = json!({"/": true});
    let data = json!({"name": "Board", "binding": folder_io::binding(&root).unwrap(), "rules": rules});
    crew.entry(crew.act_as(OWNER, "folder.connect", data.clone()));
    let later = now() + 3_600_000;
    assert!(folder_sync::prepare(&crew.store, later).unwrap().is_some(), "the folder is due on a Mac");

    guard::policy::server_floor();
    assert!(folder_sync::prepare(&crew.store, later).unwrap().is_none(), "a server went to read it");
    assert_eq!(status(crew.act_as(OWNER, "folder.connect", data)), 403);
    let url = "http://127.0.0.1:4123/mcp";
    assert_eq!(tool_protocol::allowed(&[url.to_string()], url).unwrap_err().status, 403);
}
