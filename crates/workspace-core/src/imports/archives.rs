//! Offline exports. No feed retrieval, attachment writes or execution of archive scripts.
use std::sync::LazyLock;

use quick_xml::{Reader, XmlVersion, events::Event};
use regex::Regex;
use serde_json::Value;
use url::Url;

use super::{File, Found, Item, MOST_ENTRIES, Result, SHOWN, ending, folder, hash, invalid, title};
use crate::format::FormatError;

fn clean(text: &str) -> String {
    // Private feeds and links in posts can carry credentials without a known token prefix.
    static CREDENTIAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(https?://)[^/\s@]+@|((?:[?&](?:[^&\s=]*(?:token|key|secret|signature|password|auth)|sig)=|\bbearer\s+))[^&\s]+").unwrap()
    });
    let safe = CREDENTIAL.replace_all(text, "${1}${2}[redacted]");
    crate::defense::scrub_secrets(&safe).redacted_text
}

fn add(found: &mut Found, kind: &'static str, group: &str, identity: &str, name: &str, text: &str) -> Result<()> {
    if found.items.len() >= MOST_ENTRIES {
        return invalid("Bring in at most 10,000 notes at a time.");
    }
    found.kind = match found.kind {
        "" => kind,
        previous if previous == kind => kind,
        _ => "Mixed archives",
    };
    found.items.push(Item {
        key: format!("{group}:{}", hash(identity)),
        title: title(&clean(name), group),
        folder: folder(&[group]),
        category: if kind == "WhatsApp" { "conversation" } else { "note" },
        body: clean(text),
        ..Item::default()
    });
    Ok(())
}

fn is_chat(text: &str) -> bool {
    // Keep local dates verbatim. Both day/month and month/day are common.
    static HEADER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?im)^[\x{200e}\x{200f} ]*\[?\d{1,4}[/.-]\d{1,2}[/.-]\d{1,4},?\s+\d{1,2}:\d{2}(:\d{2})?(\s*[ap]\.?\s?m\.?)?(\]\s+|\s+-\s+)[^\r\n]{1,160}:\s").unwrap()
    });
    HEADER.is_match(text.trim())
}

fn whatsapp(found: &mut Found, path: &str, text: &str, files: &[File]) -> Result<()> {
    let text = text.replace("\r\n", "\n");
    let chat = text.trim();
    let filename = path.rsplit('/').next().unwrap_or(path);
    let name = filename.rsplit_once('.').map_or(filename, |(stem, _)| stem);
    let name = match name {
        "_chat" | "chat" => "WhatsApp chat".to_string(),
        _ => format!("WhatsApp · {name}"),
    };
    let mut body = chat.to_string();
    let mut listed = false;
    for file in files {
        let media = file.path.rsplit('/').next().unwrap_or_default();
        if !matches!(
            ending(media).as_str(),
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "heic" | "mp4" | "mov" | "3gp" | "opus" | "ogg" | "m4a"
                | "mp3" | "aac" | "wav" | "pdf" | "vcf" | "doc" | "docx" | "xlsx" | "pptx"
        ) {
            continue;
        }
        if !listed {
            body.push_str("\n\n## Media (names only)\n");
            listed = true;
        }
        let safe = clean(media);
        body.push_str(&format!("\n- {safe}"));
        if found.media.len() < SHOWN {
            found.media.push(safe);
        }
    }
    add(found, "WhatsApp", "WhatsApp", chat, &name, &body)
}

fn bad_xml<E>(_: E) -> FormatError {
    FormatError::Validation("Could not read this OPML subscription list.".into())
}

fn opml(found: &mut Found, text: &str) -> Result<()> {
    let mut reader = Reader::from_str(text);
    let mut depth = 0_usize;
    let mut root = false;
    let mut in_body = false;
    let mut skipped = 0;
    loop {
        let event = reader.read_event().map_err(bad_xml)?;
        let open = matches!(&event, Event::Start(_));
        match event {
            Event::DocType(_) => return Err(bad_xml(())),
            Event::Start(tag) | Event::Empty(tag) => {
                let local = tag.local_name();
                let name = local.as_ref();
                if depth == 0 {
                    if root || name != "opml" {
                        return Err(bad_xml(()));
                    }
                    root = true;
                } else if depth == 1 {
                    in_body = name == "body" && open;
                } else if in_body && name == "outline" {
                    let (mut label, mut fallback, mut feed) = (String::new(), String::new(), String::new());
                    for attr in tag.attributes() {
                        let attr = attr.map_err(bad_xml)?;
                        let value = attr.normalized_value(XmlVersion::Implicit1_0).map_err(bad_xml)?;
                        match attr.key.as_ref() {
                            "title" => label = value.into_owned(),
                            "text" => fallback = value.into_owned(),
                            "xmlUrl" | "xmlurl" | "xmlURL" => feed = value.into_owned(),
                            _ => {}
                        }
                    }
                    if !feed.is_empty() {
                        if let Ok(mut url) = Url::parse(feed.trim())
                            && matches!(url.scheme(), "http" | "https")
                            && url.has_host()
                        {
                            url.set_fragment(None);
                            let name = if label.trim().is_empty() { fallback } else { label };
                            let name = if name.trim().is_empty() { url.host_str().unwrap_or_default() } else { &name };
                            add(found, "Podcast OPML", "Podcasts", url.as_str(), name, &format!("{name}\n\nFeed: {url}"))?;
                        } else {
                            skipped += 1;
                        }
                    }
                }
                depth += usize::from(open);
                if depth > 128 {
                    return Err(bad_xml(()));
                }
            }
            Event::End(_) => depth = depth.checked_sub(1).ok_or_else(|| bad_xml(()))?,
            Event::Eof if root && depth == 0 => break,
            Event::Eof => return Err(bad_xml(())),
            _ => {}
        }
    }
    if skipped > 0 {
        found.skipped.push(format!("{skipped} invalid feed addresses were left out."));
    }
    Ok(())
}

