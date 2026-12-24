//! "Try a server on this Mac": the app's own program, run as a server in a process of its own, on this
//! computer only. The child ends when the app does, because it was started with `--with-parent` and its
//! standard input is ours.

use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::net::{Ipv4Addr, TcpListener};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use local_brain_server::door;
use serde::{Deserialize, Serialize};

/// What `mercury-desktop server` runs: the same server as `local-brain server`, until it is told to
/// stop. `arguments` are those after `server`. Shows no window.
pub fn serve_command(arguments: impl Iterator<Item = OsString>) -> Result<(), String> {
    let ready = door::flags(arguments).and_then(|flags| {
        let runtime = tokio::runtime::Runtime::new().map_err(|error| format!("The server could not be started: {error}"))?;
        Ok((flags, runtime))
    });
    // The one line that whoever started this waits for.
    let (flags, runtime) = ready.inspect_err(|why| println!("{}", serde_json::json!({ "refused": why })))?;
    runtime.block_on(door::run(flags)).map_err(|error| {
        eprintln!("{error}");
        error.to_string()
    })
}

/// The ports a tried server takes, so that its address stays the same from one start to the next.
const PORTS: Range<u16> = 47300..47310;
const TEST_PORTS: Range<u16> = 47310..47320;
/// The first start makes a database, and a slow disk takes its time.
const START: Duration = Duration::from_secs(30);
const STOP: Duration = Duration::from_secs(10);
/// The server refuses to start without this key, which seals the company's secrets.
const KEY: &str = "server_try_key";

/// What the child said once it listened.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Listening {
    pub address: String,
    /// The one-time link of the first owner. None once there is an owner.
    pub link: Option<String>,
}

/// What the child is started with.
pub struct Plan {
    pub program: PathBuf,
    /// Where the tried server keeps everything. Nothing of the everyday Mercury is in it.
    pub data: PathBuf,
    /// The interface files a browser gets.
    pub ui: PathBuf,
    pub port: u16,
    pub secret: String,
    pub wait: Duration,
}

/// The tried server that runs now, if one does.
#[derive(Default)]
pub struct Trial {
    held: Mutex<Held>,
    /// Counts the starts, so that one which was stopped meanwhile knows it.
    starts: AtomicU64,
}

#[derive(Default)]
enum Held {
    #[default]
    Nothing,
    /// One is on its way. Its program is here once it is spawned, so that `stop` reaches it.
    Starting(u64, Option<Child>),
    Running(Child, Listening),
}

impl Trial {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What listens now. A child that ended by itself is forgotten.
    pub fn running(&self) -> Option<Listening> {
        let mut held = self.held();
        if let Held::Running(child, listening) = &mut *held {
            if matches!(child.try_wait(), Ok(None)) {
                return Some(listening.clone());
            }
            *held = Held::Nothing;
        }
        None
    }

    /// What listens now, without the first owner's link once somebody has joined with it.
    pub async fn look(&self) -> Option<Listening> {
        let now = self.running()?;
        if now.link.is_some()
            && owned(&now.address).await
            && let Held::Running(_, listening) = &mut *self.held()
        {
            listening.link = None;
        }
        self.running()
    }

    /// Starts the server, unless it runs. The lock is never held while waiting for it, so that
    /// `stop` can end one that is still starting.
    pub fn start(&self, plan: impl FnOnce() -> Result<Plan, String>) -> Result<Listening, String> {
        if let Some(listening) = self.running() {
            return Ok(listening);
        }
        let turn = self.starts.fetch_add(1, Ordering::Relaxed) + 1;
        {
            let mut held = self.held();
            if !matches!(*held, Held::Nothing) {
                return Err("The server is already starting.".into());
            }
            *held = Held::Starting(turn, None);
        }
        let started = self.launch(turn, plan);
        if started.is_err() {
            let mut held = self.held();
            if matches!(&*held, Held::Starting(mine, _) if *mine == turn) {
                let left = std::mem::take(&mut *held);
                drop(held);
                if let Held::Starting(_, Some(child)) = left {
                    end(child, Duration::from_secs(1));
                }
            }
        }
        started
    }

    fn launch(&self, turn: u64, plan: impl FnOnce() -> Result<Plan, String>) -> Result<Listening, String> {
        const STOPPED: &str = "The server was stopped before it was ready.";
        let plan = plan()?;
        let first = {
            let mut held = self.held();
            let Held::Starting(mine, slot) = &mut *held else { return Err(STOPPED.into()) };
            if *mine != turn {
                return Err(STOPPED.into());
            }
            let (child, first) = spawn(&plan)?;
            *slot = Some(child);
            first
        };
        let said = first.recv_timeout(plan.wait);
        let mut held = self.held();
        if !matches!(&*held, Held::Starting(mine, _) if *mine == turn) {
            return Err(STOPPED.into());
        }
        let listening = match said {
            Ok(Some(line)) => read(&line)?,
            Ok(None) | Err(RecvTimeoutError::Disconnected) => return Err("The server ended before it was ready.".into()),
            Err(RecvTimeoutError::Timeout) => return Err("The server did not get ready in time, so it was stopped.".into()),
        };
        if let Held::Starting(_, Some(child)) = std::mem::take(&mut *held) {
            *held = Held::Running(child, listening.clone());
        }
        Ok(listening)
    }

