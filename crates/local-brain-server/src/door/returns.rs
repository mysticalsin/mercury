//! The one address a browser comes back to after signing in somewhere else. An attempt to connect
//! has a short-lived cookie of its own, because the session's cookie is not sent along from another
//! site. The answer is taken only when that cookie, the one-time value in the address and the person
//! who started still belong together, and only once.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};

use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};

use super::Inner;
use crate::oauth::render_callback_html;

/// Where every sign-in of a server comes back to.
pub(crate) const PATH: &str = "/api/oauth/return";
const OPEN_FOR: i64 = 10 * 60_000;

type Done = Pin<Box<dyn Future<Output = Result<String, String>> + Send>>;
type Finish = Box<dyn FnOnce(BTreeMap<String, String>) -> Done + Send>;

/// Put on the answer of a route that sent the person somewhere to sign in: the door ties it to this
/// person and browser. `finish` gets what the vendor sent back.
#[derive(Clone)]
pub(crate) struct Attempt {
    state: String,
    finish: Arc<Mutex<Option<Finish>>>,
}

impl Attempt {
    /// `None` when the address holds no one-time value, so nothing could come back for it.
    pub(crate) fn new<F>(sign_in_page: &str, finish: impl FnOnce(BTreeMap<String, String>) -> F + Send + 'static) -> Option<Self>
    where
        F: Future<Output = Result<String, String>> + Send + 'static,
    {
        let page = url::Url::parse(sign_in_page).ok()?;
        let state = page.query_pairs().find(|(name, _)| name == "state")?.1.into_owned();
        let finish: Finish = Box::new(move |query| Box::pin(finish(query)));
        Some(Self { state, finish: Arc::new(Mutex::new(Some(finish))) })
    }
}

struct Open {
    secret: String,
    session: String,
    until: i64,
    finish: Finish,
}

#[derive(Default)]
pub(super) struct Returns(Mutex<HashMap<String, Open>>);

/// The first letters of the one-time value name the cookie, so that two attempts in one browser
/// don't take each other's.
fn cookie_name(secure: bool, state: &str) -> String {
    let short: String = state.chars().filter(char::is_ascii_alphanumeric).take(16).collect();
    let prefix = if secure { "__Host-mercury-try-" } else { "mercury_try_" };
    format!("{prefix}{short}")
}

fn cookie(secure: bool, state: &str, value: &str, seconds: i64) -> Option<HeaderValue> {
    let secured = if secure { "; Secure" } else { "" };
    let cookie = format!("{}={value}; Path=/; Max-Age={seconds}; HttpOnly; SameSite=Lax{secured}", cookie_name(secure, state));
    HeaderValue::from_str(&cookie).ok()
}

impl Returns {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Open>> {
        self.0.lock().unwrap_or_else(|held| held.into_inner())
    }

    /// Keeps the attempt for the session that made it, and gives the cookie for its browser.
    pub(super) fn keep(&self, attempt: Attempt, session: &str, now: i64, secure: bool) -> Option<HeaderValue> {
        let finish = attempt.finish.lock().unwrap_or_else(|held| held.into_inner()).take()?;
        let secret = app_directory::oauth::state().ok()?;
        let cookie = cookie(secure, &attempt.state, &secret, OPEN_FOR / 1000);
        let mut open = self.lock();
        open.retain(|_, kept| kept.until > now);
        // Bound open in-flight OAuth return states to prevent memory exhaustion.
        if open.len() >= 1024
            && let Some(oldest_key) = open.iter().min_by_key(|(_, kept)| kept.until).map(|(k, _)| k.clone())
        {
            open.remove(&oldest_key);
        }
        open.insert(attempt.state, Open { secret, session: session.into(), until: now + OPEN_FOR, finish });
        cookie
    }

    /// The attempt, once, for the browser that holds its cookie. Another browser leaves it open.
    fn take(&self, state: &str, held: &[&str], now: i64) -> Option<Open> {
        let mut open = self.lock();
        open.retain(|_, kept| kept.until > now);
        let fits = open.get(state).is_some_and(|kept| {
            held.iter().any(|candidate| ::guard::ct_eq(candidate.as_bytes(), kept.secret.as_bytes()))
        });
        fits.then(|| open.remove(state)).flatten()
    }
}

fn page(status: StatusCode, title: &str, detail: &str) -> Response {
    (status, Html(render_callback_html(title, detail, status.is_success()))).into_response()
}

pub(super) async fn answer(
    State(door): State<Arc<Inner>>,
    headers: HeaderMap,
    Query(query): Query<BTreeMap<String, String>>,
) -> Response {
    let state = query.get("state").cloned().unwrap_or_default();
    let name = cookie_name(door.secure, &state);
    let cookies = headers.get_all(header::COOKIE).iter().filter_map(|value| value.to_str().ok());
    let held: Vec<&str> = cookies
        .flat_map(|value| value.split("; "))
        .filter_map(|pair| pair.split_once('='))
        .filter(|(found, _)| *found == name)
        .map(|(_, value)| value)
        .collect();
    let refused = || {
        let why = "This sign-in ran out, was used already or was started in another browser. Start it again in Mercury.";
        // Without the attempt's cookie it says nothing about what exists.
        page(StatusCode::NOT_FOUND, "Nothing was connected", why)
    };
    let Some(open) = door.returns.take(&state, &held, door.now()) else { return refused() };
    let session = open.session;
    // Signed out in the meantime, or switched off: nothing is stored.
    let alive = door.run(move |door| door.accounts.alive(&session, door.now())).await;
    if !alive.unwrap_or(false) {
        return refused();
    }
    let mut response = match (open.finish)(query).await {
        Ok(detail) => page(StatusCode::OK, "Connected", &detail),
        Err(why) => page(StatusCode::BAD_REQUEST, "Nothing was connected", &why),
    };
    if let Some(spent) = cookie(door.secure, &state, "", 0) {
        response.headers_mut().append(header::SET_COOKIE, spent);
    }
    response
}
