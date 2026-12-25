//! What a text says about people, companies, projects, decisions, promises and dates, found by rules
//! alone, in English and French. Nothing here asks a model, and nothing here keeps a line that tries
//! to instruct one. Places count characters of the text, as search passages do.

use std::collections::HashSet;
use std::sync::LazyLock;

use chrono::{Datelike, NaiveDate};
use regex::{Captures, Regex};
use workspace_core::defense::scan_prompt_threats;
use workspace_core::search::fold;

use crate::entry::clip;
use crate::model_run::{calm, screened};
use crate::retrieval::pieces;

/// The most characters of one line that a claim keeps.
const LINE: usize = 400;

pub const PERSON: &str = "person";
pub const COMPANY: &str = "company";
pub const PROJECT: &str = "project";

/// Somebody or something a text names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub kind: &'static str,
    pub name: String,
}

/// One thing one line says. `about` is empty when the line names nobody.
#[derive(Clone, Debug)]
pub struct Found {
    pub kind: &'static str,
    pub about: Option<Name>,
    pub text: String,
    pub value: String,
    pub date: String,
    pub speaker: String,
    pub start: usize,
    pub end: usize,
}

/// One capitalised word, or two or three in a row.
const WORD: &str = r"\p{Lu}[\p{Ll}\p{Lu}'’\-]+";

fn pattern(text: &str) -> Regex {
    let full = format!("(?:{WORD})(?:[ ](?:(?:de|van|von|du)[ ])?{WORD}){{1,2}}");
    Regex::new(&text.replace("FULL", &full).replace("WORD", WORD)).expect("pattern")
}

static ROLE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?P<name>FULL)(?:,[ ]|[ ](?:is|est|was|devient|becomes)[ ])(?:(?i:the|our|their|a|an|le|la|notre|leur|un|une)[ ])?(?P<role>(?i:ceo|cfo|cto|coo|cmo|founder|co-founder|managing[ ](?:director|partner)|senior[ ]partner|vice[ ]president|vp|consultant|project[ ]lead|president|buyer|owner|head[ ]of[ ]\p{L}+|(?:\p{L}+[ ]){0,2}(?:director|manager|officer)|directeur(?:[ ](?:général|financier|commercial|technique))?|directrice(?:[ ](?:générale|financière|commerciale|technique))?|gérante?|fondat(?:eur|rice)|présidente?|responsable(?:[ ](?:des[ ]|du[ ]|de[ ]la[ ]|de[ ])?\p{L}+)?|chef(?:fe)?[ ]de[ ]projet))(?:[ ](?:of|at|for|chez|de|du)[ ](?P<org>WORD(?:[ ]WORD){0,2}))?",
    )
});
/// "not the finance manager" and "the former director" give nobody that job.
fn denied(role: &str) -> bool {
    role.split(' ').any(|word| ["not", "no", "former", "pas", "ancien", "ancienne"].contains(&word.to_lowercase().as_str()))
}

static SUFFIXED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?P<name>(?:\p{Lu}[\p{L}\d&'’\-]*[ ]){1,3}(?:Inc|Ltd|LLC|GmbH|SAS|SARL|SA|Corp|AG|BV|PLC))\b").expect("company")
});
static PROJECT_NAMED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:(?i:project|projet)[ ](?P<after>\p{Lu}[\p{L}\d\-]+)|(?:[Tt]he|[Ll]e)[ ](?P<before>\p{Lu}[\p{L}\d\-]+)[ ]project\b)").expect("project")
});
static ADDRESSED: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?:\b(?:Mr|Mrs|Ms|Dr|Mme|Mlle|M)\.?[ ](?P<titled>WORD(?:[ ]WORD){0,2})|(?P<mailed>FULL)[ ]?<[\w.+\-]+@[\w.\-]+>)"));

