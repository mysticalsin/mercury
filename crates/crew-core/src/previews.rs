//! One page, sheet or slide of an uploaded document, read on demand. Nothing in the file is run.

use serde_json::{Value, json};

use crate::office::Grid;
use crate::{Ctx, Entry, Error, Result, extract, library, office, require, valid};

const FORMATS: [&str; 7] = ["pdf", "pages", "docx", "pptx", "xlsx", "csv", "tsv"];

/// The file and its bytes, at the version the viewer shows.
pub fn source(ctx: &Ctx, id: &str, version: i64) -> Result<(Entry, Vec<u8>)> {
    let file = ctx.at(id, "artifact", version)?;
    valid(file.has("uploaded"), "Choose an uploaded document.")?;
    let data = library::content(ctx, id)?;
    Ok((file, data))
}

/// Records of a CSV file, until `each` has enough. A quoted value can hold the separator, quotes
/// and line breaks. Only what the viewer can show is kept, so no file fills the memory.
fn records(text: &str, separator: char, mut each: impl FnMut(Vec<String>) -> bool) {
    let (mut row, mut value, mut count, mut quoted) = (vec![], String::new(), 0, false);
    let mut chars = text.chars().peekable();
    // The last record may have no line break of its own.
    while let Some(c) = chars.next() {
        let end = match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                None
            }
            '"' if quoted => {
                quoted = false;
                continue;
            }
            '"' if count == 0 => {
                quoted = true;
                continue;
            }
            _ if quoted => None,
            c if c == separator => Some(false),
            '\r' if chars.peek() == Some(&'\n') => continue,
            '\n' | '\r' => Some(true),
            _ => None,
        };
        let Some(line) = end else {
            // One more than fits tells the viewer that something was cut.
            if count <= Grid::CELL {
                value.push(c);
                count += 1;
            }
            continue;
        };
        if row.len() <= Grid::COLUMNS {
            row.push(std::mem::take(&mut value));
        }
        value.clear();
        count = 0;
        if line && !each(std::mem::take(&mut row)) {
            return;
        }
    }
    if !value.is_empty() || !row.is_empty() {
        row.push(value);
        each(row);
    }
}

pub fn preview(file: &Entry, data: &[u8], index: usize) -> Result<Value> {
    read(file, data, index, true)
}

/// Like `preview`. Without `formulas`, a sheet cell gives what it last worked out to.
pub fn read(file: &Entry, data: &[u8], index: usize, formulas: bool) -> Result<Value> {
    let format = match file.text("fileFormat") {
        "" if file.text("mime") == "application/pdf" => "pdf".into(),
        "" => extract::extension(file.text("name")),
        known => known.to_string(),
    };
    valid(FORMATS.contains(&format.as_str()), "No formatted preview for this file.")?;
    valid(index < 100_000, "Choose a page in this file.")?;
    match format.as_str() {
        "pdf" | "pages" => {
            require(false, 503, "PDF rendering is unavailable on this computer.")?;
            Ok(Value::Null)
        }
        "csv" | "tsv" => {
            valid(index == 0, "Choose the first sheet.")?;
            let text = String::from_utf8_lossy(data);
            let separator = if format == "csv" { ',' } else { '\t' };
            let (mut grid, mut number) = (Grid::default(), 0);
            records(text.trim_start_matches('\u{feff}'), separator, |row| {
                number += 1;
                grid.push(number, row, false)
            });
            let mut view = grid.view();
            view["count"] = json!(1);
            Ok(view)
        }
        // A damaged file can put private text in its error message.
        _ => office::preview(data, &format, index, formulas).map_err(|error| {
            let known = error.message == "This part of the document is unavailable.";
            if known { error } else { Error::new(422, "Can’t format this document. Try the text view or download.") }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_values_keep_separators_quotes_and_lines() {
        let all = |text: &str, separator| {
            let mut rows = vec![];
            records(text, separator, |row| {
                rows.push(row);
                true
            });
            rows
        };
        assert_eq!(all("a,\"b, \"\"c\"\"\nd\"\r\n1,,\n", ','), [vec!["a", "b, \"c\"\nd"], vec!["1", "", ""]]);
        assert_eq!(all("x\ty", '\t'), [["x", "y"]]);
        assert!(all("", ',').is_empty());
        let wide = all(&format!("{}\n{}", ",".repeat(5000), "z".repeat(5000)), ',');
        assert_eq!((wide[0].len(), wide[1][0].len()), (Grid::COLUMNS + 1, Grid::CELL + 1));
    }
}
