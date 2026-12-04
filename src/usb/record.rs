//! The two 64-byte blocks the keyboard hands out: its settings record and its device block
//! (spec sections 4.4 and 4.6).

use super::{CONFIG_WRITE_LEN, RECORD_LEN, SLOT_CAPACITY};

/// Names of the backlight effects, by the value of record byte 1.
pub const BACKLIGHT_EFFECTS: [&str; 19] = [
    "Off",
    "Wave",
    "Colour cloud",
    "Vortex",
    "Mix colour",
    "Breathe",
    "Light",
    "Slowly off",
    "Stone",
    "Laser",
    "Starry",
    "Flowers open",
    "Traverse",
    "Wave bar",
    "Meteor",
    "Rain",
    "Scan",
    "Trigger colour",
    "Centre spread",
];

/// Names of the LED indicator's colours, by the value of record byte 32.
pub const INDICATOR_COLOURS: [(&str, [u8; 3]); 8] = [
    ("Red", [255, 0, 0]),
    ("Orange", [255, 128, 0]),
    ("Yellow", [255, 255, 0]),
    ("Green", [0, 255, 0]),
    ("Teal", [0, 255, 255]),
    ("Blue", [0, 0, 255]),
    ("Purple", [160, 0, 255]),
    ("White", [255, 255, 255]),
];

/// The bytes of the record that set the lights: the backlight (1-9, 18, 45, 47) and the
/// indicator light (28, 29, 31, 32).
pub const LIGHTING_BYTES: [usize; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 18, 28, 29, 31, 32, 45, 47];

pub const BRIGHTNESS_MAX: u8 = 9;
/// Speed runs from 0 (fastest) to this (slowest).
pub const SPEED_MAX: u8 = 4;
pub const WHEEL_MAX: u8 = 45;

/// What the LED indicator does: record byte 28.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndicatorMode {
    Breathing = 0,
    Rainbow = 1,
    SlowBreathing = 2,
    FixedColour = 3,
    Off = 6,
}

impl IndicatorMode {
    pub const ALL: [IndicatorMode; 5] = [
        IndicatorMode::Breathing,
        IndicatorMode::Rainbow,
        IndicatorMode::SlowBreathing,
        IndicatorMode::FixedColour,
        IndicatorMode::Off,
    ];

    pub fn from_byte(b: u8) -> Option<IndicatorMode> {
        IndicatorMode::ALL.into_iter().find(|&m| m as u8 == b)
    }

    pub fn label(self) -> &'static str {
        match self {
            IndicatorMode::Breathing => "Breathing",
            IndicatorMode::Rainbow => "Rainbow",
            IndicatorMode::SlowBreathing => "Slow breathing",
            IndicatorMode::FixedColour => "Fixed colour",
            IndicatorMode::Off => "Off",
        }
    }
}

/// What the screen shows: record byte 33.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayMode {
    Clock = 0,
    Slot0 = 1,
    Slot1 = 2,
}

impl DisplayMode {
    pub fn from_byte(b: u8) -> Option<DisplayMode> {
        match b {
            0 => Some(DisplayMode::Clock),
            1 => Some(DisplayMode::Slot0),
            2 => Some(DisplayMode::Slot1),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DisplayMode::Clock => "Clock",
            DisplayMode::Slot0 => "Image slot 0",
            DisplayMode::Slot1 => "Image slot 1",
        }
    }
}

/// Local time as the keyboard stores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockTime {
    /// Years since 2000, 0-99.
    pub year: u8,
    /// 1-12.
    pub month: u8,
    /// 1-31.
    pub day: u8,
    /// 0 = Sunday.
    pub weekday: u8,
    /// 0-23.
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

fn bcd(v: u8) -> u8 {
    (v / 10) << 4 | (v % 10)
}

fn from_bcd(b: u8) -> Option<u8> {
    (b >> 4 < 10 && b & 15 < 10).then(|| (b >> 4) * 10 + (b & 15))
}

impl ClockTime {
    /// Bytes 35..=41 of the record: second, minute, hour, weekday, day, month, year.
    pub fn to_bytes(self) -> [u8; 7] {
        [
            bcd(self.second),
            bcd(self.minute),
            bcd(self.hour),
            self.weekday,
            bcd(self.day),
            bcd(self.month),
            bcd(self.year),
        ]
    }

