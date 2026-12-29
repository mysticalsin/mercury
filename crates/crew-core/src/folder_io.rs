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
/// Entries a connected folder may hold. Only their names and sizes are kept while looking.
pub const MAX_ITEMS: usize = 100_000;
/// Files copied from one folder. Every copy is shown in the interface, which bounds this.
const MAX_FILES: usize = 2_000;
const MAX_BYTES: u64 = 500_000_000;
/// Read in one pass, so that a large folder is copied in steps and never held in memory at once.
const STEP_FILES: usize = 100;
const STEP_BYTES: u64 = 50_000_000;
/// Skip reasons kept and shown. A large folder can skip many thousands of files.
pub const SHOWN: usize = 200;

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
    require(ctx.config.at_desk(&ctx.actor), 403, "This folder is unavailable for your local identity.")?;
    let root = ctx.config.folders.get(name);
    let root = root.ok_or_else(|| Error::new(403, "This folder isn’t enabled on this computer."))?;
    let policy = guard::policy::Policy::current(ctx.config.root().as_deref());
    policy.folder(root).map_err(|why| Error::new(403, why.message))?;
    Ok(root.clone())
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
    /// Bytes read in this pass.
    read: u64,
    /// Chosen files that have changed and were left for the next pass.
    pub deferred: std::collections::BTreeSet<String>,
    /// Chosen files that could not be indexed, as `[signature, why]`. Not read again until changed.
    pub unreadable: Map<String, Value>,
    /// Files in the order a person reads them.
    order: Vec<String>,
}

/// The first reasons, and how many more there are.
pub fn first_reasons(skipped: &Map<String, Value>) -> (Map<String, Value>, usize) {
    let shown = skipped.iter().take(SHOWN).map(|(path, why)| (path.clone(), why.clone())).collect();
    (shown, skipped.len().saturating_sub(SHOWN))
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
        let (skipped, more) = first_reasons(&self.skipped);
        json!({
            "binding": self.binding, "directories": self.directories, "omitted": self.omitted, "files": files,
            "skipped": skipped, "skippedMore": more,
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
    if let Some(why) = crate::extract::save_as(&ending) {
        return why;
    }
    match ending.as_str() {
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
    use workspace_core::reading::Why;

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

    const UNREADABLE: &str = "Unreadable or changed during sync.";

    #[cfg(target_os = "linux")]
    fn is_overlayfs(fd: impl AsFd) -> bool {
        // Linux overlayfs assigns directories a virtual overlay st_dev while regular files keep
        // the underlying upper/lower filesystem's st_dev.
        const OVERLAYFS_SUPER_MAGIC: i64 = 0x794c_7630;
        rustix::fs::fstatfs(fd).is_ok_and(|st| st.f_type == OVERLAYFS_SUPER_MAGIC)
    }

    #[cfg(not(target_os = "linux"))]
    fn is_overlayfs(_fd: impl AsFd) -> bool {
        false
    }

    struct Walk<'a> {
        rules: &'a Value,
        previous: &'a Value,
        unreadable: &'a Value,
        /// Whether changed files are read. A preview lists names and sizes only.
        read: bool,
        device: u64,
        overlayfs: bool,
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
                valid(self.remaining > 0, "Choose a folder with at most 100,000 entries.")?;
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

        fn fail(&mut self, relative: String, signature: &str, why: &str) {
            self.listing.unreadable.insert(relative.clone(), json!([signature, why]));
            self.skip(relative, why);
        }

        fn entry(&mut self, folder: &OwnedFd, name: &str, relative: String, depth: usize) -> Result<()> {
            valid(relative.chars().count() < 1000, "A name is too long. Choose a smaller folder.")?;
            let meta = look_at(folder, name)?;
            if meta.device != self.device && (meta.directory || !self.overlayfs) {
                self.skip(relative, "Separate volumes are skipped.");
                return Ok(());
            }
            if meta.directory {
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
                "Select at most 2,000 files, up to 500 MB in total.",
            )?;
            if !self.read || self.previous[&relative]["signature"] == meta.signature.as_str() {
                return Ok(());
            }
            // Reading it again would give the same answer, and would use up the step meant for others.
            let failed = &self.unreadable[&relative];
            if failed[0] == meta.signature.as_str() {
                self.listing.unreadable.insert(relative.clone(), failed.clone());
                self.skip(relative, failed[1].as_str().unwrap_or(""));
                return Ok(());
            }
            if self.listing.changes.len() >= STEP_FILES || self.listing.read >= STEP_BYTES {
                self.listing.deferred.insert(relative);
                return Ok(());
            }
            // A read that fails costs nothing and may work next time, so it is not remembered.
            let Some(raw) = read_entry(folder, name, &meta.signature) else {
                self.skip(relative, UNREADABLE);
                return Ok(());
            };
            self.listing.read += raw.len() as u64;
            match inspect(name, &raw, Purpose::Brain) {
                // Nothing is known about the file: it is tried again the next time.
                Ok(details) if details.unreadable == Some(Why::Unavailable) => self.skip(relative, &details.notice),
                // Keep an older readable copy until the new file can be indexed.
                Ok(details)
                    if details.kind == "Documents" && details.text.is_empty() && !self.previous[&relative].is_null() =>
                {
                    let why = details.unreadable.map_or("Cannot read the replacement document.", Why::sentence);
                    self.fail(relative, &meta.signature, why);
                }
                Ok(details) => {
                    self.listing.changes.insert(relative, (details, raw));
                }
                Err(_) => self.fail(relative, &meta.signature, UNREADABLE),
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
            unreadable: plan.map_or(&null, |plan| plan.get("unreadable")),
            read: plan.is_some(),
            device: info.device,
            overlayfs: is_overlayfs(&folder),
            remaining: MAX_ITEMS,
            chosen: 0,
            listing: Listing { binding: info.identity.clone(), ..Listing::default() },
        };
        walk.walk(&folder, "", 0)?;
        require(binding(path)? == info.identity, 409, UNAVAILABLE)?;
        Ok(walk.listing)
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

    pub fn publish(_: &Path, _: &str, _: &str, _: &[u8], _: &str) -> std::result::Result<String, Publish> {
        Err(Publish::Failed(Error::new(409, UNSUPPORTED)))
    }
}

pub use os::{binding, publish, scan};
