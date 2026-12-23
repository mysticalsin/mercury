//! Log files, and the diagnostics a person can save for whoever helps them. Nothing here is sent.
//!
//! A log line says when, how serious and where in the source, and never what was said: the words of
//! a message can hold anything a person wrote. Only numbers, yes or no, and the numbers of system
//! errors and web answers are taken from it.

use std::fmt::{Debug, Write as _};
use std::fs;
use std::io::{Cursor, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

use chrono::{Days, NaiveDate, SecondsFormat, Utc};
use regex::Regex;
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::prelude::*;
use zip::write::{SimpleFileOptions, ZipWriter};

/// Days of log files that are kept, today included.
const DAYS: u64 = 7;
/// A day that fills this starts again. What it held stays as the earlier part of the day.
const MOST: u64 = 256 * 1024;

const ABOUT: &str = "A log line says when, how serious and where in Mercury's source code. It does not hold the words \
                     of the message, or anything you wrote.";

/// Takes out what could be a key, an e-mail address or the name of a home folder.
pub fn clean(text: &str) -> String {
    static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        [
            (r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]+", "$1 [removed]"),
            (r#"(?i)([?&](?:k|key|token|access_token|refresh_token|client_secret|code)=)[^&\s"']+"#, "${1}[removed]"),
            (
                r"\b(?:sk-|sec_pat_|ghp_|gho_|ghu_|ghs_|github_pat_|xox[abprs]-|ya29\.|AIza|ntn_|secret_|lin_(?:api|oauth)_|gsk_|xai-|fc-|eyJ)[A-Za-z0-9_.-]{8,}",
                "[key]",
            ),
            (r"[\w.%+-]+@[\w-]+(?:\.[\w-]+)+", "[address]"),
            (r#"(?:/Users/|/home/|[A-Za-z]:\\Users\\)[^/\\\s"':]+"#, "~"),
            // Long runs of letters and digits are how keys without a known start look.
            (r"\b[A-Za-z0-9_-]{32,}\b", "[key]"),
        ]
        .map(|(pattern, with)| (Regex::new(pattern).expect("redaction rule"), with))
        .into()
    });
    let mut text = text.to_string();
    // The home folder first: its name may hold spaces, which the rule below stops at.
    if let Some(home) = directories::UserDirs::new().map(|dirs| dirs.home_dir().display().to_string())
        && home.len() > 1
    {
        text = text.replace(&home, "~");
    }
    for (rule, with) in RULES.iter() {
        text = rule.replace_all(&text, *with).into_owned();
    }
    text
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// The log files of one state folder.
pub struct Logs {
    folder: PathBuf,
    turn: Mutex<()>,
}

impl Logs {
    pub fn new(state: &Path) -> Self {
        Self { folder: state.join("logs"), turn: Mutex::default() }
    }

    fn line(&self, text: &str) {
        self.write(Utc::now().date_naive(), &clean(text));
    }

    /// A log that cannot be written is left out: there is nowhere else to say so.
    fn write(&self, day: NaiveDate, line: &str) {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        let file = self.folder.join(format!("mercury-{day}.log"));
        match fs::metadata(&file) {
            Ok(found) if found.len() + line.len() as u64 >= MOST => {
                let _ = fs::rename(&file, self.folder.join(format!("mercury-{day}.earlier.log")));
            }
            Ok(_) => {}
            Err(_) => {
                let mut folder = fs::DirBuilder::new();
                folder.recursive(true);
                #[cfg(unix)]
                std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
                let _ = folder.create(&self.folder);
                self.drop_old(day);
            }
        }
        let mut open = fs::OpenOptions::new();
        open.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
        if let Ok(mut file) = open.open(&file) {
            let _ = writeln!(file, "{line}");
        }
    }

    fn drop_old(&self, today: NaiveDate) {
        let Some(oldest) = today.checked_sub_days(Days::new(DAYS - 1)) else { return };
        for (name, day) in files(&self.folder) {
            if day < oldest {
                let _ = fs::remove_file(self.folder.join(name));
            }
        }
    }
}

/// The log files in `folder` by name and day, oldest first. Nothing else in it counts.
fn files(folder: &Path) -> Vec<(String, NaiveDate)> {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^mercury-(\d{4}-\d{2}-\d{2})(\.earlier)?\.log$").expect("log name"));
    let mut found: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let day: NaiveDate = NAME.captures(&name)?[1].parse().ok()?;
            Some((name, day))
        })
        .collect();
    // ".earlier.log" sorts before ".log", so a day reads in order.
    found.sort();
    found
}

