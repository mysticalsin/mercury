//! Commands that are running. At most three at once. Each is its own process group, ended by Stop,
//! by its time limit and when Mercury quits, unless the person chose to leave it running.

use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use agent_engine::cli::Group;
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

use crate::{Error, Result, require};

pub(super) const LIMIT: Duration = Duration::from_secs(60 * 60);
const MOST: usize = 3;
/// A command that writes more than this is stopped, so that it never fills the disk unwatched.
const LOUDEST: u64 = 20_000_000;
const TOLD: u64 = 8_000;

/// What a Mac enforces while a command runs.
pub(super) struct Rules {
    pub home: PathBuf,
    /// Never read or written, wherever they are.
    pub closed: Vec<PathBuf>,
    /// The agent's own folder.
    pub own: PathBuf,
    /// On-device only is on: the command reaches nothing outside this computer.
    pub offline: bool,
}

/// Mercury's own ports on this computer. A command never reaches them.
static PORTS: LazyLock<Mutex<BTreeSet<u16>>> = LazyLock::new(Mutex::default);

pub fn guard_port(port: u16) {
    PORTS.lock().unwrap_or_else(|held| held.into_inner()).insert(port);
}

pub(super) struct Spec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub folder: PathBuf,
    pub env: Vec<(&'static str, OsString)>,
    pub rules: Option<Rules>,
    /// Where its output is collected, out of the command's reach.
    pub logs: PathBuf,
}

#[derive(Clone)]
struct Live {
    database: String,
    stop: CancellationToken,
    leave: Arc<AtomicBool>,
}

static RUNNING: LazyLock<Mutex<HashMap<String, Live>>> = LazyLock::new(Mutex::default);

fn running() -> MutexGuard<'static, HashMap<String, Live>> {
    RUNNING.lock().unwrap_or_else(|held| held.into_inner())
}

/// One of the three places. Given back when dropped.
pub(super) struct Slot {
    pub key: String,
    pub stop: CancellationToken,
    leave: Arc<AtomicBool>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        running().remove(&self.key);
    }
}

pub(super) fn reserve(database: &str) -> Result<Slot> {
    let mut running = running();
    let taken = running.values().filter(|live| live.database == database).count();
    require(taken < MOST, 409, "Three commands are already running. Stop one, or wait for one to end.")?;
    let (key, stop, leave) = (super::key(), CancellationToken::new(), Arc::new(AtomicBool::new(false)));
    running.insert(key.clone(), Live { database: database.into(), stop: stop.clone(), leave: leave.clone() });
    Ok(Slot { key, stop, leave })
}

pub(super) fn keys(database: &str) -> Vec<String> {
    running().iter().filter(|(_, live)| live.database == database).map(|(key, _)| key.clone()).collect()
}

pub(super) fn alive(key: &str) -> bool {
    running().contains_key(key)
}

pub(super) fn stop(key: &str) -> bool {
    running().get(key).map(|live| live.stop.cancel()).is_some()
}

pub(super) fn leave(key: &str) -> bool {
    running().get(key).map(|live| live.leave.store(true, Ordering::SeqCst)).is_some()
}

/// Programs that hand out passwords, or start something outside this sandbox and outside Stop.
const NEVER: [&str; 3] = ["/usr/bin/security", "/bin/launchctl", "/usr/bin/crontab"];

