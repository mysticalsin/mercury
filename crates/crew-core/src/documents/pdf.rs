//! A PDF: a title, then headings, paragraphs, lists, tables and code, in the fonts every PDF reader
//! has. Those hold the letters of western European languages. A text with other letters is refused
//! and names them: it is never written with holes or question marks.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::markdown::{Block, Run, Runs, runs};
use crate::error::{Error, Result};

const REGULAR: u8 = 1;
const BOLD: u8 = 2;
const ITALIC: u8 = 3;
const BOLD_ITALIC: u8 = 4;
const MONO: u8 = 5;
const FONTS: [&str; 5] = ["Helvetica", "Helvetica-Bold", "Helvetica-Oblique", "Helvetica-BoldOblique", "Courier"];

/// An A4 page in points, with the same margin on every side.
const TOP: f32 = 792.0;
const MARGIN: f32 = 50.0;
const WIDTH: f32 = 495.0;

/// Helvetica widths of the characters from space to `~`, in thousandths of the text size.
const PLAIN_WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556,
    556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833,
    722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556,
    556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334,
    260, 334, 584,
];
const BOLD_WIDTHS: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556,
    556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833,
    722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611,
    556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389,
    280, 389, 584,
];
/// The plain letter as wide as each accented one, from `À` to `ÿ`.
const BASE: &[u8; 64] = b"AAAAAAWCEEEEIIIIDNOOOOOxOUUUUYPbaaaaaamceeeeiiiionooooo+ouuuuypy";

/// The byte for a character in the encoding the built-in fonts use.
fn latin(c: char) -> Option<u8> {
    const HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    match c {
        ' '..='~' | '\u{a0}'..='\u{ff}' => Some(c as u32 as u8),
        '\u{81}' | '\u{8d}' | '\u{8f}' | '\u{90}' | '\u{9d}' => None,
        c => HIGH.chars().position(|high| high == c).map(|at| 0x80 + at as u8),
    }
}

/// The nearest signs the fonts have for a sign of typography they lack.
fn near(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{2212}' | '\u{2010}' | '\u{2011}' => "-",
        '\u{2012}' => "–",
        '\u{2015}' => "—",
        // A narrow or thin space keeps a figure together, so it stays one that does not break.
        '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' => "\u{a0}",
        '\u{3000}' | '\u{2028}' => " ",
        '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{fe0f}' | '\u{feff}' => "",
        '\u{2023}' | '\u{2043}' | '\u{2219}' | '\u{25a0}' | '\u{25a1}' | '\u{25aa}' | '\u{25ab}' | '\u{25b6}'
        | '\u{25ba}' | '\u{25cb}' | '\u{25cf}' | '\u{25e6}' => "•",
        '\u{2192}' | '\u{27f6}' | '\u{279c}' | '\u{27a1}' => "->",
        '\u{2190}' => "<-",
        '\u{2194}' => "<->",
        '\u{2191}' => "^",
        '\u{2193}' => "v",
        '\u{21d0}' | '\u{2264}' => "<=",
        '\u{21d2}' => "=>",
        '\u{21d4}' => "<=>",
        '\u{2265}' => ">=",
        '\u{2260}' => "!=",
        '\u{2248}' => "~",
        '\u{2610}' => "[ ]",
        '\u{2611}' | '\u{2705}' | '\u{2713}' | '\u{2714}' => "[x]",
        '\u{2717}' | '\u{2718}' | '\u{274c}' => "×",
        '\u{2032}' => "'",
        '\u{2033}' => "\"",
        '\u{2044}' | '\u{2215}' => "/",
        _ => return None,
    })
}

/// One letter for a plain letter followed by its accent, as some programs write them.
fn joined(letter: char, accent: char) -> Option<char> {
    let (plain, with) = match accent {
        '\u{300}' => ("AEIOUaeiou", "ÀÈÌÒÙàèìòù"),
        '\u{301}' => ("AEIOUYaeiouy", "ÁÉÍÓÚÝáéíóúý"),
        '\u{302}' => ("AEIOUaeiou", "ÂÊÎÔÛâêîôû"),
        '\u{303}' => ("ANOano", "ÃÑÕãñõ"),
        '\u{308}' => ("AEIOUYaeiouy", "ÄËÏÖÜŸäëïöüÿ"),
        '\u{30a}' => ("Aa", "Åå"),
        '\u{30c}' => ("SZsz", "ŠŽšž"),
        '\u{327}' => ("Cc", "Çç"),
        _ => return None,
    };
    with.chars().nth(plain.chars().position(|known| known == letter)?)
}

