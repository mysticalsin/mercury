//! Every entry in the directory is complete and safe to use.

use std::collections::{BTreeSet, HashSet};

use app_directory::*;
use url::Url;

fn placeholders(text: &str) -> Vec<String> {
    text.split('{')
        .skip(1)
        .filter_map(|p| p.split_once('}').map(|(id, _)| id.to_string()))
        .collect()
}

fn templates(method: &Method) -> Vec<String> {
    let mut all = vec![method.url.clone()];
    match &method.auth {
        Auth::Key { headers } => all.extend(headers.values().cloned()),
        Auth::Basic { user, password } => all.extend([user.clone(), password.clone()]),
        Auth::ClientCredentials { token, .. } => {
            all.extend([token.clone(), "{client_id}{client_secret}".into()])
        }
        Auth::Form { credentials, .. } => all.extend(credentials.values().cloned()),
        Auth::Oauth {
            own_client: true, ..
        } => all.push("{client_id}".into()),
        Auth::Oauth { .. } | Auth::None => {}
    }
    all
}

#[test]
fn all_listed_apps_are_present_once() {
    let apps = &Catalog::built_in().apps;
    let names: HashSet<&str> = apps.iter().map(|a| a.name.as_str()).collect();
    assert_eq!((apps.len(), names.len()), (83, 83));
    // Announced, not offered.
    for name in [
        "Basecamp",
        "Bitbucket",
        "Bitly",
        "Box",
        "ClickUp",
        "Close",
        "Discord",
        "Docusign",
        "Eventbrite",
        "Harvest",
        "Help Scout",
        "Mailchimp",
        "Miro",
        "monday.com",
        "PayPal",
        "Pipedrive",
        "Productboard",
        "Reddit",
        "Smartsheet",
        "Square",
        "Todoist",
        "Trello",
        "Typeform",
        "Vimeo",
        "WordPress.com",
        "Wrike",
        "Zendesk",
    ] {
        assert!(!names.contains(name), "{name}");
    }
    let categories: BTreeSet<&str> = apps.iter().map(|a| a.category.as_str()).collect();
    let wanted = [
        "Analytics & SEO",
        "Automation",
        "CRM, sales & calls",
        "Customer support",
        "Developer & ops",
        "Docs, files & knowledge",
        "Email & calendar",
        "Finance & commerce",
        "HR & recruiting",
        "Marketing & email",
        "Messaging & social",
        "Projects & code",
    ];
    assert_eq!(categories, BTreeSet::from(wanted));
}

#[test]
fn every_way_in_is_complete() {
    for app in &Catalog::built_in().apps {
        assert!(!app.methods.is_empty(), "{}", app.name);
        for method in &app.methods {
            let at = format!("{} {}", app.name, method.id);
            let ids: BTreeSet<String> = method.fields.iter().map(|f| f.id.clone()).collect();
            let mut used: BTreeSet<String> = templates(method)
                .iter()
                .flat_map(|t| placeholders(t))
                .collect();
            assert!(used.is_subset(&ids), "{at}: {used:?} {ids:?}");
            used.insert("client_secret".into());
            assert!(
                ids.is_subset(&used),
                "{at}: a field is asked for but never used"
            );
            for page in std::iter::once(&method.docs).chain(&method.get) {
                assert_eq!(Url::parse(page).unwrap().scheme(), "https", "{at}");
            }
            if method.kind == Kind::Api {
                assert!(
                    method
                        .probe
                        .as_ref()
                        .is_some_and(|p| p.path.is_some() || p.body.is_some()),
                    "{at} has no probe"
                );
                assert!(
                    method.get.is_some() || method.id != "key",
                    "{at} does not say where the key comes from"
                );
            }
            for field in &method.fields {
                assert_eq!(
                    field.kind == FieldKind::Choice,
                    !field.options.is_empty(),
                    "{at}"
                );
                let hidden = !["client_id", "username", "email", "sid"]
                    .contains(&field.id.as_str())
                    && field.kind == FieldKind::Text;
                assert!(!hidden, "{at}: {} would be stored in clear text", field.id);
            }
            let words = format!(
                "{} {} {}",
                method.label,
                method.note.clone().unwrap_or_default(),
                method
                    .fields
                    .iter()
                    .map(|f| f.label.clone())
                    .collect::<String>()
            );
            assert!(!words.contains('\u{2014}') && !words.contains('!'), "{at}");
        }
    }
}

