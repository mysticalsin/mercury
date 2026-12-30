//! What an organization sets on this Mac, and the one rule for what may leave it.
//!
//! The settings come from a configuration profile. Only the file that root writes for it is read,
//! and it is read again every time, so a change applies at once.

use std::future::Future;
use std::io::{Cursor, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use workspace_core::privacy::load_privacy_settings;
use workspace_core::tenant::{EgressPolicy, TenantId};

/// Where the person's own setting is, for a refusal to say how to change it.
pub fn switch() -> &'static str {
    if on_server() {
        "the owner of this server can switch off On-device only under Settings, Models and keys"
    } else {
        "switch off On-device only under Settings, Models and keys"
    }
}

pub const FILE: &str = "/Library/Managed Preferences/dev.rain.mercury.plist";

const DAMAGED: &str = "Your organization's Mercury settings cannot be read, so Mercury uses the strictest \
                       settings. Ask your administrator.";

static SERVER: OnceLock<()> = OnceLock::new();

/// Switches on the floor of a server, once, at start. Nothing switches it off again, and no
/// workspace, profile or saved setting goes below it: no programs, no commands, no folders, no
/// Hover, no speech, no plan programs and no address inside a network.
pub fn server_floor() {
    SERVER.get_or_init(|| ());
}

/// Whether the floor of a server is on.
pub fn on_server() -> bool {
    SERVER.get().is_some()
}

/// Addresses inside the server's network that whoever started it named.
static NAMED: RwLock<Vec<url::Url>> = RwLock::new(Vec::new());

/// Lets the client of a server's models call one address inside its own network, such as the
/// company's own model. Only the start of the server comes here: nothing that is typed in the app
/// does, and nothing else a person can have the server call is let through by it. The addresses where
/// clouds hand out keys to their machines stay closed.
pub fn allow_inside(address: &str) -> Result<(), String> {
    let url = url::Url::parse(address).ok().filter(|url| matches!(url.scheme(), "http" | "https") && url.has_host());
    let url = url.ok_or_else(|| format!("{address} is not an address such as http://10.0.0.5:11434."))?;
    let keys = match url.host() {
        Some(url::Host::Ipv4(ip)) => crate::net::hands_out_keys(ip.into()),
        Some(url::Host::Ipv6(ip)) => crate::net::hands_out_keys(ip.into()),
        _ => false,
    };
    if keys {
        return Err(format!("{address} can hand out the keys of this machine, so Mercury never calls it."));
    }
    NAMED.write().unwrap_or_else(|held| held.into_inner()).push(url);
    Ok(())
}

/// Whether `url` is at an address that was named so. Only the path to a model asks this.
pub fn named_inside(url: &url::Url) -> bool {
    let named = NAMED.read().unwrap_or_else(|held| held.into_inner());
    on_server() && named.iter().any(|known| known.origin() == url.origin())
}

/// The same for the moment a name is looked up, when only the name is known.
pub fn host_named_inside(host: &str) -> bool {
    let named = NAMED.read().unwrap_or_else(|held| held.into_inner());
    on_server() && named.iter().any(|known| known.host_str() == Some(host))
}

#[cfg(debug_assertions)]
static PUBLIC_IN_TESTS: RwLock<Vec<url::Url>> = RwLock::new(Vec::new());

/// Lets a test on a server put a server of its own where a public one would stand. Release builds
/// have no such way in.
#[cfg(debug_assertions)]
pub fn stand_in_for_test(address: &str) {
    let url = url::Url::parse(address).expect("an address");
    PUBLIC_IN_TESTS.write().unwrap_or_else(|held| held.into_inner()).push(url);
}

/// Whether a test did so for `url`. Never in a release.
pub fn stands_in(url: &url::Url) -> bool {
    #[cfg(debug_assertions)]
    {
        let named = PUBLIC_IN_TESTS.read().unwrap_or_else(|held| held.into_inner());
        named.iter().any(|known| known.origin() == url.origin())
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = url;
        false
    }
}