fn width(font: u8, text: &[u8], size: f32) -> f32 {
    let table = if font == BOLD || font == BOLD_ITALIC { &BOLD_WIDTHS } else { &PLAIN_WIDTHS };
    let one = |byte: u8| -> u32 {
        if font == MONO {
            return 600;
        }
        let byte = match byte {
            0xc0.. => BASE[usize::from(byte - 0xc0)],
            0xa0 => b' ',
            0x97 => return 1000,
            0x85 => return 1000,
            0x95 => return 350,
            _ => byte,
        };
        table.get(usize::from(byte).wrapping_sub(32)).map_or(556, |w| u32::from(*w))
    };
    text.iter().map(|byte| one(*byte)).sum::<u32>() as f32 * size / 1000.0
}

/// A stretch of one line in one font.
type Piece = (u8, Vec<u8>);

fn length(pieces: &[Piece], size: f32) -> f32 {
    pieces.iter().map(|(font, text)| width(*font, text, size)).sum()
}

fn add(line: &mut Vec<Piece>, font: u8, text: &[u8]) {
    match line.last_mut() {
        Some(last) if last.0 == font => last.1.extend(text),
        _ => line.push((font, text.to_vec())),
    }
}

/// Lines no wider than `limit`. A word longer than a line is broken.
fn wrap(pieces: &[Piece], size: f32, limit: f32) -> Vec<Vec<Piece>> {
    let mut words: Vec<Vec<Piece>> = vec![vec![]];
    for (font, text) in pieces {
        for (index, part) in text.split(|byte| *byte == b' ').enumerate() {
            if index > 0 {
                words.push(vec![]);
            }
            if !part.is_empty() {
                add(words.last_mut().expect("a word"), *font, part);
            }
        }
    }
    let (mut lines, mut line, mut used, mut started) = (vec![], Vec::<Piece>::new(), 0.0, false);
    for word in words {
        let font = line.last().or(word.first()).map_or(REGULAR, |piece| piece.0);
        let gap = if started { width(font, b" ", size) } else { 0.0 };
        let wide = length(&word, size);
        if used + gap + wide <= limit {
            if started {
                add(&mut line, font, b" ");
            }
            word.iter().for_each(|(font, text)| add(&mut line, *font, text));
            used += gap + wide;
        } else {
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            used = 0.0;
            for (font, text) in &word {
                for byte in text {
                    let one = width(*font, &[*byte], size);
                    if used + one > limit && !line.is_empty() {
                        lines.push(std::mem::take(&mut line));
                        used = 0.0;
                    }
                    add(&mut line, *font, &[*byte]);
                    used += one;
                }
            }
        }
        started = true;
    }
    lines.push(line);
    lines
}

#[derive(Default)]
struct Writer {
    pages: Vec<String>,
    /// Where the next line goes, from the bottom of the page.
    y: f32,
    /// Characters the fonts cannot write.
    missing: BTreeSet<char>,
}

impl Writer {
    fn piece(&mut self, font: u8, text: &str) -> Piece {
        let mut out: Vec<u8> = vec![];
        let mut last = None;
        for c in text.chars() {
            if let Some(one) = last.and_then(|last| joined(last, c)) {
                out.pop();
                out.extend(latin(one));
                last = None;
                continue;
            }
            last = Some(c);
            if c == '\t' {
                out.extend(b"    ");
            } else if let Some(byte) = latin(c) {
                out.push(byte);
            } else if let Some(signs) = near(c) {
                out.extend(signs.chars().filter_map(latin));
            } else if !c.is_control() {
                self.missing.insert(c);
            }
        }
        (font, out)
    }

    fn pieces(&mut self, runs: &[Run], base: u8) -> Vec<Piece> {
        let font = |run: &Run| match (run.code, run.bold || base == BOLD, run.italic || base == ITALIC) {
            (true, ..) => MONO,
            (_, true, true) => BOLD_ITALIC,
            (_, true, false) => BOLD,
            (_, false, true) => ITALIC,
            _ => REGULAR,
        };
        runs.iter().map(|run| self.piece(font(run), &run.text)).collect()
    }

