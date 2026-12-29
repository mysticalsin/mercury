//! The window of a connected company: the same Mercury, delivered by that company's server. It gets
//! its key as a cookie the page can't read, keeps its own store, stays on its one address and can
//! ask this Mac for a notification, a link in the browser and the number on the icon. Nothing else.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use local_brain_server::company_link::Opening;
use serde_json::{Value, json};
use tauri::utils::config::BackgroundThrottlingPolicy;
use tauri::webview::{Cookie, DownloadEvent, NewWindowResponse, PermissionResponse};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

use crate::shell::{on_main, shell};
use crate::{tray, windows};

const PREFIX: &str = "company-";
const CAPABILITY: &str = include_str!("../capabilities/company.json");
/// What the page may offer. `company` says that it runs in this window and hears nothing from the Mac.
const ABILITIES: [&str; 4] = ["company", "links", "notifications", "badge"];

pub fn label(id: &str) -> String {
    format!("{PREFIX}{id}")
}

pub fn is(label: &str) -> bool {
    label.starts_with(PREFIX)
}

/// What the app knows of the windows that are open.
#[derive(Default)]
pub struct Open(Mutex<HashMap<String, Window>>);

#[derive(Default)]
struct Window {
    name: String,
    /// How many things wait there for the person.
    waiting: u32,
}

impl Open {
    fn held(&self) -> MutexGuard<'_, HashMap<String, Window>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What a window may load.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Load,
    /// Not in this window. It opens in the person's own browser, which has no key.
    Outside,
    Refuse,
}

/// A window shows its company's address and the empty frames that pages fill themselves. A redirect
/// or a link to anywhere else never loads in it.
pub fn step(address: &Url, url: &Url) -> Step {
    if url.origin() == address.origin() {
        return Step::Load;
    }
    match url.scheme() {
        "about" if matches!(url.path(), "blank" | "srcdoc") => Step::Load,
        "http" | "https" | "mailto" => Step::Outside,
        _ => Step::Refuse,
    }
}

/// Whether an opened window is sent to its company's address: a new one, one at the sign-in page,
/// and one that does not stand there because its page never loaded.
fn loads_again(made: bool, at: Option<&Url>, address: &Url) -> bool {
    made || at.is_none_or(|url| url.origin() != address.origin() || url.path() == "/sign-in")
}

/// A company's banner is dropped while the person has paused notifications on this Mac.
pub fn quiet(window: &str, paused: bool) -> bool {
    paused && is(window)
}

/// The key as the server reads it from a browser. The page can't read it: it is `HttpOnly`. It lasts
/// no longer than the app runs.
pub fn cookie(address: &Url, key: &str) -> Result<Cookie<'static>, String> {
    let secure = address.scheme() == "https";
    let name = if secure { "__Host-mercury" } else { "mercury_server" };
    let host = address.host_str().ok_or("This address has no host.")?;
    let only_secure = if secure { "; Secure" } else { "" };
    let text = format!("{name}={key}; Domain={host}; Path=/; HttpOnly; SameSite=Strict{only_secure}");
    Cookie::parse(text).map(Cookie::into_owned).map_err(|_| "The key of this connection is damaged.".into())
}

/// The rights of one window, bound to the one address.
pub fn capability(address: &Url, id: &str) -> String {
    let mut capability: Value = serde_json::from_str(CAPABILITY).expect("the company capability is JSON");
    capability["identifier"] = json!(label(id));
    capability["windows"] = json!([label(id)]);
    capability["remote"]["urls"] = json!([address.origin().ascii_serialization()]);
    capability.to_string()
}

/// The id, title and text of a banner that a company's window asks for. It says whose it is, and
/// can neither replace nor open anything of this Mac.
pub fn banner(app: &AppHandle, window: &str, id: &str, title: &str) -> (String, String) {
    let name = app.try_state::<Open>().and_then(|open| open.held().get(window).map(|known| known.name.clone()));
    let title: String = format!("{}: {title}", name.unwrap_or_default()).chars().take(120).collect();
    (banner_id(window, id), title)
}

pub fn banner_id(window: &str, id: &str) -> String {
    format!("{window}:{id}")
}

/// The window a banner with this id came from, if a company's.
pub fn window_of(id: &str) -> Option<&str> {
    id.split_once(':').map(|(window, _)| window).filter(|window| is(window))
}

/// All that waits in the companies' windows.
pub fn waiting(app: &AppHandle) -> u32 {
    app.try_state::<Open>().map_or(0, |open| open.held().values().fold(0, |sum, window| sum.saturating_add(window.waiting)))
}

