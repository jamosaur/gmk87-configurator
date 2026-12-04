//! The Debug tab: the two 64-byte blocks the keyboard was read from, byte by byte.
//!
//! The byte under the pointer is explained beside the blocks. A click holds a byte there until
//! it, or another, is clicked. What each byte means is the table of `specs/usb-comms.md`,
//! sections 4.4 and 4.6. The page only shows what was read; it sends nothing.

use crate::app::Editor;
use crate::startup::{heading, note, panel};
use crate::ui::rgb8;
use gmk87_assets::usb::record::{INDICATOR_COLOURS, version_name};
use gmk87_assets::usb::{ConfigRecord, DeviceBlock, Info};
use rune::{El, TextStyle, col, el, row, text};
use rune_kit::{Button, Kit};

const BLOCKS_W: f32 = 520.0;
const ABOUT_W: f32 = 420.0;
const CELL_W: f32 = 26.0;
const CELL_H: f32 = 24.0;
const CHOSEN: [u8; 3] = [86, 156, 255];
/// Behind the bytes of the field that is being explained.
const LIT: [u8; 3] = [42, 58, 88];

/// Which of the two blocks a byte is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Device,
    Settings,
}

impl Block {
    pub fn id(self) -> &'static str {
        match self {
            Block::Device => "device",
            Block::Settings => "settings",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Block::Device => "Device block",
            Block::Settings => "Settings record",
        }
    }
}

#[derive(Default)]
pub struct Debug {
    /// The byte under the pointer.
    pub hover: Option<(Block, usize)>,
    /// The byte that was clicked: it stays explained until it is clicked again.
    pub pinned: Option<(Block, usize)>,
}

impl Debug {
    /// The byte the panel explains: the clicked one, else the one under the pointer.
    pub fn shown(&self) -> Option<(Block, usize)> {
        self.pinned.or(self.hover)
    }

    pub fn click(&mut self, at: (Block, usize)) {
        self.pinned = if self.pinned == Some(at) {
            None
        } else {
            Some(at)
        };
    }

    pub fn hovered(&mut self, at: (Block, usize), inside: bool) {
        if inside {
            self.hover = Some(at);
        } else if self.hover == Some(at) {
            self.hover = None;
        }
    }
}

/// A run of bytes that mean one thing.
#[derive(Debug, PartialEq)]
pub struct Field {
    pub first: usize,
    pub last: usize,
    pub name: &'static str,
    pub about: &'static str,
}

const fn f(first: usize, last: usize, name: &'static str, about: &'static str) -> Field {
    Field {
        first,
        last,
        name,
        about,
    }
}

const UNUSED: &str = "Not used";
const UNKNOWN: &str = "Unknown";
const STORED: &str = "The firmware stores it and never reads it.";
const NOT_KNOWN: &str = "What it means is not known. The firmware never reads it.";

