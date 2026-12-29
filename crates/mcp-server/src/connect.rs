//! Adds Mercury to the settings of assistants on this computer. Everything else in those
//! files stays as it is, a copy is kept, and a file Mercury cannot read is left alone.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use toml_edit::{DocumentMut, Item, Table, value};
use workspace_core::{WorkspaceVault, write_private};

use crate::TOKEN_VARIABLE;
use crate::clients::{self, Client, Rights};

const ENTRY: &str = "mercury";
/// The name earlier versions used.
const OLD_ENTRY: &str = "rain-local-brain";

struct App {
    id: &'static str,
    name: &'static str,
    /// Its settings file, below the home folder.
    file: &'static str,
    /// There when the app is installed or has been used.
    signs: &'static [&'static str],
    after: &'static str,
}

const APPS: &[App] = &[
    App {
        id: "claude-desktop",
        name: "Claude Desktop",
        file: if cfg!(target_os = "macos") { "Library/Application Support/Claude/claude_desktop_config.json" } else { ".config/Claude/claude_desktop_config.json" },
        signs: &["Library/Application Support/Claude", ".config/Claude"],
        after: "Quit and open Claude Desktop again.",
    },
    App { id: "claude-code", name: "Claude Code", file: ".claude.json", signs: &[".claude.json", ".claude"], after: "Start a new Claude Code session." },
    App { id: "cursor", name: "Cursor", file: ".cursor/mcp.json", signs: &[".cursor"], after: "Open Cursor again." },
    App { id: "windsurf", name: "Windsurf", file: ".codeium/windsurf/mcp_config.json", signs: &[".codeium/windsurf"], after: "Refresh the server list in Windsurf." },
    App { id: "codex", name: "Codex", file: ".codex/config.toml", signs: &[".codex"], after: "Start a new Codex session." },
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientStatus {
    pub id: String,
    pub name: String,
    pub transport: String, // stdio | http
    pub config_path: Option<String>,
    pub detected: bool,
    pub installed: bool,
    /// It is set up for another copy of Mercury, another vault or without access.
    pub needs_update: bool,
    pub one_click_supported: bool,
    /// The settings file cannot be read, and why.
    pub problem: Option<String>,
    pub cli_command: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallReport {
    pub ok: bool,
    pub client_id: String,
    pub config_path: String,
    pub backup_path: Option<String>,
    pub message: String,
}

/// The settings of one assistant, in either format.
enum Settings {
    Json(Map<String, Value>),
    Toml(DocumentMut),
}

/// How an assistant starts Mercury.
#[derive(Debug, PartialEq)]
struct Entry {
    command: String,
    args: Vec<String>,
    token: Option<String>,
}

impl Settings {
    fn read(path: &Path) -> Result<(Self, Option<String>), String> {
        let is_toml = path.extension().is_some_and(|e| e == "toml");
        let raw = match fs::read_to_string(path) {
            Ok(raw) => Some(raw),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("{} could not be read: {e}", path.display())),
        };
        let text = raw.as_deref().unwrap_or_default().trim_start_matches('\u{feff}');
        let damaged = |why: String| format!("{} is not valid, so Mercury left it as it is. Correct it first: {why}", path.display());
        let settings = if is_toml {
            Self::Toml(text.parse().map_err(|e| damaged(format!("{e}")))?)
        } else if text.trim().is_empty() {
            Self::Json(Map::new())
        } else {
            let object = serde_json::from_str::<Value>(text).map_err(|e| damaged(e.to_string()))?;
            let Value::Object(object) = object else { return Err(damaged("it does not hold an object.".into())) };
            if object.get("mcpServers").is_some_and(|s| !s.is_object()) {
                return Err(damaged("mcpServers is not an object.".into()));
            }
            Self::Json(object)
        };
        if let Self::Toml(doc) = &settings
            && doc.get("mcp_servers").is_some_and(|s| !s.is_table_like())
        {
            return Err(damaged("mcp_servers is not a table.".into()));
        }
        Ok((settings, raw))
    }

    fn entry(&self, name: &str) -> Option<Entry> {
        match self {
            Self::Json(root) => {
                let entry = root.get("mcpServers")?.get(name)?;
                let args = entry["args"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect());
                Some(Entry { command: entry["command"].as_str()?.into(), args: args.unwrap_or_default(), token: entry["env"][TOKEN_VARIABLE].as_str().map(str::to_string) })
            }
            Self::Toml(doc) => {
                let entry = doc.get("mcp_servers")?.get(name)?;
                let args = entry.get("args").and_then(Item::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect());
                let token = entry.get("env").and_then(|e| e.get(TOKEN_VARIABLE)).and_then(Item::as_str).map(str::to_string);
                Some(Entry { command: entry.get("command")?.as_str()?.into(), args: args.unwrap_or_default(), token })
            }
        }
    }

    fn set(&mut self, entry: &Entry) {
        self.remove();
        match self {
            Self::Json(root) => {
                root.entry("mcpServers").or_insert_with(|| json!({}))[ENTRY] = json_entry(entry);
            }
            Self::Toml(doc) => {
                let servers = doc.entry("mcp_servers").or_insert_with(|| {
                    let mut servers = Table::new();
                    servers.set_implicit(true);
                    Item::Table(servers)
                });
                let mut table = Table::new();
                table["command"] = value(&entry.command);
                table["args"] = value(entry.args.iter().map(String::as_str).collect::<toml_edit::Array>());
                let mut env = Table::new();
                env[TOKEN_VARIABLE] = value(entry.token.as_deref().unwrap_or_default());
                table["env"] = Item::Table(env);
                servers[ENTRY] = Item::Table(table);
            }
        }
    }

    fn remove(&mut self) -> bool {
        let mut found = false;
        for name in [ENTRY, OLD_ENTRY] {
            found |= match self {
                Self::Json(root) => root.get_mut("mcpServers").and_then(Value::as_object_mut).is_some_and(|s| s.shift_remove(name).is_some()),
                Self::Toml(doc) => doc.get_mut("mcp_servers").and_then(Item::as_table_like_mut).is_some_and(|s| s.remove(name).is_some()),
            };
        }
        found
    }

    fn text(&self) -> String {
        match self {
            Self::Json(root) => format!("{}\n", serde_json::to_string_pretty(root).expect("plain JSON")),
            Self::Toml(doc) => doc.to_string(),
        }
    }

    /// Keeps a copy of the old file, then replaces it.
    fn write(&self, path: &Path, old: Option<&str>) -> Result<Option<PathBuf>, String> {
        // The file may be a link into a folder of dotfiles. The link must stay.
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if fs::read_to_string(&path).ok().as_deref() != old {
            return Err(format!("{} was changed by another program just now. Try again.", path.display()));
        }
        let failed = |e: &dyn std::fmt::Display| format!("{} could not be changed: {e}", path.display());
        let backup = match old {
            Some(_) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let copy = path.with_file_name(format!("{name}.before-mercury-{}", Local::now().format("%Y%m%d-%H%M%S%3f")));
                fs::copy(&path, &copy).map_err(|e| failed(&e))?;
                Some(copy)
            }
            None => None,
        };
        write_private(&path, self.text().as_bytes()).map_err(|e| failed(&e))?;
        Ok(backup)
    }
}

