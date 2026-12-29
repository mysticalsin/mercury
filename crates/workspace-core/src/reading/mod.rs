//! Files from outside are read by a second process of this program. A file can make a reader of PDF,
//! Office or ZIP files run out of stack or memory, or never end: that ends the second process, and
//! the file counts as not readable. Nothing here is ever read in the main process instead.

mod child;
mod memory;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, LazyLock, Mutex, mpsc};
use std::time::{Duration, Instant};

pub use child::Lent;

/// The hidden first argument that starts a program as a reading process.
pub const ARGUMENT: &str = "--mercury-read-files";
/// A reading process that was idle longer than this is not asked again: it may be about to end.
const FRESH: Duration = Duration::from_secs(5);
/// How much of what a library prints is passed over.
const NOISE: u64 = 16 << 20;
/// Failures that are remembered, before the list is started anew.
const REMEMBERED: usize = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub time: Duration,
    /// How long it may wait for its turn.
    pub turn: Duration,
    /// Bytes of memory, the file itself included.
    pub memory: usize,
}

impl Default for Limits {
    fn default() -> Self {
        let megabytes = if cfg!(target_os = "macos") { 512 } else { 256 };
        Self { time: Duration::from_secs(30), turn: Duration::from_secs(30), memory: megabytes << 20 }
    }
}

/// Why a file was not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Password = 1,
    Damaged,
    TooLarge,
    TooMany,
    /// The reading process died on it.
    Crashed,
    Slow,
    /// No reading process could be started, or none was free in time. Nothing is known about the file.
    Unavailable,
}

impl Why {
    /// What a person is told, with what to do about it.
    pub fn sentence(self) -> &'static str {
        match self {
            Self::Password => "This file is protected by a password. Save a copy without the password, then add that copy.",
            Self::Damaged | Self::Crashed => "This file is damaged, so its words could not be read. Save a new copy of it, then add that copy.",
            Self::TooLarge => "This file is too large to read. Split it into smaller files, then add those.",
            Self::TooMany => "This ZIP holds too many files. Unzip it and add the folders you need.",
            Self::Slow => "Reading this file took too long. Split it or save a simpler copy, then add that.",
            Self::Unavailable => "Mercury could not read this file just now. Try again in a minute. If that does not help, restart Mercury.",
        }
    }

    fn of(code: u8) -> Self {
        let all = [Self::Password, Self::Damaged, Self::TooLarge, Self::TooMany, Self::Crashed, Self::Slow];
        all.into_iter().find(|why| *why as u8 == code).unwrap_or(Self::Damaged)
    }
}

/// One file of an answer. Only a ZIP gives names.
#[derive(Default)]
struct Part {
    name: String,
    data: Vec<u8>,
}

/// Whether this program answers [`ARGUMENT`] itself.
static ANSWERS: AtomicBool = AtomicBool::new(false);

/// The first thing a program does. As a reading process it reads files until there are none, and
/// ends here.
pub fn answer_if_asked(lent: Lent) {
    if std::env::args_os().nth(1).is_some_and(|first| first == ARGUMENT) {
        child::serve(lent);
        std::process::exit(0);
    }
    ANSWERS.store(true, Ordering::Relaxed);
}

fn program() -> Option<PathBuf> {
    let own = std::env::current_exe().ok()?;
    if ANSWERS.load(Ordering::Relaxed) {
        return Some(own);
    }
    // A test program of Cargo does not answer: `local-brain`, built beside it, does.
    if let Some(deps) = own.parent().filter(|folder| folder.ends_with("deps")) {
        return Some(deps.parent()?.join("local-brain"));
    }
    own.ancestors()
        .skip(1)
        .take(6)
        .map(|folder| folder.join("local-brain"))
        .find(|path| path.is_file())
}

struct Worker {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    used: Instant,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Worker {
    fn start() -> Option<Self> {
        let mut process = Command::new(program()?)
            .arg(ARGUMENT)
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let (input, output) = (process.stdin.take()?, BufReader::new(process.stdout.take()?));
        Some(Self { process, input, output, used: Instant::now() })
    }