    /// `None` when a byte isn't two decimal digits or a field is out of range.
    pub fn from_bytes(b: &[u8; 7]) -> Option<ClockTime> {
        let t = ClockTime {
            second: from_bcd(b[0])?,
            minute: from_bcd(b[1])?,
            hour: from_bcd(b[2])?,
            weekday: b[3],
            day: from_bcd(b[4])?,
            month: from_bcd(b[5])?,
            year: from_bcd(b[6])?,
        };
        t.is_valid().then_some(t)
    }

    pub fn is_valid(&self) -> bool {
        self.year < 100
            && (1..=12).contains(&self.month)
            && (1..=31).contains(&self.day)
            && self.weekday < 7
            && self.hour < 24
            && self.minute < 60
            && self.second < 60
    }

    /// `2026-12-03`.
    pub fn date(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}",
            2000 + u32::from(self.year),
            self.month,
            self.day
        )
    }

    /// `18:59:10`.
    pub fn time(&self) -> String {
        format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
    }

    pub fn weekday_name(&self) -> &'static str {
        [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ]
        .get(usize::from(self.weekday))
        .copied()
        .unwrap_or("?")
    }
}

/// The keyboard's settings: lighting, what the screen shows, the frame counts of the image
/// slots, the time its clock was last set to. Read with `0x05`; bytes 0-49 are written with `0x06`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ConfigRecord(pub(super) [u8; RECORD_LEN]);

impl std::fmt::Debug for ConfigRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ConfigRecord({})", self.to_hex())
    }
}

impl ConfigRecord {
    pub fn from_bytes(bytes: [u8; RECORD_LEN]) -> ConfigRecord {
        ConfigRecord(bytes)
    }

    pub fn bytes(&self) -> &[u8; RECORD_LEN] {
        &self.0
    }

    /// Never written: an erased record, or no record at all. Nothing may be written from it.
    pub fn is_blank(&self) -> bool {
        self.0[..48].iter().all(|&b| b == 0xFF)
    }

    // ---- lighting

    /// The settings a keyboard has after its reset, bytes 0-49, with zero after them.
    pub fn factory() -> ConfigRecord {
        let mut bytes = [0u8; RECORD_LEN];
        bytes[..CONFIG_WRITE_LEN].copy_from_slice(&[
            0x00, 0x01, 0x09, 0x02, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x09, 0x02, 0xFF, 0x00, 0x00, 0x49, 0x00, 0x00, 0x09, 0x00, 0x04, 0x12, 0x23,
            0x01, 0x64, 0x00, 0x00, 0x11, 0x00, 0x00, 0x0B,
        ]);
        ConfigRecord(bytes)
    }

    /// Byte 4: the moving effects run the other way.
    pub fn backlight_reversed(&self) -> bool {
        self.0[4] != 0
    }
    pub fn set_backlight_reversed(&mut self, reversed: bool) {
        self.0[4] = u8::from(reversed);
    }

    /// Byte 18: which of its four colour sets the Trigger colour effect uses, 0-3.
    pub fn trigger_colour(&self) -> u8 {
        self.0[18]
    }
    pub fn set_trigger_colour(&mut self, choice: u8) {
        self.0[18] = choice;
    }

    /// The lights are set differently in the two records.
    pub fn lighting_differs(&self, other: &ConfigRecord) -> bool {
        LIGHTING_BYTES.iter().any(|&i| self.0[i] != other.0[i])
    }

    /// Takes over the lighting bytes that `edited` changed from `base`, and nothing else: what
    /// the keyboard's own keys changed in the meantime stays.
    pub fn take_lighting_changes(&mut self, edited: &ConfigRecord, base: &ConfigRecord) {
        for i in LIGHTING_BYTES {
            if edited.0[i] != base.0[i] {
                self.0[i] = edited.0[i];
            }
        }
    }

