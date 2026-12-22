//! What one request to an app's API may do: which address, which class, and how an agent sees it.

use agent_engine::{Risk, ToolSpec};
use reqwest::Method as Verb;
use serde_json::json;
use url::Url;

use crate::connections::Connection;
use crate::directory::{Auth, Method, Values, matches, parse};
use crate::error::{Result, invalid, refuse};

pub(crate) fn verb_of(verb: &str) -> Result<Verb> {
    match verb {
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" => {
            Ok(Verb::from_bytes(verb.as_bytes()).expect("known method"))
        }
        _ => invalid("Use GET, HEAD, POST, PUT, PATCH or DELETE."),
    }
}

pub(crate) fn risk(method: &Method, verb: &str, path: &str) -> Risk {
    // Entries name paths below their base address, or whole paths on their other hosts.
    let path = match path.strip_prefix("https://") {
        Some(rest) => {
            let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            if method.hosts.iter().any(|h| h == host) {
                Some(path)
            } else {
                method.url.split_once("://").and_then(|(_, base)| {
                    let root = base.find('/').map_or("", |at| &base[at..]);
                    path.strip_prefix(root.trim_end_matches('/'))
                })
            }
        }
        None => Some(path),
    };
    let listed = |patterns: &[String]| {
        path.is_some_and(|path| patterns.iter().any(|p| matches(p, verb, path)))
    };
    match verb {
        "GET" | "HEAD" => match &method.reads {
            Some(reads) if !listed(reads) => Risk::High,
            _ => Risk::Read,
        },
        _ if listed(&method.writes) => Risk::Write,
        _ => Risk::High,
    }
}

/// Query names that some frameworks accept as the real method or as extra headers.
const OVERRIDES: [&str; 7] = [
    "_method",
    "$method",
    "http_method",
    "_httpmethod",
    "x-http-method-override",
    "x-http-method",
    "$httpheaders",
];

/// Builds the address of one request and proves it stays on the app's own hosts.
pub(crate) fn locate(base: &Url, hosts: &[String], path: &str, query: &Values) -> Result<Url> {
    let (root, path) = match path.strip_prefix("https://") {
        Some(rest) => {
            let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            // The same name at another port is another service.
            let own = base.host_str() == Some(host);
            let near = own && (base.scheme() != "https" || base.port().is_some());
            if near || !hosts.iter().any(|h| h == host) {
                return refuse(format!(
                    "This connection may only reach {}.",
                    hosts.join(", ")
                ));
            }
            (parse(&format!("https://{host}"))?, path)
        }
        None => (base.clone(), path),
    };
    if !(path.is_empty() || path.starts_with('/')) || path.starts_with("//") {
        return refuse("Start the path with one slash, such as /v1/items.");
    }
    if path.contains(['?', '#', '\\']) || path.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return refuse(
            "Write the path without spaces, backslashes, ? or #. Send search values as the query.",
        );
    }
    // Servers may decode more than once, so every layer has to be clean.
    let mut layer = path.to_string();
    loop {
        if layer
            .split(['/', '\\'])
            .any(|s| s == "." || s == ".." || s.starts_with("..;"))
            || layer.chars().any(char::is_control)
        {
            return refuse("The path may not contain . or .. steps.");
        }
        let next = decoded(&layer);
        if next == layer {
            break;
        }
        layer = next;
    }
    if query
        .keys()
        .any(|k| OVERRIDES.contains(&k.to_ascii_lowercase().as_str()))
    {
        return refuse("The query may not change the request method or headers.");
    }
    let prefix = root.path().trim_end_matches('/').to_string();
    let mut url = root.clone();
    url.set_path(&format!("{prefix}{path}"));
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    if url.origin() != root.origin() || !url.path().starts_with(&prefix) {
        return refuse(format!(
            "This connection may only reach {}.",
            hosts.join(", ")
        ));
    }
    Ok(url)
}

fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let hex = |at: usize| bytes.get(at).and_then(|b| (*b as char).to_digit(16));
    let (mut out, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        match (bytes[at], hex(at + 1), hex(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, ..) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn request_tools(connection: &Connection, method: &Method, base: &Url) -> Vec<ToolSpec> {
    let name = &connection.name;
    let reference = format!(
        "The host is {}. The API reference is at {}.",
        method.allowed_hosts(base).join(" or "),
        method.docs
    );
    let path = json!({ "type": "string", "description": "Path that starts with a slash, without the query. A full https address on an allowed host also works." });
    let query = json!({ "type": "object", "additionalProperties": { "type": "string" }, "description": "Query values." });
    let spec = |kind: &str, risk: Risk, description: String, verbs: Vec<&str>| {
        let mut properties = json!({ "path": path });
        let mut required = vec!["path"];
        if risk != Risk::Read {
            properties["method"] = json!({ "type": "string", "enum": verbs });
            properties["body"] = json!({ "description": "JSON body." });
            required.push("method");
        }
        properties["query"] = query.clone();
        ToolSpec {
            name: format!("{}_{kind}", connection.handle),
            description,
            input_schema: json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false }),
            risk,
        }
    };
    let mut specs = Vec::new();
    if !matches!(method.auth, Auth::Form { .. }) {
        let only = method
            .reads
            .as_ref()
            .map(|r| format!(" Only these are available: {}.", r.join(", ")))
            .unwrap_or_default();
        specs.push(spec(
            "read",
            Risk::Read,
            format!("Read from {name}.{only} {reference}"),
            Vec::new(),
        ));
    }
    if !method.writes.is_empty() {
        specs.push(spec(
            "write",
            Risk::Write,
            format!(
                "Send a low-risk request to {name}. Only these are available: {}. {reference}",
                method.writes.join(", ")
            ),
            vec!["POST", "PUT", "PATCH"],
        ));
    }
    let verbs = match method.reads {
        Some(_) => vec!["GET", "POST"],
        None => vec!["POST", "PUT", "PATCH", "DELETE"],
    };
    specs.push(spec(
        "change",
        Risk::High,
        format!("Send, change or delete something in {name}. {reference}"),
        verbs,
    ));
    specs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::custom;

    fn at(path: &str) -> Result<String> {
        let base = Url::parse("https://api.example.com/v1").unwrap();
        locate(
            &base,
            &["api.example.com".into(), "files.example.com".into()],
            path,
            &Values::new(),
        )
        .map(String::from)
    }

    #[test]
    fn a_path_cannot_leave_the_apps_hosts() {
        assert_eq!(
            at("/items/1").unwrap(),
            "https://api.example.com/v1/items/1"
        );
        assert_eq!(
            at("/projects/group%2Fname").unwrap(),
            "https://api.example.com/v1/projects/group%2Fname"
        );
        assert_eq!(
            at("https://files.example.com/a").unwrap(),
            "https://files.example.com/a"
        );
        for bad in [
            "//evil.com/x",
            "/\\evil.com",
            "https://evil.com/",
            "https://api.example.com@evil.com/",
            "https://api.example.com.evil.com/",
            "https://api.example.com:8443/",
            "http://api.example.com/",
            "/../admin",
            "/a/%2e%2e/admin",
            "/a/..%2fadmin",
            "/a/%252e%252e/admin",
            "/a/..;/admin",
            "/a?x=1",
            "/a#x",
            "@evil.com",
            ".evil.com",
            "/a\r\nHost: evil.com",
            "/a%0d%0aHost:evil.com",
            "/a%00",
        ] {
            assert!(at(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn another_service_on_the_same_computer_is_another_host() {
        for (base, other) in [
            (
                "https://git.example.com:8443/api",
                "https://git.example.com/api",
            ),
            ("http://localhost:3000", "https://localhost/"),
        ] {
            let base = Url::parse(base).unwrap();
            let hosts = [base.host_str().unwrap().to_string()];
            assert!(
                locate(&base, &hosts, other, &Values::new()).is_err(),
                "{other}"
            );
            assert!(locate(&base, &hosts, "/x", &Values::new()).is_ok());
        }
    }

    #[test]
    fn a_query_cannot_change_the_method() {
        let base = Url::parse("https://api.example.com").unwrap();
        let ask = |k: &str| {
            locate(
                &base,
                &["api.example.com".into()],
                "/x",
                &Values::from([(k.to_string(), "DELETE".to_string())]),
            )
        };
        assert!(ask("_method").is_err());
        assert!(ask("X-HTTP-Method-Override").is_err());
        assert_eq!(
            ask("q&r").unwrap().as_str(),
            "https://api.example.com/x?q%26r=DELETE"
        );
    }

    #[test]
    fn only_reading_is_low_risk() {
        let mut method = custom("https://api.example.com", Auth::None, false);
        assert_eq!(risk(&method, "GET", "/a"), Risk::Read);
        assert_eq!(risk(&method, "HEAD", "/a"), Risk::Read);
        assert_eq!(risk(&method, "get", "/a"), Risk::High);
        assert_eq!(risk(&method, "POST", "/drafts"), Risk::High);
        method.writes = vec!["POST /drafts".into()];
        assert_eq!(risk(&method, "POST", "/drafts"), Risk::Write);
        assert_eq!(
            risk(&method, "POST", "https://api.example.com/drafts"),
            Risk::Write
        );
        assert_eq!(risk(&method, "DELETE", "/drafts"), Risk::High);
        // A full address is judged by where it goes, not by how its path ends up looking.
        method.url = "https://api.example.com/v1".into();
        method.hosts = vec!["data.example.com".into()];
        for (full, class) in [
            ("https://api.example.com/v1/drafts", Risk::Write),
            ("https://data.example.com/drafts", Risk::Write),
            ("https://api.example.com/drafts", Risk::High),
            ("https://data.example.com/v1/drafts", Risk::High),
        ] {
            assert_eq!(risk(&method, "POST", full), class, "{full}");
        }
        method.url = "{site}/v1".into();
        assert_eq!(
            risk(&method, "POST", "https://own.example.com/drafts"),
            Risk::High
        );
        // GET sends messages in some APIs.
        method.reads = Some(vec!["GET /getMe".into()]);
        assert_eq!(risk(&method, "GET", "/getMe"), Risk::Read);
        assert_eq!(risk(&method, "GET", "/sendMessage"), Risk::High);
    }
}
