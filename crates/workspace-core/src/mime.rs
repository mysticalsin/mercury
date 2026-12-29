//! Reads a mail message as saved in an `.eml` file or by Apple Mail: who, when, the subject and
//! the text. Everything in it is data from outside.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, FixedOffset};

use crate::connectors::documents::html_text;

/// Deepest nesting of parts that is looked at.
const DEPTH: usize = 8;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mail {
    /// The `Message-ID`, or empty. The same message keeps it wherever it is saved.
    pub id: String,
    pub subject: String,
    pub from: String,
    pub to: String,
    pub cc: String,
    pub date: Option<DateTime<FixedOffset>>,
    pub body: String,
    /// Names of attached files.
    pub files: Vec<String>,
}

impl Mail {
    /// The same for the same message: its id, or else what it says.
    pub fn key(&self) -> String {
        if !self.id.is_empty() {
            return self.id.clone();
        }
        let said = format!("{}\n{}\n{}\n{}\n{}", self.from, self.to, self.date.map(|d| d.to_rfc3339()).unwrap_or_default(), self.subject, self.body);
        crate::embed::sha256_hex(said.as_bytes())[..32].to_string()
    }

    /// The message as the text of a note.
    pub fn text(&self) -> String {
        let line = |label: &str, value: &str| if value.is_empty() { String::new() } else { format!("{label}: {value}\n") };
        let date = self.date.map(|d| d.format("%Y-%m-%d %H:%M %:z").to_string()).unwrap_or_default();
        let files = self.files.join(", ");
        let head = [line("From", &self.from), line("To", &self.to), line("Copy to", &self.cc), line("Date", &date), line("Files in this mail", &files)].concat();
        format!("{head}\n{}\n", self.body.trim())
    }
}

/// Headers as `(lowercase name, value)`, and where the body starts.
fn head(raw: &[u8]) -> (Vec<(String, String)>, &[u8]) {
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut at = 0;
    while at < raw.len() {
        let end = raw[at..].iter().position(|b| *b == b'\n').map_or(raw.len(), |n| at + n + 1);
        let line = String::from_utf8_lossy(&raw[at..end]);
        at = end;
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        match headers.last_mut() {
            Some(last) if line.starts_with([' ', '\t']) => {
                last.1.push(' ');
                last.1.push_str(line.trim_start());
            }
            _ => {
                if let Some((name, value)) = line.split_once(':') {
                    headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
                }
            }
        }
    }
    (headers, &raw[at..])
}

fn charset(bytes: &[u8], name: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "iso-8859-1" | "iso-8859-15" | "windows-1252" => bytes.iter().map(|b| documents_1252(*b)).collect(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn documents_1252(byte: u8) -> char {
    crate::connectors::documents::windows_1252(byte)
}

fn base64(bytes: &[u8]) -> Vec<u8> {
    let clean: Vec<u8> = bytes.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
    STANDARD.decode(&clean).unwrap_or_default()
}

/// Quoted-printable. In a header `_` stands for a space.
fn quoted(bytes: &[u8], header: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'=' => {
                let rest = &bytes[at + 1..];
                let hex = rest.get(..2).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
                if let Some(byte) = hex {
                    out.push(byte);
                    at += 3;
                } else if rest.starts_with(b"\r\n") {
                    at += 3;
                } else if rest.starts_with(b"\n") {
                    at += 2;
                } else {
                    out.push(b'=');
                    at += 1;
                }
            }
            b'_' if header => {
                out.push(b' ');
                at += 1;
            }
            byte => {
                out.push(byte);
                at += 1;
            }
        }
    }
    out
}

