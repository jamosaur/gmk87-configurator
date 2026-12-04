//! A keyboard that isn't there: a [`Transport`] that behaves like the firmware's screen handler
//! as spec section 4 describes it, so every operation can be tested without hardware.
//!
//! Programming is a bitwise AND and erasing fills a block with `FF`, as in real flash. A test
//! therefore notices a missing erase: the flash ends up different from the data sent.

use super::record::ConfigRecord;
use super::{BLOCK, RECORD_LEN, REPLY_LEN, REPORT_ID, REQUEST_LEN, Transport, UsbError};
use std::collections::VecDeque;
use std::time::Duration;

pub const FLASH_SIZE: usize = 0x80_0000;
const BLOCKS: usize = FLASH_SIZE / BLOCK as usize;

/// Something going wrong at one report, counted from 0 over every report written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Execute the command, send nothing.
    NoReply,
    /// Reply with these bytes.
    Garbage(Vec<u8>),
    /// Echo with byte 7 replaced (FF or FE).
    Status(u8),
    /// The write itself fails; the keyboard never sees the report.
    WriteError,
    /// Acknowledge a `0x06` but keep the old record.
    IgnoreConfigWrite,
    /// Before replying, the "user" changes a record byte, as the keyboard's own keys do.
    KeyPress(usize, u8),
}

pub struct MockKeyboard {
    /// The 8 MB screen flash.
    pub flash: Vec<u8>,
    /// The stored config record.
    pub record: [u8; RECORD_LEN],
    /// The firmware's working copy of it.
    pub ram: [u8; RECORD_LEN],
    pub device_block: [u8; RECORD_LEN],
    /// The freeze flag: the screen is not updated while it is set.
    pub frozen: bool,
    /// Every block erased, in order.
    pub erased: Vec<u8>,
    /// Bytes 35..=41 each time the clock was set.
    pub clock_sets: Vec<[u8; 7]>,
    pub config_writes: usize,
    /// Every report received.
    pub written: Vec<[u8; REQUEST_LEN]>,
    pub pauses: Vec<Duration>,
    /// What a correct host never does: a write while a reply was unread, a bad report ID, an
    /// unknown command, an erase that reaches the image slots by accident.
    pub violations: Vec<String>,
    replies: VecDeque<Vec<u8>>,
    faults: Vec<(usize, Fault)>,
    /// Reports that arrive before the host has sent anything: left over from an aborted exchange.
    stale: usize,
}

impl Default for MockKeyboard {
    fn default() -> Self {
        MockKeyboard::new()
    }
}

impl MockKeyboard {
    /// A keyboard with blank screen flash, the factory settings and a V0112 device block.
    pub fn new() -> MockKeyboard {
        let mut record = [0u8; RECORD_LEN];
        record[..50].copy_from_slice(&[
            0x00, 0x01, 0x09, 0x02, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x09, 0x02, 0xFF, 0x00, 0x00, 0x49, 0x00, 0x00, 0x09, 0x00, 0x04, 0x12, 0x23,
            0x01, 0x64, 0x00, 0x00, 0x11, 0x00, 0x00, 0x0B,
        ]);
        let mut device_block = [0u8; RECORD_LEN];
        device_block[..36].copy_from_slice(&[
            0xAA, 0x55, 0x00, 0x00, 0x03, 0x00, 0x18, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0F, 0x32, 0x55, 0x50, 0x00, 0x01, 0x00,
            0x12, 0x01, 0x00, 0xF0, 0x87, 0x02, 0x22, 0x5A,
        ]);
        MockKeyboard {
            flash: vec![0xFF; FLASH_SIZE],
            record,
            ram: record,
            device_block,
            frozen: false,
            erased: Vec::new(),
            clock_sets: Vec::new(),
            config_writes: 0,
            written: Vec::new(),
            pauses: Vec::new(),
            violations: Vec::new(),
            replies: VecDeque::new(),
            faults: Vec::new(),
            stale: 0,
        }
    }

    /// The same keyboard with this settings record, stored and loaded.
    pub fn with_record(mut self, record: ConfigRecord) -> MockKeyboard {
        self.record = *record.bytes();
        self.ram = self.record;
        self
    }

    /// Makes report number `index` (from 0, over the keyboard's whole life) go wrong.
    pub fn fault(mut self, index: usize, fault: Fault) -> MockKeyboard {
        self.faults.push((index, fault));
        self
    }

    /// Leaves `count` stale reports waiting, as an aborted exchange would.
    pub fn with_stale_replies(mut self, count: usize) -> MockKeyboard {
        self.stale = count;
        for i in 0..count {
            self.replies
                .push_back(vec![REPORT_ID, 0xEE, 0xEE, 0x05, i as u8, 0, 0, 0]);
        }
        self
    }

