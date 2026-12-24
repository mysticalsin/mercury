//! What the company knows: finding it by words and meaning, where it came from, what is kept after it
//! is deleted, lines of the brief drawn from documents, and pictures described by a model.

use crate::jobs_base;

use std::sync::{Arc, LazyLock};

use agent_engine::{Block, Stop, Turn, Usage};
use crew_core::library::Audience;
use crew_core::model_status::Offer;
use crew_core::{Config, Entry, brain, library, sites, web};
use jobs_base::{Crew, FIXTURE, OTHER, OWNER, Reply, rev, status};
use serde_json::{Value, json};
use workspace_core::embed::Model;

/// A model of a few words, in the published file formats.
fn tiny() -> Option<Arc<Model>> {
    static TINY: LazyLock<Arc<Model>> = LazyLock::new(|| {
        let rows: [(&str, [f32; 4]); 5] = [
            ("[UNK]", [9.0, 9.0, 9.0, 9.0]),
            ("gym", [1.0, 0.1, 0.0, 0.0]),
            ("fitness", [0.9, 0.2, 0.0, 0.0]),
            ("invoice", [0.0, 0.0, 1.0, 0.1]),
            ("subscription", [0.0, 0.0, 0.1, 1.0]),
        ];
        let header = r#"{"embeddings":{"dtype":"F32","shape":[5,4],"data_offsets":[0,80]}}"#;
        let mut table = (header.len() as u64).to_le_bytes().to_vec();
        table.extend(header.bytes());
        table.extend(rows.iter().flat_map(|(_, row)| row.iter().flat_map(|v| v.to_le_bytes())));
        let vocab: serde_json::Map<String, Value> =
            rows.iter().enumerate().map(|(at, row)| (row.0.to_string(), at.into())).collect();
        let tokenizer = json!({"model": {"vocab": vocab}}).to_string();
        Arc::new(Model::parse("tiny", &table, tokenizer.as_bytes()).unwrap())
    });
    Some(TINY.clone())
}

fn meaning() -> Crew {
    Crew::with(Config { meaning: Some(tiny), ..Config::default() })
}

fn add(c: &Crew, actor: &str, data: Value) -> Entry {
    let item = c.act_as(actor, "brain.add", data).unwrap();
    c.store.view(&c.wid, actor, |ctx| ctx.find(item["id"].as_str().unwrap())).unwrap()
}

fn found_by(c: &Crew, actor: &str, query: &str, agent: &str) -> Vec<Value> {
    c.store.view(&c.wid, actor, |ctx| brain::search(ctx, query, agent, None, 5, true)).unwrap()
}

fn found(c: &Crew, query: &str) -> Vec<Value> {
    found_by(c, OWNER, query, "")
}

fn titles(hits: &[Value]) -> Vec<&str> {
    hits.iter().map(|hit| hit["title"].as_str().unwrap()).collect()
}

#[test]
fn saved_knowledge_is_found_by_meaning_once_the_index_has_caught_up() {
    let c = meaning();
    let item = add(&c, OWNER, json!({"title": "Plans", "text": "Our fitness offer opens in May."}));
    add(&c, OWNER, json!({"title": "Money", "text": "Send each invoice on Friday."}));
    assert!(found(&c, "gym").is_empty(), "not indexed yet");
    c.tick();
    let hits = found(&c, "gym");
    assert_eq!(titles(&hits), ["Plans"]);
    let hit = &hits[0];
    assert_eq!((hit["store"].as_str(), hit["id"].as_str()), (Some("knowledge"), Some(item.id.as_str())));
    assert_eq!((hit["version"].as_i64(), hit["date"].as_i64()), (Some(item.version), Some(item.updated)));
    assert_eq!(hit["readers"], format!("private:{OWNER}"));
    assert!(hit["excerpt"].as_str().unwrap().contains("fitness"), "{hit}");

    // Without the model, the same question finds nothing that shares no word.
    let words = Crew::new();
    add(&words, OWNER, json!({"title": "Plans", "text": "Our fitness offer opens in May."}));
    words.tick();
    assert!(found(&words, "gym").is_empty());
    assert_eq!(titles(&found(&words, "fitness")), ["Plans"]);
}

