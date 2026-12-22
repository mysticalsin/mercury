// STUB: replaced at merge
use crate::{Result, valid};

pub fn filename(name: &str) -> Result<String> {
    let clean = name.trim();
    let safe = !clean.is_empty()
        && name.chars().count() <= 180
        && clean != "."
        && clean != ".."
        && !name.chars().any(|c| matches!(c, '/' | '\\' | '\0'..='\x1f' | '\x7f'));
    valid(safe, "Use a simple file name without folders.")?;
    Ok(clean.to_string())
}
