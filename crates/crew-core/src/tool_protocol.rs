//! Opt-in, stateless, local MCP reads. No redirects, sign-in or implicit context.

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;
use std::time::Duration;

use futures::future::BoxFuture;
use regex::Regex;
use serde_json::{Map, Value, json};

use crate::entry::clip;
use crate::{Error, Result, require, valid};

const PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2025-11-25"];
const MAX_TOOLS: usize = 64;
const MAX_BYTES: usize = 512_000;
const MAX_ARGS: usize = 16_000;
/// Whole numbers beyond this lose digits in the interface.
const EXACT: u64 = (1 << 53) - 1;
const UNAVAILABLE: &str = "Local tool service unavailable. Check the address and try again.";

/// The address, when it is a plain HTTP path on this computer.
pub fn endpoint(url: &str) -> Result<&str> {
    static LOCAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^http://127\.0\.0\.1:([1-9][0-9]{3,4})(?:/[a-zA-Z0-9_-]+){1,6}/?$").expect("endpoint")
    });
    let port = LOCAL.captures(url).and_then(|found| found[1].parse::<u16>().ok());
    valid(
        port.is_some_and(|port| port >= 1024) && url.len() <= 255,
        "Use a local HTTP address with 127.0.0.1, a port above 1023 and a simple path. Omit keys.",
    )?;
    Ok(url)
}

/// Refused unless the operator enabled exactly this address.
pub fn allowed(enabled: &[String], url: &str) -> Result<()> {
    guard::policy::never_on_a_server("A tool on this computer").map_err(|why| Error::new(403, why.message))?;
    let url = endpoint(url)?;
    require(
        enabled.iter().any(|known| known == url),
        403,
        "This exact local tool address isn’t enabled by the operator. No request was made.",
    )
}

struct Session {
    client: reqwest::Client,
    url: String,
    version: Option<String>,
}

impl Session {
    async fn rpc(&self, method: &str, params: Value, seq: Option<u64>) -> Result<Value> {
        let lost = |_| Error::new(422, UNAVAILABLE);
        let mut message = json!({"jsonrpc": "2.0", "method": method, "params": params});
        if let Some(seq) = seq {
            message["id"] = seq.into();
        }
        let mut request = self
            .client
            .post(&self.url)
            .header("Accept", "application/json, text/event-stream")
            .header("Accept-Encoding", "identity")
            .json(&message);
        if let Some(version) = &self.version {
            request = request.header("MCP-Protocol-Version", version);
        }
        let mut response = request.send().await.map_err(lost)?;
        let status = response.status().as_u16();
        valid(!matches!(status, 401 | 403), "This server requires sign-in. Only no-auth tools are supported.")?;
        valid(!response.headers().contains_key("mcp-session-id"), "Use a stateless MCP server.")?;
        let Some(seq) = seq else {
            valid(matches!(status, 202 | 204), "The server did not accept initialization.")?;
            return Ok(Value::Null);
        };
        valid(status == 200, &format!("Local tool service returned HTTP {status}."))?;
        let header = |name: &str| response.headers().get(name).map(|value| value.to_str().unwrap_or(""));
        let kind = header("content-type").unwrap_or("").split(';').next().unwrap_or("").trim();
        valid(kind == "application/json", "This host needs stateless JSON responses. Streaming responses are unavailable.")?;
        valid(header("content-encoding").unwrap_or("identity") == "identity", "Compressed replies are not supported.")?;
        let mut raw = Vec::new();
        while let Some(block) = response.chunk().await.map_err(lost)? {
            raw.extend_from_slice(&block);
            valid(raw.len() <= MAX_BYTES, "Tool response exceeds 512 KB.")?;
        }
        let mut data: Value =
            serde_json::from_slice(&raw).map_err(|_| Error::new(422, "Invalid JSON returned by the local tool service."))?;
        valid(
            data["jsonrpc"] == "2.0"
                && data["id"].as_u64() == Some(seq)
                && data.get("error").is_none()
                && data["result"].is_object(),
            "The local server could not confirm this request.",
        )?;
        Ok(data["result"].take())
    }
}

