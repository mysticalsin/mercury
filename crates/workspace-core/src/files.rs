//! Reading folders that a cloud service may own. OneDrive and iCloud leave placeholders
//! that block or fail when they are read. Those are reported and skipped, and a file that
//! could not be read is never taken for a deleted one.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const READ_WAIT: Duration = Duration::from_secs(2);
const LIST_WAIT: Duration = Duration::from_secs(10);
/// Reads that are still blocked in the system. Past this, new reads are refused at once.
const MAX_STUCK: usize = 8;
static STUCK: AtomicUsize = AtomicUsize::new(0);

/// A file or folder that was skipped, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    Gone,
    Skipped(String),
}

/// What identifies one state of a file without reading it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stamp {
    pub modified: i64,
    pub size: u64,
    pub inode: u64,
}

impl Stamp {
    /// Minimum age before a file's mtime can be trusted as an unchanged-file cache key without
    /// re-reading: a same-size in-place write within this window can land in the same coarse
    /// filesystem mtime tick.
    pub const SETTLE: Duration = Duration::from_secs(2);

    pub fn of(meta: &fs::Metadata) -> Self {
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos() as i64);
        #[cfg(unix)]
        let inode = std::os::unix::fs::MetadataExt::ino(meta);
        #[cfg(not(unix))]
        let inode = 0;
        Self { modified, size: meta.len(), inode }
    }

    pub fn at(path: &Path) -> Option<Self> {
        fs::metadata(path).ok().map(|m| Self::of(&m))
    }

    /// Whether this stamp is old enough that a later write cannot share its coarse mtime tick.
    pub fn settled(&self, window: Duration) -> bool {
        if window.is_zero() {
            return true;
        }
        let Ok(written) = u128::try_from(self.modified) else { return false };
        if written == 0 {
            return false;
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        now.saturating_sub(written) >= window.as_nanos()
    }

    pub fn is_settled(&self) -> bool {
        self.settled(Self::SETTLE)
    }
}

type Load = fn(&Path) -> io::Result<Vec<u8>>;
type Job = Box<dyn FnOnce() + Send>;

/// Reads files on a helper thread so that a blocked read can be given up.
pub struct Reader {
    wait: Duration,
    load: Load,
    worker: Option<mpsc::Sender<Job>>,
}

impl Default for Reader {
    fn default() -> Self {
        Self::with(READ_WAIT, |path| fs::read(path))
    }
}

impl Reader {
    pub fn with(wait: Duration, load: Load) -> Self {
        Self { wait, load, worker: None }
    }

    /// Runs `job` on the helper thread. `None` means it did not finish in time.
    fn run<T: Send + 'static>(&mut self, wait: Duration, job: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        if STUCK.load(Ordering::Relaxed) >= MAX_STUCK {
            return None;
        }
        let (reply, answer) = mpsc::channel();
        let job: Job = Box::new(move || drop(reply.send(job())));
        let worker = self.worker.get_or_insert_with(|| {
            let (sender, jobs) = mpsc::channel::<Job>();
            std::thread::spawn(move || {
                for job in jobs {
                    job();
                }
            });
            sender
        });
        worker.send(job).ok()?;
        match answer.recv_timeout(wait) {
            Ok(value) => Some(value),
            Err(_) => {
                self.worker = None;
                STUCK.fetch_add(1, Ordering::Relaxed);
                std::thread::spawn(move || {
                    let _ = answer.recv();
                    STUCK.fetch_sub(1, Ordering::Relaxed);
                });
                None
            }
        }
    }

    pub fn read(&mut self, path: &Path) -> Result<Vec<u8>, ReadError> {
        let (load, target) = (self.load, path.to_path_buf());
        match self.run(self.wait, move || load(&target)) {
            Some(Ok(content)) => Ok(content),
            Some(Err(e)) if e.kind() == io::ErrorKind::NotFound && !away(path) => Err(ReadError::Gone),
            Some(Err(e)) if e.kind() != io::ErrorKind::NotFound => Err(ReadError::Skipped(reason(&e))),
            _ => Err(ReadError::Skipped(NOT_HERE.into())),
        }
    }

    pub fn text(&mut self, path: &Path) -> Result<String, ReadError> {
        String::from_utf8(self.read(path)?).map_err(|_| ReadError::Skipped("This file is not UTF-8 text.".into()))
    }
}