#[test]
fn what_a_reader_may_not_use_is_never_ranked() {
    let c = meaning();
    c.join();
    let (other, _) = c.hire("Scout", json!({}));
    add(&c, OWNER, json!({"title": "Mine", "text": "The fitness budget is private."}));
    c.note("The fitness lesson of one agent only.", &other.id);
    c.tick();
    assert!(found_by(&c, OTHER, "gym", "").is_empty());
    assert_eq!(titles(&found(&c, "gym")), ["Mine"]);
}

#[test]
fn the_company_website_comes_before_an_older_file_that_disagrees() {
    let c = Crew::new();
    c.sql("UPDATE workspaces SET options=json_set(coalesce(options,'{}'),'$.website','https://www.acme.example')", []);
    let page = c.note("The entry price is nine pounds.", "");
    c.change(&c.load(page.text("source")), json!({"type": "Webpage", "url": "https://acme.example/prices"}));
    std::thread::sleep(std::time::Duration::from_millis(5));
    c.note("Entry price: the entry price is seven pounds.", "");
    let hits = found(&c, "entry price");
    assert_eq!(hits[0]["id"], page.id.as_str());
    assert_eq!(hits[0]["from"], "your website");
    assert!(hits[1]["from"].is_null());
}

#[test]
fn a_forgotten_contact_stays_away_from_automatic_sources_but_can_be_added_by_hand() {
    let c = Crew::new();
    let person = json!({"area": "People", "slot": "Customers", "title": "Ada Byron", "text": "Buys for Byron Ltd. ada@byron.example"});
    let item = add(&c, OWNER, person.clone());
    c.act("brain.delete", rev(&item, json!({}))).unwrap();
    let again = json!({"area": "People", "memories": ["Ada Byron\nBuys for Byron Ltd.", "New address ada@byron.example"]});
    assert_eq!(c.act("brain.import", again).unwrap()["skipped"], 2);
    assert!(c.items("knowledge").is_empty());
    let left = c.store.read(|db| {
        Ok(db.query_row("SELECT group_concat(salt||hex(mark)) FROM forgotten_contacts", [], |r| r.get::<_, String>(0))?)
    });
    assert!(!left.unwrap().to_lowercase().contains("byron"), "only fingerprints remain");
    add(&c, OWNER, person);
    assert_eq!(c.items("knowledge").len(), 1);
}

#[test]
fn deleted_shared_knowledge_can_be_restored_for_thirty_days() {
    let c = Crew::new();
    let item = add(&c, OWNER, json!({"scope": "workspace", "title": "Opening", "text": "We open at nine."}));
    let secret = add(&c, OWNER, json!({"title": "Diary", "text": "Only mine."}));
    for gone in [&item, &secret] {
        c.act("brain.delete", rev(gone, json!({}))).unwrap();
    }
    let listed = |c: &Crew| {
        let mut items = Vec::new();
        c.store.view(&c.wid, OWNER, |ctx| (crew_core::brain_keeping::MODULE.present.unwrap())(ctx, &mut items)).unwrap();
        items
    };
    let list = listed(&c);
    assert_eq!(list.len(), 1, "private knowledge is not kept");
    assert_eq!((list[0]["title"].as_str(), list[0]["kind"].as_str()), (Some("Opening"), Some("deletedKnowledge")));
    assert!(list[0].get("text").is_none());
    c.act("brain.restore", json!({"id": item.id})).unwrap();
    assert_eq!(c.load(&item.id).text("text"), "We open at nine.");
    assert_eq!(titles(&found(&c, "open")), ["Opening"]);
    assert!(listed(&c).is_empty());

    let item = c.load(&item.id);
    c.act("brain.delete", rev(&item, json!({}))).unwrap();
    c.sql("UPDATE deleted_knowledge SET deleted=deleted-31*86400000", []);
    assert!(listed(&c).is_empty());
    assert_eq!(status(c.act("brain.restore", json!({"id": item.id}))), 404);
}

