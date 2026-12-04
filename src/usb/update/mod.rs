//! Replacing the keyboard's firmware over USB (interface 2, report 5), as the vendor's updater
//! does it. The protocol is written up in `../firmware/docs/stock-firmware-update.md`; section
//! numbers in comments refer to that file.
//!
//! There is no bootloader: the running firmware receives the image into the half of its flash
//! it is not running from, checks it and restarts into it. A transfer that fails leaves the
//! running firmware in place. An image that passes the keyboard's check and then does not run
//! cannot be replaced over USB again, so this code can send **only the three vendor images
//! built into it**, each checked against its own checksum before the first packet, and only to
//! a keyboard that says it runs one of those three.
//!
//! Four packets exist ([`packet::Report`]): the version request, Start, Data and End. Nothing
//! else can be sent, and after the first missing or unexpected reply nothing more is sent.
//!
//! **None of this has run on a keyboard.** It is written from the updater's code and the
//! firmware's, and proven against [`mock::MockUpdater`] only.

pub mod mock;
pub mod ops;
pub mod packet;
pub mod transport;

#[cfg(test)]
mod tests;

pub use ops::{Flashed, Running, UpdateHooks, UpdateProgress, flash, identify};
pub use packet::{Report, crc16, crc32};

use super::via::Firmware;
use super::{UsbError, hex};
use std::time::Duration;

pub const INTERFACE: i32 = 2;
pub const USAGE_PAGE: u16 = 0xFFEF;
pub const REPORT_ID: u8 = 0x05;
pub const REPORT_LEN: usize = 64;
/// Image bytes in one record.
pub const BLOCK: usize = 16;
/// A record: block number, 16 bytes, CRC-16.
pub const RECORD: usize = 20;
pub const RECORDS_PER_REPORT: usize = 3;
/// One half of the firmware flash: the most an image may be (section 3.6).
pub const BANK: usize = 0x4_0000;
/// The keyboard gives the whole transfer this long from Start, then restarts (section 3.9).
pub const KEYBOARD_LIMIT: Duration = Duration::from_secs(120);
/// A guess with margin: no update round trip has been timed.
pub const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// For the result after End: the keyboard reads the whole image back first.
pub const STATUS_TIMEOUT: Duration = Duration::from_secs(15);
/// Before the first packet: this long to let a key press end, then silence for `QUIET`.
pub const SETTLE: Duration = Duration::from_millis(500);
pub const QUIET: Duration = Duration::from_millis(300);
/// Reports from keys, the knob or the mouse keys that may arrive while waiting for silence.
pub const STRAY_LIMIT: usize = 48;

/// The vendor's firmware builds that are part of this program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    V0104,
    V0111,
    V0112,
}

impl Release {
    /// Newest first.
    pub const ALL: [Release; 3] = [Release::V0112, Release::V0111, Release::V0104];

    pub fn firmware(self) -> Firmware {
        match self {
            Release::V0104 => Firmware::V0104,
            Release::V0111 => Firmware::V0111,
            Release::V0112 => Firmware::V0112,
        }
    }

    /// What the keyboard's USB descriptor says while it runs this build.
    pub fn bcd(self) -> u16 {
        self.firmware().bcd()
    }

