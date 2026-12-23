//! What of a written reply may be read aloud: whole sentences, without tables, code or links.

use std::sync::LazyLock;

use regex::Regex;

static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([^\]]*)\]\([^)]*\)").expect("link"));
static SILENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`[^`]*`|<?https?://[^\s>]*[^\s>.,;:!?)\]]>?|\[\d+\]|\*\*|__|\*").expect("silent"));
static MARKER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:#{1,6}\s+|>\s*|[-*•]\s+(?:\[[ xX]\]\s+)?|\d+\.\s+)+").expect("marker"));
static LOOSE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(\s*\)|\s+([.,;:!?])").expect("loose"));

fn table(line: &str) -> bool {
    let line = line.trim();
    line.starts_with('|') || line.matches('|').count() > 1
}

fn clean(line: &str) -> String {
    let line = MARKER.replace(line, "");
    let line = LINK.replace_all(&line, "$1");
    let line = SILENT.replace_all(&line, "");
    let line = LOOSE.replace_all(&line, "$1");
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The sentences of `text`. While it is still being written, only those that are certainly complete.
pub fn sentences(text: &str, done: bool) -> Vec<String> {
    let mut found = Vec::new();
    let mut code = false;
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        let whole = done || lines.peek().is_some();
        if line.trim_start().starts_with("```") {
            code = !code;
            continue;
        }
        // A table row or a fence can only be told apart once enough of the line is there.
        if code || table(line) || (!whole && (line.starts_with('`') || line.trim_start().starts_with('|'))) {
            continue;
        }
        let mut line = line;
        if !whole {
            // A link or a code span that is not closed yet would be read out as it stands.
            let open = |a: char, b: char| line.rfind(a).filter(|at| !line[*at..].contains(b));
            let half_code = (line.matches('`').count() % 2 == 1).then(|| line.rfind('`')).flatten();
            if let Some(at) = [open('[', ')'), half_code].into_iter().flatten().min() {
                line = &line[..at];
            }
        }
        // Tidying drops a last space, which is what says that the sentence before it has ended.
        let ended = !whole && line.ends_with(' ');
        let mut line = clean(line);
        if ended {
            line.push(' ');
        }
        let mut start = 0;
        let mut ends = line.char_indices().peekable();
        while let Some((at, c)) = ends.next() {
            if matches!(c, '.' | '!' | '?') && ends.peek().is_some_and(|(_, next)| *next == ' ') {
                found.push(line[start..=at].trim().to_string());
                start = at + 1;
            }
        }
        if whole {
            found.push(line[start..].trim().to_string());
        }
    }
    found.retain(|sentence| sentence.chars().any(char::is_alphanumeric));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_code_and_links_are_not_read() {
        let reply = "## Today\nTwo things are due. See [the plan](https://example.invalid/p) first.\n\
            | Name | Due |\n|---|---|\n| Ann | Friday |\n```\nrm -rf build\n```\n- Run `make` then call **Ann**\nMore at https://example.invalid/x.";
        assert_eq!(
            sentences(reply, true),
            ["Today", "Two things are due.", "See the plan first.", "Run then call Ann", "More at."]
        );
    }

    #[test]
    fn a_reply_still_being_written_gives_only_whole_sentences() {
        assert_eq!(sentences("The report is read", false), Vec::<String>::new());
        assert_eq!(sentences("The report is ready. It has 3.", false), ["The report is ready."]);
        assert_eq!(sentences("Open [the page](https://exa", false), Vec::<String>::new());
        assert_eq!(sentences("It cost 3.5 million in total. ", false), ["It cost 3.5 million in total."]);
    }
}
