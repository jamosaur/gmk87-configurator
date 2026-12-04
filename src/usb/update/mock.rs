//! A keyboard's update receiver that is not there: a [`Transport`] that does what the firmware
//! does with report 5 (section 3), over a flash of two banks where programming can only clear
//! bits, so every path of an update is tested without hardware.

use super::packet::{crc16, crc32};
use super::{BANK, BLOCK, RECORD, REPORT_ID, REPORT_LEN, Release};
use crate::usb::UsbError;
use crate::usb::transport::{Found, Opened, Transport};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SECTOR: usize = 4096;
const KNLT: &[u8; 4] = b"KNLT";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateFault {
    /// Carry the report out and send nothing back.
    NoReply,
    /// Reply with these bytes.
    Garbage(Vec<u8>),
    /// The write fails: the cable was pulled.
    Unplugged,
    /// One bit of the report changes on the way to the keyboard.
    Corrupt,
    /// The keyboard's two minutes are over: result 13 instead of an answer.
    TimedOut,
}

pub struct MockUpdater {
    /// Both banks: 0x00000 and 0x40000.
    pub flash: Vec<u8>,
    /// Where the running image is.
    pub running: usize,
    in_progress: bool,
    position: usize,
    size: usize,
    last_index: u16,
    block0: [u8; BLOCK],
    block2: [u8; BLOCK],
    replies: VecDeque<Vec<u8>>,
    /// Every report written, in order.
    pub written: Vec<[u8; REPORT_LEN]>,
    /// Faults by the number of the write they strike, counted from 0.
    pub faults: Vec<(usize, UpdateFault)>,
    /// Key reports waiting to be read before anything else.
    pub strays: usize,
    /// It restarted, or was unplugged, and is not on USB.
    pub gone: bool,
    /// Looks at the device list that still find it gone after a restart.
    pub away_for: u32,
    away: u32,
    pub restarts: u32,
    /// Neither bank has a boot mark: it will not start again.
    pub dead: bool,
    restart_due: bool,
}

impl MockUpdater {
    /// A keyboard running `release` from bank 0.
    pub fn running(release: Release) -> MockUpdater {
        let mut flash = vec![0xFF; 2 * BANK];
        flash[..release.bytes().len()].copy_from_slice(release.bytes());
        MockUpdater::with_flash(flash)
    }

    /// A keyboard running whatever is in bank 0 of `flash`.
    pub fn with_flash(flash: Vec<u8>) -> MockUpdater {
        MockUpdater {
            flash,
            running: 0,
            in_progress: false,
            position: 0,
            size: 0,
            last_index: 0,
            block0: [0; BLOCK],
            block2: [0; BLOCK],
            replies: VecDeque::new(),
            written: Vec::new(),
            faults: Vec::new(),
            strays: 0,
            gone: false,
            away_for: 2,
            away: 0,
            restarts: 0,
            dead: false,
            restart_due: false,
        }
    }

    fn target(&self) -> usize {
        if self.running == 0 { BANK } else { 0 }
    }

    /// The running image.
    pub fn image(&self) -> &[u8] {
        let at = self.running;
        let size = u32::from_le_bytes([
            self.flash[at + 0x18],
            self.flash[at + 0x19],
            self.flash[at + 0x1A],
            self.flash[at + 0x1B],
        ]) as usize;
        &self.flash[at..at + size.clamp(8, BANK)]
    }

    pub fn running_crc(&self) -> u32 {
        let image = self.image();
        let n = image.len();
        u32::from_le_bytes([image[n - 4], image[n - 3], image[n - 2], image[n - 1]])
    }

    /// The version the USB descriptor of the running image gives.
    pub fn bcd(&self) -> u16 {
        Release::from_crc(self.running_crc()).map_or(0, Release::bcd)
    }

    /// Reports written since the last look, by their second and third bytes.
    pub fn count(&self, cmd: u8) -> usize {
        self.written.iter().filter(|r| r[1] == cmd).count()
    }

    fn erase(&mut self, at: usize) {
        let sector = at / SECTOR * SECTOR;
        self.flash[sector..sector + SECTOR].fill(0xFF);
    }

    fn program(&mut self, at: usize, data: &[u8]) {
        for (cell, byte) in self.flash[at..].iter_mut().zip(data) {
            *cell &= byte;
        }
    }

