//! A skill drafted from one sentence by the chosen model, for the person to review and save.

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use crew_core::model_run::Models;
use crew_core::{Error, Result, agents, valid};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Body, CrewState, Reply};

pub fn routes() -> Router<CrewState> {
    Router::new().route("/api/w/{wid}/skill-draft", post(draft))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sentence {
    sentence: String,
}

async fn draft(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Sentence>) -> Reply {
    state.touch().await?;
    let sentence = p.sentence.trim().to_string();
    valid((8..=600).contains(&sentence.chars().count()), "Describe the skill in one sentence.")?;
    // The model Mercury itself answers with in this workspace.
    let label = state.view(wid, |ctx| Ok(agents::lead(ctx)?.text("model").to_string())).await?;
    let none = "Choose a model for Mercury to draft skills, or fill in the form yourself.";
    valid(!label.is_empty() && label != "Local tools", none)?;
    let providers = state.providers.get().cloned();
    let provider = providers.ok_or_else(|| Error::new(422, none))?;
    let provider = provider.provider(&label).map_err(|why| Error::new(422, why.to_string()))?;
    let model = label.split_once(" · ").map_or(label.as_str(), |(_, model)| model);
    Ok(Json(written(&*provider, model, &sentence).await?))
}

const ASKED: &str = "Write one skill for an assistant from the person's sentence. Answer with JSON only: \
{\"name\": \"\", \"when\": \"\", \"tools\": [], \"instructions\": \"\"}. The name has at most five words. \
\"when\" is one sentence saying when to use it. \"tools\" lists only what it needs out of Brain, Attachments, \
Artifacts, Drafts, Memory, Delegation, Browser. \"instructions\" has numbered steps under \"Steps:\", then \
\"Check before answering:\" and \"Never:\". Keep it short. Never have it send, publish, pay or delete.";

const TOOLS: [&str; 7] = ["Brain", "Attachments", "Artifacts", "Drafts", "Memory", "Delegation", "Browser"];

/// The model's draft, reduced to the fields of a skill. Nothing is saved.
pub async fn written(provider: &dyn agent_engine::Provider, model: &str, sentence: &str) -> Result<Value> {
    use agent_engine::{Block, ChatRequest, Effort, Message, Role};
    let request = ChatRequest {
        model: model.into(),
        system: ASKED.into(),
        messages: vec![Message::text(Role::User, sentence)],
        tools: vec![],
        effort: Effort::Low,
        max_tokens: 1200,
    };
    let turn = provider.stream(&request, &|_| {}, &CancellationToken::new()).await;
    let turn = turn.map_err(|why| Error::new(502, why.to_string()))?;
    let answer: String = turn
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let unusable = || Error::new(422, "The model did not return a usable draft. Try again or fill in the form.");
    let object = answer.find('{').zip(answer.rfind('}')).and_then(|(a, b)| answer.get(a..=b));
    let drafted: Value = serde_json::from_str(object.ok_or_else(unusable)?).map_err(|_| unusable())?;
    let text = |key: &str, most: usize| {
        let value: String = drafted[key].as_str().unwrap_or("").trim().chars().take(most).collect();
        value
    };
    let (name, instructions) = (text("name", 80), text("instructions", 50_000));
    valid(!name.is_empty() && !instructions.is_empty(), &unusable().message)?;
    let tools: Vec<&str> = TOOLS
        .into_iter()
        .filter(|tool| drafted["tools"].as_array().is_some_and(|list| list.iter().any(|t| t == tool)))
        .collect();
    Ok(json!({"name": name, "when": text("when", 300), "tools": tools, "instructions": instructions}))
}
