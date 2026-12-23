//! Chats of coding assistants: counted without opening them, read only after a yes, never stored.
//! Every folder here is made up.

use std::fs;
use std::path::Path;
use std::time::Duration;

use agent_engine::{ChatRequest, Delta, EngineError, ModelInfo, Provider, Stop, Turn, Usage};
use chrono::Utc;
use local_brain_server::crew::{coding_chats, skill_drafts};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::case::{Case, Server, refused};

fn claude(text: Value, more: Value) -> String {
    let mut row = json!({"type": "user", "timestamp": Utc::now().to_rfc3339(), "message": {"content": text}});
    row.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    row.to_string()
}

fn codex(text: &str) -> String {
    json!({"type": "event_msg", "timestamp": Utc::now().to_rfc3339(),
        "payload": {"type": "user_message", "message": text}})
    .to_string()
}

fn write(path: &Path, lines: &[String]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, lines.join("\n")).unwrap();
}

/// Three chats of one assistant and one of the other.
fn home() -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    for n in 0..3 {
        let lines = [
            claude(json!("Please fix the broken login in /Users/sam/secret-project/auth.rs today"), json!({})),
            claude(json!([{"type": "tool_result", "content": "zebra output"}]), json!({})),
            claude(json!("<command-name>zebra</command-name>"), json!({})),
            claude(json!("zebra meta note"), json!({"isMeta": true})),
            json!({"type": "assistant", "message": {"content": "zebra reply"}}).to_string(),
        ];
        write(&home.path().join(format!(".claude/projects/p/chat{n}.jsonl")), &lines);
    }
    write(&home.path().join(".codex/sessions/2026/01/02/rollout.jsonl"), &[codex("fix this crash for me")]);
    home
}

async fn until(me: &Server, state: &str) -> Value {
    for _ in 0..200 {
        let view = me.get("/api/coding-chats").await;
        if view["state"] == state {
            return view;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never {state}")
}

#[tokio::test]
async fn chats_are_counted_then_read_only_after_a_yes_and_only_kept_jobs_are_stored() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let nothing = me.get("/api/coding-chats/look").await;
    assert_eq!(nothing["tools"], json!([]), "a server nobody pointed at a home folder looks nowhere");
    let home = home();
    coding_chats::look_in(&case.path(), home.path().into());
    let seen = me.get("/api/coding-chats/look").await;
    assert_eq!(seen["chats"], 4);
    assert_eq!(seen["tools"], json!([
        {"name": "Claude Code", "folder": "~/.claude/projects", "chats": 3},
        {"name": "Codex", "folder": "~/.codex/sessions", "chats": 1},
    ]));
    assert_eq!(me.get("/api/coding-chats").await, json!({"state": "idle"}));
    refused(me.try_post("/api/coding-chats/read", json!({"yes": false})).await, 422).await;
    me.post("/api/coding-chats/read", json!({"yes": true})).await;
    let ready = until(&me, "ready").await;
    assert_eq!((ready["done"].as_u64(), ready["messages"].as_u64()), (Some(4), Some(4)), "{ready}");
    assert_eq!(ready["by"], "words");
    let job = &ready["jobs"][0];
    assert_eq!((job["title"].as_str(), job["picked"].as_bool()), (Some("Bug fixer"), Some(true)));
    assert!(job["reason"].as_str().unwrap().starts_with("You asked for this 4 times since "), "{job}");
    assert!(!ready.to_string().contains("secret-project") && !ready.to_string().contains("login"));
    let hired = me.post(&format!("/api/w/{wid}/coding-chats/hire"), json!({"keep": [0]})).await;
    assert_eq!(hired["agents"].as_array().unwrap().len(), 1);
    assert_eq!(me.get("/api/coding-chats").await, json!({"state": "idle"}), "what was read is forgotten");
    let all = case.open(&wid, crate::case::OWNER, |ctx| {
        let kinds = ["agent", "thread", "job", "discovery"];
        let mut all = String::new();
        for kind in kinds {
            for item in ctx.all(kind)? {
                all += &item.view().to_string();
            }
        }
        Ok(all)
    });
    assert!(all.contains("Bug fixer"));
    assert!(!all.contains("login") && !all.contains("zebra") && !all.contains("crash for me"), "{all}");
}

#[test]
fn code_paths_addresses_and_secrets_are_dropped() {
    let said = "Please tidy the report\n```\nlet hidden = 1;\n```\n    indented_code()\n\
        mail sam@example.invalid about https://example.invalid/x and ~/private/plan.md\n\
        the password is hunter22\nuse sk-abcdefghij1234567890ABCDEFGH now with `rm -rf` and AbCdEfGh123";
    assert_eq!(coding_chats::clean(said), "Please tidy the report mail about and use now with and");
}

/// A model that answers with a fixed text and says where it runs.
struct Fixed(&'static str, bool);

#[async_trait::async_trait]
impl Provider for Fixed {
    fn name(&self) -> &str {
        "Ollama"
    }
    fn on_device(&self) -> bool {
        self.1
    }
    async fn models(&self) -> Result<Vec<ModelInfo>, EngineError> {
        Ok(vec![])
    }
    async fn stream(
        &self,
        _: &ChatRequest,
        _: &(dyn Fn(Delta) + Send + Sync),
        _: &CancellationToken,
    ) -> Result<Turn, EngineError> {
        let blocks = vec![agent_engine::Block::Text { text: self.0.into() }];
        Ok(Turn { blocks, stop: Stop::End, usage: Usage::default() })
    }
}

#[tokio::test]
async fn only_a_model_on_this_mac_groups_and_its_counts_are_checked() {
    let said: Vec<coding_chats::Said> =
        (0..3).map(|chat| coding_chats::Said { chat, at: 1, text: "write the weekly note".into() }).collect();
    let answer = r#"Sure: [{"title": "Note writer", "job": "Writes the weekly note.", "requests": [1, 2, 3, 99]},
        {"title": "Made up", "job": "Nothing.", "requests": [1]}]"#;
    let stop = CancellationToken::new();
    let jobs = coding_chats::group_with(&Fixed(answer, true), "m", &said, &stop).await.unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!((jobs[0].title.as_str(), jobs[0].count), ("Note writer", 3));
    assert!(coding_chats::group_with(&Fixed(answer, false), "m", &said, &stop).await.is_none());
}

#[tokio::test]
async fn a_skill_is_drafted_for_review_with_known_tools_only() {
    let answer = r#"{"name": "Weekly note", "when": "On Friday.", "tools": ["Drafts", "Computer"],
        "instructions": "Steps:\n1. Write it."}"#;
    let draft = skill_drafts::written(&Fixed(answer, true), "m", "A weekly note").await.unwrap();
    assert_eq!(draft, json!({"name": "Weekly note", "when": "On Friday.", "tools": ["Drafts"],
        "instructions": "Steps:\n1. Write it."}));
    assert!(skill_drafts::written(&Fixed("no", true), "m", "A weekly note").await.is_err());
}