/// The settings record, byte by byte.
pub const SETTINGS: &[Field] = &[
    f(
        0,
        0,
        "Record check byte",
        "Must be 00 or 01: the keyboard drops a written record that has anything else here. What the two values stand for is not known.",
    ),
    f(
        1,
        1,
        "Backlight effect",
        "0 is Off, 1 to 18 are the effects of the Lighting tab.",
    ),
    f(2, 2, "Backlight brightness", "0 (dark) to 9 (full)."),
    f(3, 3, "Backlight speed", "0 (fastest) to 4 (slowest)."),
    f(
        4,
        4,
        "Backlight direction",
        "Zero or not zero. Some effects run the other way round with it. No key of the keyboard changes it.",
    ),
    f(
        5,
        5,
        "Backlight colour mode",
        "FF is rainbow, 00 the single colour in bytes 6 to 8.",
    ),
    f(6, 8, "Backlight colour", "Red, green, blue."),
    f(
        9,
        9,
        "Colour wheel position",
        "0 to 45: where the keyboard's colour key stands on its wheel of 46 colours.",
    ),
    f(10, 17, UNUSED, STORED),
    f(
        18,
        18,
        "Trigger colour",
        "The colour choice of the Trigger colour effect, 0 to 3.",
    ),
    f(
        19,
        19,
        "Swap WASD and arrows",
        "00 is normal. Anything else makes W, A, S and D send the arrow keys, and the arrow keys send W, A, S and D. No key of the keyboard changes it.",
    ),
    f(20, 20, "N-key rollover", "FF is on, 00 off."),
    f(
        21,
        21,
        "Windows key lock",
        "FF locks the Windows key and the Menu key, 00 does not.",
    ),
    f(22, 22, UNUSED, STORED),
    f(
        23,
        23,
        UNUSED,
        "Not used by V0111 and V0112. On V0104 it is the key scan mode, which later moved to byte 48.",
    ),
    f(24, 25, UNUSED, STORED),
    f(
        26,
        26,
        "Indicator colour key lock",
        "When it is 01 the keyboard ignores its indicator colour key. Why is not known.",
    ),
    f(
        27,
        27,
        "Windows/Mac switch",
        "FF while the slide switch is closed, else 00. It survives a factory reset.",
    ),
    f(
        28,
        28,
        "Indicator mode",
        "0 breathing, 1 rainbow, 2 slow breathing, 3 fixed colour, 6 off.",
    ),
    f(
        29,
        29,
        "Indicator brightness",
        "0 to 9. No key of the keyboard changes it.",
    ),
    f(30, 30, UNUSED, STORED),
    f(31, 31, "Indicator rainbow", "FF is on, 00 off."),
    f(
        32,
        32,
        "Indicator colour",
        "0 red, 1 orange, 2 yellow, 3 green, 4 teal, 5 blue, 6 purple, 7 white.",
    ),
    f(
        33,
        33,
        "Screen shows",
        "0 the clock, 1 image slot 0, 2 image slot 1.",
    ),
    f(
        34,
        34,
        "Slot 0 frame count",
        "How many frames image slot 0 holds. The two slots share 90.",
    ),
    f(
        35,
        35,
        "Clock: second",
        "Two decimal digits, one in each half of the byte. This is the time the clock was last set to, not the time now.",
    ),
    f(
        36,
        36,
        "Clock: minute",
        "Two decimal digits, one in each half of the byte.",
    ),
    f(
        37,
        37,
        "Clock: hour",
        "Two decimal digits, one in each half of the byte, 00 to 23.",
    ),
    f(38, 38, "Clock: day of the week", "0 is Sunday, 6 Saturday."),
    f(
        39,
        39,
        "Clock: day of the month",
        "Two decimal digits, one in each half of the byte.",
    ),
    f(
        40,
        40,
        "Clock: month",
        "Two decimal digits, one in each half of the byte.",
    ),
    f(
        41,
        41,
        "Clock: year",
        "The year less 2000, as two decimal digits.",
    ),
    f(
        42,
        42,
        "Set the clock at power-up",
        "Looked at once when the keyboard starts. 01 in the factory record; a factory reset writes 00.",
    ),
    f(
        43,
        44,
        "Image frame time",
        "Milliseconds each frame of an image slot stays, low byte first.",
    ),
    f(
        45,
        45,
        "Lighting switch",
        "00 is on, 01 off: the key backlight and the indicator light together.",
    ),
    f(
        46,
        46,
        "Slot 1 frame count",
        "How many frames image slot 1 holds. Slot 1 starts where slot 0 ends.",
    ),
    f(
        47,
        47,
        "Backlight saturation",
        "255 less the saturation: 00 is full colour. The keyboard's keys change it in steps of 15.",
    ),
    f(
        48,
        48,
        "Key scan mode",
        "00 is normal, FF the alternate fast mode. V0111 and V0112 only.",
    ),
    f(
        49,
        49,
        "VIA protocol version",
        "The version the keyboard reports to the VIA app: 11, or 9 for its older mode. V0111 and V0112 only.",
    ),
    f(
        50,
        63,
        UNUSED,
        "Never read by the firmware. 00 from the factory, FF after any write from a computer, which does not reach them.",
    ),
];

