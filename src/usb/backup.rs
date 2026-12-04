//! Settings backups on disk (spec section 5.7): the record as read, saved before every write.
//!
//! The files have the form the project's Python scripts write, so backups are interchangeable:
//! `{ "record_hex": "<128 hex digits>", "read_at": "2026-12-03 18:59:10" }`.

use super::record::{ClockTime, ConfigRecord};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Names the backup that must be written back: it exists from before the startup operation
/// zeroes the frame counts until they are restored, and so survives a crash in between.
pub const PENDING_FILE: &str = "pending-restore.json";

#[derive(Serialize, Deserialize)]
struct BackupFile {
    record_hex: String,
    read_at: String,
}

#[derive(Serialize, Deserialize)]
struct PendingFile {
    backup: String,
}

pub(crate) fn write_atomically(text: String, path: &Path) -> Result<(), String> {
    let tmp = path.with_extension("tmp-save");
    std::fs::write(&tmp, text).map_err(|e| format!("writing {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("renaming to {}: {e}", path.display()))
}

/// `config-backup-20261203-185910.json`.
pub fn file_name(at: ClockTime) -> String {
    format!(
        "config-backup-{:04}{:02}{:02}-{:02}{:02}{:02}.json",
        2000 + u32::from(at.year),
        at.month,
        at.day,
        at.hour,
        at.minute,
        at.second
    )
}

/// Saves `record` in `dir` under a name made from `at`, never over an existing file. Returns
/// the file written.
pub fn save(dir: &Path, record: &ConfigRecord, at: ClockTime) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    let name = file_name(at);
    let mut path = dir.join(&name);
    let mut n = 2;
    while path.exists() {
        path = dir.join(name.replace(".json", &format!("-{n}.json")));
        n += 1;
    }
    let file = BackupFile {
        record_hex: record.to_hex(),
        read_at: format!("{} {}", at.date(), at.time()),
    };
    let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    write_atomically(text, &path)?;
    Ok(path)
}

pub fn load(path: &Path) -> Result<ConfigRecord, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let file: BackupFile =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    ConfigRecord::from_hex(&file.record_hex).map_err(|e| format!("{}: {e}", path.display()))
}

/// Records that `backup`, a file in `dir`, has to be restored.
pub fn set_pending(dir: &Path, backup: &Path) -> Result<(), String> {
    let name = backup
        .file_name()
        .ok_or("the backup has no file name")?
        .to_string_lossy()
        .into_owned();
    let text =
        serde_json::to_string_pretty(&PendingFile { backup: name }).map_err(|e| e.to_string())?;
    write_atomically(text, &dir.join(PENDING_FILE))
}

pub fn clear_pending(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(PENDING_FILE));
}

/// The backup waiting to be restored, if an operation was cut short.
pub fn pending(dir: &Path) -> Option<(PathBuf, ConfigRecord)> {
    let text = std::fs::read_to_string(dir.join(PENDING_FILE)).ok()?;
    let file: PendingFile = serde_json::from_str(&text).ok()?;
    // Only ever a file in `dir`: a name with a path in it is not one this program wrote.
    let name = Path::new(&file.backup).file_name()?;
    let path = dir.join(name);
    let record = load(&path).ok()?;
    Some((path, record))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::record::tests::{WRITE_TIME, before_write};

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("gmk87-backup-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn backups_are_never_overwritten_and_read_back() {
        let dir = scratch("save");
        let first = save(&dir, &before_write(), WRITE_TIME).unwrap();
        assert_eq!(
            first.file_name().unwrap(),
            "config-backup-20261203-185910.json"
        );
        let mut other = before_write();
        other.set_backlight_brightness(1);
        let second = save(&dir, &other, WRITE_TIME).unwrap();
        assert_eq!(
            second.file_name().unwrap(),
            "config-backup-20261203-185910-2.json"
        );
        assert_eq!(load(&first), Ok(before_write()));
        assert_eq!(load(&second), Ok(other));
        let text = std::fs::read_to_string(&first).unwrap();
        assert!(
            text.contains("\"read_at\": \"2026-12-03 18:59:10\""),
            "{text}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A file written by the project's Python scripts.
    #[test]
    fn the_scripts_backups_load() {
        let dir = scratch("python");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config-backup-20261203-185910.json");
        std::fs::write(
            &path,
            "{\n \"record_hex\": \"001108000000ff00682a00000000000000000200ff00000000000000010902000600491352150403122600640001111effffffffffffffffffffffffffffffff\",\n \"read_at\": \"2026-12-03 18:59:10\"\n}",
        )
        .unwrap();
        assert_eq!(load(&path), Ok(before_write()));
        std::fs::write(&path, "{}").unwrap();
        assert!(load(&path).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_pending_restore_names_its_backup_until_cleared() {
        let dir = scratch("pending");
        assert_eq!(pending(&dir), None);
        let file = save(&dir, &before_write(), WRITE_TIME).unwrap();
        set_pending(&dir, &file).unwrap();
        assert_eq!(pending(&dir), Some((file.clone(), before_write())));
        clear_pending(&dir);
        assert_eq!(pending(&dir), None);
        // A pending file that points at nothing is ignored.
        set_pending(&dir, &dir.join("gone.json")).unwrap();
        assert_eq!(pending(&dir), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
