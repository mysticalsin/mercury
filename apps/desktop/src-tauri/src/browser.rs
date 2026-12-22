//! Browser windows for agents. Each agent has a data store of its own, and no page in one can reach Mercury.

use std::net::IpAddr;
#[cfg(not(target_os = "macos"))]
use std::path::PathBuf;

use tauri::webview::{NewWindowResponse, PermissionResponse};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};
use uuid::Uuid;

/// No capability names windows that start with this.
fn label(agent: Uuid) -> String {
    format!("web-{}", agent.simple())
}

/// Public websites only. Services on this computer and the local network stay out of reach.
fn allowed(url: &Url) -> bool {
    if cfg!(debug_assertions) && std::env::var_os("MERCURY_DEV_SITES").is_some() {
        return matches!(url.scheme(), "http" | "https" | "about");
    }
    let public = match url.host() {
        Some(host) => match host.to_string().trim_matches(['[', ']']).parse::<IpAddr>() {
            Ok(IpAddr::V4(ip)) => {
                let [first, second, ..] = ip.octets();
                let shared = first == 100 && (64..128).contains(&second);
                !(shared || first == 0 || ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_broadcast())
            }
            // Written-out IPv6 addresses are not how anyone names a public website.
            Ok(IpAddr::V6(_)) => false,
            Err(_) => {
                let name = host.to_string();
                let name = name.trim_end_matches('.');
                name.contains('.') && !name.ends_with(".localhost") && !name.ends_with(".local")
            }
        },
        None => false,
    };
    matches!(url.scheme(), "http" | "https") && public || url.as_str() == "about:blank"
}

fn parse(url: &str) -> Result<Url, String> {
    let url = Url::parse(url).map_err(|_| "This is not a web address.".to_string())?;
    if allowed(&url) { Ok(url) } else { Err("Agent browsers open public websites only.".into()) }
}

#[cfg(not(target_os = "macos"))]
fn folder(app: &AppHandle, agent: Uuid) -> Result<PathBuf, String> {
    let data = app.path().app_data_dir().map_err(|error| error.to_string())?;
    Ok(data.join("browsers").join(agent.simple().to_string()))
}

/// Opens `url` in the agent's window, or moves the window there. Main thread only.
pub fn open(app: &AppHandle, agent: Uuid, url: &str) -> Result<(), String> {
    let url = parse(url)?;
    let label = label(agent);
    if let Some(window) = app.get_webview_window(&label) {
        window.navigate(url).and_then(|()| window.show()).and_then(|()| window.set_focus()).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let handle = app.clone();
    let opener = label.clone();
    let builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url))
        .title("Agent browser")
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
}
