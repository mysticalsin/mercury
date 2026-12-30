//! Browser windows for agents. Each agent has a data store of its own, and no page in one can reach Mercury.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Duration;

use guard::net::is_blocked_ssrf_ip;
use local_brain_server::crew::launch::{Answer, Pages};
use tauri::webview::{NewWindowResponse, PermissionResponse};
use tauri::{AppHandle, Manager, Runtime, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use uuid::Uuid;

use crate::server::Running;

/// No capability names windows that start with this.
fn label(agent: Uuid) -> String {
    format!("web-{}", agent.simple())
}

const PUBLIC_ONLY: &str = "Agent browsers open public websites only.";

/// Debug builds are tested with pages on this computer.
fn testing() -> bool {
    cfg!(debug_assertions) && std::env::var_os("MERCURY_DEV_SITES").is_some()
}

/// The address does not name this computer or the local network.
fn website(url: &Url) -> bool {
    let name = url.host_str().unwrap_or_default().trim_end_matches('.');
    let public = match name.parse::<Ipv4Addr>() {
        Ok(ip) => ip.octets()[0] != 0 && !is_blocked_ssrf_ip(ip.into(), false),
        // An IPv6 address has no dot. Nobody names a public website that way.
        Err(_) => name.contains('.') && !name.ends_with(".localhost") && !name.ends_with(".local"),
    };
    matches!(url.scheme(), "http" | "https") && (public || testing())
}

/// Websites, and the frames that a website fills itself. macOS and WebKitGTK ask for both.
fn allowed(url: &Url) -> bool {
    match url.scheme() {
        "about" => matches!(url.path(), "blank" | "srcdoc"),
        "blob" => Url::parse(url.path()).is_ok_and(|maker| website(&maker)),
        _ => website(url),
    }
}

/// The notes folder the running server has open. Never the one Mercury would start with: after a
/// switch its setting is another one.
fn open_folder<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.try_state::<Running>().and_then(|server| server.open_folder())
}

/// Read at every page: the person or the organization may have switched it on since the window opened.
/// A window follows links, so it cannot be allowed for one address only.
/// Off while no folder is known.
pub fn switched_off<R: Runtime>(app: &AppHandle<R>) -> bool {
    open_folder(app).is_none_or(|folder| guard::policy::on_device_only(Some(&folder)))
}

/// Why there is no window, and what to do about it.
pub fn refusal<R: Runtime>(app: &AppHandle<R>) -> String {
    match guard::policy::held(open_folder(app).as_deref()) {
        Some(held) => format!(
            "{} Agent browser windows are off. Open the page in your own browser. {}",
            held.why, held.who_can_change_it
        ),
        None => format!(
            "On-device only is on, so agent browser windows are off. Open the page in your own browser, or {}.",
            guard::policy::switch()
        ),
    }
}

/// The windows an agent drives now, with the websites its workspace allows. Empty means any.
static FENCES: LazyLock<Mutex<HashMap<String, Vec<String>>>> = LazyLock::new(Mutex::default);

fn fences() -> MutexGuard<'static, HashMap<String, Vec<String>>> {
    FENCES.lock().unwrap_or_else(|held| held.into_inner())
}

fn inside_fence(url: &Url, sites: &[String]) -> bool {
    match url.scheme() {
        "about" => true,
        "blob" => Url::parse(url.path()).is_ok_and(|maker| inside_fence(&maker, sites)),
        scheme => scheme == "https" && (sites.is_empty() || sites.contains(&url.origin().ascii_serialization())),
    }
}

/// What a window may show. With on-device only on, nothing but an empty page. While an agent drives
/// it, only what its workspace allows, so a redirect or a script reaches nothing else.
fn may_show(url: &Url, off: bool, fence: Option<&[String]>) -> bool {
    allowed(url) && (!off || url.scheme() == "about") && fence.is_none_or(|sites| inside_fence(url, sites))
}

fn may_load<R: Runtime>(app: &AppHandle<R>, label: &str, url: &Url) -> bool {
    let fence = fences().get(label).cloned();
    may_show(url, switched_off(app), fence.as_deref())
}

