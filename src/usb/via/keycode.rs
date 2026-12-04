//! Key codes as the key map stores them (section 4.4).
//!
//! The firmware of V0111 and V0112 acts on two numberings at all times: an older one, and the
//! one VIA uses for protocol 11. [`Keycode::canonical`] gives the older form of a code, which
//! every analysed firmware version accepts, and everything else here works on that form. The
//! names of single keys (which usage is "Mute", which mouse code is "wheel up") follow the HID
//! usage tables and QMK's key code list; the firmware's handling was read per range, not per
//! code.

use super::{Firmware, ViaError};
use crate::usb::Confirmed;

/// A 16-bit key code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Keycode(pub u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    None,
    Key,
    Modifier,
    System,
    Media,
    Mouse,
    ShiftedKey,
    /// Layer n while held: the Fn key is one of these for layer 1.
    LayerHold(u8),
    LayerTapSpace(u8),
    LayerTo(u8),
    LayerToggle(u8),
    LayerOneShot(u8),
    LayerTapToggle(u8),
    Option,
    Lighting,
    SpaceCadet,
    Macro(u8),
    Vendor(u8),
    /// The firmware sends an empty report for it: the key does nothing.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    None,
    /// Accepted by the firmware and without effect.
    DoesNothing,
    /// Rule 9 of section 6. The text names the consequence for the question.
    NeedsConfirmation(&'static str),
    Refused(&'static str),
}

/// A code that passed [`Keycode::checked`]: the only kind [`super::ViaLink`] writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckedKeycode(Keycode);

impl CheckedKeycode {
    pub fn code(self) -> Keycode {
        self.0
    }
}

/// HID keyboard usages 0x04 to 0x91: the legend for a key cap, and the name in full.
const KEYS: [(&str, &str); 0x8E] = [
    ("A", "A"),
    ("B", "B"),
    ("C", "C"),
    ("D", "D"),
    ("E", "E"),
    ("F", "F"),
    ("G", "G"),
    ("H", "H"),
    ("I", "I"),
    ("J", "J"),
    ("K", "K"),
    ("L", "L"),
    ("M", "M"),
    ("N", "N"),
    ("O", "O"),
    ("P", "P"),
    ("Q", "Q"),
    ("R", "R"),
    ("S", "S"),
    ("T", "T"),
    ("U", "U"),
    ("V", "V"),
    ("W", "W"),
    ("X", "X"),
    ("Y", "Y"),
    ("Z", "Z"),
    ("1", "1"),
    ("2", "2"),
    ("3", "3"),
    ("4", "4"),
    ("5", "5"),
    ("6", "6"),
    ("7", "7"),
    ("8", "8"),
    ("9", "9"),
    ("0", "0"),
    ("Enter", "Enter"),
    ("Esc", "Escape"),
    ("Bksp", "Backspace"),
    ("Tab", "Tab"),
    ("Space", "Space"),
    ("-", "Minus"),
    ("=", "Equals"),
    ("[", "Left bracket"),
    ("]", "Right bracket"),
    ("\\", "Backslash"),
    ("ISO #", "ISO hash"),
    (";", "Semicolon"),
    ("'", "Quote"),
    ("`", "Grave"),
    (",", "Comma"),
    (".", "Full stop"),
    ("/", "Slash"),
    ("Caps", "Caps Lock"),
    ("F1", "F1"),
    ("F2", "F2"),
    ("F3", "F3"),
    ("F4", "F4"),
    ("F5", "F5"),
    ("F6", "F6"),
    ("F7", "F7"),
    ("F8", "F8"),
    ("F9", "F9"),
    ("F10", "F10"),
    ("F11", "F11"),
    ("F12", "F12"),
    ("PrtSc", "Print Screen"),
    ("ScrLk", "Scroll Lock"),
    ("Pause", "Pause"),
    ("Ins", "Insert"),
    ("Home", "Home"),
    ("PgUp", "Page Up"),
    ("Del", "Delete"),
    ("End", "End"),
    ("PgDn", "Page Down"),
    ("→", "Right"),
    ("←", "Left"),
    ("↓", "Down"),
    ("↑", "Up"),
    ("NumLk", "Num Lock"),
    ("Num /", "Number pad /"),
    ("Num *", "Number pad *"),
    ("Num -", "Number pad -"),
    ("Num +", "Number pad +"),
    ("Num ⏎", "Number pad Enter"),
    ("Num 1", "Number pad 1"),
    ("Num 2", "Number pad 2"),
    ("Num 3", "Number pad 3"),
    ("Num 4", "Number pad 4"),
    ("Num 5", "Number pad 5"),
    ("Num 6", "Number pad 6"),
    ("Num 7", "Number pad 7"),
    ("Num 8", "Number pad 8"),
    ("Num 9", "Number pad 9"),
    ("Num 0", "Number pad 0"),
    ("Num .", "Number pad ."),
    ("ISO \\", "ISO backslash"),
    ("Menu", "Menu"),
    ("Power", "Power (keyboard page)"),
    ("Num =", "Number pad ="),
    ("F13", "F13"),
    ("F14", "F14"),
    ("F15", "F15"),
    ("F16", "F16"),
    ("F17", "F17"),
    ("F18", "F18"),
    ("F19", "F19"),
    ("F20", "F20"),
    ("F21", "F21"),
    ("F22", "F22"),
    ("F23", "F23"),
    ("F24", "F24"),
    ("Exec", "Execute"),
    ("Help", "Help"),
    ("Menu2", "Menu (usage 76)"),
    ("Select", "Select"),
    ("Stop", "Stop (keyboard page)"),
    ("Again", "Again"),
    ("Undo", "Undo"),
    ("Cut", "Cut"),
    ("Copy", "Copy"),
    ("Paste", "Paste"),
    ("Find", "Find"),
    ("Mute2", "Mute (keyboard page)"),
    ("Vol+2", "Volume up (keyboard page)"),
    ("Vol-2", "Volume down (keyboard page)"),
    ("LkCaps", "Locking Caps Lock"),
    ("LkNum", "Locking Num Lock"),
    ("LkScr", "Locking Scroll Lock"),
    ("Num ,", "Number pad comma"),
    ("Num =2", "Number pad = (AS/400)"),
    ("Intl1", "International 1"),
    ("Intl2", "International 2"),
    ("Intl3", "International 3"),
    ("Intl4", "International 4"),
    ("Intl5", "International 5"),
    ("Intl6", "International 6"),
    ("Intl7", "International 7"),
    ("Intl8", "International 8"),
    ("Intl9", "International 9"),
    ("Lang1", "Language 1"),
    ("Lang2", "Language 2"),
];

const MODIFIERS: [(&str, &str); 8] = [
    ("Ctrl", "Left Ctrl"),
    ("Shift", "Left Shift"),
    ("Alt", "Left Alt"),
    ("Win", "Left Win"),
    ("RCtrl", "Right Ctrl"),
    ("RShift", "Right Shift"),
    ("RAlt", "Right Alt"),
    ("RWin", "Right Win"),
];

/// 0x00A5 to 0x00BE.
const SYSTEM_AND_MEDIA: [(&str, &str); 26] = [
    ("Power", "System power"),
    ("Sleep", "System sleep"),
    ("Wake", "System wake"),
    ("Mute", "Mute"),
    ("Vol+", "Volume up"),
    ("Vol-", "Volume down"),
    ("Next", "Next track"),
    ("Prev", "Previous track"),
    ("Stop", "Stop playing"),
    ("Play", "Play / pause"),
    ("Media", "Media player"),
    ("Eject", "Eject"),
    ("Mail", "Mail"),
    ("Calc", "Calculator"),
    ("Files", "My computer"),
    ("Search", "Browser search"),
    ("WWW", "Browser home"),
    ("Back", "Browser back"),
    ("Fwd", "Browser forward"),
    ("WStop", "Browser stop"),
    ("Reload", "Browser refresh"),
    ("Favs", "Browser favourites"),
    ("FFwd", "Fast forward"),
    ("Rew", "Rewind"),
    ("Bri+", "Screen brightness up"),
    ("Bri-", "Screen brightness down"),
];

/// 0x00F0 to 0x00FC.
const MOUSE: [(&str, &str); 13] = [
    ("Ms ↑", "Mouse up"),
    ("Ms ↓", "Mouse down"),
    ("Ms ←", "Mouse left"),
    ("Ms →", "Mouse right"),
    ("Btn 1", "Mouse button 1"),
    ("Btn 2", "Mouse button 2"),
    ("Btn 3", "Mouse button 3"),
    ("Btn 4", "Mouse button 4"),
    ("Btn 5", "Mouse button 5"),
    ("Whl ↑", "Wheel up"),
    ("Whl ↓", "Wheel down"),
    ("Whl ←", "Wheel left"),
    ("Whl →", "Wheel right"),
];

/// 0x5CC2 to 0x5CD4.
const LIGHTING: [(&str, &str); 19] = [
    ("Light", "Backlight on / off"),
    ("Fx +", "Next effect"),
    ("Fx -", "Previous effect"),
    ("Col +", "Colour forward"),
    ("Col -", "Colour back"),
    ("Sat +", "Saturation up"),
    ("Sat -", "Saturation down"),
    ("Lum +", "Brightness up"),
    ("Lum -", "Brightness down"),
    ("Spd +", "Backlight faster"),
    ("Spd -", "Backlight slower"),
    ("Fx 6", "Effect 6"),
    ("Fx 5", "Effect 5"),
    ("Fx 1", "Effect 1"),
    ("Fx 4", "Effect 4"),
    ("Fx 11", "Effect 11"),
    ("Fx 10", "Effect 10"),
    ("Fx 12", "Effect 12"),
    ("Fx 15", "Effect 15"),
];

/// 0x5F80 to 0x5F8C on V0111 and V0112, by the vendor's names where it has them.
const VENDOR: [(&str, &str); 13] = [
    ("2.4G", "2.4G mode (held with Fn: pairing, and a restart)"),
    ("BT 1", "Bluetooth 1 (selects the device and restarts)"),
    ("BT 2", "Bluetooth 2 (selects the device and restarts)"),
    ("BT 3", "Bluetooth 3 (selects the device and restarts)"),
    ("WinLk", "Win-key lock"),
    ("LED", "Indicator light mode"),
    ("LEDcol", "Indicator light colour"),
    ("Screen", "What the screen shows"),
    ("Scan", "Key scan mode"),
    ("Scr on", "Screen on / off"),
    ("RESET", "VIA mode switch: held 3 s, a factory reset"),
    ("Mac/Win", "The slide switch's own code (Win / Mac layout)"),
    ("Win+C", "Win + C (Win + Space in the Mac layout)"),
];

const RISK_MODE_SWITCH: &str = "held for 3 seconds, this key switches the keyboard's VIA mode and resets its key maps, macros and lighting to the factory state";
const RISK_RESET: &str = "held for 3 seconds together with Fn, this key resets all of the keyboard's settings to the factory state";
const RISK_WIRELESS: &str =
    "this key belongs to the wireless modes: it starts pairing and restarts the keyboard";
const RISK_SCAN: &str =
    "this key changes the keyboard's key scan mode, which changes how typing behaves";
const RISK_SLIDE: &str =
    "this is the slide switch's own code: while the key is held the keyboard is in its Mac layout";
const RISK_V0104: &str = "on firmware V0104 the codes from 5C00 up were not all read; what this one does there is not known";

impl Keycode {
    pub const NONE: Keycode = Keycode(0x0000);
    pub const MUTE: Keycode = Keycode(0x00A8);
    pub const VOLUME_UP: Keycode = Keycode(0x00A9);
    pub const VOLUME_DOWN: Keycode = Keycode(0x00AA);
    pub const FN_STORED: Keycode = Keycode(0x5F10);
    pub const FN_MODE_9: Keycode = Keycode(0x5101);
    pub const FN_MODE_11: Keycode = Keycode(0x5221);
    pub const RESET: Keycode = Keycode(0x5C00);
    pub const MACRO_0: Keycode = Keycode(0x5F12);
    pub const VIA_MODE_SWITCH: Keycode = Keycode(0x5F8A);
    pub const SLIDE_SWITCH: Keycode = Keycode(0x5F8B);
    /// The slide switch's code in V0104.
    pub const SLIDE_SWITCH_V0104: Keycode = Keycode(0x5F8D);

    pub fn to_bytes(self) -> [u8; 2] {
        self.0.to_be_bytes()
    }

    pub fn from_bytes(b: [u8; 2]) -> Keycode {
        Keycode(u16::from_be_bytes(b))
    }

    /// The older-numbering code the firmware dispatches on. V0104 knows the older numbering
    /// only, so there nothing is converted.
    pub fn canonical(self, firmware: Firmware) -> Keycode {
        if firmware == Firmware::V0104 {
            return self;
        }
        let c = self.0;
        Keycode(match c {
            0x00CD..=0x00D5 => 0x00F0 + (c - 0x00CD),
            0x00D9..=0x00DC => 0x00F9 + (c - 0x00D9),
            0x5200..=0x5207 => 0x5010 + (c - 0x5200),
            0x5220..=0x5227 => 0x5100 + (c - 0x5220),
            0x5260..=0x5267 => 0x5300 + (c - 0x5260),
            0x5280..=0x5287 => 0x5400 + (c - 0x5280),
            0x52C0..=0x52C7 => 0x5800 + (c - 0x52C0),
            0x7C00 => 0x5C00,
            0x7C13 => 0x5C14,
            0x7C16 => 0x5C16,
            0x7820..=0x7832 => 0x5CC2 + (c - 0x7820),
            0x7702..=0x7711 => 0x5F12 + (c - 0x7702),
            0x7F00..=0x7F15 => 0x5F80 + (c - 0x7F00),
            c => c,
        })
    }

    pub fn kind(self, firmware: Firmware) -> Kind {
        let c = self.canonical(firmware).0;
        let n = (c & 0x0F) as u8;
        match c {
            0x0000 => Kind::None,
            0x0004..=0x0091 => Kind::Key,
            0x00E0..=0x00E7 => Kind::Modifier,
            0x00A5..=0x00A7 => Kind::System,
            0x00A8..=0x00BE => Kind::Media,
            0x00F0..=0x00FC => Kind::Mouse,
            0x021E..=0x0238 => Kind::ShiftedKey,
            0x5F10 => Kind::LayerHold(1),
            0x5F11 => Kind::LayerHold(2),
            0x412C | 0x422C | 0x432C => Kind::LayerTapSpace((c >> 8 & 0x0F) as u8),
            0x5010..=0x5017 => Kind::LayerTo(n),
            0x5100..=0x5107 => Kind::LayerHold(n),
            0x5300..=0x5307 => Kind::LayerToggle(n),
            0x5400..=0x5407 => Kind::LayerOneShot(n),
            0x5800..=0x5807 => Kind::LayerTapToggle(n),
            0x5C00 | 0x5C14 | 0x5C16 => Kind::Option,
            0x5CC2..=0x5CD4 => Kind::Lighting,
            0x5CD7..=0x5CD9 | 0x5CF3..=0x5CF6 | 0x7C18..=0x7C1E => Kind::SpaceCadet,
            0x5F12..=0x5F21 => Kind::Macro((c - 0x5F12) as u8),
            0x5F80..=0x5F95 => Kind::Vendor((c - 0x5F80) as u8),
            _ => Kind::Unknown,
        }
    }

    /// Whether this key holds layer 1 while it is down: an Fn key.
    pub fn is_fn(self, firmware: Firmware) -> bool {
        self.kind(firmware) == Kind::LayerHold(1)
    }

    pub fn risk(self, firmware: Firmware) -> Risk {
        if self.0 == 0xFFFF {
            return Risk::Refused(
                "the keyboard takes a stored FFFF for an empty place in its memory",
            );
        }
        let c = self.canonical(firmware).0;
        if firmware == Firmware::V0104 && c >= 0x5C00 {
            return Risk::NeedsConfirmation(RISK_V0104);
        }
        match (c, self.kind(firmware)) {
            (0x5F8A, _) => Risk::NeedsConfirmation(RISK_MODE_SWITCH),
            (0x5C00, _) => Risk::NeedsConfirmation(RISK_RESET),
            (0x5F80..=0x5F83, _) => Risk::NeedsConfirmation(RISK_WIRELESS),
            (0x5F88, _) => Risk::NeedsConfirmation(RISK_SCAN),
            (0x5F8B, _) => Risk::NeedsConfirmation(RISK_SLIDE),
            (0x5F8D..=0x5F95, _) | (_, Kind::Unknown | Kind::LayerTapToggle(_)) => {
                Risk::DoesNothing
            }
            _ => Risk::None,
        }
    }

    /// The only way to get a code that the link will write.
    pub fn checked(
        self,
        firmware: Firmware,
        ok: Option<Confirmed>,
    ) -> Result<CheckedKeycode, ViaError> {
        match (self.risk(firmware), ok) {
            (Risk::None | Risk::DoesNothing, _) | (Risk::NeedsConfirmation(_), Some(_)) => {
                Ok(CheckedKeycode(self))
            }
            (risk, _) => Err(ViaError::Keycode { code: self.0, risk }),
        }
    }

    fn names(self, firmware: Firmware) -> (String, String) {
        let c = self.canonical(firmware).0;
        let pair = |(short, long): (&str, &str)| (short.to_string(), long.to_string());
        let hex = || (format!("{:04X}", self.0), format!("Code {:04X}", self.0));
        match self.kind(firmware) {
            Kind::None => ("".into(), "Nothing".into()),
            Kind::Key => pair(KEYS[usize::from(c - 0x0004)]),
            Kind::Modifier => pair(MODIFIERS[usize::from(c - 0x00E0)]),
            Kind::System | Kind::Media => pair(SYSTEM_AND_MEDIA[usize::from(c - 0x00A5)]),
            Kind::Mouse => pair(MOUSE[usize::from(c - 0x00F0)]),
            Kind::ShiftedKey => {
                let (short, long) = KEYS[usize::from((c & 0xFF) - 0x0004)];
                (format!("⇧{short}"), format!("Shift + {long}"))
            }
            Kind::LayerHold(1) => ("Fn".into(), "Fn: layer 1 while held".into()),
            Kind::LayerHold(n) => (format!("Hold {n}"), format!("Layer {n} while held")),
            Kind::LayerTapSpace(n) => (
                format!("{n}/Spc"),
                format!("Layer {n} while held, Space when tapped"),
            ),
            Kind::LayerTo(n) => (format!("To {n}"), format!("Go to layer {n}")),
            Kind::LayerToggle(n) => (format!("Tog {n}"), format!("Toggle layer {n}")),
            Kind::LayerOneShot(n) => (format!("Next {n}"), format!("Layer {n} for the next key")),
            Kind::LayerTapToggle(n) => (
                format!("TT {n}"),
                format!("Tap-toggle layer {n} (does nothing on this keyboard)"),
            ),
            Kind::Option => match c {
                0x5C00 => ("Reset", "Factory reset (held 3 s with Fn)"),
                0x5C14 => ("NKRO", "N-key rollover on / off"),
                _ => ("Esc/`", "Escape, or ` with Shift or Win"),
            }
            .pipe(pair),
            Kind::Lighting => pair(LIGHTING[usize::from(c - 0x5CC2)]),
            Kind::SpaceCadet => (
                format!("{:04X}", self.0),
                format!(
                    "Modifier that types a bracket or Enter when tapped ({:04X})",
                    self.0
                ),
            ),
            Kind::Macro(n) => (format!("M{n}"), format!("Macro {n}")),
            Kind::Vendor(n) if firmware != Firmware::V0104 && usize::from(n) < VENDOR.len() => {
                pair(VENDOR[usize::from(n)])
            }
            Kind::Vendor(_) | Kind::Unknown => hex(),
        }
    }

    /// The legend for a key cap: "A", "Vol+", "Fn", "M3".
    pub fn short(self, firmware: Firmware) -> String {
        self.names(firmware).0
    }

    /// The name in full: "Volume up", "Fn: layer 1 while held", "Macro 3".
    pub fn label(self, firmware: Firmware) -> String {
        self.names(firmware).1
    }
}

trait Pipe: Sized {
    fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R {
        f(self)
    }
}
impl<T> Pipe for T {}

/// The codes a key can be given, in groups, for a firmware version. All are in the older
/// numbering, which every analysed version acts on. On V0104 the groups from 5C00 up are left
/// out: its codes there were not all read.
pub fn choices(firmware: Firmware) -> Vec<(&'static str, Vec<Keycode>)> {
    let range = |codes: std::ops::RangeInclusive<u16>| codes.map(Keycode).collect::<Vec<_>>();
    let list = |codes: &[u16]| codes.iter().copied().map(Keycode).collect::<Vec<_>>();
    let mut groups = vec![
        ("Letters", range(0x04..=0x1D)),
        (
            "Digits and punctuation",
            [range(0x1E..=0x27), range(0x2D..=0x31), range(0x33..=0x38)].concat(),
        ),
        (
            "Editing and moving",
            list(&[
                0x29, 0x2B, 0x39, 0x2A, 0x28, 0x2C, 0x49, 0x4C, 0x4A, 0x4D, 0x4B, 0x4E, 0x52, 0x51,
                0x50, 0x4F, 0x46, 0x47, 0x48, 0x65,
            ]),
        ),
        (
            "Function keys",
            [range(0x3A..=0x45), range(0x68..=0x73)].concat(),
        ),
        ("Modifiers", range(0xE0..=0xE7)),
        ("Number pad", [range(0x53..=0x63), list(&[0x67])].concat()),
        (
            "Media and system",
            [range(0xA8..=0xBE), range(0xA5..=0xA7)].concat(),
        ),
        ("Mouse", range(0xF0..=0xFC)),
        ("Shift + key", range(0x021E..=0x0238)),
        (
            "Layers",
            list(&[
                0x5101, 0x5102, 0x5103, 0x5010, 0x5011, 0x5012, 0x5013, 0x5301, 0x5302, 0x5303,
                0x5401, 0x5402, 0x5403, 0x412C, 0x422C, 0x432C,
            ]),
        ),
    ];
    if firmware != Firmware::V0104 {
        groups.push(("Lighting", range(0x5CC2..=0x5CD4)));
        groups.push(("Macros", range(0x5F12..=0x5F21)));
        groups.push((
            "Keyboard",
            list(&[
                0x5C14, 0x5C16, 0x5F84, 0x5F85, 0x5F86, 0x5F87, 0x5F89, 0x5F8C, 0x5F88, 0x5F80,
                0x5F81, 0x5F82, 0x5F83, 0x5C00, 0x5F8A,
            ]),
        ));
    }
    groups.push(("Nothing", list(&[0x0000])));
    groups
}