#[test]
fn a_person_can_name_the_agent_that_handles_a_contact() {
    let c = Crew::new();
    let (scout, _) = c.hire("Scout", json!({}));
    let item = add(&c, OWNER, json!({"area": "People", "title": "Ada Byron", "text": "Buys for Byron."}));
    c.act("brain.handler", rev(&item, json!({"agent": scout.id}))).unwrap();
    assert_eq!(c.load(&item.id).text("handledBy"), scout.id);
    assert_eq!(found(&c, "Byron")[0]["handledBy"], "Scout");
}

#[test]
fn a_line_for_the_brief_is_offered_with_its_document_and_saved_only_on_a_yes() {
    let c = Crew::new();
    let document = add(&c, OWNER, json!({"title": "Handbook", "area": "Playbooks",
        "text": "Welcome.\nCustomers choose us because we deliver in one day.\nBring a pen."}));
    let asked = json!({"area": "Business", "slot": "Why customers choose us", "about": "Your differentiators."});
    let offered = c.act("brain.lines", asked.clone()).unwrap();
    let line = &offered["lines"][0];
    assert_eq!(line["line"], "Customers choose us because we deliver in one day.");
    assert_eq!(line["title"], "Handbook");
    assert_eq!(c.items("knowledge").len(), 1, "nothing is saved by asking");
    let yes = json!({"id": document.id, "version": document.version, "line": line["line"], "area": "Business",
        "slot": "Why customers choose us"});
    let saved = c.entry(c.act("brain.brief", yes));
    assert_eq!((saved.text("slot"), saved.text("drawnFrom")), ("Why customers choose us", document.text("source")));
    assert_eq!(c.act("brain.lines", asked).unwrap()["lines"], json!([]), "that line is written now");
}

fn picture(c: &Crew) -> Entry {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(8, 8, image::Rgb([200, 10, 10])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let audience = Audience { scope: "private".into(), ..Audience::default() };
    let item = c.store.edit(&c.wid, OWNER, |ctx| {
        let details = crew_core::extract::inspect("sign.png", png.get_ref(), crew_core::extract::Purpose::Brain)?;
        let file = library::store_upload(ctx, &audience, "sign.png", png.get_ref(), &details, json!({}))?;
        brain::add(ctx, brain::Add { scope: "private".into(), area: "Business".into(), artifact: file.id,
            kind: brain::SourceType::File, ..brain::Add::default() }, None)
    });
    item.unwrap()
}

fn sees(c: &Crew, here: bool) {
    let offer = Offer { images: true, on_device: here, ..Offer::default() };
    c.store.config.offers.write().unwrap().insert(FIXTURE.into(), offer);
    c.script.remote.store(!here, std::sync::atomic::Ordering::Relaxed);
}

fn says(c: &Crew, text: &str) {
    let blocks = vec![Block::Text { text: text.into() }];
    c.script.replies.lock().unwrap().push_back(Reply::Turn(Turn { blocks, stop: Stop::End, usage: Usage::default() }));
}

/// Ticks for a while, until the picture has words.
fn described(c: &Crew, item: &Entry) -> Entry {
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(15));
        c.tick();
        if !c.load(&item.id).text("text").is_empty() {
            break;
        }
    }
    c.load(&item.id)
}

#[test]
fn a_model_on_this_mac_describes_a_picture_by_itself_and_it_still_waits_for_review() {
    let c = Crew::new();
    sees(&c, true);
    says(&c, "A red sign.");
    let item = picture(&c);
    let now = described(&c, &item);
    assert_eq!((now.text("text"), now.text("state")), ("A red sign.", "pending"));
    let notice = c.load(now.text("source")).text("notice").to_string();
    assert!(notice.contains("Check it against the picture"), "{notice}");
}

