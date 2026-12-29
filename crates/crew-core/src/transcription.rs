//! On-demand, local text suggestions for a pending picture or an unreadable PDF.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgb, RgbImage};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Semaphore;

use crate::entry::clip;
use crate::extract::TEXT_LIMIT;
use crate::fields::{Id, Text, Version, Whole, parse};
use crate::module::{Action, Module};
use crate::{Config, Ctx, Entry, Error, Result, brain, library, now, previews, require, valid};

static READERS: Semaphore = Semaphore::const_new(2);
const PATIENCE: Duration = Duration::from_secs(12);
const UNREADABLE: &str = "This image could not be read. Add a description manually.";
const MISSING: &str = "No local text reader is available. Add a description manually.";

pub static MODULE: Module = Module {
    name: "transcription",
    actions: &[Action { name: "brain.transcribe", run: |c, v| Ok(save(c, parse(v)?)?.view()) }],
    ..Module::NONE
};

fn first_page() -> Whole<0, 99_999> {
    Whole(0)
}

/// One page to read, pinned to the versions the person is looking at.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    id: Id,
    version: Version,
    source_version: Version,
    file_version: Version,
    #[serde(default = "first_page")]
    index: Whole<0, 99_999>,
}

/// The records a reading belongs to.
#[derive(Clone, Copy)]
pub struct Pins<'a> {
    id: &'a str,
    version: i64,
    source: i64,
    file: i64,
}

impl Request {
    pub fn pins(&self) -> Pins<'_> {
        Pins { id: &self.id, version: self.version.0, source: self.source_version.0, file: self.file_version.0 }
    }

    pub fn index(&self) -> usize {
        self.index.0 as usize
    }
}

/// The pending entry, its source and the file, while the member may still change all three.
pub fn inputs(ctx: &Ctx, p: Pins) -> Result<(Entry, Entry, Entry)> {
    let item = brain::managed(ctx, p.id, "knowledge", Some(p.version))?;
    let source = brain::managed(ctx, item.text("source"), "source", Some(p.source))?;
    let unread = item.text("state") == "pending" && item.text("text").trim().is_empty();
    valid(
        unread && source.text("type") == "File" && source.has("enabled"),
        "Choose an enabled, unread file in To review.",
    )?;
    let file = ctx.at(source.text("artifact"), "artifact", p.file)?;
    let readable = file.text("type") == "Images" || file.text("mime") == "application/pdf";
    let same = [&source, &file].iter().all(|other| {
        item.scope == other.scope && item.text("room") == other.text("room") && item.text("agent") == other.text("agent")
    });
    valid(file.has("uploaded") && readable && same, "Choose an image or PDF with the same audience.")?;
    Ok((item, source, file))
}

pub fn original(ctx: &Ctx, p: Pins) -> Result<(Entry, Vec<u8>)> {
    let (_, _, file) = inputs(ctx, p)?;
    let data = library::content(ctx, &file.id)?;
    Ok((file, data))
}

/// Strips metadata, applies orientation and puts transparent text on white. Only this re-encoded
/// PNG of a bounded size reaches the reading program.
fn readable_image(raw: &[u8]) -> Result<(Vec<u8>, bool)> {
    let gif = "Text can’t be read from GIF pictures. Add a description, or a PNG or JPEG copy.";
    let (white, animated) = flat(raw, 2400, gif)?;
    let mut png = Cursor::new(Vec::new());
    white.write_to(&mut png, ImageFormat::Png).map_err(|_| Error::new(422, UNREADABLE))?;
    Ok((png.into_inner(), animated))
}

