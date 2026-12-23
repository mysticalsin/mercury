//! What one call would really do: the words for the card, and a fingerprint that changes with
//! anything that changes what happens. Refusals here hold in every mode.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use ring::digest::{SHA256, digest};
use serde_json::{Value, json};

use super::process::{self, Spec};
use super::{agent_folder, database};
use crate::module::Exact;
use crate::{Ctx, Entry, Error, Result, require, valid};

const SECRET: &str = "Mercury never lets an agent reach password stores, sign-in files or its own data, in any mode.";
/// macOS gives no clean way to follow a program that leaves its process group, so the card says so.
const DETACHED: &str = "Stop and quitting end the command and what it starts. A program that deliberately \
    detaches itself can keep running.";
/// The most of a file that is read to tell whether it changed.
const LARGEST: u64 = 1_000_000;
const INTERPRETERS: [&str; 9] = ["sh", "bash", "zsh", "python", "python3", "node", "ruby", "perl", "swift"];
/// Below the home folder.
const PRIVATE: [&str; 22] = [
    ".ssh",
    ".aws",
    ".gnupg",
    ".azure",
    ".okta",
    ".netrc",
    ".git-credentials",
    ".config/gcloud",
    ".config/gh",
    ".docker/config.json",
    ".kube",
    ".npmrc",
    ".pypirc",
    ".vault-token",
    "Library/Keychains",
    "Library/Cookies",
    "Library/Safari",
    "Library/Application Support/Google/Chrome",
    "Library/Application Support/Firefox",
    "Library/Application Support/BraveSoftware",
    "Library/Application Support/Microsoft Edge",
    "Library/Group Containers",
];

fn hex(bytes: &[u8]) -> String {
    digest(&SHA256, bytes).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// The path without links. A part that does not exist yet stays as written.
fn settled(path: &Path) -> PathBuf {
    let real = path.ancestors().find_map(|known| Some(known.canonicalize().ok()?.join(path.strip_prefix(known).ok()?)));
    real.unwrap_or_else(|| path.into())
}

/// A Mac does not tell names apart by their case.
fn under(path: &Path, folder: &Path) -> bool {
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    lower(path).starts_with(lower(folder))
}

/// What no agent may reach, and the one folder inside it that is the agent's own.
struct Guard {
    closed: Vec<PathBuf>,
    own: PathBuf,
}

impl Guard {
    fn of(ctx: &Ctx, job: &Entry) -> Result<Self> {
        let database = database(ctx)?;
        let own = agent_folder(&database, job.text("agent"));
        std::fs::create_dir_all(&own).map_err(|_| Error::new(500, "The agent’s folder could not be made."))?;
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let mut closed: Vec<PathBuf> = PRIVATE.iter().map(|part| home.join(part)).collect();
        closed.extend(Path::new(&database).parent().map(Path::to_path_buf));
        closed.push(workspace_core::state::base_dir());
        closed.extend(ctx.config.vault.clone());
        closed.extend(ctx.config.open_vault().map(|vault| vault.root().to_path_buf()));
        let closed = closed.iter().filter(|path| path.is_absolute()).map(|path| settled(path)).collect();
        Ok(Self { closed, own: settled(&own) })
    }

    fn refuses(&self, real: &Path) -> bool {
        !under(real, &self.own) && self.closed.iter().any(|folder| under(real, folder))
    }

    /// Whether an argument names something closed, plainly or inside a line for a shell. A Mac also
    /// enforces this while the command runs, see [`super::process`].
    fn named(&self, argument: &str, folder: &Path) -> bool {
        const WORDS: [&str; 6] = [".ssh/", "/.ssh", ".aws/", "library/keychains", ".netrc", "id_rsa"];
        let lower = argument.to_lowercase();
        if WORDS.iter().any(|word| lower.contains(word)) {
            return true;
        }
        let value = argument.rsplit_once('=').map_or(argument, |(_, value)| value);
        if !value.contains('/') && !value.starts_with('.') && !value.starts_with('~') {
            return false;
        }
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let path = match value.strip_prefix("~/").or_else(|| value.strip_prefix("$HOME/")) {
            Some(rest) => home.join(rest),
            None => folder.join(value),
        };
        self.refuses(&settled(&path))
    }
}

/// Nothing on a card may hide or reorder what stands beside it.
fn plain(text: &str) -> String {
    let hides = |c: char| {
        (c.is_control() && c != '\n' && c != '\t') || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    text.chars().map(|c| if hides(c) { format!("\\u{{{:x}}}", c as u32) } else { c.to_string() }).collect()
}

fn quoted(argument: &str) -> String {
    let bare = !argument.is_empty() && argument.chars().all(|c| c.is_ascii_alphanumeric() || "_./=:@,+-".contains(c));
    if bare { argument.into() } else { format!("{argument:?}") }
}

fn field<'a>(input: &'a Value, key: &str) -> &'a str {
    input[key].as_str().unwrap_or("").trim()
}

