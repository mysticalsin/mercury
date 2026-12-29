//! How many words a model gets wrong, for `examples/measure.rs`.

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase().replace('’', "'"))
        .collect()
}

/// Wrong, missing and added words, and the number of words that were said.
pub fn word_errors(said: &str, heard: &str) -> (usize, usize) {
    let (said, heard) = (words(said), words(heard));
    let mut row: Vec<usize> = (0..=heard.len()).collect();
    for (i, wanted) in said.iter().enumerate() {
        let mut before = row[0];
        row[0] = i + 1;
        for (j, got) in heard.iter().enumerate() {
            let same = before + usize::from(wanted != got);
            before = row[j + 1];
            row[j + 1] = same.min(row[j] + 1).min(row[j + 1] + 1);
        }
    }
    (row[heard.len()], said.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_missing_and_added_words_are_counted() {
        assert_eq!(word_errors("We ship on Monday.", "we ship on monday"), (0, 4));
        assert_eq!(word_errors("We ship on Monday", "we shipped Monday now"), (3, 4));
        assert_eq!(word_errors("L'équipe est là", "l’équipe est"), (1, 3));
        assert_eq!(word_errors("", "noise"), (1, 0));
    }
}
