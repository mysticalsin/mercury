//! Local deterministic Writing Style Profile (`G-Style`) derived from up to 12 of the user's own
//! unlocked notes. Locked notes are strictly excluded and never read.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::format::NoteItem;

pub const MAX_STYLE_SAMPLES: usize = 12;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WritingStyleProfile {
    pub sample_count: usize,
    pub max_samples: usize,
    pub source_note_ids: Vec<String>,
    pub source_note_titles: Vec<String>,
    pub avg_words_per_sentence: f32,
    pub avg_sentences_per_paragraph: f32,
    pub tone: String,
    pub uses_bullets: bool,
    pub uses_headings: bool,
    pub uses_contractions: bool,
    pub uses_first_person: bool,
    pub signature_words: Vec<String>,
    pub guidance: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdaptedDraft {
    pub original: String,
    pub adapted: String,
    pub changes: Vec<String>,
    pub sample_count: usize,
    pub tone: String,
}

const STOPWORDS: &[&str] = &[
    "about", "after", "again", "against", "almost", "also", "always", "another", "around", "because", "before",
    "being", "between", "both", "could", "does", "doing", "down", "during", "each", "even", "every", "first",
    "from", "have", "having", "here", "into", "just", "keep", "know", "like", "make", "many", "more", "most",
    "much", "must", "need", "never", "next", "only", "other", "over", "really", "right", "same", "should",
    "since", "some", "still", "such", "take", "than", "that", "their", "them", "then", "there", "these", "they",
    "thing", "things", "think", "this", "those", "through", "time", "today", "under", "very", "want", "well",
    "were", "what", "when", "where", "which", "while", "will", "with", "without", "work", "would", "your",
    "notes", "note", "http", "https",
];

fn clean_for_analysis(raw: &str) -> String {
    let mut lines = Vec::new();
    let mut in_code = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        // Strip Markdown syntax while keeping prose intact.
        let stripped = trimmed
            .trim_start_matches('#')
            .trim_start_matches(['-', '*', '+', '>'])
            .trim()
            .replace("[[", "")
            .replace("]]", "")
            .replace("**", "")
            .replace("__", "")
            .replace('`', "");
        if !stripped.is_empty() {
            lines.push(stripped);
        }
    }
    lines.join("\n")
}


/// Markdown that must survive style rewriting unchanged: fenced code, inline code, tables and links.
fn protect_markdown(text: &str) -> (String, Vec<String>) {
    let mut kept: Vec<String> = Vec::new();
    let mut out = String::new();
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        let fence = if trimmed.starts_with("```") {
            Some("```")
        } else if trimmed.starts_with("~~~") {
            Some("~~~")
        } else {
            None
        };
        if let Some(mark) = fence {
            let start = i;
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with(mark) {
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            let block: String = lines[start..i].concat();
            let ends_nl = block.ends_with('\n');
            kept.push(block.trim_end_matches('\n').to_string());
            out.push_str(&format!("MDPROT{}X", kept.len() - 1));
            if ends_nl {
                out.push('\n');
            }
            continue;
        }
        if is_table_line(lines[i]) {
            let start = i;
            i += 1;
            while i < lines.len() && is_table_line(lines[i]) {
                i += 1;
            }
            let block: String = lines[start..i].concat();
            let ends_nl = block.ends_with('\n');
            kept.push(block.trim_end_matches('\n').to_string());
            out.push_str(&format!("MDPROT{}X", kept.len() - 1));
            if ends_nl {
                out.push('\n');
            }
            continue;
        }
        out.push_str(&protect_inline(lines[i], &mut kept));
        i += 1;
    }
    (out, kept)
}

fn is_table_line(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('|') && t.matches('|').count() >= 2
}