    /// Why a process that stopped answering did so.
    fn ended(&mut self) -> Why {
        // One that still runs, and only answered wrongly, is not waited for.
        let _ = self.process.kill();
        match self.process.wait().ok().map(|status| status.code()) {
            // Ended by a signal, as a stack that overflows does.
            Some(None) => Why::Crashed,
            Some(Some(memory::FULL)) => Why::TooLarge,
            _ => Why::Unavailable,
        }
    }
}

/// At most two reading processes: the places of those that are free, kept running or not.
static FREE: LazyLock<(Mutex<Vec<Option<Worker>>>, Condvar)> = LazyLock::new(|| (Mutex::new(vec![None, None]), Condvar::new()));

/// One place, given back when this is dropped.
struct Place(Option<Worker>);

impl Place {
    /// None when no place became free in time.
    fn take(turn: Duration) -> Option<Self> {
        let (free, given) = &*FREE;
        let waited = given.wait_timeout_while(free.lock().expect("reading places"), turn, |free| free.is_empty());
        waited.expect("reading places").0.pop().map(Self)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let (free, given) = &*FREE;
        let worker = self.0.take();
        let mut free = free.lock().expect("reading places");
        // A running process is taken first.
        let at = if worker.is_some() { free.len() } else { 0 };
        free.insert(at, worker);
        given.notify_one();
    }
}

struct Question<'a> {
    kind: &'a [&'a str],
    data: &'a [u8],
    /// The most bytes of an answer.
    most: usize,
    limits: Limits,
}

fn exchange(input: &mut ChildStdin, output: &mut BufReader<ChildStdout>, question: &Question) -> std::io::Result<Result<Vec<Part>, Why>> {
    let mark = format!("{}:", uuid::Uuid::new_v4().simple());
    let words = [&mark, question.limits.memory.to_string().as_str()].into_iter().chain(question.kind.iter().copied()).collect::<Vec<_>>().join("\0");
    input.write_all(&(words.len() as u64).to_le_bytes())?;
    input.write_all(words.as_bytes())?;
    input.write_all(&(question.data.len() as u64).to_le_bytes())?;
    input.write_all(question.data)?;
    input.flush()?;

    let broken = || std::io::Error::from(std::io::ErrorKind::UnexpectedEof);
    let (mut parts, mut left): (Vec<Part>, usize) = (vec![], question.most);
    loop {
        let (mut passed, mut noise) = (vec![], output.by_ref().take(NOISE));
        while !passed.ends_with(mark.as_bytes()) {
            if noise.read_until(b':', &mut passed)? == 0 {
                return Err(broken());
            }
        }
        let mut head = [0; 9];
        output.read_exact(&mut head)?;
        let length = u64::from_le_bytes(head[1..].try_into().expect("eight bytes"));
        // Names count too, so that a ZIP cannot name its way past the limit.
        let Some(rest) = usize::try_from(length).ok().and_then(|length| left.checked_sub(length)) else {
            return Ok(Err(Why::TooLarge));
        };
        let length = left - rest;
        left = rest;
        let mut data = vec![0; length];
        output.read_exact(&mut data)?;
        match head[0] {
            b'f' => parts.push(Part { name: String::from_utf8_lossy(&data).into_owned(), data: vec![] }),
            b'd' => match parts.last_mut() {
                Some(part) => part.data.append(&mut data),
                None => parts.push(Part { name: String::new(), data }),
            },
            b'o' => return Ok(Ok(parts)),
            _ => return Ok(Err(Why::of(data.first().copied().unwrap_or(0)))),
        }
    }
}

