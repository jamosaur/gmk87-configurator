//! The macro buffer (section 4.15): 512 bytes that hold all 16 macros, each ended by a `00`.
//!
//! The encoding inside a macro is from a reading of the firmware's macro player: a byte is a
//! character to type, and `01` begins an action (tap, press, release, delay).

use super::{DATA_MAX, MACRO_BYTES, MACRO_COUNT};
use crate::usb::UsbError;

#[derive(Clone, PartialEq, Eq)]
pub struct MacroBuffer(pub(super) [u8; MACRO_BYTES]);

impl std::fmt::Debug for MacroBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MacroBuffer({})", self.to_hex())
    }
}

impl MacroBuffer {
    pub fn from_bytes(bytes: [u8; MACRO_BYTES]) -> MacroBuffer {
        MacroBuffer(bytes)
    }

    pub fn bytes(&self) -> &[u8; MACRO_BYTES] {
        &self.0
    }

    /// All `FF`: an empty or blank record.
    pub fn is_blank(&self) -> bool {
        self.0.iter().all(|&b| b == 0xFF)
    }

    /// The 16 macros: the byte strings between the `00` terminators. What follows the 16th
    /// terminator is not part of any macro.
    pub fn macros(&self) -> Vec<Vec<u8>> {
        let mut out: Vec<Vec<u8>> = self
            .0
            .split(|&b| b == 0)
            .take(MACRO_COUNT)
            .map(<[u8]>::to_vec)
            .collect();
        // The last piece of a buffer without that many terminators is cut off by the end.
        out.resize(MACRO_COUNT, Vec::new());
        out
    }

    /// Bytes that 16 macros take in the buffer, terminators included.
    pub fn used(macros: &[Vec<u8>]) -> usize {
        macros.iter().map(|m| m.len() + 1).sum()
    }

    /// Joins up to 16 macros with `00` terminators. Refuses more than the buffer holds with its
    /// last byte left `00`, a `00` inside a macro, and an image that starts with four `FF`.
    pub fn from_macros(macros: &[Vec<u8>]) -> Result<MacroBuffer, UsbError> {
        if macros.len() > MACRO_COUNT {
            return Err(UsbError::Invalid(format!(
                "the keyboard holds {MACRO_COUNT} macros, not {}",
                macros.len()
            )));
        }
        if let Some(n) = macros.iter().position(|m| m.contains(&0)) {
            return Err(UsbError::Invalid(format!(
                "macro {n} holds a 00 byte, which would end it early"
            )));
        }
        let mut bytes = [0u8; MACRO_BYTES];
        let mut at = 0;
        for m in macros {
            // Byte 511 stays 00.
            if at + m.len() + 1 > MACRO_BYTES {
                return Err(UsbError::Invalid(format!(
                    "the macros take {} bytes and the keyboard has room for {MACRO_BYTES}",
                    MacroBuffer::used(macros)
                )));
            }
            bytes[at..at + m.len()].copy_from_slice(m);
            at += m.len() + 1;
        }
        MacroBuffer(bytes).writable()
    }

    /// The checks of section 5.8 on an image that is to be written.
    pub fn writable(self) -> Result<MacroBuffer, UsbError> {
        if self.0[MACRO_BYTES - 1] != 0 {
            return Err(UsbError::Invalid(
                "the last byte of the macro buffer must be 00".into(),
            ));
        }
        if self.0[..4] == [0xFF; 4] {
            return Err(UsbError::Invalid(
                "a macro buffer that starts with FF FF FF FF would be taken for an empty one"
                    .into(),
            ));
        }
        Ok(self)
    }

    /// The 19 data packets of section 5.8: offsets 0, 28, ... 476, then 484, which overlaps the
    /// one before and is the only way to reach the last bytes with a size of 28.
    pub fn chunks(&self) -> Vec<(u16, [u8; DATA_MAX])> {
        let last = MACRO_BYTES - DATA_MAX;
        (0..last)
            .step_by(DATA_MAX)
            .chain([last])
            .map(|o| {
                (
                    o as u16,
                    self.0[o..o + DATA_MAX].try_into().expect("28 bytes"),
                )
            })
            .collect()
    }

    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn from_hex(text: &str) -> Result<MacroBuffer, String> {
        let text = text.trim();
        if text.len() != 2 * MACRO_BYTES || !text.is_ascii() {
            return Err(format!(
                "a macro buffer is {} hex digits, not {}",
                2 * MACRO_BYTES,
                text.len()
            ));
        }
        let mut bytes = [0u8; MACRO_BYTES];
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16)
                .map_err(|_| "the macro buffer holds something that is not a hex digit")?;
        }
        Ok(MacroBuffer(bytes))
    }
}