#[test]
fn every_address_is_https_on_a_fixed_host() {
    for app in &Catalog::built_in().apps {
        for method in &app.methods {
            let mut combinations = vec![std::collections::BTreeMap::new()];
            for field in &method.fields {
                let options: Vec<String> = match field.kind {
                    FieldKind::Choice => field.options.iter().map(|o| o.value.clone()).collect(),
                    FieldKind::Site => vec!["https://own.example.com".into()],
                    FieldKind::Subdomain => vec!["acme".into()],
                    FieldKind::Text | FieldKind::Secret => vec!["value".into()],
                };
                combinations = combinations
                    .iter()
                    .flat_map(|c| {
                        options.iter().map(|o| {
                            let mut c = c.clone();
                            c.insert(field.id.clone(), o.clone());
                            c
                        })
                    })
                    .collect();
            }
            for typed in combinations {
                let values = method.accept(&typed).unwrap();
                let url = method.address(&values).unwrap();
                assert_eq!((url.scheme(), url.port()), ("https", None), "{}", app.name);
                assert!(url.host_str().unwrap().contains('.'), "{}", app.name);
                method.headers(&values).unwrap();
            }
        }
    }
}

#[test]
fn apis_where_get_can_act_name_their_reads() {
    for name in ["Slack", "Telegram"] {
        let method = &Catalog::built_in().app(name).unwrap().methods[0];
        let reads = method.reads.as_ref().unwrap();
        assert!(
            reads
                .iter()
                .all(|r| r.starts_with("GET /") && !r.contains('*'))
        );
        assert!(
            !reads.iter().any(|r| r.contains("send")
                || r.contains("post")
                || r.contains("delete")),
            "{name}"
        );
        // Asking for updates with an `offset` confirms them, and Telegram then forgets them.
        for read in reads.iter().filter(|r| r.contains("Updates")) {
            assert_eq!(read, "GET /getUpdates?limit,timeout", "{name}");
        }
    }
}

#[test]
fn own_and_token_ways_of_a_few_apps_say_what_reads_and_what_can_be_undone() {
    let catalog = Catalog::built_in();
    let way = |app: &str, id: &str| catalog.method(app, id).unwrap();
    let expensify = way("Expensify", "key").reads.clone().unwrap();
    assert_eq!(expensify, ["get policyList", "get policy", "get domainCardList"]);
    assert!(way("Telegram", "token").reads.as_ref().unwrap().contains(&"GET /getUpdates?limit,timeout".to_string()));
    let grafana = way("Grafana", "token");
    assert_eq!((grafana.url.as_str(), grafana.writes.as_slice()), ("{site}", &["POST /api/annotations".to_string()][..]));
    let recharge = way("Recharge", "token");
    assert_eq!(recharge.url, "https://api.rechargeapps.com");
    assert_eq!(recharge.writes, ["POST /customers", "PUT /customers/*"]);
}

/// These vendors let only clients they know register themselves, or none at all.
#[test]
fn vendors_that_admit_only_known_clients_ask_for_the_persons_own() {
    for name in ["Dropbox", "Salesforce", "X (Twitter)"] {
        let method = &Catalog::built_in().app(name).unwrap().methods[0];
        assert!(
            matches!(
                method.auth,
                Auth::Oauth {
                    own_client: true,
                    ..
                }
            ),
            "{name}"
        );
        assert!(method.note.as_ref().unwrap().contains(":47219/callback"));
    }
}

/// These servers list their tools to anyone who sends any token, so a list proves nothing.
#[test]
fn servers_that_list_tools_to_anyone_are_proven_with_a_call() {
    for name in ["Crisp", "Gorgias", "Instantly", "Intercom", "Workable"] {
        for method in &Catalog::built_in().app(name).unwrap().methods {
            let probe = method.probe.as_ref();
            assert!(probe.is_some_and(|p| p.tool.is_some()), "{name}");
        }
    }
}
