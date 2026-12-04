//! The key map: 4 layers of 120 key codes, addressed by matrix position (section 4.4), and the
//! live state of the key matrix (section 4.3).

use super::keycode::Keycode;
use super::{COLS, Firmware, KEYMAP_BYTES, KEYS_PER_LAYER, LAYER_BYTES, LAYERS, ROWS};
use crate::usb::UsbError;

/// One of the knob's two directions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Turn {
    Anticlockwise,
    Clockwise,
}

/// A position in the key map. Cannot hold an out-of-range value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyAddr {
    layer: u8,
    row: u8,
    col: u8,
}

impl KeyAddr {
    /// (6,14): the Win/Mac slide switch, read as a key. Never written.
    pub const SLIDE_SWITCH_INDEX: usize = 104;
    /// (5,10) on a factory keyboard.
    pub const FN_INDEX: usize = 85;
    /// (0,14): mute at the factory, and probably the knob's push switch (it has no light).
    pub const KNOB_PRESS: (u8, u8) = (0, 14);

    pub fn new(layer: u8, row: u8, col: u8) -> Result<KeyAddr, UsbError> {
        if usize::from(layer) >= LAYERS || usize::from(row) >= ROWS || usize::from(col) >= COLS {
            return Err(UsbError::Invalid(format!(
                "no key at layer {layer}, row {row}, column {col}"
            )));
        }
        Ok(KeyAddr { layer, row, col })
    }

    /// The knob's entries: row 7, column 0 (anticlockwise) and 1 (clockwise).
    pub fn knob(layer: u8, turn: Turn) -> Result<KeyAddr, UsbError> {
        KeyAddr::new(layer, 7, if turn == Turn::Clockwise { 1 } else { 0 })
    }

    pub fn from_index(layer: u8, index: usize) -> Result<KeyAddr, UsbError> {
        KeyAddr::new(layer, (index / COLS).min(255) as u8, (index % COLS) as u8)
    }

    pub fn layer(self) -> u8 {
        self.layer
    }
    pub fn row(self) -> u8 {
        self.row
    }
    pub fn col(self) -> u8 {
        self.col
    }
    /// The place in the layer, 0 to 119.
    pub fn index(self) -> usize {
        usize::from(self.row) * COLS + usize::from(self.col)
    }
    pub fn global(self) -> usize {
        usize::from(self.layer) * KEYS_PER_LAYER + self.index()
    }
    /// The byte offset in the 960-byte key map.
    pub fn offset(self) -> u16 {
        2 * self.global() as u16
    }
    pub fn is_slide_switch(self) -> bool {
        self.index() == KeyAddr::SLIDE_SWITCH_INDEX
    }
}

/// For each matrix position of rows 0 to 5, the key's place in the chain of lights, which is
/// also its place in [`crate::lights::layout::keys`]: the firmware's own table (image offset
/// 0x1F72C). `0xFF` where there is no light: (0,14), probably the knob's push switch, and four
/// positions that are probably without a switch.
pub const LIGHT_OF_MATRIX: [[u8; COLS]; 6] = [
    [
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0xFF,
    ],
    [
        0x0E, 0x0F, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1C,
    ],
    [
        0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2A, 0x2B, 0x2C, 0x2D,
    ],
    [
        0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x3B, 0xFF, 0x3C, 0x1E,
    ],
    [
        0x3D, 0xFF, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0xFF, 0x48, 0x49,
    ],
    [
        0x4A, 0x4B, 0x4C, 0xFF, 0x1D, 0x2E, 0x2F, 0x54, 0x4D, 0x4E, 0x4F, 0x50, 0x51, 0x52, 0x53,
    ],
];

/// The matrix position (row, column) of the key under light `light`, 0 to 84.
pub fn matrix_of_light(light: u8) -> Option<(u8, u8)> {
    LIGHT_OF_MATRIX
        .iter()
        .enumerate()
        .find_map(|(row, lights)| {
            lights
                .iter()
                .position(|&l| l == light && l != 0xFF)
                .map(|col| (row as u8, col as u8))
        })
}

#[derive(Clone, PartialEq, Eq)]
pub struct Keymap(pub(super) [u8; KEYMAP_BYTES]);

impl std::fmt::Debug for Keymap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Keymap({})", self.to_hex())
    }
}

