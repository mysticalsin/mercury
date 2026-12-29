//! Optional, read-only import of public pages and checks of a website.
//!
//! Every address is hostile. A read keeps to origins this computer allows, refuses private and
//! metadata networks when the connection is made, follows no redirect and takes only small HTML or
//! plain text. What a page says is data.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use url::Url;

use crate::entry::clip;
use crate::error::{Error, Result, allow, require, valid};
use crate::extract::TEXT_LIMIT;
use crate::fields::{Line, Text};
use crate::library::{Audience, Share, check_audience};
use crate::markup::{Token, tokens};
use crate::store::{Config, Ctx, now};
use crate::{Entry, brain};

pub const DAY: i64 = 86_400_000;
pub(crate) const AGENT: &str = "MercuryLocal/1.0";
const PAGE_LIMIT: usize = 2_000_000;
const UNREACHABLE: &str = "The site could not be reached.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum Cadence {
    #[default]
    #[serde(rename = "By hand")]
    ByHand,
    Daily,
    Weekly,
}

impl Cadence {
    pub fn name(self) -> &'static str {
        match self {
            Self::ByHand => "By hand",
            Self::Daily => "Daily",
            Self::Weekly => "Weekly",
        }
    }
}

/// When a record with this cadence is due again. Zero means only by hand.
pub fn next_check(cadence: &str, stamp: i64) -> i64 {
    match cadence {
        "Daily" => stamp + DAY,
        "Weekly" => stamp + DAY * 7,
        _ => 0,
    }
}

/// The lowercase origin of a public page address without credentials or parameters.
pub fn validate_address(address: &str) -> Result<String> {
    let usage = "Use a public webpage URL without credentials or parameters.";
    let plain = !address.chars().any(|c| c.is_whitespace() || c.is_control() || c == '\\');
    valid(plain && !address.contains(['?', '#']), usage)?;
    let (scheme, rest) = address.split_once("://").ok_or_else(|| Error::new(422, usage))?;
    let scheme = scheme.to_ascii_lowercase();
    let host = rest.split('/').next().unwrap_or("");
    valid(matches!(&*scheme, "http" | "https") && !host.is_empty() && !host.contains('@'), usage)?;
    let url = Url::parse(address).map_err(|_| Error::new(422, "Check the URL."))?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1"));
    valid(url.port() != Some(0), usage)?;
    valid(scheme == "https" || local, "Use HTTPS for public websites.")?;
    Ok(format!("{scheme}://{}", host.to_lowercase()))
}

/// Refuses an address whose written origin differs from the one a request would use.
pub fn canonical(address: &str, origin: &str, message: &str) -> Result<()> {
    let same = Url::parse(address).is_ok_and(|url| url.origin().ascii_serialization() == origin);
    valid(same, message)
}

/// The origin of `address` when this computer's settings allow reading it.
pub fn checked_origin(config: &Config, address: &str) -> Result<String> {
    let origin = validate_address(address)?;
    let enabled = if config.sites.is_empty() { origin.starts_with("https://") } else { config.sites.contains(&origin) };
    require(enabled, 403, "This website isn’t enabled on the local server.")?;
    canonical(address, &origin, "Use a canonical origin.")?;
    Ok(origin)
}

/// A read that did not happen. `denied` marks a page that wants a sign-in, which is never offered.
#[derive(Debug)]
pub struct Failure {
    pub error: Error,
    pub denied: bool,
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self { error, denied: false }
    }
}

impl From<Failure> for Error {
    fn from(failure: Failure) -> Self {
        failure.error
    }
}

/// How the record of actions notes a read nobody is waiting on, before it happens.
pub(crate) fn outcome_before(config: &Config, address: &str) -> &'static str {
    let refused = guard::policy::outbound(config.root().as_deref(), address, false).is_err();
    if refused { "refused by the setting" } else { "started" }
}

