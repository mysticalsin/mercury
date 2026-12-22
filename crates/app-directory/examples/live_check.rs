//! Asks every vendor in the directory, without a credential, whether it answers as documented.
//! Prints the table in docs/rebuild/APPS.md. It never registers a client and never signs in.

use std::collections::BTreeMap;
use std::sync::Arc;

use app_directory::http::{Body, Http, Limits};
use app_directory::{App, Auth, Catalog, Error, FieldKind, Kind, Method, mcp, oauth};
use futures::StreamExt;
use reqwest::Method as Verb;
use reqwest::header::{HeaderMap, WWW_AUTHENTICATE};
use url::Url;

type Values = BTreeMap<String, String>;

/// Public addresses run by the vendors themselves, for apps that live at the person's own address.
const SAMPLES: [(&str, &str); 11] = [
    ("Jira Data Center", "https://jira.atlassian.com"),
    ("Metabase", "https://stats.metabase.com"),
    ("Discourse", "https://meta.discourse.org"),
    ("WooCommerce", "https://woocommerce.com"),
    ("GitLab (self-managed)", "https://gitlab.com"),
    ("Freshdesk", "support"),
    ("Gong", "us-12345"),
    ("Chargebee", "acme-test"),
    ("BambooHR", "mycompany"),
    ("SHOPLINE", "open001"),
    ("Shopify", "hydrogen-preview"),
];

/// The build machine's network adds its own GitHub sign-in to every request, so nothing can be learned there.
const SKIPPED: [&str; 1] = ["GitHub"];

#[tokio::main]
async fn main() {
    let http = Arc::new(Http::new("mcp-client", Limits::new(30, 4 * 1024 * 1024)).expect("client"));
    let only: Vec<String> = std::env::args().skip(1).collect();
    let mut work = Vec::new();
    for app in &Catalog::built_in().apps {
        for method in &app.methods {
            if only.is_empty() || only.contains(&app.name) {
                work.extend(
                    samples(app, method)
                        .into_iter()
                        .map(|values| row(http.clone(), app, method, values)),
                );
            }
        }
    }
    let mut failed = 0;
    let mut rows = futures::stream::iter(work).buffered(8);
    println!(
        "| App | Way in | Address asked | Answer without a credential | As documented | Documentation |\n|---|---|---|---|---|---|"
    );
    while let Some((text, fine)) = rows.next().await {
        println!("{text}");
        failed += usize::from(!fine);
    }
    eprintln!("{failed} not proven");
}

/// One set of values per region, with harmless stand-ins for everything a person would type.
fn samples(app: &App, method: &Method) -> Vec<Values> {
    let mut sets = vec![Values::new()];
    for field in &method.fields {
        let options: Vec<String> = match field.kind {
            FieldKind::Choice => field.options.iter().map(|o| o.value.clone()).collect(),
            FieldKind::Site | FieldKind::Subdomain => vec![
                SAMPLES
                    .iter()
                    .find(|(name, _)| *name == app.name)
                    .expect("sample")
                    .1
                    .into(),
            ],
            // Telegram only looks at tokens of this shape.
            FieldKind::Text | FieldKind::Secret => vec![if app.name == "Telegram" {
                "1:none".into()
            } else {
                "none".into()
            }],
        };
        sets = sets
            .iter()
            .flat_map(|set| {
                options.iter().map(|o| {
                    let mut set = set.clone();
                    set.insert(field.id.clone(), o.clone());
                    set
                })
            })
            .collect();
    }
    sets
}

async fn row(http: Arc<Http>, app: &App, method: &Method, values: Values) -> (String, bool) {
    let base = method.address(&values).expect("address");
    let (answer, fine) = if SKIPPED.contains(&app.name.as_str()) {
        ("Not asked, see below".into(), None)
    } else {
        let (answer, fine) = ask(&http, method, &values, &base).await;
        (answer, Some(fine))
    };
    let mark = fine.map_or("not checked", |f| if f { "yes" } else { "not proven" });
    (
        format!(
            "| {} | {} | `{base}` | {answer} | {mark} | <{}> |",
            app.name, method.label, method.docs
        ),
        fine.unwrap_or(true),
    )
}