    /// Section 3.8: the result goes out and the keyboard restarts.
    fn status(&mut self, code: u8) {
        let mut report = vec![0xA5; REPORT_LEN];
        report[..7].copy_from_slice(&[REPORT_ID, 0x02, 0x03, 0x00, 0x06, 0xFF, code]);
        self.replies.push_back(report);
        self.restart_due = true;
    }

    /// The boot ROM's choice: the first bank with a boot mark.
    pub fn restart(&mut self) {
        self.restart_due = false;
        self.in_progress = false;
        self.replies.clear();
        self.restarts += 1;
        self.gone = true;
        self.away = self.away_for;
        match [0, BANK]
            .into_iter()
            .find(|&bank| &self.flash[bank + 0x20..bank + 0x24] == KNLT)
        {
            Some(bank) => self.running = bank,
            None => self.dead = true,
        }
    }

    /// Pulls the cable and puts it back.
    pub fn replug(&mut self) {
        self.restart();
        self.gone = self.dead;
    }

    /// One look at the device list: after a restart the keyboard is away for a few of them.
    pub fn listed(&mut self) -> bool {
        if self.gone && !self.dead {
            if self.away == 0 {
                self.gone = false;
            } else {
                self.away -= 1;
            }
        }
        !self.gone
    }

    fn start(&mut self, report: &[u8; REPORT_LEN]) {
        self.in_progress = true;
        self.position = 0;
        self.size = 0;
        self.last_index = 0;
        self.replies.clear();
        self.erase(self.target());
        self.replies.push_back(report.to_vec());
    }

    fn data(&mut self, report: &[u8; REPORT_LEN], len: usize) {
        if !len.is_multiple_of(RECORD) || 4 + len > REPORT_LEN {
            return self.status(9);
        }
        let mut echo = *report;
        for at in (4..4 + len).step_by(RECORD) {
            let record = &report[at..at + RECORD];
            let index = u16::from_le_bytes([record[0], record[1]]);
            if crc16(&record[..18]) != u16::from_le_bytes([record[18], record[19]]) {
                return self.status(3);
            }
            let mut block = [0u8; BLOCK];
            block.copy_from_slice(&record[2..18]);
            if index == 0 {
                // Held back until End: without block 0 the bank cannot start.
                self.block0 = block;
                self.position += BLOCK;
                self.last_index = 0;
                continue;
            }
            if index != self.last_index.wrapping_add(1) {
                return self.status(1);
            }
            self.last_index = index;
            if index == 1 {
                self.size = u32::from_le_bytes([block[8], block[9], block[10], block[11]]) as usize;
                if self.size > BANK {
                    return self.status(11);
                }
            }
            if index == 2 {
                self.block2 = block;
                if block[0] == 0x4B {
                    block[0] = 0xFF;
                    echo[at + 2] = 0xFF;
                }
            }
            if self.position > self.size {
                return self.status(11);
            }
            if self.position.is_multiple_of(SECTOR) {
                self.erase(self.target() + self.position);
            }
            self.program(self.target() + self.position, &block);
            self.position += BLOCK;
        }
        self.replies.push_back(echo.to_vec());
    }

    /// Section 3.7.
    fn end(&mut self) {
        let target = self.target();
        if &self.block2[..4] != KNLT {
            return self.status(10);
        }
        if self.size < 4 || self.size - 4 != usize::from(self.last_index) * BLOCK {
            return self.status(11);
        }
        let block0 = self.block0;
        self.program(target, &block0);
        if self.flash[target..target + BLOCK] != block0 {
            self.erase(target);
            return self.status(4);
        }
        let mut image = self.flash[target..target + self.size].to_vec();
        image[0x20] = 0x4B;
        let stored = u32::from_le_bytes([
            image[self.size - 4],
            image[self.size - 3],
            image[self.size - 2],
            image[self.size - 1],
        ]);
        let matches = crc32(&image[..self.size - 4]) == stored;
        self.program(target + 0x20, &[0x4B]);
        if !matches {
            self.erase(target);
            return self.status(7);
        }
        let old = self.running;
        self.program(old + 0x20, &[0x00]);
        self.status(0);
    }