    /// Ends it as the server ends itself: its standard input closes. Only one that does not listen
    /// to that is killed, and one still starting is given no more than a moment.
    pub fn stop(&self) {
        let taken = std::mem::take(&mut *self.held());
        match taken {
            Held::Running(child, _) => end(child, STOP),
            Held::Starting(_, Some(child)) => end(child, Duration::from_secs(1)),
            Held::Starting(_, None) | Held::Nothing => {}
        }
    }
}

/// Whether somebody has joined the server at this address. False when it does not say.
async fn owned(address: &str) -> bool {
    #[derive(Deserialize)]
    struct Server {
        owned: bool,
    }
    let Ok(client) = guard::net::client_builder().no_proxy().timeout(Duration::from_secs(2)).build() else {
        return false;
    };
    let Ok(answer) = client.get(format!("{address}/api/server")).send().await else { return false };
    let Ok(body) = answer.bytes().await else { return false };
    serde_json::from_slice::<Server>(&body).is_ok_and(|server| server.owned)
}

fn end(mut child: Child, patience: Duration) {
    drop(child.stdin.take());
    let since = Instant::now();
    while matches!(child.try_wait(), Ok(None)) {
        if since.elapsed() >= patience {
            tracing::warn!("the tried server did not stop in time and was ended");
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.wait();
}

/// The child and, later, the first line it prints.
fn spawn(plan: &Plan) -> Result<(Child, Receiver<Option<String>>), String> {
    std::fs::create_dir_all(&plan.data).map_err(|error| format!("Mercury can’t make {}: {error}", plan.data.display()))?;
    let mut child = Command::new(&plan.program)
        .arg("server")
        .arg("--data")
        .arg(&plan.data)
        .args(["--public-url", &format!("http://localhost:{}", plan.port)])
        .args(["--port", &plan.port.to_string()])
        .arg("--ui-dir")
        .arg(&plan.ui)
        .arg("--with-parent")
        .env("MERCURY_SECRET_KEY", &plan.secret)
        // State of its own, so it never reads or writes what belongs to this app.
        .env("MERCURY_STATE_DIR", plan.data.join("own-state"))
        .env_remove("MERCURY_VAULT")
        .env_remove("RAIN_LOCAL_BRAIN_VAULT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| format!("The server could not be started: {error}"))?;
    let Some(output) = child.stdout.take() else {
        end(child, Duration::ZERO);
        return Err("The server could not be started.".into());
    };
    let (said, first) = channel();
    std::thread::spawn(move || {
        let mut lines = BufReader::new(output).lines();
        let _ = said.send(lines.next().and_then(Result::ok));
        // Read on, so that a full pipe can never stop the server.
        lines.map_while(Result::ok).for_each(drop);
    });
    Ok((child, first))
}

/// The one line the server prints: where it listens, or why it refuses.
fn read(line: &str) -> Result<Listening, String> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Said {
        Refused { refused: String },
        Listening(Listening),
    }
    match serde_json::from_str(line) {
        Ok(Said::Listening(listening)) => Ok(listening),
        Ok(Said::Refused { refused }) => Err(refused),
        Err(_) => Err("The server said something Mercury could not read.".into()),
    }
}

/// The first free port of the usual ones, else any.
fn port(test_copy: bool) -> Result<u16, String> {
    let ports = if test_copy { TEST_PORTS } else { PORTS };
    let free = |port| TcpListener::bind((Ipv4Addr::LOCALHOST, port)).ok()?.local_addr().ok();
    ports.into_iter().chain([0]).find_map(free).map(|address| address.port()).ok_or_else(|| "No port is free.".into())
}

/// The same key at every start, kept in the Keychain. Only its reference is on disk.
fn secret(state: &Path) -> Result<String, String> {
    let file = state.join("server-try.key");
    if let Ok(sealed) = std::fs::read_to_string(&file) {
        return guard::secrets::open_secret(state, KEY, sealed.trim());
    }
    let key = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let sealed = guard::secrets::seal_secret(state, KEY, &key)?;
    std::fs::create_dir_all(state)
        .and_then(|()| std::fs::write(&file, sealed))
        .map_err(|error| format!("Mercury can’t write {}: {error}", file.display()))?;
    Ok(key)
}

/// What this app starts: itself, beside its own state folder, with the interface it carries.
pub fn plan(ui: PathBuf, test_copy: bool) -> Result<Plan, String> {
    let state = workspace_core::state::base_dir();
    Ok(Plan {
        program: std::env::current_exe().map_err(|error| error.to_string())?,
        data: state.join("server-try"),
        ui,
        port: port(test_copy)?,
        secret: secret(&state)?,
        wait: START,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::{Read, Write};
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// A small program in the server's place. `body` runs after it noted how it was started.
    fn stand_in(dir: &Path, body: &str) -> Plan {
        let program = dir.join("stand-in");
        let note = dir.join("started");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" \"$MERCURY_SECRET_KEY\" \"$MERCURY_STATE_DIR\" >> '{}'\n{body}\n",
            note.display()
        );
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        Plan {
            program,
            data: dir.join("data"),
            ui: dir.join("ui"),
            port: 47399,
            secret: "k".repeat(64),
            wait: Duration::from_secs(20),
        }
    }

    const READY: &str = r#"echo '{"address":"http://localhost:47399","link":"http://localhost:47399/join#abc"}'"#;

    #[test]
    fn it_starts_once_says_where_it_listens_and_stops_by_closing_its_input() {
        let dir = tempfile::tempdir().unwrap();
        let ended = dir.path().join("ended");
        let body = format!("{READY}\ncat > /dev/null\necho clean > '{}'", ended.display());
        let trial = Trial::default();
        assert_eq!(trial.running(), None);
        let listening = trial.start(|| Ok(stand_in(dir.path(), &body))).unwrap();
        assert_eq!(listening.link.as_deref(), Some("http://localhost:47399/join#abc"));
        assert_eq!(trial.running(), Some(listening.clone()));
        assert_eq!(trial.start(|| panic!("a second server")).unwrap(), listening);

        let note = std::fs::read_to_string(dir.path().join("started")).unwrap();
        let arguments: Vec<_> = note.lines().collect();
        let data = dir.path().join("data");
        assert_eq!(arguments[..3], ["server", "--data", data.to_str().unwrap()]);
        assert_eq!(arguments[3..7], ["--public-url", "http://localhost:47399", "--port", "47399"]);
        assert_eq!(arguments[7..10], ["--ui-dir", dir.path().join("ui").to_str().unwrap(), "--with-parent"]);
        assert_eq!(arguments[10], "k".repeat(64));
        assert_eq!(arguments[11], data.join("own-state").to_str().unwrap());

        trial.stop();
        assert_eq!(std::fs::read_to_string(&ended).unwrap(), "clean\n", "it ended by itself, not killed");
        assert_eq!(trial.running(), None);
        trial.stop();
    }

    #[test]
    fn a_refusal_and_a_silent_end_are_told_and_leave_nothing_running() {
        let dir = tempfile::tempdir().unwrap();
        let trial = Trial::default();
        let refused = stand_in(dir.path(), r#"echo '{"refused":"Another copy already holds the data folder."}'; exit 2"#);
        assert_eq!(trial.start(|| Ok(refused)).unwrap_err(), "Another copy already holds the data folder.");
        let silent = stand_in(dir.path(), "exit 0");
        assert!(trial.start(|| Ok(silent)).unwrap_err().contains("ended before it was ready"));
        let stuck = Plan { wait: Duration::from_millis(200), ..stand_in(dir.path(), "cat > /dev/null") };
        assert!(trial.start(|| Ok(stuck)).unwrap_err().contains("in time"));
        assert_eq!(trial.running(), None);
    }

    #[test]
    fn a_server_that_ends_by_itself_is_not_shown_as_running() {
        let dir = tempfile::tempdir().unwrap();
        let trial = Trial::default();
        trial.start(|| Ok(stand_in(dir.path(), &format!("{READY}\nexit 0")))).unwrap();
        let since = Instant::now();
        while trial.running().is_some() {
            assert!(since.elapsed() < Duration::from_secs(20), "it never noticed");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_server_still_starting_is_stopped_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let trial = Trial::default();
        let silent = stand_in(dir.path(), "cat > /dev/null");
        std::thread::scope(|scope| {
            let starting = scope.spawn(|| trial.start(|| Ok(silent)));
            let since = Instant::now();
            while !dir.path().join("started").exists() {
                assert!(since.elapsed() < Duration::from_secs(20), "it never started");
                std::thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(trial.running(), None);
            let asked = Instant::now();
            trial.stop();
            assert!(asked.elapsed() < Duration::from_secs(5), "quitting waited for the start");
            assert!(starting.join().unwrap().is_err());
        });
        assert_eq!(trial.running(), None);
    }

    #[test]
    fn the_first_owners_link_is_dropped_once_somebody_has_joined() {
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = server.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for (turn, stream) in server.incoming().enumerate() {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 2048]);
                let body = format!(r#"{{"name":"Mercury","owned":{}}}"#, turn > 0);
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let trial = Trial::default();
        let ready = format!(
            "echo '{{\"address\":\"http://localhost:{port}\",\"link\":\"http://localhost:{port}/join#abc\"}}'\ncat > /dev/null"
        );
        trial.start(|| Ok(stand_in(dir.path(), &ready))).unwrap();
        let unowned = tauri::async_runtime::block_on(trial.look()).unwrap();
        assert!(unowned.link.is_some());
        let joined = tauri::async_runtime::block_on(trial.look()).unwrap();
        assert_eq!(joined.link, None);
        assert_eq!(trial.running(), Some(joined));
        trial.stop();
    }

    #[test]
    fn a_tried_server_keeps_to_its_own_ports() {
        assert!(!PORTS.contains(&TEST_PORTS.start));
        assert_ne!(port(false).unwrap(), 0);
    }
}