/// How much the log files of one state folder hold.
pub fn log_bytes(state: &Path) -> u64 {
    let folder = state.join("logs");
    files(&folder).iter().filter_map(|(name, _)| fs::metadata(folder.join(name)).ok()).map(|found| found.len()).sum()
}

/// Removes the log files, and nothing else that may lie beside them.
pub fn clear_logs(state: &Path) -> std::io::Result<()> {
    let folder = state.join("logs");
    files(&folder).into_iter().try_for_each(|(name, _)| fs::remove_file(folder.join(name)))
}

/// What of an event is written besides its place.
#[derive(Default)]
struct Facts(String);

impl Facts {
    /// The numbers of system errors and web answers say what failed without saying whose.
    fn numbers(&mut self, text: &str) {
        static NUMBERS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\b(os error \d{1,5}|status(?: code)?:? [1-5]\d\d)\b").expect("numbers"));
        for found in NUMBERS.find_iter(text) {
            let _ = write!(self.0, " {}", found.as_str());
        }
    }
}

impl Visit for Facts {
    fn record_debug(&mut self, _: &Field, value: &dyn Debug) {
        self.numbers(&format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        // Messages passed on from the `log` crate name their module in a field of their own.
        if field.name() == "log.target" {
            let _ = write!(self.0, " {value}");
        } else {
            self.numbers(value);
        }
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        let _ = write!(self.0, " {}={value}", field.name());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        let _ = write!(self.0, " {}={value}", field.name());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        let _ = write!(self.0, " {}={value}", field.name());
    }
}

impl<S: Subscriber> Layer<S> for Logs {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let about = event.metadata();
        let mut facts = Facts::default();
        event.record(&mut facts);
        self.line(&format!(
            "{} {} {} {}:{}{}",
            now(),
            about.level(),
            about.target(),
            about.file().unwrap_or("?"),
            about.line().unwrap_or(0),
            facts.0
        ));
    }
}

/// Records where Mercury broke and which version it was, never the message of the panic.
pub fn record_panics(state: &Path) {
    let logs = Logs::new(state);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let place = panic.location().map_or_else(
            || "an unknown place".to_string(),
            |at| format!("{}:{}:{}", at.file(), at.line(), at.column()),
        );
        logs.line(&format!("{} PANIC mercury {} at {place}", now(), env!("CARGO_PKG_VERSION")));
        before(panic);
    }));
}

/// Everything Mercury logs goes to `terminal` and, without its words, to the log files.
pub fn start<W>(terminal: W)
where
    W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    let state = workspace_core::state::base_dir();
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_writer(terminal))
        .with(Logs::new(&state))
        .init();
    record_panics(&state);
}

pub fn system() -> String {
    // The version of macOS, from the file every Mac has.
    let version = fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").ok().and_then(|plist| {
        let (_, after) = plist.split_once("<key>ProductVersion</key>")?;
        let (_, after) = after.split_once("<string>")?;
        Some(after.split_once("</string>")?.0.to_string())
    });
    format!("{} {} ({})", std::env::consts::OS, version.unwrap_or_default(), std::env::consts::ARCH)
}

/// The newest lines that report something wrong, oldest first. They are log lines: no words of a message.
pub fn errors(files: &[(String, String)]) -> Vec<String> {
    let lines = files.iter().filter(|(name, _)| name.starts_with("logs/")).flat_map(|(_, text)| text.lines());
    let mut found: Vec<String> =
        lines.filter(|line| [" ERROR ", " WARN ", " PANIC "].iter().any(|level| line.contains(level))).map(String::from).collect();
    found.drain(..found.len().saturating_sub(20));
    found
}

/// What a saved diagnostics file holds, by name, so that a person can see it first.
pub fn contents(state: &Path) -> Vec<(String, String)> {
    let about = format!("Mercury {}\nSystem: {}\nSaved: {}\n\n{ABOUT}\n", env!("CARGO_PKG_VERSION"), system(), now());
    let folder = state.join("logs");
    let logs = files(&folder).into_iter().filter_map(|(name, _)| {
        let text = fs::read(folder.join(&name)).ok()?;
        // Cleaned once more, for a file an earlier version wrote.
        Some((format!("logs/{name}"), clean(&String::from_utf8_lossy(&text))))
    });
    std::iter::once(("about.txt".to_string(), about)).chain(logs).collect()
}

