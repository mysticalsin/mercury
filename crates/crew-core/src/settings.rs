//! Validated personal, member-specific and administrator preferences.

use std::io::Cursor;
use std::sync::LazyLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Tz;
use image::{ImageFormat, ImageReader};
use regex::Regex;
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::error::{Error, Result, require, stale, valid};
use crate::fields::{choice, expected, length, parse, refuse, size, within};
use crate::module::{Action, Module};
use crate::store::Ctx;
use crate::{updates, web};

pub const PERMISSIONS: &[&str] = &["Read only", "Ask me first", "Just do it"];
pub const EFFORTS: &[&str] = &["Auto", "Low", "Medium", "High"];
const LEVELS: &[&str] = &["Everything", "Needs you", "Nothing"];
const WIDGETS: &[&str] = &[
    "Needs you", "Working now", "Handled", "Site health", "Today", "Schedules", "Brain", "Ask", "Sources", "New files", "Record",
];
pub const LANGUAGES: &[&str] = &[
    "Automatic",
    "English",
    "Spanish",
    "French",
    "German",
    "Portuguese (Brazil)",
    "Italian",
    "Dutch",
    "Japanese",
    "Korean",
    "Chinese (Simplified)",
    "Chinese (Traditional)",
    "Arabic",
    "Hebrew",
    "Hindi",
    "Turkish",
    "Russian",
    "Ukrainian",
    "Polish",
    "Indonesian",
    "Vietnamese",
];

type Checked = std::result::Result<Value, String>;

enum Rule {
    /// Minimum and maximum characters.
    Text(usize, usize),
    Time,
    Key,
    One(&'static [&'static str]),
    Number(&'static [i64]),
    Range(i64, i64),
    Flag,
    Other(fn(&Value) -> Checked),
}

enum Start {
    S(&'static str),
    N(i64),
    B(bool),
    J(fn() -> Value),
}

use Rule::*;
use Start::*;

type Fields = &'static [(&'static str, Rule, Start)];

const PERSONAL: Fields = &[
    ("nickname", Text(0, 60), S("")),
    ("title", Text(0, 80), S("")),
    ("photo", Text(0, 300_000), S("")),
    ("zone", Text(1, 120), S("Automatic")),
    // On a server: the zone of the window the person last used, which "Automatic" then means.
    ("here", Text(0, 120), S("")),
    ("look", One(&["Graphite", "Harbor", "Umber", "Dusk", "Light"]), S("Graphite")),
    ("accent", One(&["Default", "Iris", "Sky", "Lagoon", "Orchid", "Rose", "Steel"]), S("Default")),
    ("icon", One(&["Graphite", "Paper", "Harbor", "Umber", "Dusk", "Sage"]), S("Graphite")),
    ("tinted", Flag, B(false)),
    ("scale", Number(&[90, 100, 110, 125]), N(100)),
    ("language", One(LANGUAGES), S("English")),
    ("send", One(&["Enter", "Mod+Enter"]), S("Enter")),
    ("steps", Flag, B(false)),
    ("links", One(&["Mercury", "Your browser"]), S("Mercury")),
    ("pause", Range(0, 9_999_999_999_999), N(0)),
    ("quiet", One(&["Off", "22-08", "19-09", "Custom"]), S("Off")),
    ("quietStart", Time, S("22:00")),
    ("quietEnd", Time, S("08:00")),
    ("banners", Flag, B(false)),
    ("detailed", Flag, B(false)),
    ("count", Flag, B(true)),
    ("notify", One(LEVELS), S("Needs you")),
    ("finishSound", One(&["Off", "Soft", "Bright"]), S("Soft")),
    ("sentSound", Flag, B(false)),
    ("notch", Flag, B(false)),
    ("notchShortcut", Flag, B(true)),
    ("notchKey", Key, S("Alt+Space")),
    ("talkStart", One(&["Typing", "Listening"]), S("Typing")),
    ("talkLanguage", Text(2, 20), S("en-US")),
    ("talkVoice", Text(0, 200), S("")),
    ("talkSpeed", Range(70, 160), N(100)),
    ("callHints", Flag, B(false)),
    ("notchWidth", Range(80, 130), N(100)),
    ("notchHeight", Range(100, 125), N(100)),
    ("live", Flag, B(true)),
    ("cards", Flag, B(true)),
    ("showIdle", Flag, B(true)),
    ("discreet", Flag, B(false)),
    ("dropCards", Flag, B(true)),
    ("rest", One(&["Logo", "Mercury"]), S("Mercury")),
    ("dock", Flag, B(true)),
    ("edge", One(&["Left", "Right"]), S("Right")),
    ("dockSize", Range(60, 160), N(100)),
    ("dockY", Range(0, 100), N(50)),
    ("hideDock", Flag, B(false)),
    ("strip", Flag, B(true)),
    ("dots", Flag, B(true)),
    ("transient", Flag, B(true)),
    ("setup", Flag, B(false)),
    ("quitWarning", Flag, B(true)),
    ("noticeCalls", Flag, B(false)),
    ("glass", Flag, B(true)),
    ("askShortcut", Flag, B(true)),
    ("askKey", Key, S("Meta+Shift+Space")),
    ("recordShortcut", Flag, B(true)),
    ("recordKey", Key, S("Control+Alt+R")),
    ("captureShortcut", Flag, B(true)),
    ("captureKey", Key, S("Control+Alt+C")),
    ("notchPlace", One(&["Screen", "Window"]), S("Screen")),
    ("dockPlace", One(&["Screen", "Window"]), S("Screen")),
    ("notchDisplay", Text(0, 200), S("")),
    ("dockDisplay", Text(0, 200), S("")),
    ("notchEvery", Flag, B(false)),
    // How much words, meaning, age and origin count in search and in answers, in percent.
    ("searchWords", Number(&[0, 50, 100, 200]), N(100)),
    ("searchMeaning", Number(&[0, 50, 100, 200]), N(100)),
    ("searchAge", Number(&[0, 50, 100, 200]), N(100)),
    ("searchOrigin", Number(&[0, 50, 100, 200]), N(100)),
    ("appLock", Flag, B(false)),
];

