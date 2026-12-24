//! A Word file: a title, then headings, paragraphs, lists, quotes, code and tables.

use std::fmt::Write as _;

use super::markdown::{Block, Run, Runs, runs};
use super::{content_types, relations, xml, zipped};
use crate::error::Result;

const MAIN: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

fn run(run: &Run) -> String {
    let mut marks = String::new();
    if run.code {
        marks += "<w:rFonts w:ascii=\"Menlo\" w:hAnsi=\"Menlo\" w:cs=\"Menlo\"/>";
    }
    if run.bold {
        marks += "<w:b/>";
    }
    if run.italic {
        marks += "<w:i/>";
    }
    let marks = if marks.is_empty() { marks } else { format!("<w:rPr>{marks}</w:rPr>") };
    format!("<w:r>{marks}<w:t xml:space=\"preserve\">{}</w:t></w:r>", xml(&run.text))
}

/// `lines` stay apart inside one paragraph.
fn paragraph(style: &str, list: Option<(usize, usize)>, lines: &[Runs]) -> String {
    let mut marks = if style.is_empty() { String::new() } else { format!("<w:pStyle w:val=\"{style}\"/>") };
    if let Some((level, id)) = list {
        let _ = write!(marks, "<w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{id}\"/></w:numPr>");
    }
    let marks = if marks.is_empty() { marks } else { format!("<w:pPr>{marks}</w:pPr>") };
    let lines: Vec<String> = lines.iter().map(|line| line.iter().map(run).collect()).collect();
    format!("<w:p>{marks}{}</w:p>", lines.join("<w:r><w:br/></w:r>"))
}

fn table(rows: &[Vec<String>]) -> String {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    // The width of the text on the page, in twentieths of a point.
    let width = 9026 / columns;
    let edge = |side: &str| format!("<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"BFBFBF\"/>");
    let edges: String = ["top", "left", "bottom", "right", "insideH", "insideV"].map(edge).concat();
    let mut out = format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"5000\" w:type=\"pct\"/><w:tblBorders>{edges}</w:tblBorders></w:tblPr><w:tblGrid>"
    );
    out += &format!("<w:gridCol w:w=\"{width}\"/>").repeat(columns);
    out += "</w:tblGrid>";
    for (index, row) in rows.iter().enumerate() {
        out += "<w:tr>";
        for column in 0..columns {
            let mut cell = runs(row.get(column).map_or("", String::as_str));
            cell.iter_mut().for_each(|run| run.bold |= index == 0);
            let _ = write!(
                out,
                "<w:tc><w:tcPr><w:tcW w:w=\"{width}\" w:type=\"dxa\"/></w:tcPr>{}</w:tc>",
                paragraph("", None, &[cell])
            );
        }
        out += "</w:tr>";
    }
    // Word wants a paragraph between two tables and after the last one.
    out + "</w:tbl><w:p/>"
}

fn styles() -> String {
    let mut out = format!(
        "<w:styles xmlns:w=\"{MAIN}\"><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\">\
         <w:name w:val=\"Normal\"/><w:pPr><w:spacing w:after=\"120\"/></w:pPr></w:style>"
    );
    // Id, name, space before, text marks.
    let kinds = [
        ("Title", "Title", 0, "<w:b/><w:sz w:val=\"40\"/>"),
        ("Heading1", "heading 1", 240, "<w:b/><w:sz w:val=\"32\"/>"),
        ("Heading2", "heading 2", 200, "<w:b/><w:sz w:val=\"28\"/>"),
        ("Heading3", "heading 3", 160, "<w:b/><w:sz w:val=\"24\"/>"),
        ("Quote", "Quote", 0, "<w:i/>"),
        ("Code", "Code", 0, "<w:rFonts w:ascii=\"Menlo\" w:hAnsi=\"Menlo\" w:cs=\"Menlo\"/><w:sz w:val=\"18\"/>"),
        ("ListBullet", "List Bullet", 0, ""),
        ("ListNumber", "List Number", 0, ""),
    ];
    for (id, name, before, marks) in kinds {
        let _ = write!(
            out,
            "<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/>\
             <w:next w:val=\"Normal\"/><w:pPr><w:spacing w:before=\"{before}\" w:after=\"120\"/></w:pPr>\
             <w:rPr>{marks}</w:rPr></w:style>"
        );
    }
    out + "</w:styles>"
}

