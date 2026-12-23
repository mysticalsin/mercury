//! Deterministic page changes, page chats and their reviewed revisions.

use agent_engine::{Block, Stop, Turn, Usage};
use crew_core::library;
use crew_core::page_edits::{literal, revise};
use crew_core::Entry;
use serde_json::{Value, json};

use crate::jobs_base::{Crew, FIXTURE, OTHER, OWNER, Reply, rev};
use crate::{act, at, page, refused};

const BOARD: &str = "# Board\n\n## Team\n\nTwo people joined. A third starts later.\n\n\
## Revenue\n\nOrders grew. Returns stayed flat.\n\n### Monthly\n\nMarch\n\n\
## Operations\n\n- Two sites. One in trial.\n\n```chart\nSite | 4\n```";

#[test]
fn a_whole_section_moves_with_its_descendants_lists_and_blocks() {
    let (tool, arg) = literal("Shorter, and put revenue first.").unwrap();
    let changed = revise(BOARD, tool, &arg).unwrap();
    assert!(changed.starts_with("# Board\n\n## Revenue\n\nOrders grew.\n\n### Monthly\n\nMarch"), "{changed}");
    assert!(changed.find("Team").unwrap() < changed.find("Operations").unwrap());
    assert!(changed.ends_with(&BOARD[BOARD.find("## Operations").unwrap()..]));
    assert!(!changed.contains("A third"));
}

#[test]
fn unrecognized_requests_duplicates_and_partial_matches_change_nothing() {
    assert!(literal("Replace these with those").is_none());
    assert!(literal("Make a shorter page and send it").is_none());
    assert_eq!(literal("Replace \"A\" with \"B\""), Some(("replace", "A | B".into())));
    for (tool, arg) in [("move-first", "Rev"), ("replace", "Two | Three"), ("append", "")] {
        assert!(revise(BOARD, tool, arg).is_err(), "{tool}");
    }
    assert!(revise("## A\n\n## A", "move-first", "A").is_err());
}

fn make(c: &Crew, options: Value) -> (Entry, Entry) {
    let draft = c.advance(&c.send_with(&format!("/page Board | {BOARD}"), options));
    c.respond(&draft, "approve", json!({})).unwrap();
    let job = c.advance(&draft);
    let output = c.load(job.text("output"));
    (job, output)
}

fn chat(c: &Crew, page: &Entry) -> Entry {
    act(c, "page.chat", at(page, json!({})))
}

fn ask(c: &Crew, thread: &Entry, prompt: &str) -> Entry {
    c.advance(&c.send_with(prompt, json!({"thread": thread.id})))
}

fn share(c: &Crew, page: &Entry) -> Entry {
    act(c, "artifact.share", at(page, json!({"scope": "workspace"})))
}

fn versions(c: &Crew, page: &Entry) -> Vec<Value> {
    c.store.view(&c.wid, OWNER, |ctx| library::versions(ctx, &page.id)).unwrap()
}

#[test]
fn a_follow_up_revision_can_be_edited_undone_and_survives_a_restart() {
    let mut c = Crew::new();
    let (source, board) = make(&c, json!({}));
    let proposal = c.advance(&c.send("Shorter, and put revenue first"));
    assert_eq!(proposal.text("wait"), "approval", "{}", proposal.text("result"));
    let revised = proposal.get("proposal")["text"].as_str().unwrap().to_string();
    assert!(revised.contains("Orders grew.") && !revised.contains("Returns"));
    refused(422, c.respond(&proposal, "edit", json!({"name": "Renamed", "text": "Other"})));
    let edited = c.entry(c.respond(&proposal, "edit", json!({"name": "Board", "text": format!("{revised}\n\nNote")})));
    c.respond(&edited, "approve", json!({})).unwrap();
    c.restart();
    let done = c.settle(&edited);
    assert_eq!(done.text("status"), "completed", "{}", done.text("result"));
    let result = c.load(&board.id);
    assert_eq!(c.items("artifact").len(), 1);
    assert_eq!(result.text("text"), format!("{revised}\n\nNote"));
    assert_eq!(result.text("job"), source.id);
    assert_eq!(result.get("lastEdit")["job"], done.id.as_str());
    assert_eq!(result.get("lastEdit")["revision"], board.version);
    assert_eq!(done.text("output"), board.id);
    let restored = act(&c, "restore", at(&result, json!({"revision": board.version})));
    assert!(!restored.has("lastEdit"));
    assert_eq!(restored.text("text"), BOARD);
    let texts: Vec<Value> = versions(&c, &board).iter().map(|v| v["values"]["text"].clone()).collect();
    assert_eq!(texts, [json!(result.text("text")), json!(BOARD)]);
    refused(409, c.act("restore", rev(&result, json!({"revision": board.version}))));
}