const WORKSPACE: Fields = &[
    ("parallel", Range(1, 3), N(3)),
    ("effort", One(EFFORTS), S("Auto")),
    ("model", Text(0, usize::MAX), S("Local tools")),
    ("logo", Text(0, 300_000), S("")),
    ("website", Text(0, 1024), S("")),
];

const MEMBER: Fields = &[
    ("layout", Other(layout), J(default_layout)),
    ("pins", Other(|v| strings(v, 40)), J(|| json!([]))),
    ("notifyAgents", Other(levels), J(|| json!({}))),
    ("browserWidth", Range(280, 1200), N(481)),
    ("pageWidth", Range(316, 920), N(446)),
    ("panelWidth", Range(280, 1200), N(381)),
    ("listWidth", Range(190, 480), N(248)),
    ("fileView", One(&["Grid", "List"]), S("Grid")),
    // The model last picked for a chat. A new chat starts with it.
    ("lastModel", Text(0, 200), S("")),
    // The answer to the offer of a first model, and the model a member's new agents think with.
    ("modelOffer", One(&["", "yes", "no"]), S("")),
    ("ownModel", Text(0, 240), S("")),
    // The apps chosen in setup, so a repeat starts with them.
    ("apps", Other(|v| strings(v, 40)), J(|| json!([]))),
    ("workingFiles", Flag, B(false)),
    ("collapsed", Flag, B(false)),
    ("read", Other(marks), J(|| json!({}))),
    ("dismissed", Other(|v| strings(v, 200)), J(|| json!([]))),
];

static TIME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([01]\d|2[0-3]):[0-5]\d$").expect("time"));
static KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(Control\+)?(Alt\+)?(Meta\+)?(Shift\+)?(Space|[A-Z0-9])$").expect("key")
});

fn default_layout() -> Value {
    const SIZES: [(i64, i64); 8] = [(5, 2), (4, 2), (3, 1), (3, 1), (12, 1), (5, 1), (7, 1), (12, 1)];
    let widget = |(name, (width, height)): (&&str, (i64, i64))| json!({"name": name, "width": width, "height": height});
    WIDGETS.iter().zip(SIZES).map(widget).collect()
}

fn text(value: &Value) -> std::result::Result<&str, String> {
    value.as_str().map(str::trim).ok_or_else(|| "Input should be a valid string".into())
}

fn one(value: &Value, options: &[&str]) -> Checked {
    let text = value.as_str().filter(|t| options.contains(t));
    text.map(Value::from).ok_or_else(|| choice(options))
}

fn number(value: &Value, min: i64, max: i64) -> Checked {
    let number = value.as_i64().ok_or("Input should be a valid integer")?;
    within(number, min, max)?;
    Ok(number.into())
}

fn list(value: &Value) -> std::result::Result<&Vec<Value>, String> {
    value.as_array().ok_or_else(|| "Input should be a valid list".into())
}

fn map(value: &Value) -> std::result::Result<&Map<String, Value>, String> {
    value.as_object().ok_or_else(|| "Input should be a valid dictionary".into())
}

