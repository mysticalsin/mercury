//! Conservative comparison of explicit account fields and complete note lines.
//!
//! No model and no guessing from similar company names. Missing units, different currencies,
//! duplicate facts and more than one mismatch all need human editing.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use chrono::NaiveDate;
use regex::{Captures, Regex};

pub const FIELDS: [&str; 5] = ["Discount", "Renewal date", "Budget", "Deal value", "Deal stage"];

/// Patterns match a complete line. Case is ignored.
fn pattern(text: &str) -> Regex {
    Regex::new(&format!("^(?i:{text})$")).expect("headline pattern")
}

static FACT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?i:(discount|renewal date|budget|deal value|deal stage)[^\S\n]*(?:is[^\S\n]+|:[^\S\n]*)(.+))")
        .expect("fact")
});
static MONEY: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"([$£€])((?:\d{1,15}|\d{1,3}(?:,\d{3}){1,4})(?:\.\d{1,2})?)"));
static PERCENT: LazyLock<Regex> = LazyLock::new(|| pattern(r"(\d{1,3}(?:\.\d{1,3})?)%"));
static STAGE: LazyLock<Regex> = LazyLock::new(|| pattern(r"[a-z]+(?:[ -][a-z]+){0,3}"));
static UNSURE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:not|or|and|maybe|was|if|now|previously|unknown)\b").expect("unsure")
});
static OFF: LazyLock<Regex> = LazyLock::new(|| pattern(r"gets (\d{1,3}(?:\.\d{1,3})?%) off"));
static RENEW: LazyLock<Regex> = LazyLock::new(|| pattern(r"renews (?:on )?(\d{4}-\d\d-\d\d)"));

/// One stated value. Two facts agree when `unit` and `normalized` are equal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub label: &'static str,
    pub value: String,
    pub unit: String,
    normalized: String,
    start: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    pub field: &'static str,
    pub old: String,
    pub new: String,
    pub line: String,
    pub corrected: String,
    /// Byte offset of `line` in the note.
    pub offset: usize,
}

impl Difference {
    pub fn replace(&self, text: &str) -> String {
        format!("{}{}{}", &text[..self.offset], self.corrected, &text[self.offset + self.line.len()..])
    }
}

/// `1,200.50` and `1200.5` are the same number.
fn number(text: &str) -> String {
    let digits = text.replace(',', "");
    let (whole, part) = digits.split_once('.').unwrap_or((&digits, ""));
    format!("{}.{}", whole.trim_start_matches('0'), part.trim_end_matches('0'))
}

fn label(found: &Captures) -> &'static str {
    FIELDS.into_iter().find(|f| f.eq_ignore_ascii_case(&found[1])).expect("a listed field")
}

fn parse(line: &str, prose: bool) -> Option<Fact> {
    let (label, raw) = if let Some(found) = FACT.captures(line).filter(|f| f[0].len() == line.len()) {
        (label(&found), found.get(2)?)
    } else {
        let phrase = |pattern: &Regex, label| Some((label, pattern.captures(line).filter(|_| prose)?.get(1)?));
        phrase(&OFF, "Discount").or_else(|| phrase(&RENEW, "Renewal date"))?
    };
    let (start, raw) = (raw.start(), raw.as_str());
    let fact = |unit: &str, normalized: String| {
        Some(Fact { label, value: raw.into(), unit: unit.into(), normalized, start })
    };
    match label {
        "Discount" => {
            let amount = PERCENT.captures(raw)?;
            let within = amount[1].parse::<f64>().is_ok_and(|value| value <= 100.0);
            within.then(|| fact("%", number(&amount[1])))?
        }
        "Budget" | "Deal value" => {
            let amount = MONEY.captures(raw)?;
            fact(&amount[1], number(&amount[2]))
        }
        "Renewal date" => {
            let digits = raw.len() == 10;
            digits.then(|| NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok())??;
            fact("date", raw.into())
        }
        _ => {
            let clear = STAGE.is_match(raw) && !UNSURE.is_match(raw);
            clear.then(|| fact("stage", raw.to_lowercase()))?
        }
    }
}

/// The unambiguous facts of an account page, one per field.
pub fn account_fields(text: &str) -> HashMap<&'static str, Fact> {
    let mut found: HashMap<&'static str, Option<Fact>> = HashMap::new();
    for line in text.lines() {
        let raw = line.trim();
        let raw = raw.strip_suffix('.').unwrap_or(raw);
        if let Some(fact) = parse(raw, false) {
            let repeated = found.contains_key(fact.label);
            found.insert(fact.label, (!repeated).then_some(fact));
        } else if let Some(unclear) = FACT.captures(raw) {
            // A second line with an unclear value prevents replacement too.
            found.insert(label(&unclear), None);
        }
    }
    found.into_iter().filter_map(|(label, fact)| Some((label, fact?))).collect()
}