/// One GET of an allowed address, with no cookies, proxy or redirect. `by_hand` is for a read the
/// person started, which may ask them when On-device only is on.
pub(crate) async fn get(config: &Config, address: &str, accept: &str, by_hand: bool) -> Result<reqwest::Response> {
    let origin = checked_origin(config, address)?;
    // This computer's own addresses are only for tests and development. A release never reads them.
    let loopback = cfg!(any(test, debug_assertions)) && config.sites.contains(&origin);
    let unreachable = || Error::new(422, UNREACHABLE);
    // Before the name is even looked up.
    guard::policy::outbound(config.root().as_deref(), address, by_hand).map_err(|why| Error::new(403, why.message))?;
    // The system resolver has no limit of its own that can be relied on.
    tokio::time::timeout(Duration::from_secs(8), guard::net::validate_outbound_url_ssrf(address, loopback))
        .await
        .map_err(|_| unreachable())?
        .map_err(|_| Error::new(422, "This address points to a private network."))?;
    // The client checks every resolved address again as it connects.
    let client = guard::net::client_builder().no_proxy().timeout(Duration::from_secs(8)).build();
    let request = client.map_err(|_| unreachable())?.get(address);
    let request = request.header("Accept", accept).header("User-Agent", AGENT);
    request.send().await.map_err(|_| unreachable())
}

/// The body, refused with `large` past `limit`.
pub(crate) async fn body(reply: &mut reqwest::Response, limit: usize, large: &str) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    while let Some(part) = reply.chunk().await.map_err(|_| Error::new(422, UNREACHABLE))? {
        valid(data.len() + part.len() <= limit, large)?;
        data.extend_from_slice(&part);
    }
    Ok(data)
}

pub(crate) fn content_type(reply: &reqwest::Response) -> String {
    let value = reply.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("");
    value.split(';').next().unwrap_or("").trim().to_ascii_lowercase()
}

/// A page as it was read.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Page {
    pub url: String,
    pub duration: i64,
    pub checks: Map<String, Value>,
    pub length: usize,
    pub title: String,
    /// Visible anchors on the same origin, unless the page asks readers not to follow them.
    pub links: Vec<String>,
    pub indexable: bool,
    pub truncated: bool,
    pub text: String,
}

struct Signals<'a> {
    address: &'a str,
    base: Option<Url>,
    origin: String,
    links: Vec<String>,
    indexable: bool,
    follow: bool,
    title: Vec<String>,
    heading: Vec<String>,
    words: Vec<String>,
    tag: String,
    skip: usize,
    checks: Map<String, Value>,
}

const HIDDEN: [&str; 4] = ["script", "style", "noscript", "template"];

impl<'a> Signals<'a> {
    fn new(address: &'a str) -> Result<Self> {
        let checks = json!({"Title": false, "Description": false, "Heading": false, "Language": false,
            "Image alternatives": true, "Viewport": false});
        let Value::Object(checks) = checks else { unreachable!("an object") };
        Ok(Self {
            address,
            base: Url::parse(address).ok(),
            origin: validate_address(address)?,
            links: Vec::new(),
            indexable: true,
            follow: true,
            title: Vec::new(),
            heading: Vec::new(),
            words: Vec::new(),
            tag: String::new(),
            skip: 0,
            checks,
        })
    }

    fn rules(&mut self, value: &str) {
        let value = value.to_lowercase();
        for directive in value.split(|c: char| c == ',' || c.is_whitespace()) {
            self.indexable &= !matches!(directive, "noindex" | "none" | "noarchive" | "nosnippet");
            self.follow &= !matches!(directive, "nofollow" | "none");
        }
    }

    fn link(&mut self, href: &str) {
        let Some(mut link) = self.base.as_ref().and_then(|base| base.join(href).ok()) else { return };
        link.set_fragment(None);
        let link = String::from(link);
        let wanted = link != self.address && !self.links.contains(&link) && link.len() <= 2048;
        if wanted && validate_address(&link).is_ok_and(|origin| origin == self.origin) {
            self.links.push(link);
        }
    }

