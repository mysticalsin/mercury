//! The loopback server behind every Mercury window.

use std::net::Ipv4Addr;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use local_brain_server::Identity;
use local_brain_server::crew::launch::{Mercury, Pages};
use local_brain_server::crew::talk::Talk;
use local_brain_server::recorder::Recorder;
use tauri::Url;
use tauri::async_runtime::JoinHandle;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use workspace_core::WorkspaceVault;

/// Where the interface lives. Only pages from here may call the commands of this app.
#[derive(Clone, Debug)]
pub struct Home {
    base: Url,
    token: String,
}

impl Home {
    pub fn new(base: Url, token: String) -> Self {
        Self { base, token }
    }

    /// The address a window opens. The server swaps the token for a cookie.
    pub fn entry(&self) -> Url {
        let mut url = self.base.clone();
        url.query_pairs_mut().clear().append_pair("k", &self.token);
        url
    }

    pub fn owns(&self, url: &Url) -> bool {
        url.origin() == self.base.origin()
    }

    /// Capability files name `http://127.0.0.1:*`. Commands get the one port that is really ours.
    pub fn limit(&self, capability: &str) -> String {
        let origin = self.base.origin().ascii_serialization();
        capability.replace("http://127.0.0.1:*", &origin)
    }
}

/// The server inside this app, the notes folder it has open, its spoken conversation and the proof
/// that the person is there. A development server is another program, so nothing is known about these.
#[derive(Default)]
pub struct Running {
    served: Mutex<Option<(oneshot::Sender<()>, JoinHandle<()>)>>,
    notes: Option<Arc<RwLock<WorkspaceVault>>>,
    talk: Option<Arc<Talk>>,
    identity: Option<Arc<Identity>>,
    /// Answers whether a meeting is being recorded.
    recording: Option<Box<dyn Fn() -> bool + Send + Sync>>,
    /// Records without a window. None when the server is another program.
    recorder: Option<Arc<Recorder>>,
}

impl Running {
    /// What this app's own prompt for Touch ID or the Mac's password answered. A pass is a proof
    /// for sensitive changes, except when the person only agreed to open Mercury.
    pub fn answered(&self, passed: bool, opening: bool) {
        if passed && !opening && let Some(identity) = &self.identity {
            identity.proved();
        }
    }

    /// The notes folder that is open now, which may not be the one Mercury started with.
    pub fn open_folder(&self) -> Option<PathBuf> {
        let notes = self.notes.as_ref()?;
        Some(notes.read().unwrap_or_else(PoisonError::into_inner).root().to_path_buf())
    }

    pub fn recorder(&self) -> Option<Arc<Recorder>> {
        self.recorder.clone()
    }

    pub fn recording(&self) -> bool {
        self.recording.as_ref().is_some_and(|recording| recording())
    }

    /// Nothing when the workspace file is damaged.
    pub fn talk(&self) -> Option<Arc<Talk>> {
        self.talk.clone()
    }

    #[cfg(test)]
    pub fn over(notes: Arc<RwLock<WorkspaceVault>>) -> Self {
        Self { notes: Some(notes), ..Self::default() }
    }

    /// Lets running work save its state. A speech model needs up to 10 seconds to let go, and the app waits a little longer than that.
    pub fn stop(&self) {
        let Some((stop, served)) = self.served.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
        let _ = stop.send(());
        let ended = async { tokio::time::timeout(Duration::from_secs(12), served).await };
        if tauri::async_runtime::block_on(ended).is_err() {
            tracing::warn!("the local server did not stop in time");
        }
    }
}

pub fn serve(
    ui: PathBuf,
    vault_path: PathBuf,
    ports: Range<u16>,
    pages: Option<Arc<dyn Pages>>,
) -> Result<(Home, Running), String> {
    let vault = WorkspaceVault::open_or_init(&vault_path, "Mercury").map_err(|error| {
        format!("Mercury can’t open its folder {}: {error}\n\nThen open Mercury again.", vault_path.display())
    })?;
    tauri::async_runtime::block_on(async {
        let listener = listen(ports).await.map_err(|error| error.to_string())?;
        let address = listener.local_addr().map_err(|error| error.to_string())?;
        let program = std::env::current_exe().map(|path| path.display().to_string()).unwrap_or_default();
        let mercury = Mercury::open(vault, program, address.port(), Some(ui)).map_err(|error| {
            workspace_help(&workspace_core::state::base_dir().join("workspace.sqlite"), &error.message)
        })?;
        let mercury = match pages {
            Some(pages) => mercury.with_browser(pages),
            None => mercury,
        };
        let identity = mercury.identity();
        if let Some(identity) = &identity {
            identity.attach(macos_bridge::can_confirm);
        }
        let base = Url::parse(&format!("http://{address}/")).map_err(|error| error.to_string())?;
        let home = Home::new(base, mercury.token().into());
        let (notes, talk) = (mercury.notes(), mercury.talk());
        let recorder = mercury.voice().map(|voice| voice.recorder.clone());
        if let Some(recorder) = &recorder {
            recorder.device_is(Arc::new(crate::recording::Mac));
        }
        let recording = mercury.voice().map(|voice| Box::new(move || voice.meetings.recording()) as Box<dyn Fn() -> bool + Send + Sync>);
        let (stop, stopped) = oneshot::channel::<()>();
        let served = tauri::async_runtime::spawn(async move {
            if let Err(error) = mercury.serve(listener, async { drop(stopped.await) }).await {
                tracing::error!("the local server stopped: {error}");
            }
        });
        Ok((home, Running { served: Mutex::new(Some((stop, served))), notes, talk, identity, recording, recorder }))
    })
}