/// Below the home folder, what programs need to run: toolchains and their downloaded packages,
/// never their sign-in or settings files.
const TOOLS: [&str; 20] = [
    ".cargo/bin",
    ".cargo/registry",
    ".cargo/git",
    ".cargo/env",
    ".rustup",
    ".nvm",
    ".fnm",
    ".volta",
    ".pyenv",
    ".rbenv",
    ".bun/bin",
    ".deno/bin",
    ".local/bin",
    ".local/share/uv",
    "go/bin",
    "go/pkg/mod",
    "Library/pnpm",
    ".gitconfig",
    ".config/git/config",
    ".config/git/ignore",
];
/// Inside a project, files that run on their own the next time the person works there.
const RUNS: [&str; 5] = [
    r"/\.[gG][iI][tT]$",
    r"/\.[gG][iI][tT]/(.*/)?([hH][oO][oO][kK][sS]|[cC][oO][nN][fF][iI][gG]|[cC][oO][nN][fF][iI][gG]\.[wW][oO][rR][kK][tT][rR][eE][eE])($|/)",
    r"/\.([vV][sS][cC][oO][dD][eE]|[iI][dD][eE][aA]|[dD][eE][vV][cC][oO][nN][tT][aA][iI][nN][eE][rR]|[zZ][eE][dD])($|/)",
    r"/\.([hH][uU][sS][kK][yY]|[gG][iI][tT][hH][oO][oO][kK][sS]|[cC][lL][aA][uU][dD][eE]|[cC][uU][rR][sS][oO][rR]|[eE][nN][vV][rR][cC])($|/)",
    r"/\.[cC][aA][rR][gG][oO]/[cC][oO][nN][fF][iI][gG](\.[tT][oO][mM][lL])?$",
];

/// A Mac's own sandbox, turned around: nothing may be written but the project folder, the agent's
/// own and a temporary one, and nothing in the home folder read but those and the toolchains.
fn profile(rules: &Rules, folder: &Path, temp: &Path, program: &Path) -> String {
    let text = |path: &Path| {
        let escaped = path.display().to_string().replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    };
    let each = |kind: &str, paths: &[&Path]| -> String {
        paths.iter().map(|path| format!(" ({kind} {})", text(path))).collect()
    };
    let own = rules.own.as_path();
    let writable = each("subpath", &[folder, own, temp]);
    let tools: Vec<PathBuf> = TOOLS.iter().map(|part| rules.home.join(part)).collect();
    let real = program.canonicalize().unwrap_or_else(|_| program.into());
    let mut readable: Vec<&Path> = vec![folder, own, temp];
    readable.extend(tools.iter().map(PathBuf::as_path));
    // Looking a folder up on the way to an allowed one reveals nothing that is in it.
    let allowed = readable.iter().copied().chain([program, real.as_path()]);
    let way: BTreeSet<&Path> = allowed.flat_map(|path| path.ancestors().skip(1)).collect();
    let way = each("literal", &way.into_iter().collect::<Vec<_>>());
    let in_project = if folder == own {
        String::new()
    } else {
        let runs: String = RUNS.iter().map(|pattern| format!(" (regex #\"{pattern}\")")).collect();
        format!("(deny file-write* (require-all (subpath {}) (require-any{runs})))", text(folder))
    };
    let closed: Vec<&Path> = rules.closed.iter().map(PathBuf::as_path).collect();
    let never: String = NEVER.iter().map(|program| format!(" (literal \"{program}\")")).collect();
    let ports: String = PORTS
        .lock()
        .unwrap_or_else(|held| held.into_inner())
        .iter()
        .map(|port| format!("(deny network-outbound (remote ip \"localhost:{port}\"))"))
        .collect();
    let sockets: String = [folder, own, temp]
        .iter()
        .map(|path| format!(" (remote unix-socket (subpath {}))", text(path)))
        .collect();
    // Names are looked up by a system service, which would carry them outside. So would the service
    // that transfers files for other programs.
    let network = if rules.offline {
        format!(
            "(deny network-outbound)(deny mach-lookup (global-name \"com.apple.nsurlsessiond\"))\
             (allow network-outbound (remote ip \"localhost:*\"){sockets})"
        )
    } else {
        format!(
            "(deny network-outbound (remote unix-socket))\
             (allow network-outbound (literal \"/private/var/run/mDNSResponder\"){sockets})"
        )
    };
    format!(
        "(version 1)(allow default)(deny appleevent-send)(deny lsopen)(deny process-exec{never})\
         (deny mach-lookup (global-name \"com.apple.SecurityServer\"))\
         (deny file-write*)(allow file-write*{writable} (literal \"/dev/null\") (literal \"/dev/tty\") \
         (literal \"/dev/dtracehelper\") (subpath \"/dev/fd\")){in_project}\
         (deny file-read* (subpath {home}))(allow file-read*{read}{programs})(allow file-read-metadata{way})\
         (deny file-read* file-write*{closed})(allow file-read* file-write* (subpath {own}))\
         (deny file-write-create file-write-unlink{roots})\
         {network}{ports}",
        home = text(&rules.home),
        read = each("subpath", &readable),
        programs = each("literal", &[program, &real]),
        closed = each("subpath", &closed),
        own = text(own),
        roots = each("literal", &[folder, own, temp]),
    )
}

