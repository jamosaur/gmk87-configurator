//! A keyboard's VIA interface that is not there (section 7.12): a [`ViaTransport`] that behaves
//! like the firmware of V0111 / V0112 as section 4 describes it, **deviations from standard VIA
//! included**, so every operation and every refusal is tested without hardware. V0104's
//! differences are modelled for the commands this program can send.

use super::keymap::{Keymap, Turn};
use super::transport::{OpenedVia, ViaTransport};
use super::{Firmware, KEYMAP_BYTES, LAYER_BYTES, LAYERS, MACRO_BYTES, PACKET_LEN};
use crate::usb::UsbError;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SECTOR: usize = 4096;

/// One 4 KB sector used as an append log. Programming can only clear bits; erasing sets all.
#[derive(Clone, Debug)]
pub struct FlashLog {
    pub sector: Vec<u8>,
    /// Where the newest record starts.
    pub position: usize,
    pub record: usize,
    /// A position above this erases the sector and starts again at 0.
    pub limit: usize,
    pub programs: usize,
    pub erases: usize,
}

impl FlashLog {
    fn new(record: usize, limit: usize, first: &[u8]) -> FlashLog {
        let mut log = FlashLog {
            sector: vec![0xFF; SECTOR],
            position: 0,
            record,
            limit,
            programs: 0,
            erases: 0,
        };
        log.program(first);
        log.programs = 0;
        log
    }

    fn advance(&mut self) {
        self.position += self.record;
        if self.position > self.limit {
            self.sector.fill(0xFF);
            self.erases += 1;
            self.position = 0;
        }
    }

    fn program(&mut self, data: &[u8]) {
        for (cell, byte) in self.sector[self.position..].iter_mut().zip(data) {
            *cell &= byte;
        }
        self.programs += 1;
    }

    /// `len` bytes from byte `at` of the newest record, running on into what follows it.
    fn read(&self, at: usize, len: usize) -> Vec<u8> {
        (0..len)
            .map(|i| {
                self.sector
                    .get(self.position + at + i)
                    .copied()
                    .unwrap_or(0xFF)
            })
            .collect()
    }

    pub fn newest(&self) -> Vec<u8> {
        self.read(0, self.record)
    }

