//! The two addresses that strangers ask without a sign-in: a signed message that starts a schedule,
//! and a published page.

use reqwest::Response;
use ring::hmac;
use serde_json::{Value, json};

use crate::case::{Browser, Case, refused};

fn seconds() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

fn signature(key: &str, time: i64, body: &str) -> String {
    let secret = hmac::Key::new(hmac::HMAC_SHA256, key.as_bytes());
    let signed = hmac::sign(&secret, format!("{time}.{body}").as_bytes());
    let hex: String = signed.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256={hex}")
}

/// The path of an address the server gave out.
fn path(address: &str) -> String {
    let after = address.split_once("://").unwrap().1;
    after[after.find('/').unwrap()..].to_string()
}

/// A program outside, with no cookie and no page of the server.
async fn send(case: &Case, address: &str, key: &str, time: i64, body: &str) -> Response {
    let request = case.browser().bare(reqwest::Method::POST, &path(address));
    let request = request.header("x-mercury-time", time.to_string());
    let request = request.header("x-mercury-signature", signature(key, time, body));
    request.body(body.to_string()).send().await.unwrap()
}

async fn visit(case: &Case, address: &str) -> Response {
    case.browser().bare(reqwest::Method::GET, &path(address)).send().await.unwrap()
}

struct Studio {
    case: Case,
    owner: Browser,
    member: Browser,
    workspace: String,
}

impl Studio {
    async fn open() -> Self {
        let case = Case::new().await;
        let (owner, member, workspace) = case.two().await;
        Self { case, owner, member, workspace }
    }

    async fn allow(&self, hooks: bool, pages: bool) {
        self.owner.act(&self.workspace, "links.allow", json!({"hooks": hooks, "pages": pages})).await;
    }

    async fn items(&self) -> Vec<Value> {
        let seen = self.owner.get(&format!("/api/w/{}", self.workspace)).await;
        seen["entries"].as_array().unwrap().clone()
    }

    async fn schedule(&self) -> String {
        let items = self.items().await;
        let lead = items.iter().find(|item| item["kind"] == "agent" && item["lead"] == true).unwrap();
        let fields = json!({"name": "Orders", "prompt": "Look at the new order.", "agent": lead["id"]});
        let made = self.owner.act(&self.workspace, "schedule.save", fields).await;
        made["id"].as_str().unwrap().to_string()
    }

    async fn hook(&self) -> (String, String, String) {
        let schedule = self.schedule().await;
        let made = self.owner.act(&self.workspace, "hook.make", json!({"schedule": schedule})).await;
        let text = |key: &str| made[key].as_str().unwrap().to_string();
        (schedule, text("address"), text("key"))
    }

    async fn page(&self, text: &str) -> (String, i64) {
        let fields = json!({"name": "Opening hours", "text": text, "type": "Pages"});
        let made = self.owner.act(&self.workspace, "artifact.create", fields).await;
        (made["id"].as_str().unwrap().to_string(), made["version"].as_i64().unwrap())
    }

    async fn publish(&self, page: &str, version: i64) -> (String, String) {
        let fields = json!({"page": page, "version": version, "days": 7});
        let made = self.owner.act(&self.workspace, "page.publish", fields).await;
        (made["id"].as_str().unwrap().to_string(), made["address"].as_str().unwrap().to_string())
    }

    async fn refused_act(&self, who: &Browser, op: &str, body: Value, status: u16) -> Value {
        refused(who.try_post(&format!("/api/w/{}/action/{op}", self.workspace), body).await, status).await
    }
}

#[tokio::test]
async fn a_schedule_starts_only_for_a_message_signed_with_its_key() {
    let studio = Studio::open().await;
    studio.allow(true, false).await;
    let (schedule, address, key) = studio.hook().await;
    let case = &studio.case;
    assert!(address.starts_with(&format!("{}/api/hooks/", case.public)), "{address}");
    let listed = studio.owner.act(&studio.workspace, "links.list", json!({})).await;
    assert_eq!(listed["hooks"][0]["address"], address.as_str());
    assert!(!listed.to_string().contains(&key), "the key is shown once");

    // Every reason to say no reads the same as an address that was never made.
    let never = format!("{}/api/hooks/{}", case.public, "0".repeat(64));
    let unknown = refused(send(case, &never, &key, seconds(), "Order 7").await, 404).await;
    let wrong = refused(send(case, &address, "not the key", seconds(), "Order 7").await, 404).await;
    let old = refused(send(case, &address, &key, seconds() - 3600, "Order 7").await, 404).await;
    let early = refused(send(case, &address, &key, seconds() + 3600, "Order 7").await, 404).await;
    assert_eq!([&wrong, &old, &early], [&unknown; 3]);
    refused(visit(case, &address).await, 404).await;
    let large = "x".repeat(16 * 1024 + 1);
    for to in [&address, &never] {
        refused(send(case, to, &key, seconds(), &large).await, 413).await;
    }
    assert!(!studio.items().await.iter().any(|item| item["kind"] == "job"), "nothing started");

    let time = seconds();
    assert_eq!(send(case, &address, &key, time, "Order 7").await.status(), 202);
    refused(send(case, &address, &key, time, "Order 7").await, 409).await;
    let items = studio.items().await;
    let jobs: Vec<_> = items.iter().filter(|item| item["kind"] == "job").collect();
    assert_eq!(jobs.len(), 1, "once per message");
    assert_eq!(jobs[0]["trigger"], "From outside");
    assert_eq!(jobs[0]["schedule"], schedule.as_str());
    assert_eq!(jobs[0]["prompt"], "Look at the new order.");
    assert_eq!(jobs[0]["outsideMessage"], "Order 7");

    // A new key ends the old one, and Stop ends the address.
    let made = studio.owner.act(&studio.workspace, "hook.make", json!({"schedule": schedule})).await;
    assert_eq!(made["address"], address.as_str());
    let new = made["key"].as_str().unwrap();
    assert_ne!(new, key);
    refused(send(case, &address, &key, seconds(), "Order 8").await, 404).await;
    studio.owner.act(&studio.workspace, "hook.stop", json!({"schedule": schedule})).await;
    refused(send(case, &address, new, seconds(), "Order 9").await, 404).await;
}