/// Refuses `what` on a server, for a place that no organization's rule speaks about.
pub fn never_on_a_server(what: &str) -> Result<(), Refused> {
    if !on_server() {
        return Ok(());
    }
    Err(refused(format!("{what} is not available on a server."), None))
}

/// Whether `address` names this machine, or is written as an address inside a network. A name is
/// checked where it is looked up.
fn inside(address: &str) -> bool {
    let written = url::Url::parse(address).ok().and_then(|url| match url.host()? {
        url::Host::Ipv4(ip) => Some(std::net::IpAddr::from(ip)),
        url::Host::Ipv6(ip) => Some(ip.into()),
        url::Host::Domain(_) => None,
    });
    crate::approved::on_this_computer(address) || written.is_some_and(|ip| crate::net::is_blocked_ssrf_ip(ip, false))
}

/// The default is what Mercury does without a profile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Policy {
    pub on_device_only: bool,
    pub allowed_providers: Option<Vec<String>>,
    pub allowed_models: Option<Vec<String>>,
    pub allowed_apps: Option<Vec<String>>,
    pub no_custom_servers: bool,
    pub no_programs: bool,
    pub no_hover: bool,
    pub no_dictation: bool,
    pub no_commands: bool,
    pub allowed_folders: Option<Vec<PathBuf>>,
    pub enterprise_server: Option<String>,
    /// The file is there and cannot be used.
    pub damaged: bool,
}

/// Something that was not done, in words for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub message: String,
    /// The address the person can allow for this one request.
    pub ask: Option<String>,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// One request the person made in a window.
struct Hand {
    allowed: Option<String>,
    refused: Mutex<Vec<Refused>>,
}

tokio::task_local! {
    static HAND: Arc<Hand>;
}

/// Runs a request the person made. `allowed` is the address they said yes to. Also returns what was
/// refused on the way. Background work and tasks started from `work` are never "by hand".
pub async fn by_hand<F: Future>(allowed: Option<String>, work: F) -> (F::Output, Vec<Refused>) {
    let hand = Arc::new(Hand {
        allowed,
        refused: Mutex::default(),
    });
    let done = HAND.scope(hand.clone(), work).await;
    let refused = std::mem::take(&mut *hand.refused.lock().unwrap_or_else(|held| held.into_inner()));
    (done, refused)
}

fn refused(message: impl Into<String>, ask: Option<&str>) -> Refused {
    let refused = Refused {
        message: message.into(),
        ask: ask.map(str::to_owned),
    };
    let _ = HAND.try_with(|hand| {
        hand.refused
            .lock()
            .unwrap_or_else(|held| held.into_inner())
            .push(refused.clone())
    });
    refused
}

/// The request the person made, to take along to a thread that blocks. Without it a yes given with
/// the request is not seen there, and a question asked there never reaches the person.
pub struct Carried(Option<Arc<Hand>>);

pub fn carry() -> Carried {
    Carried(HAND.try_with(Arc::clone).ok())
}

impl Carried {
    pub fn during<T>(self, work: impl FnOnce() -> T) -> T {
        match self.0 {
            Some(hand) => HAND.sync_scope(hand, work),
            None => work(),
        }
    }
}

/// Passes when the person said yes to exactly `address` for this request, and asks them otherwise.
pub fn confirmed(address: &str, question: &str) -> Result<(), Refused> {
    let yes = HAND
        .try_with(|hand| hand.allowed.as_deref() == Some(address))
        .unwrap_or(false);
    if yes {
        Ok(())
    } else {
        Err(refused(question, Some(address)))
    }
}

/// Whether an owner cut these notes off from every other computer: Air-Gapped, under Mercury mind,
/// Enterprise. A tenant's own notes follow their tenant. All others follow the main folder.
pub fn cut_off(vault: Option<&Path>) -> bool {
    let policy = match vault.and_then(TenantId::of_notes) {
        Some(tenant) => crate::net::active_egress_policy_for_tenant(tenant.as_str()),
        None => crate::net::active_default_egress_policy(),
    };
    policy == EgressPolicy::AirGapped
}