    pub fn name(self) -> &'static str {
        match self {
            Release::V0104 => "V0104",
            Release::V0111 => "V0111",
            Release::V0112 => "V0112",
        }
    }

    /// The vendor's updater this image was taken from.
    pub fn vendor_file(self) -> &'static str {
        match self {
            Release::V0104 => "ZUOYA GMK87-CS754A-V0104.exe",
            Release::V0111 => "ZUOYA GMK87-CSEF48-V0111-20260121.exe",
            Release::V0112 => "ZUOYA GMK87-CS8175-V0112-20260123.exe",
        }
    }

    /// The date in the vendor's file name. V0104's has none.
    pub fn dated(self) -> Option<&'static str> {
        match self {
            Release::V0104 => None,
            Release::V0111 => Some("21 January 2026"),
            Release::V0112 => Some("23 January 2026"),
        }
    }

    /// The image as the updater sends it: byte for byte what is inside the vendor's file.
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Release::V0104 => include_bytes!("../../../assets/firmware/gmk87-v0104.bin"),
            Release::V0111 => include_bytes!("../../../assets/firmware/gmk87-v0111.bin"),
            Release::V0112 => include_bytes!("../../../assets/firmware/gmk87-v0112.bin"),
        }
    }

    /// The image's last four bytes: its checksum, which the keyboard gives as the running
    /// build's (section 3.4). It tells the builds apart.
    pub fn crc(self) -> u32 {
        match self {
            Release::V0104 => 0x5C0A_B3BC,
            Release::V0111 => 0xB890_4DD7,
            Release::V0112 => 0x4D33_004C,
        }
    }

    pub fn from_crc(crc: u32) -> Option<Release> {
        Release::ALL
            .into_iter()
            .find(|release| release.crc() == crc)
    }

    pub fn from_bcd(bcd: u16) -> Option<Release> {
        Release::ALL
            .into_iter()
            .find(|release| release.bcd() == bcd)
    }

    /// The image, after every check the keyboard will make of it and one more: that it is the
    /// build this program was made with.
    pub fn image(self) -> Result<Image<'static>, UpdateError> {
        let image = Image::check(self.bytes()).map_err(UpdateError::Image)?;
        if image.crc() != self.crc() {
            return Err(UpdateError::Image(format!(
                "the {} image in this program has checksum {:08X}, not {:08X}",
                self.name(),
                image.crc(),
                self.crc()
            )));
        }
        Ok(image)
    }
}

impl std::fmt::Display for Release {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// A firmware image that has the shape the keyboard accepts (section 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Image<'a>(&'a [u8]);

impl<'a> Image<'a> {
    /// The keyboard's own checks, made before anything is sent: the size in the header, at
    /// most one bank, 4 more than a multiple of 16; `KNLT` at 0x20; the CRC-32 at the end.
    pub fn check(bytes: &'a [u8]) -> Result<Image<'a>, String> {
        let size = bytes.len();
        if size < 0x40 {
            return Err(format!("{size} bytes is too short for a firmware image"));
        }
        let declared =
            u32::from_le_bytes([bytes[0x18], bytes[0x19], bytes[0x1A], bytes[0x1B]]) as usize;
        if declared != size {
            return Err(format!(
                "the image is {size} bytes and its header says {declared}"
            ));
        }
        if size > BANK {
            return Err(format!(
                "the image is {size} bytes, more than the {BANK} the keyboard has room for"
            ));
        }
        if size % BLOCK != 4 {
            return Err(format!(
                "the image's size, {size}, is not 4 more than a multiple of 16"
            ));
        }
        if &bytes[0x20..0x24] != b"KNLT" {
            return Err("the image has no KNLT boot mark".into());
        }
        let stored = u32::from_le_bytes([
            bytes[size - 4],
            bytes[size - 3],
            bytes[size - 2],
            bytes[size - 1],
        ]);
        let computed = crc32(&bytes[..size - 4]);
        if stored != computed {
            return Err(format!(
                "the image's checksum is {computed:08X} and its last four bytes say {stored:08X}"
            ));
        }
        Ok(Image(bytes))
    }

    pub fn bytes(&self) -> &'a [u8] {
        self.0
    }

    pub fn crc(&self) -> u32 {
        let n = self.0.len();
        u32::from_le_bytes([self.0[n - 4], self.0[n - 3], self.0[n - 2], self.0[n - 1]])
    }

    /// 16-byte blocks, the last one padded.
    pub fn blocks(&self) -> usize {
        self.0.len().div_ceil(BLOCK)
    }

    /// Data reports: three blocks each.
    pub fn data_reports(&self) -> usize {
        self.blocks().div_ceil(RECORDS_PER_REPORT)
    }

    /// Block `n`, padded with FF as the updater pads it.
    pub fn block(&self, n: usize) -> [u8; BLOCK] {
        let mut block = [0xFF; BLOCK];
        let from = n * BLOCK;
        let to = (from + BLOCK).min(self.0.len());
        if from < to {
            block[..to - from].copy_from_slice(&self.0[from..to]);
        }
        block
    }
}

/// The keyboard's result codes (section 3.8): Telink's.
pub fn status_words(code: u8) -> &'static str {
    match code {
        0 => "accepted",
        1 => "a block arrived out of order",
        3 => "a block failed its checksum on the way",
        4 => "the first block did not read back from the keyboard's flash",
        7 => "the image failed the keyboard's checksum after it was written",
        9 => "a packet had the wrong length",
        10 => "the image has no boot mark",
        11 => "the image's size is wrong",
        13 => "the update took longer than the two minutes the keyboard allows",
        _ => "a code this program does not know",
    }
}

