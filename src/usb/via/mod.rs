//! The keyboard's VIA interface (USB interface 1): the protocol of `specs/via-comms.md`.
//!
//! The key map, the knob, the macros and the live key matrix are reached here and nowhere else.
//! The layers are those of the screen code beside it: [`ViaTransport`] moves single 32-byte
//! packets; [`ViaLink`] performs exchanges and is the only code that builds packets; [`ops`]
//! holds the whole operations; [`mock::MockVia`] behaves like the firmware, deviations from
//! standard VIA included, so all of it is tested without a keyboard.
//!
//! Of the spec's fourteen commands this code can send nine. The lighting commands (`07`, `08`,
//! `09`) and the knob commands (`14`, `15`) are left out: the Lighting tab works through the
//! screen interface, and the knob's two directions are ordinary key map entries.
//!
//! All of it is written from the firmware's code and proven against the mock. The Keys and
//! Macros tabs built on it have since been run against a keyboard by its owner.
//!
//! Section numbers in comments refer to `specs/via-comms.md`.

pub mod backup;
pub mod keycode;
pub mod keymap;
pub mod link;
pub mod macros;
pub mod mock;
pub mod ops;
pub mod packet;
pub mod transport;

#[cfg(test)]
mod tests;

pub use keycode::{CheckedKeycode, Keycode, Kind, Risk};
pub use keymap::{KeyAddr, Keymap, MatrixState, Turn};
pub use link::ViaLink;
pub use macros::{MacroBuffer, Step};
pub use ops::{KeyChange, ViaHooks, ViaProgress};
pub use packet::{ViaCommand, ViaPacket, check_reply};
pub use transport::{OpenedVia, ViaTransport};

use super::{UsbError, hex};
use std::time::Duration;

pub const INTERFACE: i32 = 1;
pub const USAGE_PAGE: u16 = 0xFF60;
pub const USAGE: u16 = 0x61;
pub const PACKET_LEN: usize = 32;
/// Data bytes of a `0E`, `0F` or `12` packet (bytes 4..32).
pub const DATA_MAX: usize = 28;
pub const LAYERS: usize = 4;
pub const ROWS: usize = 8;
pub const COLS: usize = 15;
pub const KEYS_PER_LAYER: usize = ROWS * COLS;
pub const LAYER_BYTES: usize = 2 * KEYS_PER_LAYER;
pub const KEYMAP_BYTES: usize = LAYERS * LAYER_BYTES;
pub const MACRO_COUNT: usize = 16;
pub const MACRO_BYTES: usize = 512;
/// A guess with margin: no VIA round trip has been timed (section 2.6).
pub const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
pub const DRAIN_TIMEOUT: Duration = Duration::from_millis(50);
pub const DRAIN_LIMIT: usize = 16;
pub const MATRIX_POLL: Duration = Duration::from_millis(20);

/// The running firmware, from the USB descriptor's `bcdDevice`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Firmware {
    V0104,
    V0111,
    V0112,
    /// A version whose code was never read (V0105 exists): reads only.
    Other(u16),
}

impl Firmware {
    pub fn from_bcd(v: u16) -> Firmware {
        match v {
            0x0104 => Firmware::V0104,
            0x0111 => Firmware::V0111,
            0x0112 => Firmware::V0112,
            v => Firmware::Other(v),
        }
    }

    pub fn bcd(self) -> u16 {
        match self {
            Firmware::V0104 => 0x0104,
            Firmware::V0111 => 0x0111,
            Firmware::V0112 => 0x0112,
            Firmware::Other(v) => v,
        }
    }

    /// V0111 and V0112: the behaviour of sections 1 to 8.
    pub fn is_current(self) -> bool {
        matches!(self, Firmware::V0111 | Firmware::V0112)
    }
}

impl std::fmt::Display for Firmware {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "V{:04X}", self.bcd())
    }
}

/// What a connection knows after `0x01` (section 5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dialect {
    pub firmware: Firmware,
    /// Config byte 49 as the keyboard reports it: 11 from the factory, 9 after its mode key.
    pub protocol: u8,
}