/// Words that open a sentence or name a thing, and are no part of anybody's name.
const NOT_A_NAME: &str = "the a an our their my this that yesterday today tomorrow when then yes no hello hi dear bonjour salut merci hier \
    demain le la les un une notre leur mr mrs ms dr mme mlle project projet manager lead plan team management office meeting \
    monday tuesday wednesday thursday friday saturday sunday january february march april may june july august september october \
    november december lundi mardi mercredi jeudi vendredi samedi dimanche";

fn common(word: &str) -> bool {
    NOT_A_NAME.split_whitespace().any(|known| known == fold(word))
}

/// A name without the words before it that are no part of it.
fn trimmed(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let from = words.iter().position(|word| !common(word)).unwrap_or(words.len());
    words[from..].join(" ")
}

fn named(kind: &'static str, name: &str) -> Option<Name> {
    let name = trimmed(name.trim_end_matches(['.', ',', ':', ';']));
    (name.chars().count() >= 3).then_some(Name { kind, name })
}

/// The lines of `text` that may be read: not the ones that try to instruct a model or hold a secret.
pub fn readable(text: &str) -> Vec<(usize, usize)> {
    let mut removed = 0;
    let clean = screened(text, &mut removed);
    let kept: Vec<bool> = text.split('\n').zip(clean.split('\n')).map(|(was, is)| was == is).collect();
    // Line numbers are looked up, never counted again from the start: a long note has many lines.
    let breaks: Vec<usize> = text.match_indices('\n').map(|(at, _)| at).collect();
    let line_of = |at| breaks.partition_point(|broken| *broken < at);
    let calm = calm(text);
    let safe = |(from, to): &(usize, usize)| {
        (line_of(*from)..=line_of(*to)).all(|line| kept.get(line).copied().unwrap_or(false))
            && (calm || scan_prompt_threats(&text[*from..*to]).is_empty())
    };
    // "Mr. Smith" is one sentence.
    let mut lines: Vec<(usize, usize)> = Vec::new();
    for (from, to) in pieces(text) {
        match lines.last_mut() {
            Some(last) if ["Mr.", "Mrs.", "Ms.", "Dr.", " M."].iter().any(|t| text[last.0..last.1].ends_with(t)) && !text[last.1..from].contains('\n') => last.1 = to,
            _ => lines.push((from, to)),
        }
    }
    // Headings, tables and code say nothing by themselves.
    lines.retain(|line| safe(line) && !text[line.0..line.1].starts_with(['#', '`', '|']));
    lines
}

/// The people, companies and projects a text names by the way it is written.
pub fn names(text: &str) -> Vec<Name> {
    let mut found: Vec<Name> = Vec::new();
    let mut had: HashSet<String> = HashSet::new();
    for (from, to) in readable(text) {
        let line = &text[from..to];
        let mut add = |name: Option<Name>| {
            if let Some(name) = name
                && had.insert(fold(&name.name))
            {
                found.push(name);
            }
        };
        for found in ROLE.captures_iter(line) {
            add(named(PERSON, &found["name"]));
            add(found.name("org").and_then(|org| named(COMPANY, org.as_str())));
        }
        for found in SUFFIXED.captures_iter(line) {
            add(named(COMPANY, &found["name"]));
        }
        for found in PROJECT_NAMED.captures_iter(line) {
            let name = found.name("after").or_else(|| found.name("before")).map_or("", |m| m.as_str());
            add((!common(name)).then(|| named(PROJECT, name)).flatten());
        }
        for found in ADDRESSED.captures_iter(line) {
            let name = found.name("titled").or_else(|| found.name("mailed")).map_or("", |m| m.as_str());
            add(named(PERSON, name));
        }
    }
    found
}

/// Whether `line` names `name` as whole words, accents and capitals aside.
pub fn mentions(line: &str, name: &str) -> bool {
    holds(&fold(line), &fold(name))
}

/// [`mentions`] for a line and a name that are folded already.
pub fn holds(line: &str, name: &str) -> bool {
    if name.chars().count() < 3 {
        return false;
    }
    line.match_indices(name).any(|(at, found)| {
        !line[..at].chars().next_back().is_some_and(char::is_alphanumeric)
            && !line[at + found.len()..].chars().next().is_some_and(char::is_alphanumeric)
    })
}

