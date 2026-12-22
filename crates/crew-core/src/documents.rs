//! Writes a page as a Word or PDF file.

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::error::{Error, Result};

fn failed<E>(_: E) -> Error {
    Error::new(500, "This file could not be prepared.")
}

/// Text that is safe inside XML. Control characters have no form there, so they are left out.
fn xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\t' => out += "    ",
            '\0'..='\x1f' | '\u{fffe}' | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

pub fn word(title: &str, text: &str) -> Result<Vec<u8>> {
    const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
    const MAIN: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    const TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    const LINK: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
    let line = |style: &str, text: &str| {
        format!("<w:p>{style}<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>", xml(text))
    };
    let mut body = line("<w:pPr><w:pStyle w:val=\"Title\"/></w:pPr>", title);
    text.lines().for_each(|part| body += &line("", part));
    let files = [
        (
            "[Content_Types].xml",
            format!(
                "<Types xmlns=\"{PACKAGE}/content-types\"><Default Extension=\"rels\" \
                 ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
                 <Override PartName=\"/word/document.xml\" ContentType=\"{TYPE}.document.main+xml\"/>\
                 <Override PartName=\"/word/styles.xml\" ContentType=\"{TYPE}.styles+xml\"/></Types>"
            ),
        ),
        (
            "_rels/.rels",
            format!(
                "<Relationships xmlns=\"{PACKAGE}/relationships\"><Relationship Id=\"rId1\" \
                 Type=\"{LINK}/officeDocument\" Target=\"word/document.xml\"/></Relationships>"
            ),
        ),
        (
            "word/_rels/document.xml.rels",
            format!(
                "<Relationships xmlns=\"{PACKAGE}/relationships\"><Relationship Id=\"rId1\" \
                 Type=\"{LINK}/styles\" Target=\"styles.xml\"/></Relationships>"
            ),
        ),
        (
            "word/styles.xml",
            format!(
                "<w:styles xmlns:w=\"{MAIN}\"><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\">\
                 <w:name w:val=\"Normal\"/></w:style><w:style w:type=\"paragraph\" w:styleId=\"Title\">\
                 <w:name w:val=\"Title\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:spacing w:after=\"240\"/></w:pPr>\
                 <w:rPr><w:b/><w:sz w:val=\"40\"/></w:rPr></w:style></w:styles>"
            ),
        ),
        ("word/document.xml", format!("<w:document xmlns:w=\"{MAIN}\"><w:body>{body}</w:body></w:document>")),
    ];
    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    for (name, content) in files {
        zip.start_file(name, SimpleFileOptions::default()).map_err(failed)?;
        zip.write_all(format!("{HEAD}{content}").as_bytes()).map_err(failed)?;
    }
    Ok(zip.finish().map_err(failed)?.into_inner())
}

/// Helvetica widths of the characters from space to `~`, in thousandths of the text size.
const WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556,
    556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833,
    722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556,
    556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334,
    260, 334, 584,
];

/// The byte for a character in the encoding the built-in PDF fonts use.
fn latin(c: char) -> Option<u8> {
    const HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    match c {
        ' '..='~' | '\u{a0}'..='\u{ff}' => Some(c as u32 as u8),
        '\u{81}' | '\u{8d}' | '\u{8f}' | '\u{90}' | '\u{9d}' => None,
        c => HIGH.chars().position(|high| high == c).map(|at| 0x80 + at as u8),
    }
}

fn width(line: &[u8]) -> u32 {
    let one = |byte: &u8| WIDTHS.get(usize::from(*byte).wrapping_sub(32)).map_or(600, |w| u32::from(*w));
    line.iter().map(one).sum()
}

/// Lines no wider than the page. A word longer than a line is broken.
fn wrap(line: &[u8], limit: u32) -> Vec<Vec<u8>> {
    let mut out = vec![vec![]];
    for word in line.split(|byte| *byte == b' ') {
        let last = out.last_mut().expect("a line");
        let gap: &[u8] = if last.is_empty() { b"" } else { b" " };
        if width(last) + width(gap) + width(word) <= limit {
            last.extend([gap, word].concat());
            continue;
        }
        if !last.is_empty() {
            out.push(vec![]);
        }
        for byte in word {
            if width(out.last().expect("a line")) + width(&[*byte]) > limit {
                out.push(vec![]);
            }
            out.last_mut().expect("a line").push(*byte);
        }
    }
    out
}

pub fn pdf(title: &str, text: &str) -> Result<Vec<u8>> {
    const LINES: usize = 47;
    // 495 points at 11 points, in thousandths of the text size.
    const LIMIT: u32 = 45_000;
    let lost = |c: char| !c.is_control() && latin(c).is_none();
    // The built-in fonts have no other letters. The page says so instead of losing them silently.
    let note = if title.contains(lost) || text.chars().any(|c| c != '\t' && lost(c)) {
        "Some characters of this page can't be shown in a PDF and appear as a question mark."
    } else {
        ""
    };
    let mut lines = vec![];
    for line in [title, note, ""].into_iter().chain(text.lines()) {
        let clean = line.replace('\t', "    ");
        let bytes: Vec<u8> = clean.chars().filter(|c| !c.is_control()).map(|c| latin(c).unwrap_or(b'?')).collect();
        lines.extend(wrap(&bytes, LIMIT));
    }
    let pages: Vec<_> = lines.chunks(LINES).collect();
    let kids: Vec<String> = (0..pages.len()).map(|page| format!("{} 0 R", 4 + page * 2)).collect();
    let mut objects = vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        format!("<</Type/Pages/Count {}/Kids[{}]>>", pages.len(), kids.join(" ")).into_bytes(),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".to_vec(),
    ];
    for (index, page) in pages.iter().enumerate() {
        objects.push(
            format!(
                "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</Font<</F1 3 0 R>>>>/Contents {} 0 R>>",
                5 + index * 2
            )
            .into_bytes(),
        );
        let mut content = b"BT /F1 11 Tf 16 TL 50 790 Td\n".to_vec();
        for line in *page {
            let hex = line.iter().fold(String::new(), |mut hex, byte| {
                let _ = write!(hex, "{byte:02x}");
                hex
            });
            content.extend(format!("<{hex}> Tj T*\n").into_bytes());
        }
        content.extend(b"ET");
        let mut stream = format!("<</Length {}>>stream\n", content.len()).into_bytes();
        stream.extend(content);
        stream.extend(b"\nendstream");
        objects.push(stream);
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut places = vec![];
    for (index, object) in objects.iter().enumerate() {
        places.push(out.len());
        out.extend(format!("{} 0 obj\n", index + 1).into_bytes());
        out.extend(object);
        out.extend(b"\nendobj\n");
    }
    let start = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
    places.iter().for_each(|place| out.extend(format!("{place:010} 00000 n \n").into_bytes()));
    let end = format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n", objects.len() + 1);
    out.extend(end.into_bytes());
    Ok(out)
}
