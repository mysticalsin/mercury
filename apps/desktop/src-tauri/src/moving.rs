//! Opened from a download or a disk image, Mercury offers to move itself to Applications. It moves only after a
//! yes, never over a newer copy or another app, and touches nothing but that one place.

use std::path::{Path, PathBuf};
use std::process::Command;

use tauri::AppHandle;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

use crate::instance::Apart;

const APPLICATIONS: &str = "/Applications";

/// The app bundle this program runs from, when that is a place it should not stay in.
fn passing_through(program: &Path, home: &Path) -> Option<PathBuf> {
    let bundle = program.ancestors().find(|path| path.extension().is_some_and(|ending| ending == "app"))?;
    let passing = bundle.starts_with("/Volumes")
        || bundle.starts_with(home.join("Downloads"))
        // Where macOS runs a freshly downloaded app from.
        || bundle.components().any(|part| part.as_os_str() == "AppTranslocation");
    passing.then(|| bundle.to_path_buf())
}

/// One text value of an app's own description.
fn told(bundle: &Path, key: &str) -> Option<String> {
    let plist = std::fs::read_to_string(bundle.join("Contents/Info.plist")).ok()?;
    let (_, after) = plist.split_once(&format!("<key>{key}</key>"))?;
    let (value, _) = after.trim_start().strip_prefix("<string>")?.split_once("</string>")?;
    Some(value.to_string())
}

fn version(bundle: &Path) -> Option<Vec<u64>> {
    told(bundle, "CFBundleShortVersionString")?.split('.').map(|part| part.parse().ok()).collect()
}

#[derive(Debug, PartialEq, Eq)]
enum There {
    Free,
    Older,
    /// A newer copy, another app, or something that cannot be read. It stays.
    Keep,
}

fn there(source: &Path, target: &Path) -> There {
    let Ok(found) = std::fs::symlink_metadata(target) else { return There::Free };
    let ours = found.is_dir() && told(target, "CFBundleIdentifier") == told(source, "CFBundleIdentifier");
    match (ours, version(source), version(target)) {
        (true, Some(new), Some(old)) if new >= old => There::Older,
        _ => There::Keep,
    }
}

/// Puts a copy of `source` at `target`. An older copy there is replaced only once the new one is complete.
fn install(source: &Path, target: &Path) -> Result<(), String> {
    let text = |error: std::io::Error| error.to_string();
    if there(source, target) == There::Keep {
        return Err(format!("{} is left as it is.", target.display()));
    }
    let folder = target.parent().ok_or("There is no folder to move into.")?;
    let (fresh, old) = (folder.join(".Mercury-moving.app"), folder.join(".Mercury-replaced.app"));
    for leftover in [&fresh, &old] {
        if leftover.exists() {
            return Err(format!("Remove {} first, then open Mercury again.", leftover.display()));
        }
    }
    // ditto keeps the signature and everything else a bundle needs.
    let copied = Command::new("/usr/bin/ditto").arg(source).arg(&fresh).output().map_err(text)?;
    if !copied.status.success() {
        let _ = std::fs::remove_dir_all(&fresh);
        return Err(String::from_utf8_lossy(&copied.stderr).trim().to_string());
    }
    let replacing = target.exists();
    if replacing {
        std::fs::rename(target, &old).map_err(text)?;
    }
    if let Err(error) = std::fs::rename(&fresh, target) {
        if replacing {
            let _ = std::fs::rename(&old, target);
        }
        let _ = std::fs::remove_dir_all(&fresh);
        return Err(text(error));
    }
    if replacing {
        let _ = std::fs::remove_dir_all(&old);
    }
    Ok(())
}

