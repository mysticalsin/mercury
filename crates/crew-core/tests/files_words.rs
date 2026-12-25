//! What a person does with files, and what they must get back: figures that stay figures, documents
//! that read as documents, and the same file only once.

use crate::jobs_base;

use std::io::{Cursor, Read};

use agent_engine::{Block, Stop, Turn, Usage};
use crew_core::extract::{Purpose, inspect};
use crew_core::{Entry, library, office};
use jobs_base::{Crew, FIXTURE, OTHER, OWNER, Reply, rev};
use serde_json::{Value, json};

fn crew() -> Crew {
    let c = Crew::new();
    c.change(&c.lead, json!({"model": FIXTURE, "permission": "Just do it"}));
    c
}

/// Has the agent call `make_file` or `save_page`, and gives what the tool answered.
fn call(c: &Crew, name: &str, input: Value) -> (Entry, String) {
    let turn = Turn {
        blocks: vec![Block::ToolUse { id: "call-1".into(), name: name.into(), input }],
        stop: Stop::ToolUse,
        usage: Usage { input: 10, output: 5, cached: 0 },
    };
    c.script.replies.lock().unwrap().extend([Reply::Turn(turn), Reply::Text("Here it is.")]);
    let job = c.settle(&c.send("Make me a file of this"));
    let requests = c.script.requests.lock().unwrap();
    let last = requests.last().unwrap().messages.last().unwrap();
    let answer = last.blocks.iter().find_map(|block| match block {
        Block::ToolResult { content, .. } => Some(content.clone()),
        _ => None,
    });
    (job, answer.expect("a tool result"))
}

fn made(c: &Crew, kind: &str, title: &str, content: &str) -> (Entry, Vec<u8>) {
    let (job, answer) = call(c, "make_file", json!({"kind": kind, "title": title, "content": content}));
    assert!(answer.starts_with("Made "), "{answer}");
    let file = c.load(job.text("output"));
    let data = c.store.view(&c.wid, OWNER, |ctx| library::content(ctx, &file.id)).unwrap();
    (file, data)
}

fn export(c: &Crew, item: &Entry, format: &str) -> crew_core::Result<library::Export> {
    c.store.view(&c.wid, OWNER, |ctx| library::export(ctx, &ctx.get(&item.id, "artifact")?, format))
}

fn words(name: &str, data: &[u8]) -> String {
    inspect(name, data, Purpose::Library).unwrap().text
}

fn part(data: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).unwrap();
    let mut out = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}

fn upload(c: &Crew, scope: &str, name: &str, data: &[u8]) -> Entry {
    let audience = library::Audience { scope: scope.into(), ..library::Audience::default() };
    let details = inspect(name, data, Purpose::Library).unwrap();
    c.store.edit(&c.wid, OWNER, |ctx| library::store_upload(ctx, &audience, name, data, &details, Value::Null)).unwrap()
}

#[test]
fn a_pdf_keeps_the_figures_as_they_were_written() {
    let c = crew();
    let text = "Total : 1\u{202f}250\u{202f}000 €\n\nÉcart : \u{2212}12 500 €\n\nAlpha \u{2192} Bêta \u{2265} 3 ✅";
    let (file, _) = made(&c, "pdf", "Budget FR", text);
    let read = file.text("text").replace('\u{a0}', " ");
    assert!(read.contains("1 250 000 €") && read.contains("-12 500 €"), "{read}");
    assert!(read.contains("Alpha -> Bêta >= 3") && !read.contains('?'), "{read}");
}

#[test]
fn a_pdf_names_the_letters_it_cannot_write_and_offers_word() {
    let c = crew();
    let (_, answer) = call(&c, "make_file", json!({"kind": "pdf", "title": "Team", "content": "Nguyễn Thị Ánh"}));
    assert!(answer.contains('ễ') && answer.contains('ị') && answer.contains("Word"), "{answer}");
    assert!(c.items("artifact").is_empty());
    let page = c.entry(c.act("artifact.create", json!({"name": "Team", "text": "Łukasz"})));
    let error = export(&c, &page, "pdf").expect_err("a refusal");
    assert!(error.message.contains('Ł') && error.message.contains("Word"), "{}", error.message);
    assert!(export(&c, &page, "docx").is_ok());
}

const PLAN: &str = "# Launch plan\n\n## Budget\n\nOwned by **Hélène**, see [the brief](https://example.test/brief).\n\n\
                    | Item | Cost |\n|---|---|\n| Advice | 120 |\n\n- [ ] Send the quote\n- [x] Book the room\n";

