//! A page as one closed HTML document: words only. No script, no form, no link and nothing that is
//! fetched, so that reading it reaches nothing.

use std::fmt::Write as _;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ring::digest::{SHA256, digest};

use super::markdown::{Block, Runs, blocks};
use super::xml;

/// The only style of the document. The server names its hash, and nothing else may style or run.
const STYLE: &str = "body{margin:0 auto;max-width:44rem;padding:2rem 1.25rem;font:1rem/1.6 -apple-system,\
    system-ui,sans-serif;color:#1d1d1f;background:#fff}pre{overflow:auto;background:#f4f4f5;padding:.75rem}\
    table{border-collapse:collapse}td,th{border:1px solid #d4d4d8;padding:.3rem .6rem;text-align:left}\
    blockquote{margin:0;padding-left:1rem;border-left:3px solid #d4d4d8}\
    @media (prefers-color-scheme:dark){body{color:#ededef;background:#141416}pre{background:#202024}}";

fn inline(runs: &Runs) -> String {
    let mut out = String::new();
    for run in runs {
        let mut words = xml(&run.text);
        for (on, tag) in [(run.code, "code"), (run.bold, "strong"), (run.italic, "em")] {
            if on {
                words = format!("<{tag}>{words}</{tag}>");
            }
        }
        out += &words;
    }
    out
}

/// The style as a content policy names it.
pub fn style_source() -> String {
    let hash = digest(&SHA256, STYLE.as_bytes());
    format!("'sha256-{}'", STANDARD.encode(hash.as_ref()))
}

pub fn web_page(title: &str, text: &str) -> String {
    // The first line of a presentation only says how Mercury shows it.
    let text = ["#!slides", "#!play"].iter().find_map(|mark| text.strip_prefix(mark)).unwrap_or(text);
    let mut body = String::new();
    let mut list: Option<bool> = None;
    let end = |body: &mut String, list: &mut Option<bool>| {
        if let Some(numbered) = list.take() {
            *body += if numbered { "</ol>" } else { "</ul>" };
        }
    };
    for block in blocks(text) {
        if let Block::Item { number, runs, .. } = &block {
            let numbered = number.is_some();
            if list != Some(numbered) {
                end(&mut body, &mut list);
                body += if numbered { "<ol>" } else { "<ul>" };
                list = Some(numbered);
            }
            match number {
                Some(number) => {
                    let _ = write!(body, "<li value=\"{number}\">{}</li>", inline(runs));
                }
                None => {
                    let _ = write!(body, "<li>{}</li>", inline(runs));
                }
            }
            continue;
        }
        end(&mut body, &mut list);
        match &block {
            Block::Heading(level, runs) => {
                let level = (level + 1).min(6);
                let _ = write!(body, "<h{level}>{}</h{level}>", inline(runs));
            }
            Block::Text(lines) => {
                let lines: Vec<_> = lines.iter().map(inline).collect();
                let _ = write!(body, "<p>{}</p>", lines.join("<br>"));
            }
            Block::Quote(runs) => {
                let _ = write!(body, "<blockquote><p>{}</p></blockquote>", inline(runs));
            }
            Block::Code(lines) if !lines.is_empty() => {
                let _ = write!(body, "<pre>{}</pre>", xml_lines(lines));
            }
            Block::Table(rows) => {
                body += "<table>";
                for row in rows {
                    body += "<tr>";
                    for cell in row {
                        let _ = write!(body, "<td>{}</td>", inline(&super::markdown::runs(cell)));
                    }
                    body += "</tr>";
                }
                body += "</table>";
            }
            Block::Picture { words, .. } => {
                let _ = write!(body, "<p><em>Picture not shown: {}</em></p>", xml(words));
            }
            Block::Rule => body += "<hr>",
            // What the speaker of a slide says is not for its readers, and the rest is empty.
            Block::Notes(_) | Block::Code(_) | Block::Item { .. } => {}
        }
    }
    end(&mut body, &mut list);
    let title = xml(title);
    format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <meta name=\"robots\" content=\"noindex, nofollow\"><title>{title}</title><style>{STYLE}</style></head>\
         <body><h1>{title}</h1>{body}</body></html>\n"
    )
}

fn xml_lines(lines: &[String]) -> String {
    lines.iter().map(|line| xml(line)).collect::<Vec<_>>().join("\n")
}