/// The device block, byte by byte.
pub const DEVICE: &[Field] = &[
    f(
        0,
        1,
        "Signature",
        "AA 55. If it is missing when the keyboard starts, the keyboard resets all its settings.",
    ),
    f(2, 3, UNKNOWN, NOT_KNOWN),
    f(4, 4, UNKNOWN, NOT_KNOWN),
    f(5, 5, UNKNOWN, NOT_KNOWN),
    f(
        6,
        6,
        UNKNOWN,
        "What it means is not known. 24 is the packet size of the vendor tool's second way of connecting, which may be a coincidence.",
    ),
    f(7, 7, UNKNOWN, NOT_KNOWN),
    f(8, 8, UNKNOWN, NOT_KNOWN),
    f(9, 20, UNKNOWN, NOT_KNOWN),
    f(21, 22, "USB vendor ID", "Low byte first."),
    f(23, 24, "USB product ID", "Low byte first."),
    f(25, 27, UNKNOWN, NOT_KNOWN),
    f(
        28,
        29,
        "Firmware version",
        "Low byte first. It names the firmware that last set up or reset the settings, which is usually the one that is running.",
    ),
    f(30, 30, UNKNOWN, NOT_KNOWN),
    f(31, 31, "Screen width", "In pixels."),
    f(32, 32, "Screen height", "In pixels."),
    f(33, 33, UNKNOWN, NOT_KNOWN),
    f(
        34,
        34,
        "Startup frame count",
        "How many frames the startup animation has. The firmware has its own copy of the number and does not read this one.",
    ),
    f(
        35,
        35,
        "Slot frame room",
        "How many frames the two image slots hold together. The firmware does not read this one either.",
    ),
    f(36, 63, UNKNOWN, NOT_KNOWN),
];

pub fn fields(block: Block) -> &'static [Field] {
    match block {
        Block::Device => DEVICE,
        Block::Settings => SETTINGS,
    }
}

/// The field a byte belongs to.
pub fn field_of(block: Block, byte: usize) -> &'static Field {
    let all = fields(block);
    all.iter()
        .find(|field| (field.first..=field.last).contains(&byte))
        .unwrap_or(&all[all.len() - 1])
}

fn known(field: &Field) -> bool {
    field.name != UNUSED && field.name != UNKNOWN
}

/// Two decimal digits from a byte that holds one in each half.
fn bcd(byte: u8) -> Option<u8> {
    (byte >> 4 < 10 && byte & 0x0F < 10).then_some((byte >> 4) * 10 + (byte & 0x0F))
}

/// What a field of the settings record says now, in words, where the bytes alone do not.
fn settings_reading(config: &ConfigRecord, first: usize) -> Option<String> {
    let b = config.bytes();
    let on_ff = |byte: u8| match byte {
        0xFF => Some("On".to_string()),
        0x00 => Some("Off".to_string()),
        _ => None,
    };
    match first {
        1 => config.backlight_effect_name().map(str::to_owned),
        2 | 29 => Some(format!("{} of 9", b[first])),
        5 => Some(
            if config.backlight_rainbow() {
                "Rainbow"
            } else {
                "Single colour"
            }
            .into(),
        ),
        6 => Some(format!("#{:02X}{:02X}{:02X}", b[6], b[7], b[8])),
        19 => Some(
            if config.wasd_swapped() {
                "Swapped"
            } else {
                "Normal"
            }
            .into(),
        ),
        20 | 31 => on_ff(b[first]),
        21 => Some(
            if config.win_lock() {
                "Locked"
            } else {
                "Not locked"
            }
            .into(),
        ),
        27 => Some(
            if b[27] == 0xFF {
                "Switch closed"
            } else {
                "Switch open"
            }
            .into(),
        ),
        28 => config.indicator_mode().map(|mode| mode.label().into()),
        32 => INDICATOR_COLOURS
            .get(usize::from(b[32]))
            .map(|(name, _)| (*name).into()),
        33 => config.display_mode().map(|mode| mode.label().into()),
        34 | 46 => Some(format!("{} frames", b[first])),
        35 | 36 | 37 | 39 | 40 => bcd(b[first]).map(|n| format!("{n:02}")),
        38 => [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ]
        .get(usize::from(b[38]))
        .map(|day| (*day).into()),
        41 => bcd(b[41]).map(|n| format!("{}", 2000 + u16::from(n))),
        43 => Some(format!("{} ms", config.frame_interval_ms())),
        45 => Some(if config.backlight_off() { "Off" } else { "On" }.into()),
        47 => Some(format!(
            "{}%",
            (u32::from(config.backlight_saturation()) * 100 + 127) / 255
        )),
        48 => match b[48] {
            0x00 => Some("Normal".into()),
            0xFF => Some("Alternate fast mode".into()),
            _ => None,
        },
        _ => None,
    }
}

