//! The whole operations of section 5. Each starts with `01` (5.1), sends nothing after the
//! first missing or unexpected reply, and resends nothing.

use super::keycode::{CheckedKeycode, Keycode};
use super::keymap::{KeyAddr, Keymap, MatrixState};
use super::link::ViaLink;
use super::macros::MacroBuffer;
use super::transport::ViaTransport;
use super::{
    DATA_MAX, Dialect, KEYMAP_BYTES, LAYER_BYTES, LAYERS, MACRO_BYTES, Op, ViaError, allows,
};
use crate::usb::{Confirmed, UsbError};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViaProgress {
    /// Exchanges done out of the total for this operation.
    Steps { done: u32, total: u32 },
    /// A key was written, read back, and holds `new`.
    KeyWritten {
        at: KeyAddr,
        old: Keycode,
        new: Keycode,
    },
}

/// What an operation needs from its caller.
pub struct ViaHooks<'a> {
    pub progress: &'a mut dyn FnMut(ViaProgress),
    /// Checked between keys and between read packets. Never inside a macro write.
    pub cancel: &'a AtomicBool,
    /// Must store the backup durably before returning Ok. Called before the first key is written.
    pub save_keymap: &'a mut dyn FnMut(&Keymap, Dialect) -> Result<(), String>,
    /// The same for the macros, before a macro write.
    pub save_macros: &'a mut dyn FnMut(&MacroBuffer, Dialect) -> Result<(), String>,
}

/// One key to change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyChange {
    pub at: KeyAddr,
    pub code: CheckedKeycode,
}

/// Exchanges of a whole key map read after the `01`: `11`, then nine reads per layer.
const KEYMAP_STEPS: u32 = 1 + 1 + 9 * LAYERS as u32;
/// Exchanges of a macro read after the `01`: `0C`, `0D`, then 19 reads.
const MACRO_READS: u32 = 19;

struct Count<'a, 'h> {
    hooks: &'a mut ViaHooks<'h>,
    done: u32,
    total: u32,
}

impl Count<'_, '_> {
    fn step(&mut self) {
        self.done += 1;
        (self.hooks.progress)(ViaProgress::Steps {
            done: self.done,
            total: self.total,
        });
    }

    fn stopped(&self) -> Result<(), ViaError> {
        if self.hooks.cancel.load(Ordering::Relaxed) {
            Err(ViaError::Cancelled)
        } else {
            Ok(())
        }
    }
}

fn require<T: ViaTransport>(link: &ViaLink<T>, op: Op, what: &'static str) -> Result<(), ViaError> {
    if allows(link.firmware(), op) {
        Ok(())
    } else {
        Err(ViaError::Firmware {
            version: link.firmware().bcd(),
            what,
        })
    }
}

/// 5.1: the protocol version, which is config byte 49.
pub fn detect<T: ViaTransport>(link: &mut ViaLink<T>) -> Result<Dialect, ViaError> {
    link.protocol_version()
}

/// 5.2 steps 2 and 3.
fn keymap_reads<T: ViaTransport>(
    link: &mut ViaLink<T>,
    count: &mut Count,
) -> Result<Keymap, ViaError> {
    link.layer_count()?;
    count.step();
    let mut bytes = Vec::with_capacity(KEYMAP_BYTES);
    for layer in 0..LAYERS as u8 {
        // No read runs past its layer: there the firmware returns what follows in the flash.
        for start in (0..LAYER_BYTES).step_by(DATA_MAX) {
            count.stopped()?;
            let size = DATA_MAX.min(LAYER_BYTES - start);
            bytes.extend(link.keymap_read(layer, start as u8, size as u8)?);
            count.step();
        }
    }
    Ok(Keymap(bytes.try_into().expect("four layers of 240 bytes")))
}

/// 5.2: the whole key map, as its newest flash records hold it. Changes nothing.
pub fn read_keymap<T: ViaTransport>(
    link: &mut ViaLink<T>,
    hooks: &mut ViaHooks,
) -> Result<(Dialect, Keymap), ViaError> {
    let mut count = Count {
        hooks,
        done: 0,
        total: KEYMAP_STEPS,
    };
    let dialect = detect(link)?;
    count.step();
    Ok((dialect, keymap_reads(link, &mut count)?))
}