/// Words written as `=?charset?B?...?=` in a header.
fn words(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    let mut after_word = false;
    while let Some(start) = rest.find("=?") {
        let inner = &rest[start + 2..];
        let decoded = inner.split_once('?').and_then(|(set, tail)| {
            let (kind, tail) = tail.split_once('?')?;
            let end = tail.find("?=")?;
            let bytes = match kind {
                "B" | "b" => base64(&tail.as_bytes()[..end]),
                "Q" | "q" => quoted(&tail.as_bytes()[..end], true),
                _ => return None,
            };
            Some((charset(&bytes, set.split('*').next().unwrap_or(set)), &tail[end + 2..]))
        });
        let Some((text, tail)) = decoded else {
            out.push_str(&rest[..start + 2]);
            rest = inner;
            after_word = false;
            continue;
        };
        // The space between two encoded words is not part of the text.
        if !(after_word && rest[..start].trim().is_empty()) {
            out.push_str(&rest[..start]);
        }
        out.push_str(&text);
        rest = tail;
        after_word = true;
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `name="value"` in a header such as `Content-Type`.
fn parameter(value: &str, name: &str) -> Option<String> {
    value.split(';').skip(1).find_map(|part| {
        let (key, value) = part.split_once('=')?;
        let key = key.trim().trim_end_matches('*');
        key.eq_ignore_ascii_case(name).then(|| {
            let value = value.trim().trim_matches('"');
            // `utf-8''Name%20here`
            match value.split_once("''") {
                Some((set, coded)) => {
                    let mut bytes = Vec::new();
                    let mut it = coded.bytes();
                    while let Some(b) = it.next() {
                        if b == b'%' {
                            let hex: String = it.by_ref().take(2).map(char::from).collect();
                            bytes.extend(u8::from_str_radix(&hex, 16).ok());
                        } else {
                            bytes.push(b);
                        }
                    }
                    charset(&bytes, set)
                }
                None => words(value),
            }
        })
    })
}

#[derive(Default)]
struct Parts {
    plain: String,
    html: String,
    files: Vec<String>,
}

fn walk(headers: &[(String, String)], body: &[u8], depth: usize, out: &mut Parts) {
    let get = |name: &str| headers.iter().find(|h| h.0 == name).map_or("", |h| h.1.as_str());
    let kind = get("content-type");
    let mime = kind.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let disposition = get("content-disposition");
    let file = parameter(disposition, "filename").or_else(|| parameter(kind, "name"));
    if mime.starts_with("multipart/") {
        let Some(mark) = parameter(kind, "boundary").filter(|m| !m.is_empty() && depth < DEPTH) else { return };
        let mark = format!("--{mark}");
        let mut start = None;
        let mut at = 0;
        while at <= body.len() {
            let end = body[at..].iter().position(|b| *b == b'\n').map_or(body.len(), |n| at + n + 1);
            let line = &body[at..end];
            if line.starts_with(mark.as_bytes()) {
                if let Some(from) = start {
                    let (headers, body) = head(&body[from..at]);
                    walk(&headers, body, depth + 1, out);
                }
                start = (!line[mark.len()..].starts_with(b"--")).then_some(end);
                if start.is_none() {
                    break;
                }
            }
            if end == body.len() {
                if let Some(from) = start.filter(|from| *from < end) {
                    let (headers, body) = head(&body[from..]);
                    walk(&headers, body, depth + 1, out);
                }
                break;
            }
            at = end;
        }
        return;
    }
    if let Some(file) = file.filter(|_| !disposition.trim_start().to_ascii_lowercase().starts_with("inline") || !mime.starts_with("text/")) {
        out.files.push(file);
        return;
    }
    if !(mime.is_empty() || mime == "text/plain" || mime == "text/html") {
        return;
    }
    let bytes = match get("content-transfer-encoding").to_ascii_lowercase().as_str() {
        "base64" => base64(body),
        "quoted-printable" => quoted(body, false),
        _ => body.to_vec(),
    };
    let text = charset(&bytes, &parameter(kind, "charset").unwrap_or_default()).replace("\r\n", "\n");
    let into = if mime == "text/html" { &mut out.html } else { &mut out.plain };
    into.push_str(&text);
    into.push('\n');
}

/// `None` when this is not a mail message.
pub fn mail(raw: &[u8]) -> Option<Mail> {
    let (headers, body) = head(raw);
    let get = |name: &str| headers.iter().find(|h| h.0 == name).map(|h| words(&h.1)).unwrap_or_default();
    if !headers.iter().any(|h| matches!(h.0.as_str(), "from" | "date" | "message-id")) {
        return None;
    }
    let mut parts = Parts::default();
    walk(&headers, body, 0, &mut parts);
    let date = get("date");
    // A zone in brackets after the date is not part of it.
    let date = DateTime::parse_from_rfc2822(date.split(" (").next().unwrap_or("").trim()).ok();
    let body = if parts.plain.trim().is_empty() { html_text(&parts.html) } else { parts.plain };
    Some(Mail {
        id: get("message-id").trim_matches(['<', '>']).to_string(),
        subject: get("subject"),
        from: get("from"),
        to: get("to"),
        cc: get("cc"),
        date,
        body: body.trim().to_string(),
        files: parts.files,
    })
}
