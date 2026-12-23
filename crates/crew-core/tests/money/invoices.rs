//! Collections reviews over a private snapshot. Money is exact.

use chrono::{Days, Local};
use crew_core::Entry;
use serde_json::{Value, json};

use crate::jobs_base::{Crew, OTHER, rev};
use crate::{act, at, refused, text_file};

/// The sample invoices with due dates that keep their age whatever today is.
fn bills() -> String {
    let ago = |days| Local::now().date_naive().checked_sub_days(Days::new(days)).unwrap().to_string();
    let (firm, follow, gentle, old) = (ago(49), ago(18), ago(5), ago(102));
    format!(
        "id,account,email,due,amount,currency,status\n\
         I-100,Oak,accounts@example.invalid,{firm},210.50,USD,open\n\
         I-101,Pine,team@example.invalid,{follow},87,USD,open\n\
         I-102,Alder,billing@example.invalid,{gentle},26,EUR,open\n\
         I-103,Maple,office@example.invalid,{old},145,USD,disputed\n\
         I-104,Ash,mail@example.invalid,{old},135,EUR,paid\n\
         I-105,Birch,accounts@example.invalid,{old},15,EUR,void\n\
         I-106,Fir,,{firm},99,USD,open\n"
    )
}

struct Books {
    c: Crew,
    agent: Entry,
    thread: Entry,
}

impl Books {
    fn new() -> Self {
        let c = Crew::new();
        let fields = json!({"template": "Collections", "permission": "Just do it"});
        let (agent, thread) = c.hire("Collector", fields);
        Self { c, agent, thread }
    }

    fn scan_with(&self, text: &str, arg: &str, more: Value) -> Entry {
        let mut data = json!({"name": "invoices.csv", "type": "Text and code", "text": text});
        data.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let file = act(&self.c, "artifact.create", data);
        let options = json!({"thread": self.thread.id, "attachments": [file.id]});
        self.c.advance(&self.c.send_with(&format!("/collections {arg}"), options))
    }

    fn scan(&self, text: &str) -> Entry {
        self.scan_with(text, "", json!({}))
    }

    fn reminder(&self, report: &Entry, invoice: &str) -> Result<Value, crew_core::Error> {
        self.c.act("invoice.reminder", at(report, json!({"invoice": invoice})))
    }

    fn draft(&self, report: &Entry, invoice: &str) -> Entry {
        self.c.entry(self.reminder(report, invoice))
    }

    fn deny(&self, job: &Entry) -> Entry {
        self.c.respond(job, "deny", json!({})).unwrap();
        self.c.get(job)
    }
}

fn row<'a>(scan: &'a Entry, id: &str) -> &'a Value {
    scan.get("invoiceReport")["rows"].as_array().unwrap().iter().find(|r| r["id"] == id).unwrap()
}

#[test]
fn statuses_age_disputes_missing_contacts_and_duplicate_ids_are_checked() {
    let books = Books::new();
    let scan = books.scan(&bills());
    assert_eq!(scan.text("status"), "completed", "{}", scan.text("result"));
    assert!(scan.text("result").contains("• USD 297.50"), "{}", scan.text("result"));
    assert!(scan.text("result").contains("• EUR 26.00"));
    assert!(!scan.get("invoiceReport").to_string().contains('@'));
    let tones: Vec<&str> = ["I-100", "I-101", "I-102"].map(|id| row(&scan, id)["tone"].as_str().unwrap()).into();
    assert_eq!(tones, ["Firm", "Follow-up", "Gentle"]);
    let reasons: Vec<&str> =
        ["I-103", "I-104", "I-105", "I-106"].map(|id| row(&scan, id)["reason"].as_str().unwrap()).into();
    assert_eq!(reasons, ["Disputed", "Paid", "Void", "Check contact"]);
    for n in 103..107 {
        refused(422, books.reminder(&scan, &format!("I-{n}")));
    }
    let long = books.scan_with(&bills(), "over 18 days", json!({}));
    assert!(long.text("result").contains("1 of 7"), "{}", long.text("result"));
    refused(422, books.reminder(&long, "I-101"));
    for bad in [
        bills().replace("I-101", "i-100"),
        bills().replace("disputed", "unknown"),
        bills().replace(",87,", ",-87,"),
        bills().replace(",87,", ",87.00001,"),
        bills().replace(",210.50,", ",1e9,"),
        bills().replace("Oak", "=cmd`x"),
        bills().replace(",due,", ",dude,"),
        format!("{}\"", bills()),
    ] {
        assert_eq!(books.scan(&bad).text("status"), "failed", "{bad}");
    }
    assert_eq!(books.scan_with(&bills(), "over thirty days", json!({})).text("status"), "failed");
    let today = Local::now().date_naive().to_string();
    let date = bills().lines().nth(1).unwrap().split(',').nth(3).unwrap().to_string();
    let later = books.scan(&bills().replace(&date, &today).replace(",87,", ",0,"));
    assert!(later.text("result").contains("Not overdue"));
    assert!(later.text("result").contains("No balance"));
}

