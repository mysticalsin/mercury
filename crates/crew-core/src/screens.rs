//! Screens on request: a small view made only of Mercury's own blocks. The model gives data and
//! arrangement in the form below and nothing else: no code, no styles and no addresses. The form is
//! checked here before anything is kept or drawn. A figure either names one of the sources the run
//! has read, or is marked as having none. A screen changes nothing: a mail in it goes on the usual
//! mail card, which only the person can send.

use agent_engine::Risk;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::module::{Module, Tool, ToolContext, ToolOutput};
use crate::{Action, Ctx, Entry, Error, Result, fields, mail, require, valid};

/// Characters of the whole form, as the model wrote it.
const LARGEST: usize = 24_000;
/// Objects and lists inside one another.
const DEEPEST: usize = 7;
const BLOCKS: usize = 12;
/// Characters of one text, and of the text of a mail.
const LINE: usize = 600;
const LETTER: usize = 5_000;

pub static MODULE: Module = Module {
    name: "screens",
    actions: &[Action { name: "screen.keep", run: |c, v| keep(c, fields::parse(v)?) }],
    tools: Some(tools),
    ..Module::NONE
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Screen {
    title: String,
    blocks: Vec<Block>,
}

/// One entry of a list, a card or a day. `bare` is set here: a figure without a source.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Item {
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<usize>,
    #[serde(skip_deserializing)]
    bare: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Cell {
    Figure(f64),
    Words(String),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Row {
    cells: Vec<Cell>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<usize>,
    #[serde(skip_deserializing)]
    bare: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Day {
    day: String,
    entries: Vec<Item>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Point {
    label: String,
    value: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<usize>,
    #[serde(skip_deserializing)]
    bare: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Drawn {
    Line,
    Bar,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum Block {
    List {
        #[serde(default)]
        title: String,
        items: Vec<Item>,
    },
    Table {
        #[serde(default)]
        title: String,
        columns: Vec<String>,
        rows: Vec<Row>,
    },
    Week {
        #[serde(default)]
        title: String,
        days: Vec<Day>,
    },
    Number {
        label: String,
        value: f64,
        #[serde(default)]
        unit: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<usize>,
        #[serde(skip_deserializing)]
        bare: bool,
    },
    Chart {
        kind: Drawn,
        title: String,
        #[serde(default)]
        unit: String,
        points: Vec<Point>,
    },
    Card {
        title: String,
        lines: Vec<Item>,
    },
    Slider {
        label: String,
        min: f64,
        max: f64,
        step: f64,
        value: f64,
        #[serde(default)]
        unit: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<usize>,
        #[serde(skip_deserializing)]
        bare: bool,
    },
    Choice {
        label: String,
        options: Vec<String>,
    },
    Mail {
        to: Vec<String>,
        #[serde(default)]
        cc: Vec<String>,
        subject: String,
        text: String,
        /// The id of the mail card, set here.
        #[serde(skip_deserializing)]
        card: String,
    },
    Sources {
        #[serde(default)]
        title: String,
    },
}

/// No text may hold an address, a script or a hidden mark, and nothing may be nested without end.
fn walk(value: &Value, depth: usize, most: usize) -> Result<()> {
    valid(depth <= DEEPEST, "The screen is nested too deeply.")?;
    match value {
        Value::String(text) => {
            valid(text.chars().count() <= most, "A text in the screen is too long.")?;
            let lower = text.to_lowercase();
            let address = ["://", "www.", "javascript:", "vbscript:"].iter().any(|mark| lower.contains(mark));
            // "Profile: Acme" and "Data: Q3" are words. An address starts a word and runs on.
            let scheme = ["data:", "file:"].iter().any(|mark| {
                lower.match_indices(mark).any(|(at, _)| {
                    !lower[..at].ends_with(char::is_alphanumeric)
                        && lower[at + mark.len()..].starts_with(|c: char| !c.is_whitespace())
                })
            });
            valid(!address && !scheme, "A screen holds no addresses or code.")?;
            let hidden = |c: char| {
                c.is_control() && !matches!(c, '\n' | '\t') || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            };
            valid(!text.chars().any(hidden), "A text in the screen holds hidden marks.")
        }
        Value::Array(items) => items.iter().try_for_each(|item| walk(item, depth + 1, most)),
        Value::Object(map) => map.iter().try_for_each(|(key, item)| {
            let letter = key == "text" && map.get("type").is_some_and(|kind| kind == "mail");
            walk(item, depth + 1, if letter { LETTER } else { most })
        }),
        _ => Ok(()),
    }
}

fn many(count: usize, least: usize, most: usize, what: &str) -> Result<()> {
    valid((least..=most).contains(&count), &format!("A screen takes {least} to {most} {what}."))
}

fn figured(text: &str) -> bool {
    text.chars().any(char::is_numeric)
}

/// The sources are numbered from 1, as the run's searches gave them.
fn sourced(source: Option<usize>, sources: usize) -> Result<bool> {
    let Some(number) = source else { return Ok(false) };
    valid(
        (1..=sources).contains(&number),
        &format!("There is no source {number}. Use a number that search_brain gave, or leave source out."),
    )?;
    Ok(true)
}

fn items(list: &mut [Item], sources: usize) -> Result<()> {
    for item in list {
        valid(!item.text.trim().is_empty(), "An entry of the screen is empty.")?;
        let words = figured(&item.text) || item.detail.as_deref().is_some_and(figured);
        item.bare = !sourced(item.source, sources)? && words;
    }
    Ok(())
}

fn amount(value: f64) -> Result<()> {
    valid(value.is_finite() && value.abs() <= 1e15, "A number in the screen is out of range.")
}

impl Block {
    fn check(&mut self, sources: usize) -> Result<()> {
        match self {
            Block::List { items: list, .. } => {
                many(list.len(), 1, 50, "entries in a list")?;
                items(list, sources)
            }
            Block::Card { lines, .. } => {
                many(lines.len(), 1, 12, "lines on a card")?;
                items(lines, sources)
            }
            Block::Week { days, .. } => {
                many(days.len(), 1, 7, "days in a week")?;
                days.iter_mut().try_for_each(|day| {
                    many(day.entries.len(), 0, 12, "entries on a day")?;
                    items(&mut day.entries, sources)
                })
            }
            Block::Table { columns, rows, .. } => {
                many(columns.len(), 1, 8, "columns in a table")?;
                many(rows.len(), 1, 40, "rows in a table")?;
                for row in rows {
                    valid(row.cells.len() == columns.len(), "Each row has one cell for each column.")?;
                    let figures = row.cells.iter().any(|cell| match cell {
                        Cell::Figure(value) => value.is_finite(),
                        Cell::Words(words) => figured(words),
                    });
                    row.bare = !sourced(row.source, sources)? && figures;
                }
                Ok(())
            }
            Block::Number { value, source, bare, .. } => {
                amount(*value)?;
                *bare = !sourced(*source, sources)?;
                Ok(())
            }
            Block::Chart { points, .. } => {
                many(points.len(), 2, 31, "points in a chart")?;
                for point in points {
                    amount(point.value)?;
                    point.bare = !sourced(point.source, sources)?;
                }
                Ok(())
            }
            Block::Slider { min, max, step, value, source, bare, .. } => {
                for number in [*min, *max, *step, *value] {
                    amount(number)?;
                }
                let fits = *min < *max && *step > 0.0 && (*max - *min) / *step <= 1000.0;
                valid(fits && (*min..=*max).contains(value), "Give a slider a range, a step and a value inside it.")?;
                *bare = !sourced(*source, sources)?;
                Ok(())
            }
            Block::Choice { options, .. } => many(options.len(), 2, 6, "options in a choice"),
            Block::Mail { .. } => Ok(()),
            Block::Sources { .. } => valid(sources > 0, "This run has read no sources to list."),
        }
    }
}

/// The form as it will be kept, or why it is refused.
fn checked(input: &Value, sources: usize) -> Result<Screen> {
    valid(input.to_string().chars().count() <= LARGEST, "The screen is too large. Show less.")?;
    walk(input, 0, LINE)?;
    let mut screen: Screen = serde_json::from_value(input.clone())
        .map_err(|error| Error::new(422, format!("The screen does not fit the form: {error}.")))?;
    valid(!screen.title.trim().is_empty(), "Give the screen a title.")?;
    many(screen.blocks.len(), 1, BLOCKS, "blocks")?;
    let count = |wanted: fn(&Block) -> bool| screen.blocks.iter().filter(|block| wanted(block)).count();
    many(count(|b| matches!(b, Block::Slider { .. })), 0, 3, "sliders")?;
    many(count(|b| matches!(b, Block::Choice { .. })), 0, 3, "choices")?;
    many(count(|b| matches!(b, Block::Mail { .. })), 0, 1, "mail drafts")?;
    screen.blocks.iter_mut().try_for_each(|block| block.check(sources))?;
    Ok(screen)
}

const ABOUT: &str = "Show the person a small screen instead of a long text, when they ask to see something laid \
out: their week, a comparison, free times, a chart. Give data only, never code, styles or web addresses. \
Blocks, each with \"type\":
list {title, items:[{text, detail, source}]}
table {title, columns:[...], rows:[{cells:[...], source}]} (one thing to compare per row)
week {title, days:[{day, entries:[{time, text, source}]}]}
number {label, value, unit, source}
chart {kind:\"line\"|\"bar\", title, unit, points:[{label, value, source}]}
card {title, lines:[{text, source}]}
slider {label, min, max, step, value, unit} and choice {label, options:[...]}: the person changes them and asks again
mail {to:[...], cc, subject, text}: goes on a mail card that only the person can send
sources {title}: what you read
source is the number that search_brain put before a result. Leave it out when a figure has no such source; it is \
then shown as without one. Never give a source you did not read it in. Then say one short sentence.";

fn tools(ctx: &Ctx, agent: &Entry, job: &Entry) -> Result<Vec<Tool>> {
    if !mail::own_chat(ctx, agent, job)? || !agent.contains("tools", "Artifacts") {
        return Ok(vec![]);
    }
    let schema = json!({"type": "object", "required": ["title", "blocks"], "properties": {
        "title": {"type": "string"},
        "blocks": {"type": "array", "items": {"type": "object"}}}});
    let mut tool = Tool::new("show_screen", "Show a screen", Risk::Read, ABOUT, schema, |ctx, input| {
        Box::pin(show(ctx, input))
    });
    // Only Mercury's own words come back.
    (tool.outside, tool.drafts) = (false, true);
    Ok(vec![tool])
}

async fn show(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    ctx.edit(move |ctx, job, scope| {
        let mut screen = checked(&input, job.items("citations").len())?;
        let mut said = "The screen is shown.".to_string();
        for block in &mut screen.blocks {
            if let Block::Mail { to, cc, subject, text, card } = block {
                // The run that only lists what there is changes nothing.
                let reads = job.text("permission") == "Read only" || job.has("batchFind");
                let may = scope.agent.contains("tools", "Drafts") && !reads;
                valid(may, "You may not write mail. Leave the mail block out.")?;
                let letter = json!({"to": to, "cc": cc, "subject": subject, "text": text});
                *card = mail::card(ctx, job, &scope.agent.id, &letter)?.id;
                said = format!("{said} The mail waits on its own card (id {card}) and is not sent.");
            }
        }
        job.set("screen", serde_json::to_value(&screen)?).remove("screenKept");
        ctx.save(job)?;
        Ok(ToolOutput { text: said, ..ToolOutput::default() })
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Keep {
    id: fields::Line,
    version: i64,
    keep: bool,
}

/// Keeps a screen on the Canvas, or takes it off again. It stays with its run either way.
fn keep(ctx: &Ctx, p: Keep) -> Result<Value> {
    let mut job = ctx.own_at(&p.id, "job", p.version)?;
    require(job.has("screen"), 404, "There is no screen to keep.")?;
    job.set("screenKept", p.keep);
    ctx.save(&mut job)?;
    Ok(job.view())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(input: Value) -> String {
        checked(&input, 1).map(|_| ()).expect_err(&input.to_string()).message
    }

    fn one(block: Value) -> Value {
        json!({"title": "T", "blocks": [block]})
    }

    #[test]
    fn a_wrong_or_hostile_form_is_refused() {
        let list = |text: &str| one(json!({"type": "list", "items": [{"text": text}]}));
        for input in [
            one(json!({"type": "html", "html": "<b>x</b>"})),
            one(json!({"type": "list", "items": [{"text": "a"}], "style": "color:red"})),
            one(json!({"type": "list", "items": [{"text": "a", "onclick": "x()"}]})),
            one(json!({"type": "list", "items": [{"text": "a", "href": "x"}]})),
            one(json!({"type": "list", "items": [{"text": "a", "bare": false}]})),
            one(json!({"type": "number", "label": "a", "value": "12"})),
            one(json!({"type": "number", "label": "a", "value": 1, "source": 2})),
            one(json!({"type": "number", "label": "a", "value": 1, "source": 0})),
            list("see https://example.com/x"),
            list("JavaScript:alert(1)"),
            list("data:text/html,x"),
            list("a\u{202e}b"),
            list(&"x".repeat(601)),
            one(json!({"type": "list", "items": []})),
            one(json!({"type": "list", "items": vec![json!({"text": "a"}); 51]})),
            json!({"title": "T", "blocks": vec![json!({"type": "choice", "label": "a", "options": ["a", "b"]}); 13]}),
            json!({"title": "T", "blocks": []}),
            json!({"title": "T", "blocks": [{"type": "sources"}], "script": "x"}),
            one(json!({"type": "list", "items": [{"text": [[[[[["deep"]]]]]]}]})),
            one(json!({"type": "table", "columns": ["a", "b"], "rows": [{"cells": ["only one"]}]})),
            one(json!({"type": "slider", "label": "a", "min": 0, "max": 10, "step": 0, "value": 1})),
            one(json!({"type": "slider", "label": "a", "min": 0, "max": 10, "step": 1, "value": 11})),
            one(json!({"type": "chart", "kind": "pie", "title": "a", "points": []})),
        ] {
            refused(input);
        }
        assert!(refused(json!({"title": "T", "blocks": [{"type": "list",
            "items": vec![json!({"text": "y".repeat(500)}); 50]}]})).contains("too large"));
    }

    #[test]
    fn ordinary_words_are_not_taken_for_addresses() {
        for text in ["Customer profile: Acme", "Metadata: 3 fields", "Data: Q3", "The file: see below"] {
            checked(&one(json!({"type": "list", "items": [{"text": text}]})), 0).map(drop).expect(text);
        }
        for text in ["file:/etc/hosts", "(data:text/plain,x)", "see FILE:notes"] {
            refused(one(json!({"type": "list", "items": [{"text": text}]})));
        }
    }

    #[test]
    fn a_figure_without_a_source_is_marked() {
        let screen = checked(
            &json!({"title": "Offers", "blocks": [
                {"type": "number", "label": "Cheapest", "value": 40, "source": 1},
                {"type": "number", "label": "Saved", "value": 7},
                {"type": "chart", "kind": "bar", "title": "Price", "points": [
                    {"label": "A", "value": 40, "source": 1}, {"label": "B", "value": 47}]},
                {"type": "table", "columns": ["Offer", "Price"], "rows": [
                    {"cells": ["A", 40], "source": 1}, {"cells": ["B", "EUR 47"]}, {"cells": ["C", "unknown"]}]},
                {"type": "list", "items": [{"text": "Ends in 3 days"}, {"text": "No figure here"}]},
                {"type": "week", "days": [{"day": "Monday", "entries": [{"time": "09:00", "text": "Standup"}]}]},
            ]}),
            1,
        )
        .unwrap();
        let shown = serde_json::to_value(screen).unwrap();
        let blocks = &shown["blocks"];
        assert_eq!((&blocks[0]["bare"], &blocks[1]["bare"]), (&json!(false), &json!(true)));
        assert_eq!((&blocks[2]["points"][0]["bare"], &blocks[2]["points"][1]["bare"]), (&json!(false), &json!(true)));
        let rows: Vec<&Value> = blocks[3]["rows"].as_array().unwrap().iter().map(|r| &r["bare"]).collect();
        assert_eq!(rows, [false, true, false]);
        assert_eq!((&blocks[4]["items"][0]["bare"], &blocks[4]["items"][1]["bare"]), (&json!(true), &json!(false)));
        // A time of day is where the entry stands, not a figure somebody claims.
        assert_eq!(blocks[5]["days"][0]["entries"][0]["bare"], false);
    }
}
