//! Every app a person can connect, and how. The entries live in `data/apps.json`.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::{Error, Result, invalid};
use crate::http::is_loopback;

/// What the person typed, by field id.
pub type Values = BTreeMap<String, String>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    pub name: String,
    pub category: String,
    /// Ways in, best first.
    pub methods: Vec<Method>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Method {
    pub id: String,
    pub label: String,
    pub kind: Kind,
    /// MCP address or API base. `{id}` is replaced by the value of that field.
    pub url: String,
    /// Further hosts `app_request` may reach with a full address. The host of `url` is always allowed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
    pub auth: Auth,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
    /// A read that only works with a valid credential. MCP servers without one are proven by `tools/list`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe: Option<Probe>,
    /// `POST /path/*` calls that can be undone or change nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub writes: Vec<String>,
    /// Set for APIs where GET can also act. Only these paths then count as reading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reads: Option<Vec<String>>,
    /// Page where the person gets the credential.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub get: Option<String>,
    /// Vendor page this entry was checked against.
    pub docs: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Mcp,
    Api,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Auth {
    None,
    /// Sign in with the browser. Without `own_client` Mercury registers itself with the vendor.
    Oauth {
        #[serde(default)]
        own_client: bool,
        /// For vendors that publish their endpoints in documentation instead of metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        endpoints: Option<Endpoints>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        scopes: Vec<String>,
        /// Vendor-specific additions to the authorization address.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        extra: BTreeMap<String, String>,
        /// Fixed redirect address for vendors that compare it exactly.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        redirect: Option<String>,
    },
    Key {
        headers: BTreeMap<String, String>,
    },
    Basic {
        user: String,
        password: String,
    },
    /// Exchanges the person's client id and secret for a short-lived token.
    ClientCredentials {
        token: String,
        /// Send id and secret in the form instead of the Basic header.
        #[serde(default)]
        post: bool,
        /// Carries the token when the vendor does not use `Authorization: Bearer`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        header: Option<String>,
    },
    /// The credential travels inside a JSON document in one form field.
    Form {
        field: String,
        credentials: BTreeMap<String, String>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Endpoints {
    /// Compared with `iss` on the redirect, where the vendor sends one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    pub authorize: String,
    pub token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoke: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub id: String,
    pub label: String,
    pub kind: FieldKind,
    #[serde(default)]
    pub optional: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Choice>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    Text,
    Secret,
    /// One DNS label, such as `acme` in `acme.freshdesk.com`.
    Subdomain,
    /// Address of the person's own server.
    Site,
    Choice,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    /// Path of a GET request, or a form body for [`Auth::Form`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub query: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<serde_json::Value>,
    /// Read-only MCP tool, for servers that list tools without a credential.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// Values at these JSON pointers, for APIs that answer 200 to a bad key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub expect: BTreeMap<String, serde_json::Value>,
    /// JSON pointer to the account name shown on the connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Catalog {
    pub apps: Vec<App>,
}

impl Catalog {
    pub fn built_in() -> &'static Self {
        static BUILT_IN: LazyLock<Catalog> = LazyLock::new(|| {
            serde_json::from_str(include_str!("../data/apps.json")).expect("data/apps.json")
        });
        &BUILT_IN
    }

    pub fn app(&self, name: &str) -> Option<&App> {
        self.apps.iter().find(|a| a.name == name)
    }

    pub fn method(&self, app: &str, method: &str) -> Result<&Method> {
        let app = self
            .app(app)
            .ok_or_else(|| Error::Invalid(format!("{app} is not in the app directory.")))?;
        app.methods
            .iter()
            .find(|m| m.id == method)
            .ok_or_else(|| Error::Invalid(format!("{} has no such way to connect.", app.name)))
    }
}

impl Method {
    /// Checks what the person typed and returns the clean values.
    pub fn accept(&self, given: &Values) -> Result<Values> {
        let mut values = Values::new();
        for field in &self.fields {
            let value = given.get(&field.id).map(|v| v.trim()).unwrap_or_default();
            if value.is_empty() {
                if field.optional {
                    continue;
                }
                return invalid(format!("Enter {}.", field.label));
            }
            values.insert(field.id.clone(), field.accept(value)?);
        }
        Ok(values)
    }

    /// The address with every value filled in. It can hold a secret, so it must not be shown.
    pub fn address(&self, values: &Values) -> Result<Url> {
        parse(&fill(&self.url, values)?)
    }

    pub fn allowed_hosts(&self, base: &Url) -> Vec<String> {
        base.host_str()
            .map(String::from)
            .into_iter()
            .chain(self.hosts.iter().cloned())
            .collect()
    }

    /// Headers for the credential types that need no exchange.
    pub fn headers(&self, values: &Values) -> Result<HeaderMap> {
        let mut headers = HeaderMap::new();
        match &self.auth {
            Auth::Key { headers: wanted } => {
                for (name, template) in wanted {
                    let name = HeaderName::try_from(name)
                        .map_err(|_| Error::Invalid(format!("{name} is not a header name.")))?;
                    headers.insert(name, header(&fill(template, values)?)?);
                }
            }
            Auth::Basic { user, password } => {
                headers.insert(
                    AUTHORIZATION,
                    basic(&fill(user, values)?, &fill(password, values)?)?,
                );
            }
            _ => {}
        }
        Ok(headers)
    }
}

impl Field {
    fn accept(&self, value: &str) -> Result<String> {
        if value.len() > 8192 || value.chars().any(char::is_control) {
            return invalid(format!("{} has characters that can’t be used.", self.label));
        }
        match self.kind {
            FieldKind::Text | FieldKind::Secret => Ok(value.into()),
            FieldKind::Subdomain => {
                let plain = !value.starts_with('-')
                    && !value.ends_with('-')
                    && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
                if plain && value.len() <= 63 {
                    Ok(value.to_ascii_lowercase())
                } else {
                    invalid(format!(
                        "Enter only the first part of the address for {}, such as acme.",
                        self.label
                    ))
                }
            }
            FieldKind::Site => site(value).ok_or_else(|| {
                Error::Invalid(format!(
                    "Enter {} as an address such as https://example.com.",
                    self.label
                ))
            }),
            FieldKind::Choice => match self.options.iter().find(|o| o.value == value) {
                Some(option) => Ok(option.value.clone()),
                None => invalid(format!("Choose {} from the list.", self.label)),
            },
        }
    }
}

fn site(value: &str) -> Option<String> {
    let full = if value.contains("://") {
        value.to_string()
    } else {
        format!("https://{value}")
    };
    let url = Url::parse(&full).ok()?;
    let plain = url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none();
    let safe = url.scheme() == "https" || (url.scheme() == "http" && is_loopback(&url));
    (plain && safe && url.host_str().is_some())
        .then(|| url.as_str().trim_end_matches('/').to_string())
}

/// Replaces `{id}` with the value of that field. A placeholder without a value is an error.
pub fn fill(template: &str, values: &Values) -> Result<String> {
    let mut out = String::new();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('{') {
        let (id, tail) = after
            .split_once('}')
            .ok_or_else(|| Error::Invalid("This entry is incomplete.".into()))?;
        out.push_str(before);
        out.push_str(
            values
                .get(id)
                .ok_or_else(|| Error::Invalid(format!("Enter a value for {id}.")))?,
        );
        rest = tail;
    }
    out.push_str(rest);
    Ok(out)
}

pub fn parse(address: &str) -> Result<Url> {
    match Url::parse(address) {
        Ok(url) if url.host_str().is_some() => Ok(url),
        _ => invalid("Enter a full address such as https://example.com/mcp."),
    }
}

pub(crate) fn header(value: &str) -> Result<HeaderValue> {
    let mut value = HeaderValue::from_str(value)
        .map_err(|_| Error::Invalid("This credential has characters that can’t be used.".into()))?;
    value.set_sensitive(true);
    Ok(value)
}

pub(crate) fn one(name: &str, value: &str) -> Result<HeaderMap> {
    let name = HeaderName::try_from(name)
        .map_err(|_| Error::Invalid(format!("{name} is not a header name.")))?;
    Ok(HeaderMap::from_iter([(name, header(value)?)]))
}

/// The usual `Authorization: Bearer` header.
pub fn bearer(token: &str) -> Result<HeaderMap> {
    Ok(HeaderMap::from_iter([(
        AUTHORIZATION,
        header(&format!("Bearer {token}"))?,
    )]))
}

pub(crate) fn basic(user: &str, password: &str) -> Result<HeaderValue> {
    header(&format!(
        "Basic {}",
        STANDARD.encode(format!("{user}:{password}"))
    ))
}

/// `POST /people/*/notes` style patterns. A star stands for any text inside one path segment.
pub fn matches(pattern: &str, method: &str, path: &str) -> bool {
    let Some((wanted, shape)) = pattern.split_once(' ') else {
        return false;
    };
    let (shape, path): (Vec<_>, Vec<_>) = (shape.split('/').collect(), path.split('/').collect());
    wanted == method
        && shape.len() == path.len()
        && shape.iter().zip(&path).all(|(s, p)| segment(s, p))
}

fn segment(shape: &str, text: &str) -> bool {
    match shape.split_once('*') {
        None => shape == text,
        Some((start, end)) => {
            text.len() > start.len() + end.len() && text.starts_with(start) && text.ends_with(end)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(kind: FieldKind) -> Field {
        Field {
            id: "x".into(),
            label: "Address".into(),
            kind,
            optional: false,
            hint: None,
            options: vec![Choice {
                label: "EU".into(),
                value: "eu.example.com".into(),
            }],
        }
    }

    #[test]
    fn typed_values_cannot_move_a_request_to_another_host() {
        let sub = field(FieldKind::Subdomain);
        assert_eq!(sub.accept("Acme").unwrap(), "acme");
        for bad in [
            "acme.evil.com/",
            "a/b",
            "a@b",
            "a#",
            "a?",
            "a:1",
            "-a",
            "..",
            "ａcme",
        ] {
            assert!(sub.accept(bad).is_err(), "{bad}");
        }
        let site = field(FieldKind::Site);
        assert_eq!(
            site.accept("git.example.com/").unwrap(),
            "https://git.example.com"
        );
        assert_eq!(
            site.accept("http://localhost:3000").unwrap(),
            "http://localhost:3000"
        );
        for bad in [
            "http://git.example.com",
            "https://a:b@example.com",
            "https://example.com/?x=",
            "https://example.com/#",
            "file:///etc",
            "javascript:alert(1)",
        ] {
            assert!(site.accept(bad).is_err(), "{bad}");
        }
        let choice = field(FieldKind::Choice);
        assert!(choice.accept("eu.example.com").is_ok());
        assert!(choice.accept("evil.example.com").is_err());
        assert!(field(FieldKind::Secret).accept("a\r\nX: y").is_err());
    }

    #[test]
    fn templates_need_every_value() {
        let values = Values::from([("a".to_string(), "1".to_string())]);
        assert_eq!(fill("x{a}y", &values).unwrap(), "x1y");
        assert!(fill("x{b}y", &values).is_err());
        assert!(fill("x{a", &values).is_err());
    }

    #[test]
    fn patterns_stay_inside_one_segment() {
        assert!(matches(
            "POST /v1/properties/*:runReport",
            "POST",
            "/v1/properties/12:runReport"
        ));
        assert!(!matches(
            "POST /v1/properties/*:runReport",
            "POST",
            "/v1/properties/12/x:runReport"
        ));
        assert!(!matches("POST /v1/*", "DELETE", "/v1/a"));
        assert!(!matches("POST /v1/*", "POST", "/v1/a/b"));
        assert!(!matches("POST /v1/*", "POST", "/v1/"));
    }
}
