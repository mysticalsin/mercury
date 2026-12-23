//! Reads only the roots the operator named, through open directory handles. The interface never
//! sends an operating system path, links are never followed and nothing leaves the chosen folder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::{Regex, RegexBuilder};
use serde_json::{Map, Value, json};

use crate::extract::{Details, extension};
use crate::{Ctx, Error, Result, require};

pub const UNAVAILABLE: &str = "Folder unavailable or replaced";
pub const MAX_ITEMS: usize = 1024;
const MAX_FILES: usize = 256;
const MAX_BYTES: u64 = 100_000_000;

const EXTENSIONS: &[&str] = &[
    "pdf", "docx", "xlsx", "pptx", "csv", "tsv", "md", "txt", "json", "yaml", "yml", "html", "htm", "pages", "png",
    "jpg", "jpeg", "gif", "webp",
];
const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp"];

/// Names that are never listed, read or written.
pub fn hidden(name: &str) -> bool {
    static PERSONAL: LazyLock<Regex> = LazyLock::new(|| {
        RegexBuilder::new(r"secret|credential|password|api[-_ ]?key|auth[-_ ]?token|private[-_ ]?key|keychain")
            .case_insensitive(true)
            .build()
            .expect("personal")
    });
    name.starts_with(['.', '~'])
        || matches!(name.to_lowercase().as_str(), "node_modules" | "__pycache__")
        || PERSONAL.is_match(name)
        || name.chars().count() > 180
        || name.chars().any(|c| matches!(c, '\0'..='\x1f' | '\x7f' | '\\' | '/'))
}

/// The most specific rule wins. Folder keys end in a slash, the root is `/`.
pub fn selected(rules: &Value, path: &str) -> bool {
    let rule = |key: &str| rules.get(key).and_then(Value::as_bool);
    if let Some(chosen) = rule(path) {
        return chosen;
    }
    let mut parent = path.trim_end_matches('/');
    while let Some((above, _)) = parent.rsplit_once('/') {
        parent = above;
        if let Some(chosen) = rule(&format!("{parent}/")) {
            return chosen;
        }
    }
    rule("/").unwrap_or(false)
}

/// The configured root for a label, only for the identity this process was started for.
pub fn location(ctx: &Ctx, name: &str) -> Result<PathBuf> {
    require(ctx.actor == ctx.config.user, 403, "This folder is unavailable for your local identity.")?;
    let root = ctx.config.folders.get(name);
    root.cloned().ok_or_else(|| Error::new(403, "This folder isn’t enabled on this computer."))
}

/// What a scan found. `changes` holds the bytes of chosen files that differ from the last pass.
#[derive(Debug, Default)]
pub struct Listing {
    pub binding: String,
    pub files: BTreeMap<String, Found>,
    pub directories: Vec<String>,
    pub skipped: Map<String, Value>,
    pub omitted: usize,
    pub changes: BTreeMap<String, (Details, Vec<u8>)>,
    total: u64,
    /// Files in the order a person reads them.
    order: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Found {
    pub size: u64,
    pub signature: String,
    pub identity: String,
}

impl Listing {
    /// Names and sizes only.
    pub fn choices(&self) -> Value {
        let files: Vec<_> =
            self.order.iter().map(|path| json!({"path": path, "size": self.files[path].size})).collect();
        json!({
            "binding": self.binding, "directories": self.directories, "omitted": self.omitted, "files": files,
            "skipped": self.skipped,
        })
    }

    /// Paths in the order a person reads them.
    pub fn paths(&self) -> &[String] {
        &self.order
    }
}

/// Why a file cannot be used, or an empty string. `regular` is false for links and special files.
fn reason(name: &str, regular: bool, size: u64) -> &'static str {
    let ending = extension(name);
    if !regular {
        return "Links and special files are skipped.";
    }
    match ending.as_str() {
        "doc" | "ppt" | "xls" => return "Save an up-to-date Office file.",
        "zip" => return "Extract archives before choosing files.",
        ending if !EXTENSIONS.contains(&ending) => return "Unsupported format.",
        _ => {}
    }
    if size == 0 {
        return "This file is empty.";
    }
    let limit = if IMAGES.contains(&ending.as_str()) { 3_750_000 } else { 50_000_000 };
    if size > limit { "Over the size limit." } else { "" }
}

