//! The menu bar item, the app menu and quitting.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::image::Image;
use tauri::menu::{CheckMenuItem, CheckMenuItemBuilder, Menu, MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult};

use crate::recording::{self, Tape};
use crate::server::Running;
use crate::shell::{Desk, Item, MAIN, Signal, shell, signal};
use crate::{look, windows};

pub const TRAY: &str = "mercury";
/// Longer lists belong in the workspace.
const LISTED: usize = 6;

/// One line of the menu bar menu.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    Text(String),
    Action { id: String, title: String, keys: Option<&'static str> },
    Pause,
    Gap,
}

fn action(id: &str, title: &str, keys: Option<&'static str>) -> Line {
    Line::Action { id: id.into(), title: title.into(), keys }
}

fn status(desk: &Desk) -> String {
    let agents = |count| if count == 1 { "1 task".to_string() } else { format!("{count} tasks") };
    match (desk.waiting.len(), desk.working.len()) {
        (0, 0) => "Nothing is running".into(),
        (0, working) => format!("{} running", agents(working)),
        (waiting, 0) => format!("{} waiting for you", agents(waiting)),
        (waiting, working) => format!("{} running, {waiting} waiting for you", agents(working)),
    }
}

fn lines(desk: &Desk, tape: &Tape) -> Vec<Line> {
    let mut lines = vec![Line::Text(status(desk))];
    for (heading, items) in [("Needs you", &desk.waiting), ("Working", &desk.working)] {
        if items.is_empty() {
            continue;
        }
        lines.extend([Line::Gap, Line::Text(heading.into())]);
        lines.extend(items.iter().take(LISTED).map(|Item { id, title }| action(&format!("item:{id}"), title, None)));
        if items.len() > LISTED {
            lines.push(action("open", &format!("{} more", items.len() - LISTED), None));
        }
    }
    lines.extend([Line::Gap, action("open", "Open Mercury", None), action("ask", "Ask Mercury", None), action("capture", "Capture", None), action("talk", "Talk to Mercury", None), Line::Gap]);
    if tape.on {
        lines.push(Line::Text(if tape.paused { "Recording paused" } else { "Recording" }.into()));
        lines.extend(tape.notes.iter().map(|note| Line::Text(note.clone())));
        lines.push(action("record:stop", "Stop recording", None));
        let (id, title) = if tape.paused { ("record:resume", "Resume recording") } else { ("record:pause", "Pause recording") };
        lines.extend([action(id, title, None), Line::Gap]);
    } else if tape.available {
        lines.extend([action("record:toggle", "Record a meeting…", None), Line::Gap]);
    }
    lines.push(if desk.paused { action("pause:off", "Resume notifications", None) } else { Line::Pause });
    lines.push(action("settings", "Settings", Some("CmdOrCtrl+,")));
    lines.extend([Line::Gap, action("quit", "Quit Mercury", Some("CmdOrCtrl+Q"))]);
    lines
}

/// A menu shows `&` as an underline unless it is doubled.
fn plain(title: &str) -> String {
    let short: String = title.chars().take(60).collect();
    let more = if short.len() < title.len() { "…" } else { "" };
    format!("{}{more}", short.replace('&', "&&"))
}

/// Beside the icon: the running time of a recording, then how much waits.
/// What waits for the person, here and on the servers this Mac is connected to.
pub fn badge(app: &AppHandle, desk: &Desk) -> u32 {
    desk.badge.saturating_add(crate::company::waiting(app))
}

pub fn title(badge: u32, tape: &Tape) -> String {
    let badge = if badge == 0 { String::new() } else { badge.to_string() };
    let time = if tape.on { tape.time() } else { String::new() };
    [time, badge].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
}