/// What to do about a workspace that does not open.
fn workspace_help(file: &Path, why: &str) -> String {
    let next = if why.contains("newer version") {
        "Install the newer version of Mercury, then open it again."
    } else {
        "Your notes are not affected. Check that the disk has free space and that you may write to this folder, then open \
         Mercury again. Leave the file where it is: it holds your agents and chats."
    };
    format!("Mercury can’t open its workspace file {}\n\n{why}\n\n{next}", file.display())
}

/// The interface keeps drafts and choices per address, so Mercury stays on the same few ports.
const PORTS: Range<u16> = 47200..47210;
/// A test copy stays off them, or the everyday one would move and lose its drafts and choices.
const TEST_PORTS: Range<u16> = 47210..47220;

pub fn ports(test_copy: bool) -> Range<u16> {
    if test_copy { TEST_PORTS } else { PORTS }
}

/// The first free port of these. Any other port is the last resort.
async fn listen(ports: Range<u16>) -> std::io::Result<TcpListener> {
    let first = ports.start;
    for port in ports {
        if let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
            if port != first {
                tracing::warn!("another program uses port {first}, so Mercury uses {port}");
            }
            return Ok(listener);
        }
    }
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await
}


/// A development server is another program, so it knows no notes folder unless a development run
/// names one. `MERCURY_DEV_NOTES` is read only here, and this runs only when `MERCURY_DEV_URL` is set
/// in a debug build. With no folder named, nothing is known and the agent browser stays off.
fn development_running() -> Result<Running, String> {
    let Some(folder) = std::env::var_os("MERCURY_DEV_NOTES").filter(|folder| !folder.is_empty()) else {
        return Ok(Running::default());
    };
    let notes = WorkspaceVault::open_or_init(PathBuf::from(folder), "Mercury").map_err(|error| error.to_string())?;
    Ok(Running { notes: Some(Arc::new(RwLock::new(notes))), ..Running::default() })
}