/// A page that is already open can load more without navigating, so its window is closed.
pub fn close_when_switched_off(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let mut open = app.webview_windows();
            open.retain(|label, _| label.starts_with("web-"));
            if open.is_empty() || !switched_off(&app) {
                continue;
            }
            for window in open.into_values() {
                if let Err(error) = window.destroy() {
                    tracing::warn!("an agent browser window did not close: {error}");
                }
            }
        }
    });
}

fn parse(url: &str) -> Result<Url, String> {
    let url = Url::parse(url).map_err(|_| "This is not a web address.".to_string())?;
    if website(&url) || url.as_str() == "about:blank" { Ok(url) } else { Err(PUBLIC_ONLY.into()) }
}

/// The name leads to this computer or the local network. A name that leads nowhere is left to the page to explain.
async fn leads_inside(name: &str) -> bool {
    tokio::net::lookup_host((name, 443)).await.is_ok_and(|mut found| found.any(|at| is_blocked_ssrf_ip(at.ip(), false)))
}

/// The address to open. Links inside a page are checked by name only.
pub async fn reachable(url: &str) -> Result<Url, String> {
    let url = parse(url)?;
    match url.host_str() {
        Some(name) if leads_inside(name).await && !testing() => Err(PUBLIC_ONLY.into()),
        _ => Ok(url),
    }
}

#[cfg(not(target_os = "macos"))]
fn folder(app: &AppHandle, agent: Uuid) -> Result<PathBuf, String> {
    let data = app.path().app_data_dir().map_err(|error| error.to_string())?;
    Ok(data.join("browsers").join(agent.simple().to_string()))
}

/// Opens `url` in the agent's window, or moves the window there. `front` is for the person, who
/// gets the window shown. Without it the agent works and the window stays where it is. Main thread only.
pub fn open(app: &AppHandle, agent: Uuid, url: Url, front: bool) -> Result<(), String> {
    let label = label(agent);
    if let Some(window) = app.get_webview_window(&label) {
        window.navigate(url).map_err(|e| e.to_string())?;
        return if front { show(&window) } else { Ok(()) };
    }
    let handle = app.clone();
    let opener = label.clone();
    let asking = app.clone();
    let driven = label.clone();
    let builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url))
        .title("Agent browser")
        .content_protected(crate::windows::hidden_from_sharing(app))
        .inner_size(1120.0, 780.0)
        .min_inner_size(480.0, 360.0)
        .visible(front)
        .focused(front)
        .on_navigation(move |url| may_load(&asking, &driven, url))
        .on_new_window(move |url, _| {
            // One window per agent, so a link that wants its own replaces the page.
            if let Some(window) = handle.get_webview_window(&opener).filter(|_| may_load(&handle, &opener, &url)) {
                let _ = window.navigate(url);
            }
            NewWindowResponse::Deny
        })
        .on_document_title_changed(|window, title| {
            let site = window.url().ok().and_then(|url| url.host_str().map(str::to_string)).unwrap_or_default();
            let _ = window.set_title(&if title.is_empty() { site } else { format!("{site} · {title}") });
        })
        .on_download(|_, _| false)
        .on_permission_request(|_, _| PermissionResponse::Deny);
    #[cfg(target_os = "macos")]
    let builder = builder.profile_identifier(agent.into_bytes());
    #[cfg(not(target_os = "macos"))]
    let builder = builder.data_directory(folder(app, agent)?);
    let window = builder.build().map_err(|error| error.to_string())?;
    // Closing hides it, so the agent's page is still there.
    let kept = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = kept.hide();
        }
    });
    Ok(())
}

fn show(window: &WebviewWindow) -> Result<(), String> {
    window.show().and_then(|()| window.set_focus()).map_err(|error| error.to_string())
}

/// The person has the window now, so nothing an agent's step set holds it. Its next step closes it in
/// again.
pub fn release(agent: Uuid) {
    fences().remove(&label(agent));
}

/// What the person does with an agent's window: see it, go back or forward, or load the page again.
pub fn go(app: &AppHandle, agent: Uuid, step: &str) -> Result<(), String> {
    release(agent);
    let window = app.get_webview_window(&label(agent));
    let script = match step {
        "show" => None,
        "back" => Some("history.back()"),
        "forward" => Some("history.forward()"),
        "reload" => Some("location.reload()"),
        _ => return Err("This browser cannot do that.".into()),
    };
    match (window, script) {
        (Some(window), None) => show(&window),
        (Some(window), Some(script)) => window.eval(script).map_err(|error| error.to_string()),
        (None, None) => open(app, agent, parse("about:blank")?, true),
        (None, Some(_)) => Err("No page is open.".into()),
    }
}

