//! The one spelling in which the title of a locked note is looked for, however it is written.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// What can stand between two words of a title: in a file name, a link or marked text too.
fn between(c: char) -> bool {
    c.is_whitespace() || matches!(c, '_' | '-' | '*' | '~' | '`' | '\u{2010}'..='\u{2015}' | '\u{2212}')
}

/// Characters inside a word that nobody sees.
fn unseen(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}')
}

/// A text with composed accents and small letters, and every run of what stands between two words
/// as one space. With it, for each of its bytes the stretch of the text it came from.
pub(crate) fn fold(text: &str) -> (String, Vec<(usize, usize)>) {
    let (mut out, mut from) = (String::new(), Vec::<(usize, usize)>::new());
    let mut chars = text.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        if unseen(c) {
            continue;
        }
        let mut end = start + c.len_utf8();
        // A space as a link writes it.
        let linked = c == '%' && text[end..].starts_with("20");
        if linked {
            chars.next();
            chars.next();
            end += 2;
        }
        if linked || between(c) {
            match from.last_mut() {
                Some(last) if out.ends_with(' ') => *last = (last.0, end),
                _ => {
                    out.push(' ');
                    from.push((start, end));
                }
            }
            continue;
        }
        while let Some(&(at, next)) = chars.peek() {
            if !is_combining_mark(next) {
                break;
            }
            chars.next();
            end = at + next.len_utf8();
        }
        for c in text[start..end].nfc().flat_map(char::to_lowercase) {
            let c = if c == '\u{2019}' { '\'' } else { c };
            out.push(c);
            from.extend(std::iter::repeat_n((start, end), c.len_utf8()));
        }
    }
    (out, from)
}