    fn page(&mut self) -> &mut String {
        if self.pages.is_empty() {
            self.turn();
        }
        self.pages.last_mut().expect("a page")
    }

    fn turn(&mut self) {
        // Thin grey lines for tables and rules.
        self.pages.push("0.7 G 0.5 w\n".into());
        self.y = TOP;
    }

    /// A new page when `height` does not fit on this one.
    fn room(&mut self, height: f32) {
        if self.pages.is_empty() || self.y - height < MARGIN {
            self.turn();
        }
    }

    /// Writes one line with its baseline at `y`.
    fn put(&mut self, x: f32, y: f32, size: f32, pieces: &[Piece]) {
        let page = self.page();
        let _ = write!(page, "BT {x:.1} {y:.1} Td");
        for (font, text) in pieces.iter().filter(|piece| !piece.1.is_empty()) {
            let _ = write!(page, " /F{font} {size} Tf <");
            text.iter().for_each(|byte| {
                let _ = write!(page, "{byte:02x}");
            });
            page.push_str("> Tj");
        }
        page.push_str(" ET\n");
    }

    /// A paragraph that wraps, from `x` to the right margin.
    fn paragraph(&mut self, x: f32, size: f32, pieces: &[Piece]) {
        let lead = (size * 1.4).round();
        for line in wrap(pieces, size, MARGIN + WIDTH - x) {
            self.room(lead);
            self.y -= lead;
            self.put(x, self.y, size, &line);
        }
    }

    fn gap(&mut self, height: f32) {
        self.y -= height;
    }

