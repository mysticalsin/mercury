//! An Excel file. Numbers, percentages and dates are stored as such, the heading row is bold and only
//! the formulas of the app's own tables are formulas. Everything else is words.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::sync::LazyLock;

use chrono::NaiveDate;
use regex::Regex;

use super::formula::{self, Formula, Value};
use super::{content_types, relations, xml, zipped};
use crate::error::{Result, valid};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const LINK: &str = super::LINK;

pub(crate) struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    /// The first row names the columns.
    pub heading: bool,
    /// In characters. Worked out from the cells where missing.
    pub widths: Vec<usize>,
}

static NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^-?(?:(?:0|[1-9]\d*)(?:\.\d+)?|\.\d+)(?:[eE][+-]?\d{1,2})?%?$").expect("number"));

/// The cell styles, by their place in [`styles`].
const BOLD: usize = 1;
const DATE: usize = 2;
const PERCENT: usize = 3;
const WRAP: usize = 4;

/// A value and its style. A number that would lose digits or leading zeros stays words.
fn number(text: &str) -> Option<(f64, usize)> {
    if let Ok(date) = NaiveDate::parse_from_str(text, "%Y-%m-%d")
        && text.len() == 10
    {
        // Day one of a spreadsheet, and it counts a 29 February 1900 that never was.
        let days = (date - NaiveDate::from_ymd_opt(1899, 12, 30)?).num_days();
        return (days > 60).then_some((days as f64, DATE));
    }
    let digits = text.bytes().take_while(|byte| !matches!(byte, b'e' | b'E')).filter(u8::is_ascii_digit).count();
    if !NUMBER.is_match(text) || digits > 15 {
        return None;
    }
    let (plain, percent) = match text.strip_suffix('%') {
        Some(plain) => (plain, true),
        None => (text, false),
    };
    let value: f64 = plain.parse().ok().filter(|value: &f64| value.is_finite())?;
    Some(if percent { (value / 100.0, PERCENT) } else { (value, 0) })
}

fn column_name(index: usize) -> String {
    let first = if index >= 26 { column_name(index / 26 - 1) } else { String::new() };
    format!("{first}{}", char::from(b'A' + (index % 26) as u8))
}

/// Formulas by row and column.
type Formulas = HashMap<(usize, usize), Formula>;

/// The formulas that can be written, and an order in which each comes after what it reads. One that
/// reads itself, directly or through others, would make the spreadsheet complain, so it stays words.
fn formulas(rows: &[Vec<String>]) -> (Formulas, Vec<(usize, usize)>) {
    let mut found = HashMap::new();
    let mut order = vec![];
    for (row, cells) in rows.iter().enumerate() {
        for (column, cell) in cells.iter().enumerate() {
            if let Some(formula) = formula::read(cell.trim()) {
                found.insert((row, column), formula);
            }
        }
    }
    // Cells as (column, row), so a range is looked up one column at a time. `open` holds those not yet
    // known to end, `new` those not yet looked at. The walk keeps its own stack: a chain can be long.
    let mut open: BTreeSet<(usize, usize)> = found.keys().map(|(row, column)| (*column, *row)).collect();
    let mut new = open.clone();
    let inside = |cells: &BTreeSet<(usize, usize)>, column: usize, row: usize| {
        found[&(row, column)].reads.iter().find_map(|&(top, bottom, left, right)| {
            (left..=right).find_map(|c| cells.range((c, top)..=(c, bottom)).next().copied())
        })
    };
    while let Some(first) = new.pop_first() {
        let mut stack = vec![first];
        while let Some(&(column, row)) = stack.last() {
            if let Some(next) = inside(&new, column, row) {
                new.remove(&next);
                stack.push(next);
                continue;
            }
            // Everything it reads was looked at. What is still open is in a loop, or reads one.
            if inside(&open, column, row).is_none() {
                open.remove(&(column, row));
                order.push((row, column));
            }
            stack.pop();
        }
    }
    found.retain(|(row, column), _| !open.contains(&(*column, *row)));
    (found, order)
}

