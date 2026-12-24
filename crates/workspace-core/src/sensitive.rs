//! Marks names, amounts of money and addresses in a text, so that a person sees them before the
//! text leaves their computer. Simple rules, no model: it can miss some and mark a word too much.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    Name,
    Amount,
    Address,
}

/// Bytes `start..end` of the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Mark {
    pub start: usize,
    pub end: usize,
    pub what: What,
}

struct Word<'a> {
    at: usize,
    /// Without the punctuation around it.
    text: &'a str,
    /// Punctuation or a line end follows, so that a name does not run on.
    closed: bool,
    line: usize,
}

fn words(text: &str) -> Vec<Word<'_>> {
    let mut found = Vec::new();
    let mut base = 0;
    for (line, row) in text.split_inclusive('\n').enumerate() {
        let mut at = 0;
        for piece in row.split_inclusive(char::is_whitespace) {
            let raw = piece.trim_end();
            let outer = |c: char| !c.is_alphanumeric() && !"€$£¥@".contains(c);
            let trimmed = raw.trim_start_matches(outer);
            let start = base + at + (raw.len() - trimmed.len());
            let clean = trimmed.trim_end_matches(outer);
            if !clean.is_empty() {
                let after = &trimmed[clean.len()..];
                found.push(Word { at: start, text: clean, closed: after.contains([',', '.', ';', ':', ')', '!', '?']), line });
            }
            at += piece.len();
        }
        base += row.len();
    }
    found
}

const SIGNS: &str = "€$£¥";
const CURRENCY: &[&str] = &["eur", "usd", "cad", "chf", "gbp", "brl", "cop", "euro", "euros", "dollar", "dollars", "pound", "pounds", "francs", "reais", "pesos"];
const SIZE: &[&str] = &["k", "m", "bn", "million", "millions", "billion", "billions", "thousand", "mille"];
const STREET: &[&str] = &["street", "st", "road", "avenue", "av", "boulevard", "blvd", "lane", "drive", "way", "place", "square", "rue", "strasse", "straße", "calle", "rua", "chemin", "allée"];
const TITLE: &[&str] = &["mr", "mrs", "ms", "dr", "mme", "monsieur", "madame", "sir", "prof"];
/// Words with a capital that begin no name.
const NOT_NAMES: &[&str] = &[
    "a", "an", "the", "we", "i", "this", "that", "these", "our", "they", "he", "she", "it", "you", "if", "when", "and", "but", "or", "so", "no",
    "yes", "please", "dear", "hi", "hello", "thanks", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday",
    "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december",
    "next", "last", "meeting", "weekly", "monthly", "daily", "decision", "decisions", "action", "actions", "summary", "notes", "note",
    "open", "questions", "risks", "attendees", "transcript", "call", "send", "ask", "project", "plan", "team", "review",
];

fn lower(word: &str) -> String {
    word.to_lowercase()
}

fn number(word: &str) -> bool {
    word.chars().any(|c| c.is_ascii_digit()) && word.chars().all(|c| c.is_ascii_digit() || ".,'’ -".contains(c) || SIGNS.contains(c) || "kKmM%".contains(c))
}

fn capital(word: &str) -> bool {
    let mut letters = word.chars();
    let first = letters.next().is_some_and(char::is_uppercase);
    first && word.chars().count() > 1 && letters.any(char::is_lowercase) && word.chars().all(|c| c.is_alphabetic() || "-'’".contains(c))
}

fn email(word: &str) -> bool {
    word.split_once('@').is_some_and(|(name, host)| !name.is_empty() && host.contains('.'))
}

