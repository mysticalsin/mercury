//! Sentence vectors on this computer. The model is a static table (Model2Vec): a text's
//! vector is the mean of its word-piece rows, so it needs no runtime and no GPU.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};

use serde::Serialize;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// One file of a model, as published.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct ModelFile {
    pub name: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ModelInfo {
    pub name: &'static str,
    pub source: &'static str,
    pub license: &'static str,
    pub files: [ModelFile; 2],
}

impl ModelInfo {
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

pub const MODEL: ModelInfo = ModelInfo {
    name: "potion-base-8M",
    source: "huggingface.co/minishlab/potion-base-8M",
    license: "MIT",
    files: [
        ModelFile {
            name: "model.safetensors",
            url: "https://huggingface.co/minishlab/potion-base-8M/resolve/bf8b056651a2c21b8d2565580b8569da283cab23/model.safetensors",
            size: 30_236_760,
            sha256: "f65d0f325faadc1e121c319e2faa41170d3fa07d8c89abd48ca5358d9a223de2",
        },
        ModelFile {
            name: "tokenizer.json",
            url: "https://huggingface.co/minishlab/potion-base-8M/resolve/bf8b056651a2c21b8d2565580b8569da283cab23/tokenizer.json",
            size: 683_666,
            sha256: "e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50",
        },
    ],
};

/// The folder of models that the app carries, told by the desktop app before the server starts.
static CARRIED: OnceLock<RwLock<Option<PathBuf>>> = OnceLock::new();

/// Tells search where the app keeps the models it carries. Nothing is read until the model is looked for.
pub fn use_bundled_models(dir: PathBuf) {
    *CARRIED.get_or_init(Default::default).write().expect("bundled models") = Some(dir);
}

/// Files already checked against their checksum, by path, with the size and change time they had.
type Checked = HashMap<PathBuf, (u64, Option<std::time::SystemTime>, bool)>;

/// The bundled folder of the search model, when the app carries both files with their published size
/// and checksum. A file is checked again only when its size or change time differs.
pub fn bundled_dir() -> Option<PathBuf> {
    static CHECKED: OnceLock<RwLock<Checked>> = OnceLock::new();
    let dir = CARRIED.get()?.read().expect("bundled models").clone()?.join(MODEL.name);
    for file in MODEL.files {
        let path = dir.join(file.name);
        let Ok(meta) = fs::metadata(&path) else { return None };
        if meta.len() != file.size {
            return None;
        }
        let stamp = (meta.len(), meta.modified().ok());
        let checked = CHECKED.get_or_init(Default::default);
        if let Some((len, changed, ok)) = checked.read().expect("checked").get(&path)
            && (*len, *changed) == stamp
        {
            if !ok {
                return None;
            }
            continue;
        }
        let ok = fs::read(&path).is_ok_and(|content| sha256_hex(&content) == file.sha256);
        checked.write().expect("checked").insert(path, (stamp.0, stamp.1, ok));
        if !ok {
            return None;
        }
    }
    Some(dir)
}

/// Where the choice to use the bundled search model is kept: "yes" after the person agrees, "no" after
/// the person removes it. Being carried in the app is not a choice.
fn choice_file() -> PathBuf {
    crate::state::base_dir().join("Models").join(format!("{}.use", MODEL.name))
}

fn chose_bundled() -> bool {
    fs::read_to_string(choice_file()).is_ok_and(|text| text.trim() == "yes")
}

fn record_choice(agreed: bool) -> Result<(), String> {
    let path = choice_file();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    crate::format::atomic_write(&path, if agreed { b"yes" } else { b"no" }).map_err(|e| e.to_string())
}

/// Uses the bundled search model, because the person agreed. Nothing is downloaded or copied.
pub fn agree_to_bundled() -> Result<(), String> {
    if bundled_dir().is_none() {
        return Err("The app does not carry the search model.".into());
    }
    record_choice(true)?;
    *slot().write().expect("model lock") = None;
    Ok(())
}

/// Where the model is kept once a person has agreed to the download.
pub fn model_dir() -> PathBuf {
    crate::state::base_dir().join("Models").join(MODEL.name)
}

pub fn sha256_hex(content: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, content).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

pub struct Model {
    pub name: String,
    vocab: HashMap<String, u32>,
    unknown: u32,
    rows: Vec<f32>,
    width: usize,
}

impl Model {
    pub fn open(name: &str, dir: &Path) -> Result<Self, String> {
        let read = |file: &str| fs::read(dir.join(file)).map_err(|e| format!("The search model could not be read: {e}"));
        Self::parse(name, &read("model.safetensors")?, &read("tokenizer.json")?)
    }