const MONTHS: [(&str, u32); 24] = [
    ("january", 1), ("february", 2), ("march", 3), ("april", 4), ("may", 5), ("june", 6), ("july", 7), ("august", 8),
    ("september", 9), ("october", 10), ("november", 11), ("december", 12), ("janvier", 1), ("fevrier", 2), ("mars", 3),
    ("avril", 4), ("mai", 5), ("juin", 6), ("juillet", 7), ("aout", 8), ("septembre", 9), ("octobre", 10),
    ("novembre", 11), ("decembre", 12),
];

const MONTH: &str = "January|February|March|April|May|June|July|August|September|October|November|December|janvier|février|fevrier|mars|avril|mai|juin|juillet|août|aout|septembre|octobre|novembre|décembre|decembre";

static DATE: LazyLock<Regex> = LazyLock::new(|| {
    let english = "January|February|March|April|May|June|July|August|September|October|November|December";
    Regex::new(&format!(
        r"\b(?:(?P<iy>\d{{4}})-(?P<im>\d\d)-(?P<id>\d\d)|(?P<d>\d{{1,2}})(?:st|nd|rd|th|er)?[ ](?P<m>(?i:{MONTH}))(?:[ ](?P<y>\d{{4}}))?|(?P<em>{english})[ ](?P<ed>\d{{1,2}})(?:st|nd|rd|th)?(?:,?[ ](?P<ey>\d{{4}}))?|(?P<a>\d{{1,2}})/(?P<b>\d{{1,2}})/(?P<sy>\d{{4}}))\b"
    ))
    .expect("date")
});

/// The day a written date means, as `2026-03-14`, or `--03-14` without a year. Empty when the
/// writing does not say which number is the month.
fn day(found: &Captures) -> Option<String> {
    let number = |key: &str| found.name(key).and_then(|m| m.as_str().parse::<u32>().ok());
    let month = |key: &str| {
        let name = fold(found.name(key)?.as_str());
        MONTHS.iter().find(|(known, _)| *known == name).map(|(_, month)| *month)
    };
    let (year, month, day) = if let Some(year) = number("iy") {
        (Some(year), number("im")?, number("id")?)
    } else if let Some(day) = number("d") {
        (number("y"), month("m")?, day)
    } else if let Some(day) = number("ed") {
        (number("ey"), month("em")?, day)
    } else {
        let (a, b) = (number("a")?, number("b")?);
        match () {
            () if a > 12 || a == b => (number("sy"), b, a),
            () if b > 12 => (number("sy"), a, b),
            () => return Some(String::new()),
        }
    };
    // A leap year stands in for a missing one.
    NaiveDate::from_ymd_opt(year.map_or(2000, |y| y as i32), month, day)?;
    Some(match year {
        Some(year) => format!("{year:04}-{month:02}-{day:02}"),
        None => format!("--{month:02}-{day:02}"),
    })
}

/// A day written without a year, `--01-11`, is the first such day on or after the day it was said. Any
/// other value stays as it is.
pub(crate) fn whole_day(day: &str, said: i64) -> String {
    let parts = day.strip_prefix("--").and_then(|rest| rest.split_once('-'));
    let parts = parts.and_then(|(month, day)| Some((month.parse().ok()?, day.parse().ok()?)));
    let (Some((month, number)), Some(said)) = (parts, chrono::DateTime::from_timestamp_millis(said)) else { return day.into() };
    let said = said.date_naive();
    // Eight years, so that 29 February is found.
    (said.year()..=said.year() + 8)
        .filter_map(|year| NaiveDate::from_ymd_opt(year, month, number))
        .find(|found| *found >= said)
        .map_or_else(|| day.into(), |found| found.to_string())
}

const NUMBER: &str = r"(?:\d{1,3}(?:[ ,.\x{a0}\x{202f}']\d{3})+(?:[.,]\d{1,2})?|\d+(?:[.,]\d+)?)";

