//! All mail operations are local draft decisions. No outbound transport exists.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use crew_core::{Entry, history, library};
use serde_json::{Value, json};

use crate::jobs_base::{Crew, OTHER, OWNER, rev};
use crate::{act, at, refused};

const TEXT: &str = "  First line\nRésumé\nLast line  ";

fn note() -> Value {
    json!({
        "subject": "Update / résumé", "to": ["first@example.invalid", "second@example.invalid"],
        "cc": ["cc@example.invalid"], "text": TEXT,
    })
}

fn with(mut base: Value, more: Value) -> Value {
    base.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    base
}

fn draft(c: &Crew, more: Value) -> Entry {
    act(c, "mail.prepare", with(with(note(), json!({"thread": c.main.id})), more))
}

fn save(c: &Crew, job: &Entry) -> Entry {
    c.respond(job, "approve", json!({})).unwrap();
    c.advance(job)
}

fn denied(c: &Crew, code: u16, op: &str, data: Value) -> String {
    refused(code, c.act(op, data))
}

fn retried(c: &Crew, job: &Entry) -> Entry {
    act(c, "job.retry", json!({"id": job.id}))
}

#[test]
fn edit_replace_dismiss_and_retry_keep_the_edited_body() {
    let c = Crew::new();
    let first = draft(&c, json!({}));
    assert_eq!((first.text("status"), first.text("wait"), first.text("model")), ("waiting", "draft", "Local tools"));
    let changed = act(&c, "mail.edit", at(&first, with(note(), json!({"subject": "Correction", "text": "New text"}))));
    denied(&c, 409, "mail.edit", at(&first, note()));
    refused(422, c.respond(&changed, "edit", json!({"name": "Title", "text": "Override"})));
    denied(&c, 422, "job.redirect", at(&changed, json!({"text": "Use a message"})));
    let replaced = act(&c, "mail.replace", at(&changed, with(note(), json!({"text": "Use this edition"}))));
    let previous = c.get(&changed);
    assert_eq!(previous.text("status"), "cancelled");
    assert_eq!(previous.text("replacedBy"), replaced.id);
    assert_eq!(previous.get("proposal")["text"], "New text");
    assert_eq!(replaced.text("revises"), previous.id);
    refused(409, c.respond(&changed, "approve", json!({})));
    let dismissed = {
        c.respond(&replaced, "deny", json!({})).unwrap();
        c.get(&replaced)
    };
    assert_eq!(dismissed.text("result"), "Not sent.");
    let again = retried(&c, &dismissed);
    assert_eq!(again.get("proposal")["text"], "Use this edition");
    assert_eq!(again.text("wait"), "draft");
    assert!(c.items("artifact").is_empty());
}

#[test]
fn not_now_is_never_an_approval_and_restore_obeys_current_access() {
    let c = Crew::new();
    c.join();
    let first = draft(&c, json!({}));
    refused(404, c.act_as(OTHER, "mail.defer", rev(&first, json!({}))));
    let deferred = act(&c, "mail.defer", at(&first, json!({})));
    assert_eq!(deferred.text("decision"), "deferred");
    refused(409, c.respond(&first, "approve", json!({})));
    refused(422, c.respond(&deferred, "approve", json!({})));
    denied(&c, 422, "job.retry", json!({"id": deferred.id}));
    refused(404, c.act_as(OTHER, "mail.restore", rev(&deferred, json!({}))));
    let lead = c.change(&c.lead, json!({"permission": "Read only"}));
    denied(&c, 422, "mail.restore", at(&deferred, json!({})));
    c.change(&lead, json!({"permission": "Just do it"}));
    let restored = act(&c, "mail.restore", at(&deferred, json!({})));
    assert_eq!((restored.text("status"), restored.text("wait"), restored.text("decision")), ("waiting", "draft", ""));
    assert_eq!(c.items("job").len(), 1);
    assert!(c.items("artifact").is_empty());
    denied(&c, 409, "mail.restore", at(&deferred, json!({})));
    assert_eq!(save(&c, &restored).text("status"), "completed");
    assert_eq!(c.items("artifact").len(), 1);
}

/// The parts of a saved message file.
fn parts(bytes: &[u8]) -> (String, String) {
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let body = if head.contains("base64") {
        String::from_utf8(STANDARD.decode(body.replace("\r\n", "")).unwrap()).unwrap()
    } else {
        body.into()
    };
    (head.replace("\r\n ", ""), body.replace("\r\n", "\n"))
}

