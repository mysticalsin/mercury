//! A copy of Mercury started on another notes folder, as for a test, shares nothing with the everyday one:
//! not the single instance, the device settings, the pages' own storage or the ports.

use std::path::{Path, PathBuf};

/// Marks such a copy. The bytes come from the path of its notes folder, so it finds its own things again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Apart(pub [u8; 16]);

impl Apart {
    /// `None` for the everyday notes folder, however it was named.
    pub fn of(vault: &Path, home: &Path) -> Option<Self> {
        let vault = settled(vault);
        let everyday = ["Mercury", "RainLocalBrain"].iter().any(|name| settled(&home.join(name)) == vault);
        (!everyday).then(|| Self(fingerprint(vault.as_os_str().as_encoded_bytes())))
    }

    /// The app identifier of this copy. Single instance and the settings folder go by it.
    pub fn identifier(&self, everyday: &str) -> String {
        let short: String = self.0[..6].iter().map(|byte| format!("{byte:02x}")).collect();
        format!("{everyday}.test-{short}")
    }
}

/// The agents and chats live in the state folder, not with the notes, so the copy needs one of its own.
pub fn own_state(named: Option<&Path>, home: &Path) -> Result<(), String> {
    let everyday = settled(&home.join("Library/Application Support/dev.rain.mercury"));
    match named {
        Some(folder) if !folder.as_os_str().is_empty() && settled(folder) != everyday => Ok(()),
        _ => Err("Mercury was started on another notes folder, but would share its agents and chats with your usual \
                  one. Set MERCURY_STATE_DIR to a folder of its own too."
            .into()),
    }
}

/// The path without links, also before its last parts exist.
fn settled(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let real = path.ancestors().find_map(|known| Some(known.canonicalize().ok()?.join(path.strip_prefix(known).ok()?)));
    real.unwrap_or(path).components().collect()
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
    fn the_usual_folder_is_the_everyday_copy_however_it_is_named() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        for usual in [home.join("Mercury"), home.join("Mercury/"), home.join("other/../Mercury"), home.join("RainLocalBrain")] {
            std::fs::create_dir_all(home.join("other")).unwrap();
            assert_eq!(Apart::of(&usual, home), None, "{}", usual.display());
        }
    }

    #[test]
    fn another_folder_gets_a_copy_of_its_own_that_stays_the_same() {
        let home = tempfile::tempdir().unwrap();
        let test = home.path().join("Mercury-Test");
        let first = Apart::of(&test, home.path()).unwrap();
        std::fs::create_dir(&test).unwrap();
        assert_eq!(Apart::of(&test, home.path()), Some(first), "the folder now exists");
        assert_ne!(Apart::of(&home.path().join("Mercury-Other"), home.path()), Some(first));
        let identifier = first.identifier("dev.rain.mercury");
        assert!(identifier.starts_with("dev.rain.mercury.test-"), "{identifier}");
        // The single instance socket lives in /tmp under this name, and its path has to stay short.
        assert!(identifier.len() < 80);
    }

    #[test]
    fn a_copy_of_its_own_needs_its_own_state_folder() {
        let home = tempfile::tempdir().unwrap();
        let everyday = home.path().join("Library/Application Support/dev.rain.mercury");
        assert!(own_state(None, home.path()).is_err());
        assert!(own_state(Some(Path::new("")), home.path()).is_err());
        assert!(own_state(Some(&everyday), home.path()).is_err());
        assert!(own_state(Some(&home.path().join("Mercury-Test-State")), home.path()).is_ok());
    }
}
