//! Bringing an old second brain along. Every file here is small, made by the test, and about
//! invented people.

use std::io::{Cursor, Write};
use std::path::Path;

use workspace_core::WorkspaceVault;
use workspace_core::imports::File;

fn vault() -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    (dir, vault)
}

fn imported(vault: &WorkspaceVault) -> Vec<workspace_core::NoteItem> {
    vault.load_notes().into_iter().filter(|n| n.folder.starts_with("Imported")).collect()
}

fn file(path: &str, data: impl Into<Vec<u8>>) -> Vec<File> {
    vec![File { path: path.into(), data: data.into() }]
}

fn zipped(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Everything a person would see in the folder of the vault.
fn everything(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
            }
            found.push(name);
        }
    }
    found.sort();
    found
}

const CHATGPT: &str = r#"[{"title":"Mooring plan","create_time":1767623400.5,"conversation_id":"c-1","current_node":"c","mapping":{
"a":{"message":{"author":{"role":"system"},"content":{"parts":["be brief"]}},"parent":null,"children":["b"]},
"b":{"message":{"author":{"role":"user"},"content":{"parts":["Where does the Sand boat tie up?"]}},"parent":"a","children":["x","c"]},
"x":{"message":{"author":{"role":"assistant"},"content":{"parts":["An answer that was dropped"]}},"parent":"b","children":[]},
"c":{"message":{"author":{"role":"assistant"},"content":{"parts":["At pier four."]}},"parent":"b","children":[]}}},
{"title":"Nothing","mapping":{}}]"#;

const CLAUDE: &str = r#"[{"uuid":"u-1","name":"","created_at":"2026-01-05T14:30:00.000000Z","chat_messages":[
{"sender":"human","text":"Draft the harbour note","content":[],"attachments":[{"file_name":"dues.txt","extracted_content":"Dues are paid in spring."}]},
{"sender":"assistant","content":[{"type":"text","text":"Here is a draft."},{"type":"tool_use","name":"x"}]}]}]"#;

#[test]
fn one_note_for_each_conversation_with_its_dates() {
    let (_dir, vault) = vault();
    let listed = vault.import_preview(file("conversations.json", CHATGPT)).unwrap();
    assert_eq!((listed.kind, listed.new_count, listed.already_count), ("ChatGPT", 1, 0));
    assert_eq!(listed.titles, ["Mooring plan"]);
    assert_eq!(listed.skipped, ["1 conversations with no messages were left out."]);
    assert!(imported(&vault).is_empty(), "a list writes nothing");
    assert_eq!(vault.import_run(file("conversations.json", CHATGPT)).unwrap().added, 1);
    let note = imported(&vault).remove(0);
    assert_eq!((note.folder.as_str(), note.created.as_str()), ("Imported/ChatGPT", "2026-01-05T14:30:00Z"));
    assert!(note.body.contains("## You\n\nWhere does the Sand boat tie up?") && note.body.contains("## ChatGPT\n\nAt pier four."), "{}", note.body);
    assert!(!note.body.contains("dropped") && !note.body.contains("be brief"), "{}", note.body);

    let export = zipped(&[("conversations.json", CLAUDE), ("users.json", "[]")]);
    let report = vault.import_run(file("data-export.zip", export)).unwrap();
    assert_eq!(report.added, 1);
    let note = imported(&vault).into_iter().find(|n| n.folder == "Imported/Claude").unwrap();
    assert_eq!(note.title, "Draft the harbour note");
    assert!(note.body.contains("Dues are paid in spring.") && note.body.contains("## Claude\n\nHere is a draft."), "{}", note.body);
}

#[test]
fn the_same_file_twice_adds_nothing() {
    let (_dir, vault) = vault();
    vault.import_run(file("conversations.json", CHATGPT)).unwrap();
    let again = vault.import_run(file("conversations.json", CHATGPT)).unwrap();
    assert_eq!((again.added, again.already), (0, 1));
    let listed = vault.import_preview(file("conversations.json", CHATGPT)).unwrap();
    assert_eq!((listed.new_count, listed.already_count), (0, 1));
    assert_eq!(imported(&vault).len(), 1);
    assert_eq!(vault.import_runs().len(), 1, "an import that added nothing has nothing to undo");
}