fn strings(value: &Value, max: usize) -> Checked {
    let items = list(value)?;
    size("List", items.len(), 0, max)?;
    items.iter().map(|item| text(item).map(Value::from)).collect()
}

fn levels(value: &Value) -> Checked {
    let checked = map(value)?.iter().map(|(key, level)| Ok((key.trim().to_string(), one(level, LEVELS)?)));
    checked.collect::<std::result::Result<Map<_, _>, String>>().map(Value::Object)
}

fn marks(value: &Value) -> Checked {
    let marks = map(value)?;
    size("Dictionary", marks.len(), 0, 1000)?;
    let checked = marks.iter().map(|(key, at)| Ok((key.trim().to_string(), number(at, i64::MIN, i64::MAX)?)));
    checked.collect::<std::result::Result<Map<_, _>, String>>().map(Value::Object)
}

fn layout(value: &Value) -> Checked {
    let widgets = list(value)?;
    size("List", widgets.len(), 0, WIDGETS.len())?;
    let widget = |item: &Value| -> Checked {
        let item = map(item)?;
        if item.len() != 3 {
            return Err("Each widget needs a name, width and height".into());
        }
        let part = |key| item.get(key).ok_or("Each widget needs a name, width and height");
        let (name, width, height) = (part("name")?, part("width")?, part("height")?);
        Ok(json!({
            "name": one(name, WIDGETS)?, "width": number(width, 2, 12)?, "height": number(height, 1, 4)?,
        }))
    };
    widgets.iter().map(widget).collect()
}

impl Rule {
    fn check(&self, value: &Value) -> Checked {
        let matching = |pattern: &Regex| {
            let text = text(value)?;
            let known = pattern.is_match(text).then(|| Value::from(text));
            known.ok_or_else(|| format!("String should match pattern '{pattern}'"))
        };
        match self {
            Text(min, max) => {
                let text = text(value)?;
                length(text, *min, *max)?;
                Ok(text.into())
            }
            Time => matching(&TIME),
            Key => matching(&KEY),
            One(options) => one(value, options),
            Number(options) => {
                let known = value.as_i64().filter(|n| options.contains(n));
                let words = || options.iter().map(i64::to_string).collect::<Vec<_>>();
                known.map(Value::from).ok_or_else(|| expected(&words()))
            }
            Range(min, max) => number(value, *min, *max),
            Flag => value.as_bool().map(Value::from).ok_or_else(|| "Input should be a valid boolean".into()),
            Other(check) => check(value),
        }
    }
}

/// Every field in its documented order, checked, with defaults for the ones that are missing.
fn complete(fields: Fields, mut values: Map<String, Value>) -> Result<Map<String, Value>> {
    let mut out = Map::new();
    for (name, rule, start) in fields {
        let value = match values.shift_remove(*name) {
            Some(value) => rule.check(&value).map_err(|why| refuse(name, &why))?,
            None => match start {
                S(text) => (*text).into(),
                N(number) => (*number).into(),
                B(flag) => (*flag).into(),
                J(make) => make(),
            },
        };
        out.insert((*name).into(), value);
    }
    match values.keys().next() {
        Some(extra) => Err(refuse(extra, "Extra inputs are not permitted")),
        None => Ok(out),
    }
}

pub fn validate_image(value: &str) -> Result<()> {
    if value.is_empty() {
        return Ok(());
    }
    let refused = || Error::new(422, "Choose a valid PNG, JPEG or WebP photo under 215 KB.");
    let (prefix, encoded) = value.split_once(',').ok_or_else(refused)?;
    let format = match prefix {
        "data:image/png;base64" => ImageFormat::Png,
        "data:image/jpeg;base64" => ImageFormat::Jpeg,
        "data:image/webp;base64" => ImageFormat::WebP,
        _ => return Err(refused()),
    };
    let content = STANDARD.decode(encoded).map_err(|_| refused())?;
    if content.is_empty() || content.len() > 215_000 {
        return Err(refused());
    }
    let open = || ImageReader::new(Cursor::new(&content)).with_guessed_format().map_err(|_| refused());
    if open()?.format() != Some(format) {
        return Err(refused());
    }
    // The size is read from the header first, so a small file cannot unpack into gigabytes.
    let (width, height) = open()?.into_dimensions().map_err(|_| refused())?;
    valid(u64::from(width) * u64::from(height) <= 32_000_000, "Use an image under 32 megapixels.")?;
    open()?.decode().map(drop).map_err(|_| refused())
}