impl Dialect {
    /// Byte 49 holds something the firmware never puts there (seen: FF).
    pub fn needs_repair(&self) -> bool {
        self.firmware.is_current() && !matches!(self.protocol, 9 | 11)
    }
}

/// The operations, for the gate of section 5.0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Detect,
    ReadKeymap,
    ChangeKeys,
    ReadMacros,
    WriteMacros,
    ReadMatrix,
}

/// What each firmware version allows (section 5.0). An unread version gets the reads that all
/// read versions answer with the same code; V0104's macro commands are different code.
pub fn allows(firmware: Firmware, op: Op) -> bool {
    match (firmware, op) {
        (_, Op::Detect | Op::ReadKeymap | Op::ReadMatrix) => true,
        (Firmware::V0111 | Firmware::V0112, _) => true,
        (Firmware::V0104, Op::ChangeKeys) => true,
        (Firmware::V0104, Op::ReadMacros | Op::WriteMacros) | (Firmware::Other(_), _) => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViaError {
    /// Not found, several found, no reply, a wrong reply, a failed backup: as on the screen interface.
    Usb(UsbError),
    /// The fixed "not implemented" reply (byte 0 = 01, byte 2 = 09) to a command other than `01`.
    Unhandled { sent: [u8; 8] },
    /// An answer outside the documented range (a layer count other than 4, ...).
    OutOfRange { what: &'static str, got: Vec<u8> },
    /// This firmware version does not allow the operation (section 5.0).
    Firmware { version: u16, what: &'static str },
    /// A key code that is refused, or that needs a confirmation it did not get.
    Keycode { code: u16, risk: Risk },
    /// A layer read as 240 x FF: its flash log is blank or was misread. Nothing is written.
    BlankLayer(u8),
    /// The changes would leave layer 0 without a key that holds layer 1, and that was not confirmed.
    LosesFn,
    /// The user stopped it between two exchanges.
    Cancelled,
    /// A macro write did not reach its commit. No further macro write until a replug.
    MacroSessionBroken(Box<ViaError>),
    /// An earlier macro write did not reach its commit, and the keyboard was not replugged since.
    MacroWritesBlocked,
}

impl From<UsbError> for ViaError {
    fn from(e: UsbError) -> ViaError {
        ViaError::Usb(e)
    }
}

impl std::fmt::Display for ViaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ViaError::Usb(UsbError::Backup(e)) => write!(f, "could not save the backup: {e}"),
            ViaError::Usb(e) => write!(f, "{e}"),
            ViaError::Unhandled { sent } => {
                write!(
                    f,
                    "the keyboard's firmware has no such command (request {})",
                    hex(sent)
                )
            }
            ViaError::OutOfRange { what, got } => write!(
                f,
                "the keyboard answered {} for {what}, which is not a value it should give",
                hex(got)
            ),
            ViaError::Firmware { version, what } => {
                write!(
                    f,
                    "firmware V{version:04X} is not one this program may {what} on"
                )
            }
            ViaError::Keycode { code, risk } => match risk {
                Risk::Refused(why) => write!(f, "key code {code:04X} is never written: {why}"),
                Risk::NeedsConfirmation(why) => {
                    write!(f, "key code {code:04X} needs to be confirmed first: {why}")
                }
                _ => write!(f, "key code {code:04X} was refused"),
            },
            ViaError::BlankLayer(layer) => write!(
                f,
                "layer {layer} of the key map reads as blank, so no key is written"
            ),
            ViaError::LosesFn => write!(
                f,
                "the changes would leave the base layer without an Fn key, and that was not confirmed"
            ),
            ViaError::Cancelled => write!(f, "stopped"),
            ViaError::MacroSessionBroken(cause) => write!(
                f,
                "the macro write was cut short before the keyboard stored it ({cause}). Unplug the keyboard and plug it back in before writing macros again"
            ),
            ViaError::MacroWritesBlocked => write!(
                f,
                "an earlier macro write was cut short. Unplug the keyboard and plug it back in while this program is running; macros can be written after that"
            ),
        }
    }
}

impl std::error::Error for ViaError {}
