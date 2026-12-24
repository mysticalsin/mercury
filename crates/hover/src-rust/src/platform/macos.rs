use super::*;
use crate::guard::{incognito_shield_enabled, private_frame, private_window};
use anyhow::{bail, Context};
use serde::de::DeserializeOwned;
use std::{
    ffi::{c_char, CStr, CString},
    sync::{Condvar, LazyLock, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

extern "C" {
    fn rd_release_capture();
fn rd_pressable(pid: i32, x: f64, y: f64, w: f64, h: f64) -> bool;
fn rd_press(pid: i32, x: f64, y: f64, w: f64, h: f64) -> bool;
fn rd_choose(pid: i32, x: f64, y: f64, w: f64, h: f64, option: *const c_char) -> bool;
fn rd_menu(pid: i32, path: *const c_char) -> bool;
fn rd_point(x: f64, y: f64, caption: *const c_char);
fn rd_unpoint();
fn rd_pointer(x: *mut f64, y: *mut f64) -> bool;
    fn rd_launch_info(expected_browser: u32) -> *mut c_char;
    fn rd_browser_page(read_links: bool, display: u32) -> *mut c_char;
    fn rd_chrome_close_target(
        pid: i32,
        wid: u32,
        name: *const c_char,
        button: *mut *mut std::ffi::c_void,
    ) -> *mut c_char;
    fn rd_finish_chrome_close(button: *mut std::ffi::c_void, pid: i32, press: bool) -> bool;
    fn rd_browser_tab_strip(pid: i32, wid: u32) -> *mut c_char;
    fn rd_restore_browser_source(pid: i32, wid: u32, document: *const c_char) -> bool;
    fn rd_open_browser_tab(pid: i32, wid: u32, url: *const c_char) -> bool;
    fn rd_select_browser_tab_for_close(pid: i32, wid: u32, tab: u64) -> bool;
    fn rd_verify_selected_browser_tab(pid: i32, wid: u32, tab: u64) -> bool;
    fn rd_top() -> *mut c_char;
    fn rd_top_on(display: u32) -> *mut c_char;
    fn rd_displays(list_windows: bool) -> *mut c_char;
    fn rd_place_launch(pid: i32, wid: u32, display: u32, document: *const c_char) -> bool;
    fn rd_browser_executable(bundle: *const c_char) -> *mut c_char;
    fn rd_region() -> *mut c_char;
    fn rd_free(ptr: *mut c_char);
    fn rd_permissions() -> i32;
    fn rd_drive_ready() -> bool;
    fn rd_listening() -> bool;
    fn rd_unlisten();
    fn rd_app_loop() -> bool;
    fn rd_restore_accessibility();
    fn rd_app_identity(pid: i32) -> *mut std::ffi::c_char;
    fn rd_focused(pid: i32) -> *mut std::ffi::c_char;
    fn rd_clipboard() -> *mut std::ffi::c_char;
    #[cfg(test)]
    fn rd_label_is_private(text: *const std::ffi::c_char) -> bool;
    #[cfg(test)]
    fn rd_bundle_is_browser(bundle: *const std::ffi::c_char) -> bool;
    #[cfg(test)]
    fn rd_value_failed(error: i32) -> bool;
    #[cfg(test)]
    fn rd_focus_line(role: *const c_char, label: *const c_char) -> *mut c_char;
    #[cfg(test)]
    fn rd_clipboard_of(text: *const c_char, kind: *const c_char) -> *mut c_char;
    #[cfg(test)]
    fn rd_whole(value: *const c_char) -> *mut c_char;
    #[cfg(test)]
    fn rd_type_carries_more(kind: *const std::ffi::c_char) -> bool;
    fn rd_request(kind: i32);
    fn rd_listen(handler: extern "C" fn(bool));
    fn rd_focus(pid: i32, wid: u32) -> bool;
    fn rd_grok_prompt(pid: i32, chars: *const u16, count: i32, insert: bool) -> i32;
    fn rd_text_focus(pid: i32, x: f64, y: f64) -> bool;
    fn rd_hit(pid: i32, wid: u32, x: f64, y: f64) -> i32;
    fn rd_post_info(pid: i32) -> *mut c_char;
    fn rd_window_private(pid: i32, x: f64, y: f64, w: f64, h: f64) -> bool;
    fn rd_ax(pid: i32, x: f64, y: f64, w: f64, h: f64, expected: *const c_char) -> *mut c_char;
    fn rd_capture(
        wid: u32,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        ocr: bool,
        need_jpeg: bool,
    ) -> *mut c_char;
    fn rd_mouse(kind: i32, x: f64, y: f64, count: i32) -> bool;
    fn rd_key(code: i32, command: bool, value: *const u16, length: i32) -> bool;
    fn rd_open_url(url: *const c_char, app: *const c_char, background: bool) -> bool;
    fn rd_open_app(app: *const c_char) -> bool;
    fn rd_app_id(app: *const c_char) -> *mut c_char;
    fn rd_hide_app(app: *const c_char) -> bool;
    fn rd_set_volume(mode: i32, value: i32) -> i32;
    fn rd_window_action(pid: i32, wid: u32, action: i32, target_display: u32) -> bool;
}
fn decode<T: DeserializeOwned>(raw: *mut c_char) -> Option<T> {
    if raw.is_null() {
        return None;
    }
    unsafe {
        let result = serde_json::from_slice(CStr::from_ptr(raw).to_bytes()).ok();
        rd_free(raw);
        result
    }
}
static MONITOR: OnceLock<Arc<Interlock>> = OnceLock::new();
static LISTENER_STATE: LazyLock<(Mutex<bool>, Condvar)> =
    LazyLock::new(|| (Mutex::new(false), Condvar::new()));
static PERMS_CACHE: Mutex<Option<(Instant, Permissions)>> = Mutex::new(None);
static SCAN: Mutex<()> = Mutex::new(());
static CACHED_REGION: LazyLock<String> = LazyLock::new(|| {
    let [code] = decode::<[String; 1]>(unsafe { rd_region() }).unwrap_or_default();
    code
});
fn invalidate_perms_cache() {
    if let Ok(mut g) = PERMS_CACHE.lock() {
        *g = None;
    }
}
extern "C" fn physical(escape: bool) {
    if let Some(lock) = MONITOR.get() {
        lock.event(escape)
    }
}
#[derive(serde::Deserialize, Default)]
struct Tree {
    #[serde(default)]
    bounds: Rect,
    title: String,
    document: Option<Rect>,
    #[serde(default)]
    x_page: XPage,
    values: Vec<String>,
    #[serde(default)]
    whole: String,
    targets: Vec<Target>,
    spans: Vec<Span>,
    secure: bool,
    changed: bool,
    partial: bool,
}
#[derive(serde::Deserialize)]
struct Pixels {
    jpeg: String,
    #[serde(default)]
    digest: String,
    words: Vec<Target>,
}
fn capture(win: &WindowInfo, ocr: bool, need_jpeg: bool) -> Result<(Pixels, f64)> {
    let b = win.bounds;
    let now = Instant::now();
    let data = decode(unsafe { rd_capture(win.id as u32, b.x, b.y, b.w, b.h, ocr, need_jpeg) })
        .context("Screen capture unavailable. Check Screen Recording permission.")?;
    Ok((data, elapsed(now)))
}
fn tree(win: &WindowInfo) -> (Tree, f64) {
    let b = win.bounds;
    let now = Instant::now();
    let result = scanned(decode(unsafe { rd_ax(win.pid as i32, b.x, b.y, b.w, b.h, std::ptr::null()) }));
    (result, elapsed(now))
}
fn scanned(read: Option<Tree>) -> Tree {
    read.unwrap_or_else(|| Tree { partial: true, ..Tree::default() })
}
/// Sends text in small batches, asking before every one that the same field still has the
/// keyboard, so that a window which steals focus receives at most nothing.
fn type_batches(
    text: &str,
    ready: impl Fn() -> Result<()>,
    mut send: impl FnMut(&[u16]) -> Result<()>,
) -> Result<()> {
    let mut batch = Vec::with_capacity(16);
    for ch in text.chars() {
        if batch.len() + ch.len_utf16() > 16 {
            ready()?;
            send(&batch)?;
            batch.clear();
        }
        batch.extend_from_slice(ch.encode_utf16(&mut [0; 2]));
    }
    if !batch.is_empty() {
        ready()?;
        send(&batch)?;
    }
    Ok(())
}
/// Holds the button from one point to another. `mouse` takes 0 to press, 2 to move and 1 to
/// release, and refuses to press or move once the run is stopped. A run stopped on the way lets go
/// where it began, so that nothing is dropped anywhere else.
fn drag(
    from: (f64, f64),
    to: (f64, f64),
    mut mouse: impl FnMut(i32, f64, f64) -> Result<()>,
) -> Result<()> {
    mouse(0, from.0, from.1)?;
    let steps = (((to.0 - from.0).hypot(to.1 - from.1)).round() as usize / 80).clamp(5, 10);
    let arrived = (1..=steps).all(|i| {
        let f = i as f64 / steps as f64;
        let moved = mouse(2, from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f).is_ok();
        thread::sleep(Duration::from_millis(4));
        moved
    });
    // Asked once more: a stop can land after the last step.
    let end = if arrived && mouse(2, to.0, to.1).is_ok() { to } else { from };
    mouse(1, end.0, end.1)
}
pub(crate) fn region() -> String {
    CACHED_REGION.clone()
}
fn top() -> Result<WindowInfo> {
    decode(unsafe { rd_top() }).context("Focus a desktop window first")
}
fn check_hit(win: &WindowInfo, x: f64, y: f64) -> Result<()> {
    match unsafe { rd_hit(win.pid as i32, win.id as u32, x, y) } {
        0 => Ok(()),
        1 => bail!("Input monitor unavailable"),
        2 => bail!("Another app took focus"),
        3 => bail!("Move the floating controls away from the target"),
        4 => bail!("Another window of this app is in front"),
        5 => bail!("A different app is covering this control"),
        7 => {
            bail!("Couldn’t verify that the target window would receive input. No input sent.")
        }
        _ => bail!("No visible window at the target"),
    }
}

#[derive(Default)]
pub struct Native;
impl Native {
    fn browser_destination(
        &self,
        expected: &BrowserPage,
        pin_document: bool,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<BrowserPage> {
        let page = self.browser_page(false)?;
        if let Some(page) = page.filter(|page| {
            expected.same_window(page) && (!pin_document || expected.document == page.document)
        }) {
            return Ok(page);
        }
        if pin_document {
            let source = CString::new(expected.document.as_str())?;
            ensure!(
                lock.live(ticket),
                "Stopped before restoring the source browser window"
            );
            if unsafe {
                rd_restore_browser_source(
                    expected.window.pid as i32,
                    expected.window.id as u32,
                    source.as_ptr(),
                )
            } {
                if let Some(page) = self
                    .browser_page(false)?
                    .filter(|page| expected.same_window(page) && expected.document == page.document)
                {
                    return Ok(page);
                }
            }
        }
        bail!("The original browser window or selected page changed")
    }

    fn read_window(&self, pixels: bool, display: Option<u32>) -> Result<Frame> {
        let _guard = SCAN.lock().unwrap();
        self.scan_window(pixels, display, None, None)
    }

    fn scan_window(
        &self,
        pixels: bool,
        display: Option<u32>,
        retry: Option<&WindowInfo>,
        // The only window that may be read, by id and process.
        pin: Option<(u64, u32)>,
    ) -> Result<Frame> {
        let perms = self.permissions();
        ensure!(
            perms.accessibility || perms.capture,
            "Allow Accessibility for Hover to read controls. You can still open apps and search the web."
        );
        let selected = || match display {
            Some(id) => {
                decode(unsafe { rd_top_on(id) }).context("No visible app window on that display")
            }
            None => top(),
        };
        let win = selected()?;
        // Before anything in the window is read, flagged or captured.
        ensure!(
            pin.is_none_or(|pin| pin == (win.id, win.pid)),
            "Another window took the front. Nothing was done."
        );
        ensure!(
            retry.is_none_or(|expected| *expected == win),
            "Front window changed during capture"
        );
        if private_window(&win)
            || (incognito_shield_enabled()
                && crate::navigation::is_browser(&win.app)
                && unsafe {
                    rd_window_private(
                        win.pid as i32,
                        win.bounds.x,
                        win.bounds.y,
                        win.bounds.w,
                        win.bounds.h,
                    )
                })
        {
            self.release_capture();
            bail!("Incognito or private window excluded");
        }
        let mut frame = Frame {
            source: "Accessibility".into(),
            window: win.clone(),
            ..Default::default()
        };
        let ((ax, ax_ms), capture_result) = thread::scope(|scope| {
            let task = pixels.then(|| scope.spawn(|| capture(&win, false, true)));
            (tree(&win), task.and_then(|h| h.join().ok()))
        });
        if frame.window.title.is_empty() && !ax.title.is_empty() {
            frame.window.title.clone_from(&ax.title);
            ensure!(
                !private_window(&frame.window),
                "Incognito or private window excluded"
            );
        }
        frame.clocks.ax_scan = ax_ms;
        if let Some(Ok((image, ms))) = capture_result {
            frame.clocks.capture = ms;
            frame.jpeg = image.jpeg;
        }
        if ax.secure {
            self.release_capture();
            frame.jpeg.clear();
            frame.restricted = true;
        }
        frame.document = ax.document;
        frame.x_page = ax.x_page;
        frame.targets = ax.targets;
        frame.spans = ax.spans;
        frame.field_values = ax.values;
        frame.whole_digest = ax.whole;
        if private_frame(&frame) {
            self.release_capture();
            bail!("Incognito or private window excluded");
        }
        let mut incomplete = ax.partial || ax.changed;
        // A destroyed child may leave a transient empty layout. Allow one
        // short local re-read before OCR. Never replace a sensitive, truncated
        // or injected observation, or pair new controls with old pixels.
        if ax.changed
            && !ax.partial
            && !pixels
            && !frame.restricted
            && frame.field_values.is_empty()
            && crate::guard::injection_region(&frame).is_none()
            && ax_ms < 32.
        {
            thread::sleep(Duration::from_millis(5));
            let current = selected()?;
            if retry.is_none() && title_change_only(&win, &current) {
                self.release_capture();
                return self.scan_window(pixels, display, Some(&current), pin);
            }
            ensure!(current == win, "Front window changed during capture");
            let (retry, ms) = tree(&win);
            frame.clocks.ax_scan += ms;
            if retry.secure {
                self.release_capture();
                frame.restricted = true;
            }
            if retry.secure
                || !retry.spans.is_empty()
                || !retry.targets.is_empty()
                || !retry.values.is_empty()
            {
                frame.document = retry.document;
                frame.x_page = retry.x_page;
                frame.targets = retry.targets;
                frame.spans = retry.spans;
                frame.field_values = retry.values;
                frame.whole_digest = retry.whole;
                incomplete = retry.partial || retry.changed;
            }
        }
        if incomplete {
            frame.source.push_str(" (partial)");
        }
        if !frame.restricted && needs_ocr(&frame) && (pixels || frame.x_page.text.is_empty()) {
            match capture(&win, true, pixels) {
                Ok((pic, ms)) => {
                    frame.clocks.capture += ms;
                    if !pic.digest.is_empty() {
                        frame.observe_visual_digest(pic.digest);
                    } else {
                        frame.observe_visual(&pic.jpeg);
                    }
                    if pixels {
                        frame.jpeg = pic.jpeg;
                    }
                    for word in pic.words {
                        add_word(&mut frame, word)
                    }
                    frame.source.push_str(" + Vision");
                }
                Err(e) if frame.targets.is_empty() => return Err(e),
                Err(_) => frame.source.push_str(" (OCR unavailable)"),
            }
        }
        grid(&mut frame);
        annotate(&mut frame);
        frame.index()?;
        let end = selected()?;
        if end != win
            && retry.is_none()
            && title_change_only(&win, &end)
            && !frame.restricted
            && !frame.source.contains("(partial)")
            && !private_frame(&frame)
            && crate::guard::injection_region(&frame).is_none()
        {
            // Discard the entire scan. Never combine pixels or controls from two reads.
            self.release_capture();
            return self.scan_window(pixels, display, Some(&end), pin);
        }
        ensure!(end == win, "Front window changed during capture");
        Ok(frame)
    }
}
fn title_change_only(before: &WindowInfo, after: &WindowInfo) -> bool {
    before.id != 0
        && before.pid != 0
        && same_window(before, after)
        && before.app == after.app
        && before.bounds == after.bounds
        && before.title != after.title
}

#[test]
fn rescan_only_after_title_change_in_the_same_window() {
    let before = WindowInfo {
        id: 3,
        pid: 1,
        app: "Browser".into(),
        title: "Loading".into(),
        ..Default::default()
    };
    let mut end = before.clone();
    end.title = "Ready".into();
    assert!(title_change_only(&before, &end));
    assert!(!title_change_only(
        &before,
        &WindowInfo {
            id: 4,
            ..end.clone()
        }
    ));
    assert!(!title_change_only(
        &before,
        &WindowInfo {
            pid: 2,
            ..end.clone()
        }
    ));
    end.bounds.x += 1.;
    assert!(!title_change_only(&before, &end));
}

impl DesktopDriver for Native {
    fn release_capture(&self) {
        unsafe { rd_release_capture() }
    }
    fn drive_ready(&self) -> bool {
        if unsafe { rd_drive_ready() } {
            return true;
        }
        // A command can arrive just after a grant or wake, before the next
        // settings refresh. Reattach without opening a permission dialog.
        if !unsafe { rd_listening() } && self.permissions().accessibility {
            if let Some(lock) = MONITOR.get() {
                let _ = self.monitor(lock.clone());
            }
        }
        unsafe { rd_drive_ready() }
    }
    fn permissions(&self) -> Permissions {
        if let Ok(cache) = PERMS_CACHE.lock() {
            if let Some((at, perms)) = *cache {
                if at.elapsed() < Duration::from_millis(350) {
                    return perms;
                }
            }
        }
        let p = unsafe { rd_permissions() };
        let perms = Permissions {
            capture: p & 1 != 0,
            accessibility: p & 2 != 0,
            monitor: p & 4 != 0,
            microphone: p & 8 != 0,
            monitor_allowed: p & 16 != 0,
        };
        if let Ok(mut cache) = PERMS_CACHE.lock() {
            *cache = Some((Instant::now(), perms));
        }
        perms
    }
    fn permissions_page(&self, kind: &str) -> Result<()> {
        invalidate_perms_cache();
        let (id, section) = match kind {
            "capture" => (1, "ScreenCapture"),
            "accessibility" => (2, "Accessibility"),
            "monitor" => (3, "ListenEvent"),
            "microphone" => (4, "Microphone"),
            _ => bail!("Unknown permission"),
        };
        unsafe { rd_request(id) };
        let url =
            format!("x-apple.systempreferences:com.apple.preference.security?Privacy_{section}");
        if let Ok(c_url) = CString::new(url.as_str()) {
            if unsafe { rd_open_url(c_url.as_ptr(), std::ptr::null(), false) } {
                return Ok(());
            }
        }
        if let Ok(mut child) = std::process::Command::new("/usr/bin/open").arg(url).spawn() {
            thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Ok(())
    }
    fn unmonitor(&self) {
        let (mu, cv) = &*LISTENER_STATE;
        let active = mu.lock().unwrap();
        unsafe { rd_unlisten() };
        let _ = cv.wait_timeout_while(active, Duration::from_secs(2), |active| *active);
        invalidate_perms_cache();
    }
    fn restore_apps(&self) {
        unsafe { rd_restore_accessibility() }
    }
    fn front_app(&self) -> Result<AppIdentity> {
        decode(unsafe { rd_app_identity(0) }).context("No app is in front")
    }
    fn identity(&self, pid: u32) -> Result<AppIdentity> {
        ensure!(pid != 0, "No such app");
        decode(unsafe { rd_app_identity(pid as i32) }).context("That app is gone")
    }
    fn focused_control(&self, pid: u32) -> Result<String> {
        let [focused] = decode::<[String; 1]>(unsafe { rd_focused(pid as i32) }).unwrap_or_default();
        Ok(focused)
    }
    fn clipboard(&self) -> Result<Clipboard> {
        decode(unsafe { rd_clipboard() }).context("The clipboard could not be read")
    }
    fn has_app_loop(&self) -> bool {
        unsafe { rd_app_loop() }
    }
    fn monitor(&self, lock: Arc<Interlock>) -> Result<()> {
        let existing = MONITOR.get_or_init(|| lock.clone());
        ensure!(Arc::ptr_eq(&lock, existing), "Monitor already attached");
        if unsafe { rd_listening() } {
            return Ok(());
        }
        invalidate_perms_cache();
        let access = self.permissions();
        ensure!(
            access.accessibility || access.monitor_allowed,
            "{}",
            access.control_issue()
        );
        let (mu, cv) = &*LISTENER_STATE;
        {
            let mut active = mu.lock().unwrap();
            // If a dying listener thread is exiting after wake/sleep, wait briefly
            // so we actually spawn a replacement instead of bailing silently.
            let deadline = Instant::now() + Duration::from_millis(200);
            while *active && !unsafe { rd_listening() } {
                let rem = deadline.saturating_duration_since(Instant::now());
                if rem.is_zero() {
                    break;
                }
                let (g, _) = cv.wait_timeout(active, rem).unwrap();
                active = g;
            }
            if unsafe { rd_listening() } {
                invalidate_perms_cache();
                return Ok(());
            }
            if !*active {
                *active = true;
                let spawned = thread::Builder::new()
                    .name("physical-input".into())
                    .spawn(|| {
                        unsafe { rd_listen(physical) };
                        let (mu, cv) = &*LISTENER_STATE;
                        *mu.lock().unwrap() = false;
                        invalidate_perms_cache();
                        cv.notify_all();
                    });
                if let Err(err) = spawned {
                    *active = false;
                    cv.notify_all();
                    return Err(err.into());
                }
            }
        }
        let deadline = Instant::now() + Duration::from_millis(400);
        loop {
            if unsafe { rd_listening() } {
                invalidate_perms_cache();
                return Ok(());
            }
            let active = mu.lock().unwrap();
            if !*active {
                break;
            }
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                break;
            }
            let _ = cv.wait_timeout(active, rem.min(Duration::from_millis(10)));
        }
        invalidate_perms_cache();
        bail!("{}", self.permissions().control_issue())
    }
    fn observe(&self, pixels: bool) -> Result<Frame> {
        self.read_window(pixels, None)
    }
    fn top_window(&self) -> Result<WindowInfo> {
        top()
    }
    fn observe_window(&self, window: &WindowInfo, pixels: bool) -> Result<Frame> {
        let _guard = SCAN.lock().unwrap();
        self.scan_window(pixels, None, None, Some((window.id, window.pid)))
    }
    fn observe_display(&self, display: u32, pixels: bool) -> Result<Frame> {
        self.read_window(pixels, Some(display))
    }
    fn displays(&self, list_windows: bool) -> Result<Vec<Display>> {
        decode(unsafe { rd_displays(list_windows) }).context("Could not read the display layout")
    }
    fn place_launch(&self, display: u32, info: &LaunchInfo) -> Result<()> {
        let document = std::ffi::CString::new(info.document.as_str())?;
        ensure!(
            unsafe { rd_place_launch(info.pid as i32, info.window, display, document.as_ptr()) },
            "Could not verify the opened window on the requested display"
        );
        Ok(())
    }
    fn open_url_window(&self, url: &str, browser: &str) -> Result<()> {
        let parsed = reqwest::Url::parse(url).context("Invalid URL")?;
        ensure!(
            matches!(parsed.scheme(), "http" | "https")
                && !url.starts_with('-')
                && !url.chars().any(|c| c.is_control() || c.is_whitespace()),
            "Use an http or https URL"
        );
        let bundle = match browser {
            "Google Chrome" => c"com.google.Chrome",
            "Microsoft Edge" => c"com.microsoft.edgemac",
            "Brave Browser" => c"com.brave.Browser",
            _ => bail!(
                "Choose Chrome, Edge, or Brave to open a page in a separate window on a display"
            ),
        };
        let [executable] = decode::<[String; 1]>(unsafe { rd_browser_executable(bundle.as_ptr()) })
            .with_context(|| format!("{browser} is not installed"))?;
        // The browser forwards the new-window request to its existing instance.
        // Pass the URL as a separate argument after "--" and leave the profile alone.
        thread::spawn({
            let url = url.to_string();
            let mut child = std::process::Command::new(executable)
                .args(["--new-window", "--", &url])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .with_context(|| format!("Could not open {browser}"))?;
            move || {
                let _ = child.wait();
            }
        });
        Ok(())
    }
    fn focus(&self, win: &WindowInfo) -> Result<()> {
        ensure!(
            unsafe { rd_focus(win.pid as i32, win.id as u32) },
            "Focus changed, run the step again"
        );
        Ok(())
    }
    fn open_url(&self, url: &str) -> Result<()> {
        let parsed = reqwest::Url::parse(url).context("Invalid URL")?;
        ensure!(
            matches!(parsed.scheme(), "http" | "https")
                && !url.starts_with('-')
                && !url.chars().any(|c| c.is_control() || c.is_whitespace()),
            "Use an http or https URL"
        );
        if let Ok(c_url) = CString::new(url) {
            if unsafe { rd_open_url(c_url.as_ptr(), std::ptr::null(), false) } {
                return Ok(());
            }
        }
        let status = std::process::Command::new("/usr/bin/open")
            .args(["--", url])
            .status()
            .context("Could not open URL")?;
        ensure!(status.success(), "Could not open URL");
        Ok(())
    }
    fn open_url_in(&self, url: &str, browser: Option<&str>) -> Result<()> {
        let parsed = reqwest::Url::parse(url).context("Invalid URL")?;
        ensure!(
            matches!(parsed.scheme(), "http" | "https")
                && !url.starts_with('-')
                && !url.chars().any(|c| c.is_control() || c.is_whitespace()),
            "Use an http or https URL"
        );
        let Some(browser) = browser else {
            return self.open_url(url);
        };
        if let (Ok(c_url), Ok(c_app)) = (CString::new(url), CString::new(browser)) {
            if unsafe { rd_open_url(c_url.as_ptr(), c_app.as_ptr(), false) } {
                return Ok(());
            }
        }
        let status = std::process::Command::new("/usr/bin/open")
            .args(["-a", browser, "--", url])
            .status()
            .with_context(|| format!("Could not start {browser}"))?;
        ensure!(
            status.success(),
            "Could not open the page in {browser}. Check that it is installed."
        );
        Ok(())
    }
    fn browser_page(&self, read_links: bool) -> Result<Option<BrowserPage>> {
        let page: Option<BrowserPage> = decode(unsafe { rd_browser_page(read_links, 0) });
        ensure!(
            !page.as_ref().is_some_and(|p| private_window(&p.window)),
            "Private window excluded"
        );
        Ok(page)
    }
    fn browser_page_on(&self, display: u32) -> Result<Option<BrowserPage>> {
        let page: Option<BrowserPage> = decode(unsafe { rd_browser_page(true, display) });
        ensure!(
            !page.as_ref().is_some_and(|p| private_window(&p.window)),
            "Private window excluded"
        );
        Ok(page)
    }
    fn chrome_close_target(&self, window: &WindowInfo, title: &str) -> Result<ChromeClose> {
        let name = CString::new(title)?;
        let raw = unsafe {
            rd_chrome_close_target(
                window.pid as i32,
                window.id as u32,
                name.as_ptr(),
                std::ptr::null_mut(),
            )
        };
        decode(raw).context(
            "Chrome needs two or more tabs and one exact title with a visible Close button in the front window.",
        )
    }
    fn press_chrome_close(
        &self,
        window: &WindowInfo,
        title: &str,
        expected: &ChromeClose,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        let name = CString::new(title)?;
        let pid = window.pid as i32;
        let mut button = std::ptr::null_mut();
        let latest: Option<ChromeClose> = decode(unsafe {
            rd_chrome_close_target(pid, window.id as u32, name.as_ptr(), &mut button)
        });
        let (x, y) = expected.rect.center();
        let checks = (|| -> Result<()> {
            ensure!(
                latest.as_ref() == Some(expected) && !button.is_null(),
                "Chrome tabs changed before closing. No input sent."
            );
            check_hit(window, x, y)?;
            ensure!(lock.live(ticket), "Stopped before closing the tab");
            Ok(())
        })();
        // Consume exactly the AX button found by the final lookup, even on
        // cancellation. Never fall back to Command-W or a coordinate click.
        let sent = unsafe { rd_finish_chrome_close(button, pid, checks.is_ok()) };
        checks?;
        ensure!(
            sent,
            "Chrome did not confirm the Close button press. Check the tab strip before retrying."
        );
        Ok(())
    }
    fn browser_tab_ids(&self, window: &WindowInfo) -> Result<Vec<u64>> {
        decode(unsafe { rd_browser_tab_strip(window.pid as i32, window.id as u32) })
            .context("Bring the browser window where Hover opened those tabs to the front.")
    }
    fn open_browser_tab(
        &self,
        expected: &BrowserPage,
        url: &str,
        pin_document: bool,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        let now = self.browser_destination(expected, pin_document, lock, ticket)?;
        ensure!(
            expected.tabs == now.tabs
                && (!expected.has_tab_ids()
                    || (now.has_tab_ids()
                        && expected.tab_ids.iter().all(|id| now.tab_ids.contains(id)))),
            "The tab strip changed before the next tab opened"
        );
        let url = CString::new(url)?;
        ensure!(lock.live(ticket), "Stopped before opening the tab");
        ensure!(
            unsafe {
                rd_open_browser_tab(now.window.pid as i32, now.window.id as u32, url.as_ptr())
            },
            "The browser did not confirm the tab request"
        );
        Ok(())
    }
    fn close_browser_tab(
        &self,
        window: &WindowInfo,
        tab: u64,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        let (pid, wid) = (window.pid as i32, window.id as u32);
        ensure!(lock.live(ticket), "Stopped before selecting the tab");
        ensure!(
            unsafe { rd_select_browser_tab_for_close(pid, wid, tab) },
            "Could not select the identified tab in the original browser window"
        );
        ensure!(
            unsafe { rd_verify_selected_browser_tab(pid, wid, tab) },
            "Browser focus changed before closing the tab"
        );
        ensure!(lock.live(ticket), "Stopped before closing the tab");
        ensure!(
            unsafe { rd_key(13, true, std::ptr::null(), 0) }, // Command-W
            "Could not send the close shortcut"
        );
        Ok(())
    }
    fn open_browser_window(
        &self,
        expected: &BrowserPage,
        url: &str,
        pin_document: bool,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        self.browser_destination(expected, pin_document, lock, ticket)?;
        ensure!(lock.live(ticket), "Stopped before opening the window");
        self.open_url_window(url, &expected.window.app)
    }
    fn post_info(&self, pid: u32) -> Result<LaunchInfo> {
        Ok(decode(unsafe { rd_post_info(pid as i32) }).unwrap_or_default())
    }
    fn open_post(&self, url: &str, browser: Option<&str>) -> Result<()> {
        let parsed = reqwest::Url::parse(url).context("Invalid URL")?;
        ensure!(
            matches!(parsed.scheme(), "http" | "https")
                && !url.starts_with('-')
                && !url.chars().any(|c| c.is_control() || c.is_whitespace()),
            "Use an http or https URL"
        );
        if let Ok(c_url) = CString::new(url) {
            let c_app = browser.and_then(|b| CString::new(b).ok());
            let app_ptr = c_app.as_ref().map_or(std::ptr::null(), |s| s.as_ptr());
            if unsafe { rd_open_url(c_url.as_ptr(), app_ptr, true) } {
                return Ok(());
            }
        }
        let mut open = std::process::Command::new("/usr/bin/open");
        open.arg("-g");
        if let Some(name) = browser {
            open.args(["-a", name]);
        }
        ensure!(
            open.args(["--", url]).status()?.success(),
            "Could not open the X post"
        );
        Ok(())
    }
    fn post_frame(&self, pid: u32, url: &str) -> Result<Option<Frame>> {
        let _guard = SCAN.lock().unwrap();
        let expected = std::ffi::CString::new(url)?;
        let tree: Option<Tree> =
            decode(unsafe { rd_ax(pid as i32, 0., 0., 0., 0., expected.as_ptr()) });
        let info = self.post_info(pid)?;
        if info.document.is_empty() {
            return Ok(None);
        }
        ensure!(
            info.pid == pid && info.document == url,
            "The selected post changed."
        );
        // The browser may publish the selected address before its web area.
        // Discard an incomplete or stale snapshot even when the address matches.
        let Some(ax) = tree.filter(|ax| ax.x_page.url == url) else {
            return Ok(None);
        };
        Ok(Some(Frame {
            window: WindowInfo {
                pid,
                title: ax.title,
                app: info.app,
                bounds: ax.bounds,
                ..Default::default()
            },
            restricted: ax.secure,
            field_values: ax.values,
            document: ax.document,
            x_page: ax.x_page,
            spans: ax.spans,
            targets: ax.targets,
            source: "Accessibility".into(),
            ..Default::default()
        }))
    }
    fn launch_info(&self, expected_browser: Option<u32>) -> Result<LaunchInfo> {
        Ok(decode(unsafe { rd_launch_info(expected_browser.unwrap_or(0)) }).unwrap_or_default())
    }
    fn launch_info_auto(&self) -> Result<LaunchInfo> {
        Ok(decode(unsafe { rd_launch_info(u32::MAX) }).unwrap_or_default())
    }
    fn open_app(&self, app: &str) -> Result<()> {
        if let Ok(c_app) = CString::new(app) {
            if unsafe { rd_open_app(c_app.as_ptr()) } {
                return Ok(());
            }
        }
        let status = std::process::Command::new("/usr/bin/open")
            .args(["-a", app])
            .status()
            .with_context(|| format!("Could not open {app}"))?;
        ensure!(status.success(), "Could not find or open {app}");
        Ok(())
    }
    fn app_id(&self, name: &str) -> Option<String> {
        let name = CString::new(name).ok()?;
        let found = decode::<[String; 1]>(unsafe { rd_app_id(name.as_ptr()) });
        found.map(|[bundle]| bundle)
    }
    fn hide_app(&self, app: &str) -> Result<bool> {
        let c_app = CString::new(app)?;
        Ok(unsafe { rd_hide_app(c_app.as_ptr()) })
    }
    fn window_action(&self, action: &str, display: Option<u32>) -> Result<String> {
        self.window_action_on(&top()?, action, display)
    }
    fn window_action_on(&self, win: &WindowInfo, action: &str, display: Option<u32>) -> Result<String> {
        let code = match action {
            "left" => 1,
            "right" => 2,
            "maximize" => 3,
            "center" => 4,
            "minimize" => 5,
            "move_display" => 6,
            _ => bail!("Unknown window action"),
        };
        // Refused natively unless this window of this process is still the one on top.
        ensure!(
            unsafe { rd_window_action(win.pid as i32, win.id as u32, code, display.unwrap_or(0)) },
            "Could not adjust the active window. Check Accessibility permission."
        );
        let label = match action {
            "left" => format!("Tiled {} to the left half.", win.app),
            "right" => format!("Tiled {} to the right half.", win.app),
            "maximize" => format!("Expanded {} to fill the screen.", win.app),
            "center" => format!("Centered {}.", win.app),
            "minimize" => format!("Minimized {}.", win.app),
            "move_display" => format!("Moved {} to the requested display.", win.app),
            _ => format!("Adjusted {}.", win.app),
        };
        Ok(label)
    }
    fn system_command(&self, raw: &str) -> Result<Option<String>> {
        let clean = raw
            .trim()
            .trim_matches(|c: char| c.is_ascii_punctuation() || c.is_whitespace())
            .to_lowercase();
        let run_osa = |script: &str| -> Result<()> {
            let ok = std::process::Command::new("/usr/bin/osascript")
                .args(["-e", script])
                .status()?
                .success();
            ensure!(ok, "System command failed");
            Ok(())
        };
        if matches!(
            clean.as_str(),
            "mute" | "mute volume" | "mute mac" | "mute audio"
        ) {
            if unsafe { rd_set_volume(0, 1) } < 0 {
                run_osa("set volume with output muted")?;
            }
            return Ok(Some("Muted system volume.".into()));
        }
        if matches!(
            clean.as_str(),
            "unmute" | "unmute volume" | "unmute mac" | "unmute audio"
        ) {
            if unsafe { rd_set_volume(0, 0) } < 0 {
                run_osa("set volume without output muted")?;
            }
            return Ok(Some("Unmuted system volume.".into()));
        }
        if matches!(
            clean.as_str(),
            "volume up" | "turn volume up" | "louder" | "turn up volume" | "turn up the volume"
        ) {
            let lvl = unsafe { rd_set_volume(2, 12) };
            if lvl >= 0 {
                return Ok(Some(format!("Raised volume to {lvl}%.")));
            }
            run_osa("set volume output volume ((output volume of (get volume settings)) + 12)")?;
            return Ok(Some("Raised system volume.".into()));
        }
        if matches!(
            clean.as_str(),
            "volume down"
                | "turn volume down"
                | "quieter"
                | "lower volume"
                | "turn down volume"
                | "turn down the volume"
        ) {
            let lvl = unsafe { rd_set_volume(2, -12) };
            if lvl >= 0 {
                return Ok(Some(format!("Lowered volume to {lvl}%.")));
            }
            run_osa("set volume output volume ((output volume of (get volume settings)) - 12)")?;
            return Ok(Some("Lowered system volume.".into()));
        }
        let vol_rest = clean
            .strip_prefix("set volume to ")
            .or_else(|| clean.strip_prefix("set the volume to "))
            .or_else(|| clean.strip_prefix("volume to "))
            .or_else(|| clean.strip_prefix("volume "));
        if let Some(rest) = vol_rest {
            if let Ok(lvl) = rest.trim().trim_end_matches('%').trim().parse::<u32>() {
                let clamped = lvl.min(100);
                if unsafe { rd_set_volume(1, clamped as i32) } < 0 {
                    run_osa(&format!("set volume output volume {clamped}"))?;
                }
                return Ok(Some(format!("Set volume to {clamped}%.")));
            }
        }
        if matches!(
            clean.as_str(),
            "dark mode"
                | "dark mode on"
                | "enable dark mode"
                | "turn on dark mode"
                | "switch to dark mode"
        ) {
            run_osa(
                r#"tell application "System Events" to tell appearance preferences to set dark mode to true"#,
            )?;
            return Ok(Some("Enabled dark mode.".into()));
        }
        if matches!(
            clean.as_str(),
            "light mode"
                | "dark mode off"
                | "disable dark mode"
                | "turn off dark mode"
                | "switch to light mode"
        ) {
            run_osa(
                r#"tell application "System Events" to tell appearance preferences to set dark mode to false"#,
            )?;
            return Ok(Some("Switched to light mode.".into()));
        }
        if matches!(clean.as_str(), "toggle dark mode" | "toggle appearance") {
            run_osa(
                r#"tell application "System Events" to tell appearance preferences to set dark mode to not dark mode"#,
            )?;
            return Ok(Some("Toggled dark mode.".into()));
        }
        Ok(None)
    }
    fn pressable(&self, window: &WindowInfo, target: &Target) -> bool {
        let Rect { x, y, w, h } = target.rect;
        unsafe { rd_pressable(window.pid as i32, x, y, w, h) }
    }
    fn press(&self, window: &WindowInfo, target: &Target) -> Result<()> {
        let Rect { x, y, w, h } = target.rect;
        ensure!(unsafe { rd_press(window.pid as i32, x, y, w, h) }, "The app did not take the press.");
        Ok(())
    }
    fn choose(&self, window: &WindowInfo, target: &Target, option: &str) -> Result<()> {
        let Rect { x, y, w, h } = target.rect;
        let option = std::ffi::CString::new(option)?;
        let done = unsafe { rd_choose(window.pid as i32, x, y, w, h, option.as_ptr()) };
        ensure!(done, "That list has no option with those words.");
        Ok(())
    }
    fn menu(&self, window: &WindowInfo, path: &[String]) -> Result<()> {
        let path = std::ffi::CString::new(path.join("\n"))?;
        ensure!(unsafe { rd_menu(window.pid as i32, path.as_ptr()) }, "The app has no menu item with those words.");
        Ok(())
    }
    fn point(&self, at: Rect, caption: &str) -> Result<()> {
        let (x, y) = at.center();
        let caption = std::ffi::CString::new(caption.replace('\0', ""))?;
        unsafe { rd_point(x, y, caption.as_ptr()) };
        Ok(())
    }
    fn unpoint(&self) {
        unsafe { rd_unpoint() }
    }
    fn pointer(&self) -> Option<(f64, f64)> {
        let (mut x, mut y) = (0., 0.);
        unsafe { rd_pointer(&mut x, &mut y) }.then_some((x, y))
    }
    fn dispatch(&self, win: &WindowInfo, action: &Action, lock: &Interlock, t: u64) -> Result<()> {
        let check = || -> Result<()> {
            ensure!(lock.live(t), "Input stopped");
            Ok(())
        };
        check()?;
        match &action.gesture {
            Gesture::OpenUrl { url } => return self.open_url(url),
            Gesture::OpenApp { app } => return self.open_app(app),
            _ => {}
        }
        let (x, y) = action.target.rect.center();

        check_hit(win, x, y)?;
        let mouse = |kind, x, y, n| -> Result<()> {
            if kind != 1 {
                check()?;
            }
            ensure!(unsafe { rd_mouse(kind, x, y, n) }, "Pointer event failed");
            Ok(())
        };
        let click = |n| -> Result<()> {
            mouse(0, x, y, n)?;
            mouse(1, x, y, n)
        };
        let key = |code, cmd, text: &[u16]| -> Result<()> {
            check()?;
            ensure!(
                unsafe { rd_key(code, cmd, text.as_ptr(), text.len() as i32) },
                "Key event failed"
            );
            Ok(())
        };
        match &action.gesture {
            Gesture::Click => click(1)?,
            Gesture::Double => {
                click(1)?;
                thread::sleep(Duration::from_millis(20));
                click(2)?;
            }
            Gesture::Scroll { lines } => mouse(3, x, y, *lines)?,
            Gesture::Drag { to } => {
                let (a, b) = to.center();
                ensure!(
                    unsafe { rd_hit(win.pid as i32, win.id as u32, a, b) } == 0,
                    "Drop zone covered"
                );
                drag((x, y), (a, b), |kind, x, y| mouse(kind, x, y, 1))?;
                check()?;
            }
            Gesture::Enter => key(36, false, &[])?,
            Gesture::Shortcut { key: k } => {
                let (code, cmd) = match k.as_str() {
                    "find" => (3, true),
                    "select_all" => (0, true),
                    "copy" => (8, true),
                    "paste" => (9, true),
                    "undo" => (6, true),
                    "save" => (1, true),
                    "address_bar" => (37, true),
                    "new_tab" => (17, true),
                    "close_tab" => (13, true),
                    "reload" => (15, true),
                    "back" => (33, true),
                    "forward" => (30, true),
                    "tab" => (48, false),
                    "escape" => (53, false),
                    "enter" => (36, false),
                    "backspace" => (51, false),
                    "space" => (49, false),
                    "up" => (126, false),
                    "down" => (125, false),
                    "left" => (123, false),
                    "right" => (124, false),
                    _ => bail!("Unknown shortcut"),
                };
                key(code, cmd, &[])?;
            }
            Gesture::Type { text, submit } => {
                click(1)?;
                if action.target.role == "GrokComposer" {
                    thread::sleep(Duration::from_millis(25));
                    let current = top()?;
                    ensure!(
                        current.id == win.id
                            && current.pid == win.pid
                            && current.bounds == win.bounds
                            && (current.title.is_empty() || current.title == win.title),
                        "Typing destination changed"
                    );
                    let chars = text.encode_utf16().collect::<Vec<_>>();
                    for insert in [true, false] {
                        let mut ok = false;
                        for wait in [0, 20, 50, 100, 200] {
                            if wait > 0 {
                                thread::sleep(Duration::from_millis(wait));
                            }
                            check()?;
                            let result = unsafe {
                                rd_grok_prompt(
                                    win.pid as i32,
                                    chars.as_ptr(),
                                    chars.len() as i32,
                                    insert,
                                )
                            };
                            ensure!(
                                result >= 0,
                                "Grok changed before the edit. No prompt submitted."
                            );
                            if result == 1 {
                                ok = true;
                                break;
                            }
                        }
                        ensure!(
                            ok,
                            "Could not verify the text in Grok. No prompt submitted."
                        );
                        if insert {
                            let mut batch = Vec::with_capacity(16);
                            for ch in text.chars() {
                                if batch.len() + ch.len_utf16() > 16 {
                                    key(0, false, &batch)?;
                                    batch.clear();
                                }
                                batch.extend_from_slice(ch.encode_utf16(&mut [0; 2]));
                            }
                            if !batch.is_empty() {
                                key(0, false, &batch)?;
                            }
                        }
                    }
                    if *submit {
                        key(36, false, &[])?;
                    }
                    return Ok(());
                }
                let focused = || {
                    for pause in [0, 12, 28, 55, 110] {
                        if pause > 0 {
                            thread::sleep(Duration::from_millis(pause));
                        }
                        if !lock.live(t) {
                            return false;
                        }
                        if unsafe { rd_text_focus(win.pid as i32, x, y) } {
                            return true;
                        }
                    }
                    false
                };
                ensure!(focused(), "Typing destination is not a verified text field");
                let current = top()?;
                ensure!(
                    current.id == win.id
                        && current.pid == win.pid
                        && current.bounds == win.bounds
                        && (current.title.is_empty() || current.title == win.title),
                    "Typing destination changed"
                );
                type_batches(
                    text,
                    || {
                        let now = top()?;
                        ensure!(
                            now.id == win.id && now.pid == win.pid && focused(),
                            "Typing destination is not a verified text field"
                        );
                        Ok(())
                    },
                    |batch| key(0, false, batch),
                )?;
                if *submit {
                    thread::sleep(Duration::from_millis(18));
                    let current = top()?;
                    ensure!(
                        current.id == win.id && current.pid == win.pid && focused(),
                        "Typing destination changed before Enter"
                    );
                    key(36, false, &[])?;
                }
            }
            Gesture::OpenUrl { .. } | Gesture::OpenApp { .. } => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod mercury_tests {
    use super::*;

    #[test]
    fn a_scan_that_returned_nothing_counts_as_cut_off() {
        assert!(scanned(None).partial);
    }

    #[test]
    fn nothing_is_typed_once_the_field_lost_the_keyboard() {
        let (asked, mut sent) = (std::cell::Cell::new(0), 0);
        let stolen = type_batches(
            &"a".repeat(200),
            || {
                asked.set(asked.get() + 1);
                ensure!(asked.get() < 2, "gone");
                Ok(())
            },
            |batch| {
                sent += batch.len();
                Ok(())
            },
        );
        assert!(stolen.is_err());
        assert_eq!(sent, 16);
    }

    #[test]
    fn an_app_is_told_by_what_it_is_however_it_is_named() {
        for name in ["Terminal", "terminal.APP"] {
            assert_eq!(Native.app_id(name).as_deref(), Some("com.apple.Terminal"), "{name}");
        }
        assert_eq!(Native.app_id("No such app 5f3a"), None);
    }

    #[test]
    fn a_page_is_read_in_every_build_of_chromium_and_firefox() {
        for bundle in ["com.google.Chrome", "org.chromium.Chromium", "org.mozilla.firefox", "org.mozilla.nightly"] {
            let id = CString::new(bundle).unwrap();
            assert!(unsafe { rd_bundle_is_browser(id.as_ptr()) }, "{bundle}");
        }
        let id = CString::new("com.apple.TextEdit").unwrap();
        assert!(!unsafe { rd_bundle_is_browser(id.as_ptr()) });
    }

    #[test]
    fn private_windows_are_named_in_four_languages() {
        for label in [
            "Navigation privée", "Fenêtre de navigation privée", "Fenêtre privée", "Navigation privée InPrivate",
            "Navegação anônima", "Janela anónima", "Navegação privativa", "Navegação privada",
            "Navegación privada", "Ventana de incógnito", "Ventana privada", "Incognito", "Private Browsing",
            "Privé", "Privado", "Privada", "Anônima", "Incógnito",
        ] {
            let text = CString::new(label).unwrap();
            assert!(unsafe { rd_label_is_private(text.as_ptr()) }, "{label}");
        }
        for label in ["Accueil", "Início", "Privacidade e segurança", "Politique de confidentialité"] {
            let text = CString::new(label).unwrap();
            assert!(!unsafe { rd_label_is_private(text.as_ptr()) }, "{label}");
        }
    }

    #[test]
    fn a_child_list_or_subrole_that_could_not_be_read_counts_against_the_scan() {
        // Cannot complete and invalid element fail a read; no value and unsupported are ordinary.
        for (error, failed) in [(-25204, true), (-25202, true), (-25200, true), (-25212, false), (-25205, false)] {
            assert_eq!(unsafe { rd_value_failed(error) }, failed, "{error}");
        }
    }

    #[test]
    fn a_clipboard_marked_as_private_gives_nothing_of_itself() {
        for kind in ["org.nspasteboard.ConcealedType", "org.nspasteboard.TransientType", "org.nspasteboard.AutoGeneratedType"] {
            let (text, name) = (CString::new("hunter2 horse").unwrap(), CString::new(kind).unwrap());
            let held: Clipboard = decode(unsafe { rd_clipboard_of(text.as_ptr(), name.as_ptr()) }).unwrap();
            assert!(held.text.is_empty() && held.chars == 0 && held.other, "{kind}: {:?}", held.text);
        }
        let (text, name) = (CString::new("hello").unwrap(), CString::new("public.utf8-plain-text").unwrap());
        let held: Clipboard = decode(unsafe { rd_clipboard_of(text.as_ptr(), name.as_ptr()) }).unwrap();
        assert!(held.text == "hello" && held.chars == 5 && !held.other);
    }

    #[test]
    fn a_bar_in_a_label_cannot_hide_the_rest_of_the_name() {
        let (role, label) = (CString::new("AXTextField").unwrap(), CString::new("Reply | Password").unwrap());
        let [line] = decode::<[String; 1]>(unsafe { rd_focus_line(role.as_ptr(), label.as_ptr()) }).unwrap();
        let parts: Vec<&str> = line.split('|').collect();
        assert_eq!(parts.len(), 3, "{line}");
        assert!(parts[1].contains("Reply") && parts[1].contains("Password"), "{line}");
    }

    #[test]
    fn a_change_past_what_is_kept_of_a_long_value_is_seen() {
        let whole = |value: String| {
            let value = CString::new(value).unwrap();
            let [seen] = decode::<[String; 1]>(unsafe { rd_whole(value.as_ptr()) }).unwrap();
            seen
        };
        let long = "a".repeat(5000);
        let (before, after) = (whole(format!("{long}1")), whole(format!("{long}2")));
        assert_ne!(before, after);
        // A digest, never more of the text.
        assert!(before.len() == 64 && !before.contains("aaaa"), "{} bytes", before.len());
    }

    #[test]
    fn a_stop_in_a_drag_drops_nothing_on_the_way() {
        for moves_before_stop in [0, 3, 5] {
            let (mut moves, mut released) = (0, Vec::new());
            let stopped = std::cell::Cell::new(moves_before_stop == 0);
            let _ = drag((10., 10.), (410., 10.), |kind, x, y| {
                if kind == 1 {
                    released.push((x, y));
                    return Ok(());
                }
                if kind == 2 {
                    ensure!(!stopped.get(), "stopped");
                    moves += 1;
                    stopped.set(moves == moves_before_stop);
                }
                Ok(())
            });
            assert_eq!(released, [(10., 10.)], "after {moves_before_stop} moves");
        }
    }

    #[test]
    fn files_and_pictures_on_the_clipboard_are_recognised() {
        for (kind, more) in [
            ("public.file-url", true), ("NSFilenamesPboardType", true), ("public.png", true), ("public.tiff", true),
            ("com.adobe.pdf", true), ("com.apple.pasteboard.promised-file-url", true),
            ("public.utf8-plain-text", false), ("public.rtf", false), ("public.html", false),
        ] {
            let name = CString::new(kind).unwrap();
            assert_eq!(unsafe { rd_type_carries_more(name.as_ptr()) }, more, "{kind}");
        }
    }
}