/// What each formula works out to, so that a preview shows it before any spreadsheet has run. `None`
/// where there is no answer, such as a division by nothing.
fn values(
    sheet: &Sheet,
    formulas: &HashMap<(usize, usize), Formula>,
    order: &[(usize, usize)],
) -> HashMap<(usize, usize), Option<Value>> {
    let mut known: HashMap<(usize, usize), Option<Value>> = HashMap::new();
    for &at in order {
        let cell = |row: usize, column: usize| {
            if formulas.contains_key(&(row, column)) {
                return known.get(&(row, column)).cloned().flatten();
            }
            let text = sheet.rows.get(row).and_then(|cells| cells.get(column)).map_or("", String::as_str);
            let heading = sheet.heading && row == 0;
            Some(match number(text.trim()).filter(|_| !heading) {
                Some((value, _)) => Value::Number(value),
                None if text.is_empty() => Value::Empty,
                None => Value::Words(text.strip_prefix('\'').unwrap_or(text).into()),
            })
        };
        let value = formula::value(&formulas[&at].expr, &cell, sheet.rows.len());
        known.insert(at, value);
    }
    known
}

/// The sheet's XML, and how many cells that start with `=` stayed words.
fn page(sheet: &Sheet) -> (String, usize) {
    let (formulas, order) = formulas(&sheet.rows);
    let values = values(sheet, &formulas, &order);
    let columns = sheet.rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut kept = 0;
    let mut data = String::new();
    for (row, cells) in sheet.rows.iter().enumerate() {
        let _ = write!(data, "<row r=\"{}\">", row + 1);
        for (column, cell) in cells.iter().enumerate() {
            let at = format!("{}{}", column_name(column), row + 1);
            let heading = sheet.heading && row == 0;
            if cell.is_empty() {
                continue;
            }
            if let Some(formula) = formulas.get(&(row, column)) {
                let style = if heading { BOLD } else { 0 };
                let (kind, value) = match values.get(&(row, column)).cloned().flatten() {
                    Some(Value::Number(value)) => ("", format!("<v>{value}</v>")),
                    Some(Value::Words(words)) => (" t=\"str\"", format!("<v>{}</v>", xml(&words))),
                    Some(Value::Truth(truth)) => (" t=\"b\"", format!("<v>{}</v>", u8::from(truth))),
                    Some(Value::Empty) | None => ("", String::new()),
                };
                let _ = write!(data, "<c r=\"{at}\" s=\"{style}\"{kind}><f>{}</f>{value}</c>", xml(&formula.text));
                continue;
            }
            if let Some((value, style)) = number(cell.trim()).filter(|_| !heading) {
                let _ = write!(data, "<c r=\"{at}\" s=\"{style}\"><v>{value}</v></c>");
                continue;
            }
            kept += usize::from(cell.starts_with('='));
            // A leading apostrophe says "these are words" in a table page. It is not one of them.
            let text = cell.strip_prefix('\'').unwrap_or(cell);
            let text: String = text.chars().take(32_000).collect();
            let style = if heading { BOLD } else if text.contains('\n') { WRAP } else { 0 };
            // `xml` leaves line breaks out, so each line is escaped on its own.
            let text = text.split('\n').map(xml).collect::<Vec<_>>().join("&#10;");
            let _ = write!(data, "<c r=\"{at}\" s=\"{style}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{text}</t></is></c>");
        }
        data += "</row>";
    }
    let mut widths = String::new();
    for column in 0..columns {
        let longest = sheet.rows.iter().filter_map(|row| row.get(column)).filter(|cell| !cell.starts_with('='));
        let longest = longest.map(|cell| cell.lines().map(|line| line.chars().count()).max().unwrap_or(0)).max();
        let width = sheet.widths.get(column).copied().unwrap_or_else(|| longest.unwrap_or(0) + 2).clamp(9, 60);
        let _ = write!(widths, "<col min=\"{0}\" max=\"{0}\" width=\"{width}\" customWidth=\"1\"/>", column + 1);
    }
    let widths = if widths.is_empty() { widths } else { format!("<cols>{widths}</cols>") };
    (format!("<worksheet xmlns=\"{MAIN}\">{widths}<sheetData>{data}</sheetData></worksheet>"), kept)
}

