//! Mercury's own windows: the workspace, and the dock, notch and quick-ask windows that float above other apps.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use macos_bridge::{Error, Layer, Rect};
use tauri::utils::config::BackgroundThrottlingPolicy;
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse};
use tauri::window::Color;
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, Monitor, PhysicalPosition, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent, Wry,
};

use crate::commands::Listening;
use crate::instance::Apart;
use crate::shell::{ASK, DOCK, Edge, MAIN, NOTCH, OVERLAYS, Signal, shell, signal};

/// The window the design was measured in, and the smallest one its layout tests cover.
const REFERENCE: (f64, f64) = (1728.0, 1084.0);
const SMALLEST: (f64, f64) = (850.0, 660.0);
/// Room for a dock at its largest, a chat beside it and the chat's shadow.
const DOCK_WIDTH: f64 = 540.0;
const NOTCH_SIZE: (f64, f64) = (460.0, 500.0);
/// The panel is 680 wide. The rest is room for its shadow, which the window would cut off.
const ASK_SIZE: (f64, f64) = (760.0, 576.0);
/// The three window buttons end here.
const BUTTONS: u32 = 78;

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// What macOS calls the display.
    pub name: String,
    pub frame: Rect,
    /// Without the menu bar and the system dock.
    pub work: Rect,
    pub notch: Option<Rect>,
}

fn screen(monitor: &Monitor, notches: &[macos_bridge::Display]) -> Screen {
    let scale = monitor.scale_factor();
    let position = monitor.position().to_logical::<f64>(scale);
    let size = monitor.size().to_logical::<f64>(scale);
    let work = monitor.work_area();
    let (at, area) = (work.position.to_logical::<f64>(scale), work.size.to_logical::<f64>(scale));
    let frame = Rect { x: position.x, y: position.y, width: size.width, height: size.height };
    let same = notches
        .iter()
        .find(|display| (display.frame.x - frame.x).abs() < 1.0 && (display.frame.y - frame.y).abs() < 1.0);
    Screen {
        name: same.map(|display| display.name.clone()).or_else(|| monitor.name().cloned()).unwrap_or_default(),
        frame,
        work: Rect { x: at.x, y: at.y, width: area.width, height: area.height },
        notch: same.and_then(|display| display.notch),
    }
}

/// The screen a setting names. `automatic` stands for an empty choice. A display that is no longer
/// connected leaves the screen the workspace is on.
fn pick(choice: &str, screens: &[Screen], home: Option<&Screen>, automatic: Option<&Screen>) -> Option<Screen> {
    let named = match choice {
        "" => automatic,
        "window" => home,
        name => screens.iter().find(|screen| screen.name == name),
    };
    named.or(home).or(screens.first()).cloned()
}

/// The notch windows: the main one, and one for each further display.
pub fn notches(app: &AppHandle) -> Vec<String> {
    app.webview_windows().into_keys().filter(|label| label.starts_with(NOTCH)).collect()
}

/// Every floating window there is.
pub fn overlays(app: &AppHandle) -> Vec<String> {
    app.webview_windows()
        .into_keys()
        .filter(|label| OVERLAYS.contains(&label.as_str()) || label.starts_with(NOTCH))
        .collect()
}

/// Call on the main thread. The main display comes first.
pub fn screens(app: &AppHandle) -> Vec<Screen> {
    let notches = macos_bridge::displays().unwrap_or_default();
    let primary = app.primary_monitor().ok().flatten();
    let mut monitors = app.available_monitors().unwrap_or_default();
    monitors.sort_by_key(|monitor| primary.as_ref().map(Monitor::position) != Some(monitor.position()));
    monitors.iter().map(|monitor| screen(monitor, &notches)).collect()
}