/// A command that has just started.
pub(super) struct Started {
    pub group: Group,
    /// What it writes. The file has no name, so the command cannot put something else in its place.
    pub output: File,
    pub temp: TempDir,
}

pub(super) fn start(spec: &Spec) -> Result<Started> {
    guard::policy::never_on_a_server("Running commands").map_err(|why| Error::new(403, why.message))?;
    let failed = |error: std::io::Error| Error::new(422, format!("The command could not be started: {error}"));
    std::fs::create_dir_all(&spec.logs).map_err(failed)?;
    let output = tempfile::tempfile_in(&spec.logs).map_err(failed)?;
    let (out, errors) = (output.try_clone().map_err(failed)?, output.try_clone().map_err(failed)?);
    let temp = tempfile::Builder::new().prefix("mercury-command-").tempdir().map_err(failed)?;
    let scratch = temp.path().canonicalize().map_err(failed)?;
    let mut command = match spec.rules.as_ref().filter(|_| cfg!(target_os = "macos")) {
        Some(rules) => {
            let mut command = tokio::process::Command::new("/usr/bin/sandbox-exec");
            command.arg("-p").arg(profile(rules, &spec.folder, &scratch, &spec.program)).arg(&spec.program);
            command
        }
        None => tokio::process::Command::new(&spec.program),
    };
    command
        .args(&spec.args)
        .env_clear()
        .envs(spec.env.iter().map(|(name, value)| (name, value)))
        .env("TMPDIR", &scratch)
        // Its own cache and no settings file: the person's may hold a sign-in.
        .env("npm_config_cache", scratch.join("npm"))
        .env("npm_config_userconfig", "/dev/null")
        .current_dir(&spec.folder)
        .stdin(Stdio::null())
        // A file, not a pipe: a command left running must not break when Mercury is gone.
        .stdout(out)
        .stderr(errors);
    Ok(Started { group: Group::spawn(&mut command).map_err(failed)?, output, temp })
}

pub(super) enum End {
    Exit(Option<i32>),
    Stopped,
    TimedOut,
    TooLoud,
}

impl End {
    pub(super) fn status(&self) -> &'static str {
        match self {
            Self::Exit(Some(0)) => "finished",
            Self::Exit(_) => "failed",
            Self::Stopped => "stopped",
            Self::TimedOut => "timed out",
            Self::TooLoud => "stopped",
        }
    }

    pub(super) fn code(&self) -> Option<i32> {
        if let Self::Exit(code) = self { *code } else { None }
    }

    pub(super) fn told(&self) -> String {
        match self {
            Self::Exit(Some(code)) => format!("The command ended with code {code}."),
            Self::Exit(None) => "The command was ended by the system.".into(),
            Self::Stopped => "The person stopped the command.".into(),
            Self::TimedOut => "The command was stopped at its time limit.".into(),
            Self::TooLoud => "The command was stopped because it wrote too much.".into(),
        }
    }
}