fn json_entry(entry: &Entry) -> Value {
    json!({ "type": "stdio", "command": entry.command, "args": entry.args, "env": { TOKEN_VARIABLE: entry.token } })
}

fn start(vault: &str) -> Vec<String> {
    vec!["mcp".into(), "--vault".into(), vault.into()]
}

fn app(id: &str) -> Result<&'static App, String> {
    APPS.iter().find(|a| a.id == id).ok_or_else(|| format!("Mercury cannot set up \"{id}\" by itself. Create access for another assistant and paste its settings."))
}

fn home() -> Result<PathBuf, String> {
    directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf()).ok_or_else(|| "The home folder was not found.".into())
}

/// Every assistant Mercury knows, and the general way in over HTTP.
pub fn detect_clients(binary_path: &str, vault_path: &str, http_url: &str) -> Vec<ClientStatus> {
    let vault = WorkspaceVault::open_or_init(vault_path, "Mercury").ok();
    let mut out = home().map(|home| detect_in(&home, vault.as_ref(), binary_path, vault_path)).unwrap_or_default();
    out.push(ClientStatus {
        id: "universal-http".into(),
        name: "Another assistant".into(),
        transport: "http".into(),
        config_path: None,
        detected: true,
        installed: vault.and_then(|v| clients::list(&v).ok()).is_some_and(|c| c.iter().any(|c| c.kind == "other")),
        needs_update: false,
        one_click_supported: false,
        problem: None,
        cli_command: format!("{http_url}/mcp"),
    });
    out
}