/// True when iCloud keeps a file in the cloud and only its marker, `.Name.md.icloud`, here.
pub fn away(path: &Path) -> bool {
    path.file_name().is_some_and(|name| path.with_file_name(format!(".{}.icloud", name.to_string_lossy())).exists())
}

/// A settings file, or `None` when there is none. One that cannot be read is an error, so
/// that a change is never saved over settings nobody has seen.
pub fn settings<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    match Reader::default().read(path) {
        Ok(content) => serde_json::from_slice(&content).map(Some).map_err(|_| format!("The file {name} in this vault is damaged. Repair or delete it, then try again.")),
        Err(ReadError::Gone) => Ok(None),
        Err(ReadError::Skipped(reason)) => Err(format!("The file {name} in this vault cannot be read right now. {reason}")),
    }
}

const NOT_HERE: &str = "This file is still in the cloud, not on this computer. In Finder, choose Download Now or Always Keep on This Device.";

fn reason(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::Deadlock | io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => NOT_HERE.into(),
        io::ErrorKind::PermissionDenied => "Mercury is not allowed to read this file.".into(),
        _ => format!("This file could not be read: {error}"),
    }
}

/// The files under some folders of `root`, and what could not be looked at.
#[derive(Debug, Default)]
pub struct Listing {
    pub files: Vec<(String, Stamp)>,
    pub problems: Vec<Problem>,
}

impl Listing {
    /// True when `rel` is missing because it was deleted, not because it could not be seen.
    pub fn deleted(&self, rel: &str) -> bool {
        !self.problems.iter().any(|p| {
            p.path.is_empty() || p.path == rel || rel.strip_prefix(&p.path).is_some_and(|rest| rest.starts_with('/'))
        })
    }
}

enum Found {
    Folder(String),
    File(String, Stamp),
    Problem(String, String),
}