/// What holds on-device only on, so that no yes of a person opens it. In words for a refusal.
pub struct Held {
    pub why: &'static str,
    pub who_can_change_it: &'static str,
}

/// `None` while on-device only is the person's own setting.
pub fn held(vault: Option<&Path>) -> Option<Held> {
    if Policy::set_for(vault).on_device_only {
        return Some(Held {
            why: "Set by your organization: on-device only.",
            who_can_change_it: "Only your administrator can change this.",
        });
    }
    cut_off(vault).then_some(Held {
        why: "Air-Gapped is on.",
        who_can_change_it: "An owner can switch it off under Mercury mind, Enterprise.",
    })
}

/// Whether nothing may leave this computer: the organization or an owner says so, or the person's
/// own setting for this vault does.
pub fn on_device_only(vault: Option<&Path>) -> bool {
    Policy::current(vault).on_device_only
        || vault.is_some_and(|root| load_privacy_settings(root).model_mode != "cloud_enabled")
}

/// The one rule for a request to `address`. Every path out of this computer asks here or reads
/// [`on_device_only`]. `by_hand` is for what a person starts by hand: with their own setting on,
/// they are asked once for exactly this address. What is [`held`] has no exception.
pub fn outbound(vault: Option<&Path>, address: &str, by_hand: bool) -> Result<(), Refused> {
    let question = format!("On-device only is on. This would contact {address}. Allow it this once?");
    rule(vault, address, by_hand.then_some(question.as_str()))
}

/// [`outbound`] by hand, for a request whose question has to say more than the address.
pub fn outbound_by_hand(vault: Option<&Path>, address: &str, question: &str) -> Result<(), Refused> {
    rule(vault, address, Some(question))
}

/// [`outbound`] by hand for a download. Publishers hand their files out from other servers, and one
/// yes covers the way there.
pub fn download(vault: Option<&Path>, address: &str) -> Result<(), Refused> {
    let question = format!(
        "On-device only is on. This would download from {address}. The file may come from the publisher's \
         delivery servers. Allow it this once?"
    );
    outbound_by_hand(vault, address, &question)
}

/// `question` is what a person who is there is asked. `None` when nobody started this by hand.
fn rule(vault: Option<&Path>, address: &str, question: Option<&str>) -> Result<(), Refused> {
    if url::Url::parse(address).is_ok_and(|url| stands_in(&url)) {
        return Ok(());
    }
    if on_server() && inside(address) {
        return Err(refused("A server calls no address inside its own network.", None));
    }
    if crate::approved::on_this_computer(address) || !on_device_only(vault) {
        return Ok(());
    }
    let url = url::Url::parse(address).ok();
    let host = url.as_ref().and_then(url::Url::host_str).unwrap_or("another computer");
    if Policy::current(vault).damaged {
        return Err(refused(DAMAGED, None));
    }
    if let Some(held) = held(vault) {
        return Err(refused(format!("{} Nothing was sent to {host}. {}", held.why, held.who_can_change_it), None));
    }
    if let Some(question) = question.filter(|_| HAND.try_with(|_| ()).is_ok()) {
        return confirmed(address, question);
    }
    Err(refused(
        format!("On-device only is on, so nothing was sent to {host}. To allow it, {}.", switch()),
        None,
    ))
}

#[cfg(debug_assertions)]
static FOR_TESTS: Mutex<Vec<(PathBuf, Policy)>> = Mutex::new(Vec::new());

fn real(path: &Path) -> PathBuf {
    let known = path
        .ancestors()
        .find_map(|known| Some(known.canonicalize().ok()?.join(path.strip_prefix(known).ok()?)));
    known.unwrap_or_else(|| path.into())
}