fn detect_in(home: &Path, vault: Option<&WorkspaceVault>, binary: &str, vault_path: &str) -> Vec<ClientStatus> {
    let status = |app: &App| {
        let path = home.join(app.file);
        let read = Settings::read(&path);
        let (entry, old) = read.as_ref().map_or((None, None), |(s, _)| (s.entry(ENTRY), s.entry(OLD_ENTRY)));
        let known = |token: &str| vault.is_some_and(|v| clients::find(v, token).is_some());
        let current = entry.as_ref().is_some_and(|e| e.command == binary && e.args == start(vault_path) && e.token.as_deref().is_some_and(known));
        ClientStatus {
            id: app.id.into(),
            name: app.name.into(),
            transport: "stdio".into(),
            config_path: Some(path.display().to_string()),
            detected: app.signs.iter().any(|sign| home.join(sign).exists()),
            installed: entry.is_some() || old.is_some(),
            needs_update: (entry.is_some() || old.is_some()) && !current,
            one_click_supported: true,
            problem: read.err(),
            cli_command: format!("\"{binary}\" connect {} --vault \"{vault_path}\"", app.id),
        }
    };
    APPS.iter().map(status).collect()
}

/// Lets an assistant in and writes its settings. `custom_path` replaces the usual file.
pub fn install_client_config(client_id: &str, binary_path: &str, vault_path: &str, custom_path: Option<&Path>) -> Result<InstallReport, String> {
    let app = app(client_id)?;
    let path = match custom_path {
        Some(path) => path.to_path_buf(),
        None => {
            let home = home()?;
            if !app.signs.iter().any(|sign| home.join(sign).exists()) {
                return Err(format!("{} was not found on this computer. Open it once, then try again.", app.name));
            }
            home.join(app.file)
        }
    };
    let vault = WorkspaceVault::open_or_init(vault_path, "Mercury").map_err(|e| e.to_string())?;
    let (mut settings, old) = Settings::read(&path)?;
    let earlier = settings.entry(ENTRY).and_then(|e| clients::find(&vault, &e.token?));
    // Setting it up again keeps the rights a person chose.
    let rights = earlier.as_ref().map_or_else(|| Rights::notes(Default::default()), |c| Rights { access: c.access, notes: c.notes, brain: c.brain.clone(), rooms: c.rooms.clone(), only: c.only.clone(), ends: c.ends.clone().filter(|ends| clients::ahead(ends)) });
    let (client, token) = clients::issue_with(&vault, app.id, app.name, rights, earlier.as_ref().map(|c| c.id.as_str()))?;
    settings.set(&Entry { command: binary_path.into(), args: start(vault_path), token: Some(token) });
    let backup = settings.write(&path, old.as_deref()).inspect_err(|_| drop(clients::revoke(&vault, &client.id)))?;
    if let Some(earlier) = earlier {
        clients::revoke(&vault, &earlier.id)?;
    }
    Ok(InstallReport {
        ok: true,
        client_id: client_id.into(),
        config_path: path.display().to_string(),
        backup_path: backup.map(|b| b.display().to_string()),
        message: format!("{} can now use Mercury. {}", app.name, app.after),
    })
}

/// Takes Mercury out of the settings again and ends the access.
pub fn remove_client_config(client_id: &str, vault_path: &str, custom_path: Option<&Path>) -> Result<InstallReport, String> {
    let app = app(client_id)?;
    let path = custom_path.map_or_else(|| home().map(|h| h.join(app.file)), |p| Ok(p.to_path_buf()))?;
    let vault = WorkspaceVault::open_or_init(vault_path, "Mercury").map_err(|e| e.to_string())?;
    let (mut settings, old) = Settings::read(&path)?;
    let token = settings.entry(ENTRY).and_then(|e| e.token);
    let backup = if settings.remove() { settings.write(&path, old.as_deref())? } else { None };
    if let Some(client) = token.and_then(|t| clients::find(&vault, &t)) {
        clients::revoke(&vault, &client.id)?;
    }
    Ok(InstallReport {
        ok: true,
        client_id: client_id.into(),
        config_path: path.display().to_string(),
        backup_path: backup.map(|b| b.display().to_string()),
        message: format!("{} can no longer use Mercury. {}", app.name, app.after),
    })
}

/// Settings to paste into an assistant Mercury cannot set up by itself. They hold the token,
/// which is shown only this once.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pasted {
    pub client: Client,
    pub token: String,
    pub http: String,
    pub stdio: String,
}