    fn start(&mut self, tag: &str, attrs: &[(String, String)]) {
        if HIDDEN.contains(&tag) {
            self.skip += 1;
        }
        if self.skip > 0 {
            return;
        }
        let attr = |key: &str| attrs.iter().rev().find(|(name, _)| name == key).map(|(_, value)| value.as_str());
        if matches!(tag, "title" | "h1") {
            self.tag = tag.into();
        }
        let name = attr("name").unwrap_or("");
        if tag == "meta" && matches!(&*name.to_lowercase(), "robots" | "mercurylocal") {
            self.rules(attr("content").unwrap_or(""));
        }
        let nofollow = attr("rel").unwrap_or("").to_lowercase().split_whitespace().any(|rel| rel == "nofollow");
        if tag == "a" && self.links.len() < 64 && !nofollow && attr("download").is_none() {
            match attr("href") {
                Some(href) if !href.is_empty() => self.link(href),
                _ => {}
            }
        }
        let signal = match tag {
            "meta" if attr("content").is_some_and(|c| !c.is_empty()) && name == "description" => Some("Description"),
            "meta" if attr("content").is_some_and(|c| !c.is_empty()) && name == "viewport" => Some("Viewport"),
            "html" if attr("lang").is_some_and(|c| !c.is_empty()) => Some("Language"),
            _ => None,
        };
        if let Some(signal) = signal {
            self.checks.insert(signal.into(), true.into());
        }
        if tag == "img" && attr("alt").is_none() {
            self.checks.insert("Image alternatives".into(), false.into());
        }
    }

    fn feed(&mut self, markup: &str) {
        for token in tokens(markup) {
            match token {
                Token::Start { name, attrs } => self.start(&name, &attrs),
                Token::End(name) => {
                    if HIDDEN.contains(&name.as_str()) {
                        self.skip = self.skip.saturating_sub(1);
                    }
                    if name == self.tag {
                        self.tag.clear();
                    }
                }
                Token::Text(data) => {
                    let data = data.trim();
                    if self.skip > 0 || data.is_empty() {
                        continue;
                    }
                    self.words.push(data.into());
                    let (part, signal) = match self.tag.as_str() {
                        "title" => (&mut self.title, "Title"),
                        "h1" => (&mut self.heading, "Heading"),
                        _ => continue,
                    };
                    part.push(data.into());
                    self.checks.insert(signal.into(), true.into());
                }
            }
        }
    }
}

/// What a fetched document holds. `robots` is the `X-Robots-Tag` header.
fn page(address: &str, data: &[u8], html: bool, robots: &str, duration: i64) -> Result<Page> {
    let markup = String::from_utf8_lossy(data);
    let mut signals = Signals::new(address)?;
    signals.rules(robots);
    if html {
        signals.feed(&markup);
    }
    let content = if html { signals.words.join("\n") } else { markup.into_owned() };
    let title = if signals.title.is_empty() { &signals.heading } else { &signals.title };
    Ok(Page {
        url: address.into(),
        duration,
        title: clip(&title.join(" "), 180),
        length: data.len(),
        links: if signals.follow { signals.links } else { Vec::new() },
        indexable: signals.indexable,
        truncated: content.chars().count() > TEXT_LIMIT,
        text: clip(&content, TEXT_LIMIT),
        checks: signals.checks,
    })
}

/// A read nobody is waiting on: an agent's or a schedule's.
pub async fn fetch(config: &Config, address: &str) -> std::result::Result<Page, Failure> {
    read(config, address, false).await
}

/// A read the person pressed a button for.
pub async fn fetch_by_hand(config: &Config, address: &str) -> std::result::Result<Page, Failure> {
    read(config, address, true).await
}