#[test]
fn a_page_chat_keeps_its_agent_and_a_shared_page_keeps_the_chat_private() {
    let c = Crew::new();
    c.join();
    let (agent, _) = c.hire("Specialist", json!({}));
    let (source, board) = make(&c, json!({"delegate": agent.id}));
    let thread = chat(&c, &board);
    assert_eq!(chat(&c, &board), thread);
    assert_eq!(thread.text("target"), agent.id);
    assert_eq!(thread.strings("fork"), [source.id]);
    let shared = share(&c, &board);
    assert!(c.load(&thread.id).strings("fork").is_empty());
    let proposal = ask(&c, &thread, "/append More on Monday.");
    assert!(proposal.text("question").contains("everyone"), "{}", proposal.text("result"));
    c.respond(&proposal, "approve", json!({})).unwrap();
    let updated = c.load(c.advance(&proposal).text("output"));
    assert!(shared.version < updated.version);
    refused(403, c.act_as(OTHER, "page.chat", rev(&updated, json!({}))));
    refused(404, c.store.view(&c.wid, OTHER, |ctx| ctx.find(&thread.id)));
    let seen = c.store.view(&c.wid, OTHER, |ctx| ctx.find(&board.id)).unwrap();
    assert!(seen.text("text").contains("More on Monday."));
    let public = c.store.view(&c.wid, OTHER, |ctx| {
        let mut items: Vec<Value> = ctx.everything()?.iter().map(Entry::view).collect();
        for hook in crew_core::module::all().filter_map(|m| m.present) {
            hook(ctx, &mut items)?;
        }
        Ok(items.into_iter().find(|item| item["id"] == board.id.as_str()))
    });
    let public = public.unwrap().unwrap();
    assert!(public.get("lastEdit").is_none());
    for key in ["thread", "job", "agent", "maker"] {
        assert_eq!(public[key], "", "{key}");
    }
    c.change(&agent, json!({"archived": true}));
    assert_eq!(chat(&c, &updated).text("target"), agent.id);
    refused(422, c.try_send("/append After archive.", json!({"thread": thread.id})));
}

#[test]
fn an_unavailable_creator_falls_back_to_the_lead_only_for_the_maker() {
    let c = Crew::new();
    let (agent, _) = c.hire("Specialist", json!({}));
    let (_, board) = make(&c, json!({"delegate": agent.id}));
    let manual = act(&c, "artifact.create", json!({"name": "Manual", "text": "Private", "agent": agent.id}));
    c.change(&agent, json!({"archived": true}));
    let thread = chat(&c, &board);
    assert_eq!(thread.text("target"), c.lead.id);
    assert!(thread.strings("fork").is_empty());
    assert_eq!(ask(&c, &thread, "/summary").text("status"), "completed");
    refused(422, c.act("page.chat", rev(&manual, json!({}))));
}

#[test]
fn the_version_is_rechecked_for_edits_approval_and_after_queueing() {
    let c = Crew::new();
    let (_, board) = make(&c, json!({}));
    let thread = chat(&c, &board);
    let first = ask(&c, &thread, "/replace March | April");
    c.respond(&first, "approve", json!({})).unwrap();
    let changed = act(&c, "artifact.edit", at(&board, json!({"name": "Board", "text": "Last change"})));
    assert_eq!(c.advance(&first).text("status"), "failed");
    assert_eq!(c.load(&board.id).text("text"), "Last change");
    refused(409, c.act("job.retry", json!({"id": first.id})));
    let second = ask(&c, &thread, "/append Second line");
    share(&c, &changed);
    refused(409, c.respond(&second, "approve", json!({})));
    c.respond(&second, "deny", json!({})).unwrap();
    assert_eq!(c.get(&second).text("status"), "denied");
}

