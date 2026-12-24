//! Typed action input. Text is trimmed, and a refusal names the field it is about.

use std::ops::Deref;

use serde::de::{DeserializeOwned, Deserializer, Error as _};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result, valid};

/// A parsed value costs many times its size in the text, so a request may hold only so many.
const MOST_VALUES: usize = 100_000;

/// Whether JSON text holds no more lists, objects and items than a request may. Looked at before
/// it is parsed.
pub fn few_enough(json: &[u8]) -> bool {
    let (mut count, mut quoted, mut escaped) = (0_usize, false, false);
    for &byte in json {
        if quoted {
            quoted = escaped || byte != b'"';
            escaped = !escaped && byte == b'\\';
        } else {
            quoted = byte == b'"';
            count += usize::from(matches!(byte, b',' | b'[' | b'{'));
        }
    }
    count <= MOST_VALUES
}

/// Trimmed text of `MIN` to `MAX` characters.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct Text<const MIN: usize, const MAX: usize>(String);

/// Trimmed text of any length.
pub type Line = Text<0, { usize::MAX }>;

impl<const MIN: usize, const MAX: usize> Text<MIN, MAX> {
    pub fn new(value: &str) -> Self {
        Self(value.trim().into())
    }
    pub fn into_string(self) -> String {
        self.0
    }
}

impl<const MIN: usize, const MAX: usize> Deref for Text<MIN, MAX> {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl<'de, const MIN: usize, const MAX: usize> Deserialize<'de> for Text<MIN, MAX> {
    fn deserialize<D: Deserializer<'de>>(source: D) -> std::result::Result<Self, D::Error> {
        let text = String::deserialize(source)?.trim().to_string();
        length(&text, MIN, MAX).map_err(D::Error::custom)?;
        Ok(Self(text))
    }
}

/// Text up to `MAX` characters, kept exactly as it was sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Raw<const MAX: usize>(pub String);

impl<'de, const MAX: usize> Deserialize<'de> for Raw<MAX> {
    fn deserialize<D: Deserializer<'de>>(source: D) -> std::result::Result<Self, D::Error> {
        let text = String::deserialize(source)?;
        length(&text, 0, MAX).map_err(D::Error::custom)?;
        Ok(Self(text))
    }
}

/// A whole number from `MIN` to `MAX`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Whole<const MIN: i64, const MAX: i64>(pub i64);

impl<'de, const MIN: i64, const MAX: i64> Deserialize<'de> for Whole<MIN, MAX> {
    fn deserialize<D: Deserializer<'de>>(source: D) -> std::result::Result<Self, D::Error> {
        let number = i64::deserialize(source)?;
        within(number, MIN, MAX).map_err(D::Error::custom)?;
        Ok(Self(number))
    }
}

/// A list of at most `MAX` items.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct List<T, const MIN: usize, const MAX: usize>(pub Vec<T>);

impl<T, const MIN: usize, const MAX: usize> Default for List<T, MIN, MAX> {
    fn default() -> Self {
        Self(vec![])
    }
}

impl<'de, T: Deserialize<'de>, const MIN: usize, const MAX: usize> Deserialize<'de> for List<T, MIN, MAX> {
    fn deserialize<D: Deserializer<'de>>(source: D) -> std::result::Result<Self, D::Error> {
        let items = Vec::deserialize(source)?;
        size("List", items.len(), MIN, MAX).map_err(D::Error::custom)?;
        Ok(Self(items))
    }
}

pub type Id = Text<1, 64>;
pub type Version = Whole<1, { i64::MAX }>;

/// The record a person edits, at the version they saw.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub id: Id,
    pub version: Version,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub id: Id,
}

type Check = std::result::Result<(), String>;

fn plural(count: usize, unit: &str) -> String {
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

pub(crate) fn length(text: &str, min: usize, max: usize) -> Check {
    let count = text.chars().count();
    if count < min {
        return Err(format!("String should have at least {}", plural(min, "character")));
    }
    if count > max {
        return Err(format!("String should have at most {}", plural(max, "character")));
    }
    Ok(())
}

pub(crate) fn within(number: i64, min: i64, max: i64) -> Check {
    if number < min {
        return Err(format!("Input should be greater than or equal to {min}"));
    }
    if number > max {
        return Err(format!("Input should be less than or equal to {max}"));
    }
    Ok(())
}

pub(crate) fn size(what: &str, count: usize, min: usize, max: usize) -> Check {
    if count < min {
        return Err(format!("{what} should have at least {} after validation, not {count}", plural(min, "item")));
    }
    if count > max {
        return Err(format!("{what} should have at most {} after validation, not {count}", plural(max, "item")));
    }
    Ok(())
}

/// `words` as a person lists them: `a, b or c`.
pub(crate) fn expected(words: &[String]) -> String {
    match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("Input should be {} or {last}", rest.join(", ")),
        _ => format!("Input should be {}", words.join("")),
    }
}

pub(crate) fn choice(options: &[&str]) -> String {
    expected(&options.iter().map(|o| format!("'{o}'")).collect::<Vec<_>>())
}