#[test]
fn reminders_survive_edits_and_retries_and_stop_when_their_file_is_gone() {
    let mut books = Books::new();
    let source = books.scan(&bills());
    let draft = books.draft(&source, "I-100");
    assert_eq!(draft.text("status"), "waiting");
    assert!(draft.get("proposal")["text"].as_str().unwrap().contains("Please review"));
    assert_eq!(draft.get("proposal")["to"], json!(["accounts@example.invalid"]));
    assert_eq!(books.c.items("artifact").len(), 1);
    refused(422, books.reminder(&source, "I-100"));
    let values = json!({"to": ["contact@example.invalid"], "subject": "Edited", "text": "Review this balance."});
    let edited = act(&books.c, "mail.edit", at(&draft, values.clone()));
    let replaced = act(&books.c, "mail.replace", at(&edited, values));
    assert_eq!(replaced.get("invoiceRequest"), draft.get("invoiceRequest"));
    let denied = books.deny(&replaced);
    assert_eq!(books.c.items("artifact").len(), 1);
    let retry = act(&books.c, "job.retry", json!({"id": denied.id}));
    assert_eq!(retry.get("invoiceRequest"), draft.get("invoiceRequest"));
    refused(422, books.c.act("job.retry", json!({"id": denied.id})));
    let later = act(&books.c, "mail.defer", at(&retry, json!({})));
    let restored = act(&books.c, "mail.restore", at(&later, json!({})));
    books.c.restart();
    books.c.respond(&restored, "approve", json!({})).unwrap();
    let file = books.c.load(&source.strings("attachments")[0]);
    books.c.act("artifact.delete", rev(&file, json!({}))).unwrap();
    assert_eq!(books.c.advance(&restored).text("status"), "failed");
    assert!(books.c.items("artifact").is_empty());
}

#[test]
fn a_later_dispute_withdraws_open_drafts_and_keeps_earlier_receipts() {
    let books = Books::new();
    let source = books.scan(&bills());
    let draft = books.draft(&source, "I-100");
    let later = act(&books.c, "mail.defer", at(&books.draft(&source, "I-101"), json!({})));
    let third = books.draft(&source, "I-102");
    books.c.respond(&third, "approve", json!({})).unwrap();
    let kept = books.c.advance(&third);
    assert_eq!(kept.text("status"), "completed", "{}", kept.text("result"));
    assert!(books.c.load(kept.text("output")).has("mail"));
    let current = books.scan(&bills().replace("USD,open", "USD,disputed"));
    assert_eq!(current.text("status"), "completed");
    for item in [&draft, &later] {
        let updated = books.c.get(item);
        assert_eq!(updated.text("decision"), "withdrawn");
        assert_eq!(updated.text("replacedBy"), current.id);
        assert_eq!(updated.text("status"), "cancelled");
        refused(422, books.c.act("job.retry", json!({"id": item.id})));
    }
    assert_eq!(books.c.get(&kept), kept);
    refused(409, books.c.respond(&draft, "approve", json!({})));
    refused(422, books.reminder(&source, "I-102"));
    let reopened = books.scan(&bills());
    assert!(reopened.text("result").contains("Earlier dispute"));
    refused(422, books.reminder(&reopened, "I-100"));
}

#[test]
fn ownership_scope_and_tools_are_mandatory() {
    let books = Books::new();
    books.c.join();
    assert_eq!(books.scan_with(&bills(), "", json!({"scope": "workspace"})).text("status"), "failed");
    let source = books.scan(&bills());
    refused(404, books.c.act_as(OTHER, "invoice.reminder", rev(&source, json!({"invoice": "I-100"}))));
    let file = text_file(&books.c, "other.csv", &bills());
    let delegated = books.c.send_with("/collections", json!({"delegate": books.agent.id, "attachments": [file.id]}));
    assert_eq!(books.c.advance(&delegated).text("status"), "failed");
    books.c.change(&books.agent, json!({"permission": "Read only"}));
    refused(422, books.reminder(&source, "I-100"));
    let fresh = books.scan(&bills());
    refused(422, books.reminder(&fresh, "I-100"));
}