    /// Byte 1: an index into [`BACKLIGHT_EFFECTS`].
    pub fn backlight_effect(&self) -> u8 {
        self.0[1]
    }
    pub fn set_backlight_effect(&mut self, effect: u8) {
        self.0[1] = effect;
    }
    pub fn backlight_effect_name(&self) -> Option<&'static str> {
        BACKLIGHT_EFFECTS.get(usize::from(self.0[1])).copied()
    }
    /// Byte 2: 0 (dark) to 9 (full).
    pub fn backlight_brightness(&self) -> u8 {
        self.0[2]
    }
    pub fn set_backlight_brightness(&mut self, level: u8) {
        self.0[2] = level;
    }
    /// Byte 3: 0 (fastest) to 4 (slowest).
    pub fn backlight_speed(&self) -> u8 {
        self.0[3]
    }
    pub fn set_backlight_speed(&mut self, speed: u8) {
        self.0[3] = speed;
    }
    /// Byte 5: the backlight cycles through colours instead of using [`Self::backlight_rgb`].
    pub fn backlight_rainbow(&self) -> bool {
        self.0[5] != 0
    }
    pub fn set_backlight_rainbow(&mut self, on: bool) {
        self.0[5] = if on { 0xFF } else { 0 };
    }
    /// Bytes 6-8.
    pub fn backlight_rgb(&self) -> [u8; 3] {
        [self.0[6], self.0[7], self.0[8]]
    }
    pub fn set_backlight_rgb(&mut self, rgb: [u8; 3]) {
        self.0[6..9].copy_from_slice(&rgb);
    }
    /// Byte 9: the position on the keyboard's 46-step colour wheel.
    pub fn backlight_wheel(&self) -> u8 {
        self.0[9]
    }
    pub fn set_backlight_wheel(&mut self, step: u8) {
        self.0[9] = step;
    }
    /// Byte 45.
    pub fn backlight_off(&self) -> bool {
        self.0[45] != 0
    }
    pub fn set_backlight_off(&mut self, off: bool) {
        self.0[45] = u8::from(off);
    }
    /// 255 minus byte 47: 255 is full saturation.
    pub fn backlight_saturation(&self) -> u8 {
        255 - self.0[47]
    }
    pub fn set_backlight_saturation(&mut self, saturation: u8) {
        self.0[47] = 255 - saturation;
    }

    /// Byte 28. `None` for a value no mode is known for.
    pub fn indicator_mode(&self) -> Option<IndicatorMode> {
        IndicatorMode::from_byte(self.0[28])
    }
    pub fn set_indicator_mode(&mut self, mode: IndicatorMode) {
        self.0[28] = mode as u8;
    }
    /// Byte 29: 0-9.
    pub fn indicator_level(&self) -> u8 {
        self.0[29]
    }
    pub fn set_indicator_level(&mut self, level: u8) {
        self.0[29] = level;
    }
    /// Byte 31.
    pub fn indicator_rainbow(&self) -> bool {
        self.0[31] != 0
    }
    pub fn set_indicator_rainbow(&mut self, on: bool) {
        self.0[31] = if on { 0xFF } else { 0 };
    }
    /// Byte 32: an index into [`INDICATOR_COLOURS`].
    pub fn indicator_colour(&self) -> u8 {
        self.0[32]
    }
    pub fn set_indicator_colour(&mut self, colour: u8) {
        self.0[32] = colour;
    }

    // ---- keys

    /// Byte 19: WASD and the arrow keys are swapped.
    pub fn wasd_swapped(&self) -> bool {
        self.0[19] != 0
    }
    /// No key of the keyboard writes this byte; the firmware asks only whether it is zero.
    pub fn set_wasd_swapped(&mut self, swapped: bool) {
        self.0[19] = if swapped { 0xFF } else { 0 };
    }
    /// Byte 20.
    pub fn nkro(&self) -> bool {
        self.0[20] != 0
    }
    pub fn set_nkro(&mut self, on: bool) {
        self.0[20] = if on { 0xFF } else { 0 };
    }
    /// Byte 21: the Windows key (and the Menu key) is locked.
    pub fn win_lock(&self) -> bool {
        self.0[21] != 0
    }
    /// `FF` is what the keyboard's own key writes.
    pub fn set_win_lock(&mut self, locked: bool) {
        self.0[21] = if locked { 0xFF } else { 0 };
    }
    /// Byte 48 (firmware V0111 and later): 0 normal, FF the alternate fast mode.
    pub fn scan_mode(&self) -> u8 {
        self.0[48]
    }
    /// Byte 49 (firmware V0111 and later): the protocol version the VIA interface reports.
    pub fn via_protocol(&self) -> u8 {
        self.0[49]
    }
    /// Bytes 48 and 49, which every write sends back as they were read.
    pub fn tail(&self) -> [u8; 2] {
        [self.0[48], self.0[49]]
    }
    /// Bytes 48-49 read `FF FF`: what a 48-byte write by an older tool leaves behind. The
    /// keyboard then reports VIA protocol 255 and runs the alternate key scan mode.
    pub fn tail_is_erased(&self) -> bool {
        self.tail() == [0xFF, 0xFF]
    }

    // ---- screen

    /// Byte 33. `None` for a value that selects nothing.
    pub fn display_mode(&self) -> Option<DisplayMode> {
        DisplayMode::from_byte(self.0[33])
    }
    pub fn set_display_mode(&mut self, mode: DisplayMode) {
        self.0[33] = mode as u8;
    }
    /// Bytes 34 and 46: how many frames image slots 0 and 1 hold.
    pub fn slot_frames(&self) -> (u8, u8) {
        (self.0[34], self.0[46])
    }
    /// The counts say what is in the screen flash, so only the operations that put it there
    /// change them.
    pub(super) fn set_slot_frames(&mut self, slot0: u8, slot1: u8) {
        self.0[34] = slot0;
        self.0[46] = slot1;
    }
    /// Bytes 43-44: milliseconds per frame in the image slots.
    pub fn frame_interval_ms(&self) -> u16 {
        u16::from_le_bytes([self.0[43], self.0[44]])
    }
    pub fn set_frame_interval_ms(&mut self, ms: u16) {
        self.0[43..45].copy_from_slice(&ms.to_le_bytes());
    }

    /// Bytes 35-41: the time the keyboard's clock was last set to. The firmware never writes
    /// the running time back, so this is not the time now. `None` if the bytes aren't a time.
    pub fn time(&self) -> Option<ClockTime> {
        let mut b = [0u8; 7];
        b.copy_from_slice(&self.0[35..42]);
        ClockTime::from_bytes(&b)
    }
    pub fn set_time(&mut self, t: ClockTime) {
        self.0[35..42].copy_from_slice(&t.to_bytes());
    }

    // ---- writing

    /// The 50 bytes a config write sends: this record's bytes 0-47 with `now`, then `tail`.
    pub fn write_payload(&self, now: ClockTime, tail: [u8; 2]) -> [u8; CONFIG_WRITE_LEN] {
        let mut out = [0u8; CONFIG_WRITE_LEN];
        out[..48].copy_from_slice(&self.0[..48]);
        out[35..42].copy_from_slice(&now.to_bytes());
        out[48..].copy_from_slice(&tail);
        out
    }

    /// Equal to `other` over bytes 0..50 apart from the time bytes 35..=41.
    pub fn same_settings(&self, other: &[u8]) -> bool {
        other.len() >= CONFIG_WRITE_LEN
            && self.0[..35] == other[..35]
            && self.0[42..50] == other[42..50]
    }

    /// Whether this record may be written over `before`, the record just read (5.2 step 3 and
    /// safety rule 6). Values the keyboard already had are left alone; a changed value must be
    /// one the firmware knows.
    pub fn check_edit(&self, before: &ConfigRecord) -> Result<(), String> {
        let (new, old) = (&self.0, &before.0);
        if new[0] > 1 {
            return Err(format!(
                "record byte 0 is {:#04x}: the keyboard drops a record unless it is 0 or 1",
                new[0]
            ));
        }
        for (i, what) in [
            (34, "slot 0 frame count"),
            (46, "slot 1 frame count"),
            (48, "key scan mode"),
            (49, "VIA protocol version"),
        ] {
            if new[i] != old[i] {
                return Err(format!(
                    "the {what} (byte {i}) is not changed by a settings write"
                ));
            }
        }
        match self.display_mode() {
            None => return Err(format!("screen mode {} does not exist", new[33])),
            Some(DisplayMode::Slot0) if new[34] == 0 => {
                return Err("image slot 0 is empty, so the screen can't show it".into());
            }
            Some(DisplayMode::Slot1) if new[46] == 0 => {
                return Err("image slot 1 is empty, so the screen can't show it".into());
            }
            Some(_) => {}
        }
        let limits: [(usize, u8, &str); 7] = [
            (1, BACKLIGHT_EFFECTS.len() as u8 - 1, "backlight effect"),
            (2, BRIGHTNESS_MAX, "backlight brightness"),
            (3, SPEED_MAX, "backlight speed"),
            (9, WHEEL_MAX, "colour wheel position"),
            (18, 3, "trigger colour choice"),
            (29, BRIGHTNESS_MAX, "indicator brightness"),
            (32, INDICATOR_COLOURS.len() as u8 - 1, "indicator colour"),
        ];
        for (i, max, what) in limits {
            if new[i] != old[i] && new[i] > max {
                return Err(format!("{what} {} is out of range (0-{max})", new[i]));
            }
        }
        if new[28] != old[28] && self.indicator_mode().is_none() {
            return Err(format!("indicator mode {} does not exist", new[28]));
        }
        Ok(())
    }

    // ---- backup form

    /// 128 lowercase hex digits, as in the backup files.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn from_hex(text: &str) -> Result<ConfigRecord, String> {
        let text = text.trim();
        if text.len() != RECORD_LEN * 2 || !text.is_ascii() {
            return Err(format!(
                "a settings record is {} hex digits, not {} characters",
                RECORD_LEN * 2,
                text.len()
            ));
        }
        let mut out = [0u8; RECORD_LEN];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16)
                .map_err(|_| format!("`{}` is not a hex byte", &text[i * 2..i * 2 + 2]))?;
        }
        Ok(ConfigRecord(out))
    }
}

