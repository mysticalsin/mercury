use std::time::Duration;

use crew_core::Event;
use reqwest::Response;
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::case::{Case, OTHER, OWNER, Server};

pub struct Feed(Response, String);

impl Feed {
    pub async fn open(server: &Server) -> Self {
        let reply = server.try_get("/api/events").await;
        assert_eq!(reply.headers()["content-type"], "text/event-stream");
        let mut feed = Self(reply, String::new());
        assert_eq!(feed.next().await, Some(("revision".into(), json!({"workspace": ""}))));
        feed
    }

    /// The next event, or `None` when the stream ended.
    pub async fn next(&mut self) -> Option<(String, Value)> {
        // One limit for the whole wait, because heartbeats would restart a limit per part.
        timeout(Duration::from_secs(30), self.wait()).await.expect("an event")
    }

    async fn wait(&mut self) -> Option<(String, Value)> {
        loop {
            if let Some((frame, rest)) = self.1.split_once("\n\n") {
                let field = |name: &str| frame.lines().find_map(|line| line.strip_prefix(name)).map(str::trim);
                let found = field("event:").map(|name| {
                    (name.to_string(), serde_json::from_str(field("data:").unwrap()).unwrap())
                });
                self.1 = rest.to_string();
                if found.is_some() {
                    return found;
                }
                continue;
            }
            let part = self.0.chunk().await.ok()??;
            self.1 += std::str::from_utf8(&part).unwrap();
        }
    }
}

fn delta(wid: &str, owner: &str, text: &str) -> Event {
    Event::Delta { workspace: wid.into(), owner: owner.into(), job: "job-1".into(), shared: false, thinking: false, text: text.into() }
}

#[tokio::test]
async fn a_member_only_gets_their_own_deltas_and_workspaces() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let mut feed = Feed::open(&me).await;
    me.post("/api/workspaces", json!({"name": "Second"})).await;
    assert_eq!(feed.next().await.unwrap(), ("revision".into(), json!({"workspace": ""})));
    let events = &me.state.store.events;
    events.send(delta(&wid, OTHER, "Somebody else's words")).unwrap();
    events.send(Event::Revision { workspace: "not-mine".into(), only: None }).unwrap();
    events.send(delta(&wid, OWNER, "Mine")).unwrap();
    events.send(Event::Revision { workspace: wid.clone(), only: None }).unwrap();
    let expected = json!({"workspace": wid, "job": "job-1", "thinking": false, "text": "Mine"});
    assert_eq!(feed.next().await.unwrap(), ("delta".into(), expected));
    assert_eq!(feed.next().await.unwrap(), ("revision".into(), json!({"workspace": wid})));
}

#[tokio::test]
async fn a_window_that_falls_behind_is_told_to_refresh() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let mut feed = Feed::open(&me).await;
    // More than the channel keeps, sent before the stream can run again.
    for number in 0..5000 {
        me.state.store.events.send(delta(&wid, OWNER, &number.to_string())).unwrap();
    }
    while feed.next().await.expect("the stream continues").0 != "revision" {}
}

/// A host cuts a connection that says nothing for a while, also when it is others who are busy.
#[tokio::test]
async fn a_quiet_window_gets_a_sign_of_life_while_others_work() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let mut feed = Feed::open(&me).await;
    let events = me.state.store.events.clone();
    let others = tokio::spawn(async move {
        loop {
            let _ = events.send(delta(&wid, OTHER, "Somebody else's words"));
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    });
    let sign = async { while !feed.0.chunk().await.unwrap().expect("the stream goes on").starts_with(b":") {} };
    timeout(Duration::from_secs(20), sign).await.expect("a sign of life");
    others.abort();
}

#[tokio::test]
async fn the_stream_ends_with_the_session_and_with_the_server() {
    let case = Case::new();
    let me = case.serve(OWNER).await;
    let peer = case.serve(OWNER).await;
    let mut feed = Feed::open(&peer).await;
    let end = json!({"current": me.local["id"], "mode": "other", "targets": [peer.local["id"]], "confirm": OWNER});
    me.post("/api/account/sign-out", end).await;
    peer.state.store.events.send(Event::Revision { workspace: String::new(), only: None }).unwrap();
    assert_eq!(feed.next().await, None);
    let mut feed = Feed::open(&me).await;
    me.state.close();
    while let Some((name, _)) = feed.next().await {
        assert_eq!(name, "revision");
    }
}