#[test]
fn a_model_elsewhere_describes_a_picture_only_after_the_person_allows_it() {
    let c = Crew::new();
    sees(&c, false);
    says(&c, "A red sign.");
    let item = picture(&c);
    for _ in 0..3 {
        c.tick();
        std::thread::sleep(std::time::Duration::from_millis(1100));
    }
    assert!(c.script.requests.lock().unwrap().is_empty(), "nothing left this Mac");
    assert_eq!(c.load(&item.id).text("text"), "");
    c.act("brain.pictures", json!({"cloud": true})).unwrap();
    let added = picture(&c);
    assert_eq!(described(&c, &added).text("text"), "A red sign.");
    let sent = c.store.read(|db| {
        Ok(db.query_row("SELECT count(*) FROM action_record WHERE kind='send'", [], |r| r.get::<_, i64>(0))?)
    });
    assert_eq!(sent.unwrap(), 1, "what left is on the record");
}

#[test]
fn old_office_files_and_zips_say_which_format_to_save_instead() {
    for (name, format) in [("a.doc", ".docx"), ("a.xls", ".xlsx"), ("a.ppt", ".pptx"), ("a.zip", "Unzip")] {
        let refused = crew_core::extract::inspect(name, b"data", crew_core::extract::Purpose::Brain).unwrap_err();
        assert!(refused.message.contains(format), "{name}: {}", refused.message);
    }
}

#[test]
fn a_whole_site_read_takes_as_many_pages_as_the_person_chose() {
    let c = Crew::new();
    let website = |pages: usize| json!({"url": format!("https://example.com/{pages}"), "pages": pages});
    assert_eq!(status(c.act("website.add", website(30))), 422);
    for (chosen, kept) in [(20, 20), (50, 50), (200, 60)] {
        let mut record = c.entry(c.act("website.add", website(chosen)));
        let links = (0..59).map(|n| format!("https://example.com/page-{n}")).collect();
        sites::discover(&mut record, "https://example.com", &web::Page { links, ..web::Page::default() });
        assert_eq!(record.items("addresses").len(), kept, "up to {chosen}");
        assert_eq!(record.has("capped"), kept < 60);
    }
}

#[test]
fn a_yes_for_a_model_elsewhere_covers_only_pictures_added_by_hand_afterwards() {
    let c = Crew::new();
    sees(&c, false);
    says(&c, "A red sign.");
    let waiting = picture(&c);
    std::thread::sleep(std::time::Duration::from_millis(5));
    c.act("brain.pictures", json!({"cloud": true})).unwrap();
    // Copied from a connected folder, so nobody added it by hand.
    let copied = picture(&c);
    let source = c.load(copied.text("source"));
    c.change(&source, json!({"folderId": "f1"}));
    let added = picture(&c);
    assert_eq!(described(&c, &added).text("text"), "A red sign.");
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(1100));
        c.tick();
    }
    assert_eq!(c.script.requests.lock().unwrap().len(), 1, "only the one added by hand was sent");
    assert_eq!((c.load(&waiting.id).text("text"), c.load(&copied.id).text("text")), ("", ""));
}

#[test]
fn a_picture_is_tried_again_after_a_passing_error() {
    let c = Crew::new();
    sees(&c, true);
    let busy = agent_engine::EngineError::Unreachable { provider: "Ollama".into() };
    c.script.replies.lock().unwrap().push_back(Reply::Fail(busy));
    says(&c, "A red sign.");
    let item = picture(&c);
    let tried = |c: &Crew| c.load(item.text("source"));
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(15));
        c.tick();
        if !tried(&c).text("notice").is_empty() {
            break;
        }
    }
    let source = tried(&c);
    assert!(source.text("notice").contains("tries again"), "{}", source.text("notice"));
    // The wait is over.
    c.change(&source, json!({"describeAfter": 0}));
    assert_eq!(described(&c, &item).text("text"), "A red sign.");
}