/// The files of `contents` as one zip.
pub fn zip(files: &[(String, String)]) -> std::io::Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, text) in files {
        zip.start_file(name.as_str(), options)?;
        zip.write_all(text.as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "sk-ant-api03-Zm9vYmFyMTIzNDU2Nzg5";
    const SENTENCE: &str = "Kim will leave the firm in March";
    const ADDRESS: &str = "kim.larsen@example.invalid";

    fn everything(state: &Path) -> String {
        contents(state).into_iter().map(|(name, text)| format!("{name}\n{text}")).collect()
    }

    fn clear_of_secrets(text: &str) {
        for planted in [KEY, "Zm9vYmFy", SENTENCE, "leave the firm", ADDRESS, "kim.larsen"] {
            assert!(!text.contains(planted), "{planted} in {text}");
        }
    }

    #[test]
    fn keys_addresses_and_home_folders_are_taken_out() {
        for (text, left) in [
            ("Authorization: Bearer abc123.def-456", "Authorization: Bearer [removed]"),
            ("GET http://127.0.0.1:47200/?k=s3cr3t&x=1", "GET http://127.0.0.1:47200/?k=[removed]&x=1"),
            (&format!("key {KEY} refused"), "key [key] refused"),
            (&format!("mail from {ADDRESS}."), "mail from [address]."),
            ("cannot read /Users/kim/.cargo/registry/a.rs:4", "cannot read ~/.cargo/registry/a.rs:4"),
            ("token Q2hlY2tlZC1ieS1oYW5kLTEyMzQ1Njc4OTA", "token [key]"),
        ] {
            assert_eq!(clean(text), left);
        }
    }

    #[test]
    fn a_log_line_says_where_and_never_what() {
        let state = tempfile::tempdir().unwrap();
        let logged = tracing_subscriber::registry().with(Logs::new(state.path()));
        tracing::subscriber::with_default(logged, || {
            tracing::warn!(who = ADDRESS, key = %KEY, attempts = 3, "Could not save: {SENTENCE} (os error 28)");
        });
        let text = everything(state.path());
        clear_of_secrets(&text);
        for kept in ["WARN", "diagnostics.rs:", "os error 28", "attempts=3"] {
            assert!(text.contains(kept), "{kept} in {text}");
        }
        clear_of_secrets(&String::from_utf8_lossy(&zip(&contents(state.path())).unwrap()));
    }

    #[test]
    fn a_panic_is_recorded_without_its_message() {
        let state = tempfile::tempdir().unwrap();
        record_panics(state.path());
        let caught = std::panic::catch_unwind(|| panic!("{SENTENCE} {ADDRESS} {KEY}"));
        drop(std::panic::take_hook());
        assert!(caught.is_err());
        let text = everything(state.path());
        clear_of_secrets(&text);
        assert!(text.contains(&format!("PANIC mercury {} at ", env!("CARGO_PKG_VERSION"))), "{text}");
        assert!(text.contains("diagnostics.rs:"), "{text}");
    }

    #[test]
    fn seven_days_are_kept_and_a_full_day_starts_again() {
        let state = tempfile::tempdir().unwrap();
        let logs = Logs::new(state.path());
        let day = |n| NaiveDate::from_ymd_opt(2026, 3, n).unwrap();
        for n in 1..=9 {
            logs.write(day(n), "a line");
        }
        fs::write(logs.folder.join("notes.txt"), "not a log").unwrap();
        let kept: Vec<_> = files(&logs.folder).into_iter().map(|(_, day)| day).collect();
        assert_eq!(kept, (3..=9).map(day).collect::<Vec<_>>());

        let long = "x".repeat(MOST as usize);
        logs.write(day(9), &long);
        logs.write(day(9), "after");
        let names: Vec<_> = files(&logs.folder).into_iter().map(|(name, _)| name).collect();
        assert!(
            names.ends_with(&["mercury-2026-03-09.earlier.log".into(), "mercury-2026-03-09.log".into()]),
            "{names:?}"
        );
        assert_eq!(fs::read_to_string(logs.folder.join("mercury-2026-03-09.log")).unwrap(), "after\n");
        assert!(logs.folder.join("notes.txt").exists());
    }
}
