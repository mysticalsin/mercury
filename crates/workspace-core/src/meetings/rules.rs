//! The words the fixed rules know, one table for each language, and the day a phrase names.

use chrono::{Datelike, Duration, NaiveDate};

/// What a label before a colon says about the rest of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Attendees,
    Decision,
    Action,
    Risk,
    Question,
}

struct Language {
    labels: &'static [(&'static str, Kind)],
    /// Said anywhere in a line.
    decided: &'static [&'static str],
    acting: &'static [&'static str],
    risky: &'static [&'static str],
    /// Between who does it and what is done.
    will: &'static [&'static str],
    /// A subject that names nobody.
    pronouns: &'static [&'static str],
    /// Monday first.
    weekdays: [&'static str; 7],
    months: [&'static str; 12],
    /// Words that put a day after them.
    before: &'static [&'static str],
    tomorrow: &'static str,
    this_week: &'static str,
    next_week: &'static str,
}

/// Another language is another entry here.
static LANGUAGES: &[Language] = &[
    Language {
        labels: &[
            ("attendees", Kind::Attendees),
            ("participants", Kind::Attendees),
            ("decision", Kind::Decision),
            ("agreed", Kind::Decision),
            ("approved", Kind::Decision),
            ("action", Kind::Action),
            ("todo", Kind::Action),
            ("next step", Kind::Action),
            ("risk", Kind::Risk),
            ("blocker", Kind::Risk),
            ("question", Kind::Question),
            ("open question", Kind::Question),
        ],
        decided: &["we decided to ", "agreed to "],
        acting: &[" will send ", " will prepare ", " will review ", " to follow up "],
        risky: &["risk of ", "blocked by "],
        will: &[" will "],
        pronouns: &["I", "We", "You", "They", "He", "She", "It"],
        weekdays: ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"],
        months: [
            "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november",
            "december",
        ],
        before: &["by", "before", "until"],
        tomorrow: "tomorrow",
        this_week: "this week",
        next_week: "next week",
    },
    Language {
        labels: &[
            ("présents", Kind::Attendees),
            ("décision", Kind::Decision),
            ("decidé", Kind::Decision),
            ("décidé", Kind::Decision),
            ("validé", Kind::Decision),
            ("à faire", Kind::Action),
            ("prochaine étape", Kind::Action),
            ("risque", Kind::Risk),
            ("blocage", Kind::Risk),
            ("question ouverte", Kind::Question),
        ],
        decided: &["on a décidé", "nous avons décidé", "il a été décidé", "on est d'accord pour"],
        acting: &[
            " va envoyer ", " va préparer ", " va relire ", " va réserver ", " enverra ", " préparera ", " relira ",
            " doit envoyer ", " doit préparer ", " se charge de ",
        ],
        risky: &["risque de ", "bloqué par ", "bloquée par "],
        will: &[" va ", " doit ", " enverra ", " préparera ", " relira ", " se charge "],
        pronouns: &["Je", "Nous", "Vous", "Tu", "Il", "Elle", "Ils", "Elles", "On", "Ça", "Cela", "Quelqu'un"],
        weekdays: ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"],
        months: [
            "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre",
            "décembre",
        ],
        before: &["avant", "d'ici", "pour"],
        tomorrow: "demain",
        this_week: "cette semaine",
        next_week: "la semaine prochaine",
    },
];

/// Lower case, with one kind of apostrophe.
pub(super) fn lower(text: &str) -> String {
    text.to_lowercase().replace('’', "'")
}

/// The label a line starts with and what follows it.
pub(super) fn label(line: &str) -> Option<(Kind, &str)> {
    let (key, rest) = line.split_once(':')?;
    let key = lower(key.trim());
    let kind = LANGUAGES.iter().flat_map(|l| l.labels).find(|(word, _)| *word == key)?.1;
    Some((kind, rest.trim()))
}

/// Whether the line begins with a label of a decision, an action or a risk.
pub(super) fn labelled_at(text: &str) -> bool {
    matches!(label(text), Some((kind, _)) if kind != Kind::Attendees)
}

fn says(line: &str, pick: fn(&Language) -> &'static [&'static str]) -> bool {
    let line = lower(line);
    LANGUAGES.iter().flat_map(pick).any(|phrase| line.contains(phrase))
}

pub(super) fn decided(line: &str) -> bool {
    says(line, |l| l.decided)
}

pub(super) fn acting(line: &str) -> bool {
    says(line, |l| l.acting)
}

pub(super) fn risky(line: &str) -> bool {
    says(line, |l| l.risky)
}