/// Initialize and read the tool list. The session is returned for one call.
async fn open(enabled: &[String], url: &str) -> Result<(Vec<Value>, Session)> {
    allowed(enabled, url)?;
    // Proxies from the environment and compression would both change what was reviewed.
    let client = guard::net::client_builder()
        .no_proxy()
        .gzip(false)
        .connect_timeout(Duration::from_secs(6))
        .read_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| Error::new(422, UNAVAILABLE))?;
    let mut session = Session { client, url: url.into(), version: None };
    let hello = json!({"protocolVersion": PROTOCOLS[0], "capabilities": {},
        "clientInfo": {"name": "local-tool-reader", "version": "0.1"}});
    let result = session.rpc("initialize", hello, Some(1)).await?;
    let version = result["protocolVersion"].as_str().filter(|version| PROTOCOLS.contains(version));
    valid(
        version.is_some() && result["capabilities"]["tools"].is_object(),
        "This service doesn’t support a compatible tool list.",
    )?;
    session.version = version.map(String::from);
    session.rpc("notifications/initialized", json!({}), None).await?;
    let (mut tools, mut names, mut cursor) = (Vec::new(), HashSet::new(), None::<String>);
    for seq in 2..6 {
        let params = cursor.as_ref().map_or(json!({}), |cursor| json!({"cursor": cursor}));
        let mut batch = session.rpc("tools/list", params, Some(seq)).await?;
        let Value::Array(listed) = batch["tools"].take() else { return Err(Error::new(422, "Missing tool list.")) };
        for raw in listed {
            let spec = describe(&raw)?;
            valid(names.insert(spec["name"].to_string()), "The service listed a tool twice.")?;
            tools.push(spec);
            valid(tools.len() <= MAX_TOOLS, "This service has more than 64 tools.")?;
        }
        cursor = match &batch["nextCursor"] {
            Value::Null => None,
            next => {
                let next = next.as_str().filter(|next| !next.is_empty() && next.chars().count() <= 2048);
                Some(next.ok_or_else(|| Error::new(422, "Invalid list cursor."))?.into())
            }
        };
        if cursor.is_none() {
            break;
        }
    }
    valid(cursor.is_none(), "This service requires more than four pages of tools.")?;
    Ok((tools, session))
}

/// The tools the service offers now, as they are stored and shown.
pub async fn list(enabled: &[String], url: &str) -> Result<Vec<Value>> {
    Ok(open(enabled, url).await?.0)
}

/// One reviewed call. `spec` is the description the person saw.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub url: String,
    pub name: String,
    pub spec: Value,
    pub arguments: Map<String, Value>,
}

/// Read once, after discovery and a last authorization check. Never follow returned links.
/// `None` when `check` withdrew the approval, so nothing was sent.
pub async fn call(
    enabled: &[String],
    request: &Call,
    check: impl Fn() -> BoxFuture<'static, Result<bool>> + Send,
) -> Result<Option<String>> {
    if !check().await? {
        return Ok(None);
    }
    let (tools, session) = open(enabled, &request.url).await?;
    let spec = tools.iter().find(|tool| tool["name"] == request.name.as_str());
    valid(spec == Some(&request.spec), "Tool details changed. Refresh the server and review again.")?;
    validate_args(&request.spec, &request.arguments)?;
    if !check().await? {
        return Ok(None);
    }
    let params = json!({"name": request.name, "arguments": request.arguments});
    let reply = session.rpc("tools/call", params, Some(6)).await?;
    valid(
        matches!(reply.get("isError"), None | Some(Value::Bool(false))),
        "The tool reported an error. Check its inputs.",
    )?;
    let parts = reply["content"].as_array().filter(|parts| !parts.is_empty());
    let texts = parts.and_then(|parts| {
        let text = |part: &Value| (part["type"] == "text").then(|| part["text"].as_str().map(String::from))?;
        parts.iter().map(text).collect::<Option<Vec<_>>>()
    });
    let text = texts.ok_or_else(|| Error::new(422, "This host accepts only text results."))?.join("\n");
    sized(&text)?;
    Ok(Some(text))
}

/// The most characters one tool reply may hold.
const REPLY_LIMIT: usize = 65_536;

fn sized(text: &str) -> Result<()> {
    valid(
        !text.trim().is_empty() && text.chars().count() <= REPLY_LIMIT,
        "The reply is empty or larger than 65,536 characters.",
    )
}

fn primitive(value: &Value, kind: &str) -> bool {
    match (kind, value) {
        ("string", Value::String(_)) | ("boolean", Value::Bool(_)) => true,
        ("integer" | "number", Value::Number(number)) if number.is_i64() || number.is_u64() => {
            number.as_i64().is_some_and(|n| n.unsigned_abs() <= EXACT)
        }
        ("number", Value::Number(number)) => number.as_f64().is_some_and(f64::is_finite),
        _ => false,
    }
}