static AMOUNT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?:(?P<before>€|\$|£|\b(?:CHF|EUR|USD|GBP|CAD)\b)[ \x{{a0}}]?(?P<n>{NUMBER})(?P<k>[kKM]\b|[ ]millions?\b)?)|(?:\b(?P<n2>{NUMBER})[ \x{{a0}}\x{{202f}}]?(?P<k2>[kKM]\b|millions?\b)?[ \x{{a0}}\x{{202f}}]?(?P<after>€|\$|£|(?i:euros?|dollars?|pounds?|francs?|EUR|USD|GBP|CHF|CAD)\b))"
    ))
    .expect("amount")
});

/// A written number, whichever way its thousands and decimals are set off.
fn plain_number(text: &str) -> Option<f64> {
    let text: String = text.chars().filter(|c| !matches!(c, ' ' | '\'' | '\u{a0}' | '\u{202f}')).collect();
    let last = text.rfind([',', '.']);
    let decimal = last.filter(|at| {
        let digits = text.len() - at - 1;
        let other = if text.as_bytes()[*at] == b',' { '.' } else { ',' };
        digits != 3 || text.contains(other)
    });
    let kept: String = text.char_indices().filter_map(|(at, c)| match c {
        ',' | '.' => (Some(at) == decimal).then_some('.'),
        c => Some(c),
    }).collect();
    kept.parse().ok()
}

/// An amount of money as `40 EUR`.
fn amount(found: &Captures) -> Option<String> {
    let part = |a: &str, b: &str| found.name(a).or_else(|| found.name(b)).map(|m| m.as_str().trim());
    let mut number = plain_number(part("n", "n2")?)?;
    match part("k", "k2") {
        Some("k" | "K") => number *= 1_000.0,
        Some(_) => number *= 1_000_000.0,
        None => {}
    }
    let code = match fold(part("before", "after")?).trim_end_matches('s') {
        "€" | "euro" | "eur" => "EUR",
        "$" | "dollar" | "usd" => "USD",
        "£" | "pound" | "gbp" => "GBP",
        "franc" | "chf" => "CHF",
        "cad" => "CAD",
        _ => return None,
    };
    Some(format!("{number} {code}"))
}

/// The dates and amounts written in `line`, as values.
pub fn dates(line: &str) -> Vec<String> {
    DATE.captures_iter(line).filter_map(|found| day(&found)).collect()
}

pub fn amounts(line: &str) -> Vec<String> {
    AMOUNT.captures_iter(line).filter_map(|found| amount(&found)).collect()
}

/// Words that do not change what a line speaks of.
const SMALL: &str = "a an the per each is are was were will be of for at to now currently it its \
    le la les un une du de des par est sont au aux";

/// What a line speaks of apart from its values, and the values themselves, each with its kind: money,
/// dates, plain numbers and the role it gives. Two lines with the same first part and other values
/// disagree. Compared here in code, never by a model.
pub fn frame(line: &str, role: &str) -> (String, Vec<String>) {
    static DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(NUMBER).expect("number"));
    let mut values: Vec<String> = amounts(line).into_iter().map(|v| format!("amount:{v}")).collect();
    values.extend(dates(line).into_iter().filter(|day| !day.is_empty()).map(|v| format!("date:{v}")));
    let rest = DATE.replace_all(line, " ");
    let rest = AMOUNT.replace_all(&rest, " ");
    values.extend(DIGITS.find_iter(&rest).filter_map(|n| plain_number(n.as_str())).map(|n| format!("number:{n}")));
    let mut rest = fold(&DIGITS.replace_all(&rest, " "));
    if !role.is_empty() {
        values.push(format!("role:{}", fold(role)));
        rest = rest.replace(&fold(role), " ");
    }
    values.sort();
    let small: Vec<&str> = SMALL.split_whitespace().collect();
    let words = rest.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty() && !small.contains(w));
    (words.collect::<Vec<_>>().join(" "), values)
}

