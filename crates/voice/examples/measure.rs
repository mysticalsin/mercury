//! Measures wrong words and delay with a speech model that is already on this computer.
//!
//! `cargo run -p voice --release --example measure -- <models folder> <model> <sound folder>`
//!
//! The sound folder holds one folder for each language (`en`, `fr`, `it`, `pt`, `es`), and in each
//! `name.wav` with what was said in `name.txt`. The numbers are printed and written to
//! `measured.md` in the sound folder. Nothing is downloaded.

use std::path::PathBuf;
use std::time::Instant;

use voice::{CancellationToken, Engine, Models, Result, Whisper, audio, measure::word_errors};

fn main() -> Result<()> {
    let mut given = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(models), Some(model), Some(sounds)) = (given.next(), given.next(), given.next()) else {
        eprintln!("Give the models folder, the model and the sound folder.");
        std::process::exit(2);
    };
    let model = model.to_string_lossy().into_owned();
    let engine = Whisper::new(Models::new(models));
    let mut table = format!(
        "Model: {model}\n\n| Language | Files | Words | Wrong words | Seconds of work per second of sound |\n| --- | --- | --- | --- | --- |\n"
    );
    for language in ["en", "fr", "it", "pt", "es"] {
        let (mut files, mut wrong, mut words, mut worked, mut lasted) = (0, 0, 0, 0.0, 0.0);
        for entry in std::fs::read_dir(sounds.join(language)).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "wav") {
                continue;
            }
            let (Ok(bytes), Ok(said)) = (std::fs::read(&path), std::fs::read_to_string(path.with_extension("txt"))) else {
                eprintln!("Skipped {}: its sound or its words cannot be read.", path.display());
                continue;
            };
            let speech = audio::wav(&bytes).and_then(|(shape, data)| audio::speech(shape, data))?;
            lasted += speech.len() as f64 / f64::from(audio::RATE);
            let started = Instant::now();
            let mut listener = engine.open(&model, language, CancellationToken::new())?;
            let mut heard = vec![];
            for piece in speech.chunks(audio::RATE as usize * 30) {
                heard.extend(listener.hear(piece, false)?);
            }
            worked += started.elapsed().as_secs_f64();
            let (errors, count) = word_errors(&said, &voice::engine::join(&heard));
            (files, wrong, words) = (files + 1, wrong + errors, words + count);
        }
        let row = if files == 0 || words == 0 {
            format!("| {language} | 0 | 0 | not measured | not measured |\n")
        } else {
            let rate = 100.0 * wrong as f64 / words as f64;
            format!("| {language} | {files} | {words} | {rate:.1}% | {:.2} |\n", worked / lasted)
        };
        table.push_str(&row);
    }
    engine.close();
    print!("{table}");
    std::fs::write(sounds.join("measured.md"), table).map_err(|e| voice::Error::Failed(e.to_string()))
}
