//! A draft agent from one sentence, written by the person's chosen model. Nothing is hired here.

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use crew_core::actions::{self, Act};
use crew_core::fields::Text;
use crew_core::jobs::LOCAL;
use crew_core::{Error, agents, drafting};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Body, CrewState, Reply};

pub fn routes() -> Router<CrewState> {
    Router::new().route("/api/w/{wid}/draft-agent", post(draft))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sentence {
    sentence: Text<1, 1800>,
}

/// `{"model": ""}` when no model is chosen. The window then makes its own simple draft and says so.
async fn draft(State(state): State<CrewState>, Path(wid): Path<String>, Body(p): Body<Sentence>) -> Reply {
    let label = state
        .edit(wid.clone(), |ctx| {
            let lead = agents::lead(ctx)?;
            let workspace = ctx.options.get("model").and_then(Value::as_str).unwrap_or(LOCAL);
            let chosen = if lead.text("model") == LOCAL { workspace } else { lead.text("model") };
            let known = ctx.config.models().iter().any(|model| model == chosen);
            Ok(if known && chosen != LOCAL { chosen.to_string() } else { String::new() })
        })
        .await?;
    if label.is_empty() {
        return Ok(Json(json!({"model": ""})));
    }
    let models = state.models.get().cloned().ok_or_else(|| Error::new(503, "Models are still starting."))?;
    let provider = models.provider(&label).map_err(|error| Error::new(502, error.to_string()))?;
    let model = label.split_once(" · ").map_or(label.as_str(), |(_, model)| model);
    // Also asks the gate, so a sentence that may not leave is refused before anything is written. A
    // server on this computer can pass a model on to a cloud.
    let here = provider.model_on_device(model).await.map_err(|error| Error::new(502, error.to_string()))?;
    let leaving = (!here).then(|| (provider.name().to_string(), label.clone()));
    if let Some(to) = &leaving {
        // The sentence leaves this computer, so the row is written first.
        record(&state, &wid, to, "asked for a draft", "started").await?;
    }
    let draft = drafting::draft(&*provider, model, &p.sentence).await;
    if let Some(to) = &leaving {
        let outcome = if draft.is_ok() { "done" } else { "failed or unknown" };
        if record(&state, &wid, to, "", outcome).await.is_err() {
            tracing::warn!("how a draft request ended was not recorded");
        }
    }
    let draft = draft?;
    Ok(Json(json!({"model": label, "draft": draft})))
}

/// One row about the sentence that went to `to`, a provider and the model's label.
async fn record(
    state: &CrewState,
    wid: &str,
    to: &(String, String),
    decision: &'static str,
    outcome: &'static str,
) -> Reply<()> {
    let (name, model) = to.clone();
    state
        .edit(wid.to_string(), move |ctx| {
            let act = Act {
                kind: "send",
                agent: "Mercury",
                model: &model,
                destination: &name,
                decision,
                outcome,
                ..Act::default()
            };
            actions::add(ctx, &act)
        })
        .await
}