/// Lists files whose name ends in one of `endings` (with the dot), sorted by path.
/// Hidden files and folders are left out.
pub fn list(root: &Path, folders: &[&str], endings: &'static [&'static str], reader: &mut Reader) -> Listing {
    let mut out = Listing::default();
    if !root.is_dir() {
        out.problems.push(Problem { path: String::new(), reason: "This folder is not available right now.".into() });
        return out;
    }
    let mut open: Vec<String> = folders.iter().map(|f| f.to_string()).collect();
    while let Some(folder) = open.pop() {
        let path = if folder.is_empty() { root.to_path_buf() } else { root.join(&folder) };
        let top = root.to_path_buf();
        let found = reader.run(LIST_WAIT, move || look(&top, &path, endings));
        let found = match found {
            Some(Ok(found)) => found,
            Some(Err(e)) if e.kind() == io::ErrorKind::NotFound => continue,
            Some(Err(e)) => {
                out.problems.push(Problem { path: folder, reason: reason(&e) });
                continue;
            }
            None => {
                out.problems.push(Problem { path: folder, reason: "This folder did not answer in time.".into() });
                continue;
            }
        };
        let inside = |name: String| if folder.is_empty() { name } else { format!("{folder}/{name}") };
        for item in found {
            match item {
                Found::Folder(name) => open.push(inside(name)),
                Found::File(name, stamp) => out.files.push((inside(name), stamp)),
                Found::Problem(name, reason) => out.problems.push(Problem { path: inside(name), reason }),
            }
        }
    }
    out.files.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// True when a link leads to a file that would be listed under `root` anyway, not to one outside
/// it or to a hidden one such as a deleted note.
fn stays_inside(root: &Path, link: &Path) -> bool {
    let (Ok(root), Ok(target)) = (fs::canonicalize(root), fs::canonicalize(link)) else { return false };
    target.strip_prefix(root).is_ok_and(|rest| rest.components().all(|part| !part.as_os_str().to_string_lossy().starts_with('.')))
}

fn look(root: &Path, folder: &Path, endings: &[&str]) -> io::Result<Vec<Found>> {
    let wanted = |name: &str| endings.iter().any(|e| name.to_ascii_lowercase().ends_with(e));
    let mut out = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(hidden) = name.strip_prefix('.') {
            // What `away` looks for.
            if let Some(real) = hidden.strip_suffix(".icloud").filter(|real| wanted(real)) {
                out.push(Found::Problem(real.into(), NOT_HERE.into()));
            }
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_symlink() && fs::metadata(entry.path()).is_ok_and(|m| m.is_dir()) {
            out.push(Found::Problem(name, "Mercury does not follow links to other folders.".into()));
        } else if kind.is_dir() {
            out.push(Found::Folder(name));
        } else if wanted(&name) && kind.is_symlink() && entry.path().exists() && !stays_inside(root, &entry.path()) {
            out.push(Found::Problem(name, "Mercury does not follow links that lead outside this folder.".into()));
        } else if wanted(&name) {
            match fs::metadata(entry.path()) {
                Ok(meta) => out.push(Found::File(name, Stamp::of(&meta))),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => out.push(Found::Problem(name, reason(&e))),
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn a_blocked_read_is_given_up_and_the_next_one_works() {
        let dir = temp();
        // Opening a pipe that nobody writes to blocks for good, like a stalled placeholder.
        let pipe = dir.path().join("stuck.md");
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        fs::write(dir.path().join("fine.md"), "text").unwrap();
        let mut reader = Reader::with(Duration::from_millis(50), |p| fs::read(p));
        let started = std::time::Instant::now();
        assert_eq!(reader.read(&pipe), Err(ReadError::Skipped(NOT_HERE.into())));
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(reader.text(&dir.path().join("fine.md")).unwrap(), "text");
        // Let the abandoned thread finish.
        fs::write(&pipe, "x").unwrap();
    }

    #[test]
    fn cloud_errors_are_named_and_a_missing_file_is_not_an_error() {
        let locked: Load = |_| Err(io::Error::from(io::ErrorKind::Deadlock));
        assert_eq!(Reader::with(READ_WAIT, locked).read(Path::new("x")), Err(ReadError::Skipped(NOT_HERE.into())));
        let denied: Load = |_| Err(io::Error::from(io::ErrorKind::PermissionDenied));
        assert!(matches!(Reader::with(READ_WAIT, denied).read(Path::new("x")), Err(ReadError::Skipped(r)) if r.contains("not allowed")));
        assert_eq!(Reader::default().read(Path::new("/no/such/file")), Err(ReadError::Gone));
    }

    #[test]
    fn listing_skips_hidden_files_and_reports_placeholders() {
        let dir = temp();
        fs::create_dir_all(dir.path().join("Notes/Work")).unwrap();
        for name in ["Notes/b.md", "Notes/Work/a.md", "Notes/.hidden.md", "Notes/._b.md", "Notes/picture.png"] {
            fs::write(dir.path().join(name), "x").unwrap();
        }
        fs::write(dir.path().join("Notes/.Plan.md.icloud"), "stub").unwrap();
        let listing = list(dir.path(), &["Notes", "Memory"], &[".md"], &mut Reader::default());
        let names: Vec<_> = listing.files.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, ["Notes/Work/a.md", "Notes/b.md"]);
        assert_eq!(listing.problems.len(), 1);
        assert!(!listing.deleted("Notes/Plan.md"));
        assert!(listing.deleted("Notes/other.md"));
    }

    #[cfg(unix)]
    #[test]
    fn links_to_files_outside_the_folder_are_not_listed() {
        let (dir, outside) = (temp(), temp());
        fs::write(outside.path().join("diary.md"), "private").unwrap();
        fs::create_dir_all(dir.path().join("Notes")).unwrap();
        fs::create_dir_all(dir.path().join(".rain")).unwrap();
        fs::write(dir.path().join(".rain/old.md"), "gone").unwrap();
        fs::write(dir.path().join("Notes/real.md"), "text").unwrap();
        let link = |to: &Path, name: &str| std::os::unix::fs::symlink(to, dir.path().join("Notes").join(name)).unwrap();
        link(&outside.path().join("diary.md"), "out.md");
        link(&dir.path().join(".rain/old.md"), "hidden.md");
        link(&dir.path().join("Notes/real.md"), "again.md");
        let listing = list(dir.path(), &["Notes"], &[".md"], &mut Reader::default());
        let names: Vec<_> = listing.files.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, ["Notes/again.md", "Notes/real.md"]);
        assert_eq!(listing.problems.len(), 2);
    }

    #[test]
    fn nothing_counts_as_deleted_when_the_folder_is_away() {
        let listing = list(Path::new("/no/such/vault"), &["Notes"], &[".md"], &mut Reader::default());
        assert!(!listing.deleted("Notes/a.md"));
    }
}