/// 5.3: reads the key map and saves it as a backup, then for each change: read the key, write
/// it, read it back. Keys that already hold their new code are not written. Returns the key
/// map as it is afterwards.
///
/// `no_fn` is the user's confirmation for a set of changes that takes the last Fn key off the
/// base layer.
pub fn change_keys<T: ViaTransport>(
    link: &mut ViaLink<T>,
    hooks: &mut ViaHooks,
    changes: &[KeyChange],
    no_fn: Option<Confirmed>,
) -> Result<(Dialect, Keymap), ViaError> {
    require(link, Op::ChangeKeys, "change keys")?;
    if changes.iter().any(|change| change.at.is_slide_switch()) {
        return Err(UsbError::Invalid(
            "the slide switch's place in the key map is never written".into(),
        )
        .into());
    }
    let mut count = Count {
        hooks,
        done: 0,
        total: KEYMAP_STEPS + 3 * changes.len() as u32,
    };
    let dialect = detect(link)?;
    count.step();
    let before = keymap_reads(link, &mut count)?;
    if let Some(layer) = before.blank_layer() {
        return Err(ViaError::BlankLayer(layer));
    }
    let mut after = before.clone();
    for change in changes {
        after.set(change.at, change.code.code());
    }
    if before.has_fn(dialect.firmware) && !after.has_fn(dialect.firmware) && no_fn.is_none() {
        return Err(ViaError::LosesFn);
    }
    (count.hooks.save_keymap)(&before, dialect).map_err(UsbError::Backup)?;

    let mut now = before;
    for change in changes {
        count.stopped()?;
        let (at, new) = (change.at, change.code.code());
        let start = (2 * at.index()) as u8;
        let read = |link: &mut ViaLink<T>| -> Result<Keycode, ViaError> {
            let bytes = link.keymap_read(at.layer(), start, 2)?;
            Ok(Keycode::from_bytes([bytes[0], bytes[1]]))
        };
        let old = read(link)?;
        count.step();
        now.set(at, old);
        if old == new {
            count.step();
            count.step();
            continue;
        }
        link.set_keycode(at, change.code)?;
        count.step();
        // The echo proved only that the packet arrived.
        let got = read(link)?;
        count.step();
        now.set(at, got);
        if got != new {
            return Err(UsbError::Mismatch {
                what: "key code",
                expected: new.to_bytes().to_vec(),
                got: got.to_bytes().to_vec(),
            }
            .into());
        }
        (count.hooks.progress)(ViaProgress::KeyWritten { at, old, new });
    }
    Ok((dialect, now))
}

/// 5.7 steps 2 and 3.
fn macro_reads<T: ViaTransport>(
    link: &mut ViaLink<T>,
    count: &mut Count,
    constants: bool,
) -> Result<MacroBuffer, ViaError> {
    if constants {
        link.macro_count()?;
        count.step();
        link.macro_buffer_size()?;
        count.step();
    }
    let mut bytes = Vec::with_capacity(MACRO_BYTES);
    for offset in (0..MACRO_BYTES).step_by(DATA_MAX) {
        count.stopped()?;
        let size = DATA_MAX.min(MACRO_BYTES - offset);
        bytes.extend(link.macro_read(offset as u16, size as u8)?);
        count.step();
    }
    Ok(MacroBuffer(bytes.try_into().expect("512 bytes")))
}

/// 5.7: the stored macro buffer. Changes nothing.
pub fn read_macros<T: ViaTransport>(
    link: &mut ViaLink<T>,
    hooks: &mut ViaHooks,
) -> Result<(Dialect, MacroBuffer), ViaError> {
    require(link, Op::ReadMacros, "read macros")?;
    let mut count = Count {
        hooks,
        done: 0,
        total: 3 + MACRO_READS,
    };
    let dialect = detect(link)?;
    count.step();
    Ok((dialect, macro_reads(link, &mut count, true)?))
}

/// 5.8: replaces all 16 macros. The stored ones are read and saved as a backup first. Between
/// the first data packet and the commit it cannot be stopped; if it is cut short there, the
/// error is [`ViaError::MacroSessionBroken`] and no macro may be written until the keyboard has
/// been replugged. After the commit the record is read back and compared.
pub fn write_macros<T: ViaTransport>(
    link: &mut ViaLink<T>,
    hooks: &mut ViaHooks,
    image: &MacroBuffer,
    _ok: Confirmed,
) -> Result<Dialect, ViaError> {
    require(link, Op::WriteMacros, "write macros")?;
    let image = image.clone().writable()?;
    let chunks = image.chunks();
    let mut count = Count {
        hooks,
        done: 0,
        total: 3 + MACRO_READS + 1 + chunks.len() as u32 + 1 + MACRO_READS,
    };
    let dialect = detect(link)?;
    count.step();
    let before = macro_reads(link, &mut count, true)?;
    (count.hooks.save_macros)(&before, dialect).map_err(UsbError::Backup)?;
    count.stopped()?;

    link.macro_begin()?;
    count.step();
    let mut started = false;
    let mut session = || -> Result<(), ViaError> {
        // The first packet, at offset 0, moves the keyboard's flash log to a new record.
        for (offset, data) in &chunks {
            started = true;
            link.macro_data(*offset, data)?;
            count.step();
        }
        link.macro_commit()?;
        count.step();
        Ok(())
    };
    if let Err(e) = session() {
        return Err(if started {
            ViaError::MacroSessionBroken(Box::new(e))
        } else {
            e
        });
    }

    let after = macro_reads(link, &mut count, false)?;
    if after != image {
        return Err(UsbError::Mismatch {
            what: "macro buffer",
            expected: image.0.to_vec(),
            got: after.0.to_vec(),
        }
        .into());
    }
    Ok(dialect)
}

/// 5.10, one poll. The caller has run [`detect`] on this link.
pub fn read_matrix<T: ViaTransport>(link: &mut ViaLink<T>) -> Result<MatrixState, ViaError> {
    link.matrix_state()
}