pub fn connect_other(vault: &WorkspaceVault, kind: &str, name: &str, rights: Rights, binary_path: &str, http_url: &str) -> Result<Pasted, String> {
    let (client, token) = clients::issue_with(vault, kind, name, rights, None)?;
    let show = |entry: Value| serde_json::to_string_pretty(&json!({ "mcpServers": { ENTRY: entry } })).expect("plain JSON");
    let entry = Entry { command: binary_path.into(), args: start(&vault.root().display().to_string()), token: Some(token.clone()) };
    Ok(Pasted {
        http: show(json!({ "type": "http", "url": format!("{http_url}/mcp"), "headers": { "Authorization": format!("Bearer {token}") } })),
        stdio: show(json_entry(&entry)),
        client,
        token,
    })
}

fn shell_quote(raw: &str) -> String {
    format!("'{}'", raw.replace('\'', "'\\''"))
}

/// Generates an opt-in, strictly read-only auto-context hook configuration snippet for supported
/// coding CLIs/IDEs (`claude-code`, `codex`, `cursor`, `windsurf`). Never mutates any file on disk.
pub fn context_hook_snippet(client: &str, binary_path: &str, vault_path: &str) -> Result<Value, String> {
    let bin = binary_path.trim();
    let vault = vault_path.trim();
    if bin.is_empty() || bin.chars().any(|c| c.is_control()) {
        return Err("binary_path must be a non-empty path without control characters.".into());
    }
    if vault.is_empty() || vault.chars().any(|c| c.is_control()) {
        return Err("vault_path must be a non-empty path without control characters.".into());
    }
    let normalized = client.trim().to_ascii_lowercase();
    let command = format!(
        "{} recall --vault {} --format xml --budget 2000 \"active decisions architecture\"",
        shell_quote(bin),
        shell_quote(vault),
    );
    let instructions = "Opt-in only: paste this read-only hook into your tool's settings to pull a local Mercury Hindsight context pack before a session. Locked notes are never included and nothing leaves this computer.";
    match normalized.as_str() {
        "claude-code" => Ok(json!({
            "client": "claude-code",
            "name": "Claude Code",
            "optInOnly": true,
            "readOnly": true,
            "configPath": "~/.claude/settings.json",
            "format": "json",
            "command": command,
            "instructions": instructions,
            "snippet": {
                "hooks": {
                    "SessionStart": [
                        {
                            "matcher": "*",
                            "hooks": [
                                {
                                    "type": "command",
                                    "command": command
                                }
                            ]
                        }
                    ]
                }
            }
        })),
        "codex" => {
            let toml_snippet = format!(
                "# Opt-in read-only Mercury Hindsight context command for Codex\n\
                 [mercury.context_hook]\n\
                 read_only = true\n\
                 command = {}\n",
                serde_json::to_string(&command).expect("valid string")
            );
            Ok(json!({
                "client": "codex",
                "name": "Codex",
                "optInOnly": true,
                "readOnly": true,
                "configPath": "~/.codex/config.toml",
                "format": "toml",
                "command": command,
                "instructions": instructions,
                "snippet": toml_snippet
            }))
        }
        "cursor" => Ok(json!({
            "client": "cursor",
            "name": "Cursor",
            "optInOnly": true,
            "readOnly": true,
            "configPath": ".cursor/hooks.json",
            "format": "json",
            "command": command,
            "instructions": instructions,
            "snippet": {
                "version": 1,
                "hooks": {
                    "beforeSubmitPrompt": [
                        {
                            "command": command
                        }
                    ]
                }
            }
        })),
        "windsurf" => Ok(json!({
            "client": "windsurf",
            "name": "Windsurf",
            "optInOnly": true,
            "readOnly": true,
            "configPath": "~/.codeium/windsurf/hooks.json",
            "format": "json",
            "command": command,
            "instructions": instructions,
            "snippet": {
                "hooks": {
                    "pre_user_prompt": [
                        {
                            "command": command
                        }
                    ]
                }
            }
        })),
        _ => Err(format!(
            "Unsupported hook client \"{client}\". Supported clients: claude-code, codex, cursor, windsurf."
        )),
    }
}

#[cfg(test)]
mod tests {
    use tempfile::{TempDir, tempdir};

    use super::*;
    use crate::clients::Access;

    const BIN: &str = "/Applications/Mercury.app/Contents/MacOS/mercury";

