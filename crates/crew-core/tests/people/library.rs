//! Files, knowledge and who may see them.

use std::io::{Cursor, Write};

use crew_core::extract::{Details, Purpose, inspect};
use crew_core::library::{self, Audience, export, store_upload, versions};
use crew_core::{Entry, Result, brain, fields};
use serde_json::{Value, json};

use crate::case::{ADMIN, Case, OTHER, OWNER, denied, edit, rev};

impl Case {
    fn made(&self, op: &str, data: Value) -> Entry {
        self.entry(&self.act(op, data))
    }

    fn found(&self, actor: &str, query: &str, agent: &str, room: Option<&Entry>) -> Vec<Value> {
        self.open(actor, |ctx| brain::search(ctx, query, agent, room, 8, true)).unwrap()
    }

    fn titles(&self, actor: &str, agent: &str, room: Option<&Entry>) -> Vec<String> {
        let mut titles: Vec<String> =
            self.found(actor, "", agent, room).iter().map(|i| i["title"].as_str().unwrap().into()).collect();
        titles.sort();
        titles
    }

    /// What the server does: read the file outside of the transaction, then save.
    fn retry(&self, actor: &str, item: &Entry) -> Result<Entry> {
        let edit = fields::parse(rev(item))?;
        let (file, data) = self.open(actor, |ctx| brain::original(ctx, &edit))?;
        let found = inspect(file.text("name"), &data, Purpose::Brain)?;
        self.open(actor, |ctx| brain::reread(ctx, &edit, &file, found))
    }

    fn upload(&self, name: &str, data: &[u8], details: &Details) -> Entry {
        let private = Audience { scope: "private".into(), ..Audience::default() };
        self.open(OWNER, |ctx| store_upload(ctx, &private, name, data, details, Value::Null)).unwrap()
    }

    fn file(&self, name: &str, data: &[u8]) -> Entry {
        self.upload(name, data, &inspect(name, data, Purpose::Brain).unwrap())
    }
}

fn read(name: &str, data: &[u8], purpose: Purpose) -> Result<Details> {
    inspect(name, data, purpose)
}

#[test]
fn knowledge_is_found_only_while_it_is_approved_and_its_source_is_on() {
    let c = Case::new();
    let lead = c.lead.id.clone();
    let item = c.made("brain.add", json!({"sourceType": "Imported", "text": "Garden monthly rate is 100"}));
    let found = || c.found(OWNER, "garden", &lead, None);
    assert!(found().is_empty());
    let approved = c.made("brain.review", edit(&item, json!({"decision": "approved"})));
    assert_eq!(found()[0]["source"], item.text("source"));
    let updated = c.made("brain.edit", edit(&approved, json!({"text": "Garden costs 200", "area": "Customers"})));
    assert!(found().is_empty());
    let rejected = c.made("brain.review", edit(&updated, json!({"decision": "rejected"})));
    assert!(found().is_empty());
    let approved = c.made("brain.review", edit(&rejected, json!({"decision": "approved"})));
    assert!(found()[0]["excerpt"].as_str().unwrap().contains("200"));
    let source = c.get(item.text("source"));
    assert!(source.text("original").contains("100"));
    c.act("source.toggle", edit(&source, json!({"enabled": false})));
    assert!(found().is_empty());
    c.act("brain.delete", rev(&approved));
    assert!(c.items("source").is_empty() && c.items("knowledge").is_empty());
}

#[test]
fn rooms_workspaces_and_agents_each_see_their_own_knowledge() {
    let c = Case::new();
    c.join(OTHER, "member");
    let a = c.hire("Reader", json!({"scope": "workspace"}));
    let (room, _) = c.room(OWNER, "Reports", &a, &[OTHER]);
    for data in [
        json!({"text": "Shared", "scope": "workspace"}),
        json!({"text": "Room only", "scope": "room", "room": room.id}),
        json!({"text": "Personal"}),
        json!({"text": "Specialist", "agent": a.id}),
    ] {
        c.act("brain.add", data);
    }
    assert_eq!(c.titles(OWNER, &a.id, Some(&room)), ["Room only", "Shared"]);
    assert_eq!(c.titles(OWNER, &a.id, None), ["Personal", "Shared", "Specialist"]);
    assert_eq!(c.titles(OWNER, &c.lead.id, None), ["Personal", "Shared"]);
    assert_eq!(c.titles(OTHER, &a.id, None), ["Shared"]);
    assert_eq!(c.titles(OTHER, &a.id, Some(&room)), ["Room only", "Shared"]);
}