/// The websites that keep cookies in one agent's browser. Never call it on the main thread.
pub async fn sites(app: &AppHandle, agent: Uuid) -> Result<Vec<String>, String> {
    let label = label(agent);
    let (window, made) = match app.get_webview_window(&label) {
        Some(window) => (window, false),
        None => {
            #[cfg(target_os = "macos")]
            let kept = app.fetch_profile_identifiers().await.map_err(|e| e.to_string())?.contains(&agent.into_bytes());
            #[cfg(not(target_os = "macos"))]
            let kept = folder(app, agent)?.is_dir();
            if !kept {
                return Ok(vec![]);
            }
            let blank = parse("about:blank")?;
            crate::shell::on_main(app, move |app| open(app, agent, blank, false))??;
            (app.get_webview_window(&label).ok_or("The browser did not open.")?, true)
        }
    };
    let cookies = window.cookies().map_err(|error| error.to_string());
    if made {
        let _ = window.destroy();
    }
    let mut sites: Vec<String> =
        cookies?.iter().filter_map(|c| Some(c.domain()?.trim_start_matches('.').to_string())).collect();
    sites.sort();
    sites.dedup();
    Ok(sites)
}

/// The agents' windows as the server sees them.
struct Windows(AppHandle);

pub fn pages(app: &AppHandle) -> Arc<dyn Pages> {
    Arc::new(Windows(app.clone()))
}

/// How long a page may take to answer a script.
const ANSWER: Duration = Duration::from_secs(10);

fn id(agent: &str) -> Result<Uuid, String> {
    Uuid::parse_str(agent).map_err(|_| "This agent has no browser.".to_string())
}

impl Pages for Windows {
    fn fence(&self, agent: &str, sites: Option<Vec<String>>) {
        let Ok(agent) = id(agent) else { return };
        match sites {
            Some(sites) => fences().insert(label(agent), sites),
            None => fences().remove(&label(agent)),
        };
    }

    fn reachable(&self, url: &str) -> Answer<()> {
        let url = url.to_string();
        Box::pin(async move { reachable(&url).await.map(drop) })
    }

    fn open(&self, agent: &str, url: &str) -> Answer<()> {
        let (app, agent, url) = (self.0.clone(), id(agent), url.to_string());
        Box::pin(async move {
            let agent = agent?;
            if switched_off(&app) {
                return Err(refusal(&app));
            }
            let url = if url == "about:blank" { parse(&url)? } else { reachable(&url).await? };
            crate::shell::on_main(&app, move |app| open(app, agent, url, false))?
        })
    }

    fn run(&self, agent: &str, script: String) -> Answer<String> {
        let app = self.0.clone();
        let window = id(agent).map(|agent| app.get_webview_window(&label(agent)));
        Box::pin(async move {
            let window = window?.ok_or("No page is open. Open one first.")?;
            if switched_off(&app) {
                return Err(refusal(&app));
            }
            let (said, heard) = tokio::sync::oneshot::channel();
            let said = Mutex::new(Some(said));
            window
                .eval_with_callback(script, move |value| {
                    if let Some(said) = said.lock().ok().and_then(|mut said| said.take()) {
                        let _ = said.send(value);
                    }
                })
                .map_err(|error| error.to_string())?;
            let value = tokio::time::timeout(ANSWER, heard).await;
            value.ok().and_then(Result::ok).ok_or_else(|| "The page did not answer.".to_string())
        })
    }
}

