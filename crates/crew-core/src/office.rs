//! Bounded local views of standard Office files. Links to other files are never followed. A file is
//! only ever parsed in the reading process: see `workspace_core::reading`.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};
use workspace_core::reading::{self, Why};
use zip::ZipArchive;

use crate::entry::clip;
use crate::error::{Error, Result, valid};
use crate::xml::{Document, Node};

const MAX_PACKAGE: u64 = 75_000_000;
const MAX_ROWS: usize = 2_000;
const MAX_COLUMNS: usize = 64;
const MAX_CELL: usize = 2_000;
const MAX_CELLS: usize = 16_000;
const MAX_TEXT: usize = 250_000;
const TOO_LARGE: &str = "This document is too large.";
const NO_PART: &str = "This part of the document is unavailable.";
/// The largest preview picture of a Pages document.
const MOST_PREVIEW: u64 = 20_000_000;

fn unreadable<E>(_: E) -> Error {
    Error::new(422, "This document can’t be read.")
}

struct Package<'a> {
    zip: ZipArchive<Cursor<&'a [u8]>>,
    names: HashSet<String>,
}

fn children<'a>(node: Node<'a>, name: &'static str) -> impl Iterator<Item = Node<'a>> {
    node.children().filter(move |n| n.name() == name)
}