/// Where the workspace opens: where it was, if that is still on a screen, or the reference size.
fn opening(saved: Option<Rect>, screens: &[Screen]) -> Rect {
    let Some(first) = screens.first() else {
        return Rect { x: 0.0, y: 0.0, width: REFERENCE.0, height: REFERENCE.1 };
    };
    let reachable = |rect: &Rect, screen: &Screen| {
        // Enough of the top bar to drag the window by.
        let shown = (rect.x + rect.width).min(screen.work.x + screen.work.width) - rect.x.max(screen.work.x);
        shown >= 120.0 && rect.y >= screen.work.y - 1.0 && rect.y <= screen.work.y + screen.work.height - 40.0
    };
    if let Some(saved) = saved
        && let Some(screen) = screens.iter().find(|screen| reachable(&saved, screen))
    {
        return Rect {
            width: saved.width.clamp(SMALLEST.0, screen.work.width.max(SMALLEST.0)),
            height: saved.height.clamp(SMALLEST.1, screen.work.height.max(SMALLEST.1)),
            ..saved
        };
    }
    let (width, height) = (REFERENCE.0.min(first.work.width), REFERENCE.1.min(first.work.height));
    Rect {
        x: first.work.x + (first.work.width - width) / 2.0,
        y: first.work.y + (first.work.height - height) / 2.0,
        width,
        height,
    }
}

/// The screen under the pointer. Tauri reports the pointer in pixels of the main display, whichever one it is on.
fn under(pointer: PhysicalPosition<f64>, main_scale: f64, screens: Vec<Screen>) -> Option<Screen> {
    let at = pointer.to_logical::<f64>(main_scale);
    screens.into_iter().find(|screen| screen.frame.contains(at.x, at.y))
}

fn main_scale(app: &AppHandle) -> f64 {
    app.primary_monitor().ok().flatten().map_or(1.0, |monitor| monitor.scale_factor())
}

fn floating(label: &str, edge: Edge, screen: &Screen) -> Rect {
    let Screen { frame, work, .. } = screen;
    match label {
        DOCK => Rect {
            x: if edge == Edge::Left { frame.x } else { frame.x + frame.width - DOCK_WIDTH },
            y: work.y,
            width: DOCK_WIDTH,
            height: work.height,
        },
        label if label.starts_with(NOTCH) => {
            let centre = screen.notch.map_or(frame.x + frame.width / 2.0, |notch| notch.x + notch.width / 2.0);
            Rect { x: centre - NOTCH_SIZE.0 / 2.0, y: frame.y, width: NOTCH_SIZE.0, height: NOTCH_SIZE.1 }
        }
        _ => Rect {
            x: work.x + (work.width - ASK_SIZE.0) / 2.0,
            y: work.y + (work.height * 0.18).min((work.height - ASK_SIZE.1).max(0.0)),
            width: ASK_SIZE.0,
            height: ASK_SIZE.1,
        },
    }
}

fn place(app: &AppHandle, window: &WebviewWindow, rect: Rect) -> tauri::Result<()> {
    shell(app).surfaces().entry(window.label().to_string()).or_default().frame = rect;
    window.set_size(LogicalSize::new(rect.width, rect.height))?;
    window.set_position(LogicalPosition::new(rect.x, rect.y))
}

/// Opens a website or a mail address in the person's own app.
pub fn open_outside(url: &Url) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https" | "mailto") {
        return Err("Only websites and mail addresses can be opened.".into());
    }
    tauri_plugin_opener::open_url(url.as_str(), None::<&str>).map_err(|error| error.to_string())
}

fn send_outside(url: &Url) {
    if let Err(error) = open_outside(url) {
        tracing::warn!("a link was not opened: {error}");
    }
}

/// Where running downloads go. macOS names the file only when a download starts.
#[derive(Default)]
struct Downloads(Mutex<HashMap<Url, PathBuf>>);

impl Downloads {
    /// What to tell the workspace once a download has ended.
    fn follow(&self, event: DownloadEvent) -> Option<Signal> {
        let mut running = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match event {
            DownloadEvent::Requested { url, destination } => {
                running.insert(url, destination.clone());
                None
            }
            DownloadEvent::Finished { url, path, success } => {
                let started = running.remove(&url);
                let path = path.or(started).unwrap_or_default().display().to_string();
                Some(Signal::Downloaded { path, done: success })
            }
            _ => None,
        }
    }
}

/// Whether a new window must be left out of screen sharing. Every window of Mercury is built with it.
pub fn hidden_from_sharing(app: &AppHandle) -> bool {
    shell(app).device().hide_from_sharing
}