/// The account id and replacement for exactly one unambiguous difference.
///
/// The caller supplies unique lowercase company names with their fields, already access filtered.
pub fn compare(
    text: &str,
    companies: &HashMap<String, (String, HashMap<&'static str, Fact>)>,
) -> Option<(String, Difference)> {
    let (mut matches, mut seen, mut offset) = (vec![], HashSet::new(), 0);
    for full in text.split_inclusive('\n') {
        let line = full.trim();
        let start = offset + full.len() - full.trim_start().len();
        offset += full.len();
        if line.chars().count() > 360 {
            continue;
        }
        for (at, _) in line.match_indices(char::is_whitespace) {
            let rest = line[at..].trim_start();
            let company = line[..at].to_lowercase();
            let company = company.strip_suffix("'s").unwrap_or(&company);
            let company = company.strip_suffix("’s").unwrap_or(company);
            let Some((id, fields)) = companies.get(company) else { continue };
            let Some(note) = parse(rest.strip_suffix('.').unwrap_or(rest), true) else { continue };
            if !seen.insert((id.clone(), note.label)) {
                return None;
            }
            let Some(fact) = fields.get(note.label) else { continue };
            if fact.unit == note.unit && fact.normalized != note.normalized {
                let from = line.len() - rest.len() + note.start;
                let corrected = format!("{}{}{}", &line[..from], fact.value, &line[from + note.value.len()..]);
                matches.push((id.clone(), Difference {
                    field: note.label,
                    old: note.value,
                    new: fact.value.clone(),
                    line: line.into(),
                    corrected,
                    offset: start,
                }));
            }
        }
    }
    if matches.len() == 1 { matches.pop() } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compared(note: &str, facts: &str) -> Option<(String, Difference)> {
        let companies = HashMap::from([("cedar books".to_string(), ("id".to_string(), account_fields(facts)))]);
        compare(note, &companies)
    }

    #[test]
    fn supported_fields_keep_punctuation_and_other_sentences() {
        for (before, field, after) in [
            ("gets 10% off", "Discount: 12%", "gets 12% off"),
            ("renews on 2030-08-01", "Renewal date: 2030-08-02", "renews on 2030-08-02"),
            ("budget is £1,500", "Budget: £2,300", "budget is £2,300"),
            ("deal stage: Qualified", "Deal stage: Closed won", "deal stage: Closed won"),
            ("deal value is $3,200.10", "Deal value: $2,900", "deal value is $2,900"),
        ] {
            let (start, end) = ("Workshop.\n  Cedar Books ", ".  \nCheck next month.");
            let note = format!("{start}{before}{end}");
            let (id, change) = compared(&note, field).unwrap();
            assert_eq!(id, "id");
            assert_eq!(change.replace(&note), format!("{start}{after}{end}"));
            assert_eq!(change.field, field.split(':').next().unwrap());
        }
        assert!(compared("Cedar Books’s budget: $30", "Budget: $40").is_some());
    }

    #[test]
    fn skips_ambiguous_unqualified_equal_or_wrong_entity() {
        for (line, facts) in [
            ("Cedar Books budget: $300", "Budget: €500"),
            ("Cedar Books budget: 300", "Budget: $500"),
            ("Cedar Books deal value: $1,000.0", "Deal value: $1000"),
            ("Cedar Books deal stage: Lost or active", "Deal stage: Qualified"),
            ("Cedar Books renews 2030-02-28", "Renewal date: 2031-02-29"),
            ("Other Cedar Books gets 20% off.", "Discount: 10%"),
            ("If Cedar Books gets 20% off.", "Discount: 10%"),
            ("Cedar Books gets 20% off for two years.", "Discount: 10%"),
            ("Cedar Books gets 20% off.", "Discount: 15%\nDiscount: 10%"),
            ("Cedar Books gets 20% off.", "Discount: 150%"),
            ("Cedar Books gets 20% off.\nCedar Books discount: 15%", "Discount: 10%"),
            ("Cedar Books gets 20% off.\nCedar Books budget: $40", "Discount: 10%\nBudget: $60"),
        ] {
            assert_eq!(compared(line, facts), None, "{line}");
        }
    }
}
