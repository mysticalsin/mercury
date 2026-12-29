//! What one call would really do: the words for the card, and a fingerprint that changes with
//! anything that changes what happens. Refusals here hold in every mode.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use ring::digest::{SHA256, digest};
use serde_json::{Value, json};

use super::process::{Rules, Spec};
use super::place::{LARGEST, Place};
use super::{agent_folder, database};
use crate::module::Exact;
use crate::{Ctx, Entry, Error, Result, require, valid};

const SECRET: &str = "Mercury never lets an agent reach password stores, sign-in files or its own data, in any mode.";
/// macOS gives no clean way to follow a program that leaves its process group, so the card says so.
const DETACHED: &str = "Stop and quitting end the command and what it starts. A program that deliberately \
    detaches itself can keep running.";
/// The most of a file that is read to tell whether it changed.
const BROAD: &str = "Choose a project folder, not your home folder, one above it, a settings folder or a system folder.";
const RUNS_ALONE: &str = "Mercury never writes to hidden files, Git data, shell profiles, editor settings or others \
    that run on their own.";
/// The only hidden names that may be changed. All others, `.git`, shell profiles and editor
/// settings among them, are refused, known or not.
const ORDINARY: [&str; 4] = [".gitignore", ".dockerignore", ".editorconfig", ".env.example"];
/// Names without a dot that something runs or follows on its own.
const ON_THEIR_OWN: [&str; 7] =
    ["commondir", "launchagents", "launchdaemons", "bunfig.toml", "lefthook.yml", "sitecustomize.py", "usercustomize.py"];
const ON_THEIR_OWN_KINDS: [&str; 4] = [".code-workspace", ".sublime-project", ".sublime-workspace", ".pth"];
/// Read by a shell or by Git in the home folder, often as a link to a file with another name.
const PROFILES: [&str; 11] = [
    ".zshenv", ".zprofile", ".zshrc", ".zlogin", ".zlogout", ".bash_profile", ".bash_login", ".bashrc",
    ".bash_logout", ".profile", ".gitconfig",
];
/// Names that run something the next time the person works in a project.
const SELF_RUNNING: [&str; 9] =
    [".vscode", ".idea", ".devcontainer", ".zed", ".husky", ".githooks", ".claude", ".cursor", ".envrc"];
const SYSTEM: [&str; 13] = [
    "/System", "/Library", "/Applications", "/usr", "/bin", "/sbin", "/opt", "/etc", "/private/etc",
    "/private/var/db", "/private/var/root", "/proc", "/boot",
];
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