/// Lets a test set the policy for one vault. Release builds have no such way in.
#[cfg(debug_assertions)]
pub fn set_for_test(vault: &Path, policy: Policy) {
    let mut all = FOR_TESTS.lock().unwrap_or_else(|held| held.into_inner());
    all.retain(|(known, _)| *known != real(vault));
    all.push((real(vault), policy));
}

impl Policy {
    /// The policy in force now, never below the floor of a server or an owner's air gap.
    pub fn current(vault: Option<&Path>) -> Self {
        let mut policy = Self::set_for(vault);
        policy.on_device_only |= cut_off(vault);
        if on_server() {
            policy.no_programs = true;
            policy.no_commands = true;
            policy.no_hover = true;
            policy.no_dictation = true;
            policy.allowed_folders = Some(Vec::new());
        }
        policy
    }

    /// What the organization's profile says.
    fn set_for(vault: Option<&Path>) -> Self {
        #[cfg(debug_assertions)]
        if let Some(vault) = vault {
            let all = FOR_TESTS.lock().unwrap_or_else(|held| held.into_inner());
            if let Some((_, policy)) = all.iter().find(|(known, _)| *known == real(vault)) {
                return policy.clone();
            }
        }
        let _ = vault;
        Self::read(Path::new(FILE), 0)
    }

    /// Everything off.
    pub fn strictest() -> Self {
        Self {
            on_device_only: true,
            allowed_providers: Some(Vec::new()),
            allowed_models: Some(Vec::new()),
            allowed_apps: Some(Vec::new()),
            no_custom_servers: true,
            no_programs: true,
            no_hover: true,
            no_dictation: true,
            no_commands: true,
            allowed_folders: Some(Vec::new()),
            enterprise_server: None,
            damaged: true,
        }
    }

    /// Only a plain file of `owner` that nobody else can write counts.
    fn read(path: &Path, owner: u32) -> Self {
        match std::fs::symlink_metadata(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => Self::default(),
            Ok(found) if found.is_file() && protected(&found, owner) => std::fs::read(path)
                .ok()
                .and_then(|bytes| Self::parse(&bytes))
                .unwrap_or_else(Self::strictest),
            _ => Self::strictest(),
        }
    }