/// Applies a change of that setting to the windows that are already open. Main thread only.
pub fn hide_from_sharing(app: &AppHandle, hide: bool) -> tauri::Result<()> {
    app.webview_windows().values().try_for_each(|window| window.set_content_protected(hide))
}

/// A window of the interface. It can show nothing but Mercury's own pages.
fn page<'a>(app: &'a AppHandle, label: &str) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    let home = shell(app).home.clone();
    let apart = app.try_state::<Apart>().map(|apart| *apart);
    let about = serde_json::json!({
        "view": if label.starts_with(NOTCH) { NOTCH } else { label },
        "label": label,
        "platform": std::env::consts::OS,
        "version": app.package_info().version.to_string(),
        "inset": if cfg!(target_os = "macos") { BUTTONS } else { 0 },
        "abilities": crate::abilities(if label.starts_with(NOTCH) { NOTCH } else { label }, apart.is_some()),
    });
    let entry = home.entry();
    let owner = home.clone();
    let (handle, downloads) = (app.clone(), Downloads::default());
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::External(entry))
        .title("Mercury")
        .content_protected(hidden_from_sharing(app))
        .initialization_script(format!("Object.defineProperty(window, '__MERCURY__', {{ value: Object.freeze({about}) }})"))
        .on_navigation(move |url| {
            let own = owner.owns(url) || url.scheme() == "about";
            if !own {
                send_outside(url);
            }
            own
        })
        .on_new_window(|url, _| {
            send_outside(&url);
            NewWindowResponse::Deny
        })
        .on_download(move |_, event| {
            if let Some(ended) = downloads.follow(event) {
                signal(&handle, MAIN, ended);
            }
            true
        })
        // Only the interface can ask here, and macOS still asks the person.
        .on_permission_request(|_, kind| match kind {
            PermissionKind::Microphone => PermissionResponse::Allow,
            _ => PermissionResponse::Deny,
        })
        // The workspace keeps watching agents while it is closed to the menu bar.
        .background_throttling(BackgroundThrottlingPolicy::Disabled)
        // The interface accepts dropped files itself.
        .disable_drag_drop_handler();
    with_own_store(builder, apart)
}

type Builder<'a> = WebviewWindowBuilder<'a, Wry, AppHandle>;

/// WebKit goes by the bundle, which a test copy shares, so its pages get a store of their own.
#[cfg(target_os = "macos")]
fn with_own_store(builder: Builder<'_>, apart: Option<Apart>) -> Builder<'_> {
    match apart {
        Some(Apart(store)) => builder.profile_identifier(store),
        None => builder,
    }
}

/// Elsewhere the store goes by folders, which the test copy's own identifier already moves.
#[cfg(not(target_os = "macos"))]
fn with_own_store(builder: Builder<'_>, _: Option<Apart>) -> Builder<'_> {
    builder
}

pub fn open_main(app: &AppHandle) -> tauri::Result<()> {
    let (saved, maximized) = {
        let shell = shell(app);
        let device = shell.device();
        (device.window, device.maximized)
    };
    let rect = opening(saved, &screens(app));
    let builder = page(app, MAIN)
        .inner_size(rect.width, rect.height)
        .min_inner_size(SMALLEST.0, SMALLEST.1)
        .position(rect.x, rect.y)
        .maximized(maximized)
        // A page that is gone can no longer stop the sound capture it started.
        .on_page_load(|main, load| {
            if load.event() == PageLoadEvent::Started {
                main.state::<Listening>().stop();
            }
        })
        .background_color(Color(0x00, 0x00, 0x00, 0xff));
    #[cfg(target_os = "macos")]
    let builder = builder
        // Lets the system material show where the page paints nothing. See `look::glass`.
        .transparent(true)
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        // Centred in the 40 point top bar.
        .traffic_light_position(LogicalPosition::new(14.0, 20.0));
    let main = builder.build()?;
    let (app, fullscreen) = (app.clone(), AtomicBool::new(false));
    main.clone().on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            close_main(&app);
        }
        WindowEvent::Focused(focused) => attend(&app, *focused),
        WindowEvent::Resized(_) | WindowEvent::Moved(_) => {
            remember(&app, &main);
            let full = main.is_fullscreen().unwrap_or(false);
            if cfg!(target_os = "macos") && fullscreen.swap(full, Ordering::Relaxed) != full {
                signal(&app, MAIN, Signal::Inset { left: if full { 0 } else { BUTTONS } });
            }
        }
        _ => {}
    });
    Ok(())
}

