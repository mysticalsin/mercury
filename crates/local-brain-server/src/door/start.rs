//! What is wrong with the place a server is started in, each in one plain sentence: the secret key,
//! the data folder, the account it runs under, and the public address a host names.

use std::fs;
use std::path::Path;

use crew_core::{Error, Result, valid};
use guard::secrets::MASTER_LETTERS;

/// The secret key from `MERCURY_SECRET_KEY`, which seals the company's model keys and everybody's
/// connected apps.
pub fn secret(given: Option<String>) -> Result<String> {
    let given = given.map(|key| key.trim().to_string()).unwrap_or_default();
    valid(
        !given.is_empty(),
        "Set MERCURY_SECRET_KEY to a random secret of at least 32 characters, and keep it. It seals the saved keys.",
    )?;
    valid(given.len() >= MASTER_LETTERS, "MERCURY_SECRET_KEY is too short. Use at least 32 random characters.")?;
    Ok(given)
}

/// What can be read about where this program runs.
#[derive(Default)]
pub struct Surroundings {
    pub contained: bool,
    /// `/proc/self/status`, empty where there is none.
    pub status: String,
    /// `/proc/self/mountinfo`, empty where there is none.
    pub mounts: String,
}

impl Surroundings {
    pub fn here() -> Self {
        let read = |file: &str| fs::read_to_string(file).unwrap_or_default();
        let host = ["FLY_APP_NAME", "RENDER", "KUBERNETES_SERVICE_HOST", "RAILWAY_ENVIRONMENT"];
        Self {
            contained: Path::new("/.dockerenv").exists()
                || Path::new("/run/.containerenv").exists()
                || host.iter().any(|name| std::env::var_os(name).is_some()),
            status: read("/proc/self/status"),
            mounts: read("/proc/self/mountinfo"),
        }
    }

    fn root(&self) -> bool {
        let ids = self.status.lines().find_map(|line| line.strip_prefix("Uid:"));
        // Real, effective, saved and file system: the second one is what counts.
        ids.and_then(|ids| ids.split_whitespace().nth(1)) == Some("0")
    }

    /// The mount that holds `folder`: where it is mounted and what kind it is.
    fn mount(&self, folder: &Path) -> Option<(String, String)> {
        let found = self.mounts.lines().filter_map(|line| {
            let (fields, rest) = line.split_once(" - ")?;
            // A space in a name is written as \040.
            let at = fields.split_whitespace().nth(4)?.replace("\\040", " ");
            Some((at, rest.split_whitespace().next()?.to_string()))
        });
        found.filter(|(at, _)| folder.starts_with(at)).max_by_key(|(at, _)| at.len())
    }

    /// Refuses a place where a server would lose or expose what it keeps.
    pub fn check(&self, data: &Path) -> Result<()> {
        valid(
            !(self.contained && self.root()),
            "Mercury does not run as root in a container. Run it as an ordinary user, for example with user 10001.",
        )?;
        let Some((at, kind)) = self.mount(data) else { return Ok(()) };
        let shared = ["nfs", "nfs4", "cifs", "smb3", "smbfs", "ceph", "glusterfs", "fuse.sshfs", "fuse.glusterfs"];
        valid(
            !shared.contains(&kind.as_str()),
            "The data folder is on a network share, where the database can be damaged. Use a disk of this machine.",
        )?;
        valid(
            !(self.contained && (at == "/" || kind == "tmpfs")),
            "The data folder is on the container’s own throw-away disk, so everything would be lost at the next \
             start. Attach a disk and mount it at the data folder.",
        )
    }
}

/// Whether a file can be made and removed in the data folder.
pub fn writable(data: &Path) -> Result<()> {
    valid(data.is_dir(), "The data folder does not exist. Make it first, or check --data.")?;
    let failed = |error: std::io::Error| match error.kind() {
        std::io::ErrorKind::StorageFull => {
            Error::new(507, "The disk of the data folder is full, so Mercury can’t start. Make the disk larger.")
        }
        _ => Error::new(500, "The data folder can’t be written to. Give it to the user Mercury runs as."),
    };
    let probe = data.join(format!(".write-{}", std::process::id()));
    fs::write(&probe, b"ok").map_err(failed)?;
    fs::remove_file(probe).map_err(failed)
}