    fn handle(&mut self, report: &[u8; REPORT_LEN]) {
        if report[0] != REPORT_ID {
            return;
        }
        let len = usize::from(u16::from_le_bytes([report[2], report[3]]));
        match report[1] {
            1 => {
                let mut reply = report.to_vec();
                if len == 0 {
                    reply[2] = 8;
                    let version = [
                        self.image()[2],
                        self.image()[3],
                        self.image()[4],
                        self.image()[5],
                    ];
                    reply[4..8].copy_from_slice(&version);
                    reply[8..12].copy_from_slice(&self.running_crc().to_le_bytes());
                }
                self.replies.push_back(reply);
            }
            2 if len == 2 && report[4..6] == [0x01, 0xFF] => self.start(report),
            2 if len == 6 && report[4..6] == [0x02, 0xFF] => self.end(),
            2 => self.data(report, len),
            _ => {}
        }
    }
}

impl Transport for MockUpdater {
    fn write(&mut self, report: &[u8; REPORT_LEN]) -> Result<(), UsbError> {
        let n = self.written.len();
        let fault = self
            .faults
            .iter()
            .position(|(at, _)| *at == n)
            .map(|i| self.faults.remove(i).1);
        if self.gone || fault == Some(UpdateFault::Unplugged) {
            self.gone = true;
            return Err(UsbError::Io(
                "writing to the keyboard: No such device".into(),
            ));
        }
        self.written.push(*report);
        let mut report = *report;
        match fault {
            Some(UpdateFault::Corrupt) => report[9] ^= 0x10,
            Some(UpdateFault::TimedOut) => {
                self.status(13);
                return Ok(());
            }
            _ => {}
        }
        let before = self.replies.len();
        self.handle(&report);
        match fault {
            Some(UpdateFault::NoReply) => self.replies.truncate(before),
            Some(UpdateFault::Garbage(bytes)) => {
                self.replies.truncate(before);
                self.replies.push_back(bytes);
            }
            _ => {}
        }
        Ok(())
    }

    fn read(&mut self, _timeout: Duration) -> Result<Option<Vec<u8>>, UsbError> {
        if self.gone {
            return Err(UsbError::Io(
                "reading from the keyboard: No such device".into(),
            ));
        }
        if self.strays > 0 {
            self.strays -= 1;
            // An NKRO key report: number 1 and 15 bytes of keys.
            return Ok(Some(vec![0x01; 16]));
        }
        let reply = self.replies.pop_front();
        if self.restart_due && self.replies.is_empty() {
            self.restart();
        }
        Ok(reply)
    }

    fn pause(&mut self, _: Duration) {}
}

/// A mock that a worker thread and a test both hold.
#[derive(Clone)]
pub struct SharedUpdater {
    pub keyboard: Arc<Mutex<MockUpdater>>,
}

impl SharedUpdater {
    pub fn new(keyboard: MockUpdater) -> SharedUpdater {
        SharedUpdater {
            keyboard: Arc::new(Mutex::new(keyboard)),
        }
    }

    /// Looks at, or changes, the keyboard.
    pub fn with<R>(&self, f: impl FnOnce(&mut MockUpdater) -> R) -> R {
        f(&mut self
            .keyboard
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    fn found(kb: &MockUpdater) -> Found {
        Found {
            path: "mock".into(),
            firmware_version: kb.bcd(),
            manufacturer: None,
            product: None,
            interface: Some(super::INTERFACE),
        }
    }

    /// The opener and the device list a worker wants.
    pub fn access(&self) -> crate::usb::worker::UpdateAccess {
        let (opens, lists) = (self.clone(), self.clone());
        crate::usb::worker::UpdateAccess {
            open: Box::new(move || {
                let found = opens
                    .with(|kb| (!kb.gone).then(|| SharedUpdater::found(kb)))
                    .ok_or(UsbError::NotFound)?;
                Ok(Opened {
                    transport: Box::new(opens.clone()),
                    found: Some(found),
                })
            }),
            find: Box::new(move || {
                Ok(lists.with(|kb| {
                    if kb.listed() {
                        vec![SharedUpdater::found(kb)]
                    } else {
                        Vec::new()
                    }
                }))
            }),
        }
    }
}

impl Transport for SharedUpdater {
    fn write(&mut self, report: &[u8; REPORT_LEN]) -> Result<(), UsbError> {
        self.with(|kb| kb.write(report))
    }
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, UsbError> {
        self.with(|kb| kb.read(timeout))
    }
    fn pause(&mut self, _: Duration) {}
}