#[test]
fn a_stale_window_cannot_send_against_an_unseen_revision() {
    let c = Crew::new();
    let (_, board) = make(&c, json!({}));
    let thread = chat(&c, &board);
    act(&c, "artifact.edit", at(&board, json!({"name": "Board", "text": "New version"})));
    refused(409, c.try_send("/append Later", json!({"thread": thread.id, "pageVersion": board.version})));
    assert_eq!(c.items("job").len(), 1);
    assert_eq!(c.advance(&c.send("/append Later")).text("status"), "failed");
}

#[test]
fn permissions_the_same_chat_and_a_declined_edit() {
    let c = Crew::new();
    let home = page(&c, "Home", "North");
    let thread = chat(&c, &home);
    assert_eq!(thread.text("target"), c.lead.id);
    assert_eq!(c.advance(&c.send("/append South")).text("status"), "failed");
    refused(422, c.try_send("/summary", json!({"thread": thread.id, "attachments": [home.id]})));
    let (other, _) = c.hire("Specialist", json!({}));
    refused(422, c.try_send("/summary", json!({"thread": thread.id, "delegate": other.id})));
    let lead = c.change(&c.lead, json!({"permission": "Just do it"}));
    let approval = ask(&c, &thread, "/revise South");
    assert_eq!(c.advance(&approval).text("status"), "waiting");
    c.respond(&approval, "deny", json!({})).unwrap();
    assert_eq!(c.load(&home.id).text("text"), "North");
    c.change(&lead, json!({"permission": "Read only"}));
    assert_eq!(ask(&c, &thread, "/append East").text("status"), "failed");
    assert!(ask(&c, &thread, "/summary").text("result").contains("North"));
}

#[test]
fn a_model_rewrite_waits_for_review_and_rechecks_the_version() {
    let c = Crew::new();
    let (_, board) = make(&c, json!({}));
    let thread = chat(&c, &board);
    let thread = act(&c, "thread.change", at(&thread, json!({"changes": {"model": FIXTURE}})));
    c.script.replies.lock().unwrap().push_back(Reply::Text("# A proposal"));
    let request = c.send_with("/rewrite Write a heading", json!({"thread": thread.id}));
    let review = c.settle(&request);
    assert!(c.last_request().contains(BOARD));
    assert!(c.last_request().contains("entire revised document"));
    assert!(c.script.requests.lock().unwrap().last().unwrap().tools.is_empty());
    assert_eq!(review.get("proposal")["text"], "# A proposal");
    assert_eq!(review.text("wait"), "approval");
    assert!(!review.has("claim"));
    assert_eq!(c.load(&board.id).text("text"), BOARD);
    c.respond(&review, "deny", json!({})).unwrap();
    c.script.replies.lock().unwrap().push_back(Reply::Text("# Another"));
    let next = c.send_with("/rewrite Write something else", json!({"thread": thread.id}));
    c.asked(&next);
    act(&c, "artifact.edit", at(&board, json!({"name": "Home", "text": "Later"})));
    assert_eq!(c.settle(&next).text("status"), "failed");
    assert_eq!(c.load(&board.id).text("text"), "Later");
}

#[test]
fn a_rewrite_cut_at_the_length_limit_is_never_offered_for_saving() {
    let c = Crew::new();
    let (_, board) = make(&c, json!({}));
    let thread = chat(&c, &board);
    let thread = act(&c, "thread.change", at(&thread, json!({"changes": {"model": FIXTURE}})));
    let blocks = vec![Block::Text { text: "# Half of".into() }];
    let turn = Turn { blocks, stop: Stop::MaxTokens, usage: Usage::default() };
    c.script.replies.lock().unwrap().push_back(Reply::Turn(turn));
    let done = c.settle(&c.send_with("/rewrite Fix typos", json!({"thread": thread.id})));
    assert_eq!(done.text("status"), "failed");
    assert!(!done.has("proposal") && done.text("result").contains("length limit"), "{:?}", done.data);
    assert_eq!(c.load(&board.id).text("text"), BOARD);
}