impl Keymap {
    pub fn from_bytes(bytes: [u8; KEYMAP_BYTES]) -> Keymap {
        Keymap(bytes)
    }

    /// The key map of a V0111 or V0112 keyboard after a factory reset with config byte 49 at
    /// 11, as the firmware image and its start-up code make it (section 4.4). For the mock and
    /// for pictures of the program; a real keyboard's map is read from it.
    pub fn factory() -> Keymap {
        const BASE: [u16; KEYS_PER_LAYER] = [
            0x0029, 0x003A, 0x003B, 0x003C, 0x003D, 0x003E, 0x003F, 0x0040, 0x0041, 0x0042, 0x0043,
            0x0044, 0x0045, 0x0046, 0x00A8, 0x0035, 0x001E, 0x001F, 0x0020, 0x0021, 0x0022, 0x0023,
            0x0024, 0x0025, 0x0026, 0x0027, 0x002D, 0x002E, 0x002A, 0x0049, 0x002B, 0x0014, 0x001A,
            0x0008, 0x0015, 0x0017, 0x001C, 0x0018, 0x000C, 0x0012, 0x0013, 0x002F, 0x0030, 0x0031,
            0x004C, 0x0039, 0x0004, 0x0016, 0x0007, 0x0009, 0x000A, 0x000B, 0x000D, 0x000E, 0x000F,
            0x0033, 0x0034, 0x0032, 0x0028, 0x004B, 0x00E1, 0x0064, 0x001D, 0x001B, 0x0006, 0x0019,
            0x0005, 0x0011, 0x0010, 0x0036, 0x0037, 0x0038, 0x0087, 0x00E5, 0x0052, 0x00E0, 0x00E3,
            0x00E2, 0x0000, 0x004A, 0x004D, 0x004E, 0x004F, 0x002C, 0x00E6, 0x5F10, 0x0065, 0x00E4,
            0x0050, 0x0051, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000,
            0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x5F8B, 0x00AA, 0x00A9, 0x0000, 0x0000, 0x0000,
            0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x0000,
        ];
        /// The Fn layer's own codes, by key index: media keys on F1 to F12, then the settings keys.
        const FN: [(usize, u16); 35] = [
            (1, 0x00AF),
            (2, 0x00AA),
            (3, 0x00A9),
            (4, 0x00A8),
            (5, 0x00AD),
            (6, 0x00AC),
            (7, 0x00AE),
            (8, 0x00AB),
            (9, 0x00B1),
            (10, 0x00B5),
            (11, 0x00B2),
            (12, 0x00B4),
            (26, 0x782A),
            (27, 0x7829),
            (28, 0x7820),
            (31, 0x7F01),
            (32, 0x7F02),
            (33, 0x7F03),
            (34, 0x7F00),
            (41, 0x7826),
            (42, 0x7825),
            (43, 0x7821),
            (51, 0x7F08),
            (58, 0x7F07),
            (59, 0x7F05),
            (63, 0x7F09),
            (73, 0x7F0A),
            (74, 0x7827),
            (76, 0x7F04),
            (81, 0x7F06),
            (82, 0x7823),
            (83, 0x7C00),
            (85, 0x5221),
            (88, 0x7824),
            (89, 0x7828),
        ];
        let mut map = Keymap([0; KEYMAP_BYTES]);
        for layer in 0..LAYERS as u8 {
            for (index, code) in BASE.iter().enumerate() {
                map.set(
                    KeyAddr::from_index(layer, index).expect("in range"),
                    Keycode(*code),
                );
            }
        }
        for (index, code) in FN {
            map.set(
                KeyAddr::from_index(1, index).expect("in range"),
                Keycode(code),
            );
        }
        // At start-up the Fn key's stored code is replaced on layers 0 and 1.
        map.set(
            KeyAddr::from_index(0, KeyAddr::FN_INDEX).expect("in range"),
            Keycode::FN_MODE_11,
        );
        map
    }

    pub fn bytes(&self) -> &[u8; KEYMAP_BYTES] {
        &self.0
    }

    pub fn get(&self, at: KeyAddr) -> Keycode {
        let o = usize::from(at.offset());
        Keycode::from_bytes([self.0[o], self.0[o + 1]])
    }

    pub fn set(&mut self, at: KeyAddr, code: Keycode) {
        let o = usize::from(at.offset());
        self.0[o..o + 2].copy_from_slice(&code.to_bytes());
    }

