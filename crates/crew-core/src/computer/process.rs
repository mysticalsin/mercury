//! Commands that are running. At most three at once. Each is its own process group, ended by Stop,
//! by its time limit and when Mercury quits, unless the person chose to leave it running.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use agent_engine::cli::Group;
use tokio_util::sync::CancellationToken;

use crate::{Error, Result, require};

pub(super) const LIMIT: Duration = Duration::from_secs(60 * 60);
const MOST: usize = 3;
/// A command that writes more than this is stopped, so that it never fills the disk unwatched.
const LOUDEST: u64 = 20_000_000;
const TOLD: u64 = 8_000;

pub(super) struct Spec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub folder: PathBuf,
    pub env: Vec<(&'static str, OsString)>,
    /// What a Mac enforces while it runs.
    pub profile: Option<String>,
    /// Where its output is collected.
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

/// A Mac's own sandbox: no reading or writing of what is closed to agents, no Keychain, and no
/// asking another app to do it instead.
pub(super) fn profile(closed: &[PathBuf], own: &Path) -> String {
    let text = |path: &Path| {
        let escaped = path.display().to_string().replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    };
    let subpath = |path: &Path| format!(" (subpath {})", text(path));
    let closed: String = closed.iter().map(|path| subpath(path)).collect();
    // Programs look up every folder on the way to the agent's own. Looking one up reveals no contents.
    let way: String = own.ancestors().skip(1).map(|path| format!(" (literal {})", text(path))).collect();
    let never: String = NEVER.iter().map(|program| format!(" (literal \"{program}\")")).collect();
    format!(
        "(version 1)(allow default)(deny appleevent-send)(deny lsopen)(deny process-exec{never})\
         (deny mach-lookup (global-name \"com.apple.SecurityServer\"))\
         (deny file-read* file-write*{closed})(allow file-read* file-write*{})(allow file-read-metadata{way})",
        subpath(own)
    )
}

pub(super) fn start(spec: &Spec, key: &str) -> Result<(Group, PathBuf)> {
    let failed = |error: std::io::Error| Error::new(422, format!("The command could not be started: {error}"));
    let log = spec.logs.join(format!(".output-{key}"));
    let out = std::fs::File::create(&log).map_err(failed)?;
    let errors = out.try_clone().map_err(failed)?;
    let mut command = match spec.profile.as_ref().filter(|_| cfg!(target_os = "macos")) {
        Some(profile) => {
            let mut command = tokio::process::Command::new("/usr/bin/sandbox-exec");
            command.arg("-p").arg(profile).arg(&spec.program);
            command
        }
        None => tokio::process::Command::new(&spec.program),
    };
    command
        .args(&spec.args)
        .env_clear()
        .envs(spec.env.iter().map(|(name, value)| (name, value)))
        .current_dir(&spec.folder)
        .stdin(Stdio::null())
        // A file, not a pipe: a command left running must not break when Mercury is gone.
        .stdout(out)
        .stderr(errors);
    Ok((Group::spawn(&mut command).map_err(failed)?, log))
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
pub(super) async fn watch(mut group: Group, slot: &Slot, log: &Path, limit: Duration) -> End {
    let deadline = Instant::now() + limit;
    let mut left = false;
    let end = loop {
        if !left && slot.leave.load(Ordering::SeqCst) {
            group.release();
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
        if !left && std::fs::metadata(log).is_ok_and(|of| of.len() > LOUDEST) {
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

/// The last of what it wrote.
pub(super) fn tail(log: &Path) -> String {
    let read = || {
        let mut file = std::fs::File::open(log)?;
        let length = file.metadata()?.len();
        file.seek(SeekFrom::Start(length.saturating_sub(TOLD)))?;
        let mut kept = Vec::new();
        file.take(TOLD).read_to_end(&mut kept)?;
        std::io::Result::Ok(String::from_utf8_lossy(&kept).into_owned())
    };
    workspace_core::defense::scrub_secrets(&read().unwrap_or_default()).redacted_text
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
            profile: None,
            logs: folder.into(),
        }
    }

    #[tokio::test]
    async fn a_command_ends_at_its_time_limit_unless_it_was_left_running() {
        let folder = tempfile::tempdir().unwrap();
        let slot = reserve("limit").unwrap();
        let (group, log) = start(&sleeping(folder.path()), &slot.key).unwrap();
        let end = watch(group, &slot, &log, Duration::from_millis(200)).await;
        assert_eq!(end.status(), "timed out");

        let slot = reserve("limit").unwrap();
        let (group, log) = start(&sleeping(folder.path()), &slot.key).unwrap();
        assert!(leave(&slot.key));
        let kept = tokio::time::timeout(Duration::from_millis(600), watch(group, &slot, &log, Duration::ZERO)).await;
        assert!(kept.is_err(), "a command left running has no time limit");
    }

    #[test]
    fn at_most_three_run_at_once() {
        let held: Vec<Slot> = (0..3).map(|_| reserve("three").unwrap()).collect();
        assert_eq!(reserve("three").err().map(|e| e.status), Some(409));
        drop(held);
        assert!(reserve("three").is_ok());
    }
}