/// The address the host this runs on names, when neither the option nor `MERCURY_PUBLIC_URL` does.
pub fn host_address(named: impl Fn(&str) -> Option<String>) -> Option<String> {
    let named = |name: &str| named(name).map(|value| value.trim().to_string()).filter(|value| !value.is_empty());
    let https = |name: String| ["https://", &name].concat();
    named("RENDER_EXTERNAL_URL")
        .or_else(|| named("FLY_APP_NAME").map(|app| https(format!("{app}.fly.dev"))))
        .or_else(|| named("RAILWAY_PUBLIC_DOMAIN").map(https))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISK: &str = "28 1 8:1 / / rw - overlay overlay rw\n40 28 8:16 / /data rw - ext4 /dev/sdb rw\n";

    fn place(contained: bool, uid: &str, mounts: &str) -> Surroundings {
        let status = format!("Name:\tlocal-brain\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\n");
        Surroundings { contained, status, mounts: mounts.into() }
    }

    fn why(found: Result<()>) -> String {
        found.err().map(|error| error.message).unwrap_or_default()
    }

    #[test]
    fn a_disk_of_its_own_and_an_ordinary_user_are_fine() {
        assert_eq!(why(place(true, "10001", DISK).check(Path::new("/data"))), "");
        assert_eq!(why(place(false, "0", DISK).check(Path::new("/srv/mercury"))), "", "no container");
        assert_eq!(why(Surroundings::default().check(Path::new("/data"))), "", "a Mac says nothing");
    }

    #[test]
    fn root_in_a_container_a_throw_away_disk_and_a_network_share_are_refused() {
        assert!(why(place(true, "0", DISK).check(Path::new("/data"))).starts_with("Mercury does not run as root"));
        let own = "28 1 8:1 / / rw - overlay overlay rw\n";
        assert!(why(place(true, "10001", own).check(Path::new("/data"))).contains("throw-away disk"));
        let memory = format!("{own}41 28 0:5 / /data rw - tmpfs tmpfs rw\n");
        assert!(why(place(true, "10001", &memory).check(Path::new("/data"))).contains("throw-away disk"));
        let share = format!("{own}42 28 0:6 / /data rw - cifs //files/mercury rw\n");
        assert!(why(place(true, "10001", &share).check(Path::new("/data/x"))).contains("network share"));
        assert!(why(place(false, "1000", &share).check(Path::new("/data"))).contains("network share"));
    }

    #[test]
    fn the_secret_key_is_asked_for_and_must_be_long() {
        assert!(secret(None).unwrap_err().message.starts_with("Set MERCURY_SECRET_KEY"));
        assert!(secret(Some("  ".into())).unwrap_err().message.starts_with("Set MERCURY_SECRET_KEY"));
        assert!(secret(Some("short".into())).unwrap_err().message.contains("too short"));
        assert_eq!(secret(Some(format!(" {} ", "k".repeat(32)))).unwrap(), "k".repeat(32));
    }

    #[test]
    fn the_host_names_the_address_when_nobody_else_does() {
        let only = |name: &'static str, value: &'static str| {
            host_address(move |asked| (asked == name).then(|| value.to_string()))
        };
        assert_eq!(only("RENDER_EXTERNAL_URL", "https://a.onrender.com").as_deref(), Some("https://a.onrender.com"));
        assert_eq!(only("FLY_APP_NAME", "acme").as_deref(), Some("https://acme.fly.dev"));
        assert_eq!(only("RAILWAY_PUBLIC_DOMAIN", "acme.up.railway.app").as_deref(), Some("https://acme.up.railway.app"));
        assert_eq!(only("FLY_APP_NAME", "  "), None);
    }
}
