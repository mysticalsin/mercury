//! Banners. The interface decides whether one may appear, including quiet hours, and this shows it.

use tauri::AppHandle;

use crate::shell::Signal;
use crate::tray::tell;

fn opened(app: &AppHandle, id: String) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || match crate::company::window_of(&id) {
        _ if id == crate::calls::NOTICE => crate::calls::chosen(&handle),
        Some(window) => crate::company::show(&handle, window),
        None => tell(&handle, Signal::Show { id }),
    });
}

#[cfg(not(target_os = "linux"))]
mod system {
    use tauri::AppHandle;

    pub fn install(app: &AppHandle) -> Result<(), String> {
        let app = app.clone();
        macos_bridge::on_notice(move |id| super::opened(&app, id)).map_err(|error| error.to_string())
    }

    pub fn show(id: &str, title: &str, body: &str) -> Result<(), String> {
        macos_bridge::notify(id, title, body).map_err(|error| error.to_string())
    }

    pub fn withdraw(id: &str) -> Result<(), String> {
        macos_bridge::withdraw(id).map_err(|error| error.to_string())
    }
}

#[cfg(target_os = "linux")]
mod system {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    use tauri::AppHandle;
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::Value;

    static DESKTOP: OnceLock<Proxy<'static>> = OnceLock::new();
    /// The desktop's numbers of the banners on screen, by our ids.
    static SHOWN: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());

    fn shown<T>(f: impl FnOnce(&mut Vec<(String, u32)>) -> T) -> T {
        f(&mut SHOWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    fn desktop() -> Result<&'static Proxy<'static>, String> {
        DESKTOP.get().ok_or_else(|| "This desktop shows no notifications.".into())
    }

    pub fn install(app: &AppHandle) -> Result<(), String> {
        let name = "org.freedesktop.Notifications";
        let connect = || Proxy::new(&Connection::session()?, name, "/org/freedesktop/Notifications", name);
        let proxy = connect().map_err(|error| error.to_string())?;
        let clicks = proxy.receive_signal("ActionInvoked").map_err(|error| error.to_string())?;
        let _ = DESKTOP.set(proxy);
        let app = app.clone();
        std::thread::spawn(move || {
            for click in clicks {
                let Ok((number, _)) = click.body().deserialize::<(u32, String)>() else { continue };
                let id = shown(|shown| shown.iter().find(|(_, n)| *n == number).map(|(id, _)| id.clone()));
                if let Some(id) = id {
                    super::opened(&app, id);
                }
            }
        });
        Ok(())
    }

    pub fn show(id: &str, title: &str, body: &str) -> Result<(), String> {
        let earlier = shown(|shown| shown.iter().find(|(known, _)| known == id).map_or(0, |(_, number)| *number));
        let (actions, hints) = (["default", "Open"], HashMap::<&str, Value>::from([("suppress-sound", true.into())]));
        let number: u32 = desktop()?
            .call("Notify", &("Mercury", earlier, "", title, body, actions.as_slice(), hints, -1i32))
            .map_err(|error| error.to_string())?;
        shown(|shown| {
            shown.retain(|(known, _)| known != id);
            shown.push((id.into(), number));
        });
        Ok(())
    }

    pub fn withdraw(id: &str) -> Result<(), String> {
        let found = shown(|shown| shown.iter().position(|(known, _)| known == id).map(|at| shown.remove(at)));
        let Some((_, number)) = found else { return Ok(()) };
        desktop()?.call("CloseNotification", &(number,)).map_err(|error| error.to_string())
    }
}

pub use system::{install, show, withdraw};