fn styles() -> String {
    let style = |number: usize, font: usize, more: &str| {
        let applied = if number > 0 { " applyNumberFormat=\"1\"" } else { "" };
        format!("<xf numFmtId=\"{number}\" fontId=\"{font}\" fillId=\"0\" borderId=\"0\" xfId=\"0\"{applied}{more}")
    };
    let font = |bold: &str| format!("<font>{bold}<sz val=\"11\"/><name val=\"Calibri\"/></font>");
    let wrap = " applyAlignment=\"1\"><alignment wrapText=\"1\" vertical=\"top\"/></xf>";
    let cells = [style(0, 0, "/>"), style(0, 1, " applyFont=\"1\"/>"), style(164, 0, "/>"), style(10, 0, "/>"), style(0, 0, wrap)];
    format!(
        "<styleSheet xmlns=\"{MAIN}\"><numFmts count=\"1\"><numFmt numFmtId=\"164\" formatCode=\"yyyy\\-mm\\-dd\"/></numFmts>\
         <fonts count=\"2\">{}{}</fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill>\
         <fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/>\
         <top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" \
         fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"{}\">{}</cellXfs><cellStyles count=\"1\">\
         <cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>",
        font(""),
        font("<b/>"),
        cells.len(),
        cells.concat()
    )
}

/// A name a sheet may have, and no other sheet in this file has.
fn sheet_name(wanted: &str, taken: &[String]) -> String {
    let clean: String = wanted.chars().map(|c| if "[]:*?/\\".contains(c) || c.is_control() { ' ' } else { c }).collect();
    let clean: String = clean.trim().chars().take(27).collect();
    // A name may not start or end with an apostrophe, also after it was cut.
    let clean = clean.trim().trim_matches('\'');
    let base = if clean.trim().is_empty() || clean.eq_ignore_ascii_case("history") { "Sheet".to_string() } else { clean.trim().into() };
    let free = |name: &String| !taken.iter().any(|known| known.to_lowercase() == name.to_lowercase());
    let numbered = (2..).map(|n| format!("{base} {n}"));
    std::iter::once(base.clone()).chain(numbered).find(free).unwrap_or(base)
}

/// The file, and how many cells that start with `=` stayed words.
pub(crate) fn workbook(sheets: &[Sheet]) -> Result<(Vec<u8>, usize)> {
    let cells: usize = sheets.iter().flat_map(|sheet| &sheet.rows).map(Vec::len).sum();
    valid(!sheets.is_empty() && sheets.len() <= 50 && cells <= 200_000, "This spreadsheet is too large or empty.")?;
    valid(
        sheets.iter().all(|sheet| sheet.rows.iter().all(|row| row.len() <= 500)),
        "Use up to 500 columns.",
    )?;
    let kind = |name: &str| format!("spreadsheetml.{name}");
    let mut types = vec![("xl/workbook.xml".into(), kind("sheet.main")), ("xl/styles.xml".into(), kind("styles"))];
    let (mut parts, mut links, mut names, mut list, mut kept) = (vec![], vec![], vec![], String::new(), 0);
    for (index, sheet) in sheets.iter().enumerate() {
        let number = index + 1;
        let path = format!("xl/worksheets/sheet{number}.xml");
        let (content, words) = page(sheet);
        kept += words;
        parts.push((path.clone(), content.into_bytes()));
        types.push((path, kind("worksheet")));
        links.push(("worksheet", format!("worksheets/sheet{number}.xml")));
        let name = sheet_name(&sheet.name, &names);
        let _ = write!(list, "<sheet name=\"{}\" sheetId=\"{number}\" r:id=\"rId{number}\"/>", xml(&name));
        names.push(name);
    }
    links.push(("styles", "styles.xml".into()));
    // Each formula holds what Mercury worked out, and the spreadsheet works it out again when it opens.
    let workbook = format!(
        "<workbook xmlns=\"{MAIN}\" xmlns:r=\"{LINK}\"><sheets>{list}</sheets><calcPr fullCalcOnLoad=\"1\"/></workbook>"
    );
    parts.extend([
        content_types(&[], &types),
        relations("_rels/.rels", &[("officeDocument", "xl/workbook.xml".into())]),
        relations("xl/_rels/workbook.xml.rels", &links),
        ("xl/workbook.xml".into(), workbook.into_bytes()),
        ("xl/styles.xml".into(), styles().into_bytes()),
    ]);
    Ok((zipped(parts)?, kept))
}