/// Bullets are list 1. Every numbered list is its own, so that it starts where it says.
fn numbering(starts: &[u32]) -> String {
    let levels = |format: &str, text: fn(usize) -> String| {
        (0..7).fold(String::new(), |mut out, level| {
            let _ = write!(
                out,
                "<w:lvl w:ilvl=\"{level}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{format}\"/>\
                 <w:lvlText w:val=\"{}\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>",
                text(level),
                720 * (level + 1)
            );
            out
        })
    };
    let mut out = format!(
        "<w:numbering xmlns:w=\"{MAIN}\"><w:abstractNum w:abstractNumId=\"0\">{}</w:abstractNum>\
         <w:abstractNum w:abstractNumId=\"1\">{}</w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>",
        levels("bullet", |_| "•".into()),
        levels("decimal", |level| format!("%{}.", level + 1)),
    );
    for (index, start) in starts.iter().enumerate() {
        let _ = write!(
            out,
            "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"1\"/><w:lvlOverride w:ilvl=\"0\">\
             <w:startOverride w:val=\"{start}\"/></w:lvlOverride></w:num>",
            index + 2
        );
    }
    out + "</w:numbering>"
}

fn package(body: &str, starts: &[u32]) -> Result<Vec<u8>> {
    let kind = |name: &str| format!("wordprocessingml.{name}");
    let document = format!(
        "<w:document xmlns:w=\"{MAIN}\"><w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/>\
         <w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"708\" \
         w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"
    );
    zipped(vec![
        content_types(
            &[],
            &[
                ("word/document.xml".into(), kind("document.main")),
                ("word/styles.xml".into(), kind("styles")),
                ("word/numbering.xml".into(), kind("numbering")),
            ],
        ),
        relations("_rels/.rels", &[("officeDocument", "word/document.xml".into())]),
        relations(
            "word/_rels/document.xml.rels",
            &[("styles", "styles.xml".into()), ("numbering", "numbering.xml".into())],
        ),
        ("word/styles.xml".into(), styles().into_bytes()),
        ("word/numbering.xml".into(), numbering(starts).into_bytes()),
        ("word/document.xml".into(), document.into_bytes()),
    ])
}

fn title_line(title: &str) -> String {
    paragraph("Title", None, &[vec![Run { text: title.into(), ..Run::default() }]])
}

/// Each line of `text` as it stands.
pub(super) fn plain(title: &str, text: &str) -> Result<Vec<u8>> {
    let mut body = title_line(title);
    for line in text.lines() {
        body += &paragraph("", None, &[vec![Run { text: line.into(), ..Run::default() }]]);
    }
    package(&body, &[])
}

pub(super) fn rich(title: &str, blocks: &[Block]) -> Result<Vec<u8>> {
    let mut body = title_line(title);
    let (mut starts, mut numbered) = (Vec::<u32>::new(), false);
    for block in blocks {
        let ordered = matches!(block, Block::Item { number: Some(_), .. });
        match block {
            Block::Heading(level, runs) => {
                body += &paragraph(&format!("Heading{}", (*level).min(3)), None, std::slice::from_ref(runs));
            }
            Block::Text(lines) => body += &paragraph("", None, lines),
            Block::Item { level, number: Some(number), runs } => {
                if !numbered {
                    starts.push(*number);
                }
                body += &paragraph("ListNumber", Some((*level, starts.len() + 1)), std::slice::from_ref(runs));
            }
            Block::Item { level, number: None, runs } => {
                body += &paragraph("ListBullet", Some((*level, 1)), std::slice::from_ref(runs));
            }
            Block::Quote(runs) => body += &paragraph("Quote", None, std::slice::from_ref(runs)),
            Block::Code(lines) => {
                for line in lines {
                    body += &paragraph("Code", None, &[vec![Run { text: line.clone(), ..Run::default() }]]);
                }
            }
            Block::Notes(text) => body += &paragraph("", None, &text.lines().map(runs).collect::<Vec<_>>()),
            Block::Table(rows) => body += &table(rows),
            Block::Picture { words, .. } => body += &paragraph("", None, &[runs(&format!("Picture: {words}"))]),
            Block::Rule => {}
        }
        // Items of one list, also with bullets under them, count on. Anything else starts anew.
        numbered = ordered || (numbered && matches!(block, Block::Item { level: 1.., .. }));
    }
    package(&body, &starts)
}