/// The notch drops no cards while the person is already looking at Mercury.
fn attend(app: &AppHandle, front: bool) {
    shell(app).front.store(front, Ordering::Relaxed);
    for notch in notches(app) {
        signal(app, &notch, Signal::Front { front });
    }
}

fn remember(app: &AppHandle, main: &WebviewWindow) {
    let is = |state: tauri::Result<bool>| state.unwrap_or(false);
    if is(main.is_minimized()) || is(main.is_fullscreen()) || !is(main.is_visible()) {
        return;
    }
    let maximized = is(main.is_maximized());
    let shell = shell(app);
    shell.device().maximized = maximized;
    if let (false, Ok(scale), Ok(position), Ok(size)) =
        (maximized, main.scale_factor(), main.outer_position(), main.inner_size())
    {
        let (position, size) = (position.to_logical::<f64>(scale), size.to_logical::<f64>(scale));
        shell.device().window = Some(Rect { x: position.x, y: position.y, width: size.width, height: size.height });
    }
}

/// Hides the workspace. Agents, the menu bar item and the floating windows go on.
fn close_main(app: &AppHandle) {
    let Some(main) = app.get_webview_window(MAIN) else { return };
    remember(app, &main);
    let first = {
        let shell = shell(app);
        let first = !std::mem::replace(&mut shell.device().closed_before, true);
        shell.save();
        first
    };
    if main.is_fullscreen().unwrap_or(false) {
        // Hiding a full-screen window leaves an empty black desktop behind.
        let _ = main.set_fullscreen(false);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(900));
            let _ = main.hide();
        });
    } else {
        let _ = main.hide();
    }
    if first {
        signal(app, MAIN, Signal::Closed);
    }
}

pub fn show_main(app: &AppHandle) {
    let Some(main) = app.get_webview_window(MAIN) else { return };
    let _ = main.show();
    let _ = main.unminimize();
    let _ = main.set_focus();
}

fn overlay(app: &AppHandle, label: &str) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(label) {
        return Ok(window);
    }
    let window = page(app, label)
        .title(match label {
            DOCK => "Agent dock",
            label if label.starts_with(NOTCH) => "Agent activity",
            _ => "Ask Mercury",
        })
        .visible(false)
        // On a Mac, a focused web view brings all of Mercury forward as it is made, and quick ask is made ahead
        // of time. `macos_bridge::show` hands it the keyboard when it opens.
        .focused(label == ASK && !cfg!(target_os = "macos"))
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .accept_first_mouse(true)
        .build()?;
    match macos_bridge::float(&window, if label.starts_with(NOTCH) { Layer::MenuBar } else { Layer::Floating }) {
        Ok(()) | Err(Error::Unsupported) => {}
        Err(error) => tracing::warn!("{label} may not stay above other apps: {error}"),
    }
    // Command-W reaches whichever window has the keyboard. These are never taken apart, see `arrange`.
    let kept = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            if kept.label() == ASK {
                let _ = kept.hide();
            }
        }
    });
    if !label.starts_with(NOTCH) {
        let app = app.clone();
        window.on_window_event(move |event| {
            if let WindowEvent::Focused(focused) = event {
                attend(&app, *focused);
            }
        });
    }
    if label == ASK {
        let (app, ask) = (app.clone(), window.clone());
        window.on_window_event(move |event| {
            if let WindowEvent::Focused(false) = event {
                let (app, ask) = (app.clone(), ask.clone());
                let time = shell(&app).asked.load(Ordering::Relaxed);
                std::thread::spawn(move || {
                    // X11 takes the keyboard away for a moment while a shortcut is pressed.
                    std::thread::sleep(Duration::from_millis(120));
                    let held = shell(&app).keep_ask.load(Ordering::Relaxed);
                    if !held && !ask.is_focused().unwrap_or(false) && shell(&app).asked.load(Ordering::Relaxed) == time {
                        let _ = ask.hide();
                    }
                });
            }
        });
    }
    Ok(window)
}