fn notion() -> Vec<File> {
    let home = "Harbour 0123456789abcdef0123456789abcdef";
    let child = "Tide tables 11111111111111111111111111111111";
    let page = "# Harbour\n\nSee [Tide tables](Harbour%200123456789abcdef0123456789abcdef/Tide%20tables%2011111111111111111111111111111111.md) and ![chart](Harbour%200123456789abcdef0123456789abcdef/chart.png), also [the site](https://example.org).\n".to_string();
    file(
        "Export.zip",
        zipped(&[(&format!("{home}.md"), &page), (&format!("{home}/{child}.md"), "# Tide tables\n\nSprings at perigee."), (&format!("{home}/chart.png"), "png")]),
    )
}

#[test]
fn a_notion_export_keeps_its_tree_and_links() {
    let (_dir, vault) = vault();
    let report = vault.import_run(notion()).unwrap();
    assert_eq!(report.added, 2, "{report:?}");
    let notes = imported(&vault);
    let home = notes.iter().find(|n| n.title == "Harbour").unwrap();
    let child = notes.iter().find(|n| n.title == "Tide tables").unwrap();
    assert_eq!((home.folder.as_str(), child.folder.as_str()), ("Imported/Notion", "Imported/Notion/Harbour"));
    assert_eq!(home.body.trim(), "See [[Tide tables]] and (attached: chart.png), also [the site](https://example.org).");
    assert_eq!(home.attachments.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["chart.png"]);
    assert_eq!(vault.import_run(notion()).unwrap().added, 0);
}

const ENEX: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE en-export SYSTEM "http://xml.evernote.com/pub/evernote-export4.dtd">
<en-export><note><title>Sails &amp; rope</title><created>20260105T143000Z</created><tag>boat</tag>
<content><![CDATA[<?xml version="1.0"?><en-note><div>Order the <b>jib</b></div><div><en-todo checked="true"/>Call Nina</div></en-note>]]></content>
<resource><data encoding="base64">Ym93
bGluZQ==</data><mime>text/plain</mime><resource-attributes><file-name>knots.txt</file-name></resource-attributes></resource>
</note></en-export>"#;

#[test]
fn evernote_notes_come_with_their_attachments() {
    let (_dir, vault) = vault();
    let report = vault.import_run(file("Boat.enex", ENEX)).unwrap();
    assert_eq!(report.added, 1, "{report:?}");
    let note = imported(&vault).remove(0);
    assert_eq!((note.title.as_str(), note.folder.as_str()), ("Sails & rope", "Imported/Evernote/Boat"));
    assert_eq!(note.body.trim(), "Order the jib\n[x] Call Nina");
    assert_eq!((note.tags, note.created.as_str()), (vec!["boat".to_string()], "2026-01-05T14:30:00Z"));
    assert_eq!(note.attachments[0].name, "knots.txt");
    assert_eq!(vault.read_attachment(&note.id, &note.attachments[0].id, None).unwrap().1, b"bowline");
    assert_eq!(vault.search("bowline", 5).len(), 1);
}

#[test]
fn a_folder_of_markdown_comes_as_it_is() {
    let (_dir, vault) = vault();
    let files = vec![
        File { path: "Old/a.md".into(), data: b"---\ntags: x\n---\n\nSee [b](sub/b.md) and [[Kept]].".to_vec() },
        File { path: "Old/sub/b.md".into(), data: b"Second".to_vec() },
    ];
    assert_eq!(vault.import_run(files).unwrap().added, 2);
    let notes = imported(&vault);
    let first = notes.iter().find(|n| n.title == "a").unwrap();
    assert_eq!((first.folder.as_str(), first.body.trim()), ("Imported/Markdown", "See [[b]] and [[Kept]]."));
    assert_eq!(notes.iter().find(|n| n.title == "b").unwrap().folder, "Imported/Markdown/sub");
}

#[test]
fn a_zip_with_odd_paths_or_too_large_is_refused() {
    let (_dir, vault) = vault();
    for path in ["../out.md", "/etc/out.md", "a/../../out.md", "C:/out.md", "a\\..\\out.md"] {
        let zip = zipped(&[("fine.md", "x"), (path, "y")]);
        let refused = vault.import_run(file("odd.zip", zip)).unwrap_err().to_string();
        assert!(refused.contains("leads outside it"), "{path}: {refused}");
    }
    let many: Vec<String> = (0..10_001).map(|n| format!("{n}.md")).collect();
    let many: Vec<(&str, &str)> = many.iter().map(|n| (n.as_str(), "x")).collect();
    let refused = vault.import_preview(file("many.zip", zipped(&many))).unwrap_err().to_string();
    assert!(refused.contains("10,000"), "{refused}");
    let large = vec![0; workspace_core::imports::MOST_BYTES + 1];
    let refused = vault.import_preview(file("large.zip", large)).unwrap_err().to_string();
    assert!(refused.contains("100 MB"), "{refused}");
    assert!(imported(&vault).is_empty());
}

