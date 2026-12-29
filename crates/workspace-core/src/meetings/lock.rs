//! A locked meeting. The note, what was said beside it, the tasks made of it and the key of its
//! sound are sealed together in one file that no list, search or assistant reads. No title, day
//! or name stays readable.

use std::fs;

use serde::{Deserialize, Serialize};

use crate::crypto::Keys;
use crate::format::{FormatError, atomic_write};
use crate::{MeetingRecord, WorkspaceVault, transcript};

/// Where the sealed meetings are, inside the vault.
pub(crate) const FOLDER: &str = ".rain/locked-meetings";
const SHORTEST: usize = 12;

type Result<T> = std::result::Result<T, FormatError>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockedMeeting {
    pub id: String,
    pub locked_at: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    #[serde(flatten)]
    about: LockedMeeting,
    sealed: String,
}

#[derive(Serialize, Deserialize)]
struct Bundle {
    /// Files by their path in the vault: the note first, then what belongs to it.
    files: Vec<(String, String)>,
    sound_key: Option<String>,
}

pub(crate) fn file_of(id: &str) -> Option<String> {
    transcript::file_of(id).map(|_| format!("{FOLDER}/{id}.lock"))
}

fn refused<T>(why: &str) -> Result<T> {
    Err(FormatError::Validation(why.into()))
}

impl WorkspaceVault {
    pub fn locked_meetings(&self) -> Vec<LockedMeeting> {
        let Ok(entries) = fs::read_dir(self.root().join(FOLDER)) else { return Vec::new() };
        let read = |path| serde_json::from_slice::<Stored>(&fs::read(path).ok()?).ok();
        let mut found: Vec<LockedMeeting> = entries.flatten().filter_map(|entry| read(entry.path())).map(|s| s.about).collect();
        found.sort_by(|a, b| b.locked_at.cmp(&a.locked_at));
        found
    }

    /// Seals the meeting and takes its readable files away. `sound_key` opens its kept sound.
    pub fn lock_meeting(&self, id: &str, passphrase: &str, sound_key: Option<String>) -> Result<()> {
        if passphrase.chars().count() < SHORTEST {
            return refused("Use a passphrase of at least 12 characters.");
        }
        let _lock = self.lock()?;
        let meeting = self.meeting(id)?;
        let Some(rel) = file_of(&meeting.id) else { return refused("This meeting cannot be locked.") };
        let tasks = self.load_tasks().into_iter().filter(|t| crate::fm_str(&t.extra, "meeting").as_deref() == Some(id));
        let mut paths = vec![meeting.path.clone()];
        paths.extend(transcript::file_of(&meeting.id).filter(|path| self.root().join(path).is_file()));
        paths.extend(tasks.map(|task| task.path));
        let mut files = Vec::new();
        for path in &paths {
            files.push((path.clone(), fs::read_to_string(self.inside(path)?)?));
        }
        let bundle = serde_json::to_vec(&Bundle { files, sound_key }).map_err(|e| FormatError::Validation(e.to_string()))?;
        let keys = Keys::new(passphrase).map_err(FormatError::Validation)?;
        let sealed = keys.seal(id, "meeting", &bundle).map_err(FormatError::Validation)?;
        let about = LockedMeeting { id: meeting.id.clone(), locked_at: chrono::Utc::now().to_rfc3339() };
        let stored = serde_json::to_vec(&Stored { about, sealed }).map_err(|e| FormatError::Validation(e.to_string()))?;
        fs::create_dir_all(self.root().join(FOLDER))?;
        atomic_write(&self.inside(&rel)?, &stored)?;
        // Nothing readable is removed before the sealed copy opens again.
        let back: Stored = serde_json::from_slice(&fs::read(self.inside(&rel)?)?).map_err(|e| FormatError::Validation(e.to_string()))?;
        keys.open(id, "meeting", &back.sealed).map_err(FormatError::Validation)?;
        for path in &paths {
            fs::remove_file(self.inside(path)?)?;
        }
        self.sync_index()?;
        Ok(())
    }

    /// Takes the lock off. Returns the meeting and the key of its sound.
    pub fn unlock_meeting(&self, id: &str, passphrase: &str) -> Result<(MeetingRecord, Option<String>)> {
        let gone = || FormatError::NotFound("meeting".into());
        let rel = file_of(id).ok_or_else(gone)?;
        let _lock = self.lock()?;
        let stored = fs::read(self.inside(&rel)?).map_err(|_| gone())?;
        let stored: Stored = serde_json::from_slice(&stored).map_err(|e| FormatError::Validation(e.to_string()))?;
        let keys = Keys::new(passphrase).map_err(FormatError::Validation)?;
        let plain = keys.open(id, "meeting", &stored.sealed);
        let plain = plain.or_else(|_| refused::<Vec<u8>>("That passphrase does not open this meeting."))?;
        let bundle: Bundle = serde_json::from_slice(&plain).map_err(|e| FormatError::Validation(e.to_string()))?;
        for (path, content) in &bundle.files {
            let at = self.inside(path)?;
            if at.exists() && fs::read_to_string(&at)? != *content {
                return refused(&format!("A different file is at {path}. Move it away, then unlock again."));
            }
            if let Some(folder) = at.parent() {
                fs::create_dir_all(folder)?;
            }
            atomic_write(&at, content.as_bytes())?;
        }
        self.sync_index()?;
        let meeting = self.meeting(id)?;
        fs::remove_file(self.inside(&rel)?)?;
        Ok((meeting, bundle.sound_key))
    }
}