#[test]
fn a_file_moves_with_its_knowledge_and_needs_another_review() {
    let c = Case::new();
    c.join(OTHER, "member");
    let file = c.file("report.txt", b"Budget review");
    let memory = c.made("brain.add", json!({"artifact": file.id, "sourceType": "File"}));
    c.act("brain.review", edit(&memory, json!({"decision": "approved"})));
    let source = c.get(memory.text("source"));
    let shared = c.made("source.access", edit(&source, json!({"scope": "workspace"})));
    assert_eq!(c.try_get(OTHER, &file.id).unwrap().scope, "workspace");
    assert_eq!(c.try_get(OTHER, &memory.id).unwrap().text("state"), "pending");
    denied(403, c.try_act("source.access", OTHER, edit(&shared, json!({"scope": "private"}))));
    c.act("source.access", edit(&shared, json!({"scope": "private"})));
    for item in [&file, &memory, &source] {
        denied(404, c.try_get(OTHER, &item.id));
    }
}

#[test]
fn the_same_memory_is_imported_once() {
    let c = Case::new();
    let data = json!({"memories": ["Insight", "insight", "Another"]});
    assert_eq!(c.act("brain.import", data.clone())["created"].as_array().unwrap().len(), 2);
    assert_eq!(c.act("brain.import", data)["skipped"], 3);
}

#[test]
fn text_is_kept_exactly_with_its_history_and_exports() {
    let c = Case::new();
    let page = c.made("artifact.create", json!({"name": "Entry", "text": "  one\n"}));
    let updated = c.made("artifact.edit", edit(&page, json!({"name": "Revised", "text": "two"})));
    assert_eq!(c.open(OWNER, |ctx| versions(ctx, &page.id)).unwrap()[0]["values"]["text"], "  one\n");
    for format in ["docx", "pdf"] {
        let file = c.open(OWNER, |ctx| export(ctx, &updated, format)).unwrap();
        let text = read(&file.name, &file.data, Purpose::Brain).unwrap().text;
        assert!(text.contains("two"), "{format}: {text}");
    }
    let restored = c.made("restore", edit(&updated, json!({"revision": 1})));
    assert_eq!((restored.text("text"), restored.text("name")), ("  one\n", "Entry"));
    c.join(OTHER, "member");
    denied(404, c.try_get(OTHER, &page.id));
    let shared = c.made("artifact.copy", edit(&restored, json!({"scope": "workspace", "name": "Shared"})));
    assert_eq!(c.try_get(OTHER, &shared.id).unwrap().text("text"), "  one\n");
    denied(403, c.try_act("artifact.delete", OTHER, rev(&shared)));
}

fn png() -> Vec<u8> {
    let mut data = Cursor::new(vec![]);
    image::DynamicImage::new_rgb8(8, 8).write_to(&mut data, image::ImageFormat::Png).unwrap();
    data.into_inner()
}

#[test]
fn files_have_a_checked_type_and_size_and_a_source_keeps_its_file() {
    let c = Case::new();
    let data = png();
    let details = read("sample.png", &data, Purpose::Brain).unwrap();
    assert_eq!(details.mime, "image/png");
    denied(422, read("sample.jpg", &data, Purpose::Chat));
    denied(422, read("sample.txt", &vec![b'x'; 10_000_001], Purpose::Chat));
    denied(422, read("folder/file.txt", b"x", Purpose::Library));
    let item = c.upload("sample.png", &data, &details);
    assert_eq!(c.open(OWNER, |ctx| export(ctx, &item, "original")).unwrap().data, data);
    let memory = c.made("brain.add", json!({"artifact": item.id, "sourceType": "File"}));
    denied(422, c.try_act("brain.review", OWNER, edit(&memory, json!({"decision": "approved"}))));
    denied(422, c.try_act("artifact.delete", OWNER, rev(&item)));
    c.act("source.delete", rev(&c.get(memory.text("source"))));
    c.act("artifact.delete", rev(&item));
    assert_eq!(c.count("SELECT count(*) FROM binaries"), 0);
    for (name, kind) in [("clip.mp4", "Video"), ("voice.wav", "Audio"), ("plain.md", "Text and code")] {
        assert_eq!(read(name, b"metadata", Purpose::Library).unwrap().kind, kind);
    }
}