#[test]
fn one_undo_leaves_nothing_behind_and_keeps_what_the_person_changed() {
    let (_dir, vault) = vault();
    let before = everything(vault.root());
    let report = vault.import_run(notion()).unwrap();
    assert_ne!(everything(vault.root()), before);
    let undone = vault.import_undo(&report.id).unwrap();
    assert_eq!((undone.removed, undone.kept), (2, 0));
    assert_eq!(everything(vault.root()), before);
    assert!(vault.list_trash().is_empty() && vault.search("perigee", 5).is_empty());
    assert!(vault.import_undo(&report.id).is_err());

    let report = vault.import_run(notion()).unwrap();
    let child = imported(&vault).into_iter().find(|n| n.title == "Tide tables").unwrap();
    let edit = workspace_core::NoteEdit { id: Some(child.id.clone()), body: Some("Mine now".into()), ..Default::default() };
    vault.save_note(edit).unwrap();
    let undone = vault.import_undo(&report.id).unwrap();
    assert_eq!((undone.removed, undone.kept), (1, 1));
    assert_eq!(imported(&vault).into_iter().map(|n| n.title).collect::<Vec<_>>(), ["Tide tables"]);
}

#[test]
fn a_locked_note_is_not_brought_in_again_in_readable_form() {
    let (_dir, vault) = vault();
    vault.import_run(file("conversations.json", CHATGPT)).unwrap();
    let note = imported(&vault).into_iter().find(|n| n.title == "Mooring plan").unwrap();
    vault.lock_note(&note.id, "a long passphrase for tests").unwrap();
    let listed = vault.import_preview(file("conversations.json", CHATGPT)).unwrap();
    assert!(!listed.titles.contains(&"Mooring plan".to_string()), "{:?}", listed.titles);
    let again = vault.import_run(file("conversations.json", CHATGPT)).unwrap();
    assert_eq!(again.added, 0);
    assert!(vault.load_notes().iter().all(|n| n.title != "Mooring plan" && !n.body.contains("pier four")));
}

#[test]
fn a_picked_folder_leaves_hidden_folders_out_and_keeps_the_headers() {
    let (_dir, vault) = vault();
    let kept = "---\ntags: [harbour, \"#tide\"]\naliases:\n  - Low water\ncreated: 2024-03-05T09:00:00Z\nupdated: 2024-04-06T10:00:00Z\n---\nSprings at noon.\n";
    let files = vec![
        File { path: "Loft/Tides.md".into(), data: kept.into() },
        File { path: "Loft/.trash/Old.md".into(), data: "Thrown away.".into() },
    ];
    let done = vault.import_run(files).unwrap();
    assert_eq!(done.added, 1);
    assert!(done.skipped.iter().any(|line| line.contains("hidden")), "{:?}", done.skipped);
    let note = imported(&vault).remove(0);
    assert_eq!(note.title, "Tides");
    assert_eq!(note.tags, ["harbour", "tide"]);
    assert_eq!(note.aliases, ["Low water"]);
    assert_eq!((note.created.as_str(), note.updated.as_str()), ("2024-03-05T09:00:00Z", "2024-04-06T10:00:00Z"));
}

const CHAT: &str = "\u{200e}[30/12/2026, 10:20:33] A: First line\r\ncontinuation\r\n[30/12/2026, 10:21:00] B: password: hidden123";
const FEEDS: &str = r#"<opml version="2.0"><body><outline text="Science">
    <outline text="Rain &amp; wind" xmlUrl="https://example.org/show?a=1&amp;token=hidden123"/>
    <outline title="Renamed" xmlUrl="https://example.org/show?a=1&amp;token=hidden123"/>
    <outline text="Rain &amp; wind" xmlUrl="https://example.org/another"/>
    <outline text="Bad" xmlUrl="file:///tmp/secret"/>
</outline></body></opml>"#;