    struct Setup {
        dir: TempDir,
        vault: WorkspaceVault,
        root: String,
    }

    fn setup() -> Setup {
        let dir = tempdir().unwrap();
        let root = dir.path().join("My vault");
        let vault = WorkspaceVault::open_or_init(&root, "Test").unwrap();
        Setup { vault, root: root.display().to_string(), dir }
    }

    impl Setup {
        fn install(&self, app: &str, path: &Path) -> Result<InstallReport, String> {
            install_client_config(app, BIN, &self.root, Some(path))
        }

        fn copies(&self, folder: &Path) -> usize {
            fs::read_dir(folder).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().contains(".before-mercury-")).count()
        }
    }

    fn json_at(path: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn json_settings_keep_everything_else() {
        let s = setup();
        for app in ["claude-desktop", "claude-code", "cursor", "windsurf"] {
            let path = s.dir.path().join(app).join("settings.json");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let old = r#"{"zeta":1,"mcpServers":{"other":{"command":"echo","env":{"KEY":"k"}},"rain-local-brain":{"command":"/old","args":["mcp"]}},"alpha":{"big":12345678901234567890}}"#;
            fs::write(&path, old).unwrap();
            let report = s.install(app, &path).unwrap();
            assert_eq!(fs::read_to_string(report.backup_path.unwrap()).unwrap(), old);
            let now = json_at(&path);
            assert_eq!(now.as_object().unwrap().keys().collect::<Vec<_>>(), ["zeta", "mcpServers", "alpha"], "the order stays");
            assert_eq!(now["alpha"]["big"], 12345678901234567890u64);
            assert_eq!(now["mcpServers"]["other"], json!({ "command": "echo", "env": { "KEY": "k" } }));
            assert!(now["mcpServers"].get("rain-local-brain").is_none(), "the old entry is replaced");
            let entry = &now["mcpServers"]["mercury"];
            assert_eq!((&entry["type"], &entry["command"], &entry["args"]), (&json!("stdio"), &json!(BIN), &json!(["mcp", "--vault", s.root])));
            let client = clients::check(&s.vault, entry["env"][TOKEN_VARIABLE].as_str().unwrap()).unwrap();
            assert_eq!((client.kind.as_str(), client.access), (app, Access::Read), "a new key only reads");
        }
    }

    #[test]
    fn codex_settings_keep_comments_and_other_servers() {
        let s = setup();
        let path = s.dir.path().join("config.toml");
        let old = "# my settings\nmodel = \"x\" # fast\n\n[mcp_servers.docs]\ncommand = \"docs\"\n\n[profiles.work]\nmodel = \"y\"\n";
        fs::write(&path, old).unwrap();
        s.install("codex", &path).unwrap();
        let now = fs::read_to_string(&path).unwrap();
        for part in ["# my settings\nmodel = \"x\" # fast\n", "[mcp_servers.docs]\ncommand = \"docs\"\n", "[profiles.work]\nmodel = \"y\"\n", "[mcp_servers.mercury]\n", "[mcp_servers.mercury.env]\n"] {
            assert!(now.contains(part), "{part} in {now}");
        }
        let entry = Settings::read(&path).unwrap().0.entry(ENTRY).unwrap();
        assert_eq!((entry.command.as_str(), &entry.args), (BIN, &start(&s.root)));
        assert!(clients::check(&s.vault, &entry.token.unwrap()).is_some());
        remove_client_config("codex", &s.root, Some(&path)).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), old);
        assert!(clients::list(&s.vault).unwrap().is_empty());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_alone() {
        let s = setup();
        for (name, content) in [("a.json", "{ // comment\n}"), ("b.json", "[1]"), ("c.json", r#"{"mcpServers":[]}"#), ("d.toml", "model = "), ("e.toml", "mcp_servers = 1")] {
            let path = s.dir.path().join(name);
            fs::write(&path, content).unwrap();
            let error = s.install(if name.ends_with("toml") { "codex" } else { "cursor" }, &path).unwrap_err();
            assert!(error.contains("left it as it is"), "{error}");
            assert_eq!(fs::read_to_string(&path).unwrap(), content);
        }
        assert_eq!(s.copies(s.dir.path()), 0);
        assert!(clients::list(&s.vault).unwrap().is_empty(), "no access is left behind");
        assert!(s.install("notepad", Path::new("x")).unwrap_err().contains("by itself"));
    }

    #[test]
    fn a_new_file_is_private_and_setting_up_again_replaces_the_token() {
        let s = setup();
        let path = s.dir.path().join("new/mcp.json");
        assert_eq!(s.install("cursor", &path).unwrap().backup_path, None);
        let token = |path: &Path| json_at(path)["mcpServers"]["mercury"]["env"][TOKEN_VARIABLE].as_str().unwrap().to_string();
        let first = token(&path);
        let id = clients::list(&s.vault).unwrap()[0].id.clone();
        clients::set_access(&s.vault, &id, Access::Full).unwrap();
        s.install("cursor", &path).unwrap();
        s.install("cursor", &path).unwrap();
        assert!(clients::check(&s.vault, &first).is_none() && clients::check(&s.vault, &token(&path)).is_some());
        let all = clients::list(&s.vault).unwrap();
        assert_eq!((all.len(), all[0].access), (1, Access::Full), "the chosen rights stay");
        assert_eq!(s.copies(path.parent().unwrap()), 2, "each copy has its own name");
        let ends = (chrono::Utc::now() + chrono::Duration::days(7)).to_rfc3339();
        clients::set_rights(&s.vault, &all[0].id, clients::Rights { ends: Some(ends.clone()), ..clients::Rights::notes(Access::Full) }).unwrap();
        s.install("cursor", &path).unwrap();
        assert_eq!(clients::list(&s.vault).unwrap()[0].ends, Some(ends), "an end that lies ahead stays");
        remove_client_config("cursor", &s.root, Some(&path)).unwrap();
        assert_eq!(json_at(&path), json!({ "mcpServers": {} }));

        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&path), 0o600);
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            let link = s.dir.path().join("link.json");
            symlink(&path, &link).unwrap();
            s.install("cursor", &link).unwrap();
            assert!(fs::symlink_metadata(&link).unwrap().is_symlink() && !token(&path).is_empty());
            assert_eq!(mode(&path), 0o600);
        }
    }

    #[test]
    fn assistants_are_found_and_out_of_date_settings_are_noticed() {
        let s = setup();
        let home = s.dir.path().join("home");
        fs::create_dir_all(home.join(".cursor")).unwrap();
        fs::create_dir_all(home.join(".codex")).unwrap();
        let look = |binary: &str, app: &str| detect_in(&home, Some(&s.vault), binary, &s.root).into_iter().find(|c| c.id == app).unwrap();
        assert!(look(BIN, "cursor").detected && !look(BIN, "cursor").installed);
        assert!(!look(BIN, "claude-code").detected && !look(BIN, "claude-desktop").detected && !look(BIN, "windsurf").detected);
        for (app, file) in [("cursor", ".cursor/mcp.json"), ("codex", ".codex/config.toml")] {
            s.install(app, &home.join(file)).unwrap();
            assert!(clients::list(&s.vault).unwrap().iter().all(|c| c.last_used.is_none()), "looking is not using");
            let state = |binary| (look(binary, app).installed, look(binary, app).needs_update);
            assert_eq!((state(BIN), state("/moved/mercury")), ((true, false), (true, true)), "{app}");
        }
        let id = clients::list(&s.vault).unwrap().iter().find(|c| c.kind == "cursor").unwrap().id.clone();
        clients::revoke(&s.vault, &id).unwrap();
        assert!(look(BIN, "cursor").needs_update);
        fs::write(home.join(".cursor/mcp.json"), "{").unwrap();
        assert!(look(BIN, "cursor").problem.is_some());
    }

    #[test]
    fn other_assistants_get_settings_that_work() {
        let s = setup();
        let pasted = connect_other(&s.vault, "other", "My script", Rights::notes(Access::Read), BIN, "http://127.0.0.1:47200").unwrap();
        let http: Value = serde_json::from_str(&pasted.http).unwrap();
        assert_eq!(http["mcpServers"]["mercury"]["url"], "http://127.0.0.1:47200/mcp");
        let header = http["mcpServers"]["mercury"]["headers"]["Authorization"].as_str().unwrap().to_string();
        let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }).to_string();
        let reply = crate::handle_http(&s.vault, |name| (name == "authorization").then(|| header.clone()), list.as_bytes());
        assert_eq!(reply.body.unwrap()["result"]["tools"].as_array().unwrap().len(), 15);
        let stdio: Value = serde_json::from_str(&pasted.stdio).unwrap();
        assert_eq!(stdio["mcpServers"]["mercury"]["env"][TOKEN_VARIABLE], pasted.token);
    }
}