fn unavailable() -> Error {
    Error::new(409, UNAVAILABLE)
}

/// Why publishing a new file did not produce a receipt.
#[derive(Debug)]
pub enum Publish {
    /// No new file exists.
    Failed(Error),
    /// The file may exist, but it could not be confirmed.
    Unconfirmed,
}

#[cfg(unix)]
mod os {
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::{AsFd, OwnedFd};

    use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, Stat, fstat, fsync, linkat, open, openat, statat, unlinkat};
    use rustix::io::Errno;

    use super::*;
    use crate::extract::{Purpose, inspect};
    use crate::valid;

    fn folder_flags() -> OFlags {
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC
    }

    struct Info {
        identity: String,
        device: u64,
        signature: String,
        size: u64,
        directory: bool,
        /// A regular file that has no other name.
        plain: bool,
    }

    #[allow(clippy::unnecessary_cast)] // The field types differ between systems.
    fn info(stat: &Stat) -> Info {
        let (device, inode, size) = (stat.st_dev as u64, stat.st_ino as u64, stat.st_size as u64);
        let identity = format!("{device}:{inode}");
        let modified = stat.st_mtime as i128 * 1_000_000_000 + stat.st_mtime_nsec as i128;
        let changed = stat.st_ctime as i128 * 1_000_000_000 + stat.st_ctime_nsec as i128;
        let kind = FileType::from_raw_mode(stat.st_mode as _);
        Info {
            signature: format!("{identity}:{size}:{modified}:{changed}"),
            identity,
            device,
            size,
            directory: kind == FileType::Directory,
            plain: kind == FileType::RegularFile && stat.st_nlink as u64 == 1,
        }
    }

    fn look(fd: impl AsFd) -> Result<Info> {
        Ok(info(&fstat(fd).map_err(|_| unavailable())?))
    }

    fn look_at(folder: &OwnedFd, name: &str) -> Result<Info> {
        let stat = statat(folder, name, AtFlags::SYMLINK_NOFOLLOW).map_err(|_| unavailable())?;
        Ok(info(&stat))
    }

    fn root(path: &Path) -> Result<OwnedFd> {
        open(path, folder_flags(), Mode::empty()).map_err(|_| unavailable())
    }

    /// Identifies the directory itself, so a replaced folder is noticed.
    pub fn binding(path: &Path) -> Result<String> {
        Ok(look(root(path)?)?.identity)
    }

    /// The bytes of a file that still is what `expected` describes, before and after reading.
    fn read_entry(folder: &OwnedFd, name: &str, expected: &str) -> Option<Vec<u8>> {
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let mut file = File::from(openat(folder, name, flags, Mode::empty()).ok()?);
        let start = look(&file).ok()?;
        if start.signature != expected || !reason(name, start.plain, start.size).is_empty() {
            return None;
        }
        let mut data = Vec::new();
        (&mut file).take(start.size + 1).read_to_end(&mut data).ok()?;
        let same = data.len() as u64 == start.size && look(&file).ok()?.signature == expected;
        same.then_some(data)
    }

    struct Walk<'a> {
        rules: &'a Value,
        previous: &'a Value,
        /// Whether changed files are read. A preview lists names and sizes only.
        read: bool,
        device: u64,
        remaining: usize,
        chosen: usize,
        listing: Listing,
    }

    impl Walk<'_> {
        fn walk(&mut self, folder: &OwnedFd, prefix: &str, depth: usize) -> Result<()> {
            valid(depth <= 16, "Folder nesting exceeds 16 levels. Choose a smaller folder.")?;
            let baseline = look(folder)?.signature;
            let mut names = Vec::new();
            for entry in Dir::read_from(folder).map_err(|_| unavailable())? {
                let entry = entry.map_err(|_| unavailable())?;
                let raw = entry.file_name().to_bytes();
                if raw == b"." || raw == b".." {
                    continue;
                }
                valid(self.remaining > 0, "Choose a folder with at most 1,024 entries.")?;
                self.remaining -= 1;
                match std::str::from_utf8(raw) {
                    Ok(name) if !hidden(name) => names.push(name.to_string()),
                    _ => self.listing.omitted += 1,
                }
            }
            names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
            for name in names {
                self.entry(folder, &name, format!("{prefix}{name}"), depth)?;
            }
            // A changed directory could turn a temporary gap into an apparent deletion. Discard an
            // incomplete pass and retry later.
            require(look(folder)?.signature == baseline, 409, "The directory changed during sync. Try again.")
        }

        fn skip(&mut self, relative: String, why: &str) {
            self.listing.skipped.insert(relative, why.into());
        }

        fn entry(&mut self, folder: &OwnedFd, name: &str, relative: String, depth: usize) -> Result<()> {
            valid(relative.chars().count() < 1000, "A name is too long. Choose a smaller folder.")?;
            let meta = look_at(folder, name)?;
            if meta.directory {
                if meta.device != self.device {
                    self.skip(relative, "Separate volumes are skipped.");
                    return Ok(());
                }
                if name.to_lowercase().ends_with(".pages") {
                    self.skip(relative, "Export this package as a single file.");
                    return Ok(());
                }
                self.listing.directories.push(format!("{relative}/"));
                let child = openat(folder, name, folder_flags(), Mode::empty()).map_err(|_| unavailable())?;
                require(look(&child)?.identity == meta.identity, 409, UNAVAILABLE)?;
                return self.walk(&child, &format!("{relative}/"), depth + 1);
            }
            let why = reason(name, meta.plain, meta.size);
            if !why.is_empty() {
                self.skip(relative, why);
                return Ok(());
            }
            let found = Found { size: meta.size, signature: meta.signature.clone(), identity: meta.identity };
            self.listing.order.push(relative.clone());
            self.listing.files.insert(relative.clone(), found);
            if !selected(self.rules, &relative) {
                return Ok(());
            }
            self.chosen += 1;
            self.listing.total += meta.size;
            valid(
                self.chosen <= MAX_FILES && self.listing.total <= MAX_BYTES,
                "Select at most 256 files, up to 100 MB in total.",
            )?;
            if !self.read || self.previous[&relative]["signature"] == meta.signature.as_str() {
                return Ok(());
            }
            let read = read_entry(folder, name, &meta.signature);
            match read.and_then(|raw| Some((inspect(name, &raw, Purpose::Brain).ok()?, raw))) {
                // Keep an older readable copy until the new file can be indexed.
                Some((details, _))
                    if details.kind == "Documents" && details.text.is_empty() && !self.previous[&relative].is_null() =>
                {
                    self.skip(relative, "Cannot read the replacement document.");
                }
                Some(change) => {
                    self.listing.changes.insert(relative, change);
                }
                None => self.skip(relative, "Unreadable or changed during sync."),
            }
            Ok(())
        }
    }

    /// `plan` holds the `binding`, `rules` and `manifest` of a connected folder. Without it this is
    /// a preview that reads no file.
    pub fn scan(path: &Path, plan: Option<&crate::Entry>) -> Result<Listing> {
        let folder = root(path)?;
        let info = look(&folder)?;
        require(plan.is_none_or(|plan| plan.text("binding") == info.identity), 409, UNAVAILABLE)?;
        let null = Value::Null;
        let mut walk = Walk {
            rules: plan.map_or(&null, |plan| plan.get("rules")),
            previous: plan.map_or(&null, |plan| plan.get("manifest")),
            read: plan.is_some(),
            device: info.device,
            remaining: MAX_ITEMS,
            chosen: 0,
            listing: Listing { binding: info.identity.clone(), ..Listing::default() },
        };
        walk.walk(&folder, "", 0)?;
        require(binding(path)? == info.identity, 409, UNAVAILABLE)?;
        Ok(walk.listing)
    }

    const STALE_PART_SECS: i64 = 300;

    fn is_mercury_part(name: &str) -> bool {
        name.starts_with(".mercury-") && name.ends_with(".part") && name.len() > ".mercury-.part".len()
    }

    #[allow(clippy::unnecessary_cast)] // stat field widths differ between macOS and Linux.
    fn sweep_in(folder: &OwnedFd, min_age_secs: i64) -> usize {
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let Ok(reader) = Dir::read_from(folder) else { return 0 };
        let mut names = Vec::new();
        for entry in reader.flatten() {
            if let Ok(name) = std::str::from_utf8(entry.file_name().to_bytes())
                && is_mercury_part(name)
            {
                names.push(name.to_string());
            }
        }
        let mut removed = 0;
        for name in names {
            let Ok(stat) = statat(folder, &name, AtFlags::SYMLINK_NOFOLLOW) else { continue };
            let kind = FileType::from_raw_mode(stat.st_mode as _);
            if kind != FileType::RegularFile || stat.st_nlink as u64 != 1 {
                continue;
            }
            let mtime = stat.st_mtime as i64;
            if (min_age_secs <= 0 || now_secs.saturating_sub(mtime) >= min_age_secs)
                && unlinkat(folder, &name, AtFlags::empty()).is_ok()
            {
                removed += 1;
            }
        }
        removed
    }

    /// Removes orphaned `.mercury-*.part` staging files left by an earlier crash in `path`.
    /// Never removes symlinks, hard-linked files, or user files without the `.mercury-*.part` pattern.
    pub fn sweep_parts(path: &Path, root_id: &str, min_age: std::time::Duration) -> Result<usize> {
        let folder = root(path)?;
        require(look(&folder)?.identity == root_id, 409, UNAVAILABLE)?;
        Ok(sweep_in(&folder, min_age.as_secs().min(i64::MAX as u64) as i64))
    }

    /// A complete new file or no new file, in the folder identified by `root_id`. An existing item
    /// is never replaced, because the final step is a hard link that fails when the name is taken.
    /// Returns the signature of the created file.
    pub fn publish(
        path: &Path,
        root_id: &str,
        name: &str,
        data: &[u8],
        attempt: &str,
    ) -> std::result::Result<String, Publish> {
        let failed = |status, message: &str| Publish::Failed(Error::new(status, message));
        let broken = || failed(409, "Could not create the file. Check the folder and available space.");
        let gone = || failed(409, UNAVAILABLE);
        if name.contains('/') || hidden(name) {
            return Err(failed(422, "Use a new file name without a path."));
        }
        let folder = root(path).map_err(Publish::Failed)?;
        if look(&folder).map_err(Publish::Failed)?.identity != root_id {
            return Err(gone());
        }
        let _ = sweep_in(&folder, STALE_PART_SECS);
        let staged = format!(".mercury-{attempt}.part");
        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let file = openat(&folder, &staged, flags, Mode::RUSR | Mode::WUSR).map_err(|_| broken())?;
        let link = || {
            let mut file = File::from(file);
            file.write_all(data).and_then(|()| file.sync_all()).map_err(|_| broken())?;
            let original = look(&file).map_err(Publish::Failed)?;
            if !original.plain || binding(path).map_err(Publish::Failed)? != root_id {
                return Err(gone());
            }
            match linkat(&folder, &staged, &folder, name, AtFlags::empty()) {
                Ok(()) => Ok(original),
                Err(Errno::EXIST) => {
                    Err(failed(409, "A file with this name already exists. It was not overwritten."))
                }
                Err(_) => Err(broken()),
            }
        };
        let linked = link();
        let removed = unlinkat(&folder, &staged, AtFlags::empty());
        let original = linked?;
        removed.and_then(|()| fsync(&folder)).map_err(|_| Publish::Unconfirmed)?;
        let info = look_at(&folder, name).map_err(|_| Publish::Unconfirmed)?;
        let same = info.identity == original.identity
            && info.size == data.len() as u64
            && binding(path).is_ok_and(|id| id == root_id);
        if same { Ok(info.signature) } else { Err(Publish::Unconfirmed) }
    }
}

#[cfg(not(unix))]
mod os {
    use super::*;

    const UNSUPPORTED: &str = "Connected folders aren’t available on this computer.";

    pub fn binding(_: &Path) -> Result<String> {
        Err(Error::new(409, UNSUPPORTED))
    }

    pub fn scan(_: &Path, _: Option<&crate::Entry>) -> Result<Listing> {
        Err(Error::new(409, UNSUPPORTED))
    }

    pub fn sweep_parts(_: &Path, _: &str, _: std::time::Duration) -> Result<usize> {
        Err(Error::new(409, UNSUPPORTED))
    }

    pub fn publish(_: &Path, _: &str, _: &str, _: &[u8], _: &str) -> std::result::Result<String, Publish> {
        Err(Publish::Failed(Error::new(409, UNSUPPORTED)))
    }
}

pub use os::{binding, publish, scan, sweep_parts};
