//! Key map and macro backups on disk (sections 5.3 and 5.8), written before the first write of
//! each kind, and the mark that a macro write was cut short.

use super::keymap::Keymap;
use super::macros::MacroBuffer;
use super::{Dialect, Firmware};
use crate::usb::ClockTime;
use crate::usb::backup::write_atomically;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Exists from the moment a macro write is cut short between its first data packet and its
/// commit until the keyboard has been seen to go and come back.
pub const MACRO_BLOCK_FILE: &str = "macro-write-interrupted";

#[derive(Serialize, Deserialize)]
struct KeymapFile {
    keymap_hex: String,
    firmware: String,
    protocol: u8,
    read_at: String,
}

#[derive(Serialize, Deserialize)]
struct MacrosFile {
    macros_hex: String,
    firmware: String,
    read_at: String,
}

/// A key map backup as read from disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeymapBackup {
    pub keymap: Keymap,
    /// The firmware it was read from. It is restored to that version only: the vendor codes
    /// mean different things in V0104.
    pub firmware: Firmware,
    pub protocol: u8,
    pub read_at: String,
}

fn stamp(at: ClockTime) -> String {
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        2000 + u32::from(at.year),
        at.month,
        at.day,
        at.hour,
        at.minute,
        at.second
    )
}

/// A path in `dir` for `kind` at `at` that no file has yet.
fn fresh(dir: &Path, kind: &str, at: ClockTime) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    let name = format!("{kind}-backup-{}", stamp(at));
    let mut path = dir.join(format!("{name}.json"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{name}-{n}.json"));
        n += 1;
    }
    Ok(path)
}

fn firmware_text(firmware: Firmware) -> String {
    format!("{:04X}", firmware.bcd())
}

fn firmware_of(text: &str) -> Result<Firmware, String> {
    u16::from_str_radix(text.trim(), 16)
        .map(Firmware::from_bcd)
        .map_err(|_| format!("\"{text}\" is not a firmware version"))
}

/// `keymap-backup-20261203-185910.json`, never over an existing file.
pub fn save_keymap(
    dir: &Path,
    keymap: &Keymap,
    dialect: Dialect,
    at: ClockTime,
) -> Result<PathBuf, String> {
    let path = fresh(dir, "keymap", at)?;
    let file = KeymapFile {
        keymap_hex: keymap.to_hex(),
        firmware: firmware_text(dialect.firmware),
        protocol: dialect.protocol,
        read_at: format!("{} {}", at.date(), at.time()),
    };
    write_atomically(
        serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?,
        &path,
    )?;
    Ok(path)
}

pub fn load_keymap(path: &Path) -> Result<KeymapBackup, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let file: KeymapFile = serde_json::from_str(&text)
        .map_err(|e| format!("{} is not a key map backup: {e}", path.display()))?;
    Ok(KeymapBackup {
        keymap: Keymap::from_hex(&file.keymap_hex)
            .map_err(|e| format!("{}: {e}", path.display()))?,
        firmware: firmware_of(&file.firmware)?,
        protocol: file.protocol,
        read_at: file.read_at,
    })
}

/// `macros-backup-20261203-185910.json`, never over an existing file.
pub fn save_macros(
    dir: &Path,
    macros: &MacroBuffer,
    dialect: Dialect,
    at: ClockTime,
) -> Result<PathBuf, String> {
    let path = fresh(dir, "macros", at)?;
    let file = MacrosFile {
        macros_hex: macros.to_hex(),
        firmware: firmware_text(dialect.firmware),
        read_at: format!("{} {}", at.date(), at.time()),
    };
    write_atomically(
        serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?,
        &path,
    )?;
    Ok(path)
}

pub fn load_macros(path: &Path) -> Result<(MacroBuffer, Firmware), String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let file: MacrosFile = serde_json::from_str(&text)
        .map_err(|e| format!("{} is not a macro backup: {e}", path.display()))?;
    Ok((
        MacroBuffer::from_hex(&file.macros_hex).map_err(|e| format!("{}: {e}", path.display()))?,
        firmware_of(&file.firmware)?,
    ))
}

/// Marks that a macro write was cut short. If the mark cannot be written the block still holds
/// for this run of the program.
pub fn set_macro_block(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(
        dir.join(MACRO_BLOCK_FILE),
        "A macro write was cut short before its commit.\n",
    );
}

pub fn clear_macro_block(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(MACRO_BLOCK_FILE));
}

pub fn macro_block(dir: &Path) -> bool {
    dir.join(MACRO_BLOCK_FILE).exists()
}