fn device_reading(device: &DeviceBlock, first: usize) -> Option<String> {
    match first {
        0 => Some(
            if device.has_signature() {
                "Present"
            } else {
                "Missing"
            }
            .into(),
        ),
        21 => Some(format!("{:04X}", device.vendor_id())),
        23 => Some(format!("{:04X}", device.product_id())),
        28 => Some(version_name(device.firmware_version())),
        _ => None,
    }
}

/// Everything the panel says about a byte.
#[derive(Debug, PartialEq)]
pub struct About {
    pub place: String,
    pub name: &'static str,
    /// The field's bytes in hexadecimal, and the byte itself in decimal and binary.
    pub values: Vec<(&'static str, String)>,
    pub about: &'static str,
}

pub fn about(info: &Info, block: Block, byte: usize) -> About {
    let byte = byte.min(63);
    let field = field_of(block, byte);
    let bytes: &[u8; 64] = match block {
        Block::Device => info.device.bytes(),
        Block::Settings => info.config.bytes(),
    };
    let value = bytes[byte];
    let place = if field.first == field.last {
        format!("{}, byte {byte}", block.title())
    } else {
        format!(
            "{}, byte {byte} of bytes {} to {}",
            block.title(),
            field.first,
            field.last
        )
    };
    let mut values = Vec::new();
    let reading = match block {
        Block::Device => device_reading(&info.device, field.first),
        Block::Settings => settings_reading(&info.config, field.first),
    };
    if let Some(reading) = reading {
        values.push(("Reads as", reading));
    }
    if field.first != field.last && field.last - field.first < 8 {
        let hex: Vec<String> = bytes[field.first..=field.last]
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        values.push(("Bytes", hex.join(" ")));
    }
    values.push(("Hexadecimal", format!("{value:02X}")));
    values.push(("Decimal", value.to_string()));
    values.push(("Binary", format!("{:04b} {:04b}", value >> 4, value & 0x0F)));
    About {
        place,
        name: field.name,
        values,
        about: field.about,
    }
}

/// A 64-byte block as four lines of sixteen bytes, for the clipboard.
pub fn hex_lines(bytes: &[u8; 64]) -> Vec<String> {
    bytes
        .chunks(16)
        .enumerate()
        .map(|(i, line)| {
            let hex: Vec<String> = line.iter().map(|b| format!("{b:02X}")).collect();
            format!(
                "{:02X}  {}  {}",
                i * 16,
                hex[..8].join(" "),
                hex[8..].join(" ")
            )
        })
        .collect()
}

// ---------------------------------------------------------------------- view

fn block_card(s: &Editor, k: &Kit, block: Block, bytes: &[u8; 64]) -> El {
    let shown = s
        .debug
        .shown()
        .filter(|(at, _)| *at == block)
        .map(|(_, byte)| field_of(block, byte));
    let pinned = s
        .debug
        .pinned
        .filter(|(at, _)| *at == block)
        .map(|(_, byte)| byte);
    let copied = hex_lines(bytes).join("\n");
    let mut grid = col().gap(2.0);
    let column = |words: String| {
        text(words)
            .font(k.ty.mono)
            .color(k.c.text_muted)
            .w(CELL_W)
            .a11y_hidden()
    };
    let mut top = row().gap(2.0).child(column(String::new()));
    for i in 0..16 {
        top = top.child(
            el().w(CELL_W).center().child(
                text(format!("{i:X}"))
                    .font(k.ty.mono)
                    .color(k.c.text_muted)
                    .a11y_hidden(),
            ),
        );
    }
    grid = grid.child(top);
    for line in 0..4 {
        let mut cells = row()
            .gap(2.0)
            .items_center()
            .child(column(format!("{:02X}", line * 16)));
        for (i, &value) in bytes.iter().enumerate().skip(line * 16).take(16) {
            let field = field_of(block, i);
            let lit = shown.is_some_and(|shown| std::ptr::eq(shown, field));
            let ink = if known(field) {
                k.c.text_base
            } else {
                k.c.text_muted
            };
            let mut cell = el()
                .key(format!("debug-{}-{i}", block.id()))
                .size(CELL_W, CELL_H)
                .radius(4.0)
                .center()
                .label(format!(
                    "{} byte {i}: {value:02X}, {}",
                    block.title(),
                    field.name
                ))
                .child(
                    text(format!("{value:02X}"))
                        .font(k.ty.mono)
                        .color(ink)
                        .a11y_hidden(),
                )
                .on_hover_change(move |s: &mut Editor, inside, _| {
                    s.debug.hovered((block, i), inside)
                })
                .on_press(move |s: &mut Editor| s.debug.click((block, i)));
            if lit {
                cell = cell.fill(rgb8(LIT));
            }
            if pinned == Some(i) {
                cell = cell.border(1.5, rgb8(CHOSEN));
            }
            cells = cells.child(cell);
        }
        grid = grid.child(cells);
    }
    panel(k)
        .key(format!("debug-{}", block.id()))
        .child(
            row()
                .w_full()
                .items_center()
                .child(heading(k, block.title()).grow(1.0))
                .child(
                    Button::new("Copy")
                        .help("Copy the 64 bytes as four lines of hexadecimal.")
                        .on_press_tx(move |_: &mut Editor, tx| tx.copy(copied.clone()))
                        .build(k)
                        .key(format!("debug-{}-copy", block.id())),
                ),
        )
        .child(grid)
}

fn about_card(s: &Editor, k: &Kit, info: &Info) -> El {
    let card = panel(k).key("debug-about");
    let Some((block, byte)) = s.debug.shown() else {
        return card.child(heading(k, "What a byte is")).child(note(k, "Point at a byte to see what it is. Click one to keep it here; click it again to let go."));
    };
    let about = about(info, block, byte);
    let mut card = card
        .child(
            text(about.place)
                .key("debug-about-place")
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
        .child(
            text(about.name)
                .key("debug-about-name")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        );
    let mut values = col().w_full().gap(6.0);
    for (label, value) in about.values {
        values = values.child(
            row()
                .w_full()
                .gap(12.0)
                .child(text(label).font(k.ty.ui).color(k.c.text_muted).w(110.0))
                .child(
                    text(value)
                        .font(k.ty.mono)
                        .color(k.c.text_base)
                        .selectable(true),
                ),
        );
    }
    card = card.child(values).child(note(k, about.about));
    if s.debug.pinned.is_some() {
        card = card.child(
            text("Held. Click the byte again to let go.")
                .key("debug-about-held")
                .font(k.ty.small)
                .color(rgb8(CHOSEN)),
        );
    }
    card
}

pub fn page(s: &Editor, k: &Kit) -> El {
    let title = TextStyle {
        size: 22.0,
        line_height: 0.0,
        ..k.ty.body_medium
    };
    let line = match (&s.keyboard.info, &s.keyboard.read_at) {
        (Some(_), Some(at)) => format!("What the keyboard gave when it was read at {at}."),
        (Some(_), None) => "What the keyboard gave when it was read.".into(),
        (None, _) => "No keyboard has been read. Plug it in by its cable and press Refresh.".into(),
    };
    let refresh = Button::new("Refresh")
        .disabled(!s.can_refresh())
        .help("Read the keyboard again. Nothing on it is changed.")
        .on_press(|s: &mut Editor| s.refresh_keyboard())
        .build(k)
        .key("debug-refresh");
    let header = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text("Debug").font(title).color(k.c.text_base))
                .child(
                    text(line)
                        .key("debug-standing")
                        .font(k.ty.ui)
                        .color(k.c.text_muted),
                ),
        )
        .child(refresh);
    let mut body = col().w(BLOCKS_W + 16.0 + ABOUT_W).gap(14.0).child(header);
    if let Some(info) = &s.keyboard.info {
        let blocks = col()
            .w(BLOCKS_W)
            .gap(14.0)
            .child(block_card(s, k, Block::Settings, info.config.bytes()))
            .child(block_card(s, k, Block::Device, info.device.bytes()));
        body = body.child(
            row()
                .w_full()
                .gap(16.0)
                .items_start()
                .child(blocks)
                .child(el().w(ABOUT_W).child(about_card(s, k, info))),
        );
    }
    col().grow(1.0).h_full().min_w(0.0).min_h(0.0).child(
        col()
            .key("debug-page")
            .w_full()
            .h_full()
            .padding(22.0)
            .pb(0.0)
            .items_center()
            .scroll(rune::ScrollSpec::default())
            .child(body)
            .child(crate::ui::scroll_end(22.0)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_byte_of_both_blocks_belongs_to_one_field() {
        for block in [Block::Settings, Block::Device] {
            let mut next = 0;
            for field in fields(block) {
                assert_eq!(
                    field.first, next,
                    "{block:?}: {} starts where the last one ended",
                    field.name
                );
                assert!(field.last >= field.first && !field.about.is_empty());
                next = field.last + 1;
            }
            assert_eq!(next, 64, "{block:?}");
        }
    }

    #[test]
    fn a_byte_is_explained_with_what_it_reads_as() {
        let info = crate::sample_info();
        let effect = about(&info, Block::Settings, 1);
        assert_eq!(
            (effect.place.as_str(), effect.name),
            ("Settings record, byte 1", "Backlight effect")
        );
        assert_eq!(effect.values[0], ("Reads as", "Trigger colour".to_string()));
        assert_eq!(
            effect.values[1..],
            [
                ("Hexadecimal", "11".to_string()),
                ("Decimal", "17".to_string()),
                ("Binary", "0001 0001".to_string())
            ]
        );

        // Any byte of a run names the whole run.
        let green = about(&info, Block::Settings, 7);
        assert_eq!(
            (green.place.as_str(), green.name),
            (
                "Settings record, byte 7 of bytes 6 to 8",
                "Backlight colour"
            )
        );
        assert_eq!(
            green.values[..3],
            [
                ("Reads as", "#FF0068".to_string()),
                ("Bytes", "FF 00 68".to_string()),
                ("Hexadecimal", "00".to_string())
            ]
        );

        let time: Vec<String> = [37, 36, 35, 38, 41]
            .iter()
            .map(|&i| about(&info, Block::Settings, i).values[0].1.clone())
            .collect();
        assert_eq!(time, ["18", "59", "10", "Thursday", "2026"]);
        assert_eq!(about(&info, Block::Settings, 43).values[0].1, "100 ms");
        assert_eq!(
            about(&info, Block::Settings, 45).values[0],
            ("Reads as", "Off".to_string())
        );
        assert_eq!(about(&info, Block::Settings, 60).name, "Not used");

        let version = about(&info, Block::Device, 29);
        assert_eq!(
            (
                version.name,
                version.values[0].1.as_str(),
                version.values[1].1.as_str()
            ),
            ("Firmware version", "V0112", "12 01")
        );
        assert_eq!(about(&info, Block::Device, 12).name, "Unknown");
    }

    #[test]
    fn a_click_holds_a_byte_until_it_is_clicked_again() {
        let mut debug = Debug::default();
        debug.hovered((Block::Settings, 3), true);
        assert_eq!(debug.shown(), Some((Block::Settings, 3)));
        debug.click((Block::Settings, 3));
        debug.hovered((Block::Settings, 3), false);
        debug.hovered((Block::Device, 9), true);
        assert_eq!(
            debug.shown(),
            Some((Block::Settings, 3)),
            "the clicked byte stays"
        );
        debug.click((Block::Device, 9));
        assert_eq!(
            debug.shown(),
            Some((Block::Device, 9)),
            "a click elsewhere moves it"
        );
        debug.click((Block::Device, 9));
        assert_eq!(
            (debug.pinned, debug.shown()),
            (None, Some((Block::Device, 9)))
        );
        debug.hovered((Block::Device, 9), false);
        assert_eq!(debug.shown(), None);
    }

    #[test]
    fn a_block_is_copied_as_four_lines_of_sixteen_bytes() {
        let lines = hex_lines(crate::sample_info().device.bytes());
        assert_eq!(lines.len(), 4);
        assert_eq!(
            lines[0],
            "00  AA 55 00 00 03 00 18 00  02 00 00 00 00 00 00 00"
        );
        assert_eq!(
            lines[1],
            "10  00 00 00 00 00 0F 32 55  50 00 01 00 12 01 00 F0"
        );
        assert!(lines[2].starts_with("20  87 02 22 5A"));
    }
}
