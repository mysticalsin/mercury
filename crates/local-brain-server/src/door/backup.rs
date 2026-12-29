//! The server's own page about itself and its backups, and "Restore from a backup" on a server
//! nobody has joined yet.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use crew_core::actions::{self, Act};
use crew_core::keep::server;
use crew_core::{Error, Result, headroom};
use futures::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tower_http::services::ServeFile;

use super::Inner;
use super::alert;
use super::accounts::{fresh, member, owner, said};
use super::checks::{changes, needs_proof, refused};

type Door = State<Arc<Inner>>;
type Answer = std::result::Result<Response, Response>;

/// The largest backup that can be handed to the first page.
const UPLOAD: u64 = 20 << 30;

pub(super) fn routes() -> Router<Arc<Inner>> {
    let small = Router::new()
        .route("/api/admin/status", get(status))
        .route("/api/admin/backup", post(make))
        .route("/api/admin/schedules/start", post(start_schedules))
        .route("/api/admin/backup/check", post(check))
        .route("/api/admin/backup/key", post(key))
        .route("/api/admin/backup/copies", post(copies))
        .route("/api/admin/backup/newest", get(newest))
        .route("/api/admin/backup/newest/file", get(file))
        .layer(DefaultBodyLimit::max(64 * 1024));
    small.route("/api/door/restore", post(restore).layer(DefaultBodyLimit::disable()))
}

impl Inner {
    /// The data folder and the key that backups need.
    pub(super) fn keeping(&self) -> Result<(std::path::PathBuf, String)> {
        let secret = self.options.secret.clone();
        let secret = secret.ok_or_else(|| Error::new(409, "This server has no secret key, so it can make no backups."))?;
        Ok((self.data.clone(), secret))
    }

    /// The nightly backup and the weekly check, when one is owed.
    pub(super) fn keep(&self) {
        let free = headroom::free(&self.store.config, &self.data);
        let short = free.is_some_and(|free| free < headroom::reserve(&self.store.config, &self.data, false));
        self.low.store(short, Ordering::Relaxed);
        if short {
            self.alerts.send(alert::ROOM, self.now());
        }
        let Ok((data, secret)) = self.keeping() else { return };
        let done = server::nightly(&data, &secret, self.now()).and_then(|_| server::weekly(&data, &secret, self.now()));
        if let Err(error) = done {
            tracing::error!("backup: {}", error.message);
            self.alerts.send(alert::BACKUP, self.now());
        }
    }

    fn overview(&self) -> Result<Value> {
        let free = headroom::free(&self.store.config, &self.data);
        let under = |needed: u64| free.is_some_and(|free| free < needed);
        let room = json!({
            "short": under(headroom::reserve(&self.store.config, &self.data, true)),
            "update": !under(server::update_needs(&self.data)),
        });
        Ok(json!({"room": room,
            "version": env!("CARGO_PKG_VERSION"), "address": self.address, "free": free,
            "people": self.accounts.people(self.now())?.len(), "backup": server::status(&self.data)?,
            "resting": self.store.read(server::resting)?,
        }))
    }
}

/// Only the owner. `reason` asks for a sign-in of the last ten minutes on top.
async fn owned(door: &Arc<Inner>, request: Request, reason: Option<&str>) -> std::result::Result<(String, Vec<u8>), Response> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Said {
        #[serde(default)]
        again: bool,
    }
    let reads = request.method() == axum::http::Method::GET;
    let (session, again) = if reads {
        let (session, ..) = door.visitor(request.method(), request.headers()).await?;
        owner(&session)?;
        if let Some(reason) = reason
            && !door.fresh(&session)
        {
            return Err(super::checks::needs_proof(reason));
        }
        (session, false)
    } else if let Some(reason) = reason {
        let (session, _, said): (_, _, Said) = fresh(door, request, reason).await?;
        owner(&session)?;
        (session, said.again)
    } else {
        let (session, _, said, ..): (_, _, Said, _, _) = member(door, request).await?;
        owner(&session)?;
        (session, said.again)
    };
    Ok((session.person.address, vec![u8::from(again)]))
}

async fn status(State(door): Door, request: Request) -> Answer {
    owned(&door, request, None).await?;
    door.run(Inner::overview).await.map(|value| Json(value).into_response()).map_err(said)
}

async fn make(State(door): Door, request: Request) -> Answer {
    owned(&door, request, None).await?;
    let done = door.run(|door| {
        let (data, secret) = door.keeping()?;
        server::make(&data, &secret, door.now())?;
        door.overview()
    });
    done.await.map(|value| Json(value).into_response()).map_err(said)
}

async fn start_schedules(State(door): Door, request: Request) -> Answer {
    owned(&door, request, None).await?;
    let done = door.run(|door| {
        door.store.write(server::start_schedules)?;
        door.overview()
    });
    done.await.map(|value| Json(value).into_response()).map_err(said)
}

async fn check(State(door): Door, request: Request) -> Answer {
    owned(&door, request, None).await?;
    let done = door.run(|door| {
        let (data, secret) = door.keeping()?;
        server::verify(&data, &secret, None, door.now())?;
        door.overview()
    });
    done.await.map(|value| Json(value).into_response()).map_err(said)
}

/// A row in the record of actions, before something leaves the server.
fn note_down(door: &Inner, person: &str, kind: &str, outcome: &str) -> Result<()> {
    let act = Act { kind, destination: &door.host, decision: "approved", outcome, ..Act::default() };
    door.store.write(|db| actions::append(db, person, &act))
}