/// Who does it, from "Marc will send" or "Marc va envoyer".
pub(super) fn owner(text: &str) -> Option<String> {
    let at = LANGUAGES.iter().flat_map(|l| l.will).filter_map(|word| text.find(word)).min()?;
    let head = &text[..at];
    // "The plan is: Marc will" names Marc. A pronoun names nobody.
    let candidate = head.rsplit([':', '.', ',']).next().unwrap_or(head).trim();
    let named = !candidate.is_empty()
        && !LANGUAGES.iter().any(|l| l.pronouns.contains(&candidate))
        && candidate.split_whitespace().count() <= 2
        && candidate.chars().next().is_some_and(char::is_uppercase);
    named.then(|| candidate.to_string())
}

/// A day as it was said.
enum When {
    Tomorrow,
    Week(u32),
    Weekday(u32),
    Day { day: u32, month: Option<u32> },
}

fn words(text: &str) -> Vec<String> {
    let text = lower(text);
    text.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(String::from).collect()
}

/// `15`, `15th`, `1er`.
fn number(word: &str) -> Option<(u32, bool)> {
    let digits = word.len() - word.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (number, ending) = word.split_at(digits);
    let ordinal = ["st", "nd", "rd", "th", "er"].contains(&ending);
    let day = number.parse().ok().filter(|day| (1..=31).contains(day))?;
    (ordinal || ending.is_empty()).then_some((day, ordinal))
}

fn find(words: &[String]) -> Option<(usize, usize, When)> {
    let at = |i: usize| words.get(i).map(String::as_str).unwrap_or_default();
    for language in LANGUAGES {
        let phrase = |i: usize, phrase: &str| {
            let parts: Vec<&str> = phrase.split(' ').collect();
            parts.iter().enumerate().all(|(n, part)| at(i + n) == *part).then_some(parts.len())
        };
        let month = |word: &str| language.months.iter().position(|m| *m == word).map(|m| m as u32 + 1);
        for i in 0..words.len() {
            if let Some(n) = phrase(i, language.next_week) {
                return Some((i, i + n, When::Week(1)));
            }
            if let Some(n) = phrase(i, language.this_week) {
                return Some((i, i + n, When::Week(0)));
            }
            if !language.before.contains(&at(i)) {
                continue;
            }
            if at(i + 1) == language.tomorrow {
                return Some((i, i + 2, When::Tomorrow));
            }
            let article = matches!(at(i + 1), "the" | "le");
            let next = i + 1 + usize::from(article);
            if let Some(day) = language.weekdays.iter().position(|d| *d == at(next)) {
                return Some((i, next + 1, When::Weekday(day as u32)));
            }
            if let Some((day, ordinal)) = number(at(next)) {
                let month = month(at(next + 1));
                // "pour 15 personnes" is a count. A day has an article, an ending or a month.
                if article || ordinal || month.is_some() {
                    return Some((i, next + 1 + usize::from(month.is_some()), When::Day { day, month }));
                }
            }
            if let (Some(month), Some((day, _))) = (month(at(next)), number(at(next + 1))) {
                return Some((i, next + 2, When::Day { day, month: Some(month) }));
            }
        }
    }
    None
}

/// The words of a line that say by when, such as "by friday" or "avant le 15".
pub(super) fn due_phrase(text: &str) -> Option<String> {
    let words = words(text);
    let (from, to, _) = find(&words)?;
    Some(words[from..to].join(" "))
}

/// The day a phrase means, counted from the day of the meeting.
pub(super) fn day_of(phrase: &str, meeting: NaiveDate) -> Option<NaiveDate> {
    let today = meeting.weekday().num_days_from_monday();
    let ahead = |days: u32| meeting.checked_add_signed(Duration::days(i64::from(days)));
    match find(&words(phrase))?.2 {
        When::Tomorrow => ahead(1),
        // The Friday of that week, and never a day that has passed.
        When::Week(weeks) => ahead((weeks * 7 + 4).saturating_sub(today)),
        When::Weekday(day) => ahead((day + 6 - today) % 7 + 1),
        When::Day { day, month } => (0..48).find_map(|later| {
            let months = meeting.year() * 12 + meeting.month0() as i32 + later;
            let (year, at) = (months.div_euclid(12), months.rem_euclid(12) as u32 + 1);
            let found = NaiveDate::from_ymd_opt(year, at, day)?;
            (month.is_none_or(|wanted| wanted == at) && found > meeting).then_some(found)
        }),
    }
}
