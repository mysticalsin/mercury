//! The Markdown that pages and agents write, read as blocks for the file writers.

use std::sync::LazyLock;

use regex::Regex;

/// Words with one way of being drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}

/// One cell or line of text.
pub(super) type Runs = Vec<Run>;

#[derive(Debug, PartialEq)]
pub(super) enum Block {
    Heading(usize, Runs),
    /// Lines that stay apart.
    Text(Vec<Runs>),
    Item { level: usize, number: Option<u32>, runs: Runs },
    Quote(Runs),
    Code(Vec<String>),
    /// What the speaker of a slide says.
    Notes(String),
    /// Rows of cells as written, so that a formula stays whole.
    Table(Vec<Vec<String>>),
    Picture { words: String, address: String },
    Rule,
}

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("pattern")
}

static HEADING: LazyLock<Regex> = LazyLock::new(|| pattern(r"^ {0,3}(#{1,6})(?:[ \t]+(.*))?$"));
static ITEM: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^([ \t]*)([-*+•]|(\d{1,9})[.)])[ \t]+(\[[ xX]\][ \t]+)?(.*)$"));
static RULE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^ {0,3}(?:(?:-[ \t]*){3,}|(?:\*[ \t]*){3,}|(?:_[ \t]*){3,})$"));
static DASHES: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[ \t]*\|?[ \t]*:?-+:?[ \t]*(\|[ \t]*:?-+:?[ \t]*)*\|?[ \t]*$"));
static PICTURE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^!\[([^\]]*)\]\(([^)\s]*)\)[ \t]*$"));
static INLINE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\\([\\`*_\[\]()#+\-.!~>|])|`([^`]+)`|!?\[([^\]\n]*)\]\(((?:[^()\s]|\([^()\s]*\))+)\)|\*\*(\S(?:.*?\S)??)\*\*|\b__(\S(?:.*?\S)??)__\b|~~(\S(?:.*?\S)??)~~|\*([^\s*](?:[^*]*?[^\s*])??)\*|\b_([^\s_](?:.*?[^\s_])??)_\b",
    )
});

fn inline(text: &str, bold: bool, italic: bool, out: &mut Runs) {
    let mut at = 0;
    let push = |out: &mut Runs, text: &str, code: bool| {
        if !text.is_empty() {
            out.push(Run { text: text.into(), bold, italic, code });
        }
    };
    for found in INLINE.captures_iter(text) {
        let whole = found.get(0).expect("match");
        push(out, &text[at..whole.start()], false);
        at = whole.end();
        let part = |n| found.get(n).map(|group| group.as_str());
        if let Some(escaped) = part(1) {
            push(out, escaped, false);
        } else if let Some(code) = part(2) {
            push(out, code, true);
        } else if let (Some(label), Some(address)) = (part(3), part(4)) {
            // A link becomes words. Nothing in a file made here opens or runs anything.
            let web = address.starts_with("http://") || address.starts_with("https://") || address.starts_with("mailto:");
            inline(label, bold, italic, out);
            if web && label != address {
                push(out, &format!(" ({address})"), false);
            }
        } else if let Some(strong) = part(5).or(part(6)) {
            inline(strong, true, italic, out);
        } else if let Some(struck) = part(7) {
            inline(struck, bold, italic, out);
        } else if let Some(slanted) = part(8).or(part(9)) {
            inline(slanted, bold, true, out);
        }
    }
    push(out, &text[at..], false);
}

pub(super) fn runs(text: &str) -> Runs {
    let mut out = vec![];
    inline(text, false, false, &mut out);
    out
}

/// The words of a cell or line without their marks.
pub(super) fn words(text: &str) -> String {
    runs(text).into_iter().map(|run| run.text).collect()
}

fn row(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').filter(|rest| !rest.ends_with('\\')).unwrap_or(line);
    let (mut cells, mut cell) = (vec![], String::new());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => cell.push(chars.next().unwrap_or('|')),
            '|' => cells.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    cells.push(cell);
    cells.iter().map(|cell| cell.trim().to_string()).collect()
}