/// 422 for one named field, for example `Name: Field required`.
pub fn refuse(field: &str, why: &str) -> Error {
    let words: String = field.chars().map(|c| if matches!(c, '.' | '[' | ']' | '_') { ' ' } else { c }).collect();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let mut letters = words.chars();
    let label: String = letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default();
    Error::new(422, if label.is_empty() { why.to_string() } else { format!("{label}: {why}") })
}

fn ticked(message: &str) -> Vec<&str> {
    message.split('`').skip(1).step_by(2).collect()
}

fn explain(message: &str) -> (Option<String>, String) {
    let names = ticked(message);
    let named = |why: &str| (names.first().map(|n| n.to_string()), why.to_string());
    if message.starts_with("missing field") {
        return named("Field required");
    }
    if message.starts_with("unknown field") {
        return named("Extra inputs are not permitted");
    }
    if message.starts_with("unknown variant") {
        return (None, choice(&names[1..]));
    }
    if message.starts_with("invalid type") || message.starts_with("invalid value") {
        let wanted = message.rsplit("expected ").next().unwrap_or("");
        let kind = match wanted {
            "a string" | "a borrowed string" => "string",
            "a boolean" => "boolean",
            "a sequence" => "list",
            "a map" => "dictionary",
            w if w.starts_with(['i', 'u']) => "integer",
            _ => "value",
        };
        return (None, format!("Input should be a valid {kind}"));
    }
    (None, message.to_string())
}

/// Decode action input. Unknown, missing and out-of-range fields are refused with 422.
pub fn parse<T: DeserializeOwned>(value: Value) -> Result<T> {
    // A list would fill the fields by position.
    valid(!value.is_array(), "Check the required fields and try again.")?;
    serde_path_to_error::deserialize(value).map_err(|error| {
        let (name, why) = explain(&error.inner().to_string());
        let path = error.path().to_string();
        let path = if path == "." { "" } else { &path };
        match name {
            Some(name) if path.rsplit('.').next() != Some(&name) => refuse(&format!("{path}.{name}"), &why),
            _ => refuse(path, &why),
        }
    })
}

/// Visible on one line: no control, separator, bidirectional or other invisible characters.
pub(crate) fn printable(text: &str) -> bool {
    text.chars().all(|c| {
        c == ' '
            || !(c.is_control()
                || c.is_whitespace()
                || matches!(c, '\u{ad}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}'
                    | '\u{890}' | '\u{891}' | '\u{8e2}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}'
                    | '\u{e000}'..='\u{f8ff}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}'
                    | '\u{e0000}'..='\u{e007f}' | '\u{f0000}'..='\u{10ffff}'))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "lowercase")]
    enum Role {
        Member,
        Admin,
        Owner,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Sample {
        name: Text<1, 5>,
        #[serde(default, rename = "topCount")]
        count: Option<Whole<1, 3>>,
        #[serde(default)]
        tags: List<Text<1, 3>, 0, 2>,
        #[serde(default)]
        role: Option<Role>,
    }

    fn why(value: Value) -> String {
        let error = parse::<Sample>(value).unwrap_err();
        assert_eq!(error.status, 422);
        error.message
    }

    #[test]
    fn text_is_trimmed_and_every_refusal_names_its_field() {
        let sample: Sample = parse(json!({"name": "  Sky ", "topCount": 3, "tags": [" a "], "role": "owner"})).unwrap();
        assert_eq!((&*sample.name, sample.count.unwrap().0, &*sample.tags.0[0]), ("Sky", 3, "a"));
        assert!(matches!(sample.role, Some(Role::Owner)));
        assert_eq!(why(json!({"name": "  "})), "Name: String should have at least 1 character");
        assert_eq!(why(json!({"name": "abcdef"})), "Name: String should have at most 5 characters");
        assert_eq!(why(json!({"name": 4})), "Name: Input should be a valid string");
        assert_eq!(why(json!({})), "Name: Field required");
        assert_eq!(why(json!({"name": "a", "extra_part": 1})), "Extra part: Extra inputs are not permitted");
        assert_eq!(why(json!({"name": "a", "topCount": 4})), "Topcount: Input should be less than or equal to 3");
        assert_eq!(why(json!({"name": "a", "topCount": "x"})), "Topcount: Input should be a valid integer");
        assert_eq!(why(json!({"name": "a", "tags": ["a", ""]})), "Tags 1: String should have at least 1 character");
        let role = why(json!({"name": "a", "role": "guest"}));
        assert_eq!(role, "Role: Input should be 'member', 'admin' or 'owner'");
        let many = why(json!({"name": "a", "tags": ["a", "b", "c"]}));
        assert_eq!(many, "Tags: List should have at most 2 items after validation, not 3");
    }

    #[test]
    fn a_list_never_fills_fields_by_position() {
        #[derive(Debug, Default, Deserialize)]
        #[serde(default)]
        struct Named {
            _name: String,
        }
        assert!(parse::<Named>(json!({})).is_ok());
        for other in [json!([]), json!(["a"]), json!(null), json!("a"), json!(4)] {
            assert_eq!(parse::<Named>(other).unwrap_err().status, 422);
        }
    }
}
