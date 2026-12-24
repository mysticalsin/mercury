//! Backups as Settings shows them. The files themselves are never sent anywhere.

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use crew_core::backup::{self, Known};
use crew_core::{Error, Result, require};
#[cfg(feature = "desk")]
use crew_core::valid;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

use super::{Body, CrewState, Inner, Reply};
use crate::door::Visit;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    database: String,
    file: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/backups", get(show))
        .route("/api/backups/restore", post(restore))
        .route("/api/backups/cancel", post(cancel))
}

fn one(key: &str, name: &str, path: &Path, known: &Known, note: Option<String>) -> Value {
    // A file that can't be judged, such as a newer one, is explained in the note.
    let (damaged, note) = match backup::trouble(path, known) {
        Ok(damaged) => (damaged, note),
        Err(error) => (None, Some(error.message)),
    };
    json!({
        "key": key, "name": name, "folder": backup::folder(path), "damaged": damaged, "note": note,
        "planned": backup::planned(path), "backups": backup::list(path),
    })
}

fn listing(s: &Inner) -> Result<Value> {
    let restored = s.store.restored.as_ref().map(|done| match done {
        Ok(()) => "The backup you chose was restored.".to_owned(),
        Err(why) => why.message.clone(),
    });
    let note = [restored, s.unsaved.as_ref().map(|why| why.message.clone())];
    let note: Vec<String> = note.into_iter().flatten().collect();
    let note = (!note.is_empty()).then(|| note.join(" "));
    #[cfg_attr(not(feature = "desk"), allow(unused_mut))]
    let mut databases = vec![one("workspace", "Workspace", s.store.path(), &backup::workspace(), note)];
    #[cfg(feature = "desk")]
    {
        let hover = s.hover.database();
        if hover.exists() || !backup::list(&hover).is_empty() {
            databases.push(one("hover", "Hover memory", &hover, &super::hover::Hover::known(), None));
        }
    }
    Ok(json!({ "databases": databases }))
}

/// A restore puts back every workspace in the database, so it is for whoever owns all of them.
async fn owns_everything(state: &CrewState) -> Reply<()> {
    let others = "SELECT EXISTS(SELECT 1 FROM workspaces w WHERE NOT EXISTS(SELECT 1 FROM members m \
                  WHERE m.workspace=w.id AND m.address=? AND m.role='owner'))";
    state
        .read(move |db, s| {
            let others: bool = db.query_row(others, [&s.actor], |r| r.get(0))?;
            require(!others, 403, "Only the owner of every workspace here can restore a backup or cancel a restore.")
        })
        .await
}

async fn show(State(state): State<CrewState>) -> Reply {
    state.read(|_, _| Ok(())).await?;
    state.run(|s| listing(s).map(Json)).await
}

/// The owner of a server may, whatever became of the workspaces. Otherwise the workspaces decide.
async fn may_put_back(state: &CrewState, visit: Option<Extension<Visit>>) -> Reply<()> {
    match visit {
        Some(visit) if visit.owner => Ok(()),
        _ => owns_everything(state).await,
    }
}

async fn restore(State(state): State<CrewState>, visit: Option<Extension<Visit>>, Body(choice): Body<Choice>) -> Reply {
    may_put_back(&state, visit).await?;
    state
        .run(move |s| {
            let file = choice.file.as_str();
            if choice.database == "workspace" {
                // Put back at the next start, so nothing changes under running work.
                backup::plan(s.store.path(), &backup::workspace(), file)?;
                return Ok(Json(json!({ "restartNeeded": true })));
            }
            #[cfg(feature = "desk")]
            {
                valid(choice.database == "hover", "That database is not one of Mercury’s.")?;
                let (db, known) = (s.hover.database(), super::hover::Hover::known());
                s.hover.shutdown();
                if backup::trouble(&db, &known)?.is_some() {
                    backup::recover(&db, &known, Some(file))?;
                } else {
                    backup::restore(&db, &known, file)?;
                }
                Ok::<_, Error>(Json(json!({ "restartNeeded": false })))
            }
            #[cfg(not(feature = "desk"))]
            Err(Error::new(422, "That database is not one of Mercury’s."))
        })
        .await
}

async fn cancel(
    State(state): State<CrewState>,
    visit: Option<Extension<Visit>>,
    Body(Nothing {}): Body<Nothing>,
) -> Reply {
    may_put_back(&state, visit).await?;
    state.run(|s| backup::cancel(s.store.path()).map(|()| Json(json!({})))).await
}