pub(super) fn blocks(text: &str) -> Vec<Block> {
    let lines: Vec<&str> = text.strip_prefix('\u{feff}').unwrap_or(text).lines().collect();
    let table = |at: usize| lines[at].contains('|') && lines.get(at + 1).is_some_and(|next| next.contains('|') && DASHES.is_match(next));
    let fence = |line: &str| {
        let line = line.trim_start();
        ['`', '~'].into_iter().find_map(|mark| {
            let count = line.chars().take_while(|c| *c == mark).count();
            (count >= 3).then(|| (mark.to_string().repeat(count), line[count..].trim().to_string()))
        })
    };
    let starts = |at: usize| {
        let line = lines[at];
        line.trim().is_empty()
            || fence(line).is_some()
            || HEADING.is_match(line)
            || RULE.is_match(line)
            || ITEM.is_match(line)
            || line.trim_start().starts_with('>')
            || PICTURE.is_match(line.trim())
            || table(at)
    };
    let (mut out, mut at) = (vec![], 0);
    while at < lines.len() {
        let line = lines[at];
        at += 1;
        if line.trim().is_empty() {
            continue;
        }
        if let Some((mark, kind)) = fence(line) {
            let mut body = vec![];
            while at < lines.len() && !lines[at].trim().starts_with(&mark) {
                body.push(lines[at].to_string());
                at += 1;
            }
            at += 1;
            out.push(if kind == "notes" { Block::Notes(body.join("\n")) } else { Block::Code(body) });
        } else if let Some(found) = HEADING.captures(line) {
            let title = found.get(2).map_or("", |title| title.as_str());
            out.push(Block::Heading(found[1].len(), runs(title.trim())));
        } else if table(at - 1) {
            let mut rows = vec![row(line)];
            at += 1;
            while at < lines.len() && lines[at].contains('|') {
                rows.push(row(lines[at]));
                at += 1;
            }
            out.push(Block::Table(rows));
        } else if RULE.is_match(line) {
            out.push(Block::Rule);
        } else if let Some(found) = ITEM.captures(line) {
            let level = (found[1].replace('\t', "  ").len() / 2).min(6);
            let done = found.get(4).map_or("", |mark| if mark.as_str().contains(['x', 'X']) { "\u{2611} " } else { "\u{2610} " });
            let mut body = format!("{done}{}", &found[5]);
            while at < lines.len() && lines[at].starts_with([' ', '\t']) && !starts(at) {
                body = body + " " + lines[at].trim();
                at += 1;
            }
            let number = found.get(3).and_then(|n| n.as_str().parse().ok());
            out.push(Block::Item { level, number, runs: runs(&body) });
        } else if line.trim_start().starts_with('>') {
            let strip = |line: &str| line.trim_start().trim_start_matches('>').trim().to_string();
            let mut body = strip(line);
            while at < lines.len() && lines[at].trim_start().starts_with('>') {
                body = body + " " + &strip(lines[at]);
                at += 1;
            }
            out.push(Block::Quote(runs(body.trim())));
        } else if let Some(found) = PICTURE.captures(line.trim()) {
            out.push(Block::Picture { words: found[1].to_string(), address: found[2].to_string() });
        } else {
            let mut body = vec![runs(line.trim())];
            while at < lines.len() && !starts(at) {
                body.push(runs(lines[at].trim()));
                at += 1;
            }
            out.push(Block::Text(body));
        }
    }
    out
}

/// The blocks as lines without marks, for a PDF.
pub(super) fn plain(blocks: &[Block]) -> String {
    let joined = |runs: &Runs| runs.iter().map(|run| run.text.as_str()).collect::<String>();
    let mut out: Vec<String> = vec![];
    let mut listed = false;
    for block in blocks {
        let item = matches!(block, Block::Item { .. });
        if !(out.is_empty() || item && listed) {
            out.push(String::new());
        }
        listed = item;
        match block {
            Block::Heading(_, runs) | Block::Quote(runs) => out.push(joined(runs)),
            Block::Text(lines) => out.extend(lines.iter().map(joined)),
            Block::Item { level, number, runs } => {
                let mark = number.map_or("•".to_string(), |n| format!("{n}."));
                // The fonts of a PDF have no tick boxes.
                let words = joined(runs).replacen('\u{2611}', "[x]", 1).replacen('\u{2610}', "[ ]", 1);
                out.push(format!("{}{mark} {words}", "    ".repeat(*level)));
            }
            Block::Code(lines) => out.extend(lines.iter().cloned()),
            Block::Notes(text) => out.extend(text.lines().map(str::to_string)),
            Block::Table(rows) => {
                out.extend(rows.iter().map(|row| row.iter().map(|cell| words(cell)).collect::<Vec<_>>().join(" | ")));
            }
            Block::Picture { words, .. } => out.push(format!("Picture: {words}")),
            Block::Rule => {}
        }
    }
    out.join("\n")
}