/// Takes the number a window reports and writes the new total on the icon. Main thread only.
pub fn count(app: &AppHandle, window: &str, waiting: u32) -> Result<(), String> {
    if let Some(open) = app.try_state::<Open>()
        && let Some(known) = open.held().get_mut(window)
    {
        known.waiting = waiting.min(999);
    }
    let desk = shell(app).desk().clone();
    tray::update(app, &desk).map_err(|error| error.to_string())
}

pub fn show(app: &AppHandle, label: &str) {
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn outside(url: &Url) {
    if let Err(error) = windows::open_outside(url) {
        tracing::warn!("a link was not opened: {error}");
    }
}

/// Main thread only. The window is made empty, so that the key is in place before the first request.
fn build(app: &AppHandle, id: Uuid, label: &str, name: &str, address: Url) -> Result<WebviewWindow, String> {
    let about = json!({
        "view": "main",
        "label": label,
        "platform": std::env::consts::OS,
        "version": app.package_info().version.to_string(),
        "inset": 0,
        "abilities": ABILITIES,
    });
    let (own, opened, told, from) = (address.clone(), address.clone(), app.clone(), name.to_string());
    let blank: Url = "about:blank".parse().expect("an address");
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::External(blank))
        .title(format!("{name} · Mercury"))
        .inner_size(1200.0, 820.0)
        .min_inner_size(850.0, 660.0)
        .visible(false)
        .content_protected(windows::hidden_from_sharing(app))
        .initialization_script(format!("Object.defineProperty(window, '__MERCURY__', {{ value: Object.freeze({about}) }})"))
        .on_navigation(move |url| match step(&own, url) {
            Step::Load => true,
            Step::Outside => {
                outside(url);
                false
            }
            Step::Refuse => false,
        })
        .on_new_window(move |url, _| {
            if step(&opened, &url) != Step::Refuse {
                outside(&url);
            }
            NewWindowResponse::Deny
        })
        // Files of this Mac are not for this window. The person is told, so that nothing seems lost.
        .on_download(move |_, event| {
            if matches!(event, DownloadEvent::Requested { .. }) {
                told.dialog()
                    .message(format!("This window saves no files. Open {from} in your browser and download it there."))
                    .title("Not saved")
                    .show(|_| {});
            }
            false
        })
        .on_permission_request(|_, _| PermissionResponse::Deny)
        // The interface accepts dropped files itself, and drags its own cards.
        .disable_drag_drop_handler()
        // It keeps its banners and its number coming while it is closed.
        .background_throttling(BackgroundThrottlingPolicy::Disabled);
    // Cookies and storage of its own, shared with no other window.
    #[cfg(target_os = "macos")]
    let builder = builder.profile_identifier(id.into_bytes());
    #[cfg(not(target_os = "macos"))]
    let builder = builder.data_directory(folder(app, id)?);
    let window = builder.build().map_err(|error| error.to_string())?;
    // Closing hides it, so that it goes on telling the person what waits.
    let kept = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = kept.hide();
        }
    });
    Ok(window)
}

#[cfg(not(target_os = "macos"))]
fn folder(app: &AppHandle, id: Uuid) -> Result<std::path::PathBuf, String> {
    let data = app.path().app_data_dir().map_err(|error| error.to_string())?;
    Ok(data.join("companies").join(id.simple().to_string()))
}

/// Hands the window its key and shows it. Never call it on the main thread: reading the cookies
/// back waits for that thread.
pub fn open(app: &AppHandle, opening: Opening) -> Result<(), String> {
    let text = |error: tauri::Error| error.to_string();
    let Opening { id, address, name, key } = opening;
    let store = Uuid::parse_str(&id).map_err(|_| "This connection is damaged.".to_string())?;
    let (label, cookie) = (label(&id), cookie(&address, &key)?);
    let wanted = (cookie.name().to_string(), cookie.value().to_string());
    let (window, made) = match app.get_webview_window(&label) {
        Some(window) => (window, false),
        None => {
            app.add_capability(capability(&address, &id)).map_err(text)?;
            app.state::<Open>().held().insert(label.clone(), Window { name: name.clone(), waiting: 0 });
            let (label, name, at) = (label.clone(), name.clone(), address.clone());
            (on_main(app, move |app| build(app, store, &label, &name, at))??, true)
        }
    };
    window.set_cookie(cookie).map_err(text)?;
    let kept = window.cookies().map_err(text)?.iter().any(|c| c.name() == wanted.0 && c.value() == wanted.1);
    if !kept {
        let _ = window.destroy();
        app.state::<Open>().held().remove(&label);
        return Err(format!("Mercury could not give the window of {name} its key."));
    }
    // An open window stays where the person was, unless it stands at the sign-in page.
    if loads_again(made, window.url().ok().as_ref(), &address) {
        window.navigate(address).map_err(text)?;
    }
    window.show().and_then(|()| window.unminimize()).and_then(|()| window.set_focus()).map_err(text)
}