/// Development builds can show an interface that another local server hosts.
pub fn development() -> Result<Option<(Home, Running)>, String> {
    let Some(address) = std::env::var("MERCURY_DEV_URL").ok().filter(|_| cfg!(debug_assertions)) else {
        return Ok(None);
    };
    match Url::parse(&address) {
        Ok(url) if url.scheme() == "http" && url.host_str() == Some("127.0.0.1") => {
            Ok(Some((Home::new(url, uuid::Uuid::new_v4().simple().to_string()), development_running()?)))
        }
        _ => Err("MERCURY_DEV_URL has to start with http://127.0.0.1:".into()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    use super::*;

    #[test]
    fn the_bundled_interface_is_served_to_this_computer_only() {
        let (ui, vault) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(ui.path().join("index.html"), "<title>Mercury</title>").unwrap();
        let (home, running) = serve(ui.path().into(), vault.path().join("Mercury"), PORTS, None).unwrap();
        let host = format!("127.0.0.1:{}", home.base.port().unwrap());
        let get = |name: &str, path: &str| {
            let mut stream = TcpStream::connect(&host).unwrap();
            let token = &home.token;
            write!(stream, "GET {path} HTTP/1.1\r\nHost: {name}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n").unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).unwrap();
            answer
        };
        let page = get(&host, "/");
        assert!(page.starts_with("HTTP/1.1 200") && page.ends_with("<title>Mercury</title>"), "{page}");
        assert!(get(&host, "/api/session").contains("\"name\":\"You\""), "the workspace is there");
        assert!(get(&host, "/api/overview").contains("\"notes\""), "and so is the vault");
        assert!(get("example.com", "/").starts_with("HTTP/1.1 403"), "a website may not reach it through its own name");
        running.stop();
        assert!(TcpStream::connect(&host).is_err(), "nothing is left running");
        running.stop();
    }

    #[test]
    fn opening_mercury_is_no_proof_for_a_sensitive_change() {
        let identity = Arc::new(Identity::default());
        let running = Running { identity: Some(identity.clone()), ..Running::default() };
        running.answered(true, true);
        running.answered(false, false);
        assert!(!identity.fresh(std::time::SystemTime::now()));
        running.answered(true, false);
        assert!(identity.fresh(std::time::SystemTime::now()));
    }

    #[test]
    fn a_workspace_that_does_not_open_says_what_to_do_next() {
        let file = Path::new("/state/workspace.sqlite");
        let newer = workspace_help(file, "This workspace was opened by a newer version of Mercury.");
        assert!(newer.contains("/state/workspace.sqlite") && newer.contains("Install the newer version"), "{newer}");
        assert!(workspace_help(file, "The local database could not complete this request.").contains("Leave the file where it is"));
    }

    #[test]
    fn a_taken_port_moves_mercury_to_the_next_one_every_time() {
        tauri::async_runtime::block_on(async {
            let taken = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = taken.local_addr().unwrap().port();
            let free = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
            assert_eq!(listen(free..free + 1).await.unwrap().local_addr().unwrap().port(), free);
            // Nothing in the range is free, yet the app still starts.
            assert_ne!(listen(port..port + 1).await.unwrap().local_addr().unwrap().port(), port);
        });
    }

    fn home() -> Home {
        Home::new(Url::parse("http://127.0.0.1:47200/").unwrap(), "secret".into())
    }

    #[test]
    fn a_window_opens_with_the_token() {
        assert_eq!(home().entry().as_str(), "http://127.0.0.1:47200/?k=secret");
    }

    #[test]
    fn only_the_exact_origin_is_home() {
        let owns = |url: &str| home().owns(&Url::parse(url).unwrap());
        assert!(owns("http://127.0.0.1:47200/anything#agents"));
        assert!(owns("blob:http://127.0.0.1:47200/6f1c"));
        for other in [
            "http://127.0.0.1:47201/",
            "https://127.0.0.1:47200/",
            "http://localhost:47200/",
            "http://127.0.0.1.example.com:47200/",
            "http://127.0.0.1@example.com/",
            "file:///etc/passwd",
            "data:text/html,hi",
        ] {
            assert!(!owns(other), "{other}");
        }
    }

    #[test]
    fn capabilities_name_the_running_port() {
        let limited = home().limit(r#"{"urls":["http://127.0.0.1:*"]}"#);
        assert_eq!(limited, r#"{"urls":["http://127.0.0.1:47200"]}"#);
    }

    fn rerun(case: &str, url: Option<&str>, notes: Option<&std::path::Path>) -> std::process::Output {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        const TEST: &str = "server::tests::development_notes_case";
        command.args([TEST, "--exact", "--nocapture", "--color=never"]);
        command.env("MERCURY_DEV_NOTES_CASE", case);
        match url {
            Some(url) => command.env("MERCURY_DEV_URL", url),
            None => command.env_remove("MERCURY_DEV_URL"),
        };
        match notes {
            Some(notes) => command.env("MERCURY_DEV_NOTES", notes),
            None => command.env_remove("MERCURY_DEV_NOTES"),
        };
        let output = command.output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let ran = stdout.lines().filter(|line| *line == "running 1 test").count();
        let named = format!("test {TEST} ... ok");
        let passed = stdout.lines().filter(|line| line.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored;")).count();
        assert!(
            output.status.success() && ran == 1 && passed == 1 && stdout.lines().filter(|line| *line == named).count() == 1,
            "case {case}: expected exactly {TEST} to run and pass\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
        output
    }

    #[test]
    fn development_notes_are_read_only_with_the_development_url() {
        let folder = tempfile::tempdir().unwrap();
        let ignored = rerun("ignored", None, Some(folder.path()));
        assert!(ignored.status.success(), "{}", String::from_utf8_lossy(&ignored.stdout));
        let closed = rerun("closed", Some("http://127.0.0.1:9"), None);
        assert!(closed.status.success(), "{}", String::from_utf8_lossy(&closed.stdout));
        let opened = rerun("opened", Some("http://127.0.0.1:9"), Some(folder.path()));
        assert!(opened.status.success(), "{}", String::from_utf8_lossy(&opened.stdout));
    }

    #[test]
    fn development_notes_case() {
        let Some(case) = std::env::var_os("MERCURY_DEV_NOTES_CASE") else { return };
        match case.to_str().unwrap() {
            "ignored" => assert!(development().unwrap().is_none(), "MERCURY_DEV_NOTES must not start development mode"),
            "closed" => {
                let (_, running) = development().unwrap().expect("development mode");
                assert!(running.open_folder().is_none(), "with no folder, nothing is known");
            }
            "opened" => {
                let notes = std::env::var_os("MERCURY_DEV_NOTES").expect("notes");
                let (_, running) = development().unwrap().expect("development mode");
                assert_eq!(running.open_folder().as_deref(), Some(std::path::Path::new(&notes)));
            }
            other => panic!("{other}"),
        }
    }
}