#[tokio::test]
async fn an_address_takes_sixty_messages_an_hour() {
    let studio = Studio::open().await;
    studio.allow(true, false).await;
    let (_, address, key) = studio.hook().await;
    for number in 0..60 {
        let status = send(&studio.case, &address, &key, seconds(), &format!("Order {number}")).await.status();
        assert!(status == 202 || status == 409, "{number}: {status}");
    }
    refused(send(&studio.case, &address, &key, seconds(), "One more").await, 429).await;
}

#[tokio::test]
async fn a_visitor_who_asks_too_often_is_refused_before_anything_is_looked_up() {
    let case = Case::new().await;
    let address = format!("{}/p/{}", case.public, "0".repeat(64));
    for _ in 0..120 {
        assert_eq!(visit(&case, &address).await.status(), 404);
    }
    refused(visit(&case, &address).await, 429).await;
    case.let_pass(61_000);
    refused(visit(&case, &address).await, 404).await;
}

#[tokio::test]
async fn a_public_page_is_the_published_version_in_one_closed_document() {
    let studio = Studio::open().await;
    studio.allow(false, true).await;
    let text = "# Hours\n\nOpen **Monday**. <script>alert(1)</script>\n\n[Our site](https://example.invalid/x)\n\n\
                ![Front](mercury:file/abc)\n\n```notes\nDo not say this.\n```";
    let (page, version) = studio.page(text).await;
    let (id, address) = studio.publish(&page, version).await;
    let case = &studio.case;

    let response = visit(case, &address).await;
    assert_eq!(response.status(), 200);
    let policy = response.headers()["content-security-policy"].to_str().unwrap().to_string();
    assert!(policy.starts_with("default-src 'none'; style-src 'sha256-"), "{policy}");
    for part in ["form-action 'none'", "frame-ancestors 'none'", "sandbox"] {
        assert!(policy.contains(part), "{policy}");
    }
    assert!(response.headers().get("set-cookie").is_none());
    let document = response.text().await.unwrap();
    assert!(document.contains("<strong>Monday</strong>"), "{document}");
    for absent in ["<script", "<a ", "href=", "src=", "<form", "mercury:file", "Do not say this", "Studio"] {
        assert!(!document.contains(absent), "{absent}: {document}");
    }

    // Later writing stays inside until it is published again.
    let change = json!({"id": page, "version": version, "name": "Opening hours", "text": "Closed for good."});
    studio.owner.act(&studio.workspace, "artifact.edit", change).await;
    assert_eq!(visit(case, &address).await.text().await.unwrap(), document);

    let never = format!("{}/p/{}", case.public, "0".repeat(64));
    let unknown = refused(visit(case, &never).await, 404).await;
    studio.owner.act(&studio.workspace, "page.unpublish", json!({"id": id})).await;
    assert_eq!(refused(visit(case, &address).await, 404).await, unknown);
}

#[tokio::test]
async fn a_public_page_ends_on_its_date_and_with_its_page() {
    let studio = Studio::open().await;
    studio.allow(false, true).await;
    let (other, version) = studio.page("Open tomorrow.").await;
    let (_, address) = studio.publish(&other, version).await;
    assert_eq!(visit(&studio.case, &address).await.status(), 200);
    studio.owner.act(&studio.workspace, "artifact.delete", json!({"id": other, "version": version})).await;
    refused(visit(&studio.case, &address).await, 404).await;

    let (page, version) = studio.page("Open today.").await;
    let (_, address) = studio.publish(&page, version).await;
    assert_eq!(visit(&studio.case, &address).await.status(), 200);
    studio.case.let_pass(8 * 86_400_000);
    refused(visit(&studio.case, &address).await, 404).await;
}

#[tokio::test]
async fn both_are_off_until_an_admin_allows_them_and_switching_off_ends_what_there_is() {
    let studio = Studio::open().await;
    let schedule = studio.schedule().await;
    let (page, version) = studio.page("Open today.").await;
    let publish = json!({"page": page, "version": version, "days": 7});
    studio.refused_act(&studio.owner, "hook.make", json!({"schedule": schedule}), 403).await;
    studio.refused_act(&studio.owner, "page.publish", publish, 403).await;
    let both = json!({"hooks": true, "pages": true});
    studio.refused_act(&studio.member, "links.allow", both, 403).await;

    studio.allow(true, true).await;
    // Somebody else's schedule and page are not theirs to open to the world.
    studio.refused_act(&studio.member, "hook.make", json!({"schedule": schedule}), 404).await;
    let (schedule, hook, key) = studio.hook().await;
    let (_, address) = studio.publish(&page, version).await;
    studio.refused_act(&studio.member, "hook.stop", json!({"schedule": schedule}), 404).await;
    let listed = studio.member.act(&studio.workspace, "links.list", json!({})).await;
    assert_eq!((&listed["hooks"], &listed["pages"]), (&json!([]), &json!([])));

    studio.allow(false, false).await;
    studio.allow(true, true).await;
    refused(visit(&studio.case, &address).await, 404).await;
    refused(send(&studio.case, &hook, &key, seconds(), "Order").await, 404).await;
}
