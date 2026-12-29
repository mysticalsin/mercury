//! `mercury://chat/<id>`, `mercury://page/<id>` and `mercury://card/<id>` open that place in the workspace.
//! They do nothing else: a link comes from anywhere, so it may only show.
//! `mercury://capture` opens quick capture. Words given as `?text=` are put into it for the person to
//! look at: nothing is saved until they press Save.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Url};

use crate::shell::Signal;
use crate::{tray, windows};

/// A link that arrived before the workspace could hear it.
static WAITING: Mutex<Option<Signal>> = Mutex::new(None);
static HEARING: AtomicBool = AtomicBool::new(false);

/// The most characters a link may put into quick capture.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const MOST_WORDS: usize = 4_000;

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse(url: &Url) -> Option<Signal> {
    if url.scheme() != "mercury" || url.fragment().is_some() {
        return None;
    }
    if !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return None;
    }
    if url.host_str() == Some("capture") {
        let mut words = url.query_pairs();
        let text = match words.next() {
            None => String::new(),
            Some((name, value)) if name == "text" => value.chars().take(MOST_WORDS).collect(),
            Some(_) => return None,
        };
        return (matches!(url.path(), "" | "/") && words.next().is_none()).then_some(Signal::Capture { text });
    }
    if url.query().is_some() {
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
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn opened(app: &AppHandle, urls: &[Url]) {
    let Some(link) = urls.iter().find_map(parse) else { return };
    if HEARING.load(Ordering::Relaxed) {
        hand_over(app, link);
    } else {
        *waiting() = Some(link);
    }
}

/// Quick capture needs no workspace window. Everything else is shown in it.
fn hand_over(app: &AppHandle, link: Signal) {
    match link {
        Signal::Capture { text } => crate::report("capture", windows::capture(app, text)),
        link => tray::tell(app, link),
    }
}

/// The workspace has spoken, so it can hear now.
pub fn ready(app: &AppHandle) {
    HEARING.store(true, Ordering::Relaxed);
    if let Some(link) = waiting().take() {
        let handle = app.clone();
        crate::report("link", app.run_on_main_thread(move || hand_over(&handle, link)));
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
    fn a_capture_link_only_fills_in_words() {
        assert_eq!(read("mercury://capture"), Some(Signal::Capture { text: String::new() }));
        assert_eq!(read("mercury://capture?text=low%20water"), Some(Signal::Capture { text: "low water".into() }));
        for text in ["mercury://capture/save", "mercury://capture?save=1", "mercury://capture?text=a&save=1", "mercury://capture#now"] {
            assert_eq!(read(text), None, "{text}");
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
