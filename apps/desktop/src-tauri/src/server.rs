//! The loopback server behind every Mercury window.

use std::path::PathBuf;

use local_brain_server::{AppState, build_router};
use tauri::Url;
use tokio::net::TcpListener;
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

pub fn start(ui: PathBuf) -> Result<Home, String> {
    let token = uuid::Uuid::new_v4().simple().to_string();
    if let Some(base) = development()? {
        return Ok(Home::new(base, token));
    }
    let vault_path = vault();
    let vault = WorkspaceVault::open_or_init(&vault_path, "Mercury")
        .map_err(|error| format!("Mercury can’t open its folder {}: {error}", vault_path.display()))?;
    tauri::async_runtime::block_on(async {
        // Other apps on this Mac are set up with this port, so another one is the last resort.
        let listener = match TcpListener::bind("127.0.0.1:47200").await {
            Ok(listener) => listener,
            Err(_) => TcpListener::bind("127.0.0.1:0").await.map_err(|error| error.to_string())?,
        };
        let base = format!("http://{}/", listener.local_addr().map_err(|error| error.to_string())?);
        let program = std::env::current_exe().map(|path| path.display().to_string()).unwrap_or_default();
        let state = AppState::new(vault, program, base.trim_end_matches('/').to_string());
        let router = build_router(state, Some(ui));
        tauri::async_runtime::spawn(async move {
            if let Err(error) = axum::serve(listener, router).await {
                tracing::error!("the local server stopped: {error}");
            }
        });
        let base = Url::parse(&base).map_err(|error| error.to_string())?;
        Ok(Home::new(base, token))
    })
}

/// Development builds can show an interface that another local server hosts.
fn development() -> Result<Option<Url>, String> {
    let Some(address) = std::env::var("MERCURY_DEV_URL").ok().filter(|_| cfg!(debug_assertions)) else {
        return Ok(None);
    };
    match Url::parse(&address) {
        Ok(url) if url.scheme() == "http" && url.host_str() == Some("127.0.0.1") => Ok(Some(url)),
        _ => Err("MERCURY_DEV_URL has to start with http://127.0.0.1:".into()),
    }
}

fn vault() -> PathBuf {
    std::env::var_os("MERCURY_VAULT").map(PathBuf::from).unwrap_or_else(|| {
        directories::UserDirs::new().map_or_else(|| PathBuf::from("Mercury"), |dirs| dirs.home_dir().join("Mercury"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