fn protect_inline(line: &str, kept: &mut Vec<String>) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '`' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] != '`' && chars[j] != '\n' {
                j += 1;
            }
            if j < chars.len() && chars[j] == '`' {
                kept.push(chars[i..=j].iter().collect());
                out.push_str(&format!("MDPROT{}X", kept.len() - 1));
                i = j + 1;
                continue;
            }
        }
        if chars[i] == '['
            && let Some(end) = link_end(&chars, i)
        {
            kept.push(chars[i..end].iter().collect());
            out.push_str(&format!("MDPROT{}X", kept.len() - 1));
            i = end;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn link_end(chars: &[char], start: usize) -> Option<usize> {
    let mut i = start + 1;
    while i < chars.len() && chars[i] != ']' && chars[i] != '\n' {
        i += 1;
    }
    if i + 1 >= chars.len() || chars[i] != ']' || chars[i + 1] != '(' {
        return None;
    }
    i += 2;
    while i < chars.len() && chars[i] != ')' && chars[i] != '\n' {
        i += 1;
    }
    if i < chars.len() && chars[i] == ')' {
        Some(i + 1)
    } else {
        None
    }
}

fn restore_markdown(text: &str, kept: &[String]) -> String {
    let mut out = text.to_string();
    for (i, block) in kept.iter().enumerate().rev() {
        out = out.replace(&format!("MDPROT{i}X"), block);
    }
    out
}

/// Every sentence, one-word ones included, so rewriting a draft never drops "No!" or "Done.".
fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (i, &ch) in chars.iter().enumerate() {
        cur.push(ch);
        // A period inside a number, a URL or a name ("$3.50", "example.com") does not end a sentence:
        // a sentence ends only where the punctuation is followed by a space or the end of the text.
        let ends = matches!(ch, '.' | '!' | '?') && chars.get(i + 1).is_none_or(|next| next.is_whitespace());
        if ends || ch == '\n' {
            let trimmed = cur.trim();
            if !trimmed.is_empty() && trimmed.chars().any(char::is_alphanumeric) {
                out.push(trimmed.to_string());
            }
            cur.clear();
        }
    }
    let tail = cur.trim();
    if !tail.is_empty() && tail.chars().any(char::is_alphanumeric) {
        out.push(tail.to_string());
    }
    out
}

/// The sentences that style statistics count: those of two words or more.
fn counted_sentences(text: &str) -> Vec<String> {
    split_sentences(text).into_iter().filter(|s| s.split_whitespace().count() >= 2).collect()
}