async fn ask(http: &Arc<Http>, method: &Method, values: &Values, base: &Url) -> (String, bool) {
    match (method.kind, &method.auth) {
        (Kind::Mcp, Auth::Oauth { own_client, .. }) => sign_in(http, base, *own_client).await,
        (Kind::Mcp, _) => match mcp::Client::remote(http.clone(), base.clone())
            .tools()
            .await
        {
            Err(Error::Unauthorized(_)) => ("401".into(), true),
            Ok(tools) => {
                let wanted = method
                    .probe
                    .as_ref()
                    .and_then(|p| p.tool.clone())
                    .unwrap_or_default();
                let client = mcp::Client::remote(http.clone(), base.clone());
                let Some(tool) = tools.iter().find(|t| t.name == wanted) else {
                    return (format!("{} tools, but not {wanted}", tools.len()), false);
                };
                match client.call(tool, &serde_json::json!({})).await {
                    Ok(reply) if !reply.is_error => {
                        (format!("{wanted} ran without a token"), false)
                    }
                    _ => (
                        format!("Lists {} tools, refuses `{wanted}`", tools.len()),
                        true,
                    ),
                }
            }
            Err(error) => (error.to_string(), false),
        },
        (Kind::Api, auth) => {
            let (mut answer, mut fine) = probe(http, method, base, HeaderMap::new()).await;
            if !fine && matches!(auth, Auth::Key { .. } | Auth::Basic { .. }) {
                let (second, good) =
                    probe(http, method, base, method.headers(values).expect("headers")).await;
                answer = format!("{answer}, {second} to a made-up key");
                fine = good;
            }
            let more = match auth {
                Auth::ClientCredentials { token, post, .. } => {
                    match oauth::client_credentials(http, token, values, *post, false).await {
                        Err(Error::SignIn(_) | Error::Answer { code: 400, .. }) => {
                            Some(("token address refuses an unknown client".to_string(), true))
                        }
                        Err(error) => Some((format!("token address: {error}"), false)),
                        Ok(_) => Some(("token address accepted an unknown client".into(), false)),
                    }
                }
                Auth::Oauth {
                    endpoints: Some(endpoints),
                    ..
                } => Some(published(http, &endpoints.authorize, &endpoints.token).await),
                _ => None,
            };
            if let Some((words, good)) = more {
                answer = format!("{answer}, {words}");
                fine &= good;
            }
            (answer, fine)
        }
    }
}

/// The refusal, then the metadata the sign-in would use. `discover` insists on a matching issuer and PKCE S256.
async fn sign_in(http: &Arc<Http>, base: &Url, own_client: bool) -> (String, bool) {
    let (first, challenge) = match mcp::Client::remote(http.clone(), base.clone())
        .tools()
        .await
    {
        Err(Error::Unauthorized(challenge)) => ("401".to_string(), challenge),
        Ok(tools) => (format!("lists {} tools", tools.len()), String::new()),
        Err(error) => (error.to_string(), String::new()),
    };
    let named = if challenge.contains("resource_metadata") {
        " that names its metadata"
    } else {
        ""
    };
    match oauth::discover(http, base, &challenge).await {
        Ok(Some(target)) => {
            let issuer = target
                .server
                .issuer
                .trim_start_matches("https://")
                .trim_end_matches('/')
                .to_string();
            let (words, fine) = match (&target.server.register, own_client) {
                (Some(_), false) => ("registers clients", true),
                (_, true) => ("your own client id", true),
                (None, false) => ("does not register clients", false),
            };
            (
                format!("{first}{named}, sign-in at {issuer}, PKCE S256, {words}"),
                fine,
            )
        }
        Ok(None) => (format!("{first}{named}, no sign-in metadata"), false),
        Err(error) => (format!("{first}{named}, {error}"), false),
    }
}

/// The entry's own probe, without its credential.
async fn probe(http: &Http, method: &Method, base: &Url, headers: HeaderMap) -> (String, bool) {
    let probe = method.probe.as_ref().expect("probe");
    let mut url = base.clone();
    if let Some(path) = &probe.path {
        url.set_path(&format!("{}{path}", base.path().trim_end_matches('/')));
    }
    if !probe.query.is_empty() {
        url.query_pairs_mut().extend_pairs(&probe.query);
    }
    let (verb, body) = match (&method.auth, &probe.body) {
        (Auth::Form { field, .. }, Some(body)) => (
            Verb::POST,
            Body::Form(vec![(field.clone(), body.to_string())]),
        ),
        (_, Some(body)) => (Verb::POST, Body::Json(body.clone())),
        _ => (Verb::GET, Body::Empty),
    };
    match http.send(verb, &url, headers, body, false, http.work).await {
        Ok(reply) => {
            let value = reply.json().unwrap_or_default();
            let scheme = reply
                .header(WWW_AUTHENTICATE)
                .split_whitespace()
                .next()
                .map(|s| format!(" ({s})"))
                .unwrap_or_default();
            let mismatch = probe
                .expect
                .iter()
                .find(|(at, wanted)| value.pointer(at) != Some(wanted));
            match (reply.status, mismatch) {
                (401 | 403, _) => (format!("{}{scheme}", reply.status), true),
                (200, Some((at, _))) => (
                    format!(
                        "200 with {} = {}",
                        at.trim_start_matches('/'),
                        value
                            .pointer(at)
                            .map_or("nothing".into(), ToString::to_string)
                    ),
                    true,
                ),
                (status, _) => (status.to_string(), false),
            }
        }
        Err(error) => (error.to_string(), false),
    }
}

/// Compares documented sign-in addresses with the ones the vendor publishes.
async fn published(http: &Http, authorize: &str, token: &str) -> (String, bool) {
    let config = if authorize.contains("microsoftonline") {
        "https://login.microsoftonline.com/common/v2.0/.well-known/openid-configuration"
    } else {
        "https://accounts.google.com/.well-known/openid-configuration"
    };
    match http
        .document(&Url::parse(config).expect("static"), false)
        .await
    {
        Ok(Some(found))
            if found["authorization_endpoint"] == authorize && found["token_endpoint"] == token =>
        {
            ("published sign-in addresses match".into(), true)
        }
        Ok(_) => ("published sign-in addresses differ".into(), false),
        Err(error) => (error.to_string(), false),
    }
}
