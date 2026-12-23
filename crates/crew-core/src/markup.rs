//! A small, forgiving HTML tokenizer. It only separates tags, attributes and text; nothing runs.

pub(crate) enum Token {
    Start { name: String, attrs: Vec<(String, String)> },
    End(String),
    Text(String),
}

const NAMED: &[(&str, char)] = &[
    ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''), ("nbsp", '\u{a0}'), ("copy", '©'),
    ("reg", '®'), ("trade", '™'), ("mdash", '—'), ("ndash", '–'), ("hellip", '…'), ("lsquo", '‘'), ("rsquo", '’'),
    ("ldquo", '“'), ("rdquo", '”'), ("euro", '€'), ("pound", '£'), ("deg", '°'), ("middot", '·'), ("bull", '•'),
    ("times", '×'), ("eacute", 'é'), ("egrave", 'è'), ("agrave", 'à'), ("ccedil", 'ç'),
];

fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let known = rest.bytes().take(12).position(|b| b == b';').and_then(|end| {
            let name = &rest[..end];
            let found = match name.strip_prefix('#') {
                Some(number) => number
                    .strip_prefix(['x', 'X'])
                    .map_or_else(|| number.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok())
                    .and_then(char::from_u32),
                None => NAMED.iter().find(|(known, _)| *known == name).map(|(_, c)| *c),
            };
            found.map(|c| (c, end))
        });
        match known {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => out.push('&'),
        }
    }
    out + rest
}

/// Where `</name` next appears, ignoring case.
fn closing(text: &str, name: &str) -> usize {
    let found = text.as_bytes().windows(name.len() + 2).position(|window| {
        window.starts_with(b"</") && window[2..].eq_ignore_ascii_case(name.as_bytes())
    });
    found.unwrap_or(text.len())
}

fn space(c: char) -> bool {
    c.is_ascii_whitespace()
}

/// The attributes of a start tag, whether it closed itself, and what follows it. `None` when the
/// document ends inside the tag.
#[allow(clippy::type_complexity)]
fn attributes(mut rest: &str) -> Option<(Vec<(String, String)>, bool, &str)> {
    let mut attrs = Vec::new();
    loop {
        rest = rest.trim_start_matches(space);
        if let Some(after) = rest.strip_prefix('>') {
            return Some((attrs, false, after));
        }
        if let Some(after) = rest.strip_prefix('/') {
            if let Some(after) = after.strip_prefix('>') {
                return Some((attrs, true, after));
            }
            rest = after;
            continue;
        }
        let first = rest.chars().next()?.len_utf8();
        let end = first + rest[first..].find(|c| space(c) || matches!(c, '=' | '>' | '/'))?;
        let name = rest[..end].to_ascii_lowercase();
        rest = rest[end..].trim_start_matches(space);
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            rest = after.trim_start_matches(space);
            match rest.chars().next()? {
                quote @ ('"' | '\'') => {
                    let end = rest[1..].find(quote)?;
                    value = &rest[1..=end];
                    rest = &rest[end + 2..];
                }
                _ => {
                    let end = rest.find(|c| space(c) || c == '>')?;
                    value = &rest[..end];
                    rest = &rest[end..];
                }
            }
        }
        attrs.push((name, decode(value)));
    }
}

pub(crate) fn tokens(mut rest: &str) -> Vec<Token> {
    let mut found = Vec::new();
    let mut text = String::new();
    let flush = |text: &mut String, found: &mut Vec<Token>| {
        if !text.is_empty() {
            found.push(Token::Text(decode(&std::mem::take(text))));
        }
    };
    while let Some(at) = rest.find('<') {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            flush(&mut text, &mut found);
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
        } else if rest.starts_with("<!") || rest.starts_with("<?") {
            flush(&mut text, &mut found);
            rest = rest.find('>').map_or("", |end| &rest[end + 1..]);
        } else if rest.len() > 2 && rest.starts_with("</") && rest.as_bytes()[2].is_ascii_alphabetic() {
            flush(&mut text, &mut found);
            let Some(end) = rest.find('>') else { return found };
            let name = rest[2..end].split(|c| space(c) || c == '/').next().unwrap_or("");
            found.push(Token::End(name.to_ascii_lowercase()));
            rest = &rest[end + 1..];
        } else if rest.len() > 1 && rest.as_bytes()[1].is_ascii_alphabetic() {
            flush(&mut text, &mut found);
            let Some(end) = rest.find(|c| space(c) || matches!(c, '>' | '/')) else { return found };
            let name = rest[1..end].to_ascii_lowercase();
            let Some((attrs, closed, after)) = attributes(&rest[end..]) else { return found };
            rest = after;
            found.push(Token::Start { name: name.clone(), attrs });
            if closed {
                found.push(Token::End(name));
            } else if matches!(&*name, "script" | "style" | "title" | "textarea") {
                // Tags inside these are only text.
                let end = closing(rest, &name);
                let inside = &rest[..end];
                if !inside.is_empty() {
                    let decoded = matches!(&*name, "title" | "textarea");
                    found.push(Token::Text(if decoded { decode(inside) } else { inside.into() }));
                }
                rest = &rest[end..];
            }
        } else {
            text.push('<');
            rest = &rest[1..];
        }
    }
    text.push_str(rest);
    flush(&mut text, &mut found);
    found
}