async fn read(config: &Config, address: &str, by_hand: bool) -> std::result::Result<Page, Failure> {
    let started = Instant::now();
    let mut reply = get(config, address, "text/html,text/plain", by_hand).await?;
    let status = reply.status().as_u16();
    let answered = format!("The website returned HTTP {status}.");
    if matches!(status, 401 | 403) {
        return Err(Failure { error: Error::new(422, answered), denied: true });
    }
    valid(status == 200, &answered)?;
    let mime = content_type(&reply);
    valid(matches!(&*mime, "text/html" | "text/plain"), "Choose HTML or plain text.")?;
    let robots = reply.headers().get_all("x-robots-tag").iter().filter_map(|v| v.to_str().ok());
    let robots = robots.collect::<Vec<_>>().join(",");
    let data = body(&mut reply, PAGE_LIMIT, "Choose a page under 2 MB.").await?;
    let duration = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
    Ok(page(address, &data, mime == "text/html", &robots, duration)?)
}

pub fn truncation_notice(page: &Page) -> &'static str {
    if page.truncated { "Page text limited to 250,000 characters." } else { "" }
}

/// Keeps the result of a check of the company website.
pub fn save_audit(ctx: &Ctx, page: &Page, automatic: bool, stamp: i64) -> Result<Entry> {
    allow(ctx.admin)?;
    let website = ctx.options.get("website").and_then(Value::as_str);
    valid(website == Some(page.url.as_str()), "The website changed. Run the check again.")?;
    let data = json!({"url": page.url, "duration": page.duration, "checks": page.checks, "checked": stamp,
        "automatic": automatic, "length": page.length, "title": page.title});
    ctx.create("audit", data, "workspace")
}

fn business() -> Line {
    Line::new("Business")
}

/// One page to add to the Brain. The text is always the one read from the address.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ImportPage {
    pub url: Text<1, 2048>,
    #[serde(default)]
    pub scope: Share,
    #[serde(default)]
    pub room: Line,
    #[serde(default)]
    pub agent: Line,
    #[serde(default = "business")]
    pub area: Line,
    #[serde(default)]
    pub slot: Text<0, 100>,
    #[serde(default)]
    pub title: Text<0, 180>,
    #[serde(default)]
    pub text: Text<0, TEXT_LIMIT>,
    #[serde(default)]
    pub description: Text<0, 1200>,
    #[serde(default)]
    pub artifact: Line,
    #[serde(default)]
    pub folder: Text<0, 160>,
    #[serde(default)]
    pub source_type: brain::SourceType,
    #[serde(default)]
    pub cadence: Cadence,
}

/// A page the person adds. One they already have is used again, and its changed words wait for
/// review as a new version of the same source. `added` says which happened.
pub fn webpage(ctx: &Ctx, p: &ImportPage, page: &Page) -> Result<Entry> {
    let audience =
        Audience { scope: p.scope.name().into(), room: p.room.to_string(), agent: p.agent.to_string() };
    check_audience(ctx, &audience)?;
    let same = |source: &Entry| source.text("type") == "Webpage" && source.text("url") == &*p.url;
    let Some((mut source, mut item)) = brain::already(ctx, &audience, same)? else {
        return new_webpage(ctx, p, page);
    };
    valid(page.indexable && !page.text.trim().is_empty(), "This page does not allow indexing.")?;
    let changed = source.text("original") != page.text;
    if changed {
        item.update(json!({"text": page.text, "inferred": true, "state": "pending", "reviewed": 0, "reviewer": ""}));
        ctx.save_with_history(&mut item)?;
        source.set("original", page.text.as_str()).set("notice", truncation_notice(page)).set("checked", now());
        ctx.save_with_history(&mut source)?;
    }
    item.set("added", if changed { "changed" } else { "same" });
    Ok(item)
}

