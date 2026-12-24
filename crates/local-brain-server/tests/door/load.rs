//! A company of twenty with a few thousand records. The times are printed: run it with `--nocapture`.

use std::time::{Duration, Instant};

use serde_json::json;

use crate::case::{Browser, Case, Feed};

const RECORDS: usize = 4000;

fn times(mut taken: Vec<Duration>) -> String {
    taken.sort();
    format!("median {:?}, slowest {:?}", taken[taken.len() / 2], taken[taken.len() - 1])
}

async fn person(case: &Case, owner: &Browser, workspace: &str, number: usize) -> (String, Browser) {
    let address = format!("person{number}@example.invalid");
    let browser = case.invited(owner, workspace, &address).await;
    (address, browser)
}

#[tokio::test]
async fn twenty_people_and_a_few_thousand_records() {
    let case = Case::new().await;
    let owner = case.owner().await;
    let make = async |name: &str| {
        owner.post("/api/workspaces", json!({"name": name})).await["id"].as_str().unwrap().to_string()
    };
    let (studio, lab) = (make("Studio").await, make("Lab").await);
    let (mut in_studio, mut in_lab) = (Vec::new(), Vec::new());
    for number in 0..19 {
        let (workspace, list) = if number < 9 { (&studio, &mut in_studio) } else { (&lab, &mut in_lab) };
        list.push(person(&case, &owner, workspace, number).await);
    }

    let store = case.store();
    let seeded = Instant::now();
    for (workspace, people) in [(&studio, &in_studio), (&lab, &in_lab)] {
        for (address, _) in people {
            store
                .edit(workspace, address, |ctx| {
                    for number in 0..RECORDS / 19 {
                        let title = format!("Record {number}");
                        crew_core::execute(ctx, "todo.create", json!({"title": title}))?;
                    }
                    Ok(())
                })
                .unwrap();
        }
    }
    let count: i64 = store.read(|db| Ok(db.query_row("SELECT count(*) FROM entries", [], |r| r.get(0))?)).unwrap();
    println!("20 people, 2 workspaces, {count} records, written in {:?}", seeded.elapsed());

    let (mut studio_feeds, mut lab_feeds) = (Vec::new(), Vec::new());
    for (_, browser) in &in_studio {
        studio_feeds.push(Feed::open(browser).await);
    }
    for (_, browser) in &in_lab {
        lab_feeds.push(Feed::open(browser).await);
    }
    let (mut writes, mut woken) = (Vec::new(), Vec::new());
    for _ in 0..30 {
        let started = Instant::now();
        owner.act(&studio, "todo.create", json!({"title": "Now"})).await;
        writes.push(started.elapsed());
        for feed in &mut studio_feeds {
            assert_eq!(feed.woken().await, studio);
        }
        woken.push(started.elapsed());
    }
    // The first thing the other workspace hears is its own change: it slept through all thirty.
    owner.act(&lab, "todo.create", json!({"title": "Now"})).await;
    for feed in &mut lab_feeds {
        assert_eq!(feed.woken().await, lab);
    }
    println!("one write, 30 times: {}", times(writes));
    println!("write until all {} windows of its workspace heard: {}", studio_feeds.len(), times(woken));
    println!("windows of the other workspace woken by those 30 writes: 0 of {}", lab_feeds.len());

    let member = &in_studio[0].1;
    for (what, path) in [("revision check", format!("/api/w/{studio}/revision")), ("whole workspace", format!("/api/w/{studio}"))] {
        let mut taken = Vec::new();
        for _ in 0..10 {
            let started = Instant::now();
            member.get(&path).await;
            taken.push(started.elapsed());
        }
        println!("{what}: {}", times(taken));
    }

    let started = Instant::now();
    owner.post("/api/door/people/off", json!({"address": in_studio[0].0})).await;
    println!("switching off a person with {} records: {:?}", RECORDS / 19, started.elapsed());
    assert!(studio_feeds[0].ends().await);
}