static CHECKBOX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:[-*+][ ]?)?\[([ xX])\][ ]*\S").expect("checkbox"));
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://[^\s)\]>]+").expect("link"));
static DECIDED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^(?:[-*]\s*)?(?:\*\*)?(?:decision|decided|décision|décidé)(?:\*\*)?\s*:|\b(?:we(?: have)? (?:decided|agreed)|it was (?:decided|agreed)|nous avons (?:décidé|convenu)|on a décidé|il a été décidé)\b)").expect("decision")
});
static I_PROMISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:i will|i['’]ll|we will|we['’]ll|i promised?|we promised?|je vais|nous allons|je m['’]engage|nous nous engageons|je promets|nous promettons|(?:je|nous)(?: vous| te| leur| lui)? \p{L}*(?:enverr|livrer|rappeller|fer|confirmer|préparer|partager|transmettr)(?:ai|ons))\b").expect("promise")
});
static THEY_PROMISE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?P<who>WORD(?:[ ]WORD){0,2})[ ](?:(?:will|has[ ]promised[ ]to|promised[ ]to|agreed[ ]to)[ ](?:send|deliver|call|share|prepare|review|pay|sign|confirm|provide|ship|draft|book|finish|write|update|organise|organize|follow|get|check|set)\b|(?:has[ ])?(?:promised|committed[ ]to)[ ](?:(?:me|us)[ ])?(?:the|a|an)[ ][^.!?]*[ ]by[ ]|s['’]engage[ ]à|a[ ]promis[ ]de|va[ ](?:envoyer|livrer|rappeler|confirmer|préparer)|enverra\b|livrera\b|rappellera\b|confirmera\b|préparera\b)")
});

/// Who says they will do something in `line`: `me`, `us`, or a name.
pub(crate) fn promised(line: &str) -> Option<String> {
    if let Some(found) = I_PROMISE.find(line) {
        let first = fold(found.as_str());
        return Some(if first.starts_with("we") || first.starts_with("nous") { "us" } else { "me" }.into());
    }
    let who = trimmed(&THEY_PROMISE.captures(line)?["who"]);
    let pronoun = ["it", "he", "she", "they", "you", "there", "il", "elle", "ils", "elles", "vous", "tu", "on"];
    (!who.is_empty() && !pronoun.contains(&fold(&who).as_str())).then_some(who)
}

/// What to read in a text besides its names.
#[derive(Clone, Copy, Debug, Default)]
pub struct Read<'a> {
    /// Whether decisions and promises are looked for. A meeting's record already says them.
    pub outcomes: bool,
    /// Whether the reader wrote it, so that "I" and "we" in it are theirs.
    pub own: bool,
    /// Who the whole text is about, when it is about one person, company or project.
    pub about: Option<&'a Name>,
    /// What every line of the text says besides, as `offer` under "What we sell".
    pub slot: Option<&'static str>,
}

/// Where a part of `text` stands, counted in characters.
pub fn place(text: &str, from: usize, to: usize) -> (String, usize, usize) {
    let line = clip(&text[from..to], LINE);
    let start = text[..from].chars().count();
    let end = start + line.chars().count();
    (line, start, end)
}

