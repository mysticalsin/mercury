//! Keys for other AI tools on a server. A tool sends its key and no session: the key says whose it
//! is, and the request is answered as that person. Signing a person out everywhere, or switching
//! them off, ends their keys.

use std::sync::{Arc, PoisonError};

use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use chrono::DateTime;
use crew_core::sign_in::Person;
use crew_core::{Error, Result};
use mcp_server::clients;
use workspace_core::WorkspaceVault;

use super::checks::{call, peer, unmatched};
use super::{Inner, held};
use crate::connect_routes::Stands;

impl Inner {
    /// Removes the person's keys that were made before they were last signed out or switched off.
    /// When that cannot be told or done, the request is refused and nothing is deleted on a guess.
    pub(super) fn end_keys(&self, address: &str, vault: &WorkspaceVault) -> Result<()> {
        let Some(ended) = self.homes.keys_ended(address)? else { return Ok(()) };
        let before = |created: &str| DateTime::parse_from_rfc3339(created).is_ok_and(|at| at.timestamp_millis() <= ended);
        let done = clients::list(vault).and_then(|keys| {
            keys.iter().filter(|key| before(&key.created)).try_for_each(|key| clients::revoke(vault, &key.id).map(drop))
        });
        done.map_err(|why| {
            tracing::error!("keys of a person: {why}");
            Error::new(500, "The keys could not be checked.")
        })
    }

    /// Whose key this is. Somebody who is switched off has none.
    fn holder(&self, token: &str) -> Result<Option<Person>> {
        let Some((person, vault)) = self.homes.holder(token)? else { return Ok(None) };
        self.end_keys(&person.address, &vault)?;
        Ok(clients::find(&vault, token).map(|_| person))
    }
}

/// The person whose key this is, or the answer to whoever sent it. An address, `source`, that sends
/// keys that are nobody's waits, as one that sends wrong passwords does. A key somebody holds is never
/// kept waiting: many tools share one address, and one with an old key must not stop the others.
async fn asked(door: &Arc<Inner>, token: Option<String>, source: Option<String>) -> std::result::Result<Person, Response> {
    let look = move |door: &Inner| {
        let Some(token) = token else { return Ok(None) };
        let person = door.holder(&token)?;
        if let (None, Some(source)) = (&person, &source) {
            door.accounts.key_turn(source, door.now())?;
            door.accounts.wrong_key(source, door.now())?;
        }
        Ok(person)
    };
    let person = match door.run(look).await {
        Ok(person) => person,
        Err(wait) if wait.status == 429 => return Err((StatusCode::TOO_MANY_REQUESTS, wait.message).into_response()),
        Err(_) => {
            let why = "This key could not be checked just now. Try again.";
            return Err((StatusCode::SERVICE_UNAVAILABLE, why).into_response());
        }
    };
    person.ok_or_else(|| {
        let mut refused = (StatusCode::UNAUTHORIZED, "This key is not known. Make one in Mercury.").into_response();
        refused.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        refused
    })
}

pub(super) async fn mcp(State(door): State<Arc<Inner>>, mut request: Request) -> Response {
    let token = request.headers().get(header::AUTHORIZATION).and_then(|value| value.to_str().ok());
    let token = token.and_then(|value| value.strip_prefix("Bearer ")).map(str::to_string);
    let source = door.source(request.headers(), peer(&request));
    let person = match asked(&door, token.clone(), source).await {
        Ok(person) => person,
        Err(refused) => return refused,
    };
    let app = match door.app(&person).await {
        Ok(app) => app,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    // Asked again as the call arrives and while it is worked on: removing the key, signing out
    // everywhere and switching the person off take effect at once.
    let (still, key) = (door.clone(), token.clone().unwrap_or_default());
    request.extensions_mut().insert(Stands(Arc::new(move || still.holder(&key).is_ok_and(|person| person.is_some()))));
    let again = door.clone();
    let (request, told) = held::while_allowed(unmatched(request), move || {
        let (door, token) = (again.clone(), token.clone());
        async move { asked(&door, token, None).await.err() }
    });
    let response = agent_engine::meter::for_person(person.address.clone(), call(app, request)).await;
    told.lock().unwrap_or_else(PoisonError::into_inner).take().unwrap_or(response)
}
