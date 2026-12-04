//! The four reports of an update (section 2.3) and the two checksums. Every report is 64 bytes:
//! `05 | cmd | length, 2 bytes | payload | padding`.

use super::{BLOCK, Image, RECORD, RECORDS_PER_REPORT, REPORT_ID, REPORT_LEN};

/// CRC-16/MODBUS, over a record's block number and data.
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for &byte in data {
        crc ^= u16::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xA001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// The image checksum (section 5): the usual CRC-32 without its final inversion.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// One report to the keyboard. Only this module's four constructors make one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report([u8; REPORT_LEN]);

impl Report {
    /// "Which firmware are you running?": the updater's bytes, 29 x FF and 31 x 00 included.
    pub(super) fn query() -> Report {
        let mut r = [0u8; REPORT_LEN];
        r[..4].copy_from_slice(&[REPORT_ID, 0x01, 0x00, 0x00]);
        r[4..33].fill(0xFF);
        Report(r)
    }

    pub(super) fn start() -> Report {
        let mut r = [0xFF; REPORT_LEN];
        r[..6].copy_from_slice(&[REPORT_ID, 0x02, 0x02, 0x00, 0x01, 0xFF]);
        Report(r)
    }

    /// Up to three blocks from block `first` on. Returns the report and how many it carries.
    pub(super) fn data(image: &Image, first: usize) -> (Report, usize) {
        let count = image.blocks().saturating_sub(first).min(RECORDS_PER_REPORT);
        let mut r = [0xFF; REPORT_LEN];
        r[..4].copy_from_slice(&[REPORT_ID, 0x02, (count * RECORD) as u8, 0x00]);
        for i in 0..count {
            let at = 4 + i * RECORD;
            let index = (first + i) as u16;
            r[at..at + 2].copy_from_slice(&index.to_le_bytes());
            r[at + 2..at + 2 + BLOCK].copy_from_slice(&image.block(first + i));
            let crc = crc16(&r[at..at + 2 + BLOCK]);
            r[at + 2 + BLOCK..at + RECORD].copy_from_slice(&crc.to_le_bytes());
        }
        (Report(r), count)
    }

    /// After the last block: its number and 0x10000 minus it. The keyboard reads neither.
    pub(super) fn end(image: &Image) -> Report {
        let last = (image.blocks() - 1) as u16;
        let mut r = [0xFF; REPORT_LEN];
        r[..6].copy_from_slice(&[REPORT_ID, 0x02, 0x06, 0x00, 0x02, 0xFF]);
        r[6..8].copy_from_slice(&last.to_le_bytes());
        r[8..10].copy_from_slice(&last.wrapping_neg().to_le_bytes());
        Report(r)
    }

    pub fn bytes(&self) -> &[u8; REPORT_LEN] {
        &self.0
    }

    /// The first eight bytes, for an error message.
    pub fn head(&self) -> [u8; 8] {
        let mut head = [0u8; 8];
        head.copy_from_slice(&self.0[..8]);
        head
    }
}

/// The keyboard's result report, `05 02 03 00 06 FF nn`: the update is over and it restarts.
pub fn status_of(report: &[u8]) -> Option<u8> {
    (report.len() >= 7 && report[..6] == [REPORT_ID, 0x02, 0x03, 0x00, 0x06, 0xFF])
        .then(|| report[6])
}