fn ask(question: &Question) -> Result<Vec<Part>, Why> {
    let mut place = Place::take(question.limits.turn).ok_or(Why::Unavailable)?;
    if place.0.as_ref().is_some_and(|worker| worker.used.elapsed() > FRESH) {
        place.0 = None;
    }
    if place.0.is_none() {
        place.0 = Worker::start();
    }
    let worker = place.0.as_mut().ok_or(Why::Unavailable)?;
    let Worker { process, input, output, .. } = worker;
    let (answered, late) = std::thread::scope(|threads| {
        let (tell, told) = mpsc::channel();
        threads.spawn(move || tell.send(exchange(input, output, question)));
        match told.recv_timeout(question.limits.time) {
            Ok(answered) => (Some(answered), false),
            // Its end closes the pipes, which ends the thread.
            Err(_) => {
                let _ = process.kill();
                (None, true)
            }
        }
    });
    match answered {
        Some(Ok(answer)) => {
            worker.used = Instant::now();
            // One that was cut off in the middle of an answer is not asked again.
            if answer.as_ref().err() == Some(&Why::TooLarge) {
                place.0 = None;
            }
            answer
        }
        _ => {
            let why = if late { Why::Slow } else { worker.ended() };
            place.0 = None;
            Err(why)
        }
    }
}

/// What files that could not be read, or held nothing, gave: by their content. A file is not tried
/// again by every search. A new version of Mercury is a new process and tries it again.
static KNOWN: LazyLock<Mutex<HashMap<String, Option<Why>>>> = LazyLock::new(Mutex::default);

/// Lets a file be read again that could not be read before, because a person asks for it.
pub fn try_again(data: &[u8]) {
    let content = crate::embed::sha256_hex(data);
    KNOWN.lock().expect("read files").retain(|key, _| !key.starts_with(&content));
}

fn read(kind: &[&str], data: &[u8], most: usize, limits: Limits) -> Result<Vec<Part>, Why> {
    let key = format!("{}:{}:{limits:?}", crate::embed::sha256_hex(data), kind.join(" "));
    if let Some(known) = KNOWN.lock().expect("read files").get(&key) {
        return known.map_or_else(|| Ok(vec![]), Err);
    }
    let answer = ask(&Question { kind, data, most, limits });
    let keep = match &answer {
        Ok(parts) => parts.iter().all(|part| part.name.is_empty() && part.data.is_empty()).then_some(None),
        Err(Why::Unavailable) => None,
        Err(why) => Some(Some(*why)),
    };
    if let Some(keep) = keep {
        let mut known = KNOWN.lock().expect("read files");
        if known.len() >= REMEMBERED {
            known.clear();
        }
        known.insert(key, keep);
    }
    answer
}

/// What the reading process makes of one file, for the kinds a higher crate lends it. The answer
/// has at most `most` bytes.
pub fn lent(kind: &[&str], data: &[u8], most: usize) -> Result<Vec<u8>, Why> {
    Ok(read(kind, data, most, Limits::default())?.pop().map(|part| part.data).unwrap_or_default())
}

/// The text of the first `pages` pages of a PDF, a little over `limit` bytes at most.
pub fn pdf(data: &[u8], pages: u32, limit: usize, limits: Limits) -> Result<String, Why> {
    let (pages, most) = (pages.to_string(), limit.to_string());
    let parts = read(&["pdf", &pages, &most], data, limit.saturating_add(1 << 20), limits)?;
    Ok(parts.into_iter().next().map(|part| String::from_utf8_lossy(&part.data).into_owned()).unwrap_or_default())
}

/// Whether a path inside a ZIP is one that nobody put there by hand.
pub fn hidden_in_zip(path: &str) -> bool {
    path.split(['/', '\\']).any(|part| part.starts_with('.') || part == "__MACOSX")
}

/// Every file of a ZIP, with its name as the ZIP writes it. Hidden ones come empty. No more than
/// `entries` files, `most` bytes in all, and `most_each` of one file, which is cut there.
pub fn unzip(data: &[u8], entries: usize, most: u64, most_each: u64) -> Result<Vec<(String, Vec<u8>)>, Why> {
    let words = [entries.to_string(), most.to_string(), most_each.to_string()];
    let kind: Vec<&str> = std::iter::once("unzip").chain(words.iter().map(String::as_str)).collect();
    let names = entries.saturating_mul(1024);
    let most = usize::try_from(most).unwrap_or(usize::MAX).saturating_add(names);
    Ok(read(&kind, data, most, Limits::default())?.into_iter().map(|part| (part.name, part.data)).collect())
}