/// One thing a macro does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Characters typed as they are.
    Text(String),
    /// Press and release the key with this HID usage.
    Tap(u8),
    Down(u8),
    Up(u8),
    /// Wait. The unit was not traced in the firmware; standard VIA means milliseconds.
    Delay(u32),
    /// A byte this program has no meaning for, kept as it is.
    Raw(u8),
}

/// The steps of one macro's bytes. Never fails: what is not understood becomes [`Step::Raw`].
pub fn decode(bytes: &[u8]) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        let (step, used) = match rest {
            [1, kind @ 1..=3, key, ..] if *key != 0 => (
                match kind {
                    1 => Step::Tap(*key),
                    2 => Step::Down(*key),
                    _ => Step::Up(*key),
                },
                3,
            ),
            [1, 4, tail @ ..] => {
                let digits = tail.iter().take_while(|b| b.is_ascii_digit()).count();
                let number = std::str::from_utf8(&tail[..digits])
                    .ok()
                    .and_then(|d| d.parse::<u32>().ok());
                match (number, tail.get(digits)) {
                    (Some(n), Some(b'|')) => (Step::Delay(n), 2 + digits + 1),
                    _ => (Step::Raw(1), 1),
                }
            }
            [b @ 0x20..=0x7E, ..] => (Step::Text((*b as char).to_string()), 1),
            [b, ..] => (Step::Raw(*b), 1),
            [] => break,
        };
        match (steps.last_mut(), &step) {
            (Some(Step::Text(run)), Step::Text(more)) => run.push_str(more),
            _ => steps.push(step),
        }
        i += used;
    }
    steps
}

/// The bytes of one macro.
pub fn encode(steps: &[Step]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let key = |k: u8| {
        if k == 0 {
            Err("a key with usage 00 cannot be in a macro".to_string())
        } else {
            Ok(k)
        }
    };
    for step in steps {
        match step {
            Step::Text(text) => {
                for c in text.chars() {
                    if !(' '..='~').contains(&c) {
                        return Err(format!(
                            "{c:?} cannot be typed by a macro: only plain ASCII characters can"
                        ));
                    }
                    out.push(c as u8);
                }
            }
            Step::Tap(k) => out.extend([1, 1, key(*k)?]),
            Step::Down(k) => out.extend([1, 2, key(*k)?]),
            Step::Up(k) => out.extend([1, 3, key(*k)?]),
            Step::Delay(n) => {
                out.extend([1, 4]);
                out.extend(n.to_string().bytes());
                out.push(b'|');
            }
            Step::Raw(0) => return Err("a 00 byte would end the macro".into()),
            Step::Raw(b) => out.push(*b),
        }
    }
    Ok(out)
}

/// The key code of a usage a macro can press: an ordinary key or a modifier, not the layer and
/// lighting codes of the key map.
fn usage_code(usage: u8) -> Option<super::Keycode> {
    use super::{Firmware, Keycode, Kind};
    let code = Keycode(u16::from(usage));
    matches!(code.kind(Firmware::V0112), Kind::Key | Kind::Modifier).then_some(code)
}

/// The name a key is written with: its name in full, without spaces.
fn key_name(usage: u8) -> Option<String> {
    usage_code(usage).map(|code| code.label(super::Firmware::V0112).replace(' ', ""))
}

fn key_named(name: &str) -> Option<u8> {
    let wanted = name.replace(' ', "").to_ascii_lowercase();
    if let Some(hex) = wanted.strip_prefix("0x") {
        return u8::from_str_radix(hex, 16).ok().filter(|&k| k != 0);
    }
    let alias = match wanted.as_str() {
        "ctrl" | "lctrl" => Some(0xE0),
        "shift" | "lshift" => Some(0xE1),
        "alt" | "lalt" => Some(0xE2),
        "win" | "lwin" | "gui" | "cmd" => Some(0xE3),
        "rctrl" => Some(0xE4),
        "rshift" => Some(0xE5),
        "ralt" | "altgr" => Some(0xE6),
        "rwin" => Some(0xE7),
        "esc" => Some(0x29),
        "bksp" => Some(0x2A),
        "del" => Some(0x4C),
        "ins" => Some(0x49),
        "pgup" => Some(0x4B),
        "pgdn" => Some(0x4E),
        "return" => Some(0x28),
        _ => None,
    };
    // Its name in full, or what is printed on it.
    let legend = |usage: u8| {
        usage_code(usage).map(|code| {
            code.short(super::Firmware::V0112)
                .replace(' ', "")
                .to_ascii_lowercase()
        })
    };
    alias
        .or_else(|| {
            (1..=0xE7u8)
                .find(|&usage| key_name(usage).is_some_and(|n| n.to_ascii_lowercase() == wanted))
        })
        .or_else(|| (1..=0xE7u8).find(|&usage| legend(usage).is_some_and(|n| n == wanted)))
}

