//! The person's own words: names to expect, and "heard, write" pairs for what a model keeps getting wrong.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::engine::{Engine, Recognizer, Span};
use crate::error::{Error, Result};

const MOST: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Words {
    pub words: Vec<String>,
    pub pairs: Vec<Pair>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pair {
    pub heard: String,
    pub write: String,
}

impl Words {
    /// Every pair applied to whole words, whatever their capitals.
    pub fn apply(&self, text: &str) -> String {
        self.pairs.iter().fold(text.to_string(), |text, pair| replace(&text, &pair.heard, &pair.write))
    }

    /// What the model is told to expect.
    fn prompt(&self) -> String {
        let all = self.words.iter().map(String::as_str).chain(self.pairs.iter().map(|p| p.write.as_str()));
        all.collect::<Vec<_>>().join(", ")
    }

    fn tidy(mut self) -> Result<Self> {
        let clean = |word: &str| word.split_whitespace().collect::<Vec<_>>().join(" ");
        self.words = self.words.iter().map(|w| clean(w)).filter(|w| !w.is_empty()).collect();
        for pair in &mut self.pairs {
            *pair = Pair { heard: clean(&pair.heard), write: clean(&pair.write) };
        }
        self.pairs.retain(|p| !p.heard.is_empty() && !p.write.is_empty());
        let long = |word: &String| word.chars().count() > 80;
        if self.words.len() > MOST
            || self.pairs.len() > MOST
            || self.words.iter().any(long)
            || self.pairs.iter().any(|p| long(&p.heard) || long(&p.write))
        {
            return Err(Error::Invalid("Use at most 200 words and 200 pairs, each at most 80 characters.".into()));
        }
        Ok(self)
    }
}

/// Where `find` starts at `at`, the length it covers there.
fn covers(at: &str, find: &str) -> Option<usize> {
    let mut rest = at.char_indices();
    for wanted in find.chars() {
        let (_, found) = rest.next()?;
        if !found.to_lowercase().eq(wanted.to_lowercase()) {
            return None;
        }
    }
    Some(rest.next().map_or(at.len(), |(next, _)| next))
}

fn replace(text: &str, find: &str, write: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut inside = false;
    while at < text.len() {
        let here = &text[at..];
        if !inside
            && let Some(length) = covers(here, find)
            && !here[length..].starts_with(char::is_alphanumeric)
        {
            out.push_str(write);
            at += length;
            inside = write.ends_with(char::is_alphanumeric);
            continue;
        }
        let next = here.chars().next().expect("text left");
        out.push(next);
        at += next.len_utf8();
        inside = next.is_alphanumeric();
    }
    out
}

/// The list as it is kept on this computer.
pub struct Own {
    path: PathBuf,
}

impl Own {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn get(&self) -> Words {
        fs::read(&self.path).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
    }

    pub fn set(&self, words: Words) -> Result<Words> {
        let words = words.tidy()?;
        let failed = |e| Error::io("Your words could not be saved", e);
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder).map_err(failed)?;
        }
        let next = self.path.with_extension("json.next");
        fs::write(&next, serde_json::to_vec_pretty(&words).map_err(|e| Error::Failed(e.to_string()))?).map_err(failed)?;
        fs::rename(next, &self.path).map_err(failed)?;
        Ok(words)
    }
}

/// An engine that knows the person's words.
pub(crate) struct Worded {
    engine: Arc<dyn Engine>,
    own: Arc<Own>,
}

impl Worded {
    pub(crate) fn new(engine: Arc<dyn Engine>, own: Arc<Own>) -> Self {
        Self { engine, own }
    }
}

impl Engine for Worded {
    fn choose(&self, model: Option<&str>, language: &str) -> Result<String> {
        self.engine.choose(model, language)
    }

    fn open(&self, model: &str, language: &str, stop: CancellationToken) -> Result<Box<dyn Recognizer>> {
        let words = self.own.get();
        let mut inner = self.engine.open(model, language, stop)?;
        let prompt = words.prompt();
        if !prompt.is_empty() {
            inner.expect(&prompt);
        }
        Ok(Box::new(Listening { inner, words }))
    }

    fn close(&self) {
        self.engine.close();
    }

    fn english_only(&self, model: &str) -> bool {
        self.engine.english_only(model)
    }
}

struct Listening {
    inner: Box<dyn Recognizer>,
    words: Words,
}

impl Recognizer for Listening {
    fn hear(&mut self, audio: &[f32], draft: bool) -> Result<Vec<Span>> {
        let spans = self.inner.hear(audio, draft)?;
        Ok(spans.into_iter().map(|span| Span { text: self.words.apply(&span.text), ..span }).collect())
    }

    fn expect(&mut self, words: &str) {
        self.inner.expect(words);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_change_whole_words_whatever_their_capitals() {
        let words = Words {
            words: vec![],
            pairs: vec![
                Pair { heard: "ama ris".into(), write: "Amaris".into() },
                Pair { heard: "éva".into(), write: "Eva".into() },
            ],
        };
        assert_eq!(words.apply("Ama Ris and ÉVA met, évasion amarisx."), "Amaris and Eva met, évasion amarisx.");
    }
}