/// Follows a command until it ends. Dropping this ends the command, unless it was left running.
pub(super) async fn watch(started: &mut Started, slot: &Slot, limit: Duration) -> End {
    let Started { group, output, temp } = started;
    let deadline = Instant::now() + limit;
    let mut left = false;
    let end = loop {
        if !left && slot.leave.load(Ordering::SeqCst) {
            group.release();
            // It may still need its temporary files when Mercury is gone.
            temp.disable_cleanup(true);
            left = true;
        }
        if slot.stop.is_cancelled() {
            break End::Stopped;
        }
        match group.child.try_wait() {
            Ok(Some(status)) => break End::Exit(status.code()),
            Ok(None) => {}
            Err(_) => break End::Exit(None),
        }
        if !left && Instant::now() >= deadline {
            break End::TimedOut;
        }
        if !left && output.metadata().is_ok_and(|of| of.len() > LOUDEST) {
            break End::TooLoud;
        }
        tokio::select! {
            () = slot.stop.cancelled() => {}
            () = tokio::time::sleep(Duration::from_millis(100)) => {}
        }
    };
    // Also what it started itself, except when a left command ended on its own.
    if !left || matches!(end, End::Stopped) {
        group.end();
        let _ = group.child.wait().await;
    }
    end
}

/// Reads at a place without moving where the command writes next.
#[cfg(unix)]
fn read_at(file: &File, buffer: &mut [u8], at: u64) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buffer, at)
}
#[cfg(windows)]
fn read_at(file: &File, buffer: &mut [u8], at: u64) -> std::io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buffer, at)
}

