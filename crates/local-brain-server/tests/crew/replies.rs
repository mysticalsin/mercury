use std::sync::{Arc, RwLock};

use agent_engine::{Block, ChatRequest, Delta, EngineError, ModelInfo, Provider, Stop, Turn, Usage};
use async_trait::async_trait;
use crew_core::Config;
use crew_core::model_run::Models;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use crate::case::{Case, OWNER, config};
use crate::events::Feed;

pub struct Script;

#[async_trait]
impl Provider for Script {
    fn name(&self) -> &str {
        "Ollama"
    }

    fn on_device(&self) -> bool {
        true
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, EngineError> {
        Ok(vec![])
    }

    async fn stream(
        &self,
        request: &ChatRequest,
        sink: &(dyn Fn(Delta) + Send + Sync),
        _: &CancellationToken,
    ) -> Result<Turn, EngineError> {
        assert_eq!(request.model, "script");
        let text = "The answer is four.";
        text.split_inclusive(' ').for_each(|word| sink(Delta::Text(word.into())));
        Ok(Turn { blocks: vec![Block::Text { text: text.into() }], stop: Stop::End, usage: Usage::default() })
    }
}

impl Models for Script {
    fn provider(&self, label: &str) -> Result<Arc<dyn Provider>, EngineError> {
        assert_eq!(label, "Ollama · script");
        Ok(Arc::new(Self))
    }
}

#[tokio::test]
async fn a_message_reaches_the_model_and_streams_back() {
    let case = Case::new();
    let models = RwLock::new(vec!["Local tools".into(), "Ollama · script".into()]);
    let me = case.serve_with(Config { models, ..config(OWNER) }, 0, None).await;
    let wid = me.post("/api/workspaces", json!({"name": "Studio"})).await["id"].as_str().unwrap().to_string();
    let background = me.state.start(Arc::new(Script));

    let state = me.get(&format!("/api/w/{wid}")).await;
    let lead = state["entries"].as_array().unwrap().iter().find(|e| e["kind"] == "agent").unwrap()["id"].clone();
    let thread = me.act(&wid, "thread.main", json!({"id": lead})).await;
    let chosen = json!({"id": thread["id"], "version": thread["version"], "changes": {"model": "Ollama · script"}});
    me.act(&wid, "thread.change", chosen).await;

    let mut feed = Feed::open(&me).await;
    let sent = me.act(&wid, "job.send", json!({"thread": thread["id"], "prompt": "What is two plus two?"})).await;
    assert_eq!(sent["status"], "queued");

    let mut live = String::new();
    let job = loop {
        let (event, data) = feed.next().await.expect("the stream stays open");
        if event == "delta" {
            assert_eq!(data["job"], sent["id"]);
            live += data["text"].as_str().unwrap();
        }
        let state = me.get(&format!("/api/w/{wid}")).await;
        let job = state["entries"].as_array().unwrap().iter().find(|e| e["id"] == sent["id"]).unwrap().clone();
        if !["queued", "running"].contains(&job["status"].as_str().unwrap()) {
            break job;
        }
    };
    assert_eq!((job["status"].as_str(), job["result"].as_str()), (Some("completed"), Some("The answer is four.")));
    assert_eq!(live, "The answer is four.");
    assert!(job.get("claim").is_none(), "worker state stays on the server");
    tokio::task::spawn_blocking(move || background.stop()).await.unwrap();
}
