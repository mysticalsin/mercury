//! A server that runs as a program on this computer and speaks JSON lines.

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio as Pipe;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_engine::cli::{Group, search_path};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::sync::oneshot;

use super::{Era, Outcome, message, note, outcome, reply_to};
use crate::error::{Error, Result, refuse};

/// Settings a program may see. Everything else in Mercury's environment stays private.
const INHERITED: [&str; 9] = [
    "HOME", "USER", "LOGNAME", "SHELL", "LANG", "LC_ALL", "TMPDIR", "TERM", "TZ",
];
/// A Mac app starts with a short PATH that misses the usual places for `npx` and `uvx`, so the places where
/// package managers install are added.
fn places() -> OsString {
    let system = ["/usr/sbin", "/sbin"].map(PathBuf::from);
    std::env::join_paths(search_path().into_iter().chain(system)).unwrap_or_default()
}

/// Started directly. No shell ever sees it, so quotes, pipes and variables have no meaning.
#[derive(Clone, Debug, Default)]
pub struct Command {
    pub program: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

/// Emptied to close the program's input.
type Input = Arc<tokio::sync::Mutex<Option<ChildStdin>>>;
type Waiting = Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>;

struct Running {
    /// Ends the program and its helpers when dropped.
    group: Box<Group>,
    input: Input,
    waiting: Waiting,
    ended: Arc<AtomicBool>,
}

pub struct Stdio {
    command: Command,
    host: String,
    running: tokio::sync::Mutex<Option<Running>>,
    next: AtomicU64,
    /// Set by `stop`. Whoever still holds this client may not start the program again.
    closed: AtomicBool,
    /// Longest line it may send.
    limit: usize,
}

impl Stdio {
    pub fn new(command: Command, limit: usize) -> Self {
        let host = Path::new(&command.program).file_name().map_or_else(
            || command.program.clone(),
            |n| n.to_string_lossy().into_owned(),
        );
        Self {
            command,
            host,
            running: tokio::sync::Mutex::default(),
            next: AtomicU64::new(1),
            closed: AtomicBool::new(false),
            limit,
        }
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    /// Starts the program unless it runs. True when it is a new process.
    pub async fn start(&self) -> Result<bool> {
        let mut running = self.running.lock().await;
        if self.closed.load(Ordering::Acquire) {
            return Err(self.stopped());
        }
        if running
            .as_ref()
            .is_some_and(|r| !r.ended.load(Ordering::Acquire))
        {
            return Ok(false);
        }
        *running = None;
        let kept = INHERITED
            .iter()
            .filter_map(|k| Some((*k, std::env::var(k).ok()?)));
        if let Err(why) = guard::policy::never_on_a_server("Running programs") {
            return refuse(why.message);
        }
        let mut command = tokio::process::Command::new(&self.command.program);
        command
            .args(&self.command.args)
            .env_clear()
            .env("PATH", places())
            .envs(kept)
            .envs(&self.command.env)
            .stdin(Pipe::piped())
            .stdout(Pipe::piped())
            .stderr(Pipe::null());
        let mut group = Group::spawn(&mut command).map_err(|e| {
            Error::Refused(format!(
                "{} could not be started: {}.",
                self.host,
                reason(&e)
            ))
        })?;
        let child = &mut group.child;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return refuse(format!("{} could not be started.", self.host));
        };
        let input = Arc::new(tokio::sync::Mutex::new(Some(input)));
        let (waiting, ended) = (Waiting::default(), Arc::new(AtomicBool::new(false)));
        tokio::spawn(listen(
            output,
            input.clone(),
            waiting.clone(),
            ended.clone(),
            self.limit,
        ));
        *running = Some(Running {
            group: Box::new(group),
            input,
            waiting,
            ended,
        });
        Ok(true)
    }

    async fn line(&self) -> Result<(Input, Waiting)> {
        let running = self.running.lock().await;
        let running = running
            .as_ref()
            .filter(|r| !r.ended.load(Ordering::Acquire))
            .ok_or_else(|| self.stopped())?;
        Ok((running.input.clone(), running.waiting.clone()))
    }

    fn stopped(&self) -> Error {
        Error::Refused(format!("{} stopped before it answered.", self.host))
    }