/// How the slots' frame counts are read: more frames than fit is a damaged record.
pub fn slots_fit(slot0: u8, slot1: u8) -> bool {
    usize::from(slot0) + usize::from(slot1) <= SLOT_CAPACITY
}

/// 64 bytes describing the device, read with `0x03`. Read-only over USB, and the firmware itself
/// only looks at the signature: the rest is for the host.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeviceBlock(pub(super) [u8; RECORD_LEN]);

impl std::fmt::Debug for DeviceBlock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DeviceBlock({})", super::hex(&self.0))
    }
}

impl DeviceBlock {
    pub fn from_bytes(bytes: [u8; RECORD_LEN]) -> DeviceBlock {
        DeviceBlock(bytes)
    }
    pub fn bytes(&self) -> &[u8; RECORD_LEN] {
        &self.0
    }
    pub fn has_signature(&self) -> bool {
        self.0[..2] == [0xAA, 0x55]
    }
    pub fn vendor_id(&self) -> u16 {
        u16::from_le_bytes([self.0[21], self.0[22]])
    }
    pub fn product_id(&self) -> u16 {
        u16::from_le_bytes([self.0[23], self.0[24]])
    }
    /// 0x0112 for V0112: the firmware that last set up or reset the settings, usually the
    /// running one.
    pub fn firmware_version(&self) -> u16 {
        u16::from_le_bytes([self.0[28], self.0[29]])
    }
    /// Width and height in pixels. Inferred from the values, like the two counts below.
    pub fn screen_size(&self) -> (u8, u8) {
        (self.0[31], self.0[32])
    }
    pub fn startup_frames(&self) -> u8 {
        self.0[34]
    }
    pub fn slot_blocks(&self) -> u8 {
        self.0[35]
    }
}