/// Shows a floating window without bringing the workspace forward.
fn reveal(app: &AppHandle, window: &WebviewWindow, keyboard: bool) -> tauri::Result<()> {
    if macos_bridge::show(window, keyboard).is_err() {
        window.show()?;
        if keyboard {
            // GTK shows a window a moment later and gives it no keyboard before that.
            let window = window.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(50));
                let _ = window.set_focus();
            });
        }
    }
    shell(app).surfaces().entry(window.label().to_string()).or_default().pointer = None;
    window.set_ignore_cursor_events(true)
}

/// The screen the workspace is on.
fn beside_main(app: &AppHandle) -> Option<Screen> {
    let notches = macos_bridge::displays().unwrap_or_default();
    let monitor = app.get_webview_window(MAIN).and_then(|main| main.current_monitor().ok().flatten());
    monitor.map(|monitor| screen(&monitor, &notches)).or_else(|| screens(app).into_iter().next())
}

/// Brings the dock and notch windows in line with the settings and the displays. Main thread only.
///
/// A window that is not wanted is hidden and kept. `macos_bridge::float` changes its class while WebKit watches
/// it, and on a Mac taking it apart afterwards ends the app.
pub fn arrange(app: &AppHandle) -> tauri::Result<()> {
    let (edge, notch, ask, dock_display, notch_display, every) = {
        let shell = shell(app);
        let desk = shell.desk();
        let ask = desk.ask_key.is_some() || desk.capture_key.is_some();
        let notch = desk.notch || crate::talk::talking();
        (desk.dock, notch, ask, desk.dock_display.clone(), desk.notch_display.clone(), desk.notch_every)
    };
    if ask {
        // Built ahead of time, so that the shortcut feels instant.
        overlay(app, ASK)?;
    }
    let displays = screens(app);
    let home = beside_main(app);
    let camera = displays.iter().find(|screen| screen.notch.is_some()).or(displays.first());
    let docked = pick(&dock_display, &displays, home.as_ref(), home.as_ref());
    let top = pick(&notch_display, &displays, home.as_ref(), camera);
    let mut wanted = vec![(DOCK.to_string(), docked.filter(|_| edge.is_some()))];
    wanted.push((NOTCH.to_string(), top.clone().filter(|_| notch)));
    let others = displays.iter().filter(|screen| notch && every && Some(*screen) != top.as_ref());
    wanted.extend(others.enumerate().map(|(n, screen)| (format!("{NOTCH}-{}", n + 1), Some(screen.clone()))));
    // A display that went away leaves its capsule behind.
    let spare = notches(app).into_iter().filter(|label| !wanted.iter().any(|(kept, _)| kept == label));
    wanted.extend(spare.collect::<Vec<_>>().into_iter().map(|label| (label, None)));
    for (label, screen) in wanted {
        let Some(screen) = screen else {
            if let Some(window) = app.get_webview_window(&label) {
                window.hide()?;
            }
            continue;
        };
        let shown = match app.get_webview_window(&label) {
            Some(window) => window.is_visible()?,
            None => false,
        };
        let window = overlay(app, &label)?;
        place(app, &window, floating(&label, edge.unwrap_or(Edge::Right), &screen))?;
        if !shown {
            reveal(app, &window, false)?;
        }
        if label.starts_with(NOTCH) {
            // It may have moved to another kind of display.
            signal(app, &label, Signal::Displays);
        }
    }
    Ok(())
}

pub fn toggle_ask(app: &AppHandle, key: bool) -> tauri::Result<()> {
    let window = overlay(app, ASK)?;
    if window.is_visible()? {
        return window.hide();
    }
    show_ask(app, &window, Signal::Asked { key })
}

