//! The words the fixed rules know, one table for each language, and the day a phrase names.

use chrono::{Datelike, Duration, NaiveDate};

use crate::transcript::speaker_of;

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
    /// Said anywhere in a sentence.
    decided: &'static [&'static str],
    acting: &'static [&'static str],
    risky: &'static [&'static str],
    /// Leaves the question before it for later.
    open: &'static [&'static str],
    /// Announces a decision, which comes right after it.
    deciding: &'static [&'static str],
    /// Right before the words of a decision, these make it a thought.
    unsure: &'static [&'static str],
    /// Between who does it and what is done.
    will: &'static [&'static str],
    /// The same as single words. One of `doing` after it is something to do.
    helpers: &'static [&'static str],
    between: &'static [&'static str],
    doing: &'static [&'static str],
    /// A subject that names nobody. The first one is the speaker.
    pronouns: &'static [&'static str],
    /// A subject that does nothing by itself.
    things: &'static [&'static str],
    /// Before the first comma these only answer or greet. A sentence of `polite` says nothing else.
    openers: &'static [&'static str],
    polite: &'static [&'static str],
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
        decided: &[
            "we decided", "we have decided", "we've decided", "agreed to ", "agreed that ", "let's go with ", "let us go with ",
            "we go with ", "we will go with ", "we'll go with ", "we are going with ", "we're going with ",
        ],
        acting: &[" will send ", " will prepare ", " will review ", " to follow up "],
        risky: &["risk of ", "blocked by "],
        open: &["leave that open", "leave it open", "leave this open", "stays open", "still open", "decide that later", "decide later"],
        deciding: &["let us decide", "let's decide", "it is decided", "it's decided"],
        unsure: &["if", "whether", "should", "could", "maybe", "perhaps", "when", "unless", "once", "think", "suggest", "propose", "say"],
        will: &[" will ", "'ll "],
        helpers: &["will"],
        between: &["also", "then", "just", "quickly", "personally", "certainly", "definitely", "gladly", "immediately", "still"],
        doing: &[
            "send", "prepare", "review", "call", "write", "sign", "book", "check", "ask", "share", "update", "draft", "order", "schedule",
            "finish", "create", "contact", "email", "mail", "invite", "organize", "organise", "arrange", "deliver", "confirm", "present",
            "submit", "pay", "buy", "bring", "collect", "translate", "publish", "upload", "fix", "test", "train", "report", "remind",
            "follow up", "talk to", "speak to", "speak with", "look into", "find out", "make sure", "take care", "set up", "get back",
            "come back", "reach out",
        ],
        pronouns: &["I", "We", "You", "They", "He", "She", "It"],
        things: &["it", "that", "this", "there", "which", "what", "who", "everything", "nothing"],
        openers: &[
            "great", "good", "okay", "ok", "yes", "yeah", "sure", "perfect", "fine", "right", "alright", "all right", "agreed", "so",
            "well", "now", "exactly", "of course", "no problem", "question", "good question", "one question", "one more question",
            "another question",
        ],
        polite: &[
            "good morning", "good afternoon", "good evening", "hello", "welcome", "thank you", "thanks", "goodbye", "good bye", "bye",
            "see you", "hear me", "how are you", "nice to meet",
        ],
        weekdays: ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"],
        months: [
            "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november",
            "december",
        ],
        before: &["by", "before", "until", "on"],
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
        decided: &[
            "on a décidé", "nous avons décidé", "il a été décidé", "on est d'accord pour", "on part sur ", "nous partons sur ",
            "on a choisi", "nous avons choisi",
        ],
        acting: &[
            " va envoyer ", " va préparer ", " va relire ", " va réserver ", " enverra ", " préparera ", " relira ",
            " doit envoyer ", " doit préparer ", " se charge de ",
        ],
        risky: &["risque de ", "bloqué par ", "bloquée par "],
        open: &["laisse ça ouvert", "laisse ouvert", "laissons ça ouvert", "reste ouvert", "verra plus tard", "décidera plus tard"],
        deciding: &["décidons", "c'est décidé"],
        unsure: &["si", "quand", "peut-être", "pense", "propose", "qu'on"],
        will: &[" va ", " doit ", " enverra ", " préparera ", " relira ", " se charge ", " vais ", " dois "],
        helpers: &["va", "vais", "vas", "allons", "allez", "vont", "doit", "dois", "devons", "devez", "doivent"],
        between: &["aussi", "donc", "juste", "vite", "le", "la", "les", "lui", "leur", "te", "vous", "nous", "en"],
        doing: &[
            "envoyer", "préparer", "relire", "réserver", "appeler", "rappeler", "écrire", "signer", "vérifier", "demander", "partager",
            "organiser", "confirmer", "planifier", "contacter", "terminer", "finir", "commander", "payer", "livrer", "rédiger",
            "présenter", "corriger", "traduire", "acheter", "inviter", "valider", "transmettre", "faire suivre", "mettre à jour",
            "prendre contact",
        ],
        pronouns: &["Je", "Nous", "Vous", "Tu", "Il", "Elle", "Ils", "Elles", "On", "Ça", "Cela", "Quelqu'un"],
        things: &["ça", "cela", "ceci", "qui", "tout", "rien"],
        openers: &[
            "d'accord", "parfait", "super", "très bien", "bien", "bon", "oui", "ok", "donc", "alors", "bien sûr", "entendu", "voilà",
            "question", "bonne question", "une question", "encore une question", "une autre question",
        ],
        polite: &["bonjour", "bonsoir", "salut", "bienvenue", "merci", "au revoir", "à bientôt", "m'entendez", "ça va"],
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