    /// The program ended after the request was written, or while it was.
    fn gone(&self) -> Error {
        Error::Unread(self.stopped().to_string())
    }

    pub async fn send(
        &self,
        _era: &Era,
        method: &str,
        params: Value,
        time: Duration,
    ) -> Result<Outcome> {
        let (input, waiting) = self.line().await?;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tell, told) = oneshot::channel();
        waiting.lock().expect("waiting").insert(id, tell);
        write(&input, &message(id, method, params))
            .await
            .map_err(|_| self.gone())?;
        match tokio::time::timeout(time, told).await {
            Ok(Ok(value)) => Ok(outcome(0, value)),
            Ok(Err(_)) => Err(self.gone()),
            Err(_) => {
                waiting.lock().expect("waiting").remove(&id);
                if method != "initialize" {
                    let _ = write(
                        &input,
                        &note(
                            "notifications/cancelled",
                            json!({ "requestId": id, "reason": "timeout" }),
                        ),
                    )
                    .await;
                }
                Err(Error::Timeout(self.host.clone()))
            }
        }
    }

    pub async fn notify(&self, method: &str, params: Value) -> Result<()> {
        let (input, _) = self.line().await?;
        write(&input, &note(method, params))
            .await
            .map_err(|_| self.stopped())
    }

    /// Closes the input, gives the program a moment, then ends it and everything it started.
    pub async fn stop(&self, patience: Duration) {
        let taken = {
            let mut running = self.running.lock().await;
            self.closed.store(true, Ordering::Release);
            running.take()
        };
        let Some(Running {
            mut group, input, ..
        }) = taken
        else {
            return;
        };
        if !patience.is_zero() {
            // A program that reads nothing may hold the input.
            let _ = tokio::time::timeout(patience, async {
                input.lock().await.take();
                group.wait().await;
            })
            .await;
        }
        group.end();
    }
}

fn reason(error: &std::io::Error) -> &'static str {
    match error.kind() {
        std::io::ErrorKind::NotFound => "the program was not found",
        std::io::ErrorKind::PermissionDenied => "it may not be run",
        _ => "the system refused",
    }
}

async fn write(input: &Input, value: &Value) -> std::io::Result<()> {
    let mut line = value.to_string();
    line.push('\n');
    let mut input = input.lock().await;
    let input = input.as_mut().ok_or(std::io::ErrorKind::BrokenPipe)?;
    input.write_all(line.as_bytes()).await?;
    input.flush().await
}

async fn listen(
    output: ChildStdout,
    input: Input,
    waiting: Waiting,
    ended: Arc<AtomicBool>,
    limit: usize,
) {
    let mut output = BufReader::new(output);
    let mut line = Vec::new();
    while let Ok(chunk) = output.fill_buf().await {
        if chunk.is_empty() {
            break;
        }
        let cut = chunk.iter().position(|b| *b == b'\n');
        let used = cut.map_or(chunk.len(), |n| n + 1);
        line.extend_from_slice(&chunk[..used]);
        output.consume(used);
        if line.len() > limit {
            tracing::warn!("a local MCP server sent a line that is too long and was cut off");
            break;
        }
        if cut.is_none() {
            continue;
        }
        let value = serde_json::from_slice::<Value>(&line).unwrap_or_default();
        line.clear();
        if value["method"].is_string() {
            if let Some(reply) = reply_to(&value) {
                let _ = write(&input, &reply).await;
            }
        } else if let Some(id) = value["id"].as_u64()
            && let Some(tell) = waiting.lock().expect("waiting").remove(&id)
        {
            let _ = tell.send(value);
        }
    }
    ended.store(true, Ordering::Release);
    waiting.lock().expect("waiting").clear();
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn servers_installed_for_one_person_are_found() {
        let path = places();
        let found: Vec<_> = std::env::split_paths(&path).collect();
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        for place in [home.join(".local/bin"), home.join(".bun/bin"), home.join(".volta/bin")] {
            assert!(found.contains(&place), "{}", place.display());
        }
        for place in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/usr/sbin"] {
            assert!(found.contains(&PathBuf::from(place)), "{place}");
        }
    }
}