/// `V0112` for 0x0112, the way the vendor names its firmware files.
pub fn version_name(version: u16) -> String {
    format!("V{version:04X}")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn unhex(text: &str) -> Vec<u8> {
        text.split_whitespace()
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect()
    }

    fn record(text: &str) -> ConfigRecord {
        ConfigRecord(unhex(text).try_into().unwrap())
    }

    /// The record on the development keyboard before the write of section 4.5 (section 8.1).
    pub fn before_write() -> ConfigRecord {
        record(
            "00 11 08 00 00 00 FF 00 68 2A 00 00 00 00 00 00
             00 00 02 00 FF 00 00 00 00 00 00 00 01 09 02 00
             06 00 49 13 52 15 04 03 12 26 00 64 00 01 11 1E
             FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF",
        )
    }

    /// The same record as read back after that write (section 4.4).
    pub fn after_write() -> ConfigRecord {
        record(
            "00 11 08 00 00 00 FF 00 68 2A 00 00 00 00 00 00
             00 00 02 00 FF 00 00 00 00 00 00 00 01 09 02 00
             06 00 49 10 59 18 04 03 12 26 00 64 00 01 11 1E
             00 0B FF FF FF FF FF FF FF FF FF FF FF FF FF FF",
        )
    }

    /// The factory default record, bytes 0-49, zero after that.
    pub fn factory() -> ConfigRecord {
        let mut bytes = unhex(
            "00 01 09 02 00 FF FF FF FF 00 00 00 00 00 00 00
             00 00 00 00 FF 00 00 00 00 00 00 00 00 09 02 FF
             00 00 49 00 00 09 00 04 12 23 01 64 00 00 11 00
             00 0B",
        );
        bytes.resize(RECORD_LEN, 0);
        ConfigRecord(bytes.try_into().unwrap())
    }

    /// The device block of the development keyboard (section 4.6).
    pub fn device_block() -> DeviceBlock {
        DeviceBlock(
            unhex(
                "AA 55 00 00 03 00 18 00 02 00 00 00 00 00 00 00
                 00 00 00 00 00 0F 32 55 50 00 01 00 12 01 00 F0
                 87 02 22 5A 00 00 00 00 00 00 00 00 00 00 00 00
                 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
            )
            .try_into()
            .unwrap(),
        )
    }

    /// 2026-12-03 18:59:10, a Thursday: when the write of section 4.5 was sent.
    pub const WRITE_TIME: ClockTime = ClockTime {
        year: 26,
        month: 12,
        day: 3,
        weekday: 4,
        hour: 18,
        minute: 59,
        second: 10,
    };

    /// The 50 bytes that write carried.
    pub const WRITE_PAYLOAD: [u8; 50] = [
        0x00, 0x11, 0x08, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x68, 0x2A, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x02, 0x00, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x09,
        0x02, 0x00, 0x06, 0x00, 0x49, 0x10, 0x59, 0x18, 0x04, 0x03, 0x12, 0x26, 0x00, 0x64, 0x00,
        0x01, 0x11, 0x1E, 0x00, 0x0B,
    ];

    #[test]
    fn the_time_is_stored_as_decimal_digits() {
        assert_eq!(
            WRITE_TIME.to_bytes(),
            [0x10, 0x59, 0x18, 0x04, 0x03, 0x12, 0x26]
        );
        assert_eq!(
            ClockTime::from_bytes(&WRITE_TIME.to_bytes()),
            Some(WRITE_TIME)
        );
        assert_eq!(
            (WRITE_TIME.date(), WRITE_TIME.time()),
            ("2026-12-03".into(), "18:59:10".into())
        );
        assert_eq!(WRITE_TIME.weekday_name(), "Thursday");
        assert_eq!(
            ClockTime::from_bytes(&[0x1A, 0, 0, 0, 1, 1, 0]),
            None,
            "1A is not two digits"
        );
        assert_eq!(
            ClockTime::from_bytes(&[0, 0, 0x24, 0, 1, 1, 0]),
            None,
            "there is no hour 24"
        );
        assert_eq!(ClockTime::from_bytes(&[0xFF; 7]), None);
    }

    #[test]
    fn the_write_payload_is_the_record_with_the_time_now_and_the_tail_given() {
        let before = before_write();
        assert_eq!(
            before.write_payload(WRITE_TIME, [0x00, 0x0B]),
            WRITE_PAYLOAD
        );
        let mut no_counts = before;
        no_counts.set_slot_frames(0, 0);
        let mut want = WRITE_PAYLOAD;
        want[34] = 0;
        want[46] = 0;
        assert_eq!(no_counts.write_payload(WRITE_TIME, [0x00, 0x0B]), want);
        assert!(after_write().same_settings(&WRITE_PAYLOAD));
        assert!(!before.same_settings(&WRITE_PAYLOAD), "the tail differs");
        assert!(!after_write().same_settings(&want));
    }

    #[test]
    fn the_record_reads_as_the_settings_it_holds() {
        let r = after_write();
        assert_eq!(r.display_mode(), Some(DisplayMode::Clock));
        assert_eq!(r.slot_frames(), (73, 17));
        assert_eq!(r.frame_interval_ms(), 100);
        assert_eq!((r.scan_mode(), r.via_protocol()), (0, 11));
        assert_eq!(r.time(), Some(WRITE_TIME));
        assert!(!r.tail_is_erased() && before_write().tail_is_erased());
        // Lighting, as it was on the keyboard: single colour pink, backlight switched off.
        assert_eq!(r.backlight_effect(), 17);
        assert_eq!(r.backlight_effect_name(), Some("Trigger colour"));
        assert_eq!((r.backlight_brightness(), r.backlight_speed()), (8, 0));
        assert!(!r.backlight_rainbow() && r.backlight_off());
        assert_eq!(r.backlight_rgb(), [0xFF, 0x00, 0x68]);
        assert_eq!(r.backlight_wheel(), 42);
        assert_eq!(r.backlight_saturation(), 255 - 0x1E);
        assert_eq!(r.indicator_mode(), Some(IndicatorMode::Rainbow));
        assert_eq!(
            (
                r.indicator_level(),
                r.indicator_rainbow(),
                r.indicator_colour()
            ),
            (9, false, 6)
        );
        assert!(r.nkro() && !r.win_lock() && !r.wasd_swapped());

        let f = factory();
        assert_eq!(f.backlight_effect_name(), Some("Wave"));
        assert!(f.backlight_rainbow() && !f.backlight_off());
        assert_eq!(f.slot_frames(), (73, 17));
        assert_eq!(
            f.time().map(|t| (t.date(), t.time(), t.weekday)),
            Some(("2023-12-04".into(), "09:00:00".into(), 0))
        );

        assert!(ConfigRecord([0xFF; 64]).is_blank());
        assert!(!r.is_blank() && !before_write().is_blank() && !f.is_blank());
    }

    #[test]
    fn records_round_trip_through_the_backup_files_hex() {
        let hex = "001108000000ff00682a00000000000000000200ff00000000000000010902000600491352150403122600640001111effffffffffffffffffffffffffffffff";
        assert_eq!(before_write().to_hex(), hex);
        assert_eq!(ConfigRecord::from_hex(hex), Ok(before_write()));
        assert_eq!(
            ConfigRecord::from_hex(&hex.to_uppercase()),
            Ok(before_write())
        );
        assert!(ConfigRecord::from_hex(&hex[2..]).is_err());
        assert!(ConfigRecord::from_hex(&hex.replace('f', "g")).is_err());
    }

    #[test]
    fn the_device_block_names_the_firmware_and_the_screen() {
        let d = device_block();
        assert!(d.has_signature());
        assert_eq!((d.vendor_id(), d.product_id()), (0x320F, 0x5055));
        assert_eq!(d.firmware_version(), 0x0112);
        assert_eq!(version_name(d.firmware_version()), "V0112");
        assert_eq!(d.screen_size(), (240, 135));
        assert_eq!((d.startup_frames(), d.slot_blocks()), (34, 90));
        assert!(!DeviceBlock([0; 64]).has_signature());
    }

    #[test]
    fn an_edit_is_checked_against_the_record_it_changes() {
        let before = after_write();
        let edited = |f: fn(&mut ConfigRecord)| {
            let mut r = before;
            f(&mut r);
            r.check_edit(&before)
        };
        assert_eq!(edited(|_| {}), Ok(()), "a plain time sync");
        assert_eq!(edited(|r| r.set_backlight_brightness(3)), Ok(()));
        assert_eq!(edited(|r| r.set_indicator_mode(IndicatorMode::Off)), Ok(()));
        assert!(edited(|r| r.set_backlight_brightness(10)).is_err());
        assert!(edited(|r| r.set_backlight_effect(19)).is_err());
        assert!(edited(|r| r.set_backlight_speed(5)).is_err());
        assert!(edited(|r| r.set_indicator_colour(8)).is_err());
        assert!(edited(|r| r.0[28] = 4).is_err(), "no indicator mode 4");
        assert!(
            edited(|r| r.0[0] = 2).is_err(),
            "the keyboard would drop the record"
        );
        assert!(edited(|r| r.set_slot_frames(72, 17)).is_err());
        assert!(edited(|r| r.set_slot_frames(73, 18)).is_err());
        assert!(edited(|r| r.0[48] = 0xFF).is_err());
        assert!(edited(|r| r.0[49] = 9).is_err());
        assert!(edited(|r| r.0[33] = 3).is_err());
        assert_eq!(edited(|r| r.set_display_mode(DisplayMode::Slot1)), Ok(()));

        // A slot with no frames can't be shown.
        let mut empty = before;
        empty.set_slot_frames(0, 5);
        let mut show = empty;
        show.set_display_mode(DisplayMode::Slot0);
        assert!(show.check_edit(&empty).is_err());
        show.set_display_mode(DisplayMode::Slot1);
        assert_eq!(show.check_edit(&empty), Ok(()));

        // Odd values the keyboard already has are not this write's business.
        let mut odd = before;
        odd.0[28] = 5;
        odd.0[2] = 12;
        let mut next = odd;
        next.set_backlight_speed(1);
        assert_eq!(next.check_edit(&odd), Ok(()));
    }
}