    fn table(&mut self, rows: &[Vec<String>]) {
        const SIZE: f32 = 10.0;
        const LEAD: f32 = 13.0;
        const PAD: f32 = 4.0;
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return;
        }
        let cells: Vec<Vec<Vec<Piece>>> = rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let base = if index == 0 { BOLD } else { REGULAR };
                (0..columns).map(|at| self.pieces(&runs(row.get(at).map_or("", String::as_str)), base)).collect()
            })
            .collect();
        // Narrow columns keep the width their words need. The wide ones share the rest.
        let wanted: Vec<f32> = (0..columns)
            .map(|at| cells.iter().map(|row| length(&row[at], SIZE) + 2.0 * PAD + 1.0).fold(24.0, f32::max))
            .collect();
        let share = WIDTH / columns as f32;
        let narrow: f32 = wanted.iter().filter(|w| **w <= share).sum();
        let wide: f32 = wanted.iter().filter(|w| **w > share).sum();
        let total = narrow + wide;
        let widths: Vec<f32> = wanted
            .iter()
            .map(|w| match () {
                () if total <= WIDTH => w * WIDTH / total,
                () if *w <= share => *w,
                () => w * (WIDTH - narrow) / wide,
            })
            .collect();
        for row in &cells {
            let lines: Vec<Vec<Vec<Piece>>> =
                row.iter().zip(&widths).map(|(cell, w)| wrap(cell, SIZE, w - 2.0 * PAD)).collect();
            let high = lines.iter().map(Vec::len).max().unwrap_or(1);
            let mut done = 0;
            // A row taller than what is left of the page goes on over the next one.
            while done < high {
                let whole = (high - done) as f32 * LEAD + 2.0 * PAD;
                self.room(whole.min(TOP - MARGIN));
                let fits = (((self.y - MARGIN - 2.0 * PAD) / LEAD) as usize).clamp(1, high - done);
                let height = fits as f32 * LEAD + 2.0 * PAD;
                let mut x = MARGIN;
                for (cell, w) in lines.iter().zip(&widths) {
                    let y = self.y;
                    let _ = writeln!(self.page(), "{x:.1} {:.1} {w:.1} {height:.1} re S", y - height);
                    for (n, line) in cell.iter().skip(done).take(fits).enumerate() {
                        self.put(x + PAD, y - PAD - LEAD * n as f32 - SIZE, SIZE, line);
                    }
                    x += w;
                }
                self.y -= height;
                done += fits;
            }
        }
    }

    /// The file, or a refusal that names what could not be written.
    fn finish(mut self) -> Result<Vec<u8>> {
        if !self.missing.is_empty() {
            let shown: Vec<String> = self.missing.iter().take(12).map(char::to_string).collect();
            let more = if self.missing.len() > 12 { " and others" } else { "" };
            let why = format!(
                "A PDF from Mercury cannot write these characters: {}{more}. Make it a Word file instead, which holds them all.",
                shown.join(" ")
            );
            return Err(Error::new(422, why));
        }
        self.page();
        let first = 3 + FONTS.len();
        let kids: Vec<String> = (0..self.pages.len()).map(|page| format!("{} 0 R", first + page * 2)).collect();
        let mut objects = vec![
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            format!("<</Type/Pages/Count {}/Kids[{}]>>", self.pages.len(), kids.join(" ")).into_bytes(),
        ];
        for name in FONTS {
            objects.push(format!("<</Type/Font/Subtype/Type1/BaseFont/{name}/Encoding/WinAnsiEncoding>>").into_bytes());
        }
        let fonts: String = (0..FONTS.len()).map(|at| format!("/F{} {} 0 R", at + 1, at + 3)).collect();
        for (index, content) in self.pages.iter().enumerate() {
            let page = format!(
                "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</Font<<{fonts}>>>>/Contents {} 0 R>>",
                first + index * 2 + 1
            );
            objects.push(page.into_bytes());
            objects.push(format!("<</Length {}>>stream\n{content}\nendstream", content.len()).into_bytes());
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

    fn title(&mut self, title: &str) {
        let title = self.piece(BOLD, title);
        self.paragraph(MARGIN, 18.0, &[title]);
        self.gap(10.0);
    }
}

/// Each line of `text` as it stands.
pub(super) fn plain(title: &str, text: &str) -> Result<Vec<u8>> {
    let mut out = Writer::default();
    out.title(title);
    for line in text.lines() {
        if line.trim().is_empty() {
            out.gap(15.0);
        } else {
            let piece = out.piece(REGULAR, line);
            out.paragraph(MARGIN, 11.0, &[piece]);
        }
    }
    out.finish()
}

pub(super) fn rich(title: &str, blocks: &[Block]) -> Result<Vec<u8>> {
    let mut out = Writer::default();
    out.title(title);
    let mut listed = false;
    for (index, block) in blocks.iter().enumerate() {
        let item = matches!(block, Block::Item { .. });
        if index > 0 && !(item && listed) {
            out.gap(7.0);
        }
        listed = item;
        let text = |text: &str| Run { text: text.into(), ..Run::default() };
        let lines = |out: &mut Writer, x: f32, size: f32, font: u8, lines: &[Runs]| {
            for line in lines {
                let pieces = out.pieces(line, font);
                out.paragraph(x, size, &pieces);
            }
        };
        match block {
            Block::Heading(level, runs) => {
                let size = [15.0, 13.0, 11.5][(*level).clamp(1, 3) - 1];
                // A heading stays with what follows it.
                out.room(size * 4.0);
                out.gap(5.0);
                lines(&mut out, MARGIN, size, BOLD, std::slice::from_ref(runs));
            }
            Block::Text(text) => lines(&mut out, MARGIN, 11.0, REGULAR, text),
            Block::Item { level, number, runs } => {
                let x = MARGIN + 6.0 + 16.0 * *level as f32;
                let mark = number.map_or("•".to_string(), |n| format!("{n}."));
                let mark = out.piece(REGULAR, &mark);
                out.room(15.0);
                out.put(x, out.y - 15.0, 11.0, &[mark]);
                lines(&mut out, x + 18.0, 11.0, REGULAR, std::slice::from_ref(runs));
            }
            Block::Quote(runs) => lines(&mut out, MARGIN + 14.0, 11.0, ITALIC, std::slice::from_ref(runs)),
            Block::Code(code) => {
                for line in code {
                    let piece = out.piece(MONO, line);
                    out.paragraph(MARGIN + 8.0, 9.0, &[piece]);
                }
            }
            Block::Notes(notes) => {
                let notes: Vec<Runs> = notes.lines().map(runs).collect();
                lines(&mut out, MARGIN, 11.0, REGULAR, &notes);
            }
            Block::Table(rows) => out.table(rows),
            Block::Picture { words, .. } => {
                lines(&mut out, MARGIN, 11.0, ITALIC, &[vec![text(&format!("Picture: {words}"))]]);
            }
            Block::Rule => {
                out.room(10.0);
                out.gap(5.0);
                let y = out.y;
                let _ = writeln!(out.page(), "{MARGIN} {y:.1} m {} {y:.1} l S", MARGIN + WIDTH);
                out.gap(5.0);
            }
        }
    }
    out.finish()
}