/// Closes the agent's window and removes its cookies, storage and history.
pub async fn clear(app: &AppHandle, agent: Uuid) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(&label(agent)) {
        window.clear_all_browsing_data().and_then(|()| window.destroy()).map_err(|error| error.to_string())?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    app.remove_profile(agent.into_bytes()).await.map_err(|error| error.to_string())?;
    #[cfg(not(target_os = "macos"))]
    if let Err(error) = std::fs::remove_dir_all(folder(app, agent)?)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        return Err(error.to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_follows_the_folder_the_server_has_open() {
        use std::sync::{Arc, RwLock};

        use workspace_core::WorkspaceVault;
        use workspace_core::privacy::{PrivacySettings, remember_cloud_yes, save_privacy_settings};

        let app = tauri::test::mock_app();
        assert!(switched_off(app.handle()), "no server to ask");
        let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let folder = |dir: &tempfile::TempDir| WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
        let (cloud, strict) = (folder(&first), folder(&second));
        let allowed = PrivacySettings { model_mode: "cloud_enabled".into(), ..PrivacySettings::default() };
        save_privacy_settings(cloud.root(), allowed).unwrap();
        remember_cloud_yes(cloud.root(), true).unwrap();
        let open = Arc::new(RwLock::new(cloud));
        app.manage(Running::over(open.clone()));
        assert!(!switched_off(app.handle()));
        *open.write().unwrap() = strict;
        assert!(switched_off(app.handle()), "the folder switched to says on-device only");
    }

    #[test]
    fn a_development_server_with_no_notes_folder_keeps_the_agent_browser_off() {
        let app = tauri::test::mock_app();
        app.manage(Running::default());
        assert!(switched_off(app.handle()), "with no folder, nothing is known");
    }

    #[test]
    fn agents_reach_websites_but_nothing_local() {
        for url in ["https://example.com/a?b=c", "http://example.com:8080/", "https://1.1.1.1/", "about:blank"] {
            assert!(parse(url).is_ok(), "{url}");
        }
        for url in [
            "http://127.0.0.1:47200/",
            "http://localhost:3000/",
            "http://mercury.localhost/",
            "http://printer.local/",
            "http://router/",
            "http://192.168.1.1/",
            "http://10.0.0.8/",
            "http://169.254.169.254/latest/meta-data",
            "http://0.0.0.0/",
            "http://100.64.0.1/",
            "http://2130706433/",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "file:///etc/passwd",
            "about:srcdoc",
            "ipc://localhost/sync",
            "tauri://localhost/",
            "not an address",
        ] {
            assert!(parse(url).is_err(), "{url}");
        }
    }

    #[test]
    fn websites_may_fill_their_own_frames() {
        let shown = |url: &str| allowed(&Url::parse(url).unwrap());
        for url in ["about:blank", "about:srcdoc", "blob:https://example.com/6f1c", "https://example.com/"] {
            assert!(shown(url), "{url}");
        }
        for url in ["blob:http://127.0.0.1:47200/6f1c", "blob:null/6f1c", "about:config", "data:text/html,hi", "file:///etc/passwd"] {
            assert!(!shown(url), "{url}");
        }
    }

    #[test]
    fn on_device_only_stops_every_page_on_the_way() {
        let shown = |url: &str, off: bool| may_show(&Url::parse(url).unwrap(), off, None);
        assert!(shown("https://example.com/", false));
        for url in ["https://example.com/", "blob:https://example.com/6f1c"] {
            assert!(!shown(url, true), "{url}");
        }
        assert!(shown("about:blank", true));
        assert!(!shown("http://127.0.0.1:47200/", false));
    }

    #[test]
    fn a_driven_window_stays_on_the_websites_of_its_workspace() {
        let shown = |url: &str, sites: &[String]| may_show(&Url::parse(url).unwrap(), false, Some(sites));
        assert!(shown("https://example.com/", &[]));
        assert!(!shown("http://example.com/", &[]));
        let sites = ["https://example.com".to_string()];
        for url in ["https://example.com/a", "blob:https://example.com/6f1c", "about:blank"] {
            assert!(shown(url, &sites), "{url}");
        }
        for url in ["https://evil.example.org/?q=a", "blob:https://evil.example.org/6f1c"] {
            assert!(!shown(url, &sites), "{url}");
        }
    }

    #[test]
    fn what_the_person_types_is_not_held_by_an_agents_fence() {
        let agent = Uuid::from_u128(7);
        fences().insert(label(agent), vec!["https://example.com".into()]);
        release(agent);
        assert!(!fences().contains_key(&label(agent)));
    }

    #[tokio::test]
    async fn a_name_is_followed_to_its_address() {
        assert!(leads_inside("localhost").await);
        assert!(!leads_inside("nowhere.invalid").await);
        assert!(reachable("https://1.1.1.1/").await.is_ok());
        assert!(reachable("about:blank").await.is_ok());
        assert!(reachable("http://127.0.0.1:47200/").await.is_err());
    }
}