pub fn check_zone(zone: &str) -> Result<()> {
    let known = zone == "Automatic" || zone.parse::<chrono_tz::Tz>().is_ok();
    valid(known, "Choose an IANA time zone, such as Europe/London.")
}

/// The acting member's profile and personal preferences, complete with defaults.
pub fn personal(ctx: &Ctx) -> Result<Map<String, Value>> {
    let (name, prefs): (String, String) = ctx
        .db
        .prepare_cached("SELECT name,prefs FROM accounts WHERE address=?")?
        .query_row([&ctx.actor], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let mut out = Map::from_iter([("name".to_string(), Value::from(name))]);
    out.extend(complete(PERSONAL, serde_json::from_str(&prefs)?)?);
    Ok(out)
}

/// The zone a person chose, or else the one of their window. `None` when this computer's own counts.
pub(crate) fn own_zone<'a>(chosen: &'a Value, here: &'a Value) -> Option<&'a str> {
    let named = |zone: &&str| !zone.is_empty() && *zone != "Automatic";
    chosen.as_str().filter(named).or_else(|| here.as_str().filter(named))
}

fn zone_of(db: &Connection, address: &str) -> Result<Option<Tz>> {
    let prefs: String = db.query_row("SELECT prefs FROM accounts WHERE address=?", [address], |r| r.get(0))?;
    let prefs: Value = serde_json::from_str(&prefs)?;
    Ok(own_zone(&prefs["zone"], &prefs["here"]).and_then(|zone| zone.parse().ok()))
}

/// The day it is in the time zone this person chose. `None` when they left it to the computer.
pub fn chosen_day(db: &Connection, address: &str) -> Result<Option<NaiveDate>> {
    Ok(zone_of(db, address)?.map(|zone| chrono::Utc::now().with_timezone(&zone).date_naive()))
}

/// Both ends of a span of time, in the zone this person chose. `None` when they left it to the computer.
pub fn chosen_span(
    db: &Connection,
    address: &str,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Option<(DateTime<Tz>, DateTime<Tz>)>> {
    Ok(zone_of(db, address)?.map(|zone| (from.with_timezone(&zone), to.with_timezone(&zone))))
}

pub fn member(ctx: &Ctx) -> Result<Map<String, Value>> {
    complete(MEMBER, ctx.prefs.clone())
}

pub fn workspace(ctx: &Ctx) -> Result<Map<String, Value>> {
    complete(WORKSPACE, ctx.options.clone())
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Personal,
    Member,
    Workspace,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    group: Group,
    values: Map<String, Value>,
    #[serde(default)]
    previous: Option<Map<String, Value>>,
}

/// Save some preferences of one group. `previous` holds the values the person saw, when they matter.
pub fn update(
    ctx: &Ctx,
    group: Group,
    values: Map<String, Value>,
    previous: Option<Map<String, Value>>,
) -> Result<Value> {
    let old = match group {
        Group::Personal => personal(ctx)?,
        Group::Member => member(ctx)?,
        Group::Workspace => workspace(ctx)?,
    };
    require(group != Group::Workspace || ctx.admin, 403, "You don’t have access to this item.")?;
    if previous.is_some_and(|seen| seen.iter().any(|(k, v)| old.get(k).unwrap_or(&Value::Null) != v)) {
        return stale();
    }
    let asked: Vec<String> = values.keys().cloned().collect();
    let mut data = old.clone();
    data.extend(values);
    let saved = match group {
        Group::Personal => save_personal(ctx, &old, data)?,
        Group::Member => save_member(ctx, data)?,
        Group::Workspace => save_workspace(ctx, &old, data)?,
    };
    ctx.touch()?;
    let pick = |from: &Map<String, Value>| -> Map<_, _> { asked.iter().map(|k| (k.clone(), from[k].clone())).collect() };
    Ok(json!({"previous": pick(&old), "saved": pick(&saved)}))
}

fn save_personal(ctx: &Ctx, old: &Map<String, Value>, mut data: Map<String, Value>) -> Result<Map<String, Value>> {
    let name = data.shift_remove("name").unwrap_or_default();
    let name = name.as_str().map(str::trim).filter(|n| (1..=80).contains(&n.chars().count()));
    let name = name.ok_or_else(|| Error::new(422, "Please enter a name."))?;
    let prefs = complete(PERSONAL, data)?;
    let text = |key: &str| prefs[key].as_str().unwrap_or("");
    check_zone(text("zone"))?;
    if !text("here").is_empty() {
        check_zone(text("here"))?;
    }
    // Only a key that changes is checked: one chosen before a command took it must not stop every other save.
    let changed = ["notchKey", "askKey", "recordKey", "captureKey"].into_iter().filter(|name| prefs[*name] != old[*name]);
    for key in changed.map(text) {
        let held = ["Control+", "Alt+", "Meta+"].iter().any(|modifier| key.starts_with(modifier));
        valid(held, "Hold Control, Option or Command.")?;
        let single = key.strip_prefix("Control+").or(key.strip_prefix("Meta+")).unwrap_or("");
        let taken = single.len() == 1 && "JKN123456789".contains(single);
        valid(!taken, "That key already opens a workspace command.")?;
    }
    valid(old["setup"] == false || prefs["setup"] == true, "This person has already finished setup.")?;
    if prefs["photo"] != old["photo"] {
        validate_image(text("photo"))?;
    }
    ctx.db.execute(
        "UPDATE accounts SET name=?,prefs=?,revision=revision+1 WHERE address=?",
        params![name, serde_json::to_string(&prefs)?, ctx.actor],
    )?;
    if old["name"] != name || old["title"] != prefs["title"] {
        // Profile labels are present on each workspace's People page.
        ctx.db.execute(
            "UPDATE workspaces SET revision=revision+1 WHERE id<>? AND id IN \
             (SELECT workspace FROM members WHERE address=?)",
            params![ctx.wid, ctx.actor],
        )?;
    }
    let mut saved = Map::from_iter([("name".to_string(), Value::from(name))]);
    saved.extend(prefs);
    Ok(saved)
}

fn save_workspace(ctx: &Ctx, old: &Map<String, Value>, data: Map<String, Value>) -> Result<Map<String, Value>> {
    let options = complete(WORKSPACE, data)?;
    let text = |key: &str| options[key].as_str().unwrap_or("");
    let parallel = &options["parallel"];
    valid(*parallel == old["parallel"] || *parallel == 3, "The local limit is fixed at three per member.")?;
    valid(ctx.config.models().iter().any(|m| m == text("model")), "Select an available model.")?;
    if options["logo"] != old["logo"] {
        validate_image(text("logo"))?;
    }
    if options["website"] != old["website"] {
        updates::cancel_audits(ctx, None)?;
    }
    if !text("website").is_empty() {
        web::validate_address(text("website"))?;
    }
    ctx.db.execute(
        "UPDATE workspaces SET options=? WHERE id=?",
        params![serde_json::to_string(&options)?, ctx.wid],
    )?;
    Ok(options)
}

fn save_member(ctx: &Ctx, data: Map<String, Value>) -> Result<Map<String, Value>> {
    let prefs = complete(MEMBER, data)?;
    let items = |key: &str| prefs[key].as_array().cloned().unwrap_or_default();
    let unique = |items: Vec<Value>| items.iter().enumerate().all(|(i, item)| !items[..i].contains(item));
    let names = items("layout").iter().map(|w| w["name"].clone()).collect();
    valid(unique(names), "Each widget can appear once.")?;
    valid(unique(items("pins")), "An agent can only be pinned once.")?;
    let before = member(ctx)?;
    let known = |key: &str, id: &str| match &before[key] {
        Value::Array(ids) => ids.iter().any(|known| known == id),
        other => other.get(id).is_some(),
    };
    for id in items("pins").iter().filter_map(Value::as_str).filter(|id| !known("pins", id)) {
        valid(!ctx.get(id, "agent")?.has("lead"), "Mercury is always pinned.")?;
    }
    for id in prefs["notifyAgents"].as_object().into_iter().flat_map(Map::keys) {
        if !known("notifyAgents", id) {
            ctx.get(id, "agent")?;
        }
    }
    ctx.db.execute(
        "UPDATE members SET prefs=? WHERE workspace=? AND address=?",
        params![serde_json::to_string(&prefs)?, ctx.wid, ctx.actor],
    )?;
    Ok(prefs)
}

pub static MODULE: Module = Module {
    name: "settings",
    actions: &[Action {
        name: "settings",
        run: |ctx, data| {
            let asked: Update = parse(data)?;
            update(ctx, asked.group, asked.values, asked.previous)
        },
    }],
    ..Module::NONE
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_day_is_the_one_in_the_chosen_zone() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE accounts(address TEXT, prefs TEXT); INSERT INTO accounts VALUES
             ('east', '{\"zone\":\"Pacific/Kiritimati\"}'), ('west', '{\"zone\":\"Etc/GMT+12\"}'), ('none', '{}');",
        )
        .unwrap();
        // The two zones are a whole day apart at every moment.
        assert!(chosen_day(&db, "east").unwrap() > chosen_day(&db, "west").unwrap());
        assert_eq!(chosen_day(&db, "none").unwrap(), None);
    }
}