/// Where an update was when it stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Connect,
    /// Waiting for the keyboard to be silent.
    Settle,
    /// The version request.
    Identify,
    Start,
    /// Data report `n` of the image, counted from 1.
    Data(u32),
    /// End, and the keyboard's result.
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateError {
    /// Not found, several found, a failed write or read.
    Usb(UsbError),
    /// Key or knob reports kept coming: the keyboard is in use.
    InUse,
    NoReply {
        sent: [u8; 8],
        waited: Duration,
    },
    BadReply {
        sent: [u8; 8],
        got: Vec<u8>,
    },
    /// The running firmware is not one of the three builds whose update code was read.
    UnknownBuild {
        crc: u32,
    },
    /// An image in this program fails its own checks. Nothing was sent.
    Image(String),
    /// The keyboard ended the update with this result.
    Refused(u8),
}

impl From<UsbError> for UpdateError {
    fn from(e: UsbError) -> UpdateError {
        UpdateError::Usb(e)
    }
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UpdateError::Usb(e) => write!(f, "{e}"),
            UpdateError::InUse => write!(
                f,
                "the keyboard kept sending key or knob reports, so nothing was started. Take your hands off it and try again"
            ),
            UpdateError::NoReply { sent, waited } => {
                write!(
                    f,
                    "the keyboard did not answer within {:.1} s (request {})",
                    waited.as_secs_f32(),
                    hex(sent)
                )
            }
            UpdateError::BadReply { sent, got } => write!(
                f,
                "unexpected reply {} to request {}",
                hex(&got[..got.len().min(16)]),
                hex(sent)
            ),
            UpdateError::UnknownBuild { crc } => write!(
                f,
                "the keyboard runs a firmware build this program does not know (checksum {crc:08X}), so nothing is sent to it"
            ),
            UpdateError::Image(why) => write!(f, "{why}"),
            UpdateError::Refused(code) => write!(
                f,
                "the keyboard refused the update: {} (result {code})",
                status_words(*code)
            ),
        }
    }
}

impl std::error::Error for UpdateError {}

/// A failed update: what went wrong, where, and so what state the keyboard is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateFailure {
    pub error: UpdateError,
    pub step: Step,
}

impl UpdateFailure {
    pub fn at(error: impl Into<UpdateError>, step: Step) -> UpdateFailure {
        UpdateFailure {
            error: error.into(),
            step,
        }
    }

    /// Start was sent, so the keyboard may be waiting for an image.
    pub fn started(&self) -> bool {
        matches!(self.step, Step::Start | Step::Data(_) | Step::End)
    }

    /// What the keyboard is doing now and what to do about it.
    pub fn recovery(&self) -> &'static str {
        match (&self.error, self.step) {
            (_, Step::Connect | Step::Settle | Step::Identify) => {
                "Nothing was changed on the keyboard."
            }
            (UpdateError::Refused(_), _) => {
                "The keyboard keeps the firmware it had and restarts by itself."
            }
            (_, Step::Start | Step::Data(_)) => {
                "The keyboard keeps the firmware it had. If it has stopped typing it is still waiting for the image: it gives up two minutes after the start and restarts by itself. Unplugging it and plugging it back in should do the same at once."
            }
            (_, Step::End) => {
                "The whole image was sent, but the keyboard's result did not arrive. When it has restarted, the Home tab shows which firmware it runs."
            }
        }
    }
}

impl std::fmt::Display for UpdateFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let step = match self.step {
            Step::Connect => "Connecting".to_string(),
            Step::Settle => "Before the first packet".to_string(),
            Step::Identify => "Asking which firmware it runs".to_string(),
            Step::Start => "Starting the update".to_string(),
            Step::Data(n) => format!("At data packet {n}"),
            Step::End => "After the last packet".to_string(),
        };
        write!(f, "{step}: {}.\n\n{}", self.error, self.recovery())
    }
}