    /// Reads a safetensors table and a WordPiece `tokenizer.json`.
    pub fn parse(name: &str, table: &[u8], tokenizer: &[u8]) -> Result<Self, String> {
        let broken = || "The search model file is damaged. Delete it and download it again.".to_string();
        let length = u64::from_le_bytes(table.get(..8).ok_or_else(broken)?.try_into().map_err(|_| broken())?) as usize;
        let header: serde_json::Value = serde_json::from_slice(table.get(8..length.saturating_add(8)).ok_or_else(broken)?).map_err(|_| broken())?;
        let info = &header["embeddings"];
        let number = |v: &serde_json::Value| v.as_u64().map(|n| n as usize).ok_or_else(broken);
        let (count, width) = (number(&info["shape"][0])?, number(&info["shape"][1])?);
        let (from, to) = (number(&info["data_offsets"][0])?, number(&info["data_offsets"][1])?);
        let at = |offset: usize| offset.saturating_add(8 + length);
        let data = table.get(at(from)..at(to)).ok_or_else(broken)?;
        if info["dtype"] != "F32" || width == 0 || Some(data.len()) != count.checked_mul(width).and_then(|n| n.checked_mul(4)) {
            return Err(broken());
        }
        let rows = data.as_chunks::<4>().0.iter().copied().map(f32::from_le_bytes).collect();

        let tokenizer: serde_json::Value = serde_json::from_slice(tokenizer).map_err(|_| broken())?;
        let vocab: HashMap<String, u32> = serde_json::from_value(tokenizer["model"]["vocab"].clone()).map_err(|_| broken())?;
        if vocab.values().any(|id| *id as usize >= count) {
            return Err(broken());
        }
        let unknown = *vocab.get("[UNK]").ok_or_else(broken)?;
        Ok(Self { name: name.into(), vocab, unknown, rows, width })
    }

    pub fn width(&self) -> usize {
        self.width
    }

    /// Word pieces the way BERT's uncased tokenizer cuts them. Unknown words are left out.
    fn pieces(&self, text: &str) -> Vec<u32> {
        let mut spaced = String::with_capacity(text.len() + 16);
        for c in text.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase) {
            if c.is_whitespace() || c.is_control() {
                spaced.push(' ');
            } else if stands_alone(c) {
                spaced.extend([' ', c, ' ']);
            } else {
                spaced.push(c);
            }
        }
        let mut out = Vec::new();
        let mut key = String::new();
        for word in spaced.split_whitespace() {
            let start = out.len();
            let mut at = 0;
            if word.chars().count() > 100 {
                continue;
            }
            while at < word.len() {
                let mut end = word.len();
                let found = loop {
                    key.clear();
                    if at > 0 {
                        key.push_str("##");
                    }
                    key.push_str(&word[at..end]);
                    if let Some(id) = self.vocab.get(&key) {
                        break Some(*id);
                    }
                    match word[at..end].char_indices().next_back() {
                        Some((cut, _)) if cut > 0 => end = at + cut,
                        _ => break None,
                    }
                };
                let Some(id) = found else {
                    out.truncate(start);
                    break;
                };
                out.push(id);
                at = end;
            }
        }
        out.retain(|id| *id != self.unknown);
        out
    }

    /// A unit vector in signed bytes, or `None` when no word is known.
    pub fn encode(&self, text: &str) -> Option<Vec<i8>> {
        let sum = self.mean(text)?;
        Some(sum.iter().map(|v| (v * 127.0).round().clamp(-127.0, 127.0) as i8).collect())
    }

    fn mean(&self, text: &str) -> Option<Vec<f32>> {
        let pieces = self.pieces(text);
        let mut sum = vec![0f32; self.width];
        for id in &pieces {
            let at = *id as usize * self.width;
            for (total, value) in sum.iter_mut().zip(&self.rows[at..at + self.width]) {
                *total += value;
            }
        }
        let length = sum.iter().map(|v| v * v).sum::<f32>().sqrt();
        if length <= f32::EPSILON {
            return None;
        }
        sum.iter_mut().for_each(|v| *v /= length);
        Some(sum)
    }
}

fn stands_alone(c: char) -> bool {
    c.is_ascii_punctuation()
        || matches!(c as u32,
            0xA1..=0xBF | 0x2010..=0x2027 | 0x2030..=0x205E | 0x3001..=0x3003 | 0x3008..=0x3011 | 0xFF01..=0xFF0F
            | 0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF | 0x20000..=0x2FA1F)
}

/// Cosine similarity of two vectors made by [`Model::encode`].
pub fn similarity(a: &[i8], b: &[i8]) -> f32 {
    let dot: i32 = a.iter().zip(b).map(|(x, y)| *x as i32 * *y as i32).sum();
    dot as f32 / (127.0 * 127.0)
}

/// Splits a document so that one long note does not blur into a single vector.
pub fn passages(title: &str, body: &str) -> Vec<String> {
    const WORDS: usize = 110;
    const MOST: usize = 64;
    let words: Vec<&str> = body.split_whitespace().collect();
    if words.is_empty() {
        return vec![title.to_string()];
    }
    words.chunks(WORDS).take(MOST).map(|part| format!("{title}. {}", part.join(" "))).collect()
}

fn slot() -> &'static RwLock<Option<Arc<Model>>> {
    static MODEL: OnceLock<RwLock<Option<Arc<Model>>>> = OnceLock::new();
    MODEL.get_or_init(Default::default)
}