// Only post fields are eligible. Ignore account data, direct messages and media metadata.
fn social(found: &mut Found, file: &File, text: &str) -> Result<()> {
    let name = file.path.rsplit('/').next().unwrap_or_default();
    let json = if ending(name) == "js" {
        let Some((prefix, payload)) = text.split_once('=') else { return Ok(()) };
        if !prefix.trim().starts_with("window.YTD.tweets.part") && !prefix.trim().starts_with("window.YTD.tweet.part") {
            return Ok(());
        }
        payload.trim().trim_end_matches(';')
    } else {
        text
    };
    let Ok(data) = serde_json::from_str::<Value>(json) else { return Ok(()) };
    let Some(rows) = data.as_array()
        .or_else(|| data["orderedItems"].as_array())
        .or_else(|| data["posts"].as_array())
        .or_else(|| data["ig_posts"].as_array())
    else {
        return Ok(());
    };
    for row in rows {
        let (group, post, body) = if row["tweet"].is_object() || row["full_text"].is_string()
            || (row["id_str"].is_string() && row["created_at"].is_string() && row["text"].is_string()) {
            let tweet = row.get("tweet").unwrap_or(row);
            ("X", tweet, tweet["full_text"].as_str().or_else(|| tweet["text"].as_str()).unwrap_or_default().to_string())
        } else if row["type"] == "Create" && row["object"]["type"] == "Note" {
            let note = &row["object"];
            ("Mastodon", note, crate::connectors::documents::html_text(note["content"].as_str().unwrap_or_default()))
        } else if row["timestamp"].is_number() && row["data"].is_array() {
            let posts = row["data"].as_array().into_iter().flatten().filter_map(|v| v["post"].as_str()).collect::<Vec<_>>();
            ("Facebook", row, posts.join("\n"))
        } else if row["creation_timestamp"].is_number() && (row["media"].is_array() || row["uri"].is_string() || name.starts_with("posts_")) {
            ("Instagram", row, row["title"].as_str().unwrap_or_default().to_string())
        } else {
            continue;
        };
        let body = body.trim();
        if body.is_empty() {
            continue;
        }
        let id = post.get("id_str").or_else(|| post.get("id"));
        let identity = match id {
            Some(Value::String(s)) if !s.is_empty() => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => format!("{}:{}:{body}", post["timestamp"], post["creation_timestamp"]),
        };
        add(found, "Social archives", group, &identity, body, body)?;
    }
    Ok(())
}

fn read_group(found: &mut Found, files: &[File]) -> Result<()> {
    let mut chats = Vec::new();
    for file in files {
        let ext = ending(&file.path);
        if !matches!(ext.as_str(), "txt" | "opml" | "xml" | "json" | "js") {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&file.data) else { continue };
        let text = text.trim_start_matches('\u{feff}');
        match ext.as_str() {
            "txt" if is_chat(text) => chats.push((&file.path, text)),
            "opml" => opml(found, text)?,
            "xml" if text.contains("<opml") => opml(found, text)?,
            "json" | "js" => social(found, file, text)?,
            _ => {}
        }
    }
    // An unrelated README.txt must not hide the chat’s media. When multiple chats share
    // one archive, retain their own inline references without guessing who sent each file.
    let media = if chats.len() == 1 { files } else { &[] };
    for (path, text) in chats {
        whatsapp(found, path, text, media)?;
    }
    Ok(())
}

pub(super) fn read(groups: &[Vec<File>]) -> Result<Option<Found>> {
    let mut found = Found::default();
    for files in groups {
        read_group(&mut found, files)?;
    }
    Ok((!found.items.is_empty()).then_some(found))
}
