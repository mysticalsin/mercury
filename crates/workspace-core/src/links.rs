//! Wikilinks, tags, and prose-only unlinked mentions scanner in pure Rust.
//! Skips YAML frontmatter, fenced code blocks, inline code, `[[links]]`, `![[embeds]]`,
//! escaped `\[[...]]`, `{src:...}` citations, `[label](url)`, URLs, `#tags`, and HTML tags.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UnlinkedMention {
    pub target_index: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub matched_text: String,
    pub excerpt: String,
}

#[inline]
fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

#[inline]
fn is_ascii_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

/// Extracts unique `[[Target]]` / `[[Target|Alias]]` link destinations from Markdown prose.
pub fn extract_wikilinks(markdown: &str) -> Vec<String> {
    let bytes = markdown.as_bytes();
    let n = bytes.len();
    let mut out = Vec::new();
    let mut i = 0;
    let mut in_fence = false;

    while i < n {
        if (i == 0 || bytes[i - 1] == b'\n')
            && i + 3 <= n && (&bytes[i..i + 3] == b"```" || &bytes[i..i + 3] == b"~~~") {
                in_fence = !in_fence;
                while i < n && bytes[i] != b'\n' {
                    i += 1;
                }
                i += 1;
                continue;
            }
        if in_fence {
            i += 1;
            continue;
        }
        if bytes[i] == b'\\' && i + 2 < n && bytes[i + 1] == b'[' && bytes[i + 2] == b'[' {
            i += 3;
            continue;
        }
        if bytes[i] == b'[' && i + 1 < n && bytes[i + 1] == b'[' {
            let start = i + 2;
            let mut j = start;
            while j + 1 < n && bytes[j] != b'\n' {
                if bytes[j] == b']' && bytes[j + 1] == b']' {
                    if let Ok(inner) = std::str::from_utf8(&bytes[start..j]) {
                        let target = inner.split('|').next().unwrap_or("").trim();
                        if !target.is_empty() && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(target)) {
                            out.push(target.to_string());
                        }
                    }
                    j += 2;
                    break;
                }
                j += 1;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

/// Extracts inline `#tags` from prose (skipping headings and code fences).
pub fn extract_inline_tags(markdown: &str) -> Vec<String> {
    let bytes = markdown.as_bytes();
    let n = bytes.len();
    let mut out = Vec::new();
    let mut i = 0;
    let mut in_fence = false;
    while i < n {
        if (i == 0 || bytes[i - 1] == b'\n')
            && i + 3 <= n
            && (&bytes[i..i + 3] == b"```" || &bytes[i..i + 3] == b"~~~")
        {
            in_fence = !in_fence;
            while i < n && bytes[i] != b'\n' {
                i += 1;
            }
            i += 1;
            continue;
        }
        if in_fence {
            i += 1;
            continue;
        }
        if bytes[i] == b'#'
            && (i == 0 || is_ascii_ws(bytes[i - 1]))
            && markdown[i + 1..].starts_with(char::is_alphabetic)
        {
            let rest = &markdown[i + 1..];
            let end = rest.find(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_' | '/')).unwrap_or(rest.len());
            let norm = rest[..end].to_lowercase();
            if !out.contains(&norm) {
                out.push(norm);
            }
            i += 1 + end;
            continue;
        }
        i += 1;
    }
    out
}

/// Builds a byte mask where `1` marks non-prose Markdown constructs that must be skipped.
pub fn build_prose_exclusion_mask(bytes: &[u8]) -> Vec<u8> {
    let n = bytes.len();
    let mut skip = vec![0_u8; n];
    let mut i = 0;

    // 1. YAML frontmatter
    if n >= 4 && &bytes[0..3] == b"---" && (bytes[3] == b'\n' || bytes[3] == b'\r') {
        let mut j = 3;
        while j < n {
            if bytes[j] == b'\n' {
                let ls = j + 1;
                if ls + 3 <= n
                    && &bytes[ls..ls + 3] == b"---"
                    && (ls + 3 == n || bytes[ls + 3] == b'\n' || bytes[ls + 3] == b'\r')
                {
                    let mut end = ls + 3;
                    if end < n && bytes[end] == b'\r' {
                        end += 1;
                    }
                    if end < n && bytes[end] == b'\n' {
                        end += 1;
                    }
                    skip[0..end].fill(1);
                    i = end;
                    break;
                }
            }
            j += 1;
        }
    }

    let mut in_fence: Option<u8> = None;
    let mut at_line_start = true;

    while i < n {
        if at_line_start {
            let mut k = i;
            while k < n && k < i + 3 && bytes[k] == b' ' {
                k += 1;
            }
            if k + 3 <= n
                && ((bytes[k] == b'`' && bytes[k + 1] == b'`' && bytes[k + 2] == b'`')
                    || (bytes[k] == b'~' && bytes[k + 1] == b'~' && bytes[k + 2] == b'~'))
            {
                let ch = bytes[k];
                let mut line_end = k + 3;
                while line_end < n && bytes[line_end] != b'\n' {
                    line_end += 1;
                }
                if line_end < n {
                    line_end += 1;
                }
                skip[i..line_end].fill(1);
                if in_fence == Some(ch) {
                    in_fence = None;
                } else if in_fence.is_none() {
                    in_fence = Some(ch);
                }
                i = line_end;
                at_line_start = true;
                continue;
            }
        }

        if in_fence.is_some() {
            skip[i] = 1;
            at_line_start = bytes[i] == b'\n';
            i += 1;
            continue;
        }

        let b = bytes[i];
        at_line_start = b == b'\n';

        // Escaped `\[[...]]`
        if b == b'\\' && i + 2 < n && bytes[i + 1] == b'[' && bytes[i + 2] == b'[' {
            let mut j = i + 3;
            while j + 1 < n && bytes[j] != b'\n' {
                if bytes[j] == b']' && bytes[j + 1] == b']' {
                    j += 2;
                    break;
                }
                j += 1;
            }
            skip[i..j.min(n)].fill(1);
            i = j.min(n);
            continue;
        }

        // Inline code
        if b == b'`' {
            let mut ticks = 0;
            while i + ticks < n && bytes[i + ticks] == b'`' {
                ticks += 1;
            }
            let mut j = i + ticks;
            let mut found = false;
            while j + ticks <= n && bytes[j] != b'\n' {
                if bytes[j..j + ticks].iter().all(|&c| c == b'`') {
                    j += ticks;
                    found = true;
                    break;
                }
                j += 1;
            }
            let end = if found { j } else { i + ticks };
            skip[i..end].fill(1);
            i = end;
            continue;
        }

        // `[[...]]` or `![[...]]`
        if (b == b'[' && i + 1 < n && bytes[i + 1] == b'[')
            || (b == b'!' && i + 2 < n && bytes[i + 1] == b'[' && bytes[i + 2] == b'[')
        {
            let mut j = i + 2;
            let mut closed = false;
            while j + 1 < n && bytes[j] != b'\n' {
                if bytes[j] == b']' && bytes[j + 1] == b']' {
                    j += 2;
                    closed = true;
                    break;
                }
                j += 1;
            }
            if closed {
                skip[i..j].fill(1);
                i = j;
                continue;
            }
        }

        // `{src:...}`
        if b == b'{' && i + 5 < n && &bytes[i..i + 5] == b"{src:" {
            let mut j = i + 5;
            while j < n && bytes[j] != b'}' && bytes[j] != b'\n' {
                j += 1;
            }
            if j < n && bytes[j] == b'}' {
                j += 1;
                skip[i..j].fill(1);
                i = j;
                continue;
            }
        }

        // `[label](url)`
        if b == b'[' || (b == b'!' && i + 1 < n && bytes[i + 1] == b'[') {
            let mut j = i + 1;
            let mut close_b = None;
            while j < n && j < i + 260 && bytes[j] != b'\n' {
                if bytes[j] == b']' {
                    close_b = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(cb) = close_b
                && cb + 1 < n && bytes[cb + 1] == b'(' {
                    let mut depth = 1_u32;
                    let mut k = cb + 2;
                    let mut close_p = None;
                    while k < n && k < cb + 1024 && bytes[k] != b'\n' {
                        if bytes[k] == b'(' {
                            depth += 1;
                        } else if bytes[k] == b')' {
                            depth -= 1;
                            if depth == 0 {
                                close_p = Some(k + 1);
                                break;
                            }
                        }
                        k += 1;
                    }
                    if let Some(end) = close_p {
                        skip[i..end].fill(1);
                        i = end;
                        continue;
                    }
                }
        }

        // URLs
        if (b == b'h'
            && ((i + 7 < n && &bytes[i..i + 7] == b"http://")
                || (i + 8 < n && &bytes[i..i + 8] == b"https://")))
            || (b == b'm' && i + 7 < n && &bytes[i..i + 7] == b"mailto:")
        {
            let mut j = i;
            while j < n && !is_ascii_ws(bytes[j]) && !matches!(bytes[j], b')' | b'>' | b'"' | b'\'') {
                j += 1;
            }
            skip[i..j].fill(1);
            i = j;
            continue;
        }

        // Inline `#tag`
        if b == b'#'
            && (i == 0 || is_ascii_ws(bytes[i - 1]))
            && i + 1 < n
            && is_word_byte(bytes[i + 1])
            && !bytes[i + 1].is_ascii_digit()
        {
            let mut j = i + 1;
            while j < n && (is_word_byte(bytes[j]) || matches!(bytes[j], b'-' | b'/')) {
                j += 1;
            }
            skip[i..j].fill(1);
            i = j;
            continue;
        }

        // HTML tag
        if b == b'<'
            && i + 1 < n
            && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'/' || bytes[i + 1] == b'!')
        {
            let mut j = i + 1;
            while j < n && j < i + 256 && bytes[j] != b'>' && bytes[j] != b'\n' {
                j += 1;
            }
            if j < n && bytes[j] == b'>' {
                j += 1;
                skip[i..j].fill(1);
                i = j;
                continue;
            }
        }

        i += 1;
    }

    skip
}

/// Finds prose-only unlinked mentions for `targets`, longest-match-first.
pub fn find_unlinked_mentions(
    markdown: &str,
    targets: &[&str],
    max_matches: usize,
) -> Vec<UnlinkedMention> {
    if markdown.is_empty() || targets.is_empty() || max_matches == 0 {
        return Vec::new();
    }
    let body = markdown.as_bytes();
    let n = body.len();

    let mut terms: Vec<(usize, Vec<u8>)> = targets
        .iter()
        .enumerate()
        .filter(|(_, t)| t.len() >= 3)
        .map(|(idx, t)| (idx, t.as_bytes().iter().map(|b| b.to_ascii_lowercase()).collect()))
        .collect();
    if terms.is_empty() {
        return Vec::new();
    }
    terms.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));

    let mut skip = build_prose_exclusion_mask(body);
    let lower: Vec<u8> = body.iter().map(|b| b.to_ascii_lowercase()).collect();
    let mut hits = Vec::new();

    for (t_idx, needle) in &terms {
        let m = needle.len();
        if m > n {
            continue;
        }
        let first = needle[0];
        let mut pos = 0;
        while pos + m <= n {
            if skip[pos] != 0 || lower[pos] != first {
                pos += 1;
                continue;
            }
            if pos > 0 && is_word_byte(lower[pos - 1]) {
                pos += 1;
                continue;
            }
            let end = pos + m;
            if end < n && is_word_byte(lower[end]) {
                pos += 1;
                continue;
            }
            if &lower[pos..end] == needle.as_slice() && skip[pos..end].iter().all(|&s| s == 0) {
                let matched_text = markdown.get(pos..end).unwrap_or("").to_string();
                let ex_start = floor_char_boundary(markdown, pos.saturating_sub(52));
                let ex_end = ceil_char_boundary(markdown, (end + 64).min(n));
                let excerpt = markdown[ex_start..ex_end]
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                hits.push(UnlinkedMention {
                    target_index: *t_idx,
                    byte_start: pos,
                    byte_end: end,
                    matched_text,
                    excerpt,
                });
                skip[pos..end].fill(1);
                if hits.len() >= max_matches {
                    break;
                }
                pos = end;
            } else {
                pos += 1;
            }
        }
        if hits.len() >= max_matches {
            break;
        }
    }

    hits.sort_by_key(|h| h.byte_start);
    hits
}

fn floor_char_boundary(s: &str, mut idx: usize) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn ceil_char_boundary(s: &str, mut idx: usize) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

/// Converts the first unlinked mention of `target_title` in `markdown` into `[[target_title]]`.
pub fn link_first_mention(markdown: &str, target_title: &str, aliases: &[String]) -> Option<(String, String)> {
    let mut terms: Vec<&str> = vec![target_title];
    for a in aliases {
        if a.len() >= 3 {
            terms.push(a.as_str());
        }
    }
    let hits = find_unlinked_mentions(markdown, &terms, 1);
    let h = hits.first()?;
    let replacement = if h.matched_text.eq_ignore_ascii_case(target_title) {
        format!("[[{target_title}]]")
    } else {
        format!("[[{target_title}|{}]]", h.matched_text)
    };
    let mut updated = String::with_capacity(markdown.len() + replacement.len());
    updated.push_str(&markdown[..h.byte_start]);
    updated.push_str(&replacement);
    updated.push_str(&markdown[h.byte_end..]);
    Some((updated, h.matched_text.clone()))
}

/// Writes links anew after a file was renamed. `wiki` is asked about the name in `[[name]]`,
/// `[[name#part|shown]]` and `![[name]]` and answers with the new name, and with words to show
/// when the link has none. `markdown` is asked about the address of `[words](address)`, without
/// its `#part` and `%20` read as a space. Code is left as it is. Also says how many changed.
pub(crate) fn rename_links(
    text: &str,
    wiki: impl Fn(&str) -> Option<(String, Option<String>)>,
    markdown: impl Fn(&str) -> Option<String>,
) -> (String, usize) {
    let (mut out, mut count, mut fence) = (String::with_capacity(text.len()), 0, None::<&str>);
    for line in text.split_inclusive('\n') {
        let mark = ["```", "~~~"].into_iter().find(|mark| line.trim_start().starts_with(mark));
        if let Some(mark) = mark.filter(|mark| fence.is_none_or(|open| open == *mark)) {
            fence = fence.xor(Some(mark));
            out += line;
            continue;
        }
        if fence.is_some() {
            out += line;
            continue;
        }
        let mut at = 0;
        while at < line.len() {
            let rest = &line[at..];
            if rest.starts_with('`') {
                // Up to the closing ticks, or only the ticks when nothing closes them.
                let ticks = rest.len() - rest.trim_start_matches('`').len();
                let end = rest[ticks..].find(&rest[..ticks]).map_or(ticks, |found| found + 2 * ticks);
                out += &rest[..end];
                at += end;
            } else if rest.starts_with("\\[") {
                out += &rest[..2];
                at += 2;
            } else if let Some(inner) = rest.strip_prefix("[[").and_then(|r| Some(&r[..r.find("]]")?])) {
                let cut = inner.find(['#', '|']).unwrap_or(inner.len());
                // In a table the bar is written `\|`.
                let name = inner[..cut].strip_suffix('\\').unwrap_or(&inner[..cut]);
                match Some(name.trim()).filter(|name| !name.is_empty()).and_then(&wiki) {
                    Some((new, shown)) => {
                        let tail = &inner[name.len()..];
                        let shown = shown.filter(|_| !tail.contains('|')).map(|shown| format!("|{shown}")).unwrap_or_default();
                        out += &format!("[[{new}{tail}{shown}]]");
                        count += 1;
                    }
                    None => out += &rest[..inner.len() + 4],
                }
                at += inner.len() + 4;
            } else if let Some((old, new)) = rest.strip_prefix("](").and_then(|r| new_address(r, &markdown)) {
                out += "](";
                out += &new;
                at += 2 + old;
                count += 1;
            } else {
                let step = rest.chars().next().map_or(1, char::len_utf8);
                out += &rest[..step];
                at += step;
            }
        }
    }
    (out, count)
}

/// How much of `rest`, which follows `](`, is the address of a link, and what takes its place.
fn new_address(rest: &str, markdown: impl Fn(&str) -> Option<String>) -> Option<(usize, String)> {
    let (address, angled, length) = if let Some(inner) = rest.strip_prefix('<') {
        let end = inner.find('>')?;
        (&inner[..end], true, end + 2)
    } else {
        let mut open = 0;
        let end = rest.find(|c| match c {
            '(' => {
                open += 1;
                false
            }
            ')' if open == 0 => true,
            ')' => {
                open -= 1;
                false
            }
            ' ' | '\n' => true,
            _ => false,
        })?;
        (&rest[..end], false, end)
    };
    if address.contains("://") || address.starts_with("mailto:") {
        return None;
    }
    let (file, part) = address.find('#').map_or((address, ""), |at| address.split_at(at));
    let new = markdown(&unescaped(file)).filter(|_| !file.is_empty())?;
    // A `#` in the name of a file or folder would be read as the start of a part.
    let new = if angled {
        format!("<{}{part}>", new.replace('#', "%23"))
    } else {
        format!("{}{part}", new.replace('%', "%25").replace('#', "%23").replace(' ', "%20").replace('(', "%28").replace(')', "%29"))
    };
    Some((length, new))
}

fn unescaped(address: &str) -> String {
    let bytes = address.as_bytes();
    let (mut out, mut at) = (Vec::with_capacity(bytes.len()), 0);
    while at < bytes.len() {
        let code = address.get(at + 1..at + 3).filter(|_| bytes[at] == b'%').and_then(|hex| u8::from_str_radix(hex, 16).ok());
        out.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| address.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_frontmatter_code_links_and_converts_prose() {
        let md = concat!(
            "---\ntitle: Helios Plan\n---\n",
            "Discussed Project Helios with Frankfurt.\n",
            "Already [[Project Helios]] and `Project Helios` and #Helios.\n",
            "```\nProject Helios\n```\n",
            "And https://example.com/Project-Helios.\n"
        );
        let hits = find_unlinked_mentions(md, &["Helios", "Project Helios", "Frankfurt"], 10);
        let found: Vec<&str> = hits.iter().map(|h| h.matched_text.as_str()).collect();
        assert_eq!(found, vec!["Project Helios", "Frankfurt"]);

        let (linked, matched) = link_first_mention(md, "Project Helios", &[]).unwrap();
        assert_eq!(matched, "Project Helios");
        assert!(linked.contains("Discussed [[Project Helios]] with Frankfurt."));
    }

    #[test]
    fn every_form_of_link_is_written_anew() {
        let wiki = |name: &str| (name.eq_ignore_ascii_case("old") || name == "Folder/Old").then(|| ("New name".to_string(), None));
        let markdown = |address: &str| (address == "Old.md" || address == "a folder/Old.md").then(|| "New name.md".to_string());
        let before = concat!(
            "[[Old]] [[old#Part]] [[Old|words]] ![[Old]] [[Folder/Old#^block|w]] | [[Old\\|cell]] |\n",
            "[x](Old.md) [y](a%20folder/Old.md#Part \"t\") [z](<a folder/Old.md>) ![i](Old.md)\n",
            "`[[Old]]` \\[[Old]] [[Older]] [web](https://example.com/Old.md)\n",
            "```\n[[Old]]\n```\n",
        );
        let (after, count) = rename_links(before, wiki, markdown);
        assert_eq!(
            after,
            concat!(
                "[[New name]] [[New name#Part]] [[New name|words]] ![[New name]] [[New name#^block|w]] | [[New name\\|cell]] |\n",
                "[x](New%20name.md) [y](New%20name.md#Part \"t\") [z](<New name.md>) ![i](New%20name.md)\n",
                "`[[Old]]` \\[[Old]] [[Older]] [web](https://example.com/Old.md)\n",
                "```\n[[Old]]\n```\n",
            )
        );
        assert_eq!(count, 10);
    }

    #[test]
    fn tags_keep_their_accents() {
        let text = "Notes for #Réunion/été-2026, #élan… and #plan.\n# Heading\n#7 is a number";
        assert_eq!(extract_inline_tags(text), ["réunion/été-2026", "élan", "plan"]);
        assert!(find_unlinked_mentions("#projet/été", &["Été", "projet"], 10).is_empty());
    }
}