#[test]
fn chat_and_subscriptions_share_one_undo_and_leave_matching_titles_alone() {
    let (_dir, vault) = vault();
    let seed = vault.save_note(workspace_core::NoteEdit {
        title: Some("Rain & wind".into()),
        folder: Some("Imported/Podcasts".into()),
        body: Some("Before".into()),
        ..Default::default()
    }).unwrap();
    let picked = || [file("_chat.txt", CHAT), file("feeds.opml", FEEDS)].into_iter().flatten().collect();
    let preview = vault.import_preview(picked()).unwrap();
    assert_eq!((preview.new_count, preview.already_count), (3, 1));
    assert_eq!(preview.titles.iter().filter(|t| *t == "Rain & wind").count(), 2);
    assert_eq!(preview.skipped.len(), 1);
    assert_eq!(imported(&vault).len(), 1);
    let run = vault.import_run(picked()).unwrap();
    assert_eq!((run.added, run.already), (3, 1));
    assert_eq!(imported(&vault).len(), 4);
    assert!(imported(&vault).iter().all(|n| !n.raw_markdown.contains("hidden123")));
    assert!(imported(&vault).iter().any(|n| n.body.contains("First line\ncontinuation")));
    assert_eq!(vault.import_preview(file("list.xml", FEEDS)).unwrap().already_count, 3);
    assert_eq!(vault.import_run(file("renamed.txt", CHAT)).unwrap().added, 0);
    assert_eq!(vault.import_undo(&run.id).unwrap().removed, 3);
    assert_eq!(imported(&vault).len(), 1);
    assert_eq!(vault.note(&seed.id).unwrap().body.trim(), "Before");
}

#[test]
fn whatsapp_media_is_listed_only_in_its_own_chat_and_never_attached() {
    let (_dir, vault) = vault();
    let android = "12/30/26, 1:23\u{202f}PM - A: <Media omitted>";
    let picked = || vec![
        File { path: "a.zip".into(), data: zipped(&[("_chat.txt", CHAT), ("photo.jpg", "private pixels"), ("README.txt", "Not a chat")]) },
        File { path: "b.zip".into(), data: zipped(&[("Chat.txt", android), ("audio.opus", "private audio")]) },
    ];
    let preview = vault.import_preview(picked()).unwrap();
    assert_eq!(preview.media, ["photo.jpg", "audio.opus"]);
    let run = vault.import_run(picked()).unwrap();
    assert_eq!(run.added, 2);
    for note in imported(&vault) {
        assert!(note.attachments.is_empty() && !note.body.contains("private"));
        assert_eq!(note.body.contains("photo.jpg"), note.body.contains("continuation"));
        assert_eq!(note.body.contains("audio.opus"), note.body.contains("Media omitted"));
    }
    assert_eq!(vault.import_preview(file("chat.txt", android)).unwrap().already_count, 1);
}

#[test]
fn social_posts_use_stable_ids_and_ignore_non_posts_and_media() {
    let (_dir, vault) = vault();
    let tweets = r#"[{"tweet":{"id_str":"1","full_text":"Post password: hidden123"}}]"#;
    let archive = zipped(&[
        ("data/tweets.js", &format!("window.YTD.tweets.part0 = {tweets};")),
        ("outbox.json", r#"{"orderedItems":[{"type":"Create","object":{"type":"Note","id":"1","content":"<p>Wind</p>"}}]}"#),
        ("your_posts_1.json", r#"[{"timestamp":42,"data":[{"post":"Cloud"}]}]"#),
        ("posts_1.json", r#"[{"creation_timestamp":43,"title":"Sun","media":[{"uri":"private.jpg"}]}]"#),
        ("messages.json", r#"[{"text":"private"}]"#),
        ("private.jpg", "private"),
    ]);
    let preview = vault.import_preview(file("posts.zip", archive.clone())).unwrap();
    assert_eq!(preview.new_count, 4);
    assert!(preview.titles.iter().all(|t| !t.contains("hidden123")));
    let run = vault.import_run(file("posts.zip", archive)).unwrap();
    assert_eq!(run.added, 4);
    assert!(imported(&vault).iter().all(|n| n.attachments.is_empty() && !n.body.contains("private") && !n.body.contains("hidden123")));
    assert_eq!(vault.import_run(file("tweets.json", tweets.replace("Post", "Edited"))).unwrap().already, 1);
    let note = imported(&vault).into_iter().find(|n| n.title == "Wind").unwrap();
    vault.lock_note(&note.id, "a long passphrase for tests").unwrap();
    let undone = vault.import_undo(&run.id).unwrap();
    assert_eq!((undone.removed, undone.kept), (3, 1));
}

#[test]
fn unrelated_text_and_unsafe_or_incomplete_opml_do_not_import() {
    let (_dir, vault) = vault();
    for input in [
        file("notes.txt", "Just some text"),
        file("bad.opml", format!("<!DOCTYPE opml>{FEEDS}")),
        file("partial.opml", FEEDS.replace("</opml>", "")),
        file("profile.json", r#"{"name":"Private"}"#),
    ] {
        assert!(vault.import_run(input).is_err());
    }
    assert!(imported(&vault).is_empty());
}
