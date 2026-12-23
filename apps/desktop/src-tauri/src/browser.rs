//! Browser windows for agents. Each agent has a data store of its own, and no page in one can reach Mercury.

use std::net::Ipv4Addr;
#[cfg(not(target_os = "macos"))]
use std::path::PathBuf;

use guard::net::is_blocked_ssrf_ip;
use tauri::webview::{NewWindowResponse, PermissionResponse};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};
use uuid::Uuid;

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

/// Opens `url` in the agent's window, or moves the window there. Main thread only.
pub fn open(app: &AppHandle, agent: Uuid, url: Url) -> Result<(), String> {
    let label = label(agent);
    if let Some(window) = app.get_webview_window(&label) {
        window.navigate(url).and_then(|()| window.show()).and_then(|()| window.set_focus()).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let handle = app.clone();
    let opener = label.clone();
    let builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url))
        .title("Agent browser")
        .content_protected(crate::windows::hidden_from_sharing(app))
        .inner_size(1120.0, 780.0)
        .min_inner_size(480.0, 360.0)
        .on_navigation(allowed)
        .on_new_window(move |url, _| {
            // One window per agent, so a link that wants its own replaces the page.
            if let Some(window) = handle.get_webview_window(&opener).filter(|_| allowed(&url)) {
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
    builder.build().map(drop).map_err(|error| error.to_string())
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

    #[tokio::test]
    async fn a_name_is_followed_to_its_address() {
        assert!(leads_inside("localhost").await);
        assert!(!leads_inside("nowhere.invalid").await);
        assert!(reachable("https://1.1.1.1/").await.is_ok());
        assert!(reachable("about:blank").await.is_ok());
        assert!(reachable("http://127.0.0.1:47200/").await.is_err());
    }
}
