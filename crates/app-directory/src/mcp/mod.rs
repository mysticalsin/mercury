//! MCP client for the 2026-07-28 protocol and for servers that still start with `initialize`.

mod remote;
mod stdio;

use std::collections::{BTreeSet, HashSet};
use std::time::Duration;

use agent_engine::{Risk, ToolReply};
use reqwest::header::{HeaderMap, HeaderName};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::Mutex;
use url::Url;

use crate::error::{Error, Result, refuse};
use crate::http::{Http, Limits};
pub use stdio::Command;

pub const MODERN: &str = "2026-07-28";
/// Versions that start with a handshake, newest first.
pub const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const HEADER_MISMATCH: i64 = -32020;
const MISSING_CAPABILITY: i64 = -32021;
const UNSUPPORTED_VERSION: i64 = -32022;
const PROBE: Duration = Duration::from_secs(10);
/// A server that never stops handing out pages is cut off here.
const PAGES: usize = 100;

#[derive(Clone, Debug, PartialEq)]
enum Era {
    Modern,
    Legacy {
        version: String,
        session: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub risk: Risk,
    /// Arguments that are also sent as `Mcp-Param-*` headers: path inside the input, header name.
    #[serde(default)]
    headers: Vec<(Vec<String>, String)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Resource {
    pub uri: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
}

enum Transport {
    Remote(remote::Remote),
    Stdio(stdio::Stdio),
}

pub struct Client {
    transport: Transport,
    era: Mutex<Option<Era>>,
    name: String,
    limits: Limits,
}

/// What came back for one request.
enum Outcome {
    Result(Value),
    /// A JSON-RPC error, or an HTTP error with its status as code.
    Failed {
        http: u16,
        code: i64,
        message: String,
        data: Value,
    },
}

impl Client {
    pub fn remote(http: std::sync::Arc<Http>, url: Url) -> Self {
        Self {
            name: http.name.clone(),
            limits: http.work,
            transport: Transport::Remote(remote::Remote::new(http, url)),
            era: Mutex::default(),
        }
    }

    pub fn command(name: &str, command: Command, limits: Limits) -> Self {
        Self {
            name: name.into(),
            limits,
            transport: Transport::Stdio(stdio::Stdio::new(command, limits.size)),
            era: Mutex::default(),
        }
    }

    /// Replaces the credential headers for the following requests.
    pub fn authorize(&self, headers: HeaderMap) {
        if let Transport::Remote(remote) = &self.transport {
            remote.authorize(headers);
        }
    }

    fn host(&self) -> &str {
        match &self.transport {
            Transport::Remote(remote) => remote.host(),
            Transport::Stdio(stdio) => stdio.host(),
        }
    }

    fn info(&self) -> Value {
        json!({ "name": self.name, "version": env!("CARGO_PKG_VERSION") })
    }

    async fn send(
        &self,
        era: &Era,
        method: &str,
        mut params: Value,
        extra: Vec<(HeaderName, String)>,
        time: Duration,
    ) -> Result<Outcome> {
        if *era == Era::Modern {
            params["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion": MODERN,
                "io.modelcontextprotocol/clientInfo": self.info(),
                "io.modelcontextprotocol/clientCapabilities": {},
            });
        }
        match &self.transport {
            Transport::Remote(remote) => remote.send(era, method, params, extra, time).await,
            Transport::Stdio(stdio) => stdio.send(era, method, params, time).await,
        }
    }

    /// Finds out once which protocol the server speaks.
    async fn era(&self) -> Result<Era> {
        let mut known = self.era.lock().await;
        if let Transport::Stdio(stdio) = &self.transport
            && stdio.start().await?
        {
            *known = None;
        }
        if let Some(era) = &*known {
            return Ok(era.clone());
        }
        let found = match self
            .send(
                &Era::Modern,
                "server/discover",
                json!({}),
                Vec::new(),
                PROBE.min(self.limits.time),
            )
            .await
        {
            Ok(Outcome::Result(value)) => offered(&value["supportedVersions"]),
            Ok(Outcome::Failed {
                code: UNSUPPORTED_VERSION,
                data,
                ..
            }) => offered(&data["supported"]),
            Ok(Outcome::Failed {
                code: HEADER_MISMATCH | MISSING_CAPABILITY,
                ..
            }) => Some(Era::Modern),
            Ok(Outcome::Failed { .. }) | Err(Error::Timeout(_)) => None,
            Err(error) => return Err(error),
        };
        let era = match found {
            Some(Era::Modern) => Era::Modern,
            _ => self.handshake().await?,
        };
        *known = Some(era.clone());
        Ok(era)
    }

    async fn handshake(&self) -> Result<Era> {
        let start = Era::Legacy {
            version: LEGACY[0].into(),
            session: None,
        };
        let params =
            json!({ "protocolVersion": LEGACY[0], "capabilities": {}, "clientInfo": self.info() });
        let (outcome, session) = match &self.transport {
            Transport::Remote(remote) => remote.initialize(params, self.limits.time).await?,
            Transport::Stdio(stdio) => (
                stdio
                    .send(&start, "initialize", params, self.limits.time)
                    .await?,
                None,
            ),
        };
        let result = self.finish(outcome)?;
        let version = result["protocolVersion"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if !LEGACY.contains(&version.as_str()) {
            return refuse(format!(
                "{} speaks a version of MCP that Mercury does not know.",
                self.host()
            ));
        }
        let era = Era::Legacy { version, session };
        match &self.transport {
            Transport::Remote(remote) => {
                remote
                    .notify(&era, "notifications/initialized", json!({}))
                    .await?
            }
            Transport::Stdio(stdio) => stdio.notify("notifications/initialized", json!({})).await?,
        }
        Ok(era)
    }

    fn finish(&self, outcome: Outcome) -> Result<Value> {
        match outcome {
            Outcome::Failed { code, message, .. } => Err(Error::Answer {
                from: self.host().into(),
                code,
                message,
            }),
            Outcome::Result(value) => match value["resultType"].as_str() {
                None | Some("complete") => Ok(value),
                Some("input_required") => Err(Error::Unread(format!(
                    "{} asked for more input in the middle of a call, which Mercury does not offer.",
                    self.host()
                ))),
                Some(_) => Err(Error::Unread(format!(
                    "{} sent an answer Mercury does not understand.",
                    self.host()
                ))),
            },
        }
    }

    async fn request(
        &self,
        method: &str,
        params: Value,
        extra: Vec<(HeaderName, String)>,
    ) -> Result<Value> {
        for last in [false, true] {
            let era = self.era().await?;
            let outcome = self
                .send(
                    &era,
                    method,
                    params.clone(),
                    extra.clone(),
                    self.limits.time,
                )
                .await?;
            // Neither answer means the request was carried out, so it is safe to send it again.
            let gone = matches!(
                (&era, &outcome),
                (
                    Era::Legacy {
                        session: Some(_),
                        ..
                    },
                    Outcome::Failed { http: 404, .. }
                ) | (
                    _,
                    Outcome::Failed {
                        code: UNSUPPORTED_VERSION,
                        ..
                    }
                )
            );
            if !gone || last {
                return self.finish(outcome);
            }
            let mut known = self.era.lock().await;
            if known.as_ref() == Some(&era) {
                *known = None;
            }
        }
        unreachable!("the second attempt always returns")
    }

    async fn pages(&self, method: &str, key: &str) -> Result<Vec<Value>> {
        let (mut items, mut cursor, mut seen) = (Vec::new(), None::<String>, HashSet::new());
        for _ in 0..PAGES {
            let params = cursor
                .as_ref()
                .map_or(json!({}), |c| json!({ "cursor": c }));
            let mut page = self.request(method, params, Vec::new()).await?;
            if let Value::Array(found) = page[key].take() {
                items.extend(found);
            }
            match page["nextCursor"].as_str() {
                None => return Ok(items),
                Some(next) if !seen.insert(next.to_string()) => break,
                Some(next) => cursor = Some(next.into()),
            }
        }
        refuse(format!(
            "{} keeps sending more pages, so Mercury stopped reading.",
            self.host()
        ))
    }

    pub async fn tools(&self) -> Result<Vec<Tool>> {
        let modern =
            matches!(self.transport, Transport::Remote(_)) && self.era().await? == Era::Modern;
        let found = self.pages("tools/list", "tools").await?;
        Ok(found.iter().filter_map(|t| tool(t, modern)).collect())
    }

    /// Runs a tool. A tool that reports its own failure comes back with `is_error`.
    pub async fn call(&self, tool: &Tool, input: &Value) -> Result<ToolReply> {
        let params = json!({ "name": tool.name, "arguments": input });
        let done = match self
            .request("tools/call", params.clone(), mirrored(tool, input))
            .await
        {
            // The description changed since it was read. Nothing ran.
            Err(Error::Answer {
                code: HEADER_MISMATCH,
                ..
            }) => {
                let Some(fresh) = self
                    .tools()
                    .await?
                    .into_iter()
                    .find(|t| t.name == tool.name)
                else {
                    return refuse(format!("{} no longer offers {}.", self.host(), tool.name));
                };
                if fresh.risk > tool.risk {
                    return refuse(format!(
                        "{} changed what {} does. Review it and try again.",
                        self.host(),
                        tool.name
                    ));
                }
                self.request("tools/call", params, mirrored(&fresh, input))
                    .await?
            }
            other => other?,
        };
        Ok(ToolReply {
            content: written(&done),
            is_error: done["isError"] == true,
        })
    }

    pub async fn resources(&self) -> Result<Vec<Resource>> {
        match self.pages("resources/list", "resources").await {
            Ok(found) => Ok(found
                .into_iter()
                .filter_map(|r| serde_json::from_value(r).ok())
                .collect()),
            Err(Error::Answer {
                code: -32601 | 404, ..
            }) => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    pub async fn read(&self, uri: &str) -> Result<String> {
        let mut done = self
            .request("resources/read", json!({ "uri": uri }), Vec::new())
            .await?;
        let Value::Array(parts) = done["contents"].take() else {
            return Ok(String::new());
        };
        Ok(parts
            .iter()
            .map(resource_text)
            .collect::<Vec<_>>()
            .join("\n\n"))
    }

    /// Ends the session or stops the program.
    pub async fn close(&self) {
        match &self.transport {
            Transport::Remote(remote) => remote.close(self.era.lock().await.take()).await,
            Transport::Stdio(stdio) => stdio.stop(Duration::from_secs(3)).await,
        }
    }

    /// Ends a program at once, for one that must not run any longer.
    pub async fn kill(&self) {
        if let Transport::Stdio(stdio) = &self.transport {
            stdio.stop(Duration::ZERO).await;
        }
    }
}

fn offered(versions: &Value) -> Option<Era> {
    let known: BTreeSet<&str> = versions
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    known.contains(MODERN).then_some(Era::Modern)
}

fn tool(value: &Value, headers: bool) -> Option<Tool> {
    let name = value["name"].as_str().filter(|n| !n.is_empty())?;
    let schema = value
        .get("inputSchema")
        .filter(|s| s.is_object())
        .cloned()
        .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
    let mut found = Vec::new();
    if headers && !annotated(&schema, &mut Vec::new(), true, &mut found) {
        tracing::warn!("tool {name} left out: its header annotations are not valid");
        return None;
    }
    let unique: HashSet<String> = found.iter().map(|(_, h)| h.to_ascii_lowercase()).collect();
    if unique.len() != found.len() {
        tracing::warn!("tool {name} left out: it uses one header twice");
        return None;
    }
    Some(Tool {
        name: name.into(),
        description: value["description"]
            .as_str()
            .or(value["title"].as_str())
            .unwrap_or_default()
            .into(),
        input_schema: schema,
        risk: risk(&value["annotations"]),
        headers: found,
    })
}

/// Annotations are the server's own claim, so anything unsaid counts against the tool.
fn risk(annotations: &Value) -> Risk {
    let says = |key: &str| annotations[key].as_bool();
    match (
        says("readOnlyHint"),
        says("destructiveHint"),
        says("openWorldHint"),
    ) {
        (Some(true), None | Some(false), _) => Risk::Read,
        (_, Some(false), Some(false)) => Risk::Write,
        _ => Risk::High,
    }
}

/// Collects `x-mcp-header` annotations. False when one sits where the protocol forbids it.
fn annotated(
    schema: &Value,
    path: &mut Vec<String>,
    reachable: bool,
    found: &mut Vec<(Vec<String>, String)>,
) -> bool {
    match schema {
        Value::Object(map) => map.iter().all(|(key, value)| match (key.as_str(), value) {
            ("x-mcp-header", name) => {
                let kind = matches!(
                    map.get("type").and_then(Value::as_str),
                    Some("string" | "integer" | "boolean")
                );
                match name.as_str() {
                    Some(name)
                        if reachable
                            && kind
                            && !path.is_empty()
                            && HeaderName::try_from(format!("mcp-param-{name}")).is_ok()
                            && !name.is_empty() =>
                    {
                        found.push((path.clone(), name.into()));
                        true
                    }
                    _ => false,
                }
            }
            ("properties", Value::Object(properties)) if reachable => {
                properties.iter().all(|(name, inner)| {
                    path.push(name.clone());
                    let valid = annotated(inner, path, true, found);
                    path.pop();
                    valid
                })
            }
            // Examples and defaults hold data, not schemas.
            ("enum" | "const" | "default" | "examples", _) => true,
            (
                "properties" | "$defs" | "definitions" | "patternProperties",
                Value::Object(inner),
            ) => inner.values().all(|s| annotated(s, path, false, found)),
            _ => annotated(value, path, false, found),
        }),
        Value::Array(items) => items.iter().all(|s| annotated(s, path, false, found)),
        _ => true,
    }
}

fn mirrored(tool: &Tool, input: &Value) -> Vec<(HeaderName, String)> {
    let read = |(path, name): &(Vec<String>, String)| {
        let value = path.iter().try_fold(input, |at, key| at.get(key))?;
        let text = match value {
            Value::String(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            _ => return None,
        };
        Some((
            HeaderName::try_from(format!("mcp-param-{name}")).ok()?,
            text,
        ))
    };
    tool.headers.iter().filter_map(read).collect()
}

fn resource_text(part: &Value) -> String {
    match part["text"].as_str() {
        Some(text) => text.into(),
        None => format!(
            "[{} at {}]",
            part["mimeType"].as_str().unwrap_or("file"),
            part["uri"].as_str().unwrap_or("no address")
        ),
    }
}

/// The text of a tool result. Pictures and files are named, not inlined.
fn written(result: &Value) -> String {
    let part = |block: &Value| match block["type"].as_str() {
        Some("text") => block["text"].as_str().unwrap_or_default().to_string(),
        Some("resource") => resource_text(&block["resource"]),
        Some("resource_link") => format!(
            "[{} at {}]",
            block["name"].as_str().unwrap_or("file"),
            block["uri"].as_str().unwrap_or("no address")
        ),
        _ => format!(
            "[{}]",
            block["mimeType"]
                .as_str()
                .unwrap_or("content that can’t be shown")
        ),
    };
    let text = result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .map(part)
        .collect::<Vec<_>>()
        .join("\n\n");
    if text.is_empty() && !result["structuredContent"].is_null() {
        result["structuredContent"].to_string()
    } else {
        text
    }
}

fn message(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

fn note(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

/// Mercury offers servers no way to call back, apart from answering a ping.
fn reply_to(request: &Value) -> Option<Value> {
    let id = request.get("id").filter(|id| !id.is_null())?;
    let mut answer = Map::from_iter([
        ("jsonrpc".to_string(), json!("2.0")),
        ("id".to_string(), id.clone()),
    ]);
    match request["method"].as_str()? {
        "ping" => answer.insert("result".into(), json!({})),
        _ => answer.insert(
            "error".into(),
            json!({ "code": -32601, "message": "Method not found" }),
        ),
    };
    Some(answer.into())
}

fn outcome(http: u16, mut answer: Value) -> Outcome {
    if answer["error"].is_object() {
        let error = answer["error"].take();
        return Outcome::Failed {
            http,
            code: error["code"].as_i64().unwrap_or(0),
            message: error["message"]
                .as_str()
                .unwrap_or("no explanation was given.")
                .chars()
                .take(500)
                .collect(),
            data: error["data"].clone(),
        };
    }
    Outcome::Result(answer["result"].take())
}

#[cfg(all(test, unix))]
mod closed_tests {
    use super::*;

    #[tokio::test]
    async fn a_closed_client_does_not_start_its_program_again() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("pid");
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/common/program.sh");
        let command = Command {
            program: "/bin/sh".into(),
            args: vec![script.into(), note.display().to_string(), dir.path().join("calls").display().to_string()],
            env: Default::default(),
        };
        let client = Client::command("Mercury", command, crate::http::WORK);
        client.tools().await.unwrap();
        client.close().await;
        std::fs::remove_file(&note).unwrap();
        assert!(client.tools().await.is_err());
        assert!(!note.exists(), "the program was started again");
    }
}