/// What every readable line of `text` says. `known` are the names to look for.
pub fn claims(text: &str, known: &[Name], read: Read) -> Vec<Found> {
    let mut out = Vec::new();
    let folded: Vec<String> = known.iter().map(|name| fold(&name.name)).collect();
    let (mut counted, mut before) = (0, 0);
    for (from, to) in readable(text) {
        before += text[counted..from].chars().count();
        counted = from;
        let line = clip(&text[from..to], LINE);
        let (start, end) = (before, before + line.chars().count());
        let said_in = fold(&line);
        let mut about: Vec<&Name> =
            known.iter().zip(&folded).filter(|(_, name)| holds(&said_in, name)).map(|(name, _)| name).collect();
        // "Claire Dubois" also holds "Claire": the longer name is the one that was written.
        let longer: Vec<String> = about.iter().map(|name| fold(&name.name)).collect();
        about.retain(|name| !longer.iter().any(|other| other != &fold(&name.name) && mentions(other, &name.name)));
        if about.is_empty() {
            about.extend(read.about);
        }
        let days = dates(&line);
        let date = days.iter().find(|day| !day.is_empty()).cloned().unwrap_or_default();
        let mut said: Vec<(&'static str, String, String)> = Vec::new();
        if let Some(found) = CHECKBOX.captures(&line) {
            said.push(("task", if &found[1] == " " { "open" } else { "done" }.into(), String::new()));
        }
        if read.outcomes && DECIDED.is_match(&line) {
            said.push(("decision", String::new(), String::new()));
        }
        if read.outcomes && let Some(mut who) = promised(&line) {
            // Somebody else's "I will" is nobody Mercury can name.
            if !read.own && (who == "me" || who == "us") {
                who.clear();
            }
            said.push(("promise", String::new(), who));
        }
        let money = amounts(&line);
        said.extend(money.into_iter().map(|value| ("amount", value, String::new())));
        said.extend(days.into_iter().map(|value| ("date", value, String::new())));
        let role = ROLE.captures(&line).filter(|found| !denied(&found["role"])).map(|found| (trimmed(&found["name"]), found["role"].to_string()));
        if let Some(kind) = read.slot {
            said.push((kind, String::new(), String::new()));
        }
        let link = LINK.find(&line).map(|found| found.as_str().trim_end_matches(['.', ',']).to_string());
        if let Some(link) = link
            && !about.is_empty()
        {
            said.push(("link", link, String::new()));
        }
        let mut add = |kind, about: Option<&Name>, value: &str, speaker: &str| {
            out.push(Found { kind, about: about.cloned(), text: line.clone(), value: value.into(), date: date.clone(),
                speaker: speaker.into(), start, end });
        };
        let mut held = false;
        if let Some((who, role)) = role
            && let Some(name) = known.iter().find(|name| fold(&name.name) == fold(&who))
        {
            add("role", Some(name), &role, "");
            held = about.len() == 1 && fold(&about[0].name) == fold(&who);
        }
        if said.is_empty() && !held && !about.is_empty() {
            said.push(("mention", String::new(), String::new()));
        }
        for (kind, value, speaker) in &said {
            if about.is_empty() {
                add(kind, None, value, speaker);
            }
            for name in &about {
                add(kind, Some(name), value, speaker);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_amounts_are_read_in_english_and_french() {
        let days = dates("On 14 March 2026, le 1er mars, March 3rd and 2027-01-05, 25/12/2026 and 03/04/2026.");
        assert_eq!(days, ["2026-03-14", "--03-01", "--03-03", "2027-01-05", "2026-12-25", ""]);
        let money = amounts("$1,200.50 or 40 euros, 1 200 €, 3k EUR, CHF 2.500, £7 and 12 %.");
        assert_eq!(money, ["1200.5 USD", "40 EUR", "1200 EUR", "3000 EUR", "2500 CHF", "7 GBP"]);
        assert!(dates("31 February 2026").is_empty());
    }

    #[test]
    fn a_very_long_note_is_read_in_under_a_second() {
        let text = "mosswhale line\n".repeat(70_000);
        let from = std::time::Instant::now();
        assert_eq!(readable(&text).len(), 70_000);
        // Well under a second on its own. The room is for a test machine busy with other work; counting
        // the lines again from the start for every sentence takes far longer than this.
        assert!(from.elapsed().as_secs() < 5, "{:?}", from.elapsed());
    }

    #[test]
    fn names_are_read_from_the_way_they_are_written() {
        let found = names("Claire Dubois is the CFO of Acme. Project Falcon starts soon. Call Mme Perrin at Globex Ltd.");
        let found: Vec<(&str, &str)> = found.iter().map(|n| (n.kind, n.name.as_str())).collect();
        assert_eq!(found, [("person", "Claire Dubois"), ("company", "Acme"), ("project", "Falcon"), ("company", "Globex Ltd"),
            ("person", "Perrin")]);
        assert!(names("The Gold plan is our best offer. The project manager is away.").is_empty());
    }
}
