//! What macOS draws for Mercury: the material behind the window, the two icons, and how it learns that the
//! screen is on show.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use macos_bridge::Presenting;
use tauri::image::Image;
use tauri::utils::config::WindowEffectsConfig;
use tauri::window::{Effect, EffectState};
use tauri::{AppHandle, Manager};

use crate::shell::{ASK, MAIN, Signal, shell, signal};
use crate::windows;

macro_rules! look {
    ($name:literal) => {
        (
            include_bytes!(concat!("../icons/looks/", $name, ".png")) as &[u8],
            include_bytes!(concat!("../icons/looks/", $name, "-menu.png")) as &[u8],
        )
    };
}

/// The Dock and menu bar pictures of one of the six icons.
fn icon(name: &str) -> Option<(&'static [u8], &'static [u8])> {
    Some(match name {
        "Graphite" => look!("graphite"),
        "Paper" => look!("paper"),
        "Harbor" => look!("harbor"),
        "Umber" => look!("umber"),
        "Dusk" => look!("dusk"),
        "Sage" => look!("sage"),
        _ => return None,
    })
}

/// Puts the chosen icons back after the menu bar showed something else. Main thread only.
pub fn restore(app: &AppHandle, name: &str) -> tauri::Result<()> {
    SHOWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
    if icon(name).is_none()
        && let Some(tray) = app.tray_by_id(crate::tray::TRAY)
    {
        return tray.set_icon_templated(Some(Image::from_bytes(include_bytes!("../icons/menubar.png"))?));
    }
    icons(app, name)
}

static SHOWN: Mutex<String> = Mutex::new(String::new());

/// Changes the Dock and menu bar icons when the choice changes. Main thread only.
pub fn icons(app: &AppHandle, name: &str) -> tauri::Result<()> {
    let mut shown = SHOWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some((dock, menu)) = icon(name) else { return Ok(()) };
    if *shown == name {
        return Ok(());
    }
    *shown = name.into();
    match macos_bridge::set_dock_icon(dock) {
        Ok(()) | Err(macos_bridge::Error::Unsupported) => {}
        Err(error) => tracing::warn!("the Dock icon did not change: {error}"),
    }
    if let Some(tray) = app.tray_by_id(crate::tray::TRAY) {
        // Graphite keeps the plain shape that follows the colour of the menu bar.
        let plain = name == "Graphite";
        let picture = Image::from_bytes(if plain { include_bytes!("../icons/menubar.png") } else { menu })?;
        if plain { tray.set_icon_templated(Some(picture))? } else { tray.set_icon(Some(picture))? }
    }
    Ok(())
}

/// Glass shows only when it is wanted and the person has not asked macOS to reduce transparency.
fn glassy(wanted: bool, reduced: bool) -> bool {
    wanted && !reduced
}

/// The material behind the workspace: 0 before the first time, then 1 solid and 2 glass.
static SET: AtomicU8 = AtomicU8::new(0);

/// Puts the system material behind the workspace, or takes it away, and tells the page. Main thread only.
pub fn glass(app: &AppHandle) -> tauri::Result<()> {
    if !cfg!(target_os = "macos") {
        return Ok(());
    }
    let Some(main) = app.get_webview_window(MAIN) else { return Ok(()) };
    let wanted = shell(app).desk().glass;
    let on = glassy(wanted, macos_bridge::reduce_transparency().unwrap_or(true));
    if SET.swap(1 + u8::from(on), Ordering::Relaxed) == 1 + u8::from(on) {
        return Ok(());
    }
    let material = on.then(|| WindowEffectsConfig {
        effects: vec![Effect::Sidebar],
        state: Some(EffectState::FollowsWindowActiveState),
        ..Default::default()
    });
    main.set_effects(material)?;
    signal(app, MAIN, Signal::Glass { on });
    Ok(())
}

/// Tells the workspace, the quick window and the notches when the screen starts or stops being on show. Main thread only.
pub fn watch(app: &AppHandle) {
    crate::report("window material", glass(app));
    let Ok(now) = macos_bridge::presenting() else { return };
    let was = std::mem::replace(&mut *shell(app).presenting(), now);
    if was != now {
        for label in windows::notches(app).iter().map(String::as_str).chain([MAIN, ASK]) {
            tell(app, label, now);
        }
    }
}

/// What otherwise only a change would tell. A page that has just loaded has heard none of it.
fn standing(now: Presenting, material: u8) -> [Signal; 2] {
    let Presenting { mirrored, full_screen } = now;
    [Signal::Presenting { mirrored, full_screen }, Signal::Glass { on: material == 2 }]
}

/// Says it again to the workspace.
pub fn recall(app: &AppHandle) {
    let now = *shell(app).presenting();
    for said in standing(now, SET.load(Ordering::Relaxed)) {
        signal(app, MAIN, said);
    }
}

pub fn tell(app: &AppHandle, label: &str, Presenting { mirrored, full_screen }: Presenting) {
    signal(app, label, Signal::Presenting { mirrored, full_screen });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_of_the_six_icons_has_a_dock_and_a_menu_bar_picture() {
        let mut seen = vec![];
        for name in ["Graphite", "Paper", "Harbor", "Umber", "Dusk", "Sage"] {
            let (dock, menu) = icon(name).unwrap();
            let size = |png| Image::from_bytes(png).map(|image| image.width()).unwrap();
            assert_eq!((size(dock), size(menu)), (512, 44), "{name}");
            assert!(!seen.contains(&dock), "{name} looks like another one");
            seen.push(dock);
        }
        assert!(icon("").is_none());
    }

    #[test]
    fn a_page_that_loads_hears_what_is_already_so() {
        let now = Presenting { mirrored: true, full_screen: false };
        let [screen, material] = standing(now, 2);
        assert_eq!(screen, Signal::Presenting { mirrored: true, full_screen: false });
        assert_eq!(material, Signal::Glass { on: true });
        assert_eq!(standing(now, 1)[1], Signal::Glass { on: false });
    }

    #[test]
    fn reduce_transparency_wins_over_the_setting() {
        assert!(glassy(true, false));
        assert!(!glassy(true, true));
        assert!(!glassy(false, false));
    }
}
