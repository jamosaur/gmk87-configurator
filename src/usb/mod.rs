//! The keyboard's USB screen interface: the protocol of `specs/usb-comms.md`.
//!
//! Layers, bottom up: [`Transport`] moves single HID reports; [`Link`] performs exchanges (one
//! request, one checked reply) and is the only code that builds packets; the functions in
//! [`ops`] are the whole operations (read the settings, write them, replace the clock artwork,
//! the startup animation or the slot images); [`Worker`] runs them on a background thread for
//! the GUI. [`mock::MockKeyboard`] is a `Transport` that behaves like the firmware, so all of it
//! is tested without a keyboard. Nothing here depends on the GUI toolkit.
//!
//! Section numbers in comments ("5.5 step 4") refer to the spec.

// A `Failure` carries everything the user needs to recover (the backup record among it), and
// it is built once per failed operation: its size is not worth a box.
#![allow(clippy::result_large_err)]

pub mod backup;
pub mod frame;
pub mod link;
pub mod mock;
pub mod ops;
pub mod packet;
pub mod record;
pub mod transport;
pub mod update;
pub mod via;
pub mod worker;

#[cfg(test)]
mod tests;

pub use frame::Frame;
pub use link::{Confirmed, Link};
pub use ops::{
    Done, Failure, Hooks, Progress, Region, Slot0Upload, SlotSettings, SlotUpload, Stage,
};
pub use packet::{Command, Packet, Reply, check_reply, checksum};
pub use record::{ClockTime, ConfigRecord, DeviceBlock, DisplayMode};
pub use transport::{Found, Opened, Transport};
pub use worker::{
    Event, Info, Job, UpdateAccess, UpdateEvent, UpdateJob, ViaAccess, ViaEvent, ViaJob, Worker,
};

use std::time::Duration;

pub const VENDOR_ID: u16 = 0x320F;
pub const PRODUCT_ID: u16 = 0x5055;
pub const INTERFACE: i32 = 3;
pub const USAGE_PAGE: u16 = 0xFF1C;
pub const USAGE: u16 = 0x92;
pub const REPORT_ID: u8 = 0x04;
pub const REQUEST_LEN: usize = 64;
pub const REPLY_LEN: usize = 8;
pub const MAX_PAYLOAD: usize = 56;
pub const RECORD_LEN: usize = 64;
pub const CONFIG_WRITE_LEN: usize = 50;
/// One block of the screen flash; one frame sits at the start of each.
pub const BLOCK: u32 = 0x1_0000;
/// A 240 x 135 frame of big-endian RGB565.
pub const FRAME_BYTES: usize = crate::artwork::SCREEN_W * crate::artwork::SCREEN_H * 2;
pub const STARTUP_FRAMES: usize = 34;
/// Frames that the two image slots hold together.
pub const SLOT_CAPACITY: usize = 90;
/// The part of the clock blob that is sent: everything up to the end of the last image.
pub const CLOCK_SEND_LEN: usize = crate::artwork::IMAGES_END;
/// End of the clock area (blocks 0-3): `0x24` positions stay below it.
pub const CLOCK_AREA: u32 = 4 * BLOCK;
/// Size of the startup area (blocks 4-37): `0x22` positions stay below it.
pub const STARTUP_AREA: u32 = STARTUP_FRAMES as u32 * BLOCK;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsbError {
    /// No interface with VID 320F, PID 5055 and usage page FF1C.
    NotFound,
    /// More than one keyboard and none chosen.
    Ambiguous(usize),
    /// Opening, writing or reading failed at the operating-system level.
    Io(String),
    /// No reply within the timeout. Nothing further was sent.
    NoReply { sent: [u8; 8], waited: Duration },
    /// A reply that is not the expected one.
    BadReply { sent: [u8; 8], got: Vec<u8> },
    /// Byte 7 of the reply was FF (no such command) or FE.
    Rejected { sent: [u8; 8], status: u8 },
    /// The link already failed once; it refuses to send again.
    Stopped,
    /// Wrong input: frame size, frame count, position, payload length.
    Invalid(String),
    /// The config record reads as all FF.
    BlankConfig,
    /// A read-back did not show what was written.
    Mismatch {
        what: &'static str,
        expected: Vec<u8>,
        got: Vec<u8>,
    },
    /// The backup file could not be written; nothing was sent to the keyboard after that.
    Backup(String),
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

impl std::fmt::Display for UsbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UsbError::NotFound => write!(f, "no GMK87 keyboard found on USB"),
            UsbError::Ambiguous(n) => {
                write!(f, "{n} GMK87 keyboards are connected; unplug all but one")
            }
            UsbError::Io(e) => write!(f, "{e}"),
            UsbError::NoReply { sent, waited } => write!(
                f,
                "the keyboard did not answer within {:.1} s (request {})",
                waited.as_secs_f32(),
                hex(sent)
            ),
            UsbError::BadReply { sent, got } => {
                write!(f, "unexpected reply {} to request {}", hex(got), hex(sent))
            }
            UsbError::Rejected { sent, status } => {
                write!(
                    f,
                    "the keyboard rejected request {} (status {status:02X})",
                    hex(sent)
                )
            }
            UsbError::Stopped => write!(
                f,
                "an earlier exchange failed, so nothing more is sent on this connection"
            ),
            UsbError::Invalid(what) => write!(f, "{what}"),
            UsbError::BlankConfig => write!(f, "the keyboard's settings record reads as blank"),
            UsbError::Mismatch {
                what,
                expected,
                got,
            } => {
                write!(
                    f,
                    "{what}: expected {}, the keyboard has {}",
                    hex(expected),
                    hex(got)
                )
            }
            UsbError::Backup(e) => write!(f, "could not save the settings backup: {e}"),
        }
    }
}

impl std::error::Error for UsbError {}
