//! One real reply from a local model through the whole job machine.
//! Needs Ollama with qwen2.5:1.5b: `cargo test -p crew-core --test ollama -- --ignored --nocapture`

use crate::jobs_base;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent_engine::{Block, ChatRequest, Delta, EngineError, ModelInfo, Provider, Role, Stop, Turn, Usage};
use crew_core::{Event, Models, Worker};
use futures::StreamExt;
use jobs_base::Crew;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

const LABEL: &str = "Ollama · qwen2.5:1.5b";

struct Ollama;

fn lost(_: impl std::fmt::Display) -> EngineError {
    EngineError::Unreachable { provider: "Ollama".into() }
}

#[async_trait::async_trait]
impl Provider for Ollama {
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
        let mut messages = vec![json!({"role": "system", "content": request.system})];
        for message in &request.messages {
            let role = if message.role == Role::User { "user" } else { "assistant" };
            for block in &message.blocks {
                if let Block::Text { text } = block {
                    messages.push(json!({"role": role, "content": text}));
                }
            }
        }
        let body = json!({"model": request.model, "messages": messages, "stream": true,
            "options": {"num_predict": request.max_tokens, "temperature": 0, "seed": 1}});
        let client = reqwest::Client::builder().no_proxy().build().map_err(lost)?;
        let sent = client.post("http://127.0.0.1:11434/api/chat").json(&body).send().await;
        let mut stream = sent.and_then(|r| r.error_for_status()).map_err(lost)?.bytes_stream();
        let (mut rest, mut said, mut usage) = (Vec::new(), String::new(), Usage::default());
        while let Some(part) = stream.next().await {
            rest.extend_from_slice(&part.map_err(lost)?);
            while let Some(end) = rest.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = rest.drain(..=end).collect();
                let line: Value = serde_json::from_slice(&line).map_err(lost)?;
                let text = line["message"]["content"].as_str().unwrap_or("");
                said += text;
                sink(Delta::Text(text.into()));
                if line["done"] == true {
                    usage.input = line["prompt_eval_count"].as_u64().unwrap_or(0) as _;
                    usage.output = line["eval_count"].as_u64().unwrap_or(0) as _;
                }
            }
        }
        Ok(Turn { blocks: vec![Block::Text { text: said }], stop: Stop::End, usage })
    }
}

struct Local;

impl Models for Local {
    fn provider(&self, _: &str) -> Result<Arc<dyn Provider>, EngineError> {
        Ok(Arc::new(Ollama))
    }
}

#[test]
#[ignore = "needs Ollama with qwen2.5:1.5b"]
fn a_local_model_answers_from_an_attached_file_and_remembers_the_turn() {
    let c = Crew::new();
    *c.store.config.models.write().unwrap() = vec!["Local tools".into(), LABEL.into()];
    c.change(&c.lead, json!({"model": LABEL, "effort": "Low"}));
    let worker = Worker::new(c.store.clone(), Arc::new(Local));
    let pieces = Arc::new(Mutex::new(Vec::new()));
    let (heard, mut events) = (pieces.clone(), c.store.events.subscribe());
    std::thread::spawn(move || {
        while let Ok(event) = events.blocking_recv() {
            if let Event::Delta { job, text, .. } = event {
                heard.lock().unwrap().push((job, text));
            }
        }
    });
    worker.start();
    let ask = |prompt: &str, options: Value| {
        let job = c.send_with(prompt, options);
        let limit = Instant::now() + Duration::from_secs(240);
        while !c.get(&job).has("ended") {
            assert!(Instant::now() < limit, "no reply: {:?}", c.get(&job));
            std::thread::sleep(Duration::from_millis(50));
        }
        let job = c.get(&job);
        println!(
            "{prompt}\n  {} in {} ms: {}",
            job.text("status"),
            job.int("ended") - job.int("started"),
            job.text("result")
        );
        println!("  usage {}", job.get("usage"));
        assert_eq!(job.text("status"), "completed");
        assert!(job.get("usage")["eval_count"].as_i64().unwrap() > 0);
        let pieces = pieces.lock().unwrap();
        let live: Vec<&str> = pieces.iter().filter(|(id, _)| *id == job.id).map(|(_, t)| t.as_str()).collect();
        println!("  {} live pieces", live.len());
        assert!(live.len() > 1);
        assert_eq!(live.concat(), job.text("result"));
        job
    };
    let file = c.file("Trip", "The ferry to Brisk Island leaves at 07:45 from pier nine.");
    let with = json!({"attachments": [file.id]});
    let first = ask("At what time does the ferry to Brisk Island leave? Answer with the time only.", with);
    assert!(first.text("result").contains("7:45"));
    let second = ask("Repeat the time you just gave me.", json!({}));
    assert_eq!(second.strings("historyIds"), [first.id]);
    assert!(second.text("result").contains("7:45"));
    worker.stop();
}