/// Asks, moves and reopens from Applications. Returns when Mercury should carry on from where it is.
/// Blocks, so never on the main thread.
pub fn offer(app: &AppHandle) {
    use tauri::Manager;
    if !cfg!(target_os = "macos") || app.try_state::<Apart>().is_some() {
        return;
    }
    let (Ok(program), Ok(home)) = (std::env::current_exe(), app.path().home_dir()) else { return };
    let Some(source) = passing_through(&program, &home) else { return };
    let target = Path::new(APPLICATIONS).join("Mercury.app");
    let found = there(&source, &target);
    if found == There::Keep {
        return;
    }
    let replaced = if found == There::Older { " It takes the place of the copy that is there now." } else { "" };
    let yes = app
        .dialog()
        .message(format!("Mercury works best from your Applications folder. Move a copy there and reopen?{replaced}"))
        .title("Move Mercury to Applications?")
        .buttons(MessageDialogButtons::OkCancelCustom("Move and reopen".into(), "Not now".into()))
        .blocking_show();
    if !yes {
        return;
    }
    if let Err(error) = install(&source, &target) {
        app.dialog().message(format!("Mercury was not moved. {error}")).title("Move to Applications").blocking_show();
        return;
    }
    // A moment later, so that this copy has ended and the new one is the only one.
    let again = Command::new("/bin/sh").args(["-c", "sleep 1; /usr/bin/open -n \"$1\"", "sh"]).arg(&target).spawn();
    match again {
        Ok(_) => std::process::exit(0),
        Err(error) => tracing::warn!("the moved copy was not opened: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    fn bundle(folder: &Path, name: &str, id: &str, version: &str) -> PathBuf {
        let bundle = folder.join(name);
        std::fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        let plist = format!(
            "<dict><key>CFBundleIdentifier</key>\n\t<string>{id}</string>\
             <key>CFBundleShortVersionString</key><string>{version}</string></dict>"
        );
        std::fs::write(bundle.join("Contents/Info.plist"), plist).unwrap();
        bundle
    }

    #[test]
    fn only_a_download_or_a_disk_image_is_offered_a_move() {
        let home = Path::new("/Users/me");
        let from = |path: &str| passing_through(Path::new(path), home);
        for app in [
            "/Volumes/Mercury/Mercury.app",
            "/Users/me/Downloads/Mercury.app",
            "/private/var/folders/x/AppTranslocation/y/d/Mercury.app",
        ] {
            assert_eq!(from(&format!("{app}/Contents/MacOS/mercury-desktop")), Some(app.into()), "{app}");
        }
        assert_eq!(from("/Applications/Mercury.app/Contents/MacOS/mercury-desktop"), None);
        assert_eq!(from("/Users/me/dev/target/debug/mercury-desktop"), None);
        assert_eq!(from("/Users/other/Downloads/Mercury.app/Contents/MacOS/mercury-desktop"), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_older_copy_is_replaced_and_a_newer_one_or_another_app_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let (downloads, apps) = (dir.path().join("Downloads"), dir.path().join("Applications"));
        std::fs::create_dir_all(&apps).unwrap();
        let source = bundle(&downloads, "Mercury.app", "dev.rain.mercury", "0.2.0");
        let target = apps.join("Mercury.app");
        let neighbor = bundle(&apps, "Other.app", "com.example.other", "9.0");

        assert_eq!(there(&source, &target), There::Free);
        install(&source, &target).unwrap();
        assert_eq!(version(&target), Some(vec![0, 2, 0]));
        assert!(source.exists(), "the download is left where it is");

        bundle(&apps, "Mercury.app", "dev.rain.mercury", "0.1.9");
        install(&source, &target).unwrap();
        assert_eq!(version(&target), Some(vec![0, 2, 0]));

        for (id, newer) in [("dev.rain.mercury", "0.10.0"), ("com.example.other", "0.0.1")] {
            bundle(&apps, "Mercury.app", id, newer);
            assert_eq!(there(&source, &target), There::Keep, "{id} {newer}");
            assert!(install(&source, &target).is_err());
            assert_eq!(told(&target, "CFBundleShortVersionString").as_deref(), Some(newer));
        }
        assert!(neighbor.join("Contents/Info.plist").exists());
        assert_eq!(std::fs::read_dir(&apps).unwrap().count(), 2, "nothing half made is left");
    }
}