/// Replaces `from` with `to` only where `from` is a whole phrase, not part of a longer word:
/// "it is" in "credit issue" stays as it is.
fn replace_phrase(text: &str, from: &str, to: &str) -> String {
    let word = |c: char| c.is_alphanumeric() || c == '\'' || c == '\u{2019}';
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(found) = text[at..].find(from) {
        let start = at + found;
        let end = start + from.len();
        let before_ok = !text[..start].chars().next_back().is_some_and(word);
        let after_ok = !text[end..].chars().next().is_some_and(word);
        out.push_str(&text[at..start]);
        if before_ok && after_ok {
            out.push_str(to);
        } else {
            out.push_str(from);
        }
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

/// Analyze up to 12 of the user's own unlocked notes to build a Writing Style Profile.
/// Locked notes are strictly excluded and never inspected.
pub fn analyze_writing_style(notes: &[NoteItem], selected_ids: Option<&[String]>) -> WritingStyleProfile {
    let mut unlocked: Vec<&NoteItem> = notes
        .iter()
        .filter(|n| !n.locked && !n.body.trim().is_empty())
        .collect();

    let chosen: Vec<&NoteItem> = if let Some(ids) = selected_ids.filter(|list| !list.is_empty()) {
        let want: HashSet<&str> = ids.iter().map(String::as_str).collect();
        unlocked
            .into_iter()
            .filter(|n| want.contains(n.id.as_str()))
            .take(MAX_STYLE_SAMPLES)
            .collect()
    } else {
        // Prefer user-authored notes over externally synced copies, ordered newest first.
        unlocked.sort_by(|a, b| {
            let a_local = a.source_app.is_none();
            let b_local = b.source_app.is_none();
            b_local.cmp(&a_local).then_with(|| b.updated.cmp(&a.updated))
        });
        unlocked.into_iter().take(MAX_STYLE_SAMPLES).collect()
    };

    if chosen.is_empty() {
        return WritingStyleProfile {
            sample_count: 0,
            max_samples: MAX_STYLE_SAMPLES,
            source_note_ids: vec![],
            source_note_titles: vec![],
            avg_words_per_sentence: 0.0,
            avg_sentences_per_paragraph: 0.0,
            tone: "Not enough notes yet".into(),
            uses_bullets: false,
            uses_headings: false,
            uses_contractions: false,
            uses_first_person: false,
            signature_words: vec![],
            guidance: vec!["Write or unlock at least one note so Mercury can measure your writing style.".into()],
        };
    }

    let stopwords: HashSet<&str> = STOPWORDS.iter().copied().collect();
    let mut total_sentences = 0usize;
    let mut total_words = 0usize;
    let mut total_paragraphs = 0usize;
    let mut bullet_notes = 0usize;
    let mut heading_notes = 0usize;
    let mut contraction_hits = 0usize;
    let mut first_person_hits = 0usize;
    let mut freq: HashMap<String, usize> = HashMap::new();

    for note in &chosen {
        let raw = &note.body;
        if raw.lines().any(|l| {
            let t = l.trim_start();
            t.starts_with("- ") || t.starts_with("* ") || t.starts_with("1. ")
        }) {
            bullet_notes += 1;
        }
        if raw.lines().any(|l| l.trim_start().starts_with("## ") || l.trim_start().starts_with("# ")) {
            heading_notes += 1;
        }

        let paras: Vec<&str> = raw.split("\n\n").map(str::trim).filter(|p| !p.is_empty()).collect();
        total_paragraphs += paras.len().max(1);

        let prose = clean_for_analysis(raw);
        let sentences = counted_sentences(&prose);
        total_sentences += sentences.len().max(1);

        for word in prose.split_whitespace() {
            total_words += 1;
            let lower = word
                .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
                .to_ascii_lowercase();
            if lower.contains('\'') || lower.contains('’') {
                contraction_hits += 1;
            }
            if matches!(lower.as_str(), "i" | "we" | "my" | "our" | "i'm" | "we're" | "i'll" | "we'll") {
                first_person_hits += 1;
            }
            let alpha: String = lower.chars().filter(|c| c.is_ascii_alphabetic()).collect();
            if alpha.len() >= 4 && !stopwords.contains(alpha.as_str()) {
                *freq.entry(alpha).or_default() += 1;
            }
        }
    }

    let avg_wps = (total_words as f32 / total_sentences.max(1) as f32 * 10.0).round() / 10.0;
    let avg_spp = (total_sentences as f32 / total_paragraphs.max(1) as f32 * 10.0).round() / 10.0;
    let count = chosen.len();
    let uses_bullets = bullet_notes * 2 >= count;
    let uses_headings = heading_notes * 2 >= count;
    let uses_contractions = contraction_hits >= count.max(2) / 2;
    let uses_first_person = first_person_hits >= count.max(2) / 2;

    let tone = if avg_wps <= 13.5 && uses_bullets {
        "Concise & scannable"
    } else if avg_wps <= 14.5 {
        "Direct & crisp"
    } else if uses_headings && !uses_contractions {
        "Structured & formal"
    } else if uses_contractions && uses_first_person {
        "Warm & conversational"
    } else {
        "Measured & narrative"
    };

    let mut ranked: Vec<(String, usize)> = freq.into_iter().filter(|(_, c)| *c >= 2).collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let signature_words: Vec<String> = ranked.into_iter().take(8).map(|(w, _)| w).collect();

    let mut guidance = Vec::new();
    guidance.push(format!("Target around {:.0} words per sentence ({tone}).", avg_wps.max(8.0)));
    if uses_bullets {
        guidance.push("Prefer crisp bullet lists over dense multi-clause paragraphs.".into());
    } else {
        guidance.push(format!("Keep paragraphs around {:.1} sentences each.", avg_spp.max(1.0)));
    }
    if uses_headings {
        guidance.push("Break longer notes into short section headings.".into());
    }
    if uses_contractions {
        guidance.push("Use natural contractions (don't, we'll, it's) rather than stiff phrasing.".into());
    } else {
        guidance.push("Keep phrasing formal and avoid casual contractions.".into());
    }
    if uses_first_person {
        guidance.push("Write in active first person (I / we) for decisions and next steps.".into());
    }

    WritingStyleProfile {
        sample_count: count,
        max_samples: MAX_STYLE_SAMPLES,
        source_note_ids: chosen.iter().map(|n| n.id.clone()).collect(),
        source_note_titles: chosen.iter().map(|n| n.title.clone()).collect(),
        avg_words_per_sentence: avg_wps,
        avg_sentences_per_paragraph: avg_spp,
        tone: tone.into(),
        uses_bullets,
        uses_headings,
        uses_contractions,
        uses_first_person,
        signature_words,
        guidance,
    }
}

const CONTRACTION_PAIRS: &[(&str, &str)] = &[
    ("do not", "don't"),
    ("does not", "doesn't"),
    ("did not", "didn't"),
    ("will not", "won't"),
    ("cannot", "can't"),
    ("could not", "couldn't"),
    ("should not", "shouldn't"),
    ("would not", "wouldn't"),
    ("it is", "it's"),
    ("that is", "that's"),
    ("we are", "we're"),
    ("we will", "we'll"),
    ("I am", "I'm"),
    ("I will", "I'll"),
];

const FILLER_PHRASES: &[(&str, &str)] = &[
    ("In order to ", "To "),
    ("in order to ", "to "),
    ("Due to the fact that ", "Because "),
    ("due to the fact that ", "because "),
    ("At this point in time, ", "Now, "),
    ("at this point in time", "now"),
    ("Please be advised that ", ""),
    ("It is important to note that ", ""),
    ("Moving forward, ", "Next, "),
];

/// Deterministically adapt a draft on-device to match the measured WritingStyleProfile.
/// Reports every concrete transformation transparently so the user can review before using.
pub fn adapt_draft_locally(draft: &str, profile: &WritingStyleProfile) -> AdaptedDraft {
    let original = draft.trim().to_string();
    if original.is_empty() {
        return AdaptedDraft {
            original,
            adapted: String::new(),
            changes: vec![],
            sample_count: profile.sample_count,
            tone: profile.tone.clone(),
        };
    }

    let (protected, kept_markdown) = protect_markdown(&original);
    let mut text = protected;
    let mut changes = Vec::new();

    // 1. Tighten verbose filler phrases when the user writes concisely.
    if profile.avg_words_per_sentence > 0.0 && profile.avg_words_per_sentence <= 16.0 {
        let before = text.clone();
        for (from, to) in FILLER_PHRASES {
            text = text.replace(from, to);
        }
        if text != before {
            changes.push("Removed verbose filler phrases to match your concise cadence.".into());
        }
    }

    // 2. Align contraction usage with measured habit.
    if profile.sample_count > 0 {
        let before = text.clone();
        if profile.uses_contractions {
            for (expanded, contracted) in CONTRACTION_PAIRS {
                text = replace_phrase(&text, expanded, contracted);
            }
            if text != before {
                changes.push("Applied natural contractions matching your notes.".into());
            }
        } else {
            for (expanded, contracted) in CONTRACTION_PAIRS {
                text = replace_phrase(&text, contracted, expanded);
            }
            if text != before {
                changes.push("Expanded contractions to match your formal tone.".into());
            }
        }
    }

    // 3. Convert long single-block prose into scannable bullets or tighter paragraphs if that matches style.
    let has_bullets = text.lines().any(|l| l.trim_start().starts_with("- ") || l.trim_start().starts_with("* "));
    let sentences = split_sentences(&text);
    if profile.uses_bullets && !has_bullets && sentences.len() >= 3 {
        let lead = sentences[0].trim();
        let rest: Vec<String> = sentences[1..].iter().map(|s| format!("- {}", s.trim())).collect();
        text = format!("{lead}\n\n{}", rest.join("\n"));
        changes.push("Structured follow-up points into bullets matching your scannable format.".into());
    } else if !profile.uses_bullets
        && !text.contains("\n\n")
        && sentences.len() >= 4
        && profile.avg_sentences_per_paragraph > 0.0
        && profile.avg_sentences_per_paragraph <= 2.8
    {
        let chunk_size = (profile.avg_sentences_per_paragraph.round() as usize).clamp(2, 3);
        let grouped: Vec<String> = sentences.chunks(chunk_size).map(|c| c.join(" ")).collect();
        text = grouped.join("\n\n");
        changes.push(format!("Split dense block into ~{chunk_size}-sentence paragraphs matching your rhythm."));
    }

    if changes.is_empty() {
        changes.push("Draft already aligns closely with your measured style profile.".into());
    }

    let text = restore_markdown(&text, &kept_markdown);
    AdaptedDraft {
        original,
        adapted: text,
        changes,
        sample_count: profile.sample_count,
        tone: profile.tone.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_note(id: &str, title: &str, body: &str, locked: bool) -> NoteItem {
        NoteItem {
            id: id.into(),
            path: format!("Notes/{id}.md"),
            title: title.into(),
            folder: "Notes".into(),
            category: "Notes".into(),
            tags: vec![],
            aliases: vec![],
            department: None,
            author: None,
            pinned: false,
            locked,
            encrypted_blob: None,
            properties: Default::default(),
            sealed_meta: None,
            title_marks: vec![],
            source_app: None,
            source_ref: None,
            source_copy: None,
            attachments: vec![],
            pushed_to: None,
            created: "2026-12-20T10:00:00Z".into(),
            updated: "2026-12-22T10:00:00Z".into(),
            body: body.into(),
            raw_markdown: body.into(),
            word_count: body.split_whitespace().count(),
            outgoing_links: vec![],
            findings: Default::default(),
            version: "1".into(),
            extra: Default::default(),
        }
    }

    #[test]
    fn style_profile_caps_at_12_and_never_reads_locked_notes() {
        let mut notes: Vec<NoteItem> = (0..15)
            .map(|i| {
                sample_note(
                    &format!("n{i}"),
                    &format!("Note {i}"),
                    "## Plan\n- We'll ship Friday.\n- Keep typography crisp.\n- Don't add bloat.",
                    false,
                )
            })
            .collect();
        notes.insert(
            0,
            sample_note(
                "secret",
                "Vault Secret",
                "TOPSECRETWORD TOPSECRETWORD TOPSECRETWORD confidential.",
                true,
            ),
        );

        let profile = analyze_writing_style(&notes, None);
        assert_eq!(profile.sample_count, MAX_STYLE_SAMPLES);
        assert!(!profile.source_note_ids.contains(&"secret".to_string()));
        assert!(!profile.signature_words.iter().any(|w| w.contains("topsecret")));
        assert!(profile.uses_bullets);
        assert!(profile.uses_contractions);

        let adapted = adapt_draft_locally(
            "In order to ship on time, we will do not delay testing. We are finalizing typography. It is ready for review.",
            &profile,
        );
        assert!(adapted.adapted.contains("To ship"));
        assert!(adapted.adapted.contains("- "));
        assert!(!adapted.changes.is_empty());
    }

    fn profile(uses_bullets: bool, uses_contractions: bool) -> WritingStyleProfile {
        WritingStyleProfile {
            sample_count: 3,
            max_samples: 12,
            source_note_ids: vec![],
            source_note_titles: vec![],
            avg_words_per_sentence: 10.0,
            avg_sentences_per_paragraph: 2.0,
            tone: "Direct".into(),
            uses_bullets,
            uses_headings: false,
            uses_contractions,
            uses_first_person: false,
            signature_words: vec![],
            guidance: vec![],
        }
    }

    #[test]
    fn rewriting_keeps_one_word_sentences() {
        let draft = "We reviewed this. No! We must not ship. Await legal approval.";
        let bullets = adapt_draft_locally(draft, &profile(true, false)).adapted;
        assert!(bullets.contains("No!"), "{bullets}");
        let paragraphs = adapt_draft_locally(draft, &profile(false, false)).adapted;
        assert!(paragraphs.contains("No!"), "{paragraphs}");
    }

    #[test]
    fn contractions_change_whole_phrases_only() {
        let adapted = adapt_draft_locally("Please review the credit issue, it is late.", &profile(false, true)).adapted;
        assert!(adapted.contains("credit issue"), "{adapted}");
        assert!(adapted.contains("it's late"), "{adapted}");
        let expanded = adapt_draft_locally("The credit'ssue stays, but it's late.", &profile(false, false)).adapted;
        assert!(expanded.contains("credit'ssue"), "{expanded}");
        assert_eq!(replace_phrase("do not, don't", "don't", "do not"), "do not, do not");
        assert_eq!(replace_phrase("don'ts", "don't", "do not"), "don'ts");
    }

    #[test]
    fn rewriting_keeps_decimal_points_and_urls() {
        let draft = "Budget is $3.50. Ship on Friday. See example.com for details. Await approval.";
        for bullets in [true, false] {
            let adapted = adapt_draft_locally(draft, &profile(bullets, false)).adapted;
            assert!(adapted.contains("$3.50."), "{adapted}");
            assert!(adapted.contains("example.com"), "{adapted}");
        }
        assert_eq!(split_sentences("Budget is $3.50. Ship on Friday."), ["Budget is $3.50.", "Ship on Friday."]);
    }



    #[test]
    fn rewriting_keeps_fenced_code_inline_code_tables_and_links() {
        let draft = "Please review this. Run the build. Keep the output.\n\n```sh\nnpm run build\n```\n\nUse `a. b` and see [the docs](https://example.com/a.b).\n\n| Name | Value |\n| --- | --- |\n| Build | npm run build |\n\nShip on Friday. Await approval. Thanks.";
        let adapted = adapt_draft_locally(draft, &profile(true, true)).adapted;
        assert!(adapted.contains("```sh\nnpm run build\n```"), "{adapted}");
        assert!(adapted.contains("`a. b`"), "{adapted}");
        assert!(adapted.contains("[the docs](https://example.com/a.b)"), "{adapted}");
        assert!(adapted.contains("| Name | Value |\n| --- | --- |\n| Build | npm run build |"), "{adapted}");
        assert!(!adapted.contains("MDPROT"), "{adapted}");
    }
}