/// The first child along a path of names.
fn at<'a>(node: Node<'a>, path: &[&'static str]) -> Option<Node<'a>> {
    path.iter().try_fold(node, |node, name| children(node, name).next())
}

fn paragraph(node: Node) -> String {
    node.outermost(&["t"]).map(Node::text).collect()
}

fn number(value: Option<&str>, default: i64) -> i64 {
    value.filter(|v| v.len() <= 13).and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn on(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true"))
}

fn off(value: Option<&str>) -> bool {
    matches!(value, Some("0" | "false"))
}

impl<'a> Package<'a> {
    fn open(data: &'a [u8]) -> Result<Self> {
        let mut zip = ZipArchive::new(Cursor::new(data)).map_err(unreadable)?;
        let (mut total, mut names) = (0u64, HashSet::new());
        valid(zip.len() <= 3000, TOO_LARGE)?;
        for index in 0..zip.len() {
            let file = zip.by_index_raw(index).map_err(unreadable)?;
            total = total.saturating_add(file.size());
            if !file.is_dir() {
                names.insert(file.name().to_string());
            }
        }
        valid(total <= MAX_PACKAGE, TOO_LARGE)?;
        Ok(Self { zip, names })
    }

    fn bytes(&mut self, name: &str, limit: u64) -> Result<Vec<u8>> {
        valid(self.names.contains(name), "Document content missing.")?;
        let mut data = vec![];
        let file = self.zip.by_name(name).map_err(unreadable)?;
        // The total was checked with the declared sizes, so no part may unpack to more than its own.
        let declared = file.size();
        valid(declared <= limit, TOO_LARGE)?;
        file.take(declared + 1).read_to_end(&mut data).map_err(unreadable)?;
        valid(data.len() as u64 <= declared, "This document can’t be read.")?;
        Ok(data)
    }

    fn xml(&mut self, name: &str) -> Result<String> {
        let data = self.bytes(name, MAX_PACKAGE)?;
        let text = String::from_utf8(data).map_err(unreadable)?;
        Ok(text.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(text))
    }

    /// Targets inside this package by relationship id.
    fn relations(&mut self, name: &str) -> Result<HashMap<String, String>> {
        let (folder, file) = name.rsplit_once('/').unwrap_or(("", name));
        let list = join(folder, &format!("_rels/{file}.rels"));
        let mut links = HashMap::new();
        if !self.names.contains(&list) {
            return Ok(links);
        }
        let text = self.xml(&list)?;
        for item in Document::parse(&text)?.root().children() {
            let target = item.attribute("Target").unwrap_or("");
            if item.attribute("TargetMode") == Some("External") || target.contains(':') {
                continue;
            }
            let target = join(folder, target);
            if self.names.contains(&target) {
                links.insert(item.attribute("Id").unwrap_or("").into(), target);
            }
        }
        Ok(links)
    }

    /// The label and file of every visible part, in reading order.
    fn pages(&mut self, format: &str) -> Result<Vec<(String, String)>> {
        static SHEET: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^xl/worksheets/sheet\d+\.xml$").expect("sheet"));
        static SLIDE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^ppt/slides/slide\d+\.xml$").expect("slide"));
        let (manifest, tag, pattern): (_, &'static [&'static str], _) = match format {
            "docx" => return Ok(vec![("Document".into(), "word/document.xml".into())]),
            "odt" => return Ok(vec![("Document".into(), "content.xml".into())]),
            "xlsx" => ("xl/workbook.xml", &["sheet"], &*SHEET),
            _ => ("ppt/presentation.xml", &["sldId"], &*SLIDE),
        };
        if !self.names.contains(manifest) {
            let mut parts: Vec<_> = self.names.iter().filter(|name| pattern.is_match(name)).cloned().collect();
            parts.sort_by_key(|name| (name.len(), name.clone()));
            return Ok(parts.into_iter().map(|part| (String::new(), part)).collect());
        }
        let links = self.relations(manifest)?;
        let text = self.xml(manifest)?;
        let (mut pages, mut seen) = (vec![], HashSet::new());
        for item in Document::parse(&text)?.root().outermost(tag) {
            if item.attribute("state").is_some_and(|state| state != "visible") {
                continue;
            }
            let link = item.attributes().find(|(name, _)| name.ends_with(":id"));
            if let Some(target) = link.and_then(|(_, link)| links.get(link))
                && pattern.is_match(target)
                && seen.insert(target.clone())
            {
                pages.push((clip(item.attribute("name").unwrap_or(""), 100), target.clone()));
            }
        }
        Ok(pages)
    }

    fn book(&mut self) -> Result<Book> {
        Ok(Book { strings: self.strings()?, styles: self.styles()? })
    }

    /// What each cell style means, by its place in the list.
    fn styles(&mut self) -> Result<Vec<Style>> {
        const PATH: &str = "xl/styles.xml";
        if !self.names.contains(PATH) {
            return Ok(vec![]);
        }
        // Some workbooks, mostly old ones from a Mac, count their days from 1904.
        let mut epoch = 0;
        if self.names.contains("xl/workbook.xml") {
            let text = self.xml("xl/workbook.xml")?;
            let document = Document::parse(&text)?;
            if children(document.root(), "workbookPr").any(|node| on(node.attribute("date1904"))) {
                epoch = 1462;
            }
        }
        let text = self.xml(PATH)?;
        let document = Document::parse(&text)?;
        let list = |name| children(document.root(), name).next().into_iter().flat_map(Node::children);
        let codes: HashMap<i64, &str> = list("numFmts")
            .filter_map(|node| Some((number(node.attribute("numFmtId"), -1), node.attribute("formatCode")?)))
            .collect();
        let styles = list("cellXfs").take(65_536).map(|node| {
            let id = number(node.attribute("numFmtId"), 0);
            style(id, codes.get(&id).copied(), epoch)
        });
        Ok(styles.collect())
    }

    fn strings(&mut self) -> Result<Vec<String>> {
        const PATH: &str = "xl/sharedStrings.xml";
        if !self.names.contains(PATH) {
            return Ok(vec![]);
        }
        let text = self.xml(PATH)?;
        Ok(children(Document::parse(&text)?.root(), "si").map(paragraph).collect())
    }

    /// Notes belong to one slide. A part in `seen` is not read again.
    fn speaker_notes(&mut self, name: &str, seen: &mut HashSet<String>) -> Result<Vec<String>> {
        static NOTES: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^ppt/notesSlides/notesSlide\d+\.xml$").expect("notes"));
        let Some(target) = self.relations(name)?.into_values().find(|target| NOTES.is_match(target)) else {
            return Ok(vec![]);
        };
        if !seen.insert(target.clone()) {
            return Ok(vec![]);
        }
        let text = self.xml(&target)?;
        let document = Document::parse(&text)?;
        let body = |shape: &Node| {
            at(*shape, &["nvSpPr", "nvPr", "ph"]).is_some_and(|holder| holder.attribute("type") == Some("body"))
        };
        let lines = document.root().outermost(&["sp"]).filter(body).flat_map(|shape| shape.outermost(&["p"]));
        Ok(lines.map(|line| paragraph(line).trim().to_string()).filter(|line| !line.is_empty()).collect())
    }
}

/// `target` seen from `folder`, as a path inside the package.
fn join(folder: &str, target: &str) -> String {
    let mut parts: Vec<&str> = if target.starts_with('/') { vec![] } else { folder.split('/').collect() };
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    parts.retain(|part| !part.is_empty());
    parts.join("/")
}

fn column(reference: &str) -> Option<usize> {
    let letters = reference.bytes().take(3).map(|b| b.to_ascii_uppercase()).take_while(u8::is_ascii_uppercase);
    letters.fold(0, |sum, letter| sum * 26 + usize::from(letter - b'A') + 1).checked_sub(1)
}

/// What the sheets of a workbook share.
#[derive(Default)]
struct Book {
    strings: Vec<String>,
    styles: Vec<Style>,
}

struct Row {
    number: i64,
    cells: Vec<String>,
    /// Columns past the limit were left out.
    more: bool,
}

/// How a number cell is meant to be read. A spreadsheet stores both as bare numbers.
#[derive(Clone, Copy)]
enum Style {
    Plain,
    /// Days, and how many the workbook's first day lies after the usual one.
    Date(i64),
    Percent,
}

/// From the number format's code, without its quoted, escaped and bracketed parts.
fn style(id: i64, code: Option<&str>, epoch: i64) -> Style {
    let Some(code) = code else {
        return match id {
            9 | 10 => Style::Percent,
            14..=17 | 22 => Style::Date(epoch),
            _ => Style::Plain,
        };
    };
    static ASIDE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""[^"]*"|\[[^\]]*\]|[\\_*]."#).expect("format"));
    let code = ASIDE.replace_all(code, "").to_ascii_lowercase();
    if code.contains('%') {
        Style::Percent
    } else if code.contains(['y', 'd']) {
        Style::Date(epoch)
    } else {
        Style::Plain
    }
}

/// The number as the spreadsheet would show it, where its format says it is a date or a percentage.
fn styled(raw: &str, style: Style) -> Option<String> {
    let value: f64 = raw.parse().ok().filter(|value: &f64| value.is_finite())?;
    match style {
        Style::Plain => None,
        // Twelve digits are what is meant: 0.07 times 100 is 7.
        Style::Percent => Some(format!("{}%", format!("{:.11e}", value * 100.0).parse::<f64>().ok()?)),
        Style::Date(epoch) => {
            // Day 61 is the first after a 29 February 1900 that spreadsheets count and never was.
            let value = value + epoch as f64;
            (61.0..3_000_000.0).contains(&value).then_some(())?;
            let minutes = (value * 1440.0).round() as i64;
            let start = chrono::NaiveDate::from_ymd_opt(1899, 12, 30)?.and_hms_opt(0, 0, 0)?;
            let moment = start.checked_add_signed(chrono::TimeDelta::try_minutes(minutes)?)?;
            let form = if minutes % 1440 == 0 { "%Y-%m-%d" } else { "%Y-%m-%d %H:%M" };
            Some(moment.format(form).to_string())
        }
    }
}

/// Passes on rows with their real numbers until `each` has enough. Sparse columns keep their
/// positions. One long string can be shared by every cell, so a row is cut at `MAX_TEXT`.
fn rows(sheet: Node, book: &Book, formulas: bool, limit: usize, mut each: impl FnMut(Row) -> bool) {
    let mut hidden = HashSet::new();
    for group in sheet.outermost(&["col"]).filter(|group| on(group.attribute("hidden"))).take(16_384) {
        let first = number(group.attribute("min"), 0).max(1) as usize - 1;
        let last = (number(group.attribute("max"), 0).max(0) as usize).min(limit);
        hidden.extend(first..last);
    }
    for (index, row) in sheet.outermost(&["row"]).enumerate() {
        if on(row.attribute("hidden")) {
            continue;
        }
        let (mut cells, mut more, mut left): (Vec<String>, bool, usize) = (vec![], false, MAX_TEXT);
        for cell in children(row, "c") {
            let position = column(cell.attribute("r").unwrap_or("")).unwrap_or(cells.len());
            if position >= limit {
                more = true;
                continue;
            }
            if hidden.contains(&position) {
                continue;
            }
            let value = |name| children(cell, name).next().map_or("", Node::text);
            let (raw, formula) = (value("v"), value("f"));
            // A formula that was never worked out has only itself to show.
            let cached = children(cell, "v").next().is_some();
            let shown: Cow<str> = if !formula.is_empty() && (formulas || !cached) {
                format!("={}", clip(formula, left)).into()
            } else {
                match cell.attribute("t") {
                    Some("s") => raw.parse().ok().and_then(|slot: usize| book.strings.get(slot)).map_or("", String::as_str).into(),
                    Some("inlineStr") => paragraph(cell).into(),
                    Some("b") => if raw == "1" { "TRUE" } else { "FALSE" }.into(),
                    None | Some("n") => {
                        let slot = number(cell.attribute("s"), 0).max(0) as usize;
                        book.styles.get(slot).and_then(|style| styled(raw, *style)).map_or(raw.into(), Cow::from)
                    }
                    _ => raw.into(),
                }
            };
            let shown = clip(&shown, left);
            left -= shown.chars().count();
            if cells.len() <= position {
                cells.resize(position + 1, String::new());
            }
            cells[position] = shown;
        }
        let row = Row { number: number(row.attribute("r"), index as i64 + 1), cells, more };
        if (row.more || !row.cells.is_empty()) && !each(row) {
            return;
        }
    }
}

/// Lines up to a total length. The rest is dropped.
struct Lines {
    text: String,
    limit: usize,
    count: usize,
}

impl Lines {
    fn full(&self) -> bool {
        self.count > self.limit
    }

    fn push(&mut self, line: &str) {
        if !self.full() {
            self.count += line.chars().count() + 1;
            self.text += line;
            self.text.push('\n');
        }
    }
}

fn parse_text(data: &[u8], format: &str, limit: usize) -> Result<String> {
    let mut package = Package::open(data)?;
    let mut lines = Lines { text: String::new(), limit, count: 0 };
    let book = if format == "xlsx" { package.book()? } else { Book::default() };
    let mut noted = HashSet::new();
    for (index, (_, name)) in package.pages(format)?.into_iter().enumerate() {
        if lines.full() {
            break;
        }
        let source = package.xml(&name)?;
        let document = Document::parse(&source)?;
        let root = document.root();
        match format {
            "xlsx" => rows(root, &book, false, 1024, |row| {
                lines.push(&row.cells.join("\t"));
                !lines.full()
            }),
            "odt" => {
                for part in root.outermost(&["p"]) {
                    let text: String = part.descendants().filter(|n| n.is_text()).map(Node::text).collect();
                    lines.push(&text);
                }
            }
            "pptx" => {
                if off(root.attribute("show")) {
                    continue;
                }
                let mut slide = slide_lines(root);
                let notes = package.speaker_notes(&name, &mut noted)?;
                if !notes.is_empty() {
                    slide.push("Speaker notes".into());
                    slide.extend(notes);
                }
                slide.retain(|line| !line.trim().is_empty());
                if !slide.is_empty() {
                    lines.push(&format!("Slide {}", index + 1));
                    slide.iter().for_each(|line| lines.push(line));
                }
            }
            _ => root.outermost(&["p"]).for_each(|part| lines.push(&paragraph(part))),
        }
    }
    Ok(lines.text.trim().to_string())
}

fn parse_transcript(data: &[u8], limit: usize) -> Result<String> {
    let mut package = Package::open(data)?;
    let mut text = String::new();
    for (_, name) in package.pages("docx")? {
        let source = package.xml(&name)?;
        let document = Document::parse(&source)?;
        for part in document.root().outermost(&["p"]) {
            if text.len() >= limit {
                break;
            }
            for node in part.descendants() {
                match node.name() {
                    "t" => text.push_str(node.text()),
                    "br" | "cr" => text.push('\n'),
                    "tab" => text.push('\t'),
                    _ => {}
                }
            }
            text.push('\n');
        }
    }
    Ok(text.trim().to_string())
}

fn parse_quick_look(data: &[u8]) -> Result<Option<Vec<u8>>> {
    const PATH: &str = "QuickLook/Preview.pdf";
    let mut package = Package::open(data)?;
    if package.names.contains(PATH) { package.bytes(PATH, MOST_PREVIEW).map(Some) } else { Ok(None) }
}

fn slide_lines(root: Node) -> Vec<String> {
    let mut lines = vec![];
    for shape in root.outermost(&["tbl", "sp"]) {
        match shape.name() {
            "tbl" => lines.extend(
                children(shape, "tr").map(|row| children(row, "tc").map(paragraph).collect::<Vec<_>>().join("\t")),
            ),
            "sp" => lines.extend(shape.outermost(&["p"]).map(paragraph)),
            _ => {}
        }
    }
    lines
}

/// Rows for the viewer, up to what it can show.
#[derive(Default)]
pub struct Grid {
    rows: Vec<Value>,
    size: usize,
    width: usize,
    clipped: bool,
}

impl Grid {
    /// The most a viewer needs of one row and one value.
    pub const COLUMNS: usize = MAX_COLUMNS;
    pub const CELL: usize = MAX_CELL;

    /// False once nothing more fits.
    pub fn push(&mut self, number: i64, mut cells: Vec<String>, more: bool) -> bool {
        self.clipped |= more || cells.len() > MAX_COLUMNS;
        cells.truncate(MAX_COLUMNS);
        let area = (self.rows.len() + 1) * self.width.max(cells.len());
        self.size += cells.iter().map(|cell| cell.chars().count().min(MAX_CELL)).sum::<usize>();
        if self.rows.len() >= MAX_ROWS || area > MAX_CELLS || self.size > MAX_TEXT {
            self.clipped = true;
            return false;
        }
        self.clipped |= cells.iter().any(|cell| cell.chars().count() > MAX_CELL);
        self.width = self.width.max(cells.len());
        let cells: Vec<String> = cells.iter().map(|cell| clip(cell, MAX_CELL)).collect();
        self.rows.push(json!([number, cells]));
        true
    }

    pub fn view(self) -> Value {
        json!({"kind": "grid", "rows": self.rows, "width": self.width, "clipped": self.clipped})
    }
}

fn word(root: Node) -> Result<Value> {
    let body = children(root, "body").next().ok_or_else(|| Error::new(422, "This document has no readable body."))?;
    let (mut blocks, mut size, mut clipped) = (vec![], 0, false);
    for node in body.children() {
        if blocks.len() >= 2000 || size >= MAX_TEXT {
            clipped = true;
            break;
        }
        match node.name() {
            "p" => {
                let style = at(node, &["pPr", "pStyle"]).and_then(|style| style.attributes().next());
                let kind = match style.map(|(_, style)| style.to_lowercase()).as_deref() {
                    Some("title" | "heading1") => "h2",
                    Some("subtitle" | "heading2") => "h3",
                    Some("heading3") => "h4",
                    Some("quote") => "blockquote",
                    Some("listbullet") => "bullet",
                    _ => "p",
                };
                let value = paragraph(node);
                if !value.is_empty() {
                    blocks.push(json!([kind, clip(&value, MAX_TEXT - size)]));
                    size += value.chars().count();
                }
            }
            "tbl" => {
                let mut table: Vec<Vec<String>> = vec![];
                for row in children(node, "tr") {
                    if table.len() >= 200 || size >= MAX_TEXT {
                        clipped = true;
                        break;
                    }
                    let values: Vec<String> = children(row, "tc").map(paragraph).collect();
                    clipped |= values.len() > MAX_COLUMNS || values.iter().any(|v| v.chars().count() > MAX_CELL);
                    let values: Vec<String> = values.iter().take(MAX_COLUMNS).map(|v| clip(v, MAX_CELL)).collect();
                    size += values.iter().map(|v| v.chars().count() + 1).sum::<usize>();
                    table.push(values);
                }
                blocks.push(json!(["table", table]));
            }
            _ => {}
        }
    }
    Ok(json!({"kind": "word", "blocks": blocks, "clipped": clipped || size > MAX_TEXT}))
}

/// Text and positions of one slide. A placeholder without a position gets a readable layout in the interface.
fn deck(package: &mut Package, root: Node, name: &str) -> Result<Value> {
    if off(root.attribute("show")) {
        return Ok(json!({"kind": "deck", "shapes": [], "tables": [], "notes": "", "hidden": true, "clipped": false,
            "ratio": 16.0 / 9.0}));
    }
    let (mut wide, mut high) = (0.0, 0.0);
    if package.names.contains("ppt/presentation.xml") {
        let text = package.xml("ppt/presentation.xml")?;
        let document = Document::parse(&text)?;
        if let Some(size) = children(document.root(), "sldSz").next() {
            (wide, high) = (number(size.attribute("cx"), 0) as f64, number(size.attribute("cy"), 0) as f64);
        }
    }
    let sized = wide > 0.0 && high > 0.0;
    let (mut shapes, mut tables, mut cells, mut clipped) = (vec![], vec![], 0, false);
    for shape in root.outermost(&["sp"]) {
        if shapes.len() >= 60 {
            clipped = true;
            break;
        }
        let text = shape.outermost(&["p"]).map(paragraph).collect::<Vec<_>>().join("\n");
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let kind = at(shape, &["nvSpPr", "nvPr", "ph"]).and_then(|holder| holder.attribute("type")).unwrap_or("");
        let place = at(shape, &["spPr", "xfrm", "off"]).zip(at(shape, &["spPr", "xfrm", "ext"])).filter(|_| sized);
        let share = |node: Node, name: &str, whole: f64| number(node.attribute(name), 0) as f64 / whole;
        let place = place.map(|(from, size)| {
            [share(from, "x", wide), share(from, "y", high), share(size, "cx", wide), share(size, "cy", high)]
        });
        let fits = |b: &[f64; 4]| b.iter().all(|n| (0.0..=1.0).contains(n)) && b[2] > 0.02 && b[3] > 0.02;
        let place = place.filter(fits).map(|b| b.map(|n| (n * 100_000.0).round() / 1000.0));
        clipped |= text.chars().count() > 4000;
        shapes.push(json!({"title": matches!(kind, "title" | "ctrTitle"),
            "center": matches!(kind, "ctrTitle" | "subTitle"), "text": clip(text, 4000), "box": place}));
    }
    for node in root.outermost(&["tbl"]) {
        if tables.len() >= 6 {
            clipped = true;
            break;
        }
        let mut table: Vec<Vec<String>> = vec![];
        for row in children(node, "tr") {
            let values: Vec<String> = children(row, "tc").take(MAX_COLUMNS + 1).map(paragraph).collect();
            if table.len() >= 200 || cells + values.len() > 1000 {
                clipped = true;
                break;
            }
            cells += values.len();
            clipped |= values.len() > MAX_COLUMNS || values.iter().any(|v| v.chars().count() > 250);
            table.push(values.iter().take(MAX_COLUMNS).map(|v| clip(v, 250)).collect());
        }
        if !table.is_empty() {
            tables.push(table);
        }
    }
    let notes = package.speaker_notes(name, &mut HashSet::new())?.join("\n");
    clipped |= notes.chars().count() > 25_000;
    let ratio = if sized { (wide / high).clamp(0.5, 3.0) } else { 16.0 / 9.0 };
    Ok(json!({"kind": "deck", "shapes": shapes, "notes": clip(&notes, 25_000), "tables": tables, "clipped": clipped,
        "ratio": ratio}))
}

fn parse_preview(data: &[u8], format: &str, index: usize, formulas: bool) -> Result<Value> {
    let mut package = Package::open(data)?;
    let pages = package.pages(format)?;
    let Some((label, part)) = pages.get(index) else {
        return Err(Error::new(422, NO_PART));
    };
    let source = package.xml(part)?;
    let document = Document::parse(&source)?;
    let root = document.root();
    let mut view = match format {
        "xlsx" => {
            let mut grid = Grid::default();
            rows(root, &package.book()?, formulas, MAX_COLUMNS, |row| grid.push(row.number, row.cells, row.more));
            grid.view()
        }
        "pptx" => deck(&mut package, root, part)?,
        _ => word(root)?,
    };
    view["count"] = pages.len().into();
    view["label"] = label.as_str().into();
    Ok(view)
}

/// The first thing a program of Mercury does: as a reading process it reads files, Office files
/// among them, and ends here.
pub fn answer_if_asked() {
    reading::answer_if_asked(job);
}

/// What the reading process does for this crate.
fn job(kind: &[String], data: &[u8]) -> std::result::Result<Vec<u8>, Why> {
    let word = |at: usize| kind.get(at).map_or("", String::as_str);
    let number = |at: usize| word(at).parse::<usize>().unwrap_or(0);
    // Word, Excel and PowerPoint put a document with a password into an older kind of container.
    if data.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        let name: Vec<u8> = "EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let locked = data.windows(name.len()).any(|window| window == name);
        return Err(if locked { Why::Password } else { Why::Damaged });
    }
    let why = |error: Error| if error.message == TOO_LARGE { Why::TooLarge } else { Why::Damaged };
    // One line or cell can hold far more than was asked for.
    let short = |text: String, most: usize| clip(&text, most).into_bytes();
    match word(0) {
        "office-text" => {
            // OpenDocument says in its list of parts that they are encrypted.
            let mut package = Package::open(data).map_err(why)?;
            if package.names.contains("META-INF/manifest.xml") && package.xml("META-INF/manifest.xml").is_ok_and(|list| list.contains("encryption-data")) {
                return Err(Why::Password);
            }
            let limit = number(2);
            parse_text(data, word(1), limit).map(|text| short(text, limit.saturating_add(1))).map_err(why)
        }
        "office-transcript" => parse_transcript(data, number(1)).map(|text| short(text, number(1).saturating_add(1))).map_err(why),
        "office-quick-look" => Ok(parse_quick_look(data).map_err(why)?.unwrap_or_default()),
        "office-preview" => match parse_preview(data, word(1), number(2), word(3) == "true") {
            Ok(view) => Ok(view.to_string().into_bytes()),
            Err(error) if error.message == NO_PART => Ok(b"null".to_vec()),
            Err(error) => Err(why(error)),
        },
        _ => Err(Why::Damaged),
    }
}