/// Accept only a small, unambiguous subset of JSON Schema. Never resolve URLs.
fn fields_for(schema: &Value) -> std::result::Result<Vec<Value>, &'static str> {
    const INVALID: &str = "Only simple text, boolean and number fields are available.";
    const SCHEMA: [&str; 6] = ["type", "properties", "required", "additionalProperties", "title", "description"];
    const FIELD: [&str; 9] =
        ["type", "title", "description", "enum", "default", "minLength", "maxLength", "minimum", "maximum"];
    static KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9_-]{0,63}$").expect("key"));
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)password|secret|token|credential|api[_-]?key|authorization|cookie").expect("secret")
    });
    let schema = schema.as_object().ok_or(INVALID)?;
    let extra = schema.keys().any(|key| !SCHEMA.contains(&key.as_str()));
    let open = schema.get("additionalProperties").is_some_and(|value| !value.is_boolean());
    if schema.get("type").is_none_or(|kind| kind != "object") || extra || open {
        return Err(INVALID);
    }
    let empty = Map::new();
    let props = schema.get("properties").map_or(Some(&empty), Value::as_object).ok_or(INVALID)?;
    let none = Vec::new();
    let required = schema.get("required").map_or(Some(&none), Value::as_array).ok_or(INVALID)?;
    let listed = |key: &Value| key.as_str().is_some_and(|key| props.contains_key(key));
    if props.len() > 18 || !required.iter().all(listed) {
        return Err(INVALID);
    }
    let mut fields = Vec::new();
    for (key, raw) in props {
        let named = KEY.is_match(key) && key != "constructor" && key != "prototype";
        let raw = raw.as_object().filter(|raw| named && raw.keys().all(|k| FIELD.contains(&k.as_str())));
        let raw = raw.ok_or(INVALID)?;
        if SECRET.is_match(key) {
            return Err("Credentials are unavailable.");
        }
        let kind = raw.get("type").and_then(Value::as_str).unwrap_or("");
        if !["boolean", "string", "integer", "number"].contains(&kind) {
            return Err(INVALID);
        }
        let is_required = required.iter().any(|name| name == key.as_str());
        let mut spec = json!({"key": key, "type": kind, "required": is_required});
        if let Some(choices) = raw.get("enum") {
            let short = |value: &Value| {
                primitive(value, kind) && value.as_str().map_or_else(|| value.to_string().len(), |s| s.chars().count()) <= 160
            };
            let usable = choices.as_array().is_some_and(|c| (1..=32).contains(&c.len()) && c.iter().all(short));
            if !usable {
                return Err(INVALID);
            }
            spec["choices"] = choices.clone();
        }
        if let Some(text) = raw.get("description").and_then(Value::as_str) {
            spec["description"] = clip(text, 220).into();
        }
        for bound in ["minimum", "maximum", "minLength", "maxLength"] {
            let Some(value) = raw.get(bound) else { continue };
            let fits = if bound.ends_with("Length") {
                kind == "string" && primitive(value, "integer") && value.as_u64().is_some()
            } else {
                matches!(kind, "number" | "integer") && primitive(value, "number")
            };
            if !fits {
                return Err(INVALID);
            }
            spec[bound] = value.clone();
        }
        fields.push(spec);
    }
    Ok(fields)
}

/// What a person can see and choose about one listed tool. Its own claims are the only source.
pub fn describe(raw: &Value) -> Result<Value> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.-]{1,100}$").expect("name"));
    let name = raw["name"].as_str().filter(|name| NAME.is_match(name));
    let name = name.ok_or_else(|| Error::new(422, "Unsupported tool name."))?;
    let notes = &raw["annotations"];
    let read = notes["readOnlyHint"] == true && notes.get("destructiveHint").is_none_or(|v| v == &Value::Bool(false));
    let (fields, mut reason) = match fields_for(&raw["inputSchema"]) {
        Ok(fields) => (fields, ""),
        Err(reason) => (Vec::new(), reason),
    };
    if !read {
        reason = "The server did not identify a read-only tool.";
    } else if notes["openWorldHint"] != false {
        reason = "The service has not ruled out contact with other services.";
    }
    let description = clip(raw["description"].as_str().unwrap_or(""), 1200);
    let fields = if reason.is_empty() { fields } else { Vec::new() };
    Ok(json!({"name": name, "description": description, "readOnly": read, "fields": fields, "unavailable": reason}))
}