pub(super) fn hex(bytes: &[u8]) -> String {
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

/// A folder so wide, or so much the computer's own, that no command gets all of it.
fn broad(folder: &Path, home: &Path) -> bool {
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    let settings = lower(folder).strip_prefix(lower(home)).ok().is_some_and(|below| {
        let mut parts = below.components().map(|part| part.as_os_str().to_string_lossy().into_owned());
        let (first, second) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
        let synced = matches!(second.as_str(), "cloudstorage" | "mobile documents");
        first.starts_with('.') || first == "applications" || (first == "library" && !synced)
    });
    folder.parent().is_none() || under(home, folder) || settings || SYSTEM.iter().any(|s| under(folder, Path::new(s)))
}

/// Whether writing here would make something run by itself later.
fn self_running(path: &Path) -> bool {
    let parts: Vec<String> = path.components().map(|p| p.as_os_str().to_string_lossy().to_lowercase()).collect();
    let cargo = parts.windows(2).any(|two| two[0] == ".cargo" && matches!(two[1].as_str(), "config" | "config.toml"));
    cargo || parts.iter().any(|part| part == ".git" || SELF_RUNNING.contains(&part.as_str()))
}

/// Whether changing this file could make something run without the person running it.
fn runs_by_itself(path: &Path) -> bool {
    path.components().any(|part| {
        let name: String = part.as_os_str().to_string_lossy().chars().filter(|c| !hides(*c)).collect();
        let name = name.to_lowercase();
        let hidden = matches!(part, Component::Normal(_)) && name.starts_with('.') && !ORDINARY.contains(&name.as_str());
        hidden || ON_THEIR_OWN.contains(&name.as_str()) || ON_THEIR_OWN_KINDS.iter().any(|kind| name.ends_with(kind))
    })
}

/// Whether `target` is what a profile in the home folder is, or links to.
fn profile(target: &Path, home: &Path) -> bool {
    let same = |other: PathBuf| under(target, &other) && under(&other, target);
    PROFILES.iter().any(|name| {
        let path = home.join(name);
        // A link to a file that is not there yet would be read once it is.
        same(settled(&path)) || std::fs::read_link(&path).is_ok_and(|to| same(settled(&home.join(to))))
    })
}

/// Whether the folder lies in Git data kept without a `.git` name, as in a bare repository.
fn repository(folder: &Path) -> bool {
    folder.ancestors().any(|at| at.join("HEAD").is_file() && at.join("objects").is_dir() && at.join("refs").is_dir())
}

/// What no agent may reach, and the one folder inside it that is the agent's own.
struct Guard {
    home: PathBuf,
    closed: Vec<PathBuf>,
    data: PathBuf,
    own: PathBuf,
}

impl Guard {
    fn of(ctx: &Ctx, job: &Entry) -> Result<Self> {
        let database = database(ctx)?;
        let data = settled(Path::new(&database).parent().unwrap_or(Path::new(".")));
        // Never resolved past the data folder: a link put where the agent's folder was would
        // otherwise hand over whatever it points at.
        let own = agent_folder(&data, job.text("agent"));
        for folder in [own.parent().unwrap_or(&data), &own] {
            let _ = std::fs::create_dir(folder);
            let real = std::fs::symlink_metadata(folder).is_ok_and(|of| of.is_dir());
            require(real, 403, "The agent’s folder was replaced by something else, so nothing runs there.")?;
        }
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let home = settled(&home);
        let mut closed: Vec<PathBuf> = PRIVATE.iter().map(|part| home.join(part)).collect();
        closed.push(data.clone());
        closed.push(workspace_core::state::base_dir());
        closed.extend(ctx.config.vault.clone());
        closed.extend(ctx.config.open_vault().map(|vault| vault.root().to_path_buf()));
        let closed = closed.iter().filter(|path| path.is_absolute()).map(|path| settled(path)).collect();
        Ok(Self { home, closed, data, own })
    }

    fn refuses(&self, real: &Path) -> bool {
        !under(real, &self.own) && self.closed.iter().any(|folder| under(real, folder))
    }

    /// The rules for the folder a command runs in, or a file is changed in.
    fn project(&self, folder: &Path) -> Result<()> {
        if under(folder, &self.own) {
            return Ok(());
        }
        require(!self.refuses(folder), 403, SECRET)?;
        require(!broad(folder, &self.home), 403, BROAD)?;
        require(!self_running(folder), 403, RUNS_ALONE)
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
        let path = match value.strip_prefix("~/").or_else(|| value.strip_prefix("$HOME/")) {
            Some(rest) => self.home.join(rest),
            None => folder.join(value),
        };
        self.refuses(&settled(&path))
    }
}

/// Characters that show nothing, or turn the text around them.
fn hides(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{3164}'
            | '\u{feff}' | '\u{ffa0}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

fn visible(text: &str, kept: &[char]) -> String {
    let shown = |c: char| {
        if hides(c) && !kept.contains(&c) { format!("\\u{{{:x}}}", c as u32) } else { c.to_string() }
    };
    text.chars().map(shown).collect()
}

/// Nothing on a card may hide or reorder what stands beside it.
fn plain(text: &str) -> String {
    visible(text, &['\n', '\t'])
}

/// For a name: also no line break, which would look like the next line of the card.
fn line(text: &str) -> String {
    visible(text, &[])
}

fn quoted(argument: &str) -> String {
    let bare = !argument.is_empty() && argument.chars().all(|c| c.is_ascii_alphanumeric() || "_./=:@,+-".contains(c));
    if bare { argument.into() } else { line(&format!("{argument:?}")) }
}

fn field<'a>(input: &'a Value, key: &str) -> &'a str {
    input[key].as_str().unwrap_or("").trim()
}

