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

/// A spreadsheet reads a cell that starts like this as something to run, unless it is a number.
fn guarded(cell: &str) -> String {
    let number = cell.trim().parse::<f64>().is_ok() && !cell.starts_with(['+', '\t', '\r']);
    let runs = cell.starts_with(['=', '+', '-', '@', '\t', '\r']) && !number;
    let cell = if runs { format!("'{cell}") } else { cell.into() };
    if cell.contains([',', '"', '\n', '\r']) { format!("\"{}\"", cell.replace('"', "\"\"")) } else { cell }
}

/// The table as a file to take elsewhere. Formulas leave as words, never as something that runs.
pub(crate) fn export(text: &str) -> String {
    cells(text).iter().map(|row| row.iter().map(|cell| guarded(cell)).collect::<Vec<_>>().join(",") + "\n").collect()
}