fn reason(input: &Value) -> Result<String> {
    let why: String = field(input, "why").split_whitespace().collect::<Vec<_>>().join(" ");
    valid(!why.is_empty() && why.chars().count() <= 500, "Say why in one short sentence, in why.")?;
    Ok(plain(&why))
}

/// Which file or folder this is, whatever its name.
#[cfg(unix)]
fn place(of: &std::fs::Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    format!("{}:{}", of.dev(), of.ino())
}
#[cfg(not(unix))]
fn place(_: &std::fs::Metadata) -> String {
    String::new()
}

#[cfg(unix)]
fn linked_twice(of: &std::fs::Metadata) -> bool {
    std::os::unix::fs::MetadataExt::nlink(of) > 1
}
#[cfg(not(unix))]
fn linked_twice(_: &std::fs::Metadata) -> bool {
    false
}

fn contents(path: &Path) -> Result<Vec<u8>> {
    let unreadable = || Error::new(422, format!("{} can’t be read, or is too large to check.", path.display()));
    let file = std::fs::File::open(path).map_err(|_| unreadable())?;
    let mut read = Vec::new();
    file.take(LARGEST + 1).read_to_end(&mut read).map_err(|_| unreadable())?;
    require(read.len() as u64 <= LARGEST, 422, &format!("{} is too large to check.", path.display()))?;
    Ok(read)
}

/// The variables a command gets. Nothing else of Mercury's environment reaches it.
fn environment() -> Vec<(&'static str, OsString)> {
    let mut found: Vec<(&'static str, OsString)> = ["HOME", "USER", "LOGNAME", "LANG", "LC_ALL", "SHELL", "TMPDIR"]
        .into_iter()
        .filter_map(|name| Some((name, std::env::var_os(name)?)))
        .collect();
    let path = std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into());
    // A relative entry would let the folder decide which program a name means.
    let path = std::env::join_paths(std::env::split_paths(&path).filter(|p| p.is_absolute())).unwrap_or_default();
    found.push(("PATH", path));
    found.push(("TERM", "dumb".into()));
    found.push(("GIT_TERMINAL_PROMPT", "0".into()));
    found
}

/// The part of the environment a yes holds for. TMPDIR is left out: macOS changes it, and it
/// decides nothing about what runs.
fn variables(env: &[(&str, OsString)]) -> Vec<Value> {
    let kept = env.iter().filter(|(name, _)| *name != "TMPDIR");
    kept.map(|(name, value)| json!([name, value.to_string_lossy()])).collect()
}

fn found_program(name: &str, folder: &Path, env: &[(&str, OsString)]) -> Option<PathBuf> {
    let runs = |path: &PathBuf| {
        std::fs::metadata(path).is_ok_and(|of| {
            #[cfg(unix)]
            let may = std::os::unix::fs::PermissionsExt::mode(&of.permissions()) & 0o111 != 0;
            #[cfg(not(unix))]
            let may = true;
            of.is_file() && may
        })
    };
    if name.contains('/') {
        return Some(folder.join(name)).filter(runs);
    }
    let path = env.iter().find(|(key, _)| *key == "PATH")?.1.clone();
    std::env::split_paths(&path).map(|entry| entry.join(name)).find(runs)
}

struct Script {
    path: PathBuf,
    print: Value,
    /// It is reached through a link, so what it means can change behind the person's back.
    linked: bool,
    /// Inside the folder, a plain file of its own, small enough to read.
    lasting: bool,
}

/// The script a command runs: the program itself when it starts with `#!`, or the file a known
/// interpreter is given directly. Anything before that file changes what runs, so then there is none.
fn script(argv: &[String], folder: &Path) -> Result<Option<Script>> {
    let direct = argv[0].contains('/');
    let name = if direct {
        &argv[0]
    } else {
        match argv.get(1).filter(|file| INTERPRETERS.contains(&argv[0].as_str()) && !file.starts_with('-')) {
            Some(file) => file,
            None => return Ok(None),
        }
    };
    let path: PathBuf = folder.join(name).components().filter(|part| *part != Component::CurDir).collect();
    let Ok(real) = path.canonicalize() else { return Ok(None) };
    let of = std::fs::metadata(&real).map_err(|_| Error::new(422, "The script can’t be read."))?;
    if !of.is_file() {
        return Ok(None);
    }
    let read = contents(&real);
    if direct && !read.as_ref().is_ok_and(|read| read.starts_with(b"#!")) {
        return Ok(None);
    }
    let linked = real != path || linked_twice(&of);
    let inside = real.starts_with(folder) && !Path::new(name).components().any(|part| part == Component::ParentDir);
    let lasting = read.is_ok() && !linked && inside;
    let print = json!([path, real, of.len(), read.ok().map(|read| hex(&read)), linked]);
    Ok(Some(Script { path, print, linked, lasting }))
}