fn reason(input: &Value) -> Result<String> {
    let why: String = field(input, "why").split_whitespace().collect::<Vec<_>>().join(" ");
    valid(!why.is_empty() && why.chars().count() <= 500, "Say why in one short sentence, in why.")?;
    Ok(line(&why))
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
    /// Inside the folder, a plain file of its own, small enough to read.
    lasting: bool,
}

/// The flags of an interpreter that change nothing about which file it runs. `None` for a program
/// that is not one.
fn harmless_flags(program: &str) -> Option<&'static str> {
    let name = program.rsplit('/').next().unwrap_or(program);
    let python = name.strip_prefix("python").is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit() || c == '.'));
    match name {
        "sh" | "bash" | "zsh" | "dash" => Some("euxvf"),
        "ruby" | "perl" => Some("w"),
        "node" | "swift" => Some(""),
        _ if python => Some("uBIEsOq"),
        _ => None,
    }
}

/// The file an interpreter is given. `None` when it takes its code from somewhere else, or a flag
/// is not known to leave the file alone.
fn given<'a>(rest: &'a [String], flags: &str) -> Option<&'a String> {
    let mut rest = rest.iter();
    while let Some(argument) = rest.next() {
        match argument.strip_prefix('-') {
            // A shell takes `+x` as a flag too, and runs what comes after it.
            None if argument.starts_with('+') => return None,
            None => return Some(argument),
            Some("-") => return rest.next(),
            Some(letters) if !letters.is_empty() && letters.chars().all(|c| flags.contains(c)) => {}
            Some(_) => return None,
        }
    }
    None
}

/// The script a command runs: the file a known interpreter is given, under any path to it, or the
/// program itself when it is named by a path and starts with `#!`.
fn script(argv: &[String], folder: &Path) -> Result<Option<Script>> {
    let flags = harmless_flags(&argv[0]);
    let direct = flags.is_none() && argv[0].contains('/');
    let name = match flags {
        Some(flags) => given(&argv[1..], flags),
        None => argv.first().filter(|_| direct),
    };
    let Some(name) = name else { return Ok(None) };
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
    Ok(Some(Script { path, print, lasting }))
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
        guard.project(&folder)?;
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
        let file = script.as_ref().is_none_or(|s| s.path != program)
            .then(|| json!([place(&of), of.len(), changed.map(|at| at.as_nanos().to_string())]));
        let print = script.as_ref().map(|s| &s.print);
        let pin = hex(json!(["run", argv, folder, place(&here), program, real, file, print, kept]).to_string().as_bytes());
        // A folder the agent can fill on its own says nothing about what a script there will load.
        let agents = guard.own.parent().unwrap_or(&guard.own);
        let always = script.as_ref().is_some_and(|s| s.lasting) && !under(&folder, agents) && !under(agents, &folder);
        // Without a script whose words are pinned, a yes for the chat could cover anything.
        let chat = script.as_ref().is_some_and(|s| s.lasting);
        let shown = argv.iter().map(|part| quoted(part)).collect::<Vec<_>>().join(" ");
        let logs = guard.data.join("command-logs");
        let rules = Some(Rules { home: guard.home, closed: guard.closed, own: guard.own, offline: guard::policy::on_device_only(ctx.config.root().as_deref()) });
        let spec = Spec { program, args: argv[1..].to_vec(), folder, env, rules, logs };
        Ok(Self { spec, shown, why, pin, script: script.map(|s| s.path), chat, always })
    }

    fn card(&self) -> String {
        let mut card = format!(
            "What: Run a command\nCommand: {}\nWhere: {}\nProgram: {}",
            self.shown,
            line(&self.spec.folder.display().to_string()),
            line(&self.spec.program.display().to_string()),
        );
        if let Some(script) = &self.script {
            card += &format!("\nScript: {}", line(&script.display().to_string()));
        }
        card + &format!("\nWhy (the agent’s reason): {}\n{DETACHED}", self.why)
    }
}

pub(super) fn command(ctx: &Ctx, job: &Entry, input: &Value) -> Result<Exact> {
    let command = Command::of(ctx, job, input)?;
    let covered = |script: &PathBuf| (command.spec.folder.display().to_string(), script.display().to_string());
    let always = command.script.as_ref().filter(|_| command.always).map(covered);
    let script = command.script.as_ref().map_or_else(String::new, |script| script.display().to_string());
    Ok(Exact { card: command.card(), pin: command.pin, chat: command.chat, always, script })
}