    pub fn layer(&self, layer: u8) -> &[u8] {
        let start = usize::from(layer) % LAYERS * LAYER_BYTES;
        &self.0[start..start + LAYER_BYTES]
    }

    /// 240 x FF: the layer's flash log is blank or was misread.
    pub fn layer_is_blank(&self, layer: u8) -> bool {
        self.layer(layer).iter().all(|&b| b == 0xFF)
    }

    pub fn blank_layer(&self) -> Option<u8> {
        (0..LAYERS as u8).find(|&layer| self.layer_is_blank(layer))
    }

    /// Every position, layer by layer.
    pub fn addrs() -> impl Iterator<Item = KeyAddr> {
        (0..LAYERS as u8).flat_map(|layer| {
            (0..KEYS_PER_LAYER).map(move |i| KeyAddr::from_index(layer, i).expect("in range"))
        })
    }

    /// Keys that differ, as (position, code here, code in `other`).
    pub fn diff(&self, other: &Keymap) -> Vec<(KeyAddr, Keycode, Keycode)> {
        Keymap::addrs()
            .map(|at| (at, self.get(at), other.get(at)))
            .filter(|(_, mine, theirs)| mine != theirs)
            .collect()
    }

    /// Whether layer 0 has a key that holds layer 1: without one the Fn layer cannot be reached
    /// from the keyboard.
    pub fn has_fn(&self, firmware: Firmware) -> bool {
        (0..KEYS_PER_LAYER).any(|i| {
            self.get(KeyAddr::from_index(0, i).expect("in range"))
                .is_fn(firmware)
        })
    }

    /// What section 5.2 expects of a key map that descends from the factory one. Each line names
    /// something that is not as expected; none of it stops a write.
    pub fn oddities(&self, firmware: Firmware) -> Vec<String> {
        let mut odd = Vec::new();
        let switch = if firmware == Firmware::V0104 {
            Keycode::SLIDE_SWITCH_V0104
        } else {
            Keycode::SLIDE_SWITCH
        };
        for layer in 0..LAYERS as u8 {
            let at = KeyAddr::from_index(layer, KeyAddr::SLIDE_SWITCH_INDEX).expect("in range");
            let code = self.get(at);
            if code.canonical(firmware) != switch {
                odd.push(format!(
                    "Layer {layer} has code {:04X} where the slide switch's code belongs.",
                    code.0
                ));
            }
        }
        if !self.has_fn(firmware) {
            odd.push("The base layer has no Fn key.".into());
        }
        odd
    }

    /// 1920 lowercase hex digits.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn from_hex(text: &str) -> Result<Keymap, String> {
        let text = text.trim();
        if text.len() != 2 * KEYMAP_BYTES || !text.is_ascii() {
            return Err(format!(
                "a key map is {} hex digits, not {}",
                2 * KEYMAP_BYTES,
                text.len()
            ));
        }
        let mut bytes = [0u8; KEYMAP_BYTES];
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16)
                .map_err(|_| "the key map holds something that is not a hex digit")?;
        }
        Ok(Keymap(bytes))
    }
}

/// Reply bytes 2..32 of command `02`: two bytes per row, columns 8 to 14 first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatrixState(pub [u8; 30]);

impl MatrixState {
    pub fn is_down(&self, row: u8, col: u8) -> bool {
        if usize::from(row) >= ROWS || usize::from(col) >= COLS {
            return false;
        }
        let (hi, lo) = (
            self.0[2 * usize::from(row)],
            self.0[2 * usize::from(row) + 1],
        );
        if col < 8 {
            lo >> col & 1 == 1
        } else {
            hi >> (col - 8) & 1 == 1
        }
    }

    /// The keys that are down, rows 0 to 6.
    pub fn pressed(&self) -> Vec<(u8, u8)> {
        (0..7u8)
            .flat_map(|row| (0..COLS as u8).map(move |col| (row, col)))
            .filter(|&(row, col)| self.is_down(row, col))
            .collect()
    }

    /// One step of the knob, which shows in one reply only. `None` without a step, and when
    /// both bits are set.
    pub fn knob(&self) -> Option<Turn> {
        match (self.is_down(7, 0), self.is_down(7, 1)) {
            (true, false) => Some(Turn::Anticlockwise),
            (false, true) => Some(Turn::Clockwise),
            _ => None,
        }
    }
}
