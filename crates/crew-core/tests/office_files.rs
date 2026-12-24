//! "Make me a file of this": what an agent makes, read back with the app's own reader and checked
//! against the rules of the file formats.

use crate::jobs_base;

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};
use std::time::{Duration, Instant};

use agent_engine::{Block, Stop, Turn, Usage};
use crew_core::{Entry, library, office};
use jobs_base::{Crew, FIXTURE, Reply};
use quick_xml::events::Event;
use serde_json::{Value, json};

fn crew() -> Crew {
    let c = Crew::new();
    c.change(&c.lead, json!({"model": FIXTURE, "permission": "Just do it"}));
    c
}

fn call(c: &Crew, name: &str, input: Value) {
    let turn = Turn {
        blocks: vec![Block::ToolUse { id: "call-1".into(), name: name.into(), input }],
        stop: Stop::ToolUse,
        usage: Usage { input: 10, output: 5, cached: 0 },
    };
    c.script.replies.lock().unwrap().extend([Reply::Turn(turn), Reply::Text("Here it is.")]);
}

/// What the last tool call answered.
fn answer(c: &Crew) -> (String, bool) {
    let requests = c.script.requests.lock().unwrap();
    let last = requests.last().unwrap().messages.last().unwrap();
    let found = last.blocks.iter().find_map(|block| match block {
        Block::ToolResult { content, is_error, .. } => Some((content.clone(), *is_error)),
        _ => None,
    });
    found.expect("a tool result")
}

/// The file the agent made, as it is stored.
fn made(c: &Crew, kind: &str, title: &str, content: &str) -> (Entry, Vec<u8>) {
    call(c, "make_file", json!({"kind": kind, "title": title, "content": content}));
    let job = c.settle(&c.send("Make me a file of this"));
    let (text, failed) = answer(c);
    assert!(!failed, "{text}");
    assert_eq!(job.text("status"), "completed", "{text}");
    // The reply shows it.
    let file = c.load(job.text("output"));
    let data = c.store.view(&c.wid, jobs_base::OWNER, |ctx| library::content(ctx, &file.id)).unwrap();
    (file, data)
}

fn parts(data: &[u8]) -> HashMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).unwrap();
    (0..zip.len())
        .map(|at| {
            let mut part = zip.by_index(at).unwrap();
            let mut content = vec![];
            part.read_to_end(&mut content).unwrap();
            (part.name().to_string(), content)
        })
        .collect()
}

/// Every element of a well formed part, with its attributes.
fn elements(part: &[u8]) -> Vec<(String, HashMap<String, String>)> {
    let source = std::str::from_utf8(part).unwrap();
    let mut reader = quick_xml::Reader::from_str(source);
    let (mut found, mut open) = (vec![], 0);
    loop {
        let event = reader.read_event().expect("well formed XML");
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(tag) | Event::Empty(tag) => {
                open += usize::from(!empty);
                let attributes = tag
                    .attributes()
                    .map(|attribute| {
                        let attribute = attribute.expect("unique attributes");
                        (attribute.key.as_ref().to_string(), attribute.value.to_string())
                    })
                    .collect();
                found.push((tag.name().as_ref().to_string(), attributes));
            }
            Event::End(_) => open -= 1,
            Event::Eof => break,
            _ => {}
        }
    }
    assert_eq!(open, 0, "{source}");
    found
}

fn resolve(folder: &str, target: &str) -> String {
    let mut out: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in target.split('/') {
        if part == ".." {
            out.pop();
        } else {
            out.push(part);
        }
    }
    out.join("/")
}