/// The quick-ask window as a place to keep something. It never closes one that is open.
pub fn capture(app: &AppHandle, text: String) -> tauri::Result<()> {
    let window = overlay(app, ASK)?;
    if window.is_visible()? {
        window.set_focus()?;
        signal(app, ASK, Signal::Capture { text });
        return Ok(());
    }
    show_ask(app, &window, Signal::Capture { text })
}

fn show_ask(app: &AppHandle, window: &WebviewWindow, then: Signal) -> tauri::Result<()> {
    let pointed = app.cursor_position().ok().and_then(|pointer| under(pointer, main_scale(app), screens(app)));
    let screen = pointed.or_else(|| beside_main(app));
    if let Some(screen) = screen {
        place(app, window, floating(ASK, Edge::Right, &screen))?;
    }
    shell(app).asked.fetch_add(1, Ordering::Relaxed);
    shell(app).keep_ask.store(false, Ordering::Relaxed);
    reveal(app, window, true)?;
    signal(app, ASK, then);
    Ok(())
}

pub fn toggle_notch(app: &AppHandle) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(NOTCH) else { return Ok(()) };
    reveal(app, &window, true)?;
    signal(app, NOTCH, Signal::Toggle);
    Ok(())
}

/// Returns the keyboard to the app the person was using.
pub fn let_go(app: &AppHandle, label: &str) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(label) else { return Ok(()) };
    // A dock or notch that was turned off stays hidden.
    let shown = window.is_visible()?;
    window.hide()?;
    if label == ASK || !shown { Ok(()) } else { reveal(app, &window, false) }
}