/// A file that was not read, as the refusal a person sees.
pub fn told(why: Why) -> Error {
    Error::new(if why == Why::Unavailable { 503 } else { 422 }, why.sentence())
}

/// Room for `characters` of any kind.
fn room(characters: usize) -> usize {
    characters.saturating_mul(4).saturating_add(1 << 20)
}

/// The readable text of a document, a little over `limit` characters at most when there is more.
pub fn read(data: &[u8], format: &str, limit: usize) -> std::result::Result<String, Why> {
    let text = reading::lent(&["office-text", format, &limit.to_string()], data, room(limit))?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// Like [`read`], with the refusal a person sees.
pub fn text(data: &[u8], format: &str, limit: usize) -> Result<String> {
    read(data, format, limit).map_err(told)
}

/// The words of a transcript saved as a Word document. A line break inside a paragraph stays one,
/// because it parts a name from what was said.
pub fn transcript_text(data: &[u8], limit: usize) -> Result<String> {
    let text = reading::lent(&["office-transcript", &limit.to_string()], data, room(limit)).map_err(told)?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// The PDF preview inside a Pages document.
pub fn quick_look(data: &[u8]) -> std::result::Result<Option<Vec<u8>>, Why> {
    let preview = reading::lent(&["office-quick-look"], data, MOST_PREVIEW as usize + (1 << 20))?;
    Ok((!preview.is_empty()).then_some(preview))
}

/// One sheet, slide or document for the file viewer.
pub fn preview(data: &[u8], format: &str, index: usize, formulas: bool) -> Result<Value> {
    let view = reading::lent(&["office-preview", format, &index.to_string(), &formulas.to_string()], data, room(MAX_TEXT) * 4).map_err(told)?;
    let view: Value = serde_json::from_slice(&view).map_err(|_| told(Why::Damaged))?;
    valid(!view.is_null(), NO_PART)?;
    Ok(view)
}