/// The installed model, loaded on first use. `None` until a person has downloaded it, or agreed to use
/// the one the app carries.
pub fn installed() -> Option<Arc<Model>> {
    if let Some(model) = slot().read().expect("model lock").clone() {
        return Some(model);
    }
    let mut dir = model_dir();
    if !MODEL.files.iter().all(|f| fs::metadata(dir.join(f.name)).is_ok_and(|m| m.len() == f.size)) {
        if !chose_bundled() {
            return None;
        }
        dir = bundled_dir()?;
    }
    let model = Arc::new(Model::open(MODEL.name, &dir).ok()?);
    *slot().write().expect("model lock") = Some(model.clone());
    Some(model)
}

/// Keeps downloaded files after checking them. All of them or none.
pub fn install(files: &[(&str, Vec<u8>)]) -> Result<(), String> {
    let find = |name: &str| files.iter().find(|f| f.0 == name).map(|f| f.1.as_slice()).ok_or("The search model download is not complete.");
    for file in MODEL.files {
        if sha256_hex(find(file.name)?) != file.sha256 {
            return Err(format!("{} does not match its published checksum, so it was not kept.", file.name));
        }
    }
    for file in MODEL.files {
        crate::format::atomic_write(&model_dir().join(file.name), find(file.name)?).map_err(|e| e.to_string())?;
    }
    record_choice(true)?;
    *slot().write().expect("model lock") = None;
    Ok(())
}

pub fn remove() -> Result<(), String> {
    *slot().write().expect("model lock") = None;
    // Removing the model withdraws the choice to use the bundled one. The file in the app stays, unused.
    if choice_file().exists() || bundled_dir().is_some() {
        record_choice(false)?;
    }
    match fs::remove_dir_all(model_dir()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A tiny model with a few words, in the published file formats.
    pub(crate) fn tiny() -> Model {
        let rows: [(&str, [f32; 4]); 12] = [
            ("[UNK]", [9.0, 9.0, 9.0, 9.0]),
            ("gym", [1.0, 0.1, 0.0, 0.0]),
            ("fitness", [0.9, 0.2, 0.0, 0.0]),
            ("club", [0.6, 0.3, 0.1, 0.0]),
            ("invoice", [0.0, 0.0, 1.0, 0.1]),
            ("bill", [0.0, 0.1, 0.9, 0.1]),
            ("pay", [0.0, 0.0, 0.8, 0.3]),
            ("##ment", [0.0, 0.0, 0.5, 0.5]),
            ("cafe", [0.0, 1.0, 0.0, 0.0]),
            (".", [0.0, 0.0, 0.0, 0.1]),
            ("東", [0.0, 0.0, 0.0, 1.0]),
            ("京", [0.0, 0.0, 0.0, 0.8]),
        ];
        let header = format!("{{\"embeddings\":{{\"dtype\":\"F32\",\"shape\":[12,4],\"data_offsets\":[0,{}]}}}}", 12 * 4 * 4);
        let mut table = (header.len() as u64).to_le_bytes().to_vec();
        table.extend(header.bytes());
        for (_, row) in rows {
            table.extend(row.iter().flat_map(|v| v.to_le_bytes()));
        }
        let vocab: serde_json::Map<String, serde_json::Value> = rows.iter().enumerate().map(|(i, r)| (r.0.to_string(), i.into())).collect();
        let tokenizer = serde_json::json!({ "model": { "vocab": vocab } });
        Model::parse("tiny", &table, tokenizer.to_string().as_bytes()).unwrap()
    }

    #[test]
    fn words_are_cut_like_the_published_tokenizer() {
        let model = tiny();
        assert_eq!(model.pieces("Payment, CAFÉ 東京!"), [6, 7, 8, 10, 11]);
        assert!(model.pieces("zzz payzzz").is_empty(), "an unknown ending drops the whole word");
        assert_eq!(model.encode("zzz"), None);
    }

    #[test]
    fn related_texts_are_closer_than_unrelated_ones() {
        let model = tiny();
        let vector = |t: &str| model.encode(t).unwrap();
        let near = similarity(&vector("gym"), &vector("fitness club"));
        let far = similarity(&vector("gym"), &vector("pay the bill"));
        assert!(near > 0.9 && far < 0.2, "{near} {far}");
        assert!((similarity(&vector("gym"), &vector("gym")) - 1.0).abs() < 0.02);
    }

    #[test]
    fn a_damaged_file_is_refused() {
        assert!(Model::parse("x", b"short", b"{}").is_err());
        assert!(Model::parse("x", &[255; 40], b"{}").is_err());
        assert!(install(&[("model.safetensors", vec![1]), ("tokenizer.json", vec![2])]).unwrap_err().contains("checksum"));
    }

    #[test]
    fn long_text_becomes_several_passages() {
        assert_eq!(passages("T", ""), ["T"]);
        assert_eq!(passages("T", &"word ".repeat(250)).len(), 3);
    }
}
