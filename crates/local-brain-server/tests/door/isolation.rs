//! Every path of the table that ships, asked by a stranger, by a member who holds somebody else's
//! ids, by an admin of the workspace and by the owner of the server. `--nocapture` prints who may do
//! what. All people and words are made up.

use std::time::Duration;

use crate::case::{Browser, Case, PASSWORD, Start, refused};
use crew_core::module;
use local_brain_server::door::rules::{RULES, Who};
use reqwest::Method;
use serde_json::{Value, json};

/// Stands in every private thing of one person. No other answer may hold it.
const SECRET: &str = "vics-own-7f3a";
const VIC: &str = "vic@example.invalid";
const METHODS: [Method; 5] = [Method::GET, Method::POST, Method::PUT, Method::PATCH, Method::DELETE];

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_else(|| panic!("no id in {value}")).to_string()
}

/// What one person keeps to themselves: in their notes, and in workspaces that others are in too.
struct Kept {
    studio: String,
    /// A workspace the other member and the admin are not in.
    board: String,
    note: String,
    version: String,
    file: String,
    trashed: String,
    task: String,
    meeting: String,
    view: String,
    folder: String,
    export: String,
    /// The private uploads, pages and schedules of the two workspaces, as (workspace, id), and the
    /// group of skipped times of each schedule.
    files: Vec<(String, String)>,
    pages: Vec<(String, String)>,
    schedules: Vec<(String, String, i64)>,
    /// Private items of the two workspaces: the workspace, the id and the version.
    items: Vec<(String, String, i64)>,
}

/// The version of an item, as the person who has it reads it.
async fn version_of(vic: &Browser, workspace: &str, id: &str) -> i64 {
    let item = vic.get(&format!("/api/w/{workspace}/item/{id}")).await;
    item["version"].as_i64().or(item["item"]["version"].as_i64()).unwrap_or_else(|| panic!("no version in {item}"))
}

