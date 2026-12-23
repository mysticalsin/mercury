//! Conservative rules for reading public sites, applied only to linked pages.
//!
//! This reader has no account, cookies, forms, scripts or link guessing. A failure to check a
//! site's rules stops the pass.

use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::{Error, Result, valid};
use crate::store::Config;
use crate::web::{self, AGENT, validate_address};

const MAX_POLICY: usize = 128_000;
const UNREADABLE: &str = "Couldn’t read this website’s access rules.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    pub excluded: Vec<String>,
    /// Milliseconds between reads.
    pub delay: i64,
}

impl Default for Rules {
    fn default() -> Self {
        Self { excluded: Vec::new(), delay: 1000 }
    }
}

fn unquote(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut at) = (Vec::with_capacity(bytes.len()), 0);
    while at < bytes.len() {
        let hex = |i: usize| bytes.get(i).and_then(|b| char::from(*b).to_digit(16));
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

/// Whether `path` matches `pattern`, where `*` stands for any run of characters.
fn matches(pattern: &[u8], path: &[u8]) -> bool {
    let (mut p, mut s, mut star) = (0, 0, None);
    while s < path.len() {
        if pattern.get(p) == Some(&b'*') {
            star = Some((p, s));
            p += 1;
        } else if pattern.get(p) == Some(&path[s]) {
            p += 1;
            s += 1;
        } else if let Some((mark, from)) = star {
            (p, s) = (mark + 1, from + 1);
            star = Some((mark, from + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == b'*')
}

/// The path as it was written and as it is sent, each also decoded.
fn paths(address: &str) -> Vec<String> {
    let written = address.split_once("://").and_then(|(_, rest)| rest.find('/').map(|at| &rest[at..])).unwrap_or("/");
    let written = written.split(['?', '#']).next().unwrap_or("/");
    let sent = Url::parse(address).map_or_else(|_| "/".into(), |url| url.path().to_string());
    [written.to_string(), unquote(written), unquote(&sent), sent].into()
}

impl Rules {
    pub fn accepts(&self, address: &str) -> bool {
        let paths = paths(address);
        // Skip even when a competing Allow could permit a narrower path.
        !self.excluded.iter().any(|rule| {
            let pattern = match rule.strip_suffix('$') {
                Some(end) => end.to_string(),
                None => format!("{rule}*"),
            };
            paths.iter().any(|path| matches(pattern.as_bytes(), path.as_bytes()))
        })
    }
}

/// Reads only restrictions, applying both the wildcard group and this reader's own.
pub fn parse(text: &str) -> Result<Rules> {
    let unsupported = "This website has unsupported request limits.";
    let number = |text: &str| {
        let plain = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        plain.then(|| text.parse::<i64>().ok()).flatten()
    };
    let agent = AGENT.to_lowercase();
    let (mut names, mut directives) = (Vec::<String>::new(), false);
    let (mut excluded, mut delay) = (Vec::new(), 1);
    for line in text.split(['\n', '\r']) {
        let Some((field, value)) = line.split('#').next().unwrap_or("").split_once(':') else { continue };
        let (field, value) = (field.trim().to_lowercase(), value.trim());
        if field == "user-agent" {
            if directives {
                names.clear();
            }
            names.push(value.to_lowercase());
            directives = false;
            continue;
        }
        directives = true;
        if !names.iter().any(|name| !name.is_empty() && (name == "*" || agent.contains(name.as_str()))) {
            continue;
        }
        if field == "disallow" && !value.is_empty() {
            valid(value.chars().count() <= 2048, "This website has unsupported access rules.")?;
            excluded.push(unquote(value));
        }
        if field == "crawl-delay" {
            let seconds = number(value).filter(|_| value.len() <= 3);
            delay = delay.max(seconds.ok_or_else(|| Error::new(422, unsupported))?);
        }
        if field == "request-rate" {
            let parts = value.split_once('/').filter(|_| value.len() <= 9);
            let parts = parts.and_then(|(count, period)| Some((number(count)?, number(period)?)));
            let (count, period) = parts.filter(|(count, _)| *count > 0).ok_or_else(|| Error::new(422, unsupported))?;
            delay = delay.max((period + count - 1) / count);
        }
    }
    valid(delay <= 60, "This site requires a longer delay than the local reader supports.")?;
    Ok(Rules { excluded, delay: delay * 1000 })
}

pub async fn read(config: &Config, root: &str) -> Result<Rules> {
    let origin = web::checked_origin(config, root)?;
    let unreadable = |_| Error::new(422, UNREADABLE);
    let mut reply = web::get(config, &format!("{origin}/robots.txt"), "text/plain").await.map_err(unreadable)?;
    if matches!(reply.status().as_u16(), 404 | 410) {
        return Ok(Rules::default());
    }
    let readable = reply.status().as_u16() == 200 && web::content_type(&reply) == "text/plain";
    valid(readable, "Couldn’t verify this website’s access rules.")?;
    let large = "This website has a large access policy.";
    let data = web::body(&mut reply, MAX_POLICY, large).await.map_err(|error| {
        if error.message == large { error } else { Error::new(422, UNREADABLE) }
    })?;
    let text = String::from_utf8(data).map_err(|_| Error::new(422, UNREADABLE))?;
    parse(text.strip_prefix('\u{feff}').unwrap_or(&text))
}

/// Validates an anchor again where it is queued. Skips account actions and binary downloads.
pub fn public_link(origin: &str, address: &str) -> bool {
    const ACTIONS: &[&str] = &[
        "login", "logout", "signin", "signout", "sign-in", "sign-out", "unsubscribe", "account", "admin", "delete",
        "remove", "session", "oauth",
    ];
    const FILES: &[&str] = &[
        ".jpg", ".jpeg", ".gif", ".png", ".webp", ".svg", ".ico", ".pdf", ".css", ".js", ".zip", ".mp3", ".mp4",
        ".mov",
    ];
    if address.len() > 2048 || !validate_address(address).is_ok_and(|found| found == origin) {
        return false;
    }
    paths(address).iter().all(|path| {
        let path = path.to_lowercase();
        !path.contains(['?', '#', '\\', ';', '\n', '\r', '\0'])
            && !path.split('/').any(|part| ACTIONS.contains(&part))
            && !FILES.iter().any(|end| path.ends_with(end))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn robot_rules_cover_wildcards_encoding_and_the_request_interval() {
        let rules = parse(
            "User-agent: *\nDisallow: /groups/*/private\nDisallow: /skip$\nUser-agent: Other\nDisallow: /\n\
             User-agent: MercuryLocal\nDisallow: /personal\nRequest-rate: 2/9",
        )
        .unwrap();
        assert_eq!(rules.delay, 5000);
        for path in ["/groups/a/private", "/skip", "/%70ersonal/name", "/open/../personal"] {
            assert!(!rules.accepts(&format!("https://demo.invalid{path}")), "{path}");
        }
        assert!(rules.accepts("https://demo.invalid/skip/other"));
        for bad in ["Crawl-delay: soon", "Crawl-delay: 61", "Request-rate: 0/9", "Request-rate: 9"] {
            assert!(parse(&format!("User-agent: *\n{bad}")).is_err(), "{bad}");
        }
    }

    #[test]
    fn account_actions_downloads_and_other_sites_are_never_queued() {
        let origin = "https://demo.invalid";
        for bad in [
            "/account", "/a/LOGOUT", "/%6Cogin", "/file.zip", "/a%3Fb", "/a;b", "/x/../admin",
        ] {
            assert!(!public_link(origin, &format!("{origin}{bad}")), "{bad}");
        }
        assert!(!public_link(origin, "https://other.invalid/page"));
        assert!(public_link(origin, "https://demo.invalid/guide/fern"));
    }
}
