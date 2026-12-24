//! A table page keeps its cells as CSV in the page text. This makes a copy of it that no
//! spreadsheet will run.

/// The cells of comma separated text. Quoted cells may hold commas, quotes and line breaks.
pub(crate) fn cells(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => cell.push(chars.next().unwrap_or('"')),
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            ',' if !quoted => row.push(std::mem::take(&mut cell)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted && chars.peek() == Some(&'\n') => {}
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// A spreadsheet reads a cell that starts like this as something to run, unless it is a number. In
/// French or German settings it begins a new cell at each semicolon, so every part is looked at.
fn guarded(cell: &str) -> String {
    let ends = [';', '\t', '\n', '\r'];
    let mut safe = String::new();
    for (n, part) in cell.split_inclusive(ends).enumerate() {
        let number = part.trim_end_matches(ends).trim().parse::<f64>().is_ok() && !part.starts_with(['+', '\t', '\r']);
        let runs = part.starts_with(['=', '+', '-', '@']) || (n == 0 && part.starts_with(['\t', '\r']));
        if runs && !number {
            safe.push('\'');
        }
        safe.push_str(part);
    }
    if safe.contains([',', '"', '\n', '\r']) { format!("\"{}\"", safe.replace('"', "\"\"")) } else { safe }
}

/// The table as a file to take elsewhere. Formulas leave as words, never as something that runs.
pub(crate) fn export(text: &str) -> String {
    cells(text).iter().map(|row| row.iter().map(|cell| guarded(cell)).collect::<Vec<_>>().join(",") + "\n").collect()
}