/// Says the private words in a chat and waits until the answer is over, so that nothing of it
/// changes while the others try.
async fn said_in(vic: &Browser, workspace: &str, target: &str) -> (String, String) {
    let state = vic.get(&format!("/api/w/{workspace}")).await;
    let entries = state["entries"].as_array().expect("entries");
    let thread = entries.iter().find(|entry| entry["kind"] == "thread" && entry["target"] == target);
    let thread = text(&thread.unwrap_or_else(|| panic!("no chat for {target}: {state}"))["id"]);
    let job = vic.act(workspace, "job.send", json!({"thread": thread, "prompt": SECRET})).await;
    let job = text(&job["id"]);
    for _ in 0..200 {
        let now = vic.get(&format!("/api/w/{workspace}/item/{job}")).await;
        let status = now["status"].as_str().or(now["item"]["status"].as_str()).expect("a status");
        if !["queued", "running"].contains(&status) {
            return (thread, job);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the answer in {target} never ended");
}

async fn uploaded(vic: &Browser, workspace: &str) -> String {
    let file = reqwest::multipart::Part::bytes(SECRET.as_bytes().to_vec()).file_name(format!("{SECRET}.csv"));
    let form = reqwest::multipart::Form::new().part("file", file);
    // Browsers send the exact size, and the server needs it.
    let request = vic.request(Method::POST, &format!("/api/w/{workspace}/upload")).multipart(form);
    let response = request.send().await.unwrap();
    assert_eq!(response.status(), 200);
    text(&response.json::<Value>().await.unwrap()["id"])
}

async fn kept(case: &Case, owner: &Browser, vic: &Browser, studio: &str, board: &str) -> Kept {
    let save = json!({"title": SECRET, "body": format!("{SECRET} one\n- [ ] {SECRET}")});
    let note = text(&vic.post("/api/notes", save).await["note"]["id"]);
    vic.post("/api/notes", json!({"id": note, "title": SECRET, "body": format!("{SECRET} two")})).await;
    let versions = vic.get(&format!("/api/notes/{note}/versions")).await;
    let version = text(&versions["versions"][0]["id"]);
    let attached = json!({"filename": "kept.txt", "contentBase64": "dmljcy1vd24tN2YzYQ=="});
    let attached = vic.post(&format!("/api/notes/{note}/attachments"), attached).await;
    let file = text(&attached["attachment"]["id"]);
    vic.post(&format!("/api/notes/{note}/template"), json!({"name": SECRET})).await;
    let trashed = text(&vic.post("/api/notes", json!({"title": "Gone", "body": SECRET})).await["note"]["id"]);
    let dropped = vic.request(Method::DELETE, &format!("/api/notes/{trashed}")).send().await.unwrap();
    assert!(dropped.status().is_success(), "{}", dropped.status());
    let trashed = text(&vic.get("/api/trash").await["items"][0]["id"]);
    let task = text(&vic.post("/api/tasks", json!({"title": SECRET})).await["task"]["id"]);
    let meeting = json!({"title": SECRET, "transcript": SECRET});
    let meeting = text(&vic.post("/api/meetings", meeting).await["meeting"]["id"]);
    let view = json!({"title": SECRET, "prompt": SECRET, "lens": "list"});
    let view = text(&vic.post("/api/views", view).await["view"]["id"]);
    let folder = json!({"id": "vic-folder", "name": SECRET, "icon": "Star"});
    vic.post("/api/smart-folders", folder).await;

    let (mut items, mut files, mut pages, mut schedules) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for workspace in [studio, board] {
        let todo = text(&vic.act(workspace, "todo.create", json!({"title": SECRET})).await["id"]);
        let agent = vic.act(workspace, "agent.hire", json!({"name": SECRET, "purpose": SECRET})).await;
        let agent = text(&agent["id"]);
        let page = vic.act(workspace, "artifact.create", json!({"name": SECRET, "text": SECRET})).await;
        let page = text(&page["id"]);
        let file = uploaded(vic, workspace).await;
        // A room of their own: the others of the workspace are not in it.
        let room = json!({"name": SECRET, "agents": [agent]});
        let room = text(&vic.act(workspace, "room.save", room).await["id"]);
        let plan = json!({"agent": agent, "name": SECRET, "prompt": SECRET, "frequency": "Daily", "at": "09:00"});
        let schedule = text(&vic.act(workspace, "schedule.save", plan).await["id"]);
        // Skipped times, put there from the side: a server only makes them after being off.
        let gap = case.store().edit(workspace, VIC, |ctx| {
            let mut item = ctx.get(&schedule, "schedule")?;
            crew_core::schedule_log::skipped(ctx, &mut item, "away", &[1, 2])?;
            Ok(crew_core::schedule_log::recent(ctx, &schedule)?[0]["id"].clone())
        });
        let gap = gap.unwrap().as_i64().expect("a group of skipped times");
        let mut made = vec![todo, agent.clone(), page.clone(), file.clone(), room.clone(), schedule.clone()];
        for target in [&agent, &room] {
            let (thread, job) = said_in(vic, workspace, target).await;
            made.extend([thread, job]);
        }
        for id in made {
            let version = version_of(vic, workspace, &id).await;
            items.push((workspace.to_string(), id, version));
        }
        files.push((workspace.to_string(), file));
        pages.push((workspace.to_string(), page));
        schedules.push((workspace.to_string(), schedule, gap));
    }

    let export = text(&vic.post("/api/exports", json!({"previous": ""})).await["id"]);
    for _ in 0..200 {
        if vic.get("/api/exports").await["state"] == "ready" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(vic.get("/api/exports").await["state"], "ready");
    // The owner is in both workspaces and keeps nothing of this.
    assert!(!owner.get(&format!("/api/w/{board}")).await.to_string().contains(SECRET));
    Kept {
        studio: studio.into(),
        board: board.into(),
        note,
        version,
        file,
        trashed,
        task,
        meeting,
        view,
        folder: "vic-folder".into(),
        export,
        files,
        pages,
        schedules,
        items,
    }
}

/// Every address that hands out a private upload, page or schedule by its id.
fn downloads(kept: &Kept) -> Vec<String> {
    let files = kept.files.iter().flat_map(|(workspace, id)| {
        [format!("/api/w/{workspace}/files/{id}"), format!("/api/w/{workspace}/preview/{id}?version=1")]
    });
    let pages = kept.pages.iter().flat_map(|(workspace, id)| {
        [format!("/api/w/{workspace}/files/{id}"), format!("/api/w/{workspace}/history/{id}")]
    });
    let gaps = kept.schedules.iter().map(|(workspace, id, gap)| format!("/api/w/{workspace}/schedules/{id}/gaps/{gap}"));
    files.chain(pages).chain(gaps).collect()
}

/// Everything of theirs, to be compared once everybody else has tried.
async fn held(vic: &Browser, kept: &Kept) -> String {
    let note = &kept.note;
    let mut paths = vec![
        format!("/api/notes/{note}"),
        format!("/api/notes/{note}/versions"),
        format!("/api/notes/{note}/attachments/{}", kept.file),
        format!("/api/templates/{SECRET}"),
        "/api/trash".into(),
        "/api/meetings".into(),
        "/api/smart-folders".into(),
        "/api/exports".into(),
    ];
    paths.extend(downloads(kept));
    paths.extend(kept.items.iter().map(|(workspace, id, _)| format!("/api/w/{workspace}/item/{id}")));
    let mut held = String::new();
    for path in paths {
        let response = vic.try_get(&path).await;
        let status = response.status();
        assert!(status.is_success(), "{path}: {status}");
        held += &format!("{path} {}\n", response.text().await.unwrap());
    }
    let overview = vic.get("/api/search?q=vics").await;
    held += &overview["results"].as_array().map_or(0, Vec::len).to_string();
    held
}

/// The addresses of a rule, with the ids of the other person in every place for one.
fn addresses(path: &str, kept: &Kept) -> Vec<String> {
    let id = [
        ("/api/tasks/", &kept.task),
        ("/api/meetings/", &kept.meeting),
        ("/api/views/", &kept.view),
        ("/api/smart-folders/", &kept.folder),
        ("/api/trash/", &kept.trashed),
    ];
    let id = id.iter().find(|(start, _)| path.starts_with(start)).map_or(&kept.note, |(_, id)| id);
    let keys: Vec<&str> = match path.starts_with("/api/exports/") {
        true => vec![&kept.export],
        false => kept.items.iter().map(|(_, id, _)| id.as_str()).collect(),
    };
    let filled = path
        .replace("{id}", id)
        .replace("{version}", &kept.version)
        .replace("{file}", &kept.file)
        .replace("{name}", SECRET)
        .replace("{message}", "1")
        .replace("{index}", "0")
        .replace("{provider}", "google")
        .replace("{source}", "mail")
        .replace("{gap}", &kept.schedules[0].2.to_string())
        .replace("{*rest}", "anything");
    // Without it the viewer stops at the question and never asks whose file it is.
    let filled = if path.ends_with("/preview/{key}") { filled + "?version=1" } else { filled };
    let mut all = vec![filled];
    for (mark, values) in [("{wid}", vec![kept.studio.as_str(), kept.board.as_str()]), ("{key}", keys)] {
        if path.contains(mark) {
            all = all.iter().flat_map(|one| values.iter().map(move |value| one.replace(mark, value))).collect();
        }
    }
    all
}

/// A body that gets past the reading of it, so that the question of whose it is gets asked.
fn body(path: &str, kept: &Kept) -> Value {
    let end = path.rsplit('/').next().unwrap_or_default();
    match end {
        "pin" => json!({"pinned": true}),
        "folder" => json!({"folder": "Elsewhere"}),
        "lock" | "unlock" => json!({"passphrase": "somebody else's words"}),
        "toggle" => json!({"index": 0}),
        "link-mention" => json!({"source_note_id": kept.note}),
        "template" => json!({"name": "Taken"}),
        "attachments" => json!({"filename": "added.txt", "contentBase64": "aGk="}),
        "{id}" if path.starts_with("/api/tasks/") || path.starts_with("/api/meetings/") => json!({"title": "Taken"}),
        "{wid}" if path.starts_with("/api/invitations/") => json!({"accept": true}),
        _ => json!({}),
    }
}

/// One answer: its status, and what a person would read in it. A stream is read once.
async fn asked(browser: &Browser, method: Method, path: &str, body: &Value) -> (u16, String) {
    let writes = method != Method::GET;
    let mut request = browser.request(method, path);
    if writes {
        request = request.json(body);
    }
    let mut response = request.send().await.unwrap_or_else(|error| panic!("{path}: {error}"));
    let status = response.status().as_u16();
    let stream = response.headers().get("content-type").is_some_and(|kind| kind == "text/event-stream");
    let read = match stream {
        true => response.chunk().await.ok().flatten().unwrap_or_default().to_vec(),
        false => response.bytes().await.unwrap_or_default().to_vec(),
    };
    (status, String::from_utf8_lossy(&read).into_owned())
}

fn word(status: u16, said: &str) -> String {
    match status {
        200..=299 => "yes".into(),
        400 | 409 | 422 => "asks".into(),
        401 if said.contains("\"signIn\"") => "sign in".into(),
        403 if said.contains("\"proof\"") => "password".into(),
        403 => "no".into(),
        404 => "not there".into(),
        other => other.to_string(),
    }
}

#[tokio::test]
async fn nobody_reaches_what_is_somebody_elses() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let owner = case.owner().await;
    let studio = text(&owner.post("/api/workspaces", json!({"name": "Studio"})).await["id"]);
    let board = text(&owner.post("/api/workspaces", json!({"name": "Board"})).await["id"]);
    let admin = case.invited(&owner, &studio, "ada@example.invalid").await;
    owner.act(&studio, "people.role", json!({"address": "ada@example.invalid", "role": "admin"})).await;
    let sam = case.invited(&owner, &studio, "sam@example.invalid").await;
    let vic = case.invited(&owner, &studio, VIC).await;
    owner.act(&board, "people.invite", json!({"address": VIC})).await;
    vic.post(&format!("/api/invitations/{board}"), json!({"accept": true})).await;
    let kept = kept(&case, &owner, &vic, &studio, &board).await;
    let before = held(&vic, &kept).await;

    let stranger = case.browser();
    let people = [("stranger", &stranger), ("member", &sam), ("admin", &admin), ("owner", &owner)];
    let mut table = vec![format!("{:<72}{:<11}{:<11}{:<11}{:<11}", "what", "stranger", "member", "admin", "owner")];
    let mut leaked = Vec::new();
    let mut wrong = Vec::new();
    for rule in RULES {
        // The attacker's own account would be gone for the rest of the run.
        let removal = rule.path == "/api/account/removal";
        for method in METHODS {
            let reads = method == Method::GET;
            let who = if reads { rule.read } else { rule.write };
            if removal && !reads {
                continue;
            }
            for path in addresses(rule.path, &kept) {
                let body = body(rule.path, &kept);
                let mut words = Vec::new();
                for (name, browser) in people {
                    let (status, said) = asked(browser, method.clone(), &path, &body).await;
                    let expected = match (who, name) {
                        // AI tools post here with a key; a session is not one.
                        _ if rule.path == "/mcp" => status == if method == Method::POST { 401 } else { 405 },
                        // Liveness probe answered directly by the outer door on GET.
                        _ if rule.path == "/healthz" => status == if method == Method::GET { 200 } else { 405 },
                        // A page of the interface folder, not a route.
                        _ if !rule.path.starts_with("/api/") && rule.path != "/mcp" => status == 404,
                        (Who::Never, _) => status == 404,
                        // Open to anybody, and without the key it says nothing about what exists.
                        (Who::Anyone, _) => status == 404,
                        (_, "stranger") => status == 401,
                        (Who::Owner, "member" | "admin") => status == 403,
                        _ => status != 401 && status < 500,
                    };
                    if !expected {
                        wrong.push(format!("{name} {method} {path}: {status} {said}"));
                    }
                    // A search repeats the question.
                    let said_without_question = said.replace(&format!("\"query\":\"{SECRET}\""), "");
                    let asked_for_it = path.contains(SECRET) && status >= 400;
                    if said_without_question.contains(SECRET) && !asked_for_it {
                        leaked.push(format!("{name} {method} {path}: {said}"));
                    }
                    words.push(word(status, &said));
                }
                // Lines for what is closed to all, or what the router has not, say nothing new.
                let absent = words[3] == "405";
                let first = path == addresses(rule.path, &kept)[0];
                if !absent && who != Who::Never && first {
                    let what = format!("{method} {}", rule.path);
                    table.push(format!("{what:<72}{:<11}{:<11}{:<11}{:<11}", words[0], words[1], words[2], words[3]));
                }
            }
        }
    }

    // Every action there is, aimed at the private things of the other person.
    let actions: Vec<&str> = module::all().flat_map(|module| module.actions).map(|action| action.name).collect();
    assert!(actions.len() > 100, "only {} actions", actions.len());
    for (name, browser) in &people {
        for (workspace, id, version) in &kept.items {
            for op in &actions {
                let path = format!("/api/w/{workspace}/action/{op}");
                let body = json!({"id": id, "version": version});
                let (status, said) = asked(browser, Method::POST, &path, &body).await;
                if status >= 500 || said.contains(SECRET) || (*name == "stranger" && status != 401) {
                    wrong.push(format!("{name} {op} on {id}: {status} {said}"));
                }
            }
        }
    }
    // Their uploads, pages and skipped times are there for them, and not there for anybody else.
    for path in downloads(&kept) {
        assert_eq!(vic.try_get(&path).await.status(), 200, "{path}");
        for (name, browser) in &people {
            let status = browser.try_get(&path).await.status().as_u16();
            let expected = if *name == "stranger" { 401 } else { 404 };
            assert_eq!(status, expected, "{name} {path}");
        }
    }
    for workspace in [&studio, &board] {
        let path = format!("/api/w/{workspace}/library-search");
        let query = json!({"query": SECRET});
        assert!(!vic.post(&path, query.clone()).await.as_array().expect("ids").is_empty(), "{workspace}");
        for (name, browser) in &people[1..] {
            let (status, said) = asked(browser, Method::POST, &path, &query).await;
            assert!(said == "[]" || status == 404, "{name} {path}: {status} {said}");
        }
    }
    // A question that names the words, and ids put into a body.
    for (name, browser) in &people[1..] {
        let (_, said) = asked(browser, Method::GET, &format!("/api/search?q={SECRET}"), &json!({})).await;
        let said = said.replace(&format!("\"query\":\"{SECRET}\""), "");
        assert!(!said.contains(SECRET), "{name} found: {said}");
        for (path, id) in [("/api/notes", &kept.note), ("/api/tasks", &kept.task)] {
            asked(browser, Method::POST, path, &json!({"id": id, "title": "Taken", "body": "Taken"})).await;
        }
    }

    // The person's own account is theirs to remove, and nobody else's.
    for (name, browser) in &people {
        let (status, said) = asked(browser, Method::GET, "/api/account/removal", &json!({})).await;
        assert!(!said.contains(SECRET), "{name}: {status} {said}");
    }

    println!("\n{}\n", table.join("\n"));
    let closed = RULES.iter().filter(|rule| rule.read == Who::Never && rule.write == Who::Never);
    let closed: Vec<_> = closed.map(|rule| rule.path).collect();
    println!("Closed to everybody, {} of {} paths:\n{}\n", closed.len(), RULES.len(), closed.join("\n"));
    assert!(wrong.is_empty(), "not as the table says:\n{}", wrong.join("\n"));
    assert!(leaked.is_empty(), "somebody else's words were shown:\n{}", leaked.join("\n"));
    assert_eq!(held(&vic, &kept).await, before, "something of theirs was changed");
    let mine = sam.get("/api/session").await;
    assert!(!mine["workspaces"].to_string().contains(&board), "{mine}");
}

/// The downloads of a person's own things are there, and an old sign-in can't carry them off.
#[tokio::test]
async fn a_download_asks_for_the_password_once_the_sign_in_is_old() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let owner = case.owner().await;
    let studio = text(&owner.post("/api/workspaces", json!({"name": "Studio"})).await["id"]);
    let member = case.invited(&owner, &studio, VIC).await;
    member.post("/api/notes", json!({"title": "Ferry times", "body": "Seven and nine."})).await;
    let export = text(&member.post("/api/exports", json!({"previous": ""})).await["id"]);
    for _ in 0..200 {
        if member.get("/api/exports").await["state"] == "ready" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let downloads = [format!("/api/exports/{export}"), format!("/api/w/{studio}/export"), "/api/export/noura".into()];
    case.let_pass(11 * 60_000);
    for path in &downloads {
        let body = refused(member.try_get(path).await, 403).await;
        assert_eq!(body["proof"], "export your data", "{path}");
    }
    let check = refused(member.try_post("/api/identity/check", json!({})).await, 403).await;
    assert_eq!(check["proof"], "export your data", "{check}");
    member.post("/api/door/confirm", json!({"password": PASSWORD})).await;
    assert_eq!(member.post("/api/identity/check", json!({})).await, json!({}));
    for path in &downloads {
        let response = member.try_get(path).await;
        assert_eq!(response.status(), 200, "{path}");
        assert!(!response.bytes().await.unwrap().is_empty(), "{path}");
    }
}
