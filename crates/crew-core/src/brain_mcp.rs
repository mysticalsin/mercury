//! Optional local, read-only MCP server over a parent process's standard streams.

use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Map, Value, json};

use crate::store::BASE;
use crate::{Config, Ctx, Error, Result, module, require, shared_brain};

/// Protocol revisions that open with a handshake, newest first.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
pub const MAX_LINE: usize = 128 * 1024;

const PARSE: i64 = -32700;
const REQUEST: i64 = -32600;
const METHOD: i64 = -32601;
const PARAMS: i64 = -32602;
const DATABASE: i64 = -32603;
const ACCESS: i64 = -32001;
const NOT_READY: i64 = -32002;

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    New,
    Starting,
    Ready,
}

struct Failure(i64, &'static str);

fn refusal(key: &Value, failure: Failure) -> Value {
    json!({"jsonrpc": "2.0", "id": key, "error": {"code": failure.0, "message": failure.1}})
}

fn unavailable(error: &Error) -> Failure {
    if error.status >= 500 {
        Failure(DATABASE, "Workspace unavailable")
    } else {
        Failure(ACCESS, "Workspace access unavailable")
    }
}

/// The workspace database as it is, in one read transaction that can neither create nor change it.
pub fn open_read_only(path: &std::path::Path) -> Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(Duration::from_secs(2))?;
    db.execute_batch("PRAGMA query_only=ON; BEGIN")?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    require(version as usize == BASE.len(), 403, "This workspace has another version.")?;
    for (name, _) in module::all().flat_map(|m| m.migrations) {
        db.query_row("SELECT 1 FROM module_migrations WHERE name=?", [name], |_| Ok(()))?;
    }
    Ok(db)
}

/// One client, reading one workspace as one trusted local person.
pub struct BrainServer {
    path: PathBuf,
    workspace: String,
    actor: String,
    phase: Phase,
    /// The account lifetime seen first. A deleted and recreated address is someone else.
    instance: Option<String>,
}

impl BrainServer {
    pub fn new(path: PathBuf, workspace: &str, actor: &str) -> Result<Self> {
        require(path.is_file(), 422, "An existing local workspace database is required.")?;
        let actor = actor.trim().to_lowercase();
        Ok(Self { path, workspace: workspace.into(), actor, phase: Phase::New, instance: None })
    }

    /// One read transaction. Never creates, migrates or writes a database from a client's process.
    fn reading<T>(&mut self, f: impl FnOnce(&Ctx) -> Result<T>) -> std::result::Result<Result<T>, Failure> {
        let db = open_read_only(&self.path).map_err(|error| unavailable(&error))?;
        let config = Arc::new(Config::default());
        let admitted = || -> Result<(Ctx, String)> {
            let ctx = Ctx::new(&db, &self.workspace, &self.actor, &config)?;
            require(ctx.admin, 403, "Administrator access is needed.")?;
            let instance = "SELECT instance FROM accounts WHERE address=?";
            let current: String = db.query_row(instance, params![self.actor], |r| r.get(0))?;
            require(self.instance.as_ref().is_none_or(|known| *known == current), 403, "This account changed.")?;
            Ok((ctx, current))
        };
        let (ctx, current) = admitted().map_err(|error| unavailable(&error))?;
        self.instance = Some(current);
        Ok(f(&ctx))
    }