/// A picture without its metadata, turned upright, on white and no longer than `longest` pixels a
/// side. Also tells whether it was animated, of which only the first frame remains.
pub(crate) fn flat(raw: &[u8], longest: u32, gif: &str) -> Result<(RgbImage, bool)> {
    let unreadable = |_| Error::new(422, UNREADABLE);
    let open = || ImageReader::new(Cursor::new(raw)).with_guessed_format().map_err(|_| Error::new(422, UNREADABLE));
    let format = open()?.format();
    valid(format != Some(ImageFormat::Gif), gif)?;
    let supported = matches!(format, Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP));
    valid(supported, UNREADABLE)?;
    let animated = match format {
        Some(ImageFormat::Png) => PngDecoder::new(Cursor::new(raw)).and_then(|d| d.is_apng()).map_err(unreadable)?,
        Some(ImageFormat::WebP) => WebPDecoder::new(Cursor::new(raw)).map_err(unreadable)?.has_animation(),
        _ => false,
    };
    let mut decoder = open()?.into_decoder().map_err(unreadable)?;
    let (width, height) = decoder.dimensions();
    valid(u64::from(width) * u64::from(height) <= 32_000_000, "Use a smaller image.")?;
    let turn = decoder.orientation().map_err(unreadable)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(unreadable)?;
    if width > longest || height > longest {
        image = image.thumbnail(longest, longest);
    }
    image.apply_orientation(turn);
    let pixels = image.to_rgba8();
    let white = RgbImage::from_fn(pixels.width(), pixels.height(), |x, y| {
        let [r, g, b, a] = pixels.get_pixel(x, y).0;
        let over = |c: u8| ((u16::from(c) * u16::from(a) + 255 * (255 - u16::from(a)) + 127) / 255) as u8;
        Rgb([over(r), over(g), over(b)])
    });
    Ok((white, animated))
}

/// A Mac app starts with a short PATH that misses where package managers install.
fn find() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let usual = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from);
    let folders = std::env::split_paths(&path).filter(|folder| folder.is_absolute()).chain(usual);
    folders.map(|folder| folder.join("tesseract")).find(|program| program.is_file())
}

/// Ends the program and everything it started, however the reading ends.
struct Group(u32);

impl Drop for Group {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(group) = rustix::process::Pid::from_raw(self.0 as i32) {
            let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
        }
    }
}

/// Runs the reading program on one PNG. Started directly, with no shell and none of Mercury's
/// settings or keys.
async fn recognize(reader: &Path, png: Vec<u8>, patience: Duration) -> Result<String> {
    guard::policy::never_on_a_server("Reading text with a program").map_err(|why| Error::new(403, why.message))?;
    let mut command = tokio::process::Command::new(reader);
    command
        .args(["stdin", "stdout", "-l", "eng", "--psm", "6"])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("OMP_THREAD_LIMIT", "1")
        .envs(["HOME", "TMPDIR", "TESSDATA_PREFIX"].iter().filter_map(|k| Some((k, std::env::var_os(k)?))))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn().map_err(|error| {
        let missing = error.kind() == std::io::ErrorKind::NotFound;
        Error::new(503, if missing { MISSING } else { "The local text reader could not start." })
    })?;
    let _group = child.id().map(Group);
    let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(Error::new(503, "The local text reader could not start."));
    };
    // Enough bytes for more characters than are ever kept.
    let most = 4 * (TEXT_LIMIT as u64 + 1);
    let run = async {
        let send = async {
            // A program that stops early says so with its exit status.
            let _ = input.write_all(&png).await;
            drop(input);
        };
        let receive = async {
            let (mut text, mut output) = (Vec::new(), output.take(most));
            let read = output.read_to_end(&mut text).await;
            (read, text)
        };
        let ((), (read, text)) = tokio::join!(send, receive);
        read?;
        let failed = (text.len() as u64) < most && !child.wait().await?.success();
        std::io::Result::Ok((failed, text))
    };
    let (failed, text) = tokio::time::timeout(patience, run)
        .await
        .map_err(|_| Error::new(408, "Reading took too long. Retry or type the text yourself."))?
        .map_err(|_| Error::new(503, "The local text reader could not start."))?;
    require(!failed, 503, "Check that the local reader has English available.")?;
    Ok(String::from_utf8_lossy(&text).replace('\0', "").trim().to_string())
}