/// One file change, looked at.
pub(super) struct Change {
    pub target: PathBuf,
    pub pin: String,
    /// The fingerprint of the new words.
    pub after: String,
    /// What the file holds now. `None` when there is none yet.
    pub old: Option<Vec<u8>>,
    text: String,
    why: String,
}

/// Puts `bytes` where the file is, if it still holds `before`.
fn put(target: &Path, bytes: &[u8], before: Option<&[u8]>) -> Result<()> {
    Place::of(target)?.put(bytes, before)
}

/// Whether the file holds what it held before a change that kept `copy`.
pub(super) fn untouched(target: &Path, copy: &str) -> bool {
    let Ok(now) = Place::of(target).and_then(|place| place.held()) else { return false };
    if copy.is_empty() { now.is_none() } else { now.is_some() && std::fs::read(copy).ok() == now }
}

/// Puts back the words a change replaced, or takes away the file it made. Returns what was there,
/// or nothing when the file was already as before.
pub(super) fn undo(target: &Path, copy: &str, after: &str) -> Result<Option<Vec<u8>>> {
    const SINCE: &str = "The file was changed or moved since, so it was left as it is.";
    if untouched(target, copy) {
        return Ok(None);
    }
    let place = Place::of(target).map_err(|_| Error::new(409, SINCE))?;
    let now = place.held()?.filter(|now| hex(now) == after);
    let now = now.ok_or_else(|| Error::new(409, SINCE))?;
    if copy.is_empty() {
        place.remove()?;
    } else {
        let old = std::fs::read(copy).map_err(|_| Error::new(409, "The old file is no longer there."))?;
        place.put(&old, Some(&now))?;
    }
    Ok(Some(now))
}

/// Takes an undo back, when it could not be recorded.
pub(super) fn redo(target: &Path, replaced: &[u8], copy: &str) -> Result<()> {
    let old = if copy.is_empty() { None } else { std::fs::read(copy).ok() };
    put(target, replaced, old.as_deref())
}

