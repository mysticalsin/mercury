//! Guarded Noura Workspace Format v1 `.zip` importer and exporter.
//! Fully compatible with Secondary Enterprise Brain's `/v1/brains/:id/export/noura` `.zip` archives.

use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::defense::scrub_secrets;
use crate::format::{FormatError, atomic_write, safe_join};

const MAX_ZIP_BYTES: usize = 25 * 1024 * 1024;
const MAX_ENTRIES: usize = 500;
const MAX_ENTRY_BYTES: usize = 512 * 1024;
const MAX_TOTAL_BYTES: usize = 40 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZipImportReport {
    pub imported_files: usize,
    pub skipped_files: usize,
    pub scrubbed_secrets: usize,
    pub paths: Vec<String>,
}

/// Safely imports a Noura Workspace Format v1 `.zip` archive into `root`.
/// Refuses path traversal, oversized entries, and scrubs any raw secrets on import.
pub fn import_noura_zip(root: &Path, archive_bytes: &[u8]) -> Result<ZipImportReport, FormatError> {
    if archive_bytes.len() > MAX_ZIP_BYTES {
        return Err(FormatError::Validation("zip archive exceeds 25 MB limit".into()));
    }
    let reader = Cursor::new(archive_bytes);
    let mut zip = ZipArchive::new(reader)
        .map_err(|e| FormatError::Validation(format!("invalid zip archive: {e}")))?;

    if zip.len() > MAX_ENTRIES {
        return Err(FormatError::Validation(format!(
            "zip contains too many entries (max {MAX_ENTRIES})"
        )));
    }

    let mut imported_files = 0usize;
    let mut skipped_files = 0usize;
    let mut scrubbed_secrets = 0usize;
    let mut total_bytes = 0usize;
    let mut paths = Vec::new();

    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| FormatError::Validation(format!("corrupt zip entry: {e}")))?;
        let name = entry.name().replace('\\', "/");
        if name.ends_with('/') || name.is_empty() {
            continue;
        }
        // Only import safe text/markdown/yaml/json workspace files
        let allowed_ext = name.ends_with(".md")
            || name.ends_with(".yaml")
            || name.ends_with(".yml")
            || name.ends_with(".json");
        if !allowed_ext {
            skipped_files += 1;
            continue;
        }
        let target = match safe_join(root, &name) {
            Ok(p) => p,
            Err(_) => {
                skipped_files += 1;
                continue;
            }
        };

        let mut buf = Vec::new();
        let mut limited = (&mut entry).take((MAX_ENTRY_BYTES + 1) as u64);
        limited.read_to_end(&mut buf)?;
        if buf.len() > MAX_ENTRY_BYTES {
            skipped_files += 1;
            continue;
        }
        total_bytes += buf.len();
        if total_bytes > MAX_TOTAL_BYTES {
            return Err(FormatError::Validation("unpacked archive exceeds 40 MB budget".into()));
        }

        let text = String::from_utf8_lossy(&buf);
        let defense = scrub_secrets(&text);
        scrubbed_secrets += defense.redacted_count;

        atomic_write(&target, defense.redacted_text.as_bytes())?;
        imported_files += 1;
        paths.push(name);
    }

    Ok(ZipImportReport {
        imported_files,
        skipped_files,
        scrubbed_secrets,
        paths,
    })
}

/// Exports the local workspace in Noura Workspace Format v1 `.zip`, scrubbing any secrets.
pub fn export_noura_zip(root: &Path) -> Result<Vec<u8>, FormatError> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        collect_dir_to_zip(root, root, &mut writer, opts)?;
        writer
            .finish()
            .map_err(|e| FormatError::Validation(format!("zip finalize failed: {e}")))?;
    }
    Ok(buf.into_inner())
}

fn collect_dir_to_zip(
    root: &Path,
    dir: &Path,
    writer: &mut ZipWriter<&mut Cursor<Vec<u8>>>,
    opts: SimpleFileOptions,
) -> Result<(), FormatError> {
    if !dir.exists() {
        return Ok(());
    }
    let mut entries: Vec<_> = fs::read_dir(dir)?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        let fname = entry.file_name();
        let fname_str = fname.to_string_lossy();
        // Skip VCS/temp dirs, allow `.noura`
        if fname_str.starts_with('.') && fname_str != ".noura" {
            continue;
        }
        if path.is_dir() {
            collect_dir_to_zip(root, &path, writer, opts)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if !(rel.ends_with(".md")
                || rel.ends_with(".yaml")
                || rel.ends_with(".yml")
                || rel.ends_with(".json"))
            {
                continue;
            }
            let raw = fs::read_to_string(&path).unwrap_or_default();
            let clean = scrub_secrets(&raw).redacted_text;
            writer
                .start_file(rel, opts)
                .map_err(|e| FormatError::Validation(format!("zip write failed: {e}")))?;
            writer.write_all(clean.as_bytes())?;
        }
    }
    Ok(())
}
