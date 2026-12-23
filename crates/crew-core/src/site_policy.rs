//! Public webpage safety rules and read-only HTML fetching.
//!
//! Every request checks the server's configured site origins, refuses private/metadata IP
//! addresses through `guard::net`, disables system proxies and HTTP redirects, bounds both
//! time and response size, and extracts plain text, same-origin public links, and six basic
//! HTML health signals.

use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use regex::{Regex, RegexBuilder};
use serde_json::{Value, json};
use url::Url;

use crate::error::{Error, Result, valid};
use crate::store::Config;
use crate::web;

/// Maximum raw HTTP body bytes read from a public page (2 MiB).
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
/// Maximum extracted plain-text characters returned to readers and the Brain.
pub const MAX_PAGE_CHARS: usize = 250_000;
/// Strict per-page network timeout so a slow origin can never stall a run.
pub const FETCH_TIMEOUT: Duration = Duration::from_secs(15);
/// Maximum same-origin public links extracted from one page.
const MAX_LINKS: usize = 50;

#[derive(Clone, Debug)]
pub struct FetchedPage {
    pub url: String,
    pub title: String,
    pub text: String,
    pub truncated: bool,
    pub links: Vec<String>,
    pub duration: i64,
    pub length: usize,
    pub checks: Value,
}

/// Skips account actions, binary downloads, encoded separators, and oversized addresses.
pub fn public_link(address: &str) -> bool {
    const ACTIONS: &[&str] = &[
        "login", "logout", "signin", "signout", "sign-in", "sign-out", "unsubscribe", "account", "admin", "delete",
        "remove", "session", "oauth",
    ];
    const FILES: &[&str] = &[
        ".jpg", ".jpeg", ".gif", ".png", ".webp", ".svg", ".ico", ".pdf", ".css", ".js", ".zip", ".mp3", ".mp4",
        ".mov",
    ];
    let Ok(url) = Url::parse(address) else { return false };
    // An encoded separator could hide a different path from this check.
    let path = url.path().to_lowercase();
    let hidden = ["%3f", "%23", "%5c", "%3b", "%0a", "%0d", "%00", ";"].iter().any(|mark| path.contains(mark));
    address.len() <= 2048
        && !hidden
        && !path.split('/').any(|part| ACTIONS.contains(&part))
        && !FILES.iter().any(|end| path.ends_with(end))
}

/// Normalizes a public URL (appending `/` when only an origin was given).
pub fn normalize_url(address: &str, origin: &str) -> String {
    if address.len() == origin.len() { format!("{origin}/") } else { address.to_string() }
}

/// Validates and fetches one public HTML/text page without credentials, cookies, or redirects.
pub async fn fetch_public_page(config: &Config, raw_url: &str) -> Result<FetchedPage> {
    let origin = web::checked_origin(config, raw_url)?;
    valid(public_link(raw_url), "Choose a public HTML page without account actions.")?;
    let normalized = normalize_url(raw_url, &origin);
    let parsed = Url::parse(&normalized).map_err(|_| Error::new(422, "Check the URL."))?;
    let allow_loopback = config.sites.contains(&origin)
        && matches!(parsed.host_str(), Some("localhost" | "127.0.0.1"));
    guard::net::validate_outbound_url_ssrf(&normalized, allow_loopback)
        .await
        .map_err(|msg| Error::new(403, msg))?;

    let client = guard::net::client_builder()
        .timeout(FETCH_TIMEOUT)
        .user_agent("Mercury/0.2 (Read-Only Public Page Reader)")
        .build()
        .map_err(|e| Error::new(500, format!("Could not build HTTP client: {e}")))?;

    let started = Instant::now();
    let mut response = client
        .get(&normalized)
        .header(reqwest::header::ACCEPT, "text/html, text/plain;q=0.9")
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                Error::new(504, "The website did not answer in time.")
            } else {
                Error::new(502, format!("Couldn’t reach this website: {e}"))
            }
        })?;

    let status = response.status();
    if status.is_redirection() {
        return Err(Error::new(422, "Redirects are not followed automatically. Open the final public URL directly."));
    }
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(Error::new(
            403,
            format!("This website refused access (HTTP {}). Sign-in is not available in the public reader.", status.as_u16()),
        ));
    }
    if !status.is_success() {
        return Err(Error::new(502, format!("The website returned HTTP {}.", status.as_u16())));
    }

    if let Some(ct) = response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()) {
        let lower = ct.to_ascii_lowercase();
        let ok = lower.contains("text/html") || lower.contains("application/xhtml") || lower.contains("text/plain");
        if !ok {
            return Err(Error::new(422, "Only public HTML and plain-text pages can be read here."));
        }
    }

    let mut bytes = Vec::new();
    let mut capped_bytes = false;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| Error::new(502, format!("The download stopped before finishing: {e}")))?
    {
        if bytes.len() + chunk.len() > MAX_BODY_BYTES {
            let take = MAX_BODY_BYTES.saturating_sub(bytes.len());
            bytes.extend_from_slice(&chunk[..take]);
            capped_bytes = true;
            break;
        }
        bytes.extend_from_slice(&chunk);
    }
    let duration = started.elapsed().as_millis().max(1) as i64;
    let length = bytes.len();
    let body = String::from_utf8_lossy(&bytes);
    let mut page = parse_html(&normalized, &origin, config, &body, duration, length);
    if capped_bytes {
        page.truncated = true;
    }
    Ok(page)
}