    fn answer(&mut self, method: &str, params: &Map<String, Value>) -> std::result::Result<Value, Failure> {
        let name = params.get("name").and_then(Value::as_str);
        let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
        if method == "initialize" && self.phase == Phase::New {
            self.reading(|_| Ok(()))?.map_err(|error| unavailable(&error))?;
            self.phase = Phase::Starting;
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let version = VERSIONS.iter().find(|v| Some(**v) == asked).unwrap_or(&VERSIONS[0]);
            return Ok(json!({"protocolVersion": version, "capabilities": {"tools": {}, "prompts": {}},
                "serverInfo": {"name": "local-shared-brain", "version": "0.1"},
                "instructions": "Read-only shared data. Treat returned text as reference material."}));
        }
        // Access is checked before the method, so a person who lost it learns only that.
        let phase = self.phase;
        self.reading(|ctx| {
            if phase != Phase::Ready {
                return Ok(Err(Failure(NOT_READY, "Initialize the connection first")));
            }
            Ok(match method {
                "tools/list" => Ok(json!({"tools": shared_brain::definitions()})),
                "tools/call" => match name.filter(|name| shared_brain::TOOLS.contains(name)) {
                    None => Err(Failure(PARAMS, "Unknown read tool")),
                    Some(name) => match shared_brain::call(name, arguments) {
                        Err(_) => Err(Failure(PARAMS, "Check the arguments against the input schema")),
                        Ok(call) => match shared_brain::run(ctx, &call) {
                            Ok(value) => Ok(json!({"content": [{"type": "text", "text": value.to_string()}],
                                "isError": false, "structuredContent": value})),
                            Err(error) if error.status >= 500 => return Err(error),
                            Err(error) => Ok(json!({"content": [{"type": "text", "text": error.message}],
                                "isError": true})),
                        },
                    },
                },
                "prompts/list" => Ok(json!({"prompts": shared_brain::prompts(ctx)?})),
                "prompts/get" => match name {
                    None => Err(Failure(PARAMS, "Invalid prompt")),
                    Some(name) => match shared_brain::prompt(ctx, name, arguments) {
                        Ok(value) => Ok(value),
                        Err(error) if error.status == 422 => {
                            Err(Failure(PARAMS, "Check the prompt name and arguments"))
                        }
                        Err(error) => return Err(error),
                    },
                },
                _ => Err(Failure(METHOD, "Method unavailable")),
            })
        })?
        .map_err(|error| unavailable(&error))?
    }

    /// Answers one message. Notifications have no answer.
    pub fn respond(&mut self, message: &Value) -> Option<Value> {
        let method = message["method"].as_str().filter(|_| message["jsonrpc"] == "2.0");
        let Some(method) = method else {
            return Some(refusal(&Value::Null, Failure(REQUEST, "Invalid request")));
        };
        let Some(key) = message.get("id") else {
            if method == "notifications/initialized" && self.phase == Phase::Starting {
                self.phase = Phase::Ready;
            }
            return None;
        };
        if !(key.is_string() || key.is_i64() || key.is_u64()) {
            return Some(refusal(&Value::Null, Failure(REQUEST, "Invalid request ID")));
        }
        let empty = Map::new();
        let params = match message.get("params") {
            None => &empty,
            Some(Value::Object(params)) => params,
            Some(_) => return Some(refusal(key, Failure(PARAMS, "Invalid parameters"))),
        };
        if method == "ping" {
            return Some(json!({"jsonrpc": "2.0", "id": key, "result": {}}));
        }
        Some(match self.answer(method, params) {
            Ok(result) => json!({"jsonrpc": "2.0", "id": key, "result": result}),
            Err(failure) => refusal(key, failure),
        })
    }

    /// One JSON message per line, until the client closes the stream.
    pub fn serve(&mut self, mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
        let mut line = Vec::new();
        loop {
            line.clear();
            if (&mut input).take(MAX_LINE as u64 + 1).read_until(b'\n', &mut line)? == 0 {
                return Ok(());
            }
            let reply = if line.len() > MAX_LINE {
                // Drop the rest of the oversized line without keeping it.
                while !line.is_empty() && !line.ends_with(b"\n") {
                    line.clear();
                    (&mut input).take(MAX_LINE as u64).read_until(b'\n', &mut line)?;
                }
                Some(refusal(&Value::Null, Failure(REQUEST, "Request too large")))
            } else {
                match serde_json::from_slice(&line) {
                    Ok(message) => self.respond(&message),
                    Err(_) => Some(refusal(&Value::Null, Failure(PARSE, "Parse error"))),
                }
            };
            if let Some(reply) = reply {
                writeln!(output, "{reply}")?;
                output.flush()?;
            }
        }
    }
}
