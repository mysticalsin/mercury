//! A draft agent from one sentence, asked of the chosen model and never hired by itself.

use std::sync::{Arc, RwLock};

use agent_engine::{Block, ChatRequest, Delta, EngineError, ModelInfo, Provider, Stop, Turn, Usage};
use async_trait::async_trait;
use crew_core::Config;
use crew_core::model_run::Models;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use crate::case::{Case, OWNER, config, refused};

/// `one` is elsewhere, `two` is a local server that passes it on to a cloud, `three` is refused.
struct Drafter(&'static str);

#[async_trait]
impl Provider for Drafter {
    fn name(&self) -> &str {
        "Faraway"
    }

    fn on_device(&self) -> bool {
        self.0 == "two"
    }

    async fn model_on_device(&self, _: &str) -> Result<bool, EngineError> {
        match self.0 {
            "three" => Err(EngineError::Policy { message: "On-device only is on.".into() }),
            _ => Ok(false),
        }
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, EngineError> {
        Ok(vec![])
    }

    async fn stream(
        &self,
        request: &ChatRequest,
        _: &(dyn Fn(Delta) + Send + Sync),
        _: &CancellationToken,
    ) -> Result<Turn, EngineError> {
        assert_eq!(request.model, self.0);
        assert!(request.tools.is_empty() && request.system.contains("Gmail"), "{}", request.system);
        let text = json!({"name": "Scout", "purpose": "Finds leads.", "apps": [{"name": "Nonesuch"}]}).to_string();
        Ok(Turn { blocks: vec![Block::Text { text }], stop: Stop::End, usage: Usage::default() })
    }
}

impl Models for Drafter {
    fn provider(&self, label: &str) -> Result<Arc<dyn Provider>, EngineError> {
        let model = ["two", "three"].into_iter().find(|model| label.ends_with(model)).unwrap_or("one");
        Ok(Arc::new(Self(model)))
    }
}

#[tokio::test]
async fn a_sentence_is_drafted_by_the_chosen_model_recorded_and_nothing_is_hired() {
    let case = Case::new();
    let models = ["Local tools", "Faraway · one", "Faraway · two", "Faraway · three"];
    let models = RwLock::new(models.map(String::from).to_vec());
    let me = case.serve_with(Config { models, ..config(OWNER) }, 0, None).await;
    let wid = me.post("/api/workspaces", json!({"name": "Studio"})).await["id"].as_str().unwrap().to_string();
    let background = me.state.start(Arc::new(Drafter("one")));
    let url = format!("/api/w/{wid}/draft-agent");
    let sentence = json!({"sentence": "Find leads in Toronto"});

    // With no model chosen the window is told so, and nothing is sent anywhere.
    assert_eq!(me.post(&url, sentence.clone()).await, json!({"model": ""}));

    me.act(&wid, "settings", json!({"group": "workspace", "values": {"model": "Faraway · one"}})).await;
    let made = me.post(&url, sentence.clone()).await;
    assert_eq!(made["model"], "Faraway · one");
    assert_eq!((made["draft"]["name"].as_str(), &made["draft"]["dropped"]), (Some("Scout"), &json!(["Nonesuch"])));
    let state = me.get(&format!("/api/w/{wid}")).await;
    let agents = state["entries"].as_array().unwrap().iter().filter(|e| e["kind"] == "agent").count();
    assert_eq!(agents, 1);
    let rows = || -> Vec<String> {
        case.store.read(|db| {
            let sql = "SELECT outcome FROM action_record WHERE kind='send' AND destination='Faraway' ORDER BY rowid";
            let found = db.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
            Ok(found)
        })
        .unwrap()
    };
    // One row before it left and one for how it ended.
    assert_eq!(rows(), ["started", "done"]);

    let choose = async |model: &str| {
        me.act(&wid, "settings", json!({"group": "workspace", "values": {"model": model}})).await;
    };
    // Refused before it could leave: nothing is written as sent.
    choose("Faraway · three").await;
    refused(me.try_post(&url, sentence.clone()).await, 502).await;
    assert_eq!(rows().len(), 2);
    // A server on this computer that passes the model on to a cloud: the sentence leaves.
    choose("Faraway · two").await;
    me.post(&url, sentence).await;
    assert_eq!(rows(), ["started", "done", "started", "done"]);
    refused(me.try_post(&url, json!({"sentence": "  "})).await, 422).await;
    tokio::task::spawn_blocking(move || background.stop()).await.unwrap();
}