fn menu(app: &AppHandle, desk: &Desk) -> tauri::Result<Menu<Wry>> {
    let mut menu = MenuBuilder::new(app);
    for line in lines(desk, &recording::tape(app)) {
        menu = match line {
            Line::Text(text) => menu.item(&MenuItemBuilder::new(plain(&text)).enabled(false).build(app)?),
            Line::Action { id, title, keys } => {
                let mut item = MenuItemBuilder::with_id(id, plain(&title));
                if let Some(keys) = keys {
                    item = item.accelerator(keys);
                }
                menu.item(&item.build(app)?)
            }
            Line::Pause => menu.item(
                &SubmenuBuilder::new(app, "Pause notifications")
                    .text("pause:hour", "For an hour")
                    .text("pause:tomorrow", "Until tomorrow, 9 AM")
                    .text("pause:always", "Until I turn them back on")
                    .build()?,
            ),
            Line::Gap => menu.separator(),
        };
    }
    menu.build()
}

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    TrayIconBuilder::with_id(TRAY)
        .icon_templated(Image::from_bytes(include_bytes!("../icons/menubar.png"))?)
        .tooltip("Mercury")
        .menu(&menu(app, &Desk::default())?)
        .build(app)?;
    if cfg!(target_os = "macos") {
        app.set_menu(app_menu(app)?)?;
    }
    app.on_menu_event(|app, event| chosen(app, event.id().as_ref()));
    Ok(())
}

/// The tick beside View, Show Notch.
struct NotchItem(CheckMenuItem<Wry>);

pub fn update(app: &AppHandle, desk: &Desk) -> tauri::Result<()> {
    look::icons(app, &desk.icon)?;
    if let Some(item) = app.try_state::<NotchItem>() {
        item.0.set_checked(desk.notch_shown)?;
    }
    let badge = badge(app, desk);
    if let Some(tray) = app.tray_by_id(TRAY) {
        tray.set_menu(Some(menu(app, desk)?))?;
        tray.set_title(Some(title(badge, &recording::tape(app))))?;
    }
    if let Some(main) = app.get_webview_window(MAIN).filter(|_| cfg!(target_os = "macos")) {
        main.set_badge_count((badge > 0).then_some(i64::from(badge)))?;
    }
    Ok(())
}

/// The menus every Mac app has. Copy, paste and undo work in the interface only because Edit is there.
fn app_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let item = |id: &str, title: &str, keys: &str| MenuItemBuilder::with_id(id, title).accelerator(keys).build(app);
    let mercury = SubmenuBuilder::new(app, "Mercury")
        .item(&PredefinedMenuItem::about(app, Some("About Mercury"), None)?)
        .separator()
        .item(&item("settings", "Settings…", "CmdOrCtrl+,")?)
        .item(&MenuItemBuilder::with_id("talk", "Talk to Mercury").build(app)?)
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .item(&item("quit", "Quit Mercury", "CmdOrCtrl+Q")?)
        .build()?;
    let edit =
        SubmenuBuilder::new(app, "Edit").undo().redo().separator().cut().copy().paste().select_all().build()?;
    let notch = CheckMenuItemBuilder::with_id("notch:show", "Show Notch").build(app)?;
    let view = SubmenuBuilder::new(app, "View")
        .item(&notch)
        .item(&MenuItemBuilder::with_id("notch:list", "Open Notch List").build(app)?)
        .build()?;
    app.manage(NotchItem(notch));
    let version = format!("Version {}", app.package_info().version);
    let help = SubmenuBuilder::new(app, "Help")
        .text("help:new", "What’s New")
        .text("help:guide", "Using Mercury")
        .separator()
        .item(&MenuItemBuilder::new(version).enabled(false).build(app)?)
        .build()?;
    let window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .fullscreen()
        .close_window()
        .separator()
        .item(&item("open", "Mercury", "CmdOrCtrl+0")?)
        .build()?;
    MenuBuilder::new(app).items(&[&mercury, &edit, &view, &window, &help]).build()
}