fn ci(pat: &str) -> Regex {
    RegexBuilder::new(pat).case_insensitive(true).dot_matches_new_line(true).build().expect("regex")
}

pub(crate) fn parse_html(url: &str, origin: &str, config: &Config, html: &str, duration: i64, length: usize) -> FetchedPage {
    static TITLE_RE: LazyLock<Regex> = LazyLock::new(|| ci(r"<title[^>]*>(.*?)</title>"));
    static H1_RE: LazyLock<Regex> = LazyLock::new(|| ci(r"<h1[^>]*>(.*?)</h1>"));
    static DESC_RE: LazyLock<Regex> = LazyLock::new(|| ci(r#"<meta[^>]+name\s*=\s*["']description["'][^>]*content\s*=\s*["']([^"']+)["']|<meta[^>]+content\s*=\s*["']([^"']+)["'][^>]*name\s*=\s*["']description["']"#));
    static VIEWPORT_RE: LazyLock<Regex> = LazyLock::new(|| ci(r#"<meta[^>]+name\s*=\s*["']viewport["']"#));
    static CANONICAL_RE: LazyLock<Regex> = LazyLock::new(|| ci(r#"<link[^>]+rel\s*=\s*["'][^"']*\bcanonical\b[^"']*["'][^>]*href\s*=\s*["']([^"']+)["']"#));
    static LANG_RE: LazyLock<Regex> = LazyLock::new(|| ci(r#"<html[^>]+lang\s*=\s*["']([a-zA-Z0-9-]+)["']"#));
    static STRIP_BLOCKS: LazyLock<Regex> = LazyLock::new(|| ci(r"<!--.*?-->|<(script|style|noscript|template|svg)\b[^>]*>.*?</(script|style|noscript|template|svg)>"));
    static TAG_RE: LazyLock<Regex> = LazyLock::new(|| ci(r"<[^>]+>"));
    static HREF_RE: LazyLock<Regex> = LazyLock::new(|| ci(r#"<a\b[^>]*\bhref\s*=\s*(?:"([^"]+)"|'([^']+)'|([^\s"'=<>`]+))"#));

    let raw_title = TITLE_RE
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| decode_entities(&collapse_ws(m.as_str())))
        .unwrap_or_default();
    let has_title = !raw_title.is_empty();
    let title = if has_title {
        raw_title.chars().take(180).collect()
    } else {
        origin.split("://").nth(1).unwrap_or(url).to_string()
    };

    let has_desc = DESC_RE
        .captures(html)
        .and_then(|c| c.get(1).or_else(|| c.get(2)))
        .is_some_and(|m| !m.as_str().trim().is_empty());
    let has_viewport = VIEWPORT_RE.is_match(html);
    let has_canonical = CANONICAL_RE
        .captures(html)
        .and_then(|c| c.get(1))
        .is_some_and(|m| !m.as_str().trim().is_empty());
    let has_h1 = H1_RE
        .captures(html)
        .and_then(|c| c.get(1))
        .is_some_and(|m| !collapse_ws(&TAG_RE.replace_all(m.as_str(), " ")).is_empty());
    let has_lang = LANG_RE.is_match(html);

    let checks = json!({
        "Title": has_title,
        "Description": has_desc,
        "Viewport": has_viewport,
        "Canonical": has_canonical,
        "Heading": has_h1,
        "Language": has_lang,
    });

    let without_blocks = STRIP_BLOCKS.replace_all(html, " ");
    let stripped = TAG_RE.replace_all(&without_blocks, "\n");
    let decoded = decode_entities(&stripped);
    let cleaned = normalize_lines(&decoded);
    let char_count = cleaned.chars().count();
    let truncated = char_count > MAX_PAGE_CHARS;
    let text = if truncated { cleaned.chars().take(MAX_PAGE_CHARS).collect() } else { cleaned };

    let mut links = Vec::new();
    let mut seen = HashSet::new();
    seen.insert(url.to_string());
    if let Ok(base) = Url::parse(url) {
        for cap in HREF_RE.captures_iter(html) {
            if links.len() >= MAX_LINKS {
                break;
            }
            let raw_href = cap.get(1).or_else(|| cap.get(2)).or_else(|| cap.get(3)).map(|m| m.as_str().trim()).unwrap_or("");
            if raw_href.is_empty() || raw_href.starts_with('#') || raw_href.starts_with("mailto:") || raw_href.starts_with("javascript:") {
                continue;
            }
            let Ok(mut resolved) = base.join(raw_href) else { continue };
            resolved.set_fragment(None);
            if resolved.query().is_some() {
                continue;
            }
            let candidate = resolved.as_str().to_string();
            if let Ok(cand_origin) = web::checked_origin(config, &candidate)
                && cand_origin == origin
                && public_link(&candidate)
                && seen.insert(candidate.clone())
            {
                links.push(candidate);
            }
        }
    }

    FetchedPage { url: url.to_string(), title, text, truncated, links, duration, length, checks }
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_lines(text: &str) -> String {
    let mut out = Vec::new();
    for line in text.lines() {
        let collapsed = collapse_ws(line);
        if !collapsed.is_empty() {
            out.push(collapsed);
        }
    }
    out.join("\n")
}

fn decode_entities(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
        .replace("&rsquo;", "’")
        .replace("&lsquo;", "‘")
        .replace("&rdquo;", "”")
        .replace("&ldquo;", "“")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_link_blocks_account_paths_binaries_and_encoded_separators() {
        assert!(public_link("https://example.com/about"));
        assert!(!public_link("https://example.com/login"));
        assert!(!public_link("https://example.com/oauth/callback"));
        assert!(!public_link("https://example.com/photo.png"));
        assert!(!public_link("https://example.com/docs%3fsecret=1"));
    }

    #[test]
    fn html_parser_extracts_signals_text_and_same_origin_links() {
        let cfg = Config { sites: vec!["https://example.com".into()], ..Config::default() };
        let html = r#"<!doctype html><html lang="en"><head>
            <title>Mercury &amp; Co</title>
            <meta name="description" content="Local-first team">
            <meta name="viewport" content="width=device-width">
            <link rel="canonical" href="https://example.com/">
            <script>secret()</script>
        </head><body>
            <h1>Hello World</h1>
            <p>Fast local tools.</p>
            <a href="/pricing">Pricing</a>
            <a href="/login">Login</a>
            <a href="https://other.example/x">Other</a>
            <a href="/docs?ref=1">Query</a>
        </body></html>"#;
        let page = parse_html("https://example.com/", "https://example.com", &cfg, html, 42, html.len());
        assert_eq!(page.title, "Mercury & Co");
        assert!(page.text.contains("Hello World") && page.text.contains("Fast local tools."));
        assert!(!page.text.contains("secret()"));
        assert_eq!(page.links, vec!["https://example.com/pricing"]);
        assert_eq!(page.checks["Title"], true);
        assert_eq!(page.checks["Description"], true);
        assert_eq!(page.checks["Viewport"], true);
        assert_eq!(page.checks["Canonical"], true);
        assert_eq!(page.checks["Heading"], true);
        assert_eq!(page.checks["Language"], true);
    }
}