/// The marks of a text, in order, none over another.
pub fn marks(text: &str) -> Vec<Mark> {
    let words = words(text);
    let mut found: Vec<Mark> = Vec::new();
    let span = |from: usize, to: usize, what| Mark { start: words[from].at, end: words[to].at + words[to].text.len(), what };
    let same = |a: usize, b: usize| words.get(b).is_some_and(|w| w.line == words[a].line);
    let mut at = 0;
    while at < words.len() {
        let word = &words[at];
        let small = lower(word.text);
        if email(word.text) || word.text.starts_with('@') && word.text.len() > 2 {
            found.push(span(at, at, if email(word.text) { What::Address } else { What::Name }));
            at += 1;
            continue;
        }
        // 12 rue Sainte-Catherine, 221 Baker Street.
        if word.text.len() <= 6 && word.text.starts_with(|c: char| c.is_ascii_digit()) {
            let street = (1..=4).find(|n| same(at, at + n) && STREET.contains(&lower(words[at + n].text).as_str()));
            if let Some(n) = street {
                let mut end = at + n;
                while end - at < 7 && !words[end].closed && same(at, end + 1) && capital(words[end + 1].text) {
                    end += 1;
                }
                found.push(span(at, end, What::Address));
                at = end + 1;
                continue;
            }
        }
        let signed = word.text.contains(|c| SIGNS.contains(c));
        let currency = |i: usize| same(at, i) && (CURRENCY.contains(&lower(words[i].text).as_str()) || words[i].text.chars().all(|c| SIGNS.contains(c)));
        if signed && number(word.text) {
            let end = if same(at, at + 1) && SIZE.contains(&lower(words[at + 1].text).as_str()) { at + 1 } else { at };
            found.push(span(at, end, What::Amount));
            at = end + 1;
            continue;
        }
        if number(word.text) {
            let mut end = at;
            if same(at, end + 1) && SIZE.contains(&lower(words[end + 1].text).as_str()) {
                end += 1;
            }
            if currency(end + 1) {
                found.push(span(at, end + 1, What::Amount));
                at = end + 2;
                continue;
            }
        }
        if (CURRENCY.contains(&small.as_str()) || word.text.chars().all(|c| SIGNS.contains(c))) && same(at, at + 1) && number(words[at + 1].text) {
            let mut end = at + 1;
            if same(at, end + 1) && SIZE.contains(&lower(words[end + 1].text).as_str()) {
                end += 1;
            }
            found.push(span(at, end, What::Amount));
            at = end + 1;
            continue;
        }
        if TITLE.contains(&small.as_str()) && same(at, at + 1) && capital(words[at + 1].text) {
            let mut end = at + 1;
            while !words[end].closed && same(at, end + 1) && capital(words[end + 1].text) {
                end += 1;
            }
            found.push(span(at, end, What::Name));
            at = end + 1;
            continue;
        }
        if capital(word.text) && !NOT_NAMES.contains(&small.as_str()) {
            let mut end = at;
            while !words[end].closed && same(at, end + 1) && capital(words[end + 1].text) && !NOT_NAMES.contains(&lower(words[end + 1].text).as_str()) {
                end += 1;
            }
            if end > at {
                found.push(span(at, end, What::Name));
            }
            at = end + 1;
            continue;
        }
        at += 1;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<(&str, What)> {
        marks(text).iter().map(|m| (&text[m.start..m.end], m.what)).collect()
    }

    #[test]
    fn names_amounts_and_addresses_are_marked() {
        assert_eq!(read("We met Marie Dupont and Dr. Okafor."), [("Marie Dupont", What::Name), ("Dr. Okafor", What::Name)]);
        assert_eq!(
            read("The offer is €12,500, then 3 million EUR, $40k and CHF 900."),
            [("€12,500", What::Amount), ("3 million EUR", What::Amount), ("$40k", What::Amount), ("CHF 900", What::Amount)]
        );
        assert_eq!(
            read("Write to sam@example.invalid or come to 221 Baker Street, then 12 rue Cartier."),
            [("sam@example.invalid", What::Address), ("221 Baker Street", What::Address), ("12 rue Cartier", What::Address)]
        );
        assert_eq!(read("The plan is ready on Monday.\nNext week we ship 3 boxes."), []);
    }
}