    /// `None` when the file or one of the known keys has the wrong form. Other keys are left alone:
    /// a profile adds its own.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let value = plist::Value::from_reader(Cursor::new(bytes)).ok()?;
        let mut policy = Self::default();
        for (key, value) in value.as_dictionary()? {
            let list = || -> Option<Vec<String>> {
                value
                    .as_array()?
                    .iter()
                    .map(|item| item.as_string().map(str::to_owned))
                    .collect()
            };
            let off = || value.as_boolean().map(|allowed| !allowed);
            match key.as_str() {
                "onDeviceOnly" => policy.on_device_only = value.as_boolean()?,
                "allowedProviders" => policy.allowed_providers = Some(list()?),
                "allowedModels" => policy.allowed_models = Some(list()?),
                "allowedApps" => policy.allowed_apps = Some(list()?),
                "allowCustomServers" => policy.no_custom_servers = off()?,
                "allowPrograms" => policy.no_programs = off()?,
                "allowHover" => policy.no_hover = off()?,
                "allowDictation" => policy.no_dictation = off()?,
                "allowCommands" => policy.no_commands = off()?,
                "allowedFolders" => {
                    let folders: Vec<PathBuf> = list()?.into_iter().map(PathBuf::from).collect();
                    if !folders.iter().all(|folder| folder.is_absolute()) {
                        return None;
                    }
                    policy.allowed_folders = Some(folders);
                }
                "enterpriseServer" => {
                    let address = value.as_string()?;
                    if !address.starts_with("https://") {
                        return None;
                    }
                    policy.enterprise_server = Some(address.to_owned());
                }
                _ => {}
            }
        }
        Some(policy)
    }

    fn allow(&self, allowed: bool, what: &str) -> Result<(), Refused> {
        if allowed {
            Ok(())
        } else if self.damaged {
            Err(refused(DAMAGED, None))
        } else {
            Err(refused(
                format!("Set by your organization: {what} is not allowed on this Mac."),
                None,
            ))
        }
    }

    fn listed(list: &Option<Vec<String>>, names: &[&str]) -> bool {
        let same = |known: &String| names.iter().any(|name| known.eq_ignore_ascii_case(name));
        list.as_ref().is_none_or(|list| list.iter().any(same))
    }

    /// `id` is the kind of provider, such as `ollama` or `openai`.
    pub fn provider(&self, id: &str) -> Result<(), Refused> {
        self.allow(
            Self::listed(&self.allowed_providers, &[id]),
            &format!("the model provider {id}"),
        )
    }

    pub fn any_address(&self) -> bool {
        Self::listed(&self.allowed_providers, &["custom"])
    }

    /// A list of providers also says where words may go: to the usual address of a listed kind, or
    /// to this computer for a local one. `custom` on the list allows any other place.
    pub fn destination(&self, id: &str, usual: bool) -> Result<(), Refused> {
        self.allow(
            usual || self.any_address(),
            &format!("the model provider {id} at another address, or a cloud model through it,"),
        )
    }

    pub fn model(&self, name: &str) -> Result<(), Refused> {
        self.allow(
            Self::listed(&self.allowed_models, &[name]),
            &format!("the model {name}"),
        )
    }

    /// Any of `names` may be the one on the list.
    pub fn app(&self, names: &[&str]) -> Result<(), Refused> {
        let name = names.first().copied().unwrap_or_default();
        self.allow(Self::listed(&self.allowed_apps, names), &format!("the app {name}"))
    }

    pub fn custom_server(&self) -> Result<(), Refused> {
        self.allow(!self.no_custom_servers, "adding or using your own servers")
    }

    pub fn program(&self) -> Result<(), Refused> {
        never_on_a_server("Running programs")?;
        self.allow(!self.no_programs, "running connected programs")
    }

    pub fn hover(&self) -> Result<(), Refused> {
        never_on_a_server("Hover")?;
        self.allow(!self.no_hover, "Hover")
    }

    pub fn dictation(&self) -> Result<(), Refused> {
        never_on_a_server("Dictation and recording")?;
        self.allow(!self.no_dictation, "dictation and recording")
    }

    pub fn command(&self) -> Result<(), Refused> {
        never_on_a_server("Running commands")?;
        self.allow(!self.no_commands, "running commands")
    }

    /// `path` is one of the allowed folders or inside one.
    pub fn folder(&self, path: &Path) -> Result<(), Refused> {
        never_on_a_server("A folder of this computer")?;
        let path = real(path);
        let inside = |folders: &Vec<PathBuf>| folders.iter().any(|folder| path.starts_with(real(folder)));
        self.allow(self.allowed_folders.as_ref().is_none_or(inside), "this folder")
    }

    /// Whether this server may be the company server. Both are compared without a final `/`.
    pub fn company_server(&self, address: &str) -> Result<(), Refused> {
        let plain = |address: &str| {
            url::Url::parse(address)
                .ok()
                .map(|url| url.as_str().trim_end_matches('/').to_owned())
        };
        let same = |set: &String| {
            let set = plain(set).map(|set| {
                if set.matches('/').count() == 2 {
                    format!("{set}/bridge")
                } else {
                    set
                }
            });
            set.is_some() && set == plain(address)
        };
        let allowed = !self.damaged && self.enterprise_server.as_ref().is_none_or(same);
        self.allow(allowed, "this company server")
    }
}

#[cfg(unix)]
fn protected(found: &std::fs::Metadata, owner: u32) -> bool {
    use std::os::unix::fs::MetadataExt;
    found.uid() == owner && found.mode() & 0o022 == 0
}