/// One command, looked at.
pub(super) struct Command {
    pub spec: Spec,
    pub shown: String,
    pub why: String,
    pub pin: String,
    script: Option<PathBuf>,
    chat: bool,
    always: bool,
}

impl Command {
    pub(super) fn of(ctx: &Ctx, job: &Entry, input: &Value) -> Result<Self> {
        let guard = Guard::of(ctx, job)?;
        let argv: Vec<String> = input["command"]
            .as_array()
            .and_then(|parts| parts.iter().map(|part| part.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        let sized = argv.first().is_some_and(|program| !program.is_empty())
            && argv.len() <= 200
            && argv.iter().map(String::len).sum::<usize>() <= 16_000
            && !argv.iter().any(|part| part.contains('\0'));
        valid(sized, "Give command as a list: the program, then each argument.")?;
        let why = reason(input)?;
        let asked = field(input, "folder");
        let asked = if asked.is_empty() { guard.own.clone() } else { guard.own.join(asked) };
        let folder = asked.canonicalize().ok().filter(|folder| folder.is_dir());
        let folder = folder.ok_or_else(|| Error::new(422, "Choose a folder that exists on this computer."))?;
        require(!guard.refuses(&folder), 403, SECRET)?;
        require(!argv.iter().any(|part| guard.named(part, &folder)), 403, SECRET)?;
        let env = environment();
        let program = found_program(&argv[0], &folder, &env);
        let program = program.ok_or_else(|| Error::new(422, format!("{} was not found on this computer.", argv[0])))?;
        let real = program.canonicalize().map_err(|_| Error::new(422, "The program can’t be read."))?;
        let keychain = real.file_name().is_some_and(|name| name == "security");
        require(!guard.refuses(&real) && !keychain, 403, SECRET)?;
        let of = std::fs::metadata(&real).map_err(|_| Error::new(422, "The program can’t be read."))?;
        let changed = of.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
        let here = std::fs::metadata(&folder).map_err(|_| Error::new(422, "The folder can’t be read."))?;
        let script = script(&argv, &folder)?;
        let kept = variables(&env);
        // A script that is the program is known by its words, so saving it unchanged keeps the yes.
        let file = (!script.as_ref().is_some_and(|s| s.path == program))
            .then(|| json!([place(&of), of.len(), changed.map(|at| at.as_nanos().to_string())]));
        let print = script.as_ref().map(|s| &s.print);
        let pin = hex(json!(["run", argv, folder, place(&here), program, real, file, print, kept]).to_string().as_bytes());
        // A folder the agent can fill on its own says nothing about what a script there will load.
        let agents = guard.own.parent().unwrap_or(&guard.own);
        let always = script.as_ref().is_some_and(|s| s.lasting) && !under(&folder, agents) && !under(agents, &folder);
        let chat = !script.as_ref().is_some_and(|s| s.linked);
        let shown = argv.iter().map(|part| quoted(part)).collect::<Vec<_>>().join(" ");
        let profile = Some(process::profile(&guard.closed, &guard.own));
        let spec = Spec { program, args: argv[1..].to_vec(), folder, env, profile, logs: guard.own.clone() };
        Ok(Self { spec, shown, why, pin, script: script.map(|s| s.path), chat, always })
    }

    fn card(&self) -> String {
        let mut card = format!(
            "What: Run a command\nCommand: {}\nWhere: {}\nProgram: {}",
            self.shown,
            plain(&self.spec.folder.display().to_string()),
            plain(&self.spec.program.display().to_string()),
        );
        if let Some(script) = &self.script {
            card += &format!("\nScript: {}", plain(&script.display().to_string()));
        }
        card + &format!("\nWhy (the agent’s reason): {}\n{DETACHED}", self.why)
    }
}

pub(super) fn command(ctx: &Ctx, job: &Entry, input: &Value) -> Result<Exact> {
    let command = Command::of(ctx, job, input)?;
    let covered = |script: &PathBuf| (command.spec.folder.display().to_string(), script.display().to_string());
    let always = command.script.as_ref().filter(|_| command.always).map(covered);
    Ok(Exact { card: command.card(), pin: command.pin, chat: command.chat, always })
}

/// One file change, looked at.
pub(super) struct Change {
    pub target: PathBuf,
    pub pin: String,
    text: String,
    /// What the file held, as a fingerprint. `None` when there is none yet.
    before: Option<String>,
    why: String,
}

/// What a file holds now. A link, a folder or a file with a second name is never written to.
fn held(target: &Path) -> Result<Option<String>> {
    match std::fs::symlink_metadata(target) {
        Ok(of) => {
            let plain = of.is_file() && !linked_twice(&of);
            require(plain, 403, "This is a link or not a plain file, so Mercury does not write to it.")?;
            Ok(Some(hex(&contents(target)?)))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Error::new(422, "The file can’t be read.")),
    }
}

impl Change {
    pub(super) fn of(ctx: &Ctx, job: &Entry, input: &Value) -> Result<Self> {
        let guard = Guard::of(ctx, job)?;
        let why = reason(input)?;
        let path = field(input, "path");
        let text = input["text"].as_str().ok_or_else(|| Error::new(422, "text must be a text."))?.to_string();
        valid(text.len() <= LARGEST as usize, "Use a shorter file.")?;
        let path = guard.own.join(path);
        let dotted = path.components().any(|part| part == Component::ParentDir);
        let named = path.file_name().filter(|_| !dotted && !field(input, "path").is_empty());
        let name = named.ok_or_else(|| Error::new(422, "Name the file by its full path, without .."))?;
        let folder = path.parent().and_then(|folder| folder.canonicalize().ok());
        let folder = folder.ok_or_else(|| Error::new(422, "The folder for this file does not exist."))?;
        let target = folder.join(name);
        require(!guard.refuses(&target), 403, SECRET)?;
        let before = held(&target)?;
        let here = std::fs::metadata(&folder).map_err(|_| Error::new(422, "The folder can’t be read."))?;
        let pin = hex(json!(["file", target, place(&here), before, hex(text.as_bytes())]).to_string().as_bytes());
        Ok(Self { target, pin, text, before, why })
    }

    /// Writes beside the file and swaps the two, so that it is never half written.
    pub(super) fn write(&self) -> Result<()> {
        let failed = |_| Error::new(500, "The file could not be written.");
        let folder = self.target.parent().unwrap_or(Path::new("/"));
        let mut draft = tempfile::NamedTempFile::new_in(folder).map_err(failed)?;
        draft.write_all(self.text.as_bytes()).map_err(failed)?;
        let mode = match std::fs::metadata(&self.target) {
            Ok(of) => Some(of.permissions()),
            #[cfg(unix)]
            Err(_) => Some(std::os::unix::fs::PermissionsExt::from_mode(0o644)),
            #[cfg(not(unix))]
            Err(_) => None,
        };
        if let Some(mode) = mode {
            draft.as_file().set_permissions(mode).map_err(failed)?;
        }
        require(held(&self.target)? == self.before, 409, super::CHANGED)?;
        let moved = match self.before {
            None => draft.persist_noclobber(&self.target),
            Some(_) => draft.persist(&self.target),
        };
        moved.map(drop).map_err(|_| Error::new(500, "The file could not be written."))
    }
}

pub(super) fn file(ctx: &Ctx, job: &Entry, input: &Value) -> Result<Exact> {
    let change = Change::of(ctx, job, input)?;
    let what = if change.before.is_some() { "Replace a file" } else { "Create a file" };
    let card = format!(
        "What: {what}\nWhere: {}\nWhy (the agent’s reason): {}\nNew contents:\n{}",
        plain(&change.target.display().to_string()),
        change.why,
        plain(&change.text),
    );
    Ok(Exact { card, pin: change.pin, chat: false, always: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_of_environment_is_a_change_of_the_call() {
        let env = |path: &str, temp: &str| vec![("PATH", OsString::from(path)), ("TMPDIR", OsString::from(temp))];
        assert_ne!(variables(&env("/bin", "/a")), variables(&env("/tmp:/bin", "/a")));
        assert_eq!(variables(&env("/bin", "/a")), variables(&env("/bin", "/b")));
    }

    #[test]
    fn nothing_on_a_card_hides_or_turns_text_around() {
        assert_eq!(plain("a\u{202e}b\u{0}c\nd"), "a\\u{202e}b\\u{0}c\nd");
        assert_eq!(quoted("a b"), "\"a b\"");
        assert!(!quoted("x\u{202e}y").contains('\u{202e}'));
    }
}