#[test]
fn a_saved_message_is_an_unsent_private_file_and_copies_omit_the_headers() {
    let c = Crew::new();
    c.join();
    c.change(&c.lead, json!({"permission": "Just do it"}));
    let first = draft(&c, json!({}));
    assert_eq!(first.text("wait"), "draft");
    let done = save(&c, &first);
    assert_eq!(done.text("status"), "completed", "{}", done.text("result"));
    assert!(done.text("result").contains("Not sent"));
    let item = c.load(done.text("output"));
    assert_eq!((item.scope.as_str(), item.text("type")), ("private", "Drafts"));
    refused(404, c.store.view(&c.wid, OTHER, |ctx| ctx.find(&item.id)));
    let export = c.store.view(&c.wid, OWNER, |ctx| library::export(ctx, &c.load(&item.id), "original")).unwrap();
    assert_eq!(export.mime, "message/rfc822");
    assert!(export.name.ends_with(".eml"));
    assert_eq!(item.int("size") as usize, export.data.len());
    let (head, body) = parts(&export.data);
    assert!(head.contains("X-Unsent: 1"));
    assert!(head.contains("To: first@example.invalid,second@example.invalid"));
    assert!(head.contains("Cc: cc@example.invalid"));
    assert!(head.contains("Subject: =?utf-8?B?"), "{head}");
    assert_eq!(body, format!("{TEXT}\n"));
    let changed = act(&c, "artifact.edit", at(&item, json!({"name": "Local message", "text": "Saved revision"})));
    let size = c.store.view(&c.wid, OWNER, |ctx| library::export(ctx, &c.load(&changed.id), "eml")).unwrap();
    assert_eq!(changed.int("size") as usize, size.data.len());
    let copy = act(&c, "draft.promote", at(&changed, json!({})));
    assert_eq!(copy.text("text"), "Saved revision");
    assert!(!copy.has("mail"));
    assert_eq!(c.load(&item.id).text("type"), "Drafts");
    // An email is never reused as the input of a later turn.
    let mut job = done.clone();
    let inherited = c.store.edit(&c.wid, OWNER, |ctx| {
        let lead = ctx.find(&c.lead.id)?;
        Ok(history::handoff(ctx, &mut job, &done, &lead, None).is_ok())
    });
    assert!(!inherited.unwrap());
}

#[test]
fn duplicate_subjects_do_not_overwrite_and_headers_refuse_line_breaks() {
    let c = Crew::new();
    for bad in [
        json!({"to": ["malformed"]}),
        json!({"to": ["a@example.invalid\nCc: second@example.invalid"]}),
        json!({"cc": ["first@example.invalid"]}),
        json!({"to": ["A <a@example.invalid>"]}),
        json!({"subject": "Welcome\nBcc: x@example.invalid"}),
        json!({"text": "  "}),
        json!({"bcc": ["first@example.invalid"]}),
    ] {
        let data = with(with(note(), json!({"thread": c.main.id})), bad);
        denied(&c, 422, "mail.prepare", data);
    }
    assert!(c.items("job").is_empty());
    let a = save(&c, &draft(&c, json!({})));
    let b = save(&c, &draft(&c, json!({"text": "Second body"})));
    let (first, second) = (c.load(a.text("output")), c.load(b.text("output")));
    assert_ne!(first.text("name"), second.text("name"));
    assert_eq!(first.get("mail")["subject"], second.get("mail")["subject"]);
    assert_eq!((first.text("text"), second.text("text")), (TEXT, "Second body"));
}

#[test]
fn drafts_stay_in_personal_chats_and_decisions_recheck_access() {
    let c = Crew::new();
    c.join();
    let (_, shared) = c.room(&[&c.lead]);
    denied(&c, 422, "mail.prepare", with(note(), json!({"thread": shared.id})));
    assert!(c.items("job").is_empty());
    let first = draft(&c, json!({}));
    refused(404, c.act_as(OTHER, "mail.edit", rev(&first, note())));
    c.change(&c.lead, json!({"permission": "Read only"}));
    refused(422, c.respond(&first, "approve", json!({})));
    denied(&c, 422, "mail.prepare", with(note(), json!({"thread": c.main.id})));
    c.respond(&first, "deny", json!({})).unwrap();
    assert!(c.items("artifact").is_empty());
}

/// Saving a draft contacts nobody. Sending is `mail_send`, and only after a press.
#[test]
fn saving_a_draft_sends_nothing() {
    let c = Crew::new();
    let done = save(&c, &draft(&c, json!({})));
    assert_eq!(done.text("result"), "Saved locally in Drafts. Not sent.");
    assert!(c.script.requests.lock().unwrap().is_empty());
    for op in ["mail.deliver", "draft.send", "email.send"] {
        assert_eq!(denied(&c, 422, op, json!({})), "Unknown operation.");
    }
    let code = include_str!("../../src/mail.rs");
    for transport in ["reqwest", "guard::net", "std::net", "tokio::net", "TcpStream", "smtp", "std::process"] {
        assert!(!code.contains(transport), "{transport} in mail.rs");
    }
}