#[cfg(not(unix))]
fn protected(_: &std::fs::Metadata, _: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(keys: &str) -> String {
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>{keys}</dict></plist>")
    }

    fn parsed(keys: &str) -> Policy {
        Policy::parse(profile(keys).as_bytes()).expect(keys)
    }

    #[test]
    fn each_key_changes_only_its_own_rule() {
        let none = Policy::default();
        assert_eq!(parsed(""), none);
        assert_eq!(parsed("<key>PayloadUUID</key><string>x</string>"), none);
        let list = |key: &str| format!("<key>{key}</key><array><string>one</string></array>");
        let off = |key: &str| format!("<key>{key}</key><false/>");
        let one = || Some(vec!["one".to_string()]);
        let cases = [
            (
                "<key>onDeviceOnly</key><true/>".to_string(),
                Policy {
                    on_device_only: true,
                    ..none.clone()
                },
            ),
            (
                list("allowedProviders"),
                Policy {
                    allowed_providers: one(),
                    ..none.clone()
                },
            ),
            (
                list("allowedModels"),
                Policy {
                    allowed_models: one(),
                    ..none.clone()
                },
            ),
            (
                list("allowedApps"),
                Policy {
                    allowed_apps: one(),
                    ..none.clone()
                },
            ),
            (
                off("allowCustomServers"),
                Policy {
                    no_custom_servers: true,
                    ..none.clone()
                },
            ),
            (
                off("allowPrograms"),
                Policy {
                    no_programs: true,
                    ..none.clone()
                },
            ),
            (
                off("allowHover"),
                Policy {
                    no_hover: true,
                    ..none.clone()
                },
            ),
            (
                off("allowDictation"),
                Policy {
                    no_dictation: true,
                    ..none.clone()
                },
            ),
            (
                off("allowCommands"),
                Policy {
                    no_commands: true,
                    ..none.clone()
                },
            ),
            (
                "<key>allowedFolders</key><array><string>/Users/Shared/work</string></array>".to_string(),
                Policy {
                    allowed_folders: Some(vec!["/Users/Shared/work".into()]),
                    ..none.clone()
                },
            ),
            (
                "<key>enterpriseServer</key><string>https://brain.example/bridge</string>".to_string(),
                Policy {
                    enterprise_server: Some("https://brain.example/bridge".into()),
                    ..none.clone()
                },
            ),
        ];
        for (keys, wanted) in cases {
            assert_eq!(parsed(&keys), wanted, "{keys}");
        }
    }

    #[test]
    fn each_rule_refuses_what_it_says() {
        let strict = Policy::strictest();
        for refused in [
            strict.provider("ollama"),
            strict.model("qwen3"),
            strict.app(&["Linear"]),
            strict.custom_server(),
            strict.program(),
            strict.hover(),
            strict.dictation(),
            strict.command(),
            strict.folder(Path::new("/tmp")),
            strict.company_server("https://brain.example/bridge"),
        ] {
            assert!(refused.unwrap_err().message.contains("strictest"));
        }
        let listed = Policy {
            allowed_providers: Some(vec!["Ollama".into()]),
            ..Policy::default()
        };
        assert!(listed.provider("ollama").is_ok() && listed.provider("openai").is_err());
        let folders = Policy {
            allowed_folders: Some(vec!["/srv/work".into()]),
            ..Policy::default()
        };
        assert!(folders.folder(Path::new("/srv/work/a")).is_ok() && folders.folder(Path::new("/srv/works")).is_err());
        let server = Policy {
            enterprise_server: Some("https://brain.example".into()),
            ..Policy::default()
        };
        assert!(server.company_server("https://brain.example/bridge").is_ok());
        assert!(server.company_server("https://other.example/bridge").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_damaged_or_writable_file_means_the_strictest_settings() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("policy.plist");
        std::fs::write(&path, profile("<key>allowHover</key><false/>")).unwrap();
        let mode = |mode: u32| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        mode(0o644);
        let me = std::fs::metadata(&path).unwrap().uid();
        assert!(Policy::read(&path, me).no_hover);
        assert_eq!(Policy::read(&dir.path().join("none"), me), Policy::default());
        assert_eq!(
            Policy::read(&path, me + 1),
            Policy::strictest(),
            "owned by someone else"
        );
        mode(0o666);
        assert_eq!(Policy::read(&path, me), Policy::strictest(), "anyone can write it");
        mode(0o644);
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert_eq!(Policy::read(&link, me), Policy::strictest(), "a link");
        for damaged in ["{", "", &profile("<key>allowHover</key><string>no</string>")] {
            std::fs::write(&path, damaged).unwrap();
            assert_eq!(Policy::read(&path, me), Policy::strictest(), "{damaged}");
        }
    }

    #[tokio::test]
    async fn on_device_only_lets_a_person_allow_one_address_and_nothing_else() {
        let vault = tempfile::tempdir().unwrap();
        let root = Some(vault.path());
        let page = "https://example.com/a";
        assert!(outbound(root, "http://127.0.0.1:1/x", false).is_ok());
        assert!(outbound(root, page, false).unwrap_err().ask.is_none());
        assert!(
            outbound(root, page, true).unwrap_err().ask.is_none(),
            "nobody is there to ask"
        );
        let (asked, noted) = by_hand(None, async { outbound(root, page, true) }).await;
        assert_eq!((asked.unwrap_err().ask.as_deref(), noted.len()), (Some(page), 1));
        let (given, _) = by_hand(Some(page.into()), async {
            (
                outbound(root, page, true),
                outbound(root, "https://example.com/b", true),
                outbound(root, page, false),
            )
        })
        .await;
        assert!(given.0.is_ok() && given.1.is_err() && given.2.is_err());
        set_for_test(
            vault.path(),
            Policy {
                on_device_only: true,
                ..Policy::default()
            },
        );
        let (forced, _) = by_hand(Some(page.into()), async { outbound(root, page, true) }).await;
        assert!(forced.unwrap_err().message.contains("organization"));
    }

    /// The notes of `tenant` in `base`, with cloud models allowed there and on this computer.
    fn notes_with_cloud_models(base: &Path, tenant: &str) -> PathBuf {
        use workspace_core::privacy::{PrivacySettings, remember_cloud_yes, save_privacy_settings};
        let root = base.join("tenants").join(tenant);
        std::fs::create_dir_all(&root).unwrap();
        let allowed = PrivacySettings {
            model_mode: "cloud_enabled".into(),
            ..Default::default()
        };
        save_privacy_settings(&root, allowed).unwrap();
        remember_cloud_yes(&root, true).unwrap();
        root
    }

    #[tokio::test]
    async fn an_air_gap_lets_nothing_out_for_its_own_tenant_and_asks_nobody() {
        use workspace_core::tenant::EgressPolicy;
        let base = tempfile::tempdir().unwrap();
        let [gap, open] = ["tnt_gap", "tnt_open"].map(|tenant| notes_with_cloud_models(base.path(), tenant));
        let page = "https://example.com/a";
        assert!(outbound(Some(&gap), page, false).is_ok(), "nothing is cut off yet");

        crate::net::set_tenant_egress_policy("tnt_gap", EgressPolicy::AirGapped);
        assert!(on_device_only(Some(&gap)));
        let (by_a_person, _) = by_hand(Some(page.into()), async { outbound(Some(&gap), page, true) }).await;
        for refused in [outbound(Some(&gap), page, false).unwrap_err(), by_a_person.unwrap_err()] {
            assert_eq!(refused.ask, None, "nobody can say yes to this");
            assert!(refused.message.contains("Air-Gapped"), "{refused}");
        }
        assert!(outbound(Some(&gap), "http://127.0.0.1:11434", false).is_ok(), "a model on this computer stays");
        assert!(!on_device_only(Some(&open)) && outbound(Some(&open), page, false).is_ok());

        crate::net::set_tenant_egress_policy("tnt_gap", EgressPolicy::LocalLoopback);
        assert!(outbound(Some(&gap), page, false).is_ok(), "the owner lifted it");
    }
}