/// A suggestion for one page. Nothing is saved.
pub async fn suggest(config: &Config, file: Entry, raw: Vec<u8>, index: usize) -> Result<Value> {
    let waited = tokio::time::timeout(Duration::from_secs(2), READERS.acquire()).await;
    let _reader = waited.ok().and_then(|permit| permit.ok());
    require(_reader.is_some(), 503, "Both readers are busy. Try again shortly.")?;
    let picture = move || -> Result<(u64, Vec<u8>, bool)> {
        if file.text("type") == "Images" {
            valid(index == 0, "Choose the first image.")?;
            let (png, animated) = readable_image(&raw)?;
            return Ok((1, png, animated));
        }
        let page = previews::preview(&file, &raw, index)?;
        let png = STANDARD.decode(page["image"].as_str().unwrap_or("")).map_err(|_| Error::new(422, UNREADABLE))?;
        Ok((page["count"].as_u64().unwrap_or(1), png, false))
    };
    let prepared = tokio::task::spawn_blocking(picture).await;
    let (count, png, animated) = prepared.map_err(|_| Error::new(422, UNREADABLE))??;
    let image = STANDARD.encode(&png);
    let reader = config.text_reader.clone().or_else(find).ok_or_else(|| Error::new(503, MISSING))?;
    let text = recognize(&reader, png, PATIENCE).await?;
    let clipped = text.chars().count() > TEXT_LIMIT;
    Ok(json!({"count": count, "index": index, "animated": animated, "text": clip(&text, TEXT_LIMIT),
        "clipped": clipped, "image": image}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Save {
    id: Id,
    version: Version,
    source_version: Version,
    file_version: Version,
    text: Text<1, TEXT_LIMIT>,
}

fn save(ctx: &Ctx, p: Save) -> Result<Entry> {
    let pins = Pins { id: &p.id, version: p.version.0, source: p.source_version.0, file: p.file_version.0 };
    let (mut item, mut source, _) = inputs(ctx, pins)?;
    valid(!p.text.contains('\0'), "Use plain text.")?;
    // A person can supply or correct the whole text. It is never a statement that the reader saw
    // these exact words. The file stays unchanged.
    source.update(json!({"original": &*p.text, "transcribed": now(), "transcriber": ctx.actor,
        "notice": "Transcription supplied for review. Check it against the original file."}));
    ctx.save_with_history(&mut source)?;
    item.update(json!({"text": &*p.text, "reviewed": 0, "reviewer": "", "inferred": true}));
    ctx.save_with_history(&mut item)?;
    Ok(item)
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn program(folder: &Path, body: &str) -> PathBuf {
        let path = folder.join("reader");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        path
    }

    #[tokio::test]
    async fn a_reader_that_hangs_is_ended_with_everything_it_started() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("child");
        let body = format!("sleep 30 &\necho $! > '{}'\nwait", note.display());
        let reader = program(folder.path(), &body);
        let error = recognize(&reader, vec![1; 100_000], Duration::from_secs(2)).await.unwrap_err();
        assert_eq!(error.status, 408);
        let child: i32 = std::fs::read_to_string(note).unwrap().trim().parse().unwrap();
        let alive = || rustix::process::test_kill_process(rustix::process::Pid::from_raw(child).unwrap()).is_ok();
        for _ in 0..100 {
            if !alive() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the program's own child still runs");
    }

    #[tokio::test]
    async fn output_is_bounded_and_a_failing_reader_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let reader = program(folder.path(), "exec yes reading");
        let text = recognize(&reader, Vec::new(), PATIENCE).await.unwrap();
        assert!(text.len() <= 4 * (TEXT_LIMIT + 1) && text.chars().count() > TEXT_LIMIT);
        let reader = program(folder.path(), "exit 1");
        let error = recognize(&reader, vec![0; 100_000], PATIENCE).await.unwrap_err();
        assert_eq!((error.status, &*error.message), (503, "Check that the local reader has English available."));
    }
}