/// Content types, relationships, well formed XML and no identifier used twice.
fn sound(data: &[u8]) -> HashMap<String, Vec<u8>> {
    let parts = parts(data);
    let types = elements(&parts["[Content_Types].xml"]);
    let listed = |tag: &str, key: &str| -> HashSet<String> {
        types.iter().filter(|(name, _)| name == tag).map(|(_, a)| a[key].clone()).collect()
    };
    let (defaults, named) = (listed("Default", "Extension"), listed("Override", "PartName"));
    for name in &named {
        assert!(parts.contains_key(name.trim_start_matches('/')), "{name} is listed and missing");
    }
    for (name, content) in &parts {
        let ending = name.rsplit_once('.').unwrap().1;
        assert!(defaults.contains(ending), "{name} has no content type");
        if ending == "xml" && name != "[Content_Types].xml" {
            assert!(named.contains(&format!("/{name}")), "{name} has no content type of its own");
        }
        if ending != "xml" && ending != "rels" {
            continue;
        }
        let found = elements(content);
        for key in ["p:cNvPr", "p:sldId", "sheet"] {
            let ids: Vec<&str> =
                found.iter().filter(|(tag, _)| tag == key).filter_map(|(_, a)| a.get("id").or(a.get("sheetId"))).map(String::as_str).collect();
            assert_eq!(ids.len(), ids.iter().collect::<HashSet<_>>().len(), "{key} ids in {name}");
        }
        let (folder, file) = name.rsplit_once('/').unwrap_or(("", name));
        if ending == "rels" {
            let folder = folder.strip_suffix("_rels").unwrap().trim_end_matches('/');
            let mut ids = HashSet::new();
            for (_, a) in found.iter().filter(|(tag, _)| tag == "Relationship") {
                assert!(ids.insert(a["Id"].clone()), "{name} repeats {}", a["Id"]);
                assert!(!a.contains_key("TargetMode"), "{name} points outside the file");
                let target = resolve(folder, &a["Target"]);
                assert!(parts.contains_key(&target), "{name} points at {target}");
            }
            continue;
        }
        let rels = parts.get(&resolve(folder, &format!("_rels/{file}.rels")));
        let known: HashSet<String> = rels
            .map(|rels| elements(rels).iter().filter_map(|(_, a)| a.get("Id").cloned()).collect())
            .unwrap_or_default();
        for (tag, a) in &found {
            for key in ["r:id", "r:embed"] {
                if let Some(id) = a.get(key) {
                    assert!(known.contains(id), "{tag} in {name} uses {id}");
                }
            }
        }
    }
    parts
}

fn text(parts: &HashMap<String, Vec<u8>>, name: &str) -> String {
    String::from_utf8(parts[name].clone()).unwrap()
}