    pub fn config(&self) -> ConfigRecord {
        ConfigRecord::from_bytes(self.record)
    }

    /// The command byte of every report received, in order.
    pub fn commands(&self) -> Vec<u8> {
        self.written.iter().map(|r| r[3]).collect()
    }

    /// One block of the flash.
    pub fn block(&self, index: usize) -> &[u8] {
        &self.flash[index * BLOCK as usize..(index + 1) * BLOCK as usize]
    }

    fn erase(&mut self, block: usize) {
        if block < BLOCKS {
            self.flash[block * BLOCK as usize..(block + 1) * BLOCK as usize].fill(0xFF);
            self.erased.push(block as u8);
        }
    }

    fn program(&mut self, at: usize, data: &[u8]) {
        for (i, &b) in data.iter().enumerate() {
            if let Some(cell) = self.flash.get_mut(at + i) {
                *cell &= b;
            }
        }
    }

    fn slot_blocks(&self) -> usize {
        usize::from(self.ram[34]) + usize::from(self.ram[46])
    }

    /// What the firmware does with one report, and the reply it sends.
    fn execute(&mut self, report: &[u8; REQUEST_LEN], ignore_config: bool) -> Vec<u8> {
        let (cmd, len) = (report[3], usize::from(report[4]));
        let pos = u32::from_le_bytes([report[5], report[6], report[7], 0]) as usize;
        let data = &report[8..(8 + len).min(REQUEST_LEN)];
        let mut reply = report[..REPLY_LEN].to_vec();
        match cmd {
            0x01 => {}
            0x02 => self.frozen = false,
            0x03 | 0x05 => {
                let block = if cmd == 0x03 {
                    &self.device_block
                } else {
                    &self.record
                };
                let mut buffer = [0u8; 56];
                buffer.copy_from_slice(&report[8..]);
                if pos <= 63 {
                    for (i, cell) in buffer.iter_mut().take(len).enumerate() {
                        *cell = block.get(pos + i).copied().unwrap_or(0xFF);
                    }
                }
                reply[4..8].copy_from_slice(&buffer[..4]);
            }
            0x06 => {
                if pos <= 63 && !ignore_config {
                    if pos == 0 {
                        self.record = [0xFF; RECORD_LEN];
                    }
                    for (i, &b) in data.iter().enumerate() {
                        if let Some(cell) = self.record.get_mut(pos + i) {
                            *cell &= b;
                        }
                    }
                    self.config_writes += 1;
                    self.reload();
                }
            }
            0x21 => {
                if 0x26_0000 + pos < FLASH_SIZE {
                    self.program(0x26_0000 + pos, data);
                }
            }
            0x22 => {
                let end = 38 + self.slot_blocks();
                if pos == 0 {
                    if end > 38 {
                        self.violations.push(format!(
                            "startup erase with slot counts {} + {}",
                            self.ram[34], self.ram[46]
                        ));
                    }
                    for block in 4..end {
                        self.erase(block);
                    }
                    self.frozen = true;
                }
                if 0x04_0000 + pos < end * BLOCK as usize {
                    self.program(0x04_0000 + pos, data);
                }
            }
            0x23 => {
                if !self.frozen {
                    for block in 38..38 + (self.slot_blocks() % 256).min(90) {
                        self.erase(block);
                    }
                    self.frozen = true;
                }
            }
            0x24 => {
                if pos == 0 {
                    for block in 0..4 {
                        self.erase(block);
                    }
                    self.frozen = true;
                }
                if pos < 0x04_0000 {
                    self.program(pos, data);
                }
            }
            other => {
                self.violations
                    .push(format!("unknown command {other:#04x}"));
                reply[7] = 0xFF;
            }
        }
        reply
    }

    /// The main loop's next pass after a config write: load the stored record and act on what
    /// changed.
    fn reload(&mut self) {
        if self.record[0] >= 2 {
            // The firmware discards such a record and saves its previous settings again.
            self.record = self.ram;
            return;
        }
        if self.record[35..38] != self.ram[35..38] {
            let mut time = [0u8; 7];
            time.copy_from_slice(&self.record[35..42]);
            self.clock_sets.push(time);
        }
        self.ram = self.record;
    }
}

