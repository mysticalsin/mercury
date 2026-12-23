//! `mercury://chat/<id>`, `mercury://page/<id>` and `mercury://card/<id>` open that place in the workspace.
//! They do nothing else: a link comes from anywhere, so it may only show.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Url};

use crate::shell::Signal;
use crate::tray;

/// A link that arrived before the workspace could hear it.
static WAITING: Mutex<Option<Signal>> = Mutex::new(None);
static HEARING: AtomicBool = AtomicBool::new(false);

fn parse(url: &Url) -> Option<Signal> {
    if url.scheme() != "mercury" || url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    if !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return None;
    }
    let kind = ["chat", "page", "card"].into_iter().find(|kind| url.host_str() == Some(kind))?;
    let id = url.path().strip_prefix('/')?;
    let plain = !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    plain.then(|| Signal::Link { kind, id: id.into() })
}

fn waiting() -> std::sync::MutexGuard<'static, Option<Signal>> {
    WAITING.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// macOS handed Mercury these addresses. Main thread only.
pub fn opened(app: &AppHandle, urls: &[Url]) {
    let Some(link) = urls.iter().find_map(parse) else { return };
    if HEARING.load(Ordering::Relaxed) {
        tray::tell(app, link);
    } else {
        *waiting() = Some(link);
    }
}

/// The workspace has spoken, so it can hear now.
pub fn ready(app: &AppHandle) {
    HEARING.store(true, Ordering::Relaxed);
    if let Some(link) = waiting().take() {
        let handle = app.clone();
        crate::report("link", app.run_on_main_thread(move || tray::tell(&handle, link)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<Signal> {
        parse(&Url::parse(text).unwrap())
    }

    #[test]
    fn a_link_names_one_chat_page_or_card() {
        for kind in ["chat", "page", "card"] {
            assert_eq!(read(&format!("mercury://{kind}/ab-12_C")), Some(Signal::Link { kind, id: "ab-12_C".into() }));
        }
    }

    #[test]
    fn a_link_cannot_ask_for_anything_else() {
        let long = format!("mercury://chat/{}", "a".repeat(65));
        for text in [
            "mercury://settings/privacy",
            "mercury://chat/",
            "mercury://chat",
            "mercury://chat/a/b",
            "mercury://chat/a%2Fb",
            "mercury://chat/a?send=yes",
            "mercury://chat/a#approve",
            "mercury://someone@chat/a",
            "mercury://chat:80/a",
            "https://chat/a",
            "mercury:chat/a",
            &long,
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn macos_knows_that_the_addresses_are_ours() {
        let plist = include_str!("../Info.plist");
        assert!(plist.contains("<key>CFBundleURLTypes</key>") && plist.contains("<string>mercury</string>"));
    }
}