/// Refuses anything the listed fields do not allow. Returns the arguments exactly as a person
/// reviews them, with every character outside plain ASCII written out so none can hide.
pub fn validate_args(spec: &Value, arguments: &Map<String, Value>) -> Result<String> {
    valid(spec["unavailable"] == "", "This tool isn’t available.")?;
    let fields = spec["fields"].as_array().map_or(&[][..], Vec::as_slice);
    let listed = |key: &String| fields.iter().any(|field| field["key"] == key.as_str());
    valid(arguments.keys().all(listed), "Only listed fields can be sent to a tool.")?;
    for field in fields {
        let (key, kind) = (field["key"].as_str().unwrap_or(""), field["type"].as_str().unwrap_or(""));
        let value = arguments.get(key);
        valid(field["required"] != true || value.is_some(), &format!("Enter {key}."))?;
        let Some(value) = value else { continue };
        valid(primitive(value, kind), &format!("Check the type of {key}."))?;
        if let Some(choices) = field["choices"].as_array() {
            let same = |choice: &Value| match (choice.as_f64(), value.as_f64()) {
                (Some(a), Some(b)) => a == b,
                _ => choice == value,
            };
            valid(choices.iter().any(same), &format!("Choose a listed value for {key}."))?;
        }
        if let Some(text) = value.as_str() {
            let count = text.chars().count() as u64;
            let shortest = field["minLength"].as_u64().unwrap_or(0);
            let longest = field["maxLength"].as_u64().unwrap_or(8000).min(8000);
            valid((shortest..=longest).contains(&count), &format!("Check the length of {key}."))?;
        }
        let number = value.as_f64();
        let below = field["minimum"].as_f64().zip(number).is_some_and(|(least, n)| n < least);
        valid(!below, &format!("{key} is too small."))?;
        let above = field["maximum"].as_f64().zip(number).is_some_and(|(most, n)| n > most);
        valid(!above, &format!("{key} is too large."))?;
    }
    let sorted: BTreeMap<&String, &Value> = arguments.iter().collect();
    let pretty = serde_json::to_string_pretty(&sorted)?;
    let mut shown = String::with_capacity(pretty.len());
    for c in pretty.chars() {
        if c == '\n' || (' '..='~').contains(&c) {
            shown.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                shown.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    valid(shown.len() <= MAX_ARGS, "Reduce the request to 16,000 characters or less.")?;
    Ok(shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_tool(properties: Value) -> Value {
        json!({"name": "look", "annotations": {"readOnlyHint": true, "openWorldHint": false},
            "inputSchema": {"type": "object", "properties": properties}})
    }

    #[test]
    fn hidden_characters_are_written_out_for_review() {
        let spec = describe(&read_tool(json!({"q": {"type": "string"}}))).unwrap();
        let arguments = json!({"q": "a\u{202e}b\u{7f}é\n\u{1f600}"});
        let shown = validate_args(&spec, arguments.as_object().unwrap()).unwrap();
        assert_eq!(shown, "{\n  \"q\": \"a\\u202eb\\u007f\\u00e9\\n\\ud83d\\ude00\"\n}");
    }

    #[test]
    fn only_small_plain_schemas_and_no_credentials_are_offered() {
        let offered = |properties| describe(&read_tool(properties)).unwrap()["unavailable"].clone();
        assert_eq!(offered(json!({"api_key": {"type": "string"}})), "Credentials are unavailable.");
        for bad in [json!({"a": {"type": "object"}}), json!({"a": {"type": "string", "$ref": "http://x"}})] {
            assert_eq!(offered(bad), "Only simple text, boolean and number fields are available.");
        }
        assert_eq!(offered(json!({"a": {"type": "integer", "minimum": 1}})), "");
        let destructive = json!({"name": "x", "annotations": {"readOnlyHint": true, "destructiveHint": true}});
        assert_eq!(describe(&destructive).unwrap()["readOnly"], false);
    }
}

#[cfg(test)]
mod reply_limit_tests {
    #[test]
    fn a_tool_reply_holds_up_to_65536_characters() {
        assert!(super::sized(&"a".repeat(65_536)).is_ok());
        assert!(super::sized(&"a".repeat(65_537)).is_err());
        assert!(super::sized("  ").is_err());
    }
}