/// The lines that leave and the lines that come, with a little around them.
fn differences(old: &str, new: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.split_inclusive('\n').collect(), new.split_inclusive('\n').collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (gone, come) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    let mut marked: Vec<(char, &str)> = a[..start].iter().map(|line| (' ', *line)).collect();
    if gone.len().saturating_mul(come.len()) <= 1_000_000 {
        // The longest run of lines both have, in order.
        let mut shared = vec![vec![0u32; come.len() + 1]; gone.len() + 1];
        for i in (0..gone.len()).rev() {
            for j in (0..come.len()).rev() {
                shared[i][j] =
                    if gone[i] == come[j] { shared[i + 1][j + 1] + 1 } else { shared[i + 1][j].max(shared[i][j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < gone.len() || j < come.len() {
            if i < gone.len() && j < come.len() && gone[i] == come[j] {
                marked.push((' ', gone[i]));
                (i, j) = (i + 1, j + 1);
            } else if i < gone.len() && (j == come.len() || shared[i + 1][j] >= shared[i][j + 1]) {
                marked.push(('-', gone[i]));
                i += 1;
            } else {
                marked.push(('+', come[j]));
                j += 1;
            }
        }
    } else {
        marked.extend(gone.iter().map(|line| ('-', *line)));
        marked.extend(come.iter().map(|line| ('+', *line)));
    }
    marked.extend(a[a.len() - end..].iter().map(|line| (' ', *line)));
    let near = |at: usize| marked[at.saturating_sub(2)..marked.len().min(at + 3)].iter().any(|(mark, _)| *mark != ' ');
    let mut shown = String::new();
    let mut skipped = false;
    for (at, (mark, text)) in marked.iter().enumerate() {
        if !near(at) {
            skipped = true;
            continue;
        }
        if std::mem::take(&mut skipped) {
            shown += "  …\n";
        }
        let whole = text.strip_suffix('\n');
        let bare = whole.unwrap_or(text);
        let unended = if whole.is_none() { "  (no line break at the end)" } else { "" };
        shown += &format!("{mark} {}{unended}\n", visible(bare, &['\t']));
    }
    shown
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
        // The same rules as for a command that runs in the file's folder.
        guard.project(&folder)?;
        let alone = runs_by_itself(&target) || profile(&target, &guard.home) || repository(&folder);
        require(under(&target, &guard.own) || !alone, 403, RUNS_ALONE)?;
        // Opened once, without following a link, and everything below is read through it.
        let opened = Place::of(&target)?;
        let old = opened.held()?;
        let after = hex(text.as_bytes());
        let before = old.as_deref().map(hex);
        let pin = hex(json!(["file", target, opened.folder()?, before, after]).to_string().as_bytes());
        Ok(Self { target, pin, after, old, text, why })
    }

    pub(super) fn write(&self) -> Result<()> {
        put(&self.target, self.text.as_bytes(), self.old.as_deref())
    }

    /// What the card says about the words that go and come.
    fn card(&self, ctx: &Ctx, job: &Entry) -> Result<String> {
        let head = |what: &str| {
            let target = line(&self.target.display().to_string());
            format!("What: {what}\nWhere: {target}\nWhy (the agent’s reason): {}\n", self.why)
        };
        let Some(old) = &self.old else {
            return Ok(head("Create a file") + &format!("New contents:\n{}", plain(&self.text)));
        };
        let before = hex(old);
        // The only words the agent is known to have seen are the ones it wrote in this chat.
        let target = json!(self.target);
        let wrote = ctx.all("change")?.iter().any(|change| {
            change.text("thread") == job.text("thread") && change.get("target") == &target && change.text("after") == before
        });
        let unread = if wrote {
            ""
        } else {
            "Mercury has no record that the agent read this file. Words it never saw may be lost.\n"
        };
        let body = match std::str::from_utf8(old) {
            Ok(old) => format!("Changes (- removed, + added):\n{}", differences(old, &self.text)),
            Err(_) => format!("The old file is not text, so it is replaced whole.\nNew contents:\n{}", plain(&self.text)),
        };
        Ok(head("Replace a file") + unread + &body)
    }
}

pub(super) fn file(ctx: &Ctx, job: &Entry, input: &Value) -> Result<Exact> {
    let change = Change::of(ctx, job, input)?;
    let card = change.card(ctx, job)?;
    Ok(Exact { card, pin: change.pin, chat: false, always: None, script: String::new() })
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
        for hidden in ['\u{61c}', '\u{ad}', '\u{2028}', '\u{e0041}', '\u{200b}'] {
            assert_eq!(plain(&hidden.to_string()), format!("\\u{{{:x}}}", hidden as u32));
            assert!(!quoted(&format!("a{hidden}")).contains(hidden));
        }
        assert_eq!(line("name\nWhere: /elsewhere"), "name\\u{a}Where: /elsewhere");
        assert_eq!(quoted("a b"), "\"a b\"");
        assert!(!quoted("x\u{202e}y").contains('\u{202e}'));
    }

    #[test]
    fn a_script_is_found_under_any_path_to_its_interpreter() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().canonicalize().unwrap();
        std::fs::write(folder.join("x.sh"), "echo").unwrap();
        let found = |argv: &[&str]| {
            let argv: Vec<String> = argv.iter().map(|part| part.to_string()).collect();
            script(&argv, &folder).unwrap().map(|s| s.path)
        };
        for argv in [
            &["sh", "x.sh"][..], &["/bin/sh", "x.sh"], &["sh", "-x", "x.sh"], &["bash", "-eu", "x.sh", "-c"],
            &["/usr/bin/python3", "x.sh"], &["python3.12", "-u", "x.sh"], &["node", "--", "x.sh"],
        ] {
            assert_eq!(found(argv), Some(folder.join("x.sh")), "{argv:?}");
        }
        for argv in [
            &["sh", "-c", "echo"][..], &["python3", "-m", "x"], &["bash", "--rcfile", "x.sh", "y"],
            &["env", "python3", "x.sh"], &["npm", "test"], &["git", "status"], &["make"],
        ] {
            assert_eq!(found(argv), None, "{argv:?}");
        }
    }

    #[test]
    fn no_command_gets_the_home_folder_or_the_settings_in_it() {
        let home = Path::new("/Users/sam");
        for folder in ["/", "/Users", "/Users/sam", "/Users/Sam", "/Users/sam/.config", "/Users/sam/Library/LaunchAgents", "/usr/local", "/etc"] {
            assert!(broad(Path::new(folder), home), "{folder}");
        }
        for folder in ["/Users/sam/dev/app", "/Users/sam/Documents", "/Users/sam/Library/CloudStorage/Drive/app", "/private/var/folders/x/T/p"] {
            assert!(!broad(Path::new(folder), home), "{folder}");
        }
        assert!(self_running(Path::new("/p/.git/config")) && self_running(Path::new("/p/.VSCode/tasks.json")));
        assert!(!self_running(Path::new("/p/.github/workflows/ci.yml")) && !self_running(Path::new("/p/config")));
    }

    #[test]
    fn a_tab_and_the_letters_that_name_one_look_different() {
        assert_eq!(differences("a\\u{9}b\n", "a\tb\n"), "- a\\u{9}b\n+ a\tb\n");
    }

    #[cfg(unix)]
    #[test]
    fn what_a_profile_links_to_is_a_profile() {
        let base = tempfile::tempdir().unwrap();
        let home = base.path().canonicalize().unwrap();
        std::fs::create_dir(home.join("dotfiles")).unwrap();
        std::fs::write(home.join("dotfiles/zshrc"), "").unwrap();
        std::os::unix::fs::symlink(home.join("dotfiles/zshrc"), home.join(".zshrc")).unwrap();
        // Nothing is there yet.
        std::os::unix::fs::symlink("dotfiles/gitconfig", home.join(".gitconfig")).unwrap();
        for name in ["dotfiles/zshrc", "dotfiles/ZSHRC", "dotfiles/gitconfig"] {
            assert!(profile(&home.join(name), &home), "{name}");
        }
        assert!(!profile(&home.join("dotfiles/notes"), &home));
    }

    #[test]
    fn a_replaced_file_shows_what_goes_and_what_comes() {
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n";
        assert_eq!(differences(old, "1\n2\n3\n4\nfive\n6\n7\n8\n"), "  …\n  3\n  4\n- 5\n+ five\n  6\n  7\n");
        assert_eq!(differences("a", "a\n"), "- a  (no line break at the end)\n+ a\n");
    }

    /// The folder is swapped for a link after it was looked at, as a program on this Mac could do
    /// between the check and the write.
    #[cfg(unix)]
    #[test]
    fn a_folder_swapped_for_a_link_never_receives_the_write() {
        for (before, depth) in [(Some("old"), "a"), (None, "a"), (Some("old"), "a/b")] {
            let base = tempfile::tempdir().unwrap();
            let base = base.path().canonicalize().unwrap();
            let (project, elsewhere) = (base.join("project"), base.join("elsewhere"));
            for root in [&project, &elsewhere] {
                std::fs::create_dir_all(root.join(depth)).unwrap();
                if let Some(text) = before {
                    std::fs::write(root.join(depth).join("f"), text).unwrap();
                }
            }
            let target = project.join(depth).join("f");
            std::fs::rename(project.join("a"), project.join("was")).unwrap();
            std::os::unix::fs::symlink(elsewhere.join("a"), project.join("a")).unwrap();
            let done = put(&target, b"new", before.map(str::as_bytes));
            assert!(done.is_err(), "{depth} {before:?}");
            let there = std::fs::read_to_string(elsewhere.join(depth).join("f")).ok();
            assert_eq!(there.as_deref(), before, "{depth}");
            assert_eq!(std::fs::read_dir(elsewhere.join(depth)).unwrap().count(), usize::from(before.is_some()));
        }
    }

    #[test]
    fn a_plus_flag_hides_no_script_behind_it() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().canonicalize().unwrap();
        for name in ["+x", "real.sh"] {
            std::fs::write(folder.join(name), "echo").unwrap();
        }
        let argv = ["bash", "+x", "real.sh"].map(String::from);
        assert!(script(&argv, &folder).unwrap().is_none());
    }
}