#[test]
fn a_page_leaves_as_a_document_and_not_as_its_marks() {
    let c = crew();
    let page = c.entry(c.act("artifact.create", json!({"name": "Launch plan", "text": PLAN})));
    let word = export(&c, &page, "docx").unwrap();
    let body = part(&word.data, "word/document.xml");
    assert!(body.contains("<w:tbl>") && body.contains("Heading2") && body.contains("\u{2610} "), "{body}");
    assert!(!body.contains("**") && !body.contains("##") && !body.contains("|---"), "{body}");
    assert_eq!(body.matches("Launch plan").count(), 1, "the title is not said twice: {body}");
    let pdf = export(&c, &page, "pdf").unwrap();
    let read = words("plan.pdf", &pdf.data);
    assert!(read.contains("Advice") && read.contains("Hélène") && read.contains("https://example.test/brief"), "{read}");
    assert!(!read.contains("**") && !read.contains("##") && !read.contains('|'), "{read}");
    assert_eq!(read.matches("Launch plan").count(), 1, "{read}");
    let slides = c.entry(c.act("artifact.create", json!({"name": "Deck", "text": "#!slides\n# One\n\n---\n\n# Two"})));
    let read = words("deck.pdf", &export(&c, &slides, "pdf").unwrap().data);
    assert!(!read.contains("#!") && !read.contains("---") && read.contains("Two"), "{read}");
}

#[test]
fn a_pdf_draws_headings_larger_and_tables_in_columns() {
    let c = crew();
    let (_, data) = made(&c, "pdf", "Minutes", "## Budget\n\nText.\n\n| Item | Cost |\n|---|---|\n| Advice | 120 |\n");
    let raw = String::from_utf8_lossy(&data);
    let size = |of: &str| {
        let hex: String = of.bytes().map(|byte| format!("{byte:02x}")).collect();
        let before = &raw[..raw.find(&format!("<{hex}> Tj")).unwrap_or_else(|| panic!("{of}: {raw}"))];
        let set = &before[..before.rfind(" Tf").expect("a font size")];
        set[set.rfind(' ').unwrap() + 1..].parse::<f64>().unwrap()
    };
    assert!(size("Budget") > size("Text."), "{raw}");
    assert!(raw.contains(" re S"), "the table has its lines: {raw}");
}

