//! One page, sheet or slide of an uploaded document, read on demand. Nothing in the file is run.

use serde_json::{Value, json};

use crate::{Ctx, Entry, Error, Result, extract, library, office, require, valid};

const FORMATS: [&str; 7] = ["pdf", "pages", "docx", "pptx", "xlsx", "csv", "tsv"];

/// The file and its bytes, at the version the viewer shows.
pub fn source(ctx: &Ctx, id: &str, version: i64) -> Result<(Entry, Vec<u8>)> {
    let file = ctx.at(id, "artifact", version)?;
    valid(file.has("uploaded"), "Choose an uploaded document.")?;
    let data = library::content(ctx, id)?;
    Ok((file, data))
}

/// Records of a CSV file. A quoted value can hold the separator, quotes and line breaks.
fn records(text: &str, separator: char) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut value, mut quoted) = (vec![], vec![], String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => value.extend(chars.next()),
            '"' if quoted => quoted = false,
            '"' if value.is_empty() => quoted = true,
            c if quoted => value.push(c),
            c if c == separator => row.push(std::mem::take(&mut value)),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                row.push(std::mem::take(&mut value));
                rows.push(std::mem::take(&mut row));
            }
            c => value.push(c),
        }
    }
    if !value.is_empty() || !row.is_empty() {
        row.push(value);
        rows.push(row);
    }
    rows
}

pub fn preview(file: &Entry, data: &[u8], index: usize) -> Result<Value> {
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
            let rows = records(text.trim_start_matches('\u{feff}'), if format == "csv" { ',' } else { '\t' });
            let mut view = office::table(rows);
            view["count"] = json!(1);
            Ok(view)
        }
        // A damaged file can put private text in its error message.
        _ => office::preview(data, &format, index).map_err(|error| {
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
        let rows = records("a,\"b, \"\"c\"\"\nd\"\r\n1,,\n", ',');
        assert_eq!(rows, [vec!["a", "b, \"c\"\nd"], vec!["1", "", ""]]);
        assert_eq!(records("x\ty", '\t'), [["x", "y"]]);
        assert!(records("", ',').is_empty());
    }
}