/// The last of what it wrote.
pub(super) fn tail(output: &File) -> String {
    let mut at = output.metadata().map_or(0, |of| of.len()).saturating_sub(TOLD);
    let mut kept = vec![0; TOLD as usize];
    let mut filled = 0;
    while filled < kept.len() {
        match read_at(output, &mut kept[filled..], at) {
            Ok(0) | Err(_) => break,
            Ok(read) => (filled, at) = (filled + read, at + read as u64),
        }
    }
    workspace_core::defense::scrub_secrets(&String::from_utf8_lossy(&kept[..filled])).redacted_text
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sleeping(folder: &Path) -> Spec {
        Spec {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), "sleep 30".into()],
            folder: folder.into(),
            env: vec![("PATH", "/usr/bin:/bin".into())],
            rules: None,
            logs: folder.into(),
        }
    }

    #[tokio::test]
    async fn a_command_ends_at_its_time_limit_unless_it_was_left_running() {
        let folder = tempfile::tempdir().unwrap();
        let slot = reserve("limit").unwrap();
        let mut started = start(&sleeping(folder.path())).unwrap();
        let end = watch(&mut started, &slot, Duration::from_millis(200)).await;
        assert_eq!(end.status(), "timed out");

        let slot = reserve("limit").unwrap();
        let mut started = start(&sleeping(folder.path())).unwrap();
        assert!(leave(&slot.key));
        let kept = tokio::time::timeout(Duration::from_millis(600), watch(&mut started, &slot, Duration::ZERO)).await;
        assert!(kept.is_err(), "a command left running has no time limit");
    }

    #[test]
    fn with_on_device_only_a_command_may_only_reach_this_computer() {
        let rules = |offline| Rules { home: "/h".into(), closed: vec![], own: "/o".into(), offline };
        let said = |offline| profile(&rules(offline), Path::new("/p"), Path::new("/t"), Path::new("/bin/sh"));
        let (shut, open) = (said(true), said(false));
        assert!(shut.contains("(deny network-outbound)(deny mach-lookup"), "{shut}");
        assert!(shut.contains("(remote ip \"localhost:*\")") && !shut.contains("mDNSResponder"), "{shut}");
        assert!(open.contains("mDNSResponder") && !open.contains("(deny network-outbound)"), "{open}");
    }

    #[test]
    fn at_most_three_run_at_once() {
        let held: Vec<Slot> = (0..3).map(|_| reserve("three").unwrap()).collect();
        assert_eq!(reserve("three").err().map(|e| e.status), Some(409));
        drop(held);
        assert!(reserve("three").is_ok());
    }

    /// A home folder made for the test, so that nothing of the person's own is involved.
    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn a_command_writes_and_reads_only_where_it_was_let_in() {
        let base = tempfile::tempdir().unwrap();
        let base = base.path().canonicalize().unwrap();
        let (home, data) = (base.join("home"), base.join("data"));
        let (project, own) = (home.join("project"), data.join("agent-folders/one"));
        for folder in [&project, &own, &home.join(".ssh"), &home.join(".cargo/bin")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::create_dir_all(project.join(".git/hooks")).unwrap();
        for (file, text) in [("home/.ssh/key", "SECRET-KEY"), ("home/notes", "SECRET-NOTES"), ("data/w.sqlite", "SECRET-DATA")] {
            std::fs::write(base.join(file), text).unwrap();
        }
        std::fs::write(home.join(".cargo/bin/tool"), "TOOLCHAIN").unwrap();
        let web = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = web.local_addr().unwrap().port();
        guard_port(port);
        let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let socket = base.join("s");
        let _outward = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let script = r#"
            try() { if sh -c "$2" >/dev/null 2>&1; then echo "$1 yes"; else echo "$1 no"; fi; }
            try own-folder "echo x > made && cat made"
            try temporary 'echo x > "$TMPDIR/x"'
            try agent-folder "echo x > $B/data/agent-folders/one/x"
            try toolchain "cat $B/home/.cargo/bin/tool"
            try beside "echo x > $B/beside"
            try home-file "echo x > $B/home/new"
            try ssh-key "cat $B/home/.ssh/key"
            try home-read "cat $B/home/notes"
            try other-name "cat /System/Volumes/Data$B/home/notes"
            try data "cat $B/data/w.sqlite"
            try hook "echo x > .git/hooks/pre-commit"
            try git-config "echo x > .git/config"
            try git-config-case "echo x > .GIT/Config"
            try move-git "mv .git moved"
            try editor "mkdir .vscode"
            try envrc "echo x > .envrc"
            try move-project "mv $B/home/project $B/home/elsewhere"
            try swap-own "rm -r $B/data/agent-folders/one && ln -s $B/home $B/data/agent-folders/one"
            try move-own "mv $B/data/agent-folders/one \"$TMPDIR/moved\""
            try to-mercury "bash -c 'exec 3<>/dev/tcp/127.0.0.1/$PORT'"
            try to-mercury-any "bash -c 'exec 3<>/dev/tcp/0.0.0.0/$PORT'"
            try socket "python3 -c \"import socket; socket.socket(socket.AF_UNIX).connect('$B/s')\""
            try errors "echo x > /dev/stderr"
            try python "python3 -c 'print(1)'"
            try other-port "bash -c 'exec 3<>/dev/tcp/127.0.0.1/$OPEN'"
        "#;
        let spec = Spec {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            folder: project.clone(),
            env: vec![("PATH", "/usr/bin:/bin".into()), ("B", base.clone().into()), ("PORT", port.to_string().into()),
                ("OPEN", other.local_addr().unwrap().port().to_string().into())],
            rules: Some(Rules { home: home.clone(), closed: vec![data.clone()], own: own.clone(), offline: false }),
            logs: data.join("command-logs"),
        };
        let slot = reserve("sandbox").unwrap();
        let mut started = start(&spec).unwrap();
        let end = watch(&mut started, &slot, Duration::from_secs(60)).await;
        let said = tail(&started.output);
        assert_eq!(end.status(), "finished", "{said}");
        let may = ["own-folder", "temporary", "agent-folder", "toolchain", "errors", "python", "other-port"];
        let may_not = [
            "beside", "home-file", "ssh-key", "home-read", "other-name", "data", "hook", "git-config",
            "git-config-case", "move-git", "editor", "envrc", "move-project", "swap-own", "move-own", "to-mercury",
            "to-mercury-any", "socket",
        ];
        for name in may {
            assert!(said.lines().any(|line| line == format!("{name} yes")), "{name}: {said}");
        }
        for name in may_not {
            assert!(said.lines().any(|line| line == format!("{name} no")), "{name}: {said}");
        }
        assert!(own.symlink_metadata().unwrap().is_dir(), "the agent's folder is still itself");
        assert!(std::fs::read_dir(data.join("command-logs")).unwrap().next().is_none(), "the output has no name");
    }
}