/// Closes the window and removes what it stored.
pub async fn forget(app: &AppHandle, id: &str) -> Result<(), String> {
    let store = Uuid::parse_str(id).map_err(|_| "This connection is damaged.".to_string())?;
    let label = label(id);
    app.state::<Open>().held().remove(&label);
    on_main(app, |app| count(app, "", 0))??;
    if let Some(window) = app.get_webview_window(&label) {
        window.clear_all_browsing_data().and_then(|()| window.destroy()).map_err(|error| error.to_string())?;
    }
    // Its store goes too. One that WebKit still holds is empty already.
    #[cfg(target_os = "macos")]
    if let Err(error) = app.remove_profile(store.into_bytes()).await {
        tracing::warn!("the store of a company's window was not removed: {error}");
    }
    #[cfg(not(target_os = "macos"))]
    if let Err(error) = std::fs::remove_dir_all(folder(app, store)?)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        return Err(error.to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn the_window_stays_on_its_one_address() {
        let company = url("https://mercury.example.com");
        for own in ["https://mercury.example.com/", "https://mercury.example.com/sign-in#x", "blob:https://mercury.example.com/6f1c", "about:blank", "about:srcdoc"] {
            assert_eq!(step(&company, &url(own)), Step::Load, "{own}");
        }
        for elsewhere in [
            "https://example.org/",
            "https://mercury.example.com.example.org/",
            "https://mercury.example.com@example.org/",
            "https://mercury.example.com:8443/",
            "http://mercury.example.com/",
            "mailto:someone@example.org",
        ] {
            assert_eq!(step(&company, &url(elsewhere)), Step::Outside, "{elsewhere}");
        }
        for never in ["file:///etc/passwd", "data:text/html,hi", "javascript:alert(1)", "tauri://localhost/", "mercury://chat/1", "about:config"] {
            assert_eq!(step(&company, &url(never)), Step::Refuse, "{never}");
        }
    }

    #[test]
    fn the_key_is_a_cookie_that_no_page_can_read() {
        let secure = cookie(&url("https://mercury.example.com"), "id.secret_-9").unwrap();
        assert_eq!((secure.name(), secure.value()), ("__Host-mercury", "id.secret_-9"));
        assert_eq!((secure.http_only(), secure.secure(), secure.path()), (Some(true), Some(true), Some("/")));
        assert_eq!(secure.domain(), Some("mercury.example.com"));
        assert_eq!(secure.max_age(), None);
        let here = cookie(&url("http://127.0.0.1:47300"), "id.secret").unwrap();
        assert_eq!((here.name(), here.http_only(), here.secure()), ("mercury_server", Some(true), None));
    }

    #[test]
    fn the_rights_are_bound_to_one_window_and_one_address() {
        let rights: Value = serde_json::from_str(&capability(&url("https://mercury.example.com/x"), "abc")).unwrap();
        assert_eq!(rights["windows"], json!(["company-abc"]));
        assert_eq!(rights["remote"]["urls"], json!(["https://mercury.example.com"]));
        assert_eq!(rights["local"], false);
        assert_eq!(rights["permissions"], json!(["allow-notify", "allow-withdraw", "allow-open-link", "allow-badge"]));
    }

    #[test]
    fn a_window_that_never_loaded_is_sent_to_its_company_again() {
        let company = url("https://mercury.example.com");
        let again = |at: Option<&str>| loads_again(false, at.map(url).as_ref(), &company);
        assert!(again(None));
        assert!(again(Some("about:blank")));
        assert!(again(Some("https://mercury.example.com/sign-in")));
        assert!(!again(Some("https://mercury.example.com/#chat")));
        assert!(loads_again(true, None, &company));
    }

    #[test]
    fn a_companys_window_leaves_dropped_files_to_its_page() {
        assert!(include_str!("company.rs").contains(concat!(".disable_drag_drop_handler", "()")));
    }

    #[test]
    fn pausing_notifications_pauses_a_companys_banners() {
        assert!(quiet("company-abc", true));
        assert!(!quiet("company-abc", false));
        // The Mac's own pages decide for themselves what they show.
        assert!(!quiet("main", true));
    }

    #[test]
    fn a_companys_banner_is_known_by_its_id() {
        assert_eq!(window_of(&banner_id("company-abc", "7f:2")), Some("company-abc"));
        for local in ["7f2a", "job:7", "main:x"] {
            assert_eq!(window_of(local), None, "{local}");
        }
    }
}