fn chosen(app: &AppHandle, id: &str) {
    match id.split_once(':').unwrap_or((id, "")) {
        ("open", _) => windows::show_main(app),
        ("ask", _) => crate::report("quick ask", windows::toggle_ask(app, false)),
        ("capture", _) => crate::report("capture", windows::capture(app, String::new())),
        // Forward, so that a refusal or a permission question is seen.
        ("talk", _) => tell(app, Signal::Talk),
        ("record", what) => recording::act(app, what),
        ("settings", _) => tell(app, Signal::Go { route: "settings".into() }),
        ("item", id) => tell(app, Signal::Show { id: id.into() }),
        ("pause", until) => {
            let until = ["hour", "tomorrow", "always", "off"].into_iter().find(|known| *known == until);
            if let Some(until) = until {
                signal(app, MAIN, Signal::Pause { until });
            }
        }
        ("quit", _) => quit(app),
        ("help", page) => {
            tell(app, Signal::Help { page: if page == "new" { "new" } else { "guide" } });
        }
        ("notch", "show") => {
            let on = !shell(app).desk().notch_shown;
            signal(app, MAIN, Signal::Notch { on });
        }
        ("notch", _) => {
            let (shown, floating) = {
                let shell = shell(app);
                let desk = shell.desk();
                (desk.notch_shown, desk.notch)
            };
            match (shown, floating) {
                (false, _) => tell(app, Signal::Go { route: "settings/notch".into() }),
                (true, false) => tell(app, Signal::Toggle),
                (true, true) => crate::report("notch", windows::toggle_notch(app)),
            }
        }
        _ => {}
    }
}

/// Brings the workspace forward with something to show.
pub fn tell(app: &AppHandle, message: Signal) {
    windows::show_main(app);
    signal(app, MAIN, message);
}

const RECORDING: &str = "A meeting is being recorded. If Mercury quits now, the recording stops. \
    What was recorded becomes a note the next time Mercury starts.";

fn warning(desk: &Desk, recording: bool) -> Option<String> {
    if recording {
        return Some(RECORDING.into());
    }
    let names: Vec<_> = desk.working.iter().take(3).map(|item| item.title.as_str()).collect();
    let more = desk.working.len() - names.len();
    (desk.ask_before_quitting && !names.is_empty()).then(|| {
        let more = if more == 0 { String::new() } else { format!("\nand {more} more") };
        format!("This work stops when Mercury quits:\n\n{}{more}", names.join("\n"))
    })
}

/// Quits, after a question while a meeting is recorded or agents work.
pub fn quit(app: &AppHandle) {
    if may_quit(app) {
        app.exit(0);
    }
}

/// `false` while the question is on screen. The answer then quits by itself.
pub fn may_quit(app: &AppHandle) -> bool {
    static ASKING: AtomicBool = AtomicBool::new(false);
    let recording = app.try_state::<Running>().is_some_and(|server| server.recording());
    let warning = warning(&shell(app).desk(), recording);
    let Some(warning) = warning else { return true };
    if !ASKING.swap(true, Ordering::SeqCst) {
        let handle = app.clone();
        app.dialog()
            .message(warning)
            .title("Quit Mercury?")
            .kind(MessageDialogKind::Warning)
            // No "do not ask again" for a recording.
            .buttons(if recording {
                MessageDialogButtons::OkCancelCustom("Quit".into(), "Cancel".into())
            } else {
                MessageDialogButtons::YesNoCancelCustom("Quit".into(), NEVER_ASK.into(), "Cancel".into())
            })
            .show_with_result(move |pressed| {
                ASKING.store(false, Ordering::SeqCst);
                match pressed {
                    MessageDialogResult::Yes => handle.exit(0),
                    MessageDialogResult::Custom(label) if label == "Quit" => handle.exit(0),
                    // The setting lives in the interface, which turns it off and then quits.
                    MessageDialogResult::No => signal(&handle, MAIN, Signal::StopAsking),
                    MessageDialogResult::Custom(label) if label == NEVER_ASK => signal(&handle, MAIN, Signal::StopAsking),
                    _ => {}
                }
            });
    }
    false
}