    /// What the firmware's start-up search finds: the record before the first empty slot.
    fn find_newest(&mut self) {
        let slots = (0..=self.limit).step_by(self.record);
        let empty = slots.clone().find(|&p| self.sector[p..p + 4] == [0xFF; 4]);
        self.position = match empty {
            Some(first) => first.saturating_sub(self.record),
            None => slots.last().unwrap_or(0),
        };
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViaFault {
    /// Carry the command out and send nothing.
    NoReply,
    /// Reply with these bytes.
    Garbage(Vec<u8>),
    /// The write itself fails.
    WriteError,
    /// Echo a `05` or `0F` without carrying it out.
    DropWrite,
    /// Before this packet, a key goes down or up.
    Matrix(u8, u8, bool),
    /// Before this packet, one knob step.
    Knob(Turn),
}

pub struct MockVia {
    pub firmware: Firmware,
    /// Config byte 49 in the keyboard's RAM.
    pub protocol: u8,
    /// The RAM key map.
    pub layers: [u8; KEYMAP_BYTES],
    /// Sectors 0x84000 to 0x87000: 240-byte records.
    pub layer_logs: [FlashLog; LAYERS],
    pub macro_stage: [u8; MACRO_BYTES],
    /// V0104's running position.
    pub macro_counter: usize,
    /// Sector 0x8A000: 512-byte records.
    pub macro_log: FlashLog,
    pub matrix: [u8; 30],
    /// The firmware's packet buffer: what a reply is sent from.
    pub buffer: [u8; PACKET_LEN],
    /// Every packet received.
    pub written: Vec<[u8; PACKET_LEN]>,
    pub pauses: Vec<Duration>,
    /// What a correct host never does.
    pub violations: Vec<String>,
    replies: VecDeque<Vec<u8>>,
    faults: Vec<(usize, ViaFault)>,
}

impl MockVia {
    /// A V0112 keyboard in its factory state, config byte 49 = 11.
    pub fn new() -> MockVia {
        MockVia::with(Firmware::V0112, 11)
    }

    pub fn with(firmware: Firmware, protocol: u8) -> MockVia {
        let keymap = Keymap::factory();
        let layers = *keymap.bytes();
        let log = |layer: usize| {
            FlashLog::new(
                LAYER_BYTES,
                3600,
                &layers[layer * LAYER_BYTES..(layer + 1) * LAYER_BYTES],
            )
        };
        MockVia {
            firmware,
            protocol: if firmware == Firmware::V0104 {
                9
            } else {
                protocol
            },
            layers,
            layer_logs: [log(0), log(1), log(2), log(3)],
            macro_stage: [0; MACRO_BYTES],
            macro_counter: 0,
            macro_log: FlashLog::new(MACRO_BYTES, 3328, &[0; MACRO_BYTES]),
            matrix: [0; 30],
            buffer: [0; PACKET_LEN],
            written: Vec::new(),
            pauses: Vec::new(),
            violations: Vec::new(),
            replies: VecDeque::new(),
            faults: Vec::new(),
        }
    }

    /// Something goes wrong at the `index`-th packet written (from 0).
    pub fn fault(mut self, index: usize, fault: ViaFault) -> MockVia {
        self.faults.push((index, fault));
        self
    }

    /// Reports another program left unread.
    pub fn with_stale_replies(mut self, n: usize) -> MockVia {
        self.replies.extend((0..n).map(|_| vec![0xEE; PACKET_LEN]));
        self
    }

    /// The first bytes of every packet received: the commands, in order.
    pub fn commands(&self) -> Vec<u8> {
        self.written.iter().map(|p| p[0]).collect()
    }

    /// The key map as the newest flash records hold it: what `12` reads.
    pub fn stored_keymap(&self) -> Keymap {
        let bytes: Vec<u8> = self.layer_logs.iter().flat_map(FlashLog::newest).collect();
        Keymap::from_bytes(bytes.try_into().expect("four layers"))
    }

    pub fn stored_macros(&self) -> Vec<u8> {
        self.macro_log.newest()
    }

    /// Puts a macro record in the flash, as an earlier write would have.
    pub fn store_macros(&mut self, image: &[u8; MACRO_BYTES]) {
        self.macro_log.advance();
        self.macro_log.program(image);
    }

    pub fn press(&mut self, row: u8, col: u8, down: bool) {
        let (byte, bit) = if col < 8 {
            (2 * usize::from(row) + 1, col)
        } else {
            (2 * usize::from(row), col - 8)
        };
        if down {
            self.matrix[byte] |= 1 << bit;
        } else {
            self.matrix[byte] &= !(1 << bit);
        }
    }

    pub fn turn(&mut self, turn: Turn) {
        self.press(7, if turn == Turn::Clockwise { 1 } else { 0 }, true);
    }

    /// Unplugged and plugged in again: the RAM is gone, and each log is searched for its
    /// newest record the way the firmware does at start-up.
    pub fn restart(&mut self) {
        for (layer, log) in self.layer_logs.iter_mut().enumerate() {
            log.find_newest();
            self.layers[layer * LAYER_BYTES..(layer + 1) * LAYER_BYTES]
                .copy_from_slice(&log.newest());
        }
        self.macro_log.find_newest();
        self.macro_stage = [0; MACRO_BYTES];
        self.macro_counter = 0;
        self.matrix = [0; 30];
        self.replies.clear();
    }

    fn not_implemented(&mut self, command: u8) {
        self.buffer[0] = 0x01;
        self.buffer[2] = 0x09;
        self.violations
            .push(format!("command {command:02X} has no handler"));
    }

    fn append_layer(&mut self, layer: usize) {
        self.layer_logs[layer].advance();
        let ram = self.layers[layer * LAYER_BYTES..(layer + 1) * LAYER_BYTES].to_vec();
        self.layer_logs[layer].program(&ram);
    }

    /// `05` (and `13`, which is the same code): section 4.7.
    fn set_keycode(&mut self, b: &[u8; PACKET_LEN]) {
        let (layer, row, col) = (usize::from(b[1]), usize::from(b[2]), usize::from(b[3]));
        let t = 2 * (layer * 120 + row * 15 + col);
        if t > 959 {
            return;
        }
        if layer > 3 || row > 7 || col > 14 {
            self.violations.push(format!(
                "key write outside the map: layer {layer}, row {row}, column {col}"
            ));
        }
        // The layer comes from the product, the place in it from row and column alone.
        let (log, place) = (t / LAYER_BYTES, ((row * 15 + col) & 127) * 2);
        let at = layer.min(3) * LAYER_BYTES + place;
        match self.layers.get_mut(at..at + 2) {
            Some(cells) => cells.copy_from_slice(&b[4..6]),
            None => self
                .violations
                .push("key write behind the last layer".into()),
        }
        if b[4..6] == [0xFF; 2] {
            self.violations.push("key code FFFF stored".into());
        }
        self.append_layer(log);
    }

    /// `0F`: section 4.19, with the size rule as the firmware has it.
    fn macro_write(&mut self, b: &[u8; PACKET_LEN]) {
        let offset = usize::from(u16::from_be_bytes([b[1], b[2]]));
        if self.firmware == Firmware::V0104 {
            self.violations.push("macro write on V0104".into());
            return;
        }
        if offset == 511 {
            if b[4] != 0 {
                self.macro_stage = [0; MACRO_BYTES];
            } else {
                let stage = self.macro_stage;
                if self.macro_log.newest().iter().any(|&cell| cell != 0xFF) {
                    self.violations
                        .push("macro commit onto a record that is already programmed".into());
                }
                self.macro_log.program(&stage);
            }
            return;
        }
        if offset > 511 {
            self.violations
                .push(format!("macro write at offset {offset}"));
            return;
        }
        if offset == 0 {
            self.macro_log.advance();
        }
        let count = match b[3] {
            size @ 28.. => usize::from(size),
            size => usize::from(size.wrapping_sub(14)),
        };
        if b[3] != 28 {
            self.violations.push(format!(
                "macro data with size byte {:02X}: {count} bytes are copied",
                b[3]
            ));
        }
        for i in 0..count {
            let byte = b.get(4 + i).copied().unwrap_or_else(|| {
                if i == 28 {
                    self.violations
                        .push("macro data copied from behind the packet".into());
                }
                0xEE
            });
            match self.macro_stage.get_mut(offset + i) {
                Some(cell) => *cell = byte,
                None => {
                    self.violations
                        .push("macro data written behind the staging buffer".into());
                    break;
                }
            }
        }
    }

    fn handle(&mut self, b: &[u8; PACKET_LEN], dropped: bool) {
        self.buffer = *b;
        let old = self.firmware == Firmware::V0104;
        match b[0] {
            0x01 => self.buffer[2] = if old { 9 } else { self.protocol },
            0x02 => {
                self.buffer[1] = if old { 3 } else { 4 };
                self.buffer[2..].copy_from_slice(&self.matrix);
                // A knob step shows in one reply only.
                self.matrix[15] &= !0b11;
            }
            0x05 if dropped => {}
            0x05 => self.set_keycode(b),
            0x13 => {
                self.violations
                    .push("command 13 is never to be sent".into());
                if old {
                    self.not_implemented(0x13);
                } else {
                    self.set_keycode(b);
                }
            }
            0x0C => self.buffer[1] = 0x10,
            0x0D => self.buffer[1..3].copy_from_slice(&[0x02, 0x00]),
            0x11 => self.buffer[1] = 0x04,
            0x0E | 0x12 => {
                let (offset, size) = (
                    usize::from(u16::from_be_bytes([b[1], b[2]])),
                    usize::from(b[3]),
                );
                if size > 28 {
                    self.violations
                        .push(format!("a read of {size} bytes overruns the packet buffer"));
                }
                let size = size.min(28);
                let data = if b[0] == 0x12 {
                    if offset > 959 {
                        return;
                    }
                    if offset % LAYER_BYTES + size > LAYER_BYTES {
                        self.violations.push(format!(
                            "key map read across the end of a layer at {offset}"
                        ));
                    }
                    self.layer_logs[offset / LAYER_BYTES].read(offset % LAYER_BYTES, size)
                } else if old {
                    // V0104's stub.
                    if b[2] == 0x00 && b[3] == 0x1C {
                        self.buffer[4..15].copy_from_slice(b"qwertyuip\n\n");
                    }
                    return;
                } else {
                    if offset > 511 {
                        return;
                    }
                    if offset + size > MACRO_BYTES {
                        self.violations
                            .push(format!("macro read past the end of the buffer at {offset}"));
                    }
                    self.macro_log.read(offset, size)
                };
                self.buffer[4..4 + size].copy_from_slice(&data);
            }
            0x0F if dropped => {}
            0x0F => self.macro_write(b),
            0x10 => self
                .violations
                .push("command 10 is never to be sent".into()),
            other => self.not_implemented(other),
        }
    }
}

impl Default for MockVia {
    fn default() -> MockVia {
        MockVia::new()
    }
}

impl ViaTransport for MockVia {
    fn write(&mut self, packet: &[u8; PACKET_LEN]) -> Result<(), UsbError> {
        let index = self.written.len();
        let faults: Vec<ViaFault> = self
            .faults
            .iter()
            .filter(|(at, _)| *at == index)
            .map(|(_, f)| f.clone())
            .collect();
        if faults.contains(&ViaFault::WriteError) {
            return Err(UsbError::Io(
                "writing to the keyboard: the mock refuses".into(),
            ));
        }
        if !self.replies.is_empty() {
            self.violations
                .push(format!("packet {index} written while a reply was unread"));
        }
        for fault in &faults {
            match fault {
                ViaFault::Matrix(row, col, down) => self.press(*row, *col, *down),
                ViaFault::Knob(turn) => self.turn(*turn),
                _ => {}
            }
        }
        self.written.push(*packet);
        self.handle(packet, faults.contains(&ViaFault::DropWrite));
        if let Some(ViaFault::Garbage(bytes)) =
            faults.iter().find(|f| matches!(f, ViaFault::Garbage(_)))
        {
            self.replies.push_back(bytes.clone());
        } else if !faults.contains(&ViaFault::NoReply) {
            self.replies.push_back(self.buffer.to_vec());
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

/// A mock that outlives the connections to it, the way a real keyboard does: each job of a
/// worker opens it afresh, and a test can look at it afterwards. It can be unplugged.
#[derive(Clone)]
pub struct SharedVia {
    pub keyboard: Arc<Mutex<MockVia>>,
    plugged: Arc<AtomicBool>,
}

impl SharedVia {
    pub fn new(keyboard: MockVia) -> SharedVia {
        SharedVia {
            keyboard: Arc::new(Mutex::new(keyboard)),
            plugged: Arc::new(AtomicBool::new(true)),
        }
    }

    /// Looks at, or changes, the keyboard.
    pub fn with<R>(&self, f: impl FnOnce(&mut MockVia) -> R) -> R {
        f(&mut self
            .keyboard
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    pub fn unplug(&self) {
        self.plugged.store(false, Ordering::SeqCst);
    }

    /// Plugs it back in: the keyboard starts afresh.
    pub fn plug_in(&self) {
        self.with(MockVia::restart);
        self.plugged.store(true, Ordering::SeqCst);
    }

    /// The opener and the presence check a worker wants.
    pub fn access(&self) -> crate::usb::worker::ViaAccess {
        let (shared, plugged) = (self.clone(), self.plugged.clone());
        crate::usb::worker::ViaAccess {
            open: Box::new(move || {
                if !shared.plugged.load(Ordering::SeqCst) {
                    return Err(UsbError::NotFound);
                }
                let firmware_version = shared.with(|kb| kb.firmware.bcd());
                Ok(OpenedVia {
                    transport: Box::new(shared.clone()),
                    firmware_version,
                    found: None,
                })
            }),
            present: Box::new(move || Ok(plugged.load(Ordering::SeqCst))),
        }
    }
}

impl ViaTransport for SharedVia {
    fn write(&mut self, packet: &[u8; PACKET_LEN]) -> Result<(), UsbError> {
        self.with(|kb| kb.write(packet))
    }
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, UsbError> {
        self.with(|kb| kb.read(timeout))
    }
    /// Not recorded, and a real moment long: a worker that polls this keyboard must not spin.
    fn pause(&mut self, _: Duration) {
        std::thread::sleep(Duration::from_millis(1));
    }
}