/// A macro as one line of text: characters are typed as they are, and braces hold the rest:
/// `{Enter}` taps a key, `{+LeftShift}` presses one, `{-LeftShift}` releases it, `{250ms}`
/// waits, `{{` is a brace to type, `{#FF}` is a byte kept as it was read.
pub fn to_text(steps: &[Step]) -> String {
    let name = |k: &u8| key_name(*k).unwrap_or_else(|| format!("0x{k:02X}"));
    steps
        .iter()
        .map(|step| match step {
            Step::Text(text) => text.replace('{', "{{"),
            Step::Tap(k) => format!("{{{}}}", name(k)),
            Step::Down(k) => format!("{{+{}}}", name(k)),
            Step::Up(k) => format!("{{-{}}}", name(k)),
            Step::Delay(n) => format!("{{{n}ms}}"),
            Step::Raw(b) => format!("{{#{b:02X}}}"),
        })
        .collect()
}

/// Reads the text form of [`to_text`].
pub fn parse(text: &str) -> Result<Vec<Step>, String> {
    let mut steps: Vec<Step> = Vec::new();
    let typed = |steps: &mut Vec<Step>, c: char| match steps.last_mut() {
        Some(Step::Text(run)) => run.push(c),
        _ => steps.push(Step::Text(c.to_string())),
    };
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c != '{' {
            typed(&mut steps, c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("{{") {
            typed(&mut steps, '{');
            rest = after;
            continue;
        }
        let end = rest
            .find('}')
            .ok_or("a { is not closed: write {{ to type a brace")?;
        let inside = rest[1..end].trim();
        rest = &rest[end + 1..];
        let key = |name: &str| {
            key_named(name).ok_or(format!(
                "{{{inside}}}: no key is called \"{}\"",
                name.trim()
            ))
        };
        let step = if let Some(hex) = inside.strip_prefix('#') {
            Step::Raw(
                u8::from_str_radix(hex, 16)
                    .ok()
                    .filter(|&b| b != 0)
                    .ok_or(format!("{{{inside}}} is not a byte"))?,
            )
        } else if let Some(number) = inside
            .strip_suffix("ms")
            .filter(|n| !n.is_empty() && n.trim().bytes().all(|b| b.is_ascii_digit()))
        {
            Step::Delay(
                number
                    .trim()
                    .parse()
                    .map_err(|_| format!("{{{inside}}}: the wait is too long"))?,
            )
        } else if let Some(name) = inside.strip_prefix('+').filter(|n| !n.trim().is_empty()) {
            Step::Down(key(name)?)
        } else if let Some(name) = inside.strip_prefix('-').filter(|n| !n.trim().is_empty()) {
            Step::Up(key(name)?)
        } else if inside.is_empty() {
            return Err("{} is empty: put a key's name in it".into());
        } else {
            Step::Tap(key(inside)?)
        };
        steps.push(step);
    }
    Ok(steps)
}

/// What is doubtful about a macro, for the user to read before it is written.
pub fn warnings(steps: &[Step]) -> Vec<String> {
    let mut out = Vec::new();
    let odd: String = steps
        .iter()
        .filter_map(|s| {
            if let Step::Text(text) = s {
                Some(text.as_str())
            } else {
                None
            }
        })
        .flat_map(str::chars)
        .filter(|c| !c.is_ascii_alphanumeric() && *c != ' ')
        .fold(String::new(), |mut seen, c| {
            if !seen.contains(c) {
                seen.push(c);
            }
            seen
        });
    if !odd.is_empty() {
        out.push(format!(
            "The keyboard's macro player was read to type letters, digits and spaces only; {odd} will probably type nothing. Use key steps instead, such as {{+LeftShift}}{{1}}{{-LeftShift}}."
        ));
    }
    let mut held: Vec<u8> = Vec::new();
    for step in steps {
        match step {
            Step::Down(k) => held.push(*k),
            Step::Up(k) => held.retain(|h| h != k),
            _ => {}
        }
    }
    if !held.is_empty() {
        out.push("A key is pressed and never released.".into());
    }
    if steps.iter().any(|s| matches!(s, Step::Raw(_))) {
        out.push("It holds bytes this program has no meaning for; they are written back as they were read.".into());
    }
    out
}
