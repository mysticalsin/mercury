//! A test copy of Mercury shares nothing with the everyday one: not the single instance, the device settings,
//! the pages' own storage or the ports. `MERCURY_STATE_DIR` naming a folder of its own makes a copy a test
//! copy, see `workspace_core::state::own_dir`. The notes folder, however it was chosen, never does.

use std::path::{Path, PathBuf};

use local_brain_server::crew::launch::default_vault;
use workspace_core::state;

/// Marks such a copy. The bytes come from the path of its state folder, so it finds its own things again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Apart(pub [u8; 16]);

impl Apart {
    pub fn here() -> Option<Self> {
        state::own_dir().map(|folder| Self::at(&folder))
    }

    fn at(folder: &Path) -> Self {
        let folder: PathBuf = folder.components().collect();
        Self(fingerprint(folder.as_os_str().as_encoded_bytes()))
    }

    /// The app identifier of this copy. Single instance and the settings folder go by it.
    pub fn identifier(&self, everyday: &str) -> String {
        let short: String = self.0[..6].iter().map(|byte| format!("{byte:02x}")).collect();
        format!("{everyday}.test-{short}")
    }
}

/// Where the settings folder of the app with this identifier is, as Tauri places it.
fn settings_folder(identifier: &str) -> PathBuf {
    let parent = if cfg!(target_os = "macos") {
        state::everyday_dir().parent().map(Path::to_path_buf)
    } else if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| Some(std::env::home_dir()?.join("AppData").join("Roaming")))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(std::env::home_dir()?.join(".config")))
    };
    parent.unwrap_or_default().join(identifier)
}

/// What a start from this environment would use, one `name=value` a line. Reads only.
/// `scripts/mac-try.sh` refuses to start a copy by these.
pub fn storage(everyday: &str, ports: impl Fn(bool) -> std::ops::Range<u16>) -> String {
    let apart = Apart::here();
    let identifier = apart.map_or_else(|| everyday.into(), |apart| apart.identifier(everyday));
    let vault = default_vault();
    let ports = ports(apart.is_some());
    let mut lines = vec![
        "mercury-paths-v1".to_string(),
        format!("copy={}", if apart.is_some() { "test" } else { "everyday" }),
        format!("vault={}", vault.display()),
        format!("state={}", state::base_dir().display()),
        format!("settings={}", settings_folder(&identifier).display()),
        format!("identifier={identifier}"),
        format!("web_store={}", apart.map_or_else(|| "default".into(), |Apart(id)| uuid::Uuid::from_bytes(id).to_string())),
        format!("ports={}-{}", ports.start, ports.end - 1),
        format!("open_at_login={}", if apart.is_some() { "left alone" } else { "can be turned on" }),
    ];
    if let Err(why) = state::keep_apart(&vault) {
        lines.push(format!("refused={why}"));
    }
    lines.join("\n")
}

/// 128-bit FNV-1a. It names storage on disk, so it has to stay the same from one build to the next.
fn fingerprint(bytes: &[u8]) -> [u8; 16] {
    const PRIME: u128 = 0x0000000001000000000000000000013b;
    let start = 0x6c62272e07bb014262b821756295c58d_u128;
    bytes.iter().fold(start, |hash, byte| (hash ^ u128::from(*byte)).wrapping_mul(PRIME)).to_be_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_state_folder_is_a_copy_of_its_own_that_stays_the_same() {
        let first = Apart::at(Path::new("/tmp/one/state"));
        assert_eq!(Apart::at(Path::new("/tmp/one/state/")), first);
        assert_ne!(Apart::at(Path::new("/tmp/two/state")), first);
        let identifier = first.identifier("dev.rain.mercury");
        assert!(identifier.starts_with("dev.rain.mercury.test-"), "{identifier}");
        // The single instance socket lives in /tmp under this name, and its path has to stay short.
        assert!(identifier.len() < 80);
    }
}