async fn key(State(door): Door, request: Request) -> Answer {
    let (person, again) = owned(&door, request, Some("see the backup key")).await?;
    let done = door.run(move |door| {
        let (data, secret) = door.keeping()?;
        note_down(door, &person, "setting", "the backup key was asked for")?;
        Ok(json!({"key": server::show_key(&data, &secret, again == [1], door.now())?}))
    });
    done.await.map(|value| Json(value).into_response()).map_err(said)
}

/// Lets the device that asks fetch the newest backup by itself from now on. It takes a password of
/// the last ten minutes, once. "Sign out" of that device ends it.
async fn copies(State(door): Door, request: Request) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Nothing {}
    let (session, _, Nothing {}) = fresh(&door, request, "let this device keep a copy of the backups").await?;
    owner(&session)?;
    let allowed = door.run(move |door| door.accounts.allow_copies(&session, door.now()));
    allowed.await.map_err(said)?;
    Ok(Json(json!({})).into_response())
}

/// The newest backup: its name, size, time and checksum, and whether the device that asks may fetch
/// it by itself.
async fn newest(State(door): Door, request: Request) -> Answer {
    let (session, ..) = door.visitor(request.method(), request.headers()).await?;
    owner(&session)?;
    let found = door.run(move |door| {
        let newest = server::newest(&door.data)?.ok_or_else(|| Error::new(404, "There is no backup yet."))?;
        let copies = door.accounts.keeps_copies(&session.id)?;
        Ok(json!({"name": newest.name, "size": newest.size, "made": newest.made, "sha256": newest.sha256, "copies": copies}))
    });
    found.await.map(|value| Json(value).into_response()).map_err(said)
}

/// Its bytes. A `Range` header goes on where a broken download stopped.
async fn file(State(door): Door, request: Request) -> Answer {
    let asked = request.headers().clone();
    let (session, ..) = door.visitor(request.method(), request.headers()).await?;
    owner(&session)?;
    // A recent password, or the right this device was given with one.
    if !door.fresh(&session) {
        let id = session.id.clone();
        if !door.run(move |door| door.accounts.keeps_copies(&id)).await.map_err(said)? {
            return Err(needs_proof("download a backup"));
        }
    }
    let person = session.person.address;
    let found = door.run(move |door| {
        let newest = server::newest(&door.data)?.ok_or_else(|| Error::new(404, "There is no backup yet."))?;
        note_down(door, &person, "sync", "a backup was downloaded")?;
        Ok((server::file_of(&door.data, &newest.name)?, newest.name))
    });
    let (path, name) = found.await.map_err(said)?;
    let mut again = Request::new(axum::body::Body::empty());
    *again.headers_mut() = asked;
    let Ok(mut response) = ServeFile::new(path).try_call(again).await else {
        return Err(refused(500, "The backup could not be read."));
    };
    let named = HeaderValue::from_str(&format!("attachment; filename=\"{name}\""));
    if let Ok(named) = named {
        response.headers_mut().insert(header::CONTENT_DISPOSITION, named);
    }
    Ok(response.map(axum::body::Body::new))
}

/// "Restore from a backup" on the first page of a server nobody has joined. It takes the link that
/// makes the first owner, so only whoever runs the server can use it.
async fn restore(State(door): Door, request: Request) -> Answer {
    changes(request.headers())?;
    let headers = request.headers().clone();
    let text = move |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let (code, key) = (text("x-owner-code"), text("x-backup-key"));
    drop(text);
    let body = request.into_body();
    let asked = code.clone();
    let empty = door.run(move |door| {
        door.keeping()?;
        if door.accounts.has_owner()? || door.accounts.link_for(&asked, door.now())?.is_some() {
            let why = "A backup can only be restored here on a new, empty server, with the link for its first owner.";
            return Err(Error::new(409, why));
        }
        Ok(())
    });
    empty.await.map_err(said)?;
    // One upload at a time, so that nobody fills the disk with several.
    let Ok(_one) = door.restoring.try_lock() else {
        return Err(refused(409, "A backup is being restored already."));
    };
    let folder = door.data.join("backups");
    let upload = folder.join(".upload");
    let written = async {
        fs::create_dir_all(&folder)?;
        let mut file = tokio::fs::File::create(&upload).await?;
        let mut stream = body.into_data_stream();
        let mut size = 0u64;
        while let Some(part) = stream.next().await {
            let part = part.map_err(std::io::Error::other)?;
            size += part.len() as u64;
            let free = crew_core::storage::free_space(&folder).unwrap_or(u64::MAX);
            if size > UPLOAD || free < (64 << 20) {
                return Err(std::io::ErrorKind::StorageFull.into());
            }
            file.write_all(&part).await?;
        }
        file.flush().await
    };
    let written: std::io::Result<()> = written.await;
    let done = match written {
        Err(error) if error.kind() == std::io::ErrorKind::StorageFull => {
            Err(Error::new(507, "There is not enough room on this server for that file."))
        }
        Err(_) => Err(Error::new(400, "The file did not arrive whole. Try again.")),
        Ok(()) => {
            let upload = upload.clone();
            door.run(move |door| {
                let (data, secret) = door.keeping()?;
                // Asked again at the end: the file may have taken an hour to arrive.
                let restored = server::prepare_if(&data, &secret, &upload, &key, door.now(), |mark| {
                    door.accounts.use_for_restore(&code, door.now(), mark)
                })?;
                // What is ready is taken into use at the next start, which this asks for. Here, so
                // that it happens also when the browser has gone.
                door.again.cancel();
                Ok(restored)
            })
            .await
        }
    };
    let _ = fs::remove_file(&upload);
    let restored = done.map_err(said)?;
    Ok(Json(json!(restored)).into_response())
}