#[test]
fn a_formula_carries_the_value_it_works_out_to() {
    let c = crew();
    let table = "| Item | Net | Rate | Gross |\n|---|---|---|---|\n| A | 100 | 20 | =B2*(1+C2/100) |\n\
                 | B | 50 | 10 | =B3*(1+C3/100) |\n| Total |  |  | =SUM(D2:D3) |\n| Check |  |  | =IF(D4>170,ROUND(D4/3,2),\"low\") |\n\
                 | Bad |  |  | =1/0 |\n";
    let (_, data) = made(&c, "spreadsheet", "Sales", table);
    let sheet = part(&data, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<f>SUM(D2:D3)</f><v>175</v>"), "{sheet}");
    assert!(sheet.contains("<v>58.33</v>"), "{sheet}");
    assert!(sheet.contains("<f>1/0</f></c>"), "what cannot be worked out has no value: {sheet}");
    assert!(part(&data, "xl/workbook.xml").contains("fullCalcOnLoad"));
    let view = office::preview(&data, "xlsx", 0, false).unwrap();
    assert_eq!(view["rows"][3], json!([4, ["Total", "", "", "175"]]), "{view}");
}

#[test]
fn a_named_empty_cell_counts_as_it_does_in_a_spreadsheet() {
    let c = crew();
    let table = "| A | B | C | Mean | Low | Filled |\n|---|---|---|---|---|---|\n\
                 | 10 | 20 |  | =AVERAGE(A2,B2,C2) | =MIN(A2,C2) | =COUNT(A2,C2) |\n";
    let (_, data) = made(&c, "spreadsheet", "Scores", table);
    let view = office::preview(&data, "xlsx", 0, false).unwrap();
    assert_eq!(view["rows"][1], json!([2, ["10", "20", "", "15", "10", "1"]]), "{view}");
}

#[test]
fn search_finds_accented_words_typed_without_accents() {
    let c = crew();
    let file = c.file("Nordlys Énergie", "Le parc des Éoliennes");
    for query in ["energie", "eoliennes", "ÉNERGIE"] {
        let found = c.store.view(&c.wid, OWNER, |ctx| library::matches(ctx, query)).unwrap();
        assert_eq!(found, std::slice::from_ref(&file.id), "{query}");
    }
}

#[test]
fn a_renamed_file_keeps_the_ending_that_opens_it() {
    let c = crew();
    let (file, _) = made(&c, "word", "Committee", "Agenda");
    let renamed = c.entry(c.act("artifact.edit", rev(&file, json!({"name": "January committee v1.2"}))));
    assert_eq!(renamed.text("name"), "January committee v1.2.docx");
    assert_eq!(export(&c, &renamed, "original").unwrap().name, "January committee v1.2.docx");
    let copy = c.entry(c.act("artifact.copy", rev(&renamed, json!({"name": "For Ana"}))));
    assert_eq!(copy.text("name"), "For Ana.docx");
    // Words may change their ending on purpose.
    let notes = upload(&c, "private", "notes.txt", b"words");
    let kept = c.entry(c.act("artifact.edit", rev(&notes, json!({"name": "notes.md"}))));
    assert_eq!(kept.text("name"), "notes.md");
}

#[test]
fn an_earlier_version_says_who_wrote_it_and_when() {
    let c = crew();
    let (job, answer) = call(&c, "save_page", json!({"name": "Offer", "text": "First words"}));
    let page = c.load(job.text("output"));
    assert!(!page.id.is_empty(), "{answer}");
    c.sql("UPDATE entries SET created=1000, updated=1000 WHERE id=?", [&page.id]);
    let second = c.entry(c.act("artifact.edit", rev(&c.get(&page), json!({"name": "Offer", "text": "My words"}))));
    c.act("artifact.edit", rev(&second, json!({"name": "Offer", "text": "Third"}))).unwrap();
    let rows = c.store.view(&c.wid, OWNER, |ctx| library::versions(ctx, &page.id)).unwrap();
    assert_eq!((&rows[1]["actor"], &rows[1]["saved"]), (&json!(c.lead.id), &json!(1000)), "{rows:?}");
    let at = &second.get("written")["at"];
    assert!((0..1_000).contains(&(second.updated - at.as_i64().unwrap())), "{at}");
    assert_eq!((&rows[0]["actor"], &rows[0]["saved"]), (&json!(OWNER), at), "{rows:?}");
    // A version kept before Mercury noted this says nothing.
    c.sql("UPDATE revisions SET version=7, data=json_remove(data,'$.written') WHERE entry=? AND version=?", rusqlite::params![page.id, second.version]);
    let rows = c.store.view(&c.wid, OWNER, |ctx| library::versions(ctx, &page.id)).unwrap();
    assert!(rows[0]["actor"].is_null() && rows[0]["saved"].is_null(), "{rows:?}");
}

#[test]
fn any_file_goes_into_a_folder() {
    let c = crew();
    let file = upload(&c, "private", "offer.pdf", b"%PDF-1.4 offer");
    let folder = c.entry(c.act("pagefolder.create", json!({"name": "Nordlys"})));
    c.act("pagefolder.put", json!({"page": file.id, "folder": folder.id})).unwrap();
    assert_eq!(c.get(&folder).strings("pages"), std::slice::from_ref(&file.id));
}

#[test]
fn a_file_shared_with_everyone_can_be_taken_back() {
    let c = crew();
    c.join();
    let file = upload(&c, "workspace", "salaries.csv", b"name,pay\nAna,1\n");
    let seen = |who: &str| c.store.view(&c.wid, who, |ctx| ctx.get(&file.id, "artifact")).is_ok();
    assert!(seen(OTHER));
    let private = c.entry(c.act("artifact.share", rev(&file, json!({"scope": "private"}))));
    assert!(!seen(OTHER) && seen(OWNER));
    c.act("artifact.share", rev(&private, json!({"scope": "workspace"}))).unwrap();
    assert!(seen(OTHER));
}

const PAYMENTS: &str = "date,amount,currency,status,account\n2026-11-02,123.50,usd,paid,Branch\n";

#[test]
fn revenue_is_worked_out_by_mercury_whatever_model_the_chat_uses() {
    let c = crew();
    let file = upload(&c, "private", "payments.csv", PAYMENTS.as_bytes());
    let attached = json!({"attachments": [file.id]});
    let off = c.settle(&c.send_with("/revenue 2026-11", attached.clone()));
    assert!(off.text("result").contains("Turn on the Revenue report skill"), "{}", off.text("result"));
    c.act("skill.set", json!({"key": "Revenue report", "enabled": true, "previous": false})).unwrap();
    c.change(&c.lead, json!({"skills": ["Revenue report"]}));
    for command in ["/revenue 2026-11", "/revenue-report 2026-11"] {
        let job = c.settle(&c.send_with(command, attached.clone()));
        assert_eq!((job.text("status"), job.text("model")), ("completed", "Local tools"), "{}", job.text("result"));
        assert!(job.text("result").contains("Net collected 123.50"), "{}", job.text("result"));
    }
    assert!(c.script.requests.lock().unwrap().is_empty(), "no model was asked");
    let french = upload(&c, "private", "fr.csv", b"date;amount;currency;status\n2026-11-02;1 250,50;EUR;paid\n");
    let job = c.settle(&c.send_with("/revenue 2026-11", json!({"attachments": [french.id]})));
    assert!(job.text("result").contains("semicolons"), "{}", job.text("result"));
}
