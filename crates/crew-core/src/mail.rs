//! Private email drafts. Nothing here connects to a mail service or sends anything.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::Entry;

/// A header value on one line. Other letters than ASCII are written as encoded words.
fn header(value: &str) -> String {
    let plain = value.bytes().all(|byte| (b' '..=b'~').contains(&byte)) && !value.contains("=?");
    if plain && value.len() <= 900 {
        return value.into();
    }
    let (mut words, mut part) = (vec![], String::new());
    for c in value.chars() {
        if part.len() + c.len_utf8() > 45 {
            words.push(std::mem::take(&mut part));
        }
        part.push(if c.is_control() { ' ' } else { c });
    }
    words.push(part);
    let encoded: Vec<_> = words.iter().map(|word| format!("=?utf-8?B?{}?=", STANDARD.encode(word))).collect();
    encoded.join("\r\n ")
}

/// A saved draft as a message file that mail apps open as unsent.
pub fn encode(item: &Entry) -> Vec<u8> {
    let mail = item.get("mail");
    let list = |key: &str| {
        let all = mail[key].as_array().into_iter().flatten().filter_map(|address| address.as_str());
        all.map(header).collect::<Vec<_>>().join(",\r\n ")
    };
    let mut out = format!("X-Unsent: 1\r\nTo: {}\r\n", list("to"));
    let copies = list("cc");
    if !copies.is_empty() {
        out += &format!("Cc: {copies}\r\n");
    }
    out += &format!("Subject: {}\r\nMIME-Version: 1.0\r\n", header(mail["subject"].as_str().unwrap_or("")));
    out += "Content-Type: text/plain; charset=\"utf-8\"\r\n";
    let mut body: String = item.text("text").lines().flat_map(|line| [line, "\r\n"]).collect();
    let plain = body.lines().all(|line| line.len() <= 990 && line.bytes().all(|b| (b' '..=b'~').contains(&b) || b == b'\t'));
    if plain {
        out += "Content-Transfer-Encoding: 7bit\r\n\r\n";
    } else {
        out += "Content-Transfer-Encoding: base64\r\n\r\n";
        let encoded = STANDARD.encode(&body);
        body = encoded.as_bytes().chunks(76).flat_map(|line| [std::str::from_utf8(line).unwrap_or(""), "\r\n"]).collect();
    }
    (out + &body).into_bytes()
}