/// An Office file with only the parts a reader needs.
fn package(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    for (name, text) in parts {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const LINKS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

fn workbook() -> Vec<u8> {
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    package(&[
        ("xl/workbook.xml", &format!(r#"<workbook xmlns="{main}" xmlns:r="{RELS}"><sheets><sheet name="Costs" sheetId="1" r:id="rId1"/></sheets></workbook>"#)),
        ("xl/_rels/workbook.xml.rels", &format!(r#"<Relationships xmlns="{LINKS}"><Relationship Id="rId1" Type="{RELS}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#)),
        ("xl/worksheets/sheet1.xml", &format!(r#"<worksheet xmlns="{main}"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>A</t></is></c><c r="B1"><v>7</v></c></row></sheetData></worksheet>"#)),
    ])
}

/// A sheet from raw rows, with one shared string.
fn sheet(shared: &str, rows: &str) -> Vec<u8> {
    package(&[
        ("xl/sharedStrings.xml", &format!("<sst><si><t>{shared}</t></si></sst>")),
        ("xl/worksheets/sheet1.xml", &format!("<worksheet><sheetData>{rows}</sheetData></worksheet>")),
    ])
}

fn deck() -> Vec<u8> {
    let (p, a) = ("http://schemas.openxmlformats.org/presentationml/2006/main", "http://schemas.openxmlformats.org/drawingml/2006/main");
    package(&[
        ("ppt/presentation.xml", &format!(r#"<p:presentation xmlns:p="{p}" xmlns:r="{RELS}"><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst><p:sldSz cx="9144000" cy="6858000"/></p:presentation>"#)),
        ("ppt/_rels/presentation.xml.rels", &format!(r#"<Relationships xmlns="{LINKS}"><Relationship Id="rId1" Type="{RELS}/slide" Target="slides/slide1.xml"/></Relationships>"#)),
        ("ppt/slides/slide1.xml", &format!(r#"<p:sld xmlns:p="{p}" xmlns:a="{a}"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>Welcome</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#)),
    ])
}

#[test]
fn office_files_and_pages_are_read_and_nothing_in_them_runs() {
    let text = |name: &str, data: &[u8]| read(name, data, Purpose::Brain).unwrap();
    assert!(text("data.xlsx", &workbook()).text.contains("A\t7"));
    assert!(text("deck.pptx", &deck()).text.contains("Welcome"));
    assert_eq!(text("x.html", b"<b>Visible</b><script>Hidden</script>").text.trim(), "Visible");
    let broken = text("x.pdf", b"unreadable");
    assert!(broken.text.is_empty() && broken.notice.contains("damaged"), "{}", broken.notice);
    // A tiny file that would unpack into gigabytes is given up on, and never fills the memory.
    let entities = format!(r#"<!DOCTYPE w [<!ENTITY a "{}">]><w xmlns="x">&a;&a;</w>"#, "z".repeat(1000));
    assert!(text("bomb.docx", &package(&[("word/document.xml", &entities)])).text.is_empty());
}

#[test]
fn small_files_that_would_fill_the_memory_are_cut() {
    let c = Case::new();
    let text = |name: &str, data: &[u8]| read(name, data, Purpose::Library).unwrap().text.chars().count();
    // One long string used by many cells would be 20 GB when copied into each.
    let shared = sheet(&"z".repeat(1_000_000), &r#"<row><c r="A1" t="s"><v>0</v></c></row>"#.repeat(20_000));
    let sparse = sheet("", &r#"<row><c r="ZZ1"/></row>"#.repeat(200_000));
    let nested = format!("<sld>{}<p><t>{}</t></p>{}</sld>", "<sp>".repeat(200), "y".repeat(100_000), "</sp>".repeat(200));
    let started = std::time::Instant::now();
    assert!(text("shared.xlsx", &shared) <= 250_000 && text("sparse.xlsx", &sparse) <= 250_000);
    assert!(text("nested.pptx", &package(&[("ppt/slides/slide1.xml", &nested)])) < 101_000);
    let open = |name: &str, data: &[u8]| {
        let file = c.file(name, data);
        crew_core::previews::preview(&file, data, 0).unwrap()
    };
    assert_eq!(open("shared.xlsx", &shared)["clipped"], true);
    let commas = open("commas.csv", ",".repeat(5_000_000).as_bytes());
    assert_eq!((&commas["clipped"], &commas["width"]), (&json!(true), &json!(64)));
    assert_eq!(open("lines.csv", "a\n".repeat(1_000_000).as_bytes())["rows"].as_array().unwrap().len(), 2_000);
    assert!(started.elapsed().as_secs() < 40, "{:?}", started.elapsed());
}

#[test]
fn a_page_with_other_letters_is_not_made_into_a_pdf_with_holes() {
    let c = Case::new();
    let page = c.made("artifact.create", json!({"name": "Plan", "text": "Go → 東京"}));
    let refused = c.open(OWNER, |ctx| export(ctx, &page, "pdf")).unwrap_err();
    assert!(refused.message.contains("東 ") || refused.message.contains("東."), "{}", refused.message);
    assert!(refused.message.contains("京") && refused.message.contains("Word"), "{}", refused.message);
    assert!(c.open(OWNER, |ctx| export(ctx, &page, "docx")).is_ok());
}

#[test]
fn a_damaged_rich_text_file_is_read_without_a_crash() {
    assert_eq!(read("x.rtf", br"{\rtf1 a}}}\fonttbl b", Purpose::Library).unwrap().kind, "Documents");
}

#[test]
fn the_viewer_shows_one_sheet_or_slide_at_a_time() {
    let c = Case::new();
    let view = |file: &Entry, index| {
        let (file, data) = c.open(OWNER, |ctx| crew_core::previews::source(ctx, &file.id, file.version))?;
        crew_core::previews::preview(&file, &data, index)
    };
    let sheet = view(&c.file("costs.xlsx", &workbook()), 0).unwrap();
    assert_eq!((&sheet["label"], &sheet["count"], &sheet["rows"]), (&json!("Costs"), &json!(1), &json!([[1, ["A", "7"]]])));
    let slides = c.file("deck.pptx", &deck());
    assert!(view(&slides, 0).unwrap().to_string().contains("Welcome"));
    denied(422, view(&slides, 1));
    let list = view(&c.file("list.csv", b"name,note\nAda,\"a, b\"\n"), 0).unwrap();
    assert_eq!(list["rows"], json!([[1, ["name", "note"]], [2, ["Ada", "a, b"]]]));
    denied(422, view(&c.file("plain.txt", b"text"), 0));
    denied(422, view(&c.file("broken.docx", b"not a package"), 0));
}

#[test]
fn a_sheet_can_be_read_as_its_values_with_each_row_in_its_place() {
    let c = Case::new();
    let rows = r#"<row r="1"><c r="A1"><v>2</v></c></row><row r="3"><c r="A3"><f>SUM(A1:A2)</f><v>2</v></c><c r="B3"><f>A3*2</f></c></row>"#;
    let data = package(&[
        ("xl/workbook.xml", &format!(r#"<workbook xmlns:r="{RELS}"><sheets><sheet name="Sum" sheetId="1" r:id="rId1"/></sheets></workbook>"#)),
        ("xl/_rels/workbook.xml.rels", &format!(r#"<Relationships xmlns="{LINKS}"><Relationship Id="rId1" Type="{RELS}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#)),
        ("xl/worksheets/sheet1.xml", &format!("<worksheet><sheetData>{rows}</sheetData></worksheet>")),
    ]);
    let file = c.file("sum.xlsx", &data);
    let read = |formulas| crew_core::previews::read(&file, &data, 0, formulas).unwrap()["rows"].clone();
    assert_eq!(read(true), json!([[1, ["2"]], [3, ["=SUM(A1:A2)", "=A3*2"]]]));
    // A formula with no value kept in the file still shows itself, never an empty cell.
    assert_eq!(read(false), json!([[1, ["2"]], [3, ["2", "=A3*2"]]]));
}

#[test]
fn shared_knowledge_changes_only_through_an_admin_or_its_owner() {
    let c = Case::new();
    c.join(OTHER, "member");
    c.join(ADMIN, "admin");
    let contact = c.entry(&c.act_as(
        OTHER,
        "brain.add",
        json!({"area": "People", "slot": "Partners", "scope": "workspace", "title": "Reader",
            "text": "Workshop organiser"}),
    ));
    assert_eq!(contact.text("state"), "pending");
    let agent = c.hire("Desk", json!({"scope": "workspace"})).id;
    assert!(c.found(OWNER, "Workshop", &agent, None).is_empty());
    denied(403, c.try_act("brain.review", OTHER, edit(&contact, json!({"decision": "approved"}))));
    let approved = c.entry(&c.act_as(ADMIN, "brain.review", edit(&contact, json!({"decision": "approved"}))));
    assert_eq!(c.found(OTHER, "Workshop", &agent, None)[0]["id"], contact.id.as_str());
    let source = c.get(contact.text("source"));
    for (op, record, more) in [
        ("brain.edit", &approved, json!({"text": "Change"})),
        ("brain.delete", &approved, json!({})),
        ("source.delete", &source, json!({})),
        ("source.toggle", &source, json!({"enabled": false})),
        ("source.access", &source, json!({"scope": "private"})),
        ("restore", &approved, json!({"revision": 1})),
    ] {
        denied(403, c.try_act(op, OTHER, edit(record, more)));
    }
    let more = json!({"area": "People", "slot": "Team", "title": "Reader", "text": "Workshop organiser and facilitator"});
    let corrected = c.made("brain.edit", edit(&approved, more));
    c.act_as(ADMIN, "brain.delete", rev(&corrected));
    assert!(c.items_as(OTHER, "source").is_empty() && c.items("knowledge").is_empty());
}

#[test]
fn an_admin_cannot_read_personal_notes_or_approve_a_source_that_is_off() {
    let c = Case::new();
    c.join(OTHER, "member");
    let details = json!({"area": "People", "slot": "Team", "title": "Name", "text": "Person"});
    let note = c.entry(&c.act_as(OTHER, "brain.add", details));
    let source = c.try_get(OTHER, note.text("source")).unwrap();
    let more = json!({"area": "People", "slot": "Team", "title": "Name", "text": "Current"});
    c.act_as(OTHER, "brain.edit", edit(&note, more));
    denied(404, c.try_act("brain.delete", OWNER, rev(&note)));
    let shared = c.entry(&c.act_as(OTHER, "source.access", edit(&source, json!({"scope": "workspace"}))));
    let current = c.get(&note.id);
    assert_eq!(current.text("state"), "pending");
    let off = c.made("source.toggle", edit(&shared, json!({"enabled": false})));
    denied(422, c.try_act("brain.review", OWNER, edit(&current, json!({"decision": "approved"}))));
    c.act("source.toggle", edit(&off, json!({"enabled": true})));
    c.act("brain.review", edit(&current, json!({"decision": "approved"})));
    denied(403, c.open(OWNER, |ctx| versions(ctx, &current.id)));
}

#[test]
fn reading_a_file_again_brings_its_text_back_for_review() {
    let c = Case::new();
    c.join(OTHER, "member");
    let pdf = c.made("artifact.create", json!({"name": "Notes", "text": "Cedar wetlands"}));
    let raw = c.open(OWNER, |ctx| export(ctx, &pdf, "pdf")).unwrap().data;
    let unread = Details {
        kind: "Documents".into(),
        notice: "No readable text.".into(),
        mime: "application/pdf".into(),
        size: raw.len(),
        ..Details::default()
    };
    let file = c.upload("Notes.pdf", &raw, &unread);
    let note = c.made("brain.add", json!({"artifact": file.id, "sourceType": "File"}));
    denied(404, c.retry(OTHER, &note));
    denied(422, c.try_act("brain.review", OWNER, edit(&note, json!({"decision": "approved"}))));
    let fresh = c.retry(OWNER, &note).unwrap();
    assert!(fresh.text("text").contains("Cedar wetlands"), "{}", fresh.text("text"));
    assert_eq!(c.get(&file.id).text("text"), fresh.text("text"));
    assert_eq!(c.get(note.text("source")).text("original"), fresh.text("text"));
    assert_eq!(fresh.text("state"), "pending");
    denied(422, c.retry(OWNER, &fresh));
    let found = || c.found(OWNER, "Cedar", &c.lead.id, None);
    assert!(found().is_empty());
    c.act("brain.review", edit(&fresh, json!({"decision": "approved"})));
    assert_eq!(found()[0]["id"], note.id.as_str());
}

#[test]
fn sharing_a_page_never_shows_where_it_came_from() {
    let c = Case::new();
    c.join(OTHER, "member");
    let page = c.made("artifact.create", json!({"name": "Outlook", "text": "forecast Àpril"}));
    let page = c.open(OWNER, |ctx| {
        let mut page = ctx.find(&page.id)?;
        page.set("thread", c.main.id.as_str()).set("maker", c.lead.id.as_str());
        ctx.save(&mut page)?;
        Ok(page)
    });
    let page = page.unwrap();
    let found = |actor| c.open(actor, |ctx| library::matches(ctx, "àPRIL")).unwrap();
    assert!(found(OTHER).is_empty() && found(OWNER) == [page.id.clone()]);
    let shared = c.made("artifact.share", edit(&page, json!({"scope": "workspace"})));
    assert_eq!(found(OTHER), std::slice::from_ref(&page.id));
    let shown = |actor: &str| {
        let present = crew_core::module::all().filter_map(|m| m.present);
        c.open(actor, |ctx| {
            let mut items = vec![ctx.find(&page.id)?.view()];
            for hook in present {
                hook(ctx, &mut items)?;
            }
            Ok(items.remove(0))
        })
        .unwrap()
    };
    assert_eq!((&shown(OTHER)["thread"], &shown(OTHER)["maker"], shown(OTHER).get("text")), (&json!(""), &json!(""), None));
    assert_eq!(shown(OWNER)["thread"], c.main.id.as_str());
    denied(403, c.try_act("artifact.share", OTHER, edit(&shared, json!({"scope": "private"}))));
    denied(409, c.try_act("artifact.share", OWNER, edit(&page, json!({"scope": "private"}))));
    c.act("artifact.share", edit(&shared, json!({"scope": "private"})));
    assert!(found(OTHER).is_empty());
}

#[test]
fn an_agent_goes_back_to_earlier_instructions_and_keeps_its_name() {
    let c = Case::new();
    let agent = c.hire("Writer", json!({"instructions": "Write short."}));
    let changed = c.made("agent.change", edit(&agent, json!({"changes": {"instructions": "Write long."}})));
    let back = c.made("restore", edit(&changed, json!({"revision": agent.version})));
    assert_eq!((back.text("instructions"), back.text("name")), ("Write short.", "Writer"));
    denied(409, c.try_act("restore", OWNER, edit(&agent, json!({"revision": 1}))));
    denied(422, c.try_act("restore", OWNER, edit(&back, json!({"revision": 99}))));
}

#[test]
fn a_message_draft_is_a_file_that_mail_apps_open_as_unsent() {
    let c = Case::new();
    let mail = json!({"to": ["Zoë <zoe@example.invalid>", "b@example.invalid\r\nBcc: x@example.invalid"], "cc": [],
        "subject": "Grüße"});
    let draft = c.seed(OWNER, "artifact", json!({"name": "Hello", "type": "Drafts", "text": "Hi\nthere", "mail": mail}), "private");
    let file = c.open(OWNER, |ctx| export(ctx, &draft, "original")).unwrap();
    let text = String::from_utf8(file.data).unwrap();
    assert_eq!((file.name.as_str(), file.mime.as_str()), ("Hello.eml", "message/rfc822"));
    assert!(text.starts_with("X-Unsent: 1\r\nTo: "), "{text}");
    assert!(text.ends_with("\r\n\r\nHi\r\nthere\r\n") && !text.contains("\nBcc:") && !text.contains("\nCc:"), "{text}");
    assert!(text.contains("Subject: =?utf-8?B?") && text.is_ascii());
}

#[test]
fn a_file_of_an_unknown_kind_up_to_100_mb_is_kept_and_never_read() {
    let c = Case::new();
    let big = vec![0u8; 100_000_000];
    let found = read("model.step", &big, Purpose::Library).unwrap();
    assert_eq!((found.kind.as_str(), found.mime.as_str(), found.text.as_str()), ("Other", "application/octet-stream", ""));
    assert!(found.notice.contains("no agent reads it"));
    let file = c.upload("tool.exe", b"MZ\0\x01", &read("tool.exe", b"MZ\0\x01", Purpose::Library).unwrap());
    let out = c.open(OWNER, |ctx| export(ctx, &file, "original")).unwrap();
    assert_eq!((out.data.as_slice(), out.mime.as_str()), (&b"MZ\0\x01"[..], "application/octet-stream"));
    // A file without an ending that is not text is kept too.
    assert_eq!(read("blob", b"\xff\x00", Purpose::Library).unwrap().kind, "Other");
    let over = vec![0u8; 100_000_001];
    denied(422, read("model.step", &over, Purpose::Library));
    // A chat and the Brain still read what they take.
    denied(422, read("model.step", b"x", Purpose::Chat));
    denied(422, read("model.step", b"x", Purpose::Brain));
    let refused = c.try_act("brain.add", OWNER, json!({"artifact": file.id, "sourceType": "File"}));
    denied(422, refused);
}

#[test]
fn a_table_page_leaves_as_csv_that_no_spreadsheet_runs() {
    let c = Case::new();
    let text = "Name,Sum\n\"=HYPERLINK(\"\"http://x\"\")\",-5\n@cmd,+1\n'=text,ok\nx;=1+1;-5;+2,a\t@SUM(1)\n";
    let table = json!({"widths": [120, 90], "heading": true});
    let page = c.made("artifact.create", json!({"name": "Costs", "text": text, "table": table}));
    assert_eq!(page.get("table")["widths"][0], 120);
    let out = c.open(OWNER, |ctx| export(ctx, &page, "original")).unwrap();
    assert_eq!((out.name.as_str(), out.mime.as_str()), ("Costs.csv", "text/csv"));
    let csv = String::from_utf8(out.data).unwrap();
    // In French or German settings a spreadsheet begins a new cell at each semicolon.
    let split = "x;'=1+1;-5;'+2,a\t'@SUM(1)\n";
    assert_eq!(csv, format!("Name,Sum\n\"'=HYPERLINK(\"\"http://x\"\")\",-5\n'@cmd,'+1\n'=text,ok\n{split}"));
    denied(422, c.open(OWNER, |ctx| export(ctx, &page, "docx")));
    // The look of the table comes along with a copy and with an earlier version.
    let copy = c.made("artifact.copy", edit(&page, json!({"name": "Copy"})));
    assert_eq!(copy.get("table")["heading"], true);
    let wider = json!({"name": "Costs", "text": "a\n", "table": {"widths": [200], "heading": false}});
    let changed = c.made("artifact.edit", edit(&page, wider));
    let back = c.made("restore", edit(&changed, json!({"revision": page.version})));
    assert_eq!((back.text("text"), &back.get("table")["widths"][0]), (text, &json!(120)));
    denied(422, c.try_act("artifact.create", OWNER, json!({"name": "n", "text": "", "type": "Drafts", "table": table})));
}

#[test]
fn any_page_can_be_saved_as_a_template() {
    let c = Case::new();
    let page = c.made("artifact.create", json!({"name": "Weekly", "text": "# Week"}));
    let marked = c.made("artifact.template", edit(&page, json!({"on": true})));
    assert!(marked.has("template"));
    denied(409, c.try_act("artifact.template", OWNER, edit(&page, json!({"on": false}))));
    assert!(!c.made("artifact.copy", edit(&marked, json!({"name": "Week 2"}))).has("template"));
    assert!(!c.made("artifact.template", edit(&marked, json!({"on": false}))).has("template"));
}

#[test]
fn page_folders_move_and_delete_without_touching_access() {
    let c = Case::new();
    c.join(OTHER, "member");
    let page = c.made("artifact.create", json!({"name": "Plan", "text": "x", "scope": "workspace"}));
    let top = c.made("pagefolder.create", json!({"name": "Clients"}));
    let mid = c.made("pagefolder.create", json!({"name": "Acme", "parent": top.id}));
    let low = c.made("pagefolder.create", json!({"name": "2026", "parent": mid.id}));
    c.act("pagefolder.put", json!({"page": page.id, "folder": mid.id}));
    assert_eq!(c.get(&mid.id).strings("pages"), std::slice::from_ref(&page.id));
    denied(422, c.try_act("pagefolder.move", OWNER, edit(&c.get(&top.id), json!({"parent": low.id}))));
    c.act("pagefolder.delete", rev(&c.get(&mid.id)));
    assert_eq!(c.get(&low.id).text("parent"), top.id);
    assert_eq!(c.get(&top.id).strings("pages"), std::slice::from_ref(&page.id));
    assert_eq!(c.get(&page.id).scope, "workspace");
    // Someone else's folders are their own, and they cannot reach mine.
    assert!(c.items_as(OTHER, "pageFolder").is_empty());
    let theirs = c.entry(&c.act_as(OTHER, "pagefolder.create", json!({"name": "Mine"})));
    c.act_as(OTHER, "pagefolder.put", json!({"page": page.id, "folder": theirs.id}));
    assert_eq!(c.get(&top.id).strings("pages"), std::slice::from_ref(&page.id));
    denied(404, c.try_act("pagefolder.rename", OTHER, edit(&c.get(&top.id), json!({"name": "Theirs"}))));
}