impl Transport for MockKeyboard {
    fn write(&mut self, report: &[u8; REQUEST_LEN]) -> Result<(), UsbError> {
        let index = self.written.len();
        let fault = self
            .faults
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, f)| f.clone());
        if fault == Some(Fault::WriteError) {
            // Counted, so later fault positions stay where the test put them.
            self.written.push(*report);
            return Err(UsbError::Io("mock: the write failed".into()));
        }
        if !self.replies.is_empty() {
            self.violations.push(format!(
                "report {index} was written while a reply was unread"
            ));
        }
        self.written.push(*report);
        if report[0] != REPORT_ID {
            self.violations
                .push(format!("report {index} starts with {:#04x}", report[0]));
            return Ok(());
        }
        let reply = self.execute(report, fault == Some(Fault::IgnoreConfigWrite));
        match fault {
            Some(Fault::NoReply) => {}
            Some(Fault::Garbage(bytes)) => self.replies.push_back(bytes),
            Some(Fault::Status(status)) => {
                let mut reply = report[..REPLY_LEN].to_vec();
                reply[7] = status;
                self.replies.push_back(reply);
            }
            Some(Fault::KeyPress(byte, value)) => {
                self.record[byte] = value;
                self.ram[byte] = value;
                self.replies.push_back(reply);
            }
            _ => self.replies.push_back(reply),
        }
        Ok(())
    }

    fn read(&mut self, _timeout: Duration) -> Result<Option<Vec<u8>>, UsbError> {
        Ok(self.replies.pop_front())
    }

    fn pause(&mut self, d: Duration) {
        self.pauses.push(d);
    }
}

/// A mock keyboard that outlives the connections to it, the way a real one does: each job of a
/// [`crate::usb::Worker`] opens it afresh, and a test can look at it afterwards.
#[derive(Clone, Default)]
pub struct SharedMock(pub std::sync::Arc<std::sync::Mutex<MockKeyboard>>);

impl SharedMock {
    pub fn new(keyboard: MockKeyboard) -> SharedMock {
        SharedMock(std::sync::Arc::new(std::sync::Mutex::new(keyboard)))
    }

    /// Looks at, or changes, the keyboard.
    pub fn with<R>(&self, f: impl FnOnce(&mut MockKeyboard) -> R) -> R {
        f(&mut self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    /// An opener for [`crate::usb::Worker::spawn`].
    pub fn opener(&self) -> crate::usb::worker::Open {
        let shared = self.clone();
        Box::new(move || {
            Ok(crate::usb::Opened {
                transport: Box::new(shared.clone()),
                found: None,
            })
        })
    }
}

impl Transport for SharedMock {
    fn write(&mut self, report: &[u8; REQUEST_LEN]) -> Result<(), UsbError> {
        self.with(|kb| kb.write(report))
    }
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, UsbError> {
        self.with(|kb| kb.read(timeout))
    }
    fn pause(&mut self, d: Duration) {
        self.with(|kb| kb.pause(d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::Link;

    #[test]
    fn stale_reports_are_drained_before_the_first_exchange() {
        let mut link = Link::new(MockKeyboard::new().with_stale_replies(3)).unwrap();
        let record = link.read_config().unwrap();
        assert_eq!(record, MockKeyboard::new().config());
        assert!(link.transport().violations.is_empty());

        match Link::new(MockKeyboard::new().with_stale_replies(17)) {
            Err(UsbError::Io(e)) => assert!(e.contains("another program"), "{e}"),
            other => panic!(
                "a flood of stale reports is an error, got {:?}",
                other.map(|_| ())
            ),
        }
    }

    #[test]
    fn the_mock_reads_like_the_firmware_outside_the_normal_positions() {
        let mut kb = MockKeyboard::new();
        // Position 62 with length 4 reads past the record: FF there.
        let mut report = [0u8; 64];
        report[..8].copy_from_slice(&[0x04, 0, 0, 0x05, 4, 62, 0, 0]);
        kb.write(&report).unwrap();
        assert_eq!(
            kb.read(Duration::ZERO).unwrap().unwrap()[4..],
            [0x00, 0x00, 0xFF, 0xFF]
        );
        // A record with 2 or more in byte 0 is dropped.
        let before = kb.record;
        report[..8].copy_from_slice(&[0x04, 0, 0, 0x06, 50, 0, 0, 0]);
        report[8] = 2;
        kb.write(&report).unwrap();
        assert_eq!(kb.record, before);
        // An unknown command is answered with FF and noted.
        kb.read(Duration::ZERO).unwrap();
        report[..8].copy_from_slice(&[0x04, 0, 0, 0x07, 0, 0, 0, 0]);
        kb.write(&report).unwrap();
        assert_eq!(kb.read(Duration::ZERO).unwrap().unwrap()[7], 0xFF);
        assert_eq!(kb.violations.len(), 1);
    }
}