/// The sentences of a text. "Mr. Smith" and "12.30" stay in one.
pub(super) fn sentences(text: &str) -> Vec<&str> {
    let short = ["mr", "mrs", "ms", "dr", "st", "m", "mme", "vs", "etc"];
    let mut found = Vec::new();
    let mut from = 0;
    for (at, end) in text.char_indices().filter(|(_, c)| matches!(c, '.' | '!' | '?' | '…')) {
        let next = at + end.len_utf8();
        let word = lower(text[from..at].rsplit(char::is_whitespace).next().unwrap_or_default());
        if text[next..].starts_with(char::is_whitespace) && !short.contains(&word.as_str()) {
            found.push(text[from..next].trim());
            from = next;
        }
    }
    found.push(text[from..].trim());
    found.retain(|part| !part.is_empty());
    found
}

fn says(line: &str, pick: fn(&Language) -> &'static [&'static str]) -> bool {
    let line = lower(line);
    LANGUAGES.iter().flat_map(pick).any(|phrase| line.contains(phrase))
}

/// What a sentence says was decided. A question, a condition or an opinion decides nothing.
pub(super) fn decided(sentence: &str) -> bool {
    let said = lower(sentence);
    let sure = |l: &Language, before: &str| {
        let word = before.split_whitespace().next_back().unwrap_or_default();
        !l.unsure.contains(&word.trim_matches(|c: char| !c.is_alphanumeric()))
    };
    LANGUAGES.iter().any(|l| l.decided.iter().flat_map(|phrase| said.match_indices(phrase)).any(|(at, _)| sure(l, &said[..at])))
}

/// A sentence that only announces a decision, with what follows in the same breath.
pub(super) fn deciding(sentence: &str) -> Option<&str> {
    let said = sentence.replace('’', "'");
    // The capitals of both languages take as many bytes as their small letters.
    let small = said.to_lowercase();
    let after = LANGUAGES.iter().flat_map(|l| l.deciding).find_map(|phrase| Some(small.find(phrase)? + phrase.len()))?;
    let skipped = said[..after].chars().count();
    let from = sentence.char_indices().nth(skipped).map_or(sentence.len(), |(at, _)| at);
    let rest = &sentence[from..];
    // "Let us decide on Friday" decides nothing yet.
    let ends = [',', '.', ':', ';', '!', '…'];
    (rest.is_empty() || rest.starts_with(ends)).then(|| rest.trim_start_matches(ends).trim())
}

/// Whether somebody is to do something: "Ana will also call", "I'll send", "je vais lui écrire".
pub(super) fn acting(sentence: &str) -> bool {
    if says(sentence, |l| l.acting) {
        return true;
    }
    let words: Vec<&str> = sentence.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric())).collect();
    let small: Vec<String> = words.iter().map(|word| lower(word)).collect();
    let at = |i: usize| small.get(i).map(String::as_str).unwrap_or_default();
    LANGUAGES.iter().any(|l| {
        (0..words.len()).any(|i| {
            let who = match at(i).strip_suffix("'ll") {
                Some(who) => (who.to_string(), words[i]),
                None if i > 0 && l.helpers.contains(&at(i)) => (at(i - 1).to_string(), words[i - 1]),
                None => return false,
            };
            let somebody = l.pronouns.iter().any(|p| lower(p) == who.0) || who.1.starts_with(char::is_uppercase);
            if !somebody || l.things.contains(&who.0.as_str()) {
                return false;
            }
            let from = (i + 1..words.len()).find(|n| !l.between.contains(&at(*n))).unwrap_or(words.len());
            // "l'appeler" is to call somebody.
            let verb = |i: usize| at(i).split_once('\'').map_or(at(i), |(_, verb)| verb);
            l.doing.iter().any(|act| act.split(' ').enumerate().all(|(n, part)| if n == 0 { verb(from) } else { at(from + n) } == part))
        })
    })
}

/// Whether the question before it stays open.
pub(super) fn left_open(sentence: &str) -> bool {
    says(sentence, |l| l.open)
}

/// Greetings and thanks.
pub(super) fn polite(sentence: &str) -> bool {
    says(sentence, |l| l.polite)
}

/// A sentence without the "Great," or "Good morning Ana," before what it says.
pub(super) fn bare(sentence: &str) -> String {
    let mut rest = sentence.trim();
    while let Some((first, after)) = rest.split_once(',') {
        let first = first.trim();
        let small = lower(first);
        let opens = LANGUAGES.iter().any(|l| l.openers.contains(&small.as_str()));
        if !(opens || (polite(first) && first.split_whitespace().count() <= 4)) || after.trim().is_empty() {
            break;
        }
        rest = after.trim();
    }
    let mut letters = rest.chars();
    letters.next().map(|first| first.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
}

pub(super) fn risky(line: &str) -> bool {
    says(line, |l| l.risky)
}

/// Whether whoever speaks takes it on: "I will", "we'll", "je vais".
pub(super) fn promises(sentence: &str) -> bool {
    let said = format!(" {}", lower(sentence));
    [" i will ", " i'll ", " we will ", " we'll ", " je vais ", " nous allons "].iter().any(|words| said.contains(words))
}

/// Who does it, from "Marc will send", "Marc va envoyer" or "Marc: I will send".
pub(super) fn owner(text: &str) -> Option<String> {
    let text = &text.replace('’', "'");
    let at = LANGUAGES.iter().flat_map(|l| l.will).filter_map(|word| text.find(word)).min()?;
    let head = &text[..at];
    // "The plan is: Marc will" names Marc. A pronoun names nobody.
    let candidate = head.rsplit([':', '.', ',']).next().unwrap_or(head).trim();
    if LANGUAGES.iter().any(|l| l.pronouns[0] == candidate) {
        return speaker_of(text).0.filter(|who| !["You", "Others"].contains(who) && !who.starts_with("Speaker ")).map(String::from);
    }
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
