//! A new vault: its folders, a manifest and one short note about using Mercury.

use std::path::Path;

use chrono::{SecondsFormat, Utc};
use uuid::Uuid;

use crate::files::away;
use crate::format::{FormatError, atomic_write};

pub const FOLDERS: [&str; 7] = ["Notes", "Tasks", "Meetings", "Orbs", "Skills", "Views", "Attachments"];

const WELCOME: &str = "Mercury keeps notes, tasks and meetings as plain Markdown files in this folder. Any editor can open them.

- Type a note's title between double square brackets to link to it.
- Search covers notes, tasks, meetings and skills.
- Lock a note to encrypt it with a passphrase. Nobody can recover a lost passphrase, including Mercury.
- Deleted items stay in the trash until you empty it.

You can delete this note.
";

/// Prepares `root` as a vault. A folder that already has a manifest is left alone, and one that
/// already holds something keeps its shape: it only gets the manifest, under `.noura`.
pub fn prepare_vault(root: &Path, name: &str) -> Result<bool, FormatError> {
    let manifest = root.join(".noura/workspace.yaml");
    if manifest.exists() || away(&manifest) {
        return Ok(false);
    }
    // Obsidian's own folder marks a folder of notes too, also while it holds none.
    let used = root.join(".obsidian").exists()
        || std::fs::read_dir(root).is_ok_and(|entries| entries.flatten().any(|entry| !entry.file_name().to_string_lossy().starts_with('.')));
    if !used {
        for folder in FOLDERS {
            std::fs::create_dir_all(root.join(folder))?;
        }
    }
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let text = |s: &str| serde_json::Value::from(s).to_string();
    if !used {
        let note = format!(
            "---\nid: \"note_welcome\"\ntype: \"note\"\ntitle: \"Welcome to Mercury\"\nfolder: \"Notes\"\ncategory: \"note\"\ntags: []\ncreated: \"{now}\"\nupdated: \"{now}\"\n---\n\n{WELCOME}"
        );
        atomic_write(&root.join("Notes/Welcome to Mercury.md"), note.as_bytes())?;
    }
    // The manifest is written last, so an interrupted start is finished next time.
    let id = format!("vault_{}", Uuid::new_v4().simple());
    let yaml = format!("id: \"{id}\"\nname: {}\nformat_version: 1\ncreated: \"{now}\"\nupdated: \"{now}\"\nenabled_plugins: []\nignore: []\n", text(name.trim()));
    atomic_write(&manifest, yaml.as_bytes())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use crate::WorkspaceVault;

    #[test]
    fn a_new_vault_has_one_note_and_nothing_invented() {
        let dir = tempfile::tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "My \"own\" vault").unwrap();
        let seen = vault.overview(true);
        assert_eq!(seen.notes.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["Welcome to Mercury"]);
        assert!(seen.tasks.is_empty() && seen.meetings.is_empty() && seen.orbs.is_empty());
        assert!(seen.skills.is_empty() && seen.saved_views.is_empty() && seen.runs.is_empty());
        assert_eq!(seen.manifest.name, "My \"own\" vault");

        // A person who deletes the note does not get it back.
        vault.delete_note(&seen.notes[0].id).unwrap();
        assert!(WorkspaceVault::open_or_init(dir.path(), "x").unwrap().load_notes().is_empty());
    }

    #[test]
    fn an_existing_folder_of_notes_is_opened_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Notes")).unwrap();
        std::fs::write(dir.path().join("Notes/Mine.md"), "Hello").unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "x").unwrap();
        assert_eq!(vault.load_notes().len(), 1);
        assert_eq!(std::fs::read_to_string(dir.path().join("Notes/Mine.md")).unwrap(), "Hello");
    }

    #[test]
    fn a_vault_whose_manifest_is_in_the_cloud_is_not_made_anew() {
        let dir = tempfile::tempdir().unwrap();
        WorkspaceVault::open_or_init(dir.path(), "Mine").unwrap();
        let home = dir.path().join(".noura");
        std::fs::rename(home.join("workspace.yaml"), home.join(".workspace.yaml.icloud")).unwrap();
        WorkspaceVault::open_or_init(dir.path(), "Other").unwrap();
        assert!(!home.join("workspace.yaml").exists());
    }
}