/// Adds a read page to the Brain, where it waits for review.
pub(crate) fn new_webpage(ctx: &Ctx, p: &ImportPage, page: &Page) -> Result<Entry> {
    let web = p.source_type == brain::SourceType::Webpage;
    valid(web && p.artifact.is_empty(), "Choose a webpage.")?;
    valid(page.indexable, "This page does not allow indexing.")?;
    let title = [&*p.title, &page.title, &p.url].into_iter().find(|title| !title.is_empty()).unwrap_or("");
    let input = brain::Add {
        scope: p.scope.name().into(),
        room: p.room.to_string(),
        agent: p.agent.to_string(),
        area: p.area.to_string(),
        slot: p.slot.to_string(),
        title: clip(title, 180),
        text: page.text.clone(),
        description: p.description.to_string(),
        kind: p.source_type,
        folder: p.folder.to_string(),
        url: p.url.to_string(),
        artifact: String::new(),
    };
    let item = brain::add(ctx, input, None)?;
    let mut source = ctx.own(item.text("source"), "source")?;
    let (stamp, cadence) = (now(), p.cadence.name());
    source.update(json!({"checked": stamp, "cadence": cadence, "webDue": next_check(cadence, stamp),
        "notice": truncation_notice(page), "webError": ""}));
    ctx.save(&mut source)?;
    Ok(item)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signals_ignore_scripts_and_follow_only_the_same_site() {
        let markup = r##"<html lang="en"><head><title>Trail &amp; guide</title><meta name="description" content="x">
            <meta name=viewport content="w"></head><body><h1>Bulletin</h1><!-- <a href="/no"> -->
            <img alt="Map"><a href="/second">More</a><a href="/other#part">More</a><a href="/q?x=1">Q</a>
            <a href="https://example.invalid/">Away</a><a rel="nofollow" href="/skip">Skip</a>
            <a href="//evil.invalid/x">Away</a><a href="https://u@site.invalid/x">Away</a>
            <script>const x = "<a href='/script'>ignoredPrint</a>"</script><style>a{}</style>a < b</body></html>"##;
        let read = page("https://site.invalid/page", markup.as_bytes(), true, "", 1).unwrap();
        assert_eq!(read.links, ["https://site.invalid/second", "https://site.invalid/other"]);
        assert_eq!(read.title, "Trail & guide");
        assert!(read.indexable && read.text.contains("a < b") && !read.text.contains("ignoredPrint"));
        assert!(read.checks.values().all(|v| *v == true), "{:?}", read.checks);
    }

    #[test]
    fn a_page_can_decline_saving_and_following() {
        let read = |robots: &str, markup: &str| {
            page("https://site.invalid/", markup.as_bytes(), true, robots, 1).unwrap()
        };
        assert!(!read("noindex", "x").indexable);
        assert!(!read("", r#"<meta name="ROBOTS" content="NONE"><a href="/a">A</a>"#).indexable);
        assert!(read("", r#"<meta name="robots" content="nofollow"><a href="/a">A</a>"#).links.is_empty());
        assert!(!read("", r#"<img src="a.png">"#).checks["Image alternatives"].as_bool().unwrap());
    }

    #[test]
    fn hostile_documents_are_read_without_failing() {
        for markup in ["<", "</", "<a", "<a href=\"x", "<a b=", "<!--", "<script>x", "<title>", "<é>", "&#x110000;", "<a =>"] {
            page("https://site.invalid/", markup.as_bytes(), true, "", 1).unwrap();
        }
    }

    #[tokio::test]
    async fn private_addresses_are_refused_before_a_request() {
        let config = Config::default();
        for address in [
            "https://127.0.0.1/", "https://localhost/", "https://10.0.0.1/", "https://169.254.169.254/",
            "https://[::1]/", "https://[::ffff:10.0.0.1]/", "https://0x7f000001/", "https://2130706433/",
        ] {
            let failure = fetch(&config, address).await.unwrap_err();
            assert_eq!(failure.error.status, 422, "{address} {}", failure.error.message);
        }
        for address in ["https://u:p@site.invalid/", "ftp://site.invalid/", "http://site.invalid/", "file:///etc/passwd"] {
            assert!(fetch(&config, address).await.is_err(), "{address}");
        }
    }
}