/// An extra look with Quick Look, where it can run. It cannot inside a sandbox or away from a Mac.
fn quick_look(name: &str, data: &[u8]) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let (path, said) = (folder.path().join(name), folder.path().join("said"));
    std::fs::write(&path, data).unwrap();
    let out = std::fs::File::create(&said).unwrap();
    let mut viewer = std::process::Command::new("/usr/bin/qlmanage")
        .args(["-t", "-s", "200", "-o"])
        .arg(folder.path())
        .arg(&path)
        .stdout(out.try_clone().unwrap())
        .stderr(out)
        .spawn()
        .unwrap();
    let limit = Instant::now() + Duration::from_secs(30);
    while viewer.try_wait().unwrap().is_none() {
        if Instant::now() > limit {
            viewer.kill().unwrap();
            viewer.wait().unwrap();
            return eprintln!("Quick Look did not answer, so {name} was not looked at.");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let said = String::from_utf8_lossy(&std::fs::read(said).unwrap()).into_owned();
    if said.contains("sandbox") {
        return eprintln!("Quick Look cannot run here, so {name} was not looked at.");
    }
    assert!(folder.path().join(format!("{name}.png")).exists(), "Quick Look could not open {name}: {said}");
}

const LETTER: &str = "## Findings\n\nThe **heron** is back.\nIt nests [here](https://example.com/n).\n\n\
    - first\n  - deeper\n\n3. third\n4. fourth\n\n| Bird | Seen |\n|---|---|\n| Heron | 4 |\n\n\
    [run](javascript:alert(1))";

#[test]
fn a_word_file_is_private_readable_and_shown_in_the_reply() {
    let c = crew();
    let (file, data) = made(&c, "word", "Bird report", LETTER);
    assert_eq!((file.text("name"), file.scope.as_str()), ("Bird report.docx", "private"));
    assert_eq!((file.text("type"), file.has("uploaded")), ("Documents", true));
    assert_eq!(file.text("maker"), c.lead.id);
    let view = office::preview(&data, "docx", 0, false).unwrap();
    let blocks: Vec<(&str, &Value)> =
        view["blocks"].as_array().unwrap().iter().map(|b| (b[0].as_str().unwrap(), &b[1])).collect();
    assert!(blocks.contains(&("h2", &json!("Bird report"))) && blocks.contains(&("h3", &json!("Findings"))), "{view}");
    assert!(blocks.contains(&("bullet", &json!("first"))), "{view}");
    assert!(blocks.contains(&("table", &json!([["Bird", "Seen"], ["Heron", "4"]]))), "{view}");
    assert!(file.text("text").contains("The heron is back."), "{}", file.text("text"));
    let parts = sound(&data);
    let document = text(&parts, "word/document.xml");
    assert!(document.contains("<w:b/>") && !document.contains("**"));
    // Links are words, and a link that would run something is only its label.
    assert!(document.contains("(https://example.com/n)") && !document.contains("javascript"));
    assert!(!document.contains("hyperlink") && file.text("text").ends_with("run"), "{}", file.text("text"));
    quick_look("Bird report.docx", &data);
    assert!(text(&parts, "word/numbering.xml").contains("w:startOverride w:val=\"3\""));
    if cfg!(target_os = "macos") {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.docx");
        std::fs::write(&path, &data).unwrap();
        let read = std::process::Command::new("/usr/bin/textutil").args(["-convert", "txt", "-stdout"]).arg(&path).output();
        let read = read.unwrap();
        let words = String::from_utf8_lossy(&read.stdout);
        assert!(read.status.success() && words.contains("Findings") && words.contains("Heron"), "{words}");
    }
}

#[test]
fn an_ending_typed_in_the_title_is_not_the_heading() {
    let c = crew();
    let (file, data) = made(&c, "word", "Bird report.DOCX", "Grey.");
    assert_eq!(file.text("name"), "Bird report.docx");
    let view = office::preview(&data, "docx", 0, false).unwrap();
    assert_eq!(view["blocks"][0], json!(["h2", "Bird report"]));
}

#[test]
fn a_spreadsheet_keeps_numbers_dates_and_only_safe_formulas() {
    let c = crew();
    let content = "## Sales\n\n| Day | Amount | Note |\n|---|---|---|\n| 2026-03-01 | 1200.5 | 007 |\n\
        | 2026-03-02 | 15% | =HYPERLINK(\"https://evil.example\",\"x\") |\n\
        | Total | =SUM(B2:B3) | =cmd\\|' /C calc'!A0 |\n| Loop | =B5+1 | =[1]Sheet1!A1 |\n| Twice | =B2*B2*2 | =round(B2) |";
    let (file, data) = made(&c, "spreadsheet", "March", content);
    assert_eq!(file.text("name"), "March.xlsx");
    let view = office::preview(&data, "xlsx", 0, true).unwrap();
    assert_eq!((view["count"].as_u64(), view["label"].as_str()), (Some(1), Some("Sales")));
    let cell = |row: usize, column: usize| view["rows"][row][1][column].as_str().unwrap().to_string();
    assert_eq!([cell(0, 0), cell(0, 2)], ["Day", "Note"]);
    quick_look("March.xlsx", &data);
    // The app's own viewer shows a date as a date and a percentage as one, and leading zeros stay.
    assert_eq!([cell(1, 0), cell(1, 1), cell(1, 2), cell(2, 1)], ["2026-03-01", "1200.5", "007", "15%"]);
    // The same words are what search and agents read, and what "Make an editable table" gets.
    assert!(file.text("text").contains("2026-03-01\t1200.5\t007") && file.text("text").contains("15%"), "{}", file.text("text"));
    assert_eq!(office::preview(&data, "xlsx", 0, false).unwrap()["rows"][1][1][0], "2026-03-01");
    assert_eq!(cell(3, 1), "=SUM(B2:B3)");
    assert_eq!(cell(5, 1), "=B2*B2*2");
    assert_eq!(cell(5, 2), "=ROUND(B2,0)");
    let parts = sound(&data);
    let sheet = text(&parts, "xl/worksheets/sheet1.xml");
    let formulas: Vec<&str> = sheet.split("<f>").skip(1).map(|rest| rest.split("</f>").next().unwrap()).collect();
    assert_eq!(formulas, ["SUM(B2:B3)", "B2*B2*2", "ROUND(B2,0)"]);
    // Bold heading row, dates shown as dates, columns with a width.
    assert!(sheet.contains("<c r=\"A1\" s=\"1\" t=\"inlineStr\"") && sheet.contains("<c r=\"A2\" s=\"2\">"), "{sheet}");
    assert!(sheet.contains("customWidth=\"1\""));
    let (said, _) = answer(&c);
    assert!(said.contains("4 cell(s) starting with ="), "{said}");
}

#[test]
fn a_spreadsheet_is_also_made_from_csv() {
    let c = crew();
    let (_, data) = made(&c, "spreadsheet", "List", "name,count\n\"Grey, heron\",4\n");
    let view = office::preview(&data, "xlsx", 0, false).unwrap();
    assert_eq!(view["rows"], json!([[1, ["name", "count"]], [2, ["Grey, heron", "4"]]]));
    sound(&data);
}

#[test]
fn sheet_names_are_ones_a_spreadsheet_accepts() {
    let c = crew();
    // Cut to 27 characters, this heading would end in an apostrophe.
    let content = "## abcdefghijklmnopqrstuvwxyz'yz\n\n| a |\n|---|\n| 1 |\n\n## history\n\n| a |\n|---|\n| 2 |\n";
    let (_, data) = made(&c, "spreadsheet", "Names", content);
    let workbook = text(&sound(&data), "xl/workbook.xml");
    let names: Vec<&str> = workbook.split("<sheet name=\"").skip(1).map(|rest| rest.split('"').next().unwrap()).collect();
    assert_eq!(names, ["abcdefghijklmnopqrstuvwxyz", "Sheet"]);
}

fn png() -> Vec<u8> {
    let mut out = Cursor::new(vec![]);
    image::RgbImage::new(40, 20).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn slides_have_a_title_levels_a_table_a_picture_and_notes() {
    let c = crew();
    let details = crew_core::extract::inspect("heron.png", &png(), crew_core::extract::Purpose::Library).unwrap();
    let private = library::Audience { scope: "private".into(), ..library::Audience::default() };
    let picture = c
        .store
        .edit(&c.wid, jobs_base::OWNER, |ctx| {
            library::store_upload(ctx, &private, "heron.png", &png(), &details, Value::Null)
        })
        .unwrap();
    let content = format!(
        "#!slides\n# Herons\n\n- grey\n  - tall\n\n```notes\nSay hello.\n```\n---\n## Count\n\n| Year | Seen |\n|---|---|\n\
         | 2026 | 4 |\n\n![A heron](mercury:file/{})\n![Away](https://example.com/a.png)\n",
        picture.id
    );
    let (file, data) = made(&c, "slides", "Birds", &content);
    assert_eq!(file.text("name"), "Birds.pptx");
    let first = office::preview(&data, "pptx", 0, false).unwrap();
    assert_eq!(first["count"], 2);
    assert_eq!((first["shapes"][0]["title"].as_bool(), first["shapes"][0]["text"].as_str()), (Some(true), Some("Herons")));
    assert_eq!(first["shapes"][1]["text"], "grey\ntall");
    assert_eq!(first["notes"], "Say hello.");
    let second = office::preview(&data, "pptx", 1, false).unwrap();
    assert_eq!(second["tables"], json!([[["Year", "Seen"], ["2026", "4"]]]));
    assert_eq!(second["shapes"][1]["text"], "Picture: Away");
    let parts = sound(&data);
    assert!(text(&parts, "ppt/slides/slide1.xml").contains("lvl=\"1\""));
    assert!(text(&parts, "ppt/slides/slide2.xml").contains("<a:blip r:embed=\"rId2\"/>"));
    assert_eq!(parts["ppt/media/image1.png"], png());
    quick_look("Birds.pptx", &data);
    let (said, _) = answer(&c);
    assert!(said.contains("2 slide(s)") && said.contains("1 picture(s) could not be put in"), "{said}");
}

#[test]
fn a_long_slide_goes_on_to_the_next() {
    let c = crew();
    let points: String = (1..=20).map(|n| format!("- point {n}\n")).collect();
    let (_, data) = made(&c, "slides", "Many", &points);
    let second = office::preview(&data, "pptx", 1, false).unwrap();
    assert_eq!(second["count"], 2);
    assert_eq!(second["shapes"][0]["text"], "Many");
    assert!(second["shapes"][1]["text"].as_str().unwrap().ends_with("point 20"), "{second}");
    sound(&data);
}

#[test]
fn a_pdf_holds_the_words_without_their_marks() {
    let c = crew();
    let (file, data) = made(&c, "pdf", "Bird report", LETTER);
    assert_eq!(file.text("name"), "Bird report.pdf");
    assert!(data.starts_with(b"%PDF-"));
    assert!(file.text("text").contains("The heron is back.") && !file.text("text").contains("**"), "{}", file.text("text"));
}

#[test]
fn a_kind_the_app_cannot_write_is_refused_and_nothing_is_saved() {
    let c = crew();
    call(&c, "make_file", json!({"kind": "exe", "title": "x", "content": "y"}));
    c.settle(&c.send("Make it"));
    assert!(answer(&c).1);
    assert!(c.items("artifact").is_empty());
}

#[test]
fn agents_are_told_how_to_write_slides_that_play() {
    let c = crew();
    call(&c, "list_files", json!({}));
    c.settle(&c.send("Hello"));
    let requests = c.script.requests.lock().unwrap();
    for name in ["save_page", "make_file"] {
        let tool = requests[0].tools.iter().find(|tool| tool.name == name).unwrap_or_else(|| panic!("{name}"));
        assert!(tool.description.contains("#!slides") && tool.description.contains("#!play"), "{}", tool.description);
    }
}

#[test]
fn a_table_page_leaves_as_excel_with_its_own_formulas() {
    let c = crew();
    let cells = "Item,Price\nTea,4\nSum,=SUM(B2:B2)\nBad,\"=WEBSERVICE(\"\"https://evil.example\"\")\"\n";
    let page = c.entry(c.act(
        "artifact.create",
        json!({"name": "Costs", "text": cells, "table": {"widths": [210, 70], "heading": true}}),
    ));
    let out = c.store.view(&c.wid, jobs_base::OWNER, |ctx| library::export(ctx, &ctx.get(&page.id, "artifact")?, "xlsx")).unwrap();
    assert_eq!(out.name, "Costs.xlsx");
    let sheet = text(&sound(&out.data), "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<f>SUM(B2:B2)</f>") && !sheet.contains("<f>WEB"), "{sheet}");
    assert!(sheet.contains("width=\"30\""), "{sheet}");
}

#[test]
fn a_task_list_keeps_its_marks_in_a_pdf() {
    let c = crew();
    let (file, _) = made(&c, "pdf", "Plan", "- [x] Book room\n- [ ] Send agenda");
    let words = file.text("text");
    assert!(words.contains("[x] Book room") && words.contains("[ ] Send agenda"), "{words}");
    assert!(!words.contains('?') && !words.contains("can't be shown"), "{words}");
}

#[test]
fn a_long_chain_that_runs_upwards_stays_formulas_and_a_loop_does_not() {
    let c = crew();
    // A running balance with the newest row on top: each cell reads the one below.
    let mut cells = String::from("Amount,Balance\n");
    for row in 2..300 {
        cells += &format!("1,=B{}+A{row}\n", row + 1);
    }
    cells += "1,5\n=B301+1,=SUM(A301:A301)\n=B301,\n";
    let page = c.entry(c.act(
        "artifact.create",
        json!({"name": "Balance", "text": cells, "table": {"widths": [90, 90], "heading": true}}),
    ));
    let out = c.store.view(&c.wid, jobs_base::OWNER, |ctx| library::export(ctx, &ctx.get(&page.id, "artifact")?, "xlsx")).unwrap();
    let sheet = text(&sound(&out.data), "xl/worksheets/sheet1.xml");
    assert_eq!(sheet.matches("<f>").count(), 298);
    assert!(sheet.contains("<f>B3+A2</f>"), "the top of the chain");
    // A301 reads B301, which adds up A301: a loop, so both stay words, and so does what reads them.
    assert!(!sheet.contains("<f>B301+1</f>") && !sheet.contains("<f>SUM(A301:A301)</f>") && !sheet.contains("<f>B301</f>"), "loop");
}

#[test]
fn csv_in_a_code_block_is_read_without_the_fence() {
    let c = crew();
    let (_, data) = made(&c, "spreadsheet", "Tea", "```csv\nItem,Price\nTea,4\nSum,=SUM(B2:B2)\n```");
    let view = office::preview(&data, "xlsx", 0, true).unwrap();
    assert_eq!(view["rows"], json!([[1, ["Item", "Price"]], [2, ["Tea", "4"]], [3, ["Sum", "=SUM(B2:B2)"]]]));
}

#[test]
fn two_files_from_one_request_are_both_on_the_reply() {
    let c = crew();
    let turn = |id: &str, input: Value| Turn {
        blocks: vec![Block::ToolUse { id: id.into(), name: "make_file".into(), input }],
        stop: Stop::ToolUse,
        usage: Usage { input: 10, output: 5, cached: 0 },
    };
    c.script.replies.lock().unwrap().extend([
        Reply::Turn(turn("call-1", json!({"kind": "word", "title": "Notes", "content": "Grey."}))),
        Reply::Turn(turn("call-2", json!({"kind": "slides", "title": "Talk", "content": "# Grey"}))),
        Reply::Text("Here they are."),
    ]);
    let job = c.settle(&c.send("A Word file and slides"));
    let made: Vec<&str> = job.items("made").iter().filter_map(Value::as_str).collect();
    let names: Vec<String> = made.iter().map(|id| c.load(id).text("name").to_string()).collect();
    assert_eq!(names, ["Notes.docx", "Talk.pptx"]);
    assert_eq!(job.text("output"), made[1]);
}

fn kept_picture(c: &Crew, width: u32) -> Entry {
    let mut out = Cursor::new(vec![]);
    image::RgbImage::new(width, 4).write_to(&mut out, image::ImageFormat::Png).unwrap();
    let data = out.into_inner();
    let details = crew_core::extract::inspect("a.png", &data, crew_core::extract::Purpose::Library).unwrap();
    let private = library::Audience { scope: "private".into(), ..library::Audience::default() };
    c.store
        .edit(&c.wid, jobs_base::OWNER, |ctx| library::store_upload(ctx, &private, "a.png", &data, &details, Value::Null))
        .unwrap()
}

#[test]
fn a_picture_used_again_is_in_the_slides_once() {
    let c = crew();
    let picture = kept_picture(&c, 8);
    let mention = format!("![a](mercury:file/{})\n", picture.id);
    let content = format!("# One\n\n{mention}{mention}---\n# Two\n\n{mention}");
    let (_, data) = made(&c, "slides", "Again", &content);
    let parts = sound(&data);
    let media = parts.keys().filter(|name| name.starts_with("ppt/media/")).count();
    assert_eq!(media, 1);
    assert_eq!(text(&parts, "ppt/slides/slide1.xml").matches("<p:pic>").count(), 2);
    assert_eq!(text(&parts, "ppt/slides/slide2.xml").matches("<p:pic>").count(), 1);
}

#[test]
fn only_so_many_different_pictures_go_into_one_file() {
    let c = crew();
    let content: String = (1..=41).map(|n| format!("![a](mercury:file/{})\n", kept_picture(&c, n).id)).collect();
    let (_, data) = made(&c, "slides", "Lots", &format!("# Lots\n\n{content}"));
    let media = sound(&data).keys().filter(|name| name.starts_with("ppt/media/")).count();
    assert_eq!(media, 40);
    let (said, _) = answer(&c);
    assert!(said.contains("1 picture(s) could not be put in") && said.contains("40 pictures"), "{said}");
}