/// Lets clicks through wherever a floating window shows nothing. Main thread only.
///
/// macOS and X11 can both ignore the pointer for a whole window but not for its empty parts,
/// so the answer has to follow the pointer.
pub fn follow_pointer(app: &AppHandle) {
    let Ok(pointer) = app.cursor_position() else { return };
    let pointer = pointer.to_logical::<f64>(main_scale(app));
    for label in overlays(app) {
        let label = label.as_str();
        let Some(window) = app.get_webview_window(label) else { continue };
        let (Ok(true), Ok(at), Ok(scale)) = (window.is_visible(), window.inner_position(), window.scale_factor()) else {
            continue;
        };
        let mut at = at.to_logical::<f64>(scale);
        let (was, now, x, y) = {
            let shell = shell(app);
            let mut surfaces = shell.surfaces();
            let surface = surfaces.entry(label.to_string()).or_default();
            if cfg!(target_os = "linux") {
                // GTK may still report the corner it first opened the window in.
                at = LogicalPosition::new(surface.frame.x, surface.frame.y);
            }
            let (x, y) = (pointer.x - at.x, pointer.y - at.y);
            let now = surface.parts.iter().any(|part| part.contains(x, y)).then_some((x, y));
            (std::mem::replace(&mut surface.pointer, now), now, x, y)
        };
        if was.is_some() != now.is_some() {
            let _ = window.set_ignore_cursor_events(now.is_none());
        }
        if was != now {
            signal(app, label, Signal::Pointer { inside: now.is_some(), x, y });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect { x, y, width, height }
    }

    fn laptop() -> Screen {
        Screen {
            name: "Built-in".into(),
            frame: rect(0.0, 0.0, 1512.0, 982.0),
            work: rect(0.0, 33.0, 1512.0, 949.0),
            notch: Some(rect(663.0, 0.0, 186.0, 33.0)),
        }
    }

    fn desk() -> Screen {
        let (frame, work) = (rect(1512.0, -200.0, 2560.0, 1440.0), rect(1512.0, -176.0, 2560.0, 1416.0));
        Screen { name: "Studio".into(), frame, work, notch: None }
    }

    #[test]
    fn floating_windows_are_never_taken_apart() {
        let source = include_str!("windows.rs");
        for call in [concat!(".destroy", "()"), concat!(".close", "()")] {
            assert!(!source.contains(call), "{call}");
        }
    }

    #[test]
    fn the_first_window_has_the_reference_size_where_it_fits() {
        assert_eq!(opening(None, &[desk()]), rect(1928.0, -10.0, 1728.0, 1084.0));
        assert_eq!(opening(None, &[laptop()]), laptop().work);
    }

    #[test]
    fn a_window_returns_to_where_it_was() {
        let was = rect(1600.0, 100.0, 1200.0, 800.0);
        assert_eq!(opening(Some(was), &[laptop(), desk()]), was);
        // The second display is gone, so nothing of the window would show.
        assert_eq!(opening(Some(was), &[laptop()]), laptop().work);
        // It was larger than what is left.
        assert_eq!(opening(Some(rect(0.0, 40.0, 3000.0, 300.0)), &[laptop()]), rect(0.0, 40.0, 1512.0, 660.0));
        // Only a corner without the top bar would show.
        assert_eq!(opening(Some(rect(100.0, -400.0, 1200.0, 800.0)), &[laptop()]), laptop().work);
    }

    #[test]
    fn floating_windows_sit_at_their_edge_of_the_screen() {
        assert_eq!(floating(DOCK, Edge::Right, &laptop()), rect(972.0, 33.0, 540.0, 949.0));
        assert_eq!(floating(DOCK, Edge::Left, &desk()), rect(1512.0, -176.0, 540.0, 1416.0));
        // Around the camera, above the menu bar.
        assert_eq!(floating(NOTCH, Edge::Right, &laptop()), rect(526.0, 0.0, 460.0, 500.0));
        assert_eq!(floating(NOTCH, Edge::Right, &desk()), rect(2562.0, -200.0, 460.0, 500.0));
        let ask = floating(ASK, Edge::Right, &laptop());
        assert_eq!((ask.x, ask.width), (376.0, 760.0));
        assert!(ask.y > 33.0 && ask.y + ask.height < 982.0);
    }

    #[test]
    fn a_chosen_display_falls_back_to_the_one_with_the_workspace() {
        let screens = [laptop(), desk()];
        let (home, camera) = (desk(), laptop());
        let on = |choice: &str, screens: &[Screen]| pick(choice, screens, Some(&home), Some(&camera));
        assert_eq!(on("", &screens), Some(laptop()));
        assert_eq!(on("window", &screens), Some(desk()));
        assert_eq!(on("Built-in", &screens), Some(laptop()));
        assert_eq!(on("Projector", &screens), Some(desk()), "unplugged");
    }

    #[test]
    fn quick_ask_opens_on_the_screen_under_the_pointer() {
        let screens = || vec![laptop(), desk()];
        let under = |x: f64, y: f64| under(PhysicalPosition::new(x, y), 2.0, screens());
        assert_eq!(under(1600.0, 1000.0), Some(laptop()), "the right half of a Retina laptop");
        assert_eq!(under(3200.0, -100.0), Some(desk()));
        assert_eq!(under(-10.0, 0.0), None);
    }

    #[test]
    fn a_finished_download_knows_its_file_although_macos_does_not_say() {
        let downloads = Downloads::default();
        let (one, two): (Url, Url) = ("blob:http://127.0.0.1:1/a".parse().unwrap(), "http://127.0.0.1:1/b".parse().unwrap());
        for (url, file) in [(&one, "/Downloads/a.pdf"), (&two, "/Downloads/b.pdf")] {
            let started = DownloadEvent::Requested { url: url.clone(), destination: &mut file.into() };
            assert_eq!(downloads.follow(started), None);
        }
        let ended = |url: &Url, path: Option<&str>, success| {
            downloads.follow(DownloadEvent::Finished { url: url.clone(), path: path.map(PathBuf::from), success })
        };
        let told = |path: &str, done| Some(Signal::Downloaded { path: path.into(), done });
        assert_eq!(ended(&one, None, true), told("/Downloads/a.pdf", true));
        assert_eq!(ended(&two, Some("/elsewhere/b.pdf"), true), told("/elsewhere/b.pdf", true));
        assert_eq!(ended(&one, None, false), told("", false));
    }

    #[test]
    fn only_web_and_mail_addresses_leave_the_app() {
        for url in ["file:///etc/passwd", "javascript:alert(1)", "x-apple.systempreferences:", "ftp://example.com"] {
            assert!(open_outside(&Url::parse(url).unwrap()).is_err(), "{url}");
        }
    }
}
