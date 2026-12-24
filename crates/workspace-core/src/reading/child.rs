//! The reading process. It takes one file after another from standard input and writes what it
//! read to standard output. It opens no window, folder, Keychain or connection.

use std::io::{self, Cursor, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::time::Duration;

use super::{Why, memory};

/// Without another file for this long, it ends.
const IDLE: Duration = Duration::from_secs(10);
const PIECE: usize = 1 << 16;

/// Reads the kinds of file that a higher crate knows.
pub type Lent = fn(&[String], &[u8]) -> Result<Vec<u8>, Why>;

struct Job {
    /// Stands before every part of the answer, so that nothing a library prints is taken for it.
    mark: String,
    kind: Vec<String>,
    data: Vec<u8>,
}

fn number(input: &mut impl Read) -> Option<u64> {
    let mut bytes = [0; 8];
    input.read_exact(&mut bytes).ok()?;
    Some(u64::from_le_bytes(bytes))
}

fn exactly(input: &mut impl Read, length: u64) -> Option<Vec<u8>> {
    let mut data = vec![0; usize::try_from(length).ok()?];
    input.read_exact(&mut data).ok()?;
    Some(data)
}

fn request(input: &mut impl Read) -> Option<Job> {
    let length = number(input)?;
    let words = String::from_utf8(exactly(input, length)?).ok()?;
    let mut words = words.split('\0').map(str::to_string);
    let mark = words.next()?;
    // Set before the file arrives, which counts too.
    memory::limit(words.next()?.parse().ok()?);
    let kind = words.collect();
    let length = number(input)?;
    Some(Job { mark, kind, data: exactly(input, length)? })
}

pub(super) fn serve(lent: Lent) {
    memory::arm();
    let (jobs, next) = mpsc::sync_channel(0);
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        // The end of the input is the end of who asked, also while a file is being read.
        while let Some(job) = request(&mut input) {
            if jobs.send(job).is_err() {
                return;
            }
        }
        std::process::exit(0);
    });
    while let Ok(job) = next.recv_timeout(IDLE) {
        answer(job, lent);
    }
}

/// One part of the answer: `f` starts a file, `d` is more of it, `o` ends well and `e` says why not.
fn send(mark: &str, part: u8, data: &[u8]) {
    let mut out = io::stdout().lock();
    let length = (data.len() as u64).to_le_bytes();
    let sent = [mark.as_bytes(), &[part], &length, data].iter().try_for_each(|piece| out.write_all(piece));
    if sent.and_then(|()| out.flush()).is_err() {
        std::process::exit(0);
    }
}

fn answer(job: Job, lent: Lent) {
    let Job { mark, kind, data } = job;
    let part = |part, data: &[u8]| send(&mark, part, data);
    let number = |at: usize| kind.get(at).and_then(|word| word.parse::<u64>().ok()).unwrap_or(0);
    // The readers panic on some damaged files.
    let done = catch_unwind(AssertUnwindSafe(|| match kind.first().map(String::as_str) {
        Some("pdf") => pdf(&data, number(1) as u32, number(2) as usize).map(|text| part(b'd', text.as_bytes())),
        Some("unzip") => unzip(&data, number(1) as usize, number(2), number(3), &part),
        _ => lent(&kind, &data).map(|read| part(b'd', &read)),
    }))
    .unwrap_or(Err(Why::Damaged));
    memory::limit(usize::MAX);
    match done {
        Ok(()) => part(b'o', &[]),
        Err(why) => part(b'e', &[why as u8]),
    }
}

/// The text of the first `pages` pages of a PDF, a little over `limit` bytes at most.
fn pdf(data: &[u8], pages: u32, limit: usize) -> Result<String, Why> {
    let locked = |error: pdf_extract::Error| match error {
        pdf_extract::Error::InvalidPassword | pdf_extract::Error::Decryption(_) => Why::Password,
        _ => Why::Damaged,
    };
    let mut document = pdf_extract::Document::load_mem(data).map_err(locked)?;
    if document.is_encrypted() {
        document.decrypt("").map_err(|_| Why::Password)?;
    }
    let mut text = String::new();
    for page in 1..=pages.min(document.get_pages().len() as u32) {
        if text.len() > limit {
            break;
        }
        let into = &mut pdf_extract::PlainTextOutput::new(&mut text);
        pdf_extract::output_doc_page(&document, into, page).map_err(|_| Why::Damaged)?;
    }
    let mut text = text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
    // One page can hold far more than was asked for.
    let most = limit.saturating_add(PIECE);
    if text.len() > most {
        text.truncate((0..=most).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0));
    }
    Ok(text)
}

/// Every file of a ZIP by its name. Hidden ones are named and not unpacked. A file is cut after
/// `most_each` bytes, and more than `most` in all is refused: the sizes a ZIP claims are not
/// believed.
fn unzip(data: &[u8], entries: usize, most: u64, most_each: u64, part: &dyn Fn(u8, &[u8])) -> Result<(), Why> {
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(|_| Why::Damaged)?;
    if archive.len() > entries {
        return Err(Why::TooMany);
    }
    let (mut total, mut piece) = (0, vec![0; PIECE]);
    for index in 0..archive.len() {
        // What cannot be opened here is locked with a password or damaged.
        let entry = archive.by_index(index).map_err(|_| Why::Password)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        part(b'f', name.as_bytes());
        if super::hidden_in_zip(&name) {
            continue;
        }
        let mut entry = entry.take(most_each);
        loop {
            let read = entry.read(&mut piece).map_err(|_| Why::Password)?;
            if read == 0 {
                break;
            }
            total += read as u64;
            if total > most {
                return Err(Why::TooLarge);
            }
            part(b'd', &piece[..read]);
        }
    }
    Ok(())
}