const NEVER_ASK: &str = "Quit and do not ask again";

#[cfg(test)]
mod tests {
    use super::*;

    fn items(prefix: &str, count: usize) -> Vec<Item> {
        (1..=count).map(|n| Item { id: format!("{prefix}{n}"), title: format!("{prefix} {n}") }).collect()
    }

    fn actions(desk: &Desk) -> Vec<String> {
        lines(desk, &Tape::default())
            .into_iter()
            .filter_map(|line| if let Line::Action { id, .. } = line { Some(id) } else { None })
            .collect()
    }

    #[test]
    fn the_first_line_says_what_is_going_on() {
        let desk = |waiting, working| Desk {
            waiting: items("w", waiting),
            working: items("r", working),
            ..Desk::default()
        };
        assert_eq!(status(&desk(0, 0)), "Nothing is running");
        assert_eq!(status(&desk(0, 1)), "1 task running");
        assert_eq!(status(&desk(2, 0)), "2 tasks waiting for you");
        assert_eq!(status(&desk(1, 3)), "3 tasks running, 1 waiting for you");
    }

    #[test]
    fn work_is_listed_and_long_lists_are_cut() {
        let desk = Desk { waiting: items("w", 1), working: items("r", 8), ..Desk::default() };
        assert_eq!(
            actions(&desk),
            ["item:w1", "item:r1", "item:r2", "item:r3", "item:r4", "item:r5", "item:r6", "open", "open", "ask", "capture", "talk", "settings", "quit"]
        );
        assert!(lines(&desk, &Tape::default()).contains(&Line::Pause));
        let paused = Desk { paused: true, ..desk };
        assert!(!lines(&paused, &Tape::default()).contains(&Line::Pause));
        assert!(actions(&paused).contains(&"pause:off".into()));
    }

    #[test]
    fn recording_is_one_press_away_and_shows_its_time() {
        let desk = Desk { badge: 2, ..Desk::default() };
        let records = |tape: &Tape| -> Vec<String> {
            let ids = lines(&desk, tape).into_iter().filter_map(|l| if let Line::Action { id, .. } = l { Some(id) } else { None });
            ids.filter(|id| id.starts_with("record:")).collect()
        };
        assert!(records(&Tape::default()).is_empty());
        let idle = Tape { available: true, ..Tape::default() };
        assert_eq!(records(&idle), ["record:toggle"]);
        assert_eq!(title(desk.badge, &idle), "2");
        let on = Tape { on: true, seconds: 65, notes: vec!["Only your microphone is being recorded".into()], ..idle };
        assert_eq!(records(&on), ["record:stop", "record:pause"]);
        assert!(lines(&desk, &on).contains(&Line::Text("Only your microphone is being recorded".into())));
        assert_eq!(title(desk.badge, &on), "01:05 · 2");
        assert_eq!(records(&Tape { paused: true, ..on }), ["record:stop", "record:resume"]);
    }

    #[test]
    fn titles_from_agents_stay_one_plain_line() {
        assert_eq!(plain("Sales & Ops"), "Sales && Ops");
        assert_eq!(plain(&"é".repeat(80)).chars().count(), 61);
    }

    #[test]
    fn quitting_asks_only_while_agents_work() {
        let mut desk = Desk::default();
        assert_eq!(warning(&desk, false), None);
        desk.waiting = items("w", 2);
        assert_eq!(warning(&desk, false), None);
        desk.working = items("r", 5);
        assert_eq!(warning(&desk, false).unwrap(), "This work stops when Mercury quits:\n\nr 1\nr 2\nr 3\nand 2 more");
        desk.ask_before_quitting = false;
        assert_eq!(warning(&desk, false), None);
        // A recording is asked about even so, and with nothing else going on.
        assert!(warning(&desk, true).unwrap().contains("being recorded"));
        assert!(warning(&Desk::default(), true).is_some());
    }
}
