//! Narrow local page revisions. Unrecognized prose cannot approve a change.

use std::sync::LazyLock;

use regex::{Regex, RegexBuilder};

use crate::{Result, valid};

pub const TOOLS: [&str; 6] = ["append", "replace", "revise", "shorten", "move-first", "rewrite"];
pub const HELP: &str = "/replace exact text | new text\n/append new paragraph\n/revise full page\n\
/move-first heading\n/shorten\n/rewrite instructions (connected local model)\n\
Every page change waits for review.";

fn pattern(text: &str) -> Regex {
    RegexBuilder::new(text).case_insensitive(true).build().expect("pattern")
}

/// The supported natural forms each describe one deterministic operation.
pub fn literal(text: &str) -> Option<(&'static str, String)> {
    static REPLACE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r#"^(?:please )?replace ["“]([^"“”\n]+)["”] with ["“]([^"“”\n]+)["”][.!]?$"#)
    });
    static SHORTER: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"^(?:make (?:it|this) )?shorter(?:,? (?:and )?put ([\w -]{1,80}) first)?[.!]?$")
    });
    static FIRST: LazyLock<Regex> = LazyLock::new(|| pattern(r"^put ([\w -]{1,80}) first[.!]?$"));
    if let Some(found) = REPLACE.captures(text)
        && !found[1].contains('|')
    {
        return Some(("replace", format!("{} | {}", &found[1], &found[2])));
    }
    if let Some(found) = SHORTER.captures(text) {
        return Some(("shorten", found.get(1).map_or("", |heading| heading.as_str()).trim().into()));
    }
    FIRST.captures(text).map(|found| ("move-first", found[1].trim().into()))
}

/// Move one Markdown section, keeping nested headings with their parent.
fn move_first(text: &str, term: &str) -> Result<String> {
    let exact = !term.is_empty() && term.chars().count() <= 160 && !term.contains('\n');
    valid(exact, "Give the exact heading, for example /move-first Revenue")?;
    static HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(#{1,4})\s+(.+)").expect("heading"));
    let lines: Vec<&str> = text.lines().collect();
    let (mut sections, mut fenced) = (vec![], false);
    for (i, line) in lines.iter().enumerate() {
        if line.starts_with("```") {
            fenced = !fenced;
        }
        if !fenced && let Some(found) = HEADING.captures(line) {
            sections.push((found[1].len(), i, found[2].trim().to_lowercase()));
        }
    }
    let blocks = text.starts_with("#!play") || text.starts_with("#!slides");
    valid(!fenced && !blocks, "Use Edit for slides or open blocks.")?;
    let term = term.to_lowercase();
    let matches: Vec<usize> = (0..sections.len()).filter(|&pos| sections[pos].2 == term).collect();
    valid(matches.len() == 1, "Choose one exact, unique Markdown heading.")?;
    let pos = matches[0];
    let (level, start) = (sections[pos].0, sections[pos].1);
    let mut earlier = start;
    for &(depth, i, _) in sections[..pos].iter().rev() {
        if depth < level {
            break;
        }
        if depth == level {
            earlier = i;
        }
    }
    if earlier == start {
        return Ok(text.into());
    }
    let end = sections[pos + 1..].iter().find(|s| s.0 <= level).map_or(lines.len(), |s| s.1);
    let before = lines[..earlier].join("\n");
    let moved = lines[start..end].join("\n");
    let rest = [&lines[earlier..start], &lines[end..]].concat().join("\n");
    let parts = [before.trim_end(), moved.trim_end(), rest.trim()];
    Ok(parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n"))
}

/// The first sentence: up to punctuation that is followed by space and a capital or a digit.
fn lead(paragraph: &str) -> &str {
    static BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[.?!]\s+[A-Z0-9]").expect("break"));
    BREAK.find(paragraph).map_or(paragraph, |found| &paragraph[..=found.start()])
}

/// Keep one lead sentence per paragraph. Leave lists and fenced data intact.
fn shorten(text: &str) -> Result<String> {
    let blocks = text.starts_with("#!play") || text.starts_with("#!slides");
    valid(!blocks, "Use Edit to shorten a presentation.")?;
    static MARKUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:[#*+\->]|\d+[.)]\s)").expect("markup"));
    let (mut shortened, mut part, mut fenced) = (Vec::<String>::new(), Vec::<&str>::new(), false);
    let flush = |part: &mut Vec<&str>, shortened: &mut Vec<String>| {
        if !part.is_empty() {
            let paragraph = part.join(" ");
            let first = lead(&paragraph);
            if first == paragraph {
                shortened.extend(part.iter().map(|line| line.to_string()));
            } else {
                shortened.push(first.into());
            }
            part.clear();
        }
    };
    for line in text.lines() {
        let fence = line.starts_with("```");
        if fenced || fence || line.trim().is_empty() || MARKUP.is_match(line) {
            flush(&mut part, &mut shortened);
            shortened.push(line.into());
        } else {
            part.push(line);
        }
        if fence {
            fenced = !fenced;
        }
    }
    flush(&mut part, &mut shortened);
    Ok(shortened.join("\n"))
}

pub fn revise(text: &str, tool: &str, arg: &str) -> Result<String> {
    match tool {
        "replace" => {
            let (old, new) = arg.split_once('|').unwrap_or((arg, ""));
            let (old, new) = (old.trim(), new.trim());
            valid(!old.is_empty() && !new.is_empty(), "Use /replace exact text | new text")?;
            valid(text.matches(old).count() == 1, "Choose text that appears exactly once in the page.")?;
            Ok(text.replacen(old, new, 1))
        }
        "append" => {
            valid(!arg.is_empty(), "Give a paragraph to append.")?;
            Ok(format!("{}\n\n{arg}", text.trim_end()).trim().into())
        }
        "revise" => {
            valid(!arg.is_empty(), "Give the full replacement text.")?;
            Ok(arg.into())
        }
        "move-first" => move_first(text, arg),
        _ => {
            valid(tool == "shorten", "Choose an edit.")?;
            if arg.is_empty() { shorten(text) } else { shorten(&move_first(text, arg)?) }
        }
    }
}
