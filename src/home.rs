//! The Home tab: what the connected keyboard reports about itself.
//!
//! Everything shown comes from one harmless read (the device block and the settings record) and
//! from the USB device list. The only thing the page writes is a switch of the Keys card, when
//! it is turned: one settings write for the one byte.

use crate::app::{Editor, KeySetting, Reading};
use crate::lighting::led_colour;
use crate::ui::rgb8;
use gmk87_assets::usb::record::{
    BRIGHTNESS_MAX, INDICATOR_COLOURS, SPEED_MAX, slots_fit, version_name,
};
use gmk87_assets::usb::{Failure, Info, SLOT_CAPACITY, UsbError};
use rune::{El, TextStyle, col, el, icon, row, text};
use rune_kit::{Button, Kit, Switch, glyphs};

/// One line of a card: a name and what the keyboard says.
#[derive(Debug, PartialEq)]
pub struct Fact {
    pub label: &'static str,
    pub value: String,
    /// A colour to show beside the value.
    pub swatch: Option<[u8; 3]>,
    /// The value is a setting that a switch turns, and whether it is on.
    pub toggle: Option<(KeySetting, bool)>,
}

#[derive(Debug, PartialEq)]
pub struct Group {
    pub id: &'static str,
    pub title: &'static str,
    pub facts: Vec<Fact>,
}

fn fact(label: &'static str, value: impl Into<String>) -> Fact {
    Fact {
        label,
        value: value.into(),
        swatch: None,
        toggle: None,
    }
}

fn switch(
    label: &'static str,
    setting: KeySetting,
    config: &gmk87_assets::usb::ConfigRecord,
) -> Fact {
    let on = setting.get(config);
    Fact {
        label,
        value: on_off(on).into(),
        swatch: None,
        toggle: Some((setting, on)),
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "On" } else { "Off" }
}

fn frames(count: u8) -> String {
    match count {
        0 => "Empty".into(),
        1 => "1 frame".into(),
        n => format!("{n} frames"),
    }
}

/// The version of the firmware that is running: the USB descriptor says it directly; the device
/// block names the firmware that last set up the settings, which is usually the same.
pub fn firmware(info: &Info) -> u16 {
    info.usb
        .as_ref()
        .map_or(info.device.firmware_version(), |usb| usb.firmware_version)
}

/// Everything the page lists, card by card.
pub fn groups(info: &Info) -> Vec<Group> {
    let (device, config) = (&info.device, &info.config);
    let running = firmware(info);

    let mut keyboard = vec![fact("Firmware", version_name(running))];
    if device.firmware_version() != running {
        keyboard.push(fact(
            "Settings set up by",
            version_name(device.firmware_version()),
        ));
    }
    if let Some(usb) = &info.usb {
        let name: Vec<&str> = [usb.manufacturer.as_deref(), usb.product.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        if !name.is_empty() {
            keyboard.push(fact("Name", name.join(" ")));
        }
    }
    keyboard.push(fact(
        "USB ID",
        format!("{:04X}:{:04X}", device.vendor_id(), device.product_id()),
    ));
    if let Some(usb) = &info.usb {
        let interface = usb
            .interface
            .map_or(String::new(), |n| format!(", interface {n}"));
        keyboard.push(fact(
            "Connection",
            format!("Wired USB ({}{interface})", usb.path),
        ));
    }
    let (w, h) = device.screen_size();
    keyboard.push(fact("Screen", format!("{w} × {h} pixels")));

    let (slot0, slot1) = config.slot_frames();
    let used = usize::from(slot0) + usize::from(slot1);
    let mut screen = vec![
        fact(
            "Showing",
            config
                .display_mode()
                .map_or(format!("Unknown ({})", config.bytes()[33]), |m| {
                    m.label().into()
                }),
        ),
        fact("Image slot 0", frames(slot0)),
        fact("Image slot 1", frames(slot1)),
        fact(
            "Free",
            if slots_fit(slot0, slot1) {
                format!("{} of {SLOT_CAPACITY} frames", SLOT_CAPACITY - used)
            } else {
                format!("{used} frames counted, but only {SLOT_CAPACITY} fit")
            },
        ),
        fact(
            "Image frame time",
            format!("{} ms", config.frame_interval_ms()),
        ),
        fact("Startup animation", frames(device.startup_frames())),
    ];
    // The firmware never writes the running time back: this is when the clock was last set.
    screen.push(fact(
        "Clock last set",
        config.time().map_or("Not a valid time".into(), |t| {
            format!("{} {} ({})", t.date(), t.time(), t.weekday_name())
        }),
    ));

    let mut lighting = vec![
        // The switch for the key backlight and the indicator light together. With it on and the
        // effect called Off, the indicator is lit by itself.
        fact("Lighting", on_off(!config.backlight_off())),
        fact(
            "Effect",
            config.backlight_effect_name().map_or(
                format!("Unknown ({})", config.backlight_effect()),
                str::to_owned,
            ),
        ),
        fact(
            "Brightness",
            format!("{}/{BRIGHTNESS_MAX}", config.backlight_brightness()),
        ),
        fact("Speed", speed(config.backlight_speed())),
    ];
    if config.backlight_rainbow() {
        lighting.push(fact("Colour", "Rainbow"));
    } else {
        let rgb = config.backlight_rgb();
        lighting.push(Fact {
            label: "Colour",
            value: format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]),
            swatch: Some(rgb),
            toggle: None,
        });
    }
    lighting.push(fact(
        "Saturation",
        format!(
            "{}%",
            (u32::from(config.backlight_saturation()) * 100 + 127) / 255
        ),
    ));
    lighting.push(fact(
        "Indicator light",
        config
            .indicator_mode()
            .map_or(format!("Unknown ({})", config.bytes()[28]), |m| {
                m.label().into()
            }),
    ));
    if config.indicator_rainbow() {
        lighting.push(fact("Indicator colour", "Rainbow"));
    } else {
        match INDICATOR_COLOURS.get(usize::from(config.indicator_colour())) {
            Some(&(name, rgb)) => lighting.push(Fact {
                label: "Indicator colour",
                value: name.into(),
                swatch: Some(rgb),
                toggle: None,
            }),
            None => lighting.push(fact(
                "Indicator colour",
                format!("Unknown ({})", config.indicator_colour()),
            )),
        }
    }
    lighting.push(fact(
        "Indicator brightness",
        format!("{}/{BRIGHTNESS_MAX}", config.indicator_level()),
    ));

    let mut keys = vec![
        switch("N-key rollover", KeySetting::Nkro, config),
        switch("Windows key lock", KeySetting::WinLock, config),
        switch("Swap WASD and arrows", KeySetting::WasdSwap, config),
    ];
    // Firmware before V0111 has neither setting.
    if running >= 0x0111 {
        keys.push(fact(
            "Key scan mode",
            match config.scan_mode() {
                0x00 => "Normal".to_string(),
                0xFF => "Alternate fast mode".to_string(),
                other => format!("Unknown ({other:#04X})"),
            },
        ));
        keys.push(fact("VIA protocol", config.via_protocol().to_string()));
    }

    vec![
        Group {
            id: "keyboard",
            title: "Keyboard",
            facts: keyboard,
        },
        Group {
            id: "screen",
            title: "Screen",
            facts: screen,
        },
        Group {
            id: "lighting",
            title: "Lighting",
            facts: lighting,
        },
        Group {
            id: "keys",
            title: "Keys",
            facts: keys,
        },
    ]
}

/// The speed as the Lighting tab counts it: 1 is the slowest. The keyboard stores it the other
/// way round, 0 for the fastest.
fn speed(level: u8) -> String {
    format!("{}/{}", SPEED_MAX - level.min(SPEED_MAX) + 1, SPEED_MAX + 1)
}

/// Things about this keyboard that want attention.
pub fn notices(info: &Info) -> Vec<String> {
    let mut out = Vec::new();
    let config = &info.config;
    if config.is_blank() {
        out.push("The settings record reads as blank. Nothing can be written to this keyboard until it has saved its settings once: change a lighting setting with its own keys, then press Refresh.".into());
        return out;
    }
    if firmware(info) >= 0x0111 && config.tail_is_erased() {
        out.push("The key scan mode and VIA protocol version read FF FF. An older tool leaves that behind when it writes only 48 bytes of settings: the keyboard then reports VIA protocol 255 and runs its alternate key scan mode.".into());
    }
    let (slot0, slot1) = config.slot_frames();
    if !slots_fit(slot0, slot1) {
        out.push(format!("The image slots count {slot0} + {slot1} frames, more than the {SLOT_CAPACITY} that fit. The settings record is damaged."));
    }
    if config.bytes()[0] > 1 {
        out.push(format!("Byte 0 of the settings record is {:#04X}; the keyboard only accepts records with 0 or 1 there, so this program will not write settings to it.", config.bytes()[0]));
    }
    out
}

/// A failed read, in the user's terms: what happened, what to do, and a snippet to copy.
#[derive(Debug, PartialEq)]
pub struct Problem {
    pub title: String,
    pub body: String,
    pub code: Option<&'static str>,
}

/// The udev rule that gives the logged-in user the keyboard's device nodes.
pub const UDEV_RULE: &str = "# /etc/udev/rules.d/50-gmk87.rules\n\
SUBSYSTEM==\"hidraw\", ATTRS{idVendor}==\"320f\", ATTRS{idProduct}==\"5055\", MODE=\"0666\"\n\
SUBSYSTEM==\"usb\", ATTRS{idVendor}==\"320f\", ATTRS{idProduct}==\"5055\", MODE=\"0666\"";

pub fn problem(failure: &Failure) -> Problem {
    let plain = |title: &str, body: String| Problem {
        title: title.into(),
        body,
        code: None,
    };
    match &failure.error {
        UsbError::NotFound => plain(
            "No keyboard found",
            "Connect the GMK87 with its USB cable and switch it to wired mode, then press Refresh. It doesn't answer over Bluetooth or the 2.4 GHz dongle.".into(),
        ),
        UsbError::Ambiguous(n) => plain(
            "More than one keyboard",
            format!("{n} GMK87 keyboards are connected. Unplug all but the one to set up, then press Refresh."),
        ),
        UsbError::Io(e) if e.to_lowercase().contains("permission") => Problem {
            title: "The keyboard can't be opened".into(),
            body: format!("{e}. On Linux a udev rule gives your user access to it. Save the lines below as root, run `sudo udevadm control --reload`, then unplug the keyboard and plug it in again."),
            code: Some(UDEV_RULE),
        },
        UsbError::NoReply { .. } => plain(
            "The keyboard didn't answer",
            "It is connected, but it answers only in wired USB mode. Check its mode switch, unplug it and plug it in again, then press Refresh.".into(),
        ),
        _ => plain("The keyboard couldn't be read", failure.to_string()),
    }
}

// ---------------------------------------------------------------------- view

const LABEL_W: f32 = 168.0;
const PAGE_W: f32 = 1040.0;

const ORANGE: [u8; 3] = [230, 160, 40];
const GREEN: [u8; 3] = [70, 200, 120];

fn panel(k: &Kit) -> El {
    col()
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .radius(10.0)
        .fill(k.c.surface_raised_base)
}

fn card(k: &Kit, group: &Group) -> El {
    let mut card = panel(k)
        .key(format!("home-{}", group.id))
        .child(text(group.title).font(k.ty.ui_medium).color(k.c.text_base));
    for f in &group.facts {
        let mut value = row().grow(1.0).min_w(0.0).gap(8.0).items_center();
        if let Some(rgb) = f.swatch {
            value = value.child(
                el().size(14.0, 14.0)
                    .radius(4.0)
                    .fill(led_colour(rgb))
                    .a11y_hidden(),
            );
        }
        if let Some((setting, on)) = f.toggle {
            value = value.child(
                Switch::new(on)
                    .label(f.label)
                    .hide_label()
                    .on_toggle(move |s: &mut Editor| s.set_key_setting(setting, !on))
                    .build(k)
                    .key(format!("home-{}", setting.id())),
            );
        }
        value = value.child(
            text(f.value.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        );
        card = card.child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(text(f.label).font(k.ty.ui).color(k.c.text_muted).w(LABEL_W))
                .child(value),
        );
    }
    card
}

/// The dot and word beside the title.
fn status(s: &Editor, k: &Kit) -> El {
    let (color, word) = match (&s.keyboard.reading, &s.keyboard.info) {
        (Reading::Busy, _) => (k.c.icon_muted, "Reading…"),
        (Reading::Failed(_), _) => (rgb8(ORANGE), "Not connected"),
        (_, Some(_)) => (rgb8(GREEN), "Connected"),
        (_, None) => (k.c.icon_muted, "Not read yet"),
    };
    row()
        .key("home-status")
        .gap(6.0)
        .items_center()
        .child(el().size(8.0, 8.0).radius(4.0).fill(color).a11y_hidden())
        .child(text(word).font(k.ty.ui).color(k.c.text_muted))
}

fn header(s: &Editor, k: &Kit) -> El {
    let title = TextStyle {
        size: 22.0,
        line_height: 0.0,
        ..k.ty.body_medium
    };
    let name = s
        .keyboard
        .info
        .as_ref()
        .and_then(|i| i.usb.as_ref())
        .and_then(|usb| usb.product.clone())
        .unwrap_or_else(|| "ZUOYA GMK87".into());
    let line = match (&s.keyboard.info, &s.keyboard.read_at) {
        (Some(info), Some(at)) => Some(format!(
            "Firmware {} · read at {at}",
            version_name(firmware(info))
        )),
        (Some(info), None) => Some(format!("Firmware {}", version_name(firmware(info)))),
        _ => None,
    };
    let refresh = Button::new("Refresh")
        .disabled(!s.can_refresh())
        .help("Read the keyboard again. Nothing on it is changed.")
        .on_press(|s: &mut Editor| s.refresh_keyboard())
        .build(k)
        .key("home-refresh");
    row()
        .w_full()
        .gap(16.0)
        .items_center()
        .child(
            icon(&glyphs::KEYBOARD, 40.0)
                .color(k.c.icon_muted)
                .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(
                    row()
                        .gap(14.0)
                        .items_center()
                        .child(text(name).font(title).color(k.c.text_base))
                        .child(status(s, k)),
                )
                .children(
                    line.map(|line| {
                        text(line)
                            .key("home-firmware")
                            .font(k.ty.ui)
                            .color(k.c.text_muted)
                    })
                    .into_iter()
                    .collect::<Vec<_>>(),
                ),
        )
        .child(refresh)
}

fn message(k: &Kit, key: &'static str, title: &str, body: &str, code: Option<&str>) -> El {
    let mut panel = panel(k)
        .key(key)
        .child(
            text(title.to_string())
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            text(body.to_string())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .w_full()
                .wrap(),
        );
    if let Some(code) = code {
        let mut lines = col()
            .w_full()
            .padding(10.0)
            .gap(2.0)
            .radius(6.0)
            .fill(k.c.bg_deep);
        for line in code.lines() {
            lines = lines.child(
                text(line.to_string())
                    .font(k.ty.mono)
                    .color(k.c.text_base)
                    .selectable(true),
            );
        }
        panel = panel.child(lines);
    }
    panel
}

pub fn page(s: &Editor, k: &Kit) -> El {
    let mut body = col().w_full().max_w(PAGE_W).gap(16.0).child(header(s, k));
    match (&s.keyboard.info, &s.keyboard.reading) {
        (Some(info), _) => {
            for notice in notices(info) {
                body = body.child(
                    row()
                        .key("home-notice")
                        .w_full()
                        .padding(12.0)
                        .radius(8.0)
                        .fill(k.c.surface_raised_base)
                        .child(
                            text(notice)
                                .font(k.ty.ui)
                                .color(rgb8(ORANGE))
                                .w_full()
                                .wrap(),
                        ),
                );
            }
            let groups = groups(info);
            let column = |ids: [&str; 2]| {
                let mut c = col().grow(1.0).w(0.0).min_w(0.0).gap(16.0);
                for g in groups.iter().filter(|g| ids.contains(&g.id)) {
                    c = c.child(card(k, g));
                }
                c
            };
            body = body.child(
                row()
                    .w_full()
                    .gap(16.0)
                    .items_start()
                    .child(column(["keyboard", "lighting"]))
                    .child(column(["screen", "keys"])),
            );
        }
        (None, Reading::Failed(failure)) => {
            let p = problem(failure);
            body = body.child(message(k, "home-problem", &p.title, &p.body, p.code));
        }
        (None, Reading::Busy) => {
            body = body.child(message(
                k,
                "home-reading",
                "Reading the keyboard…",
                "This takes a fraction of a second.",
                None,
            ));
        }
        (None, _) => {
            body = body.child(message(
                k,
                "home-idle",
                "The keyboard has not been read",
                "Press Refresh to read its firmware version and settings.",
                None,
            ));
        }
    }
    col()
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .padding(28.0)
        .pb(0.0)
        .items_center()
        .scroll(rune::ScrollSpec::default())
        .child(body)
        .child(crate::ui::scroll_end(28.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gmk87_assets::usb::{ConfigRecord, Stage};
    use std::time::Duration;

    fn value<'a>(groups: &'a [Group], group: &str, label: &str) -> &'a str {
        let g = groups
            .iter()
            .find(|g| g.id == group)
            .unwrap_or_else(|| panic!("no group {group}"));
        &g.facts
            .iter()
            .find(|f| f.label == label)
            .unwrap_or_else(|| panic!("no {label} in {group}"))
            .value
    }

    #[test]
    fn the_page_lists_what_the_development_keyboard_reported() {
        let info = crate::sample_info();
        let g = groups(&info);
        assert_eq!(
            g.iter().map(|g| g.id).collect::<Vec<_>>(),
            ["keyboard", "screen", "lighting", "keys"]
        );
        assert_eq!(value(&g, "keyboard", "Firmware"), "V0112");
        assert_eq!(value(&g, "keyboard", "Name"), "RDR ZUOYA GMK87");
        assert_eq!(value(&g, "keyboard", "USB ID"), "320F:5055");
        assert_eq!(
            value(&g, "keyboard", "Connection"),
            "Wired USB (/dev/hidraw4, interface 3)"
        );
        assert_eq!(value(&g, "keyboard", "Screen"), "240 × 135 pixels");
        assert_eq!(value(&g, "screen", "Showing"), "Clock");
        assert_eq!(value(&g, "screen", "Image slot 0"), "73 frames");
        assert_eq!(value(&g, "screen", "Image slot 1"), "17 frames");
        assert_eq!(value(&g, "screen", "Free"), "0 of 90 frames");
        assert_eq!(value(&g, "screen", "Image frame time"), "100 ms");
        assert_eq!(value(&g, "screen", "Startup animation"), "34 frames");
        assert_eq!(
            value(&g, "screen", "Clock last set"),
            "2026-12-03 18:59:10 (Thursday)"
        );
        assert_eq!(value(&g, "lighting", "Lighting"), "Off");
        assert_eq!(value(&g, "lighting", "Effect"), "Trigger colour");
        assert_eq!(value(&g, "lighting", "Brightness"), "8/9");
        assert_eq!(value(&g, "lighting", "Speed"), "5/5");
        assert_eq!(value(&g, "lighting", "Indicator brightness"), "9/9");
        assert_eq!(value(&g, "lighting", "Colour"), "#FF0068");
        assert_eq!(value(&g, "lighting", "Saturation"), "88%");
        assert_eq!(value(&g, "lighting", "Indicator light"), "Rainbow");
        assert_eq!(value(&g, "lighting", "Indicator colour"), "Purple");
        assert_eq!(value(&g, "keys", "N-key rollover"), "On");
        assert_eq!(value(&g, "keys", "Windows key lock"), "Off");
        assert_eq!(value(&g, "keys", "Swap WASD and arrows"), "Off");
        let switches: Vec<_> = g[3].facts.iter().filter_map(|f| f.toggle).collect();
        assert_eq!(
            switches,
            [
                (KeySetting::Nkro, true),
                (KeySetting::WinLock, false),
                (KeySetting::WasdSwap, false)
            ]
        );
        assert_eq!(value(&g, "keys", "Key scan mode"), "Normal");
        assert_eq!(value(&g, "keys", "VIA protocol"), "11");
        let colour = g[2].facts.iter().find(|f| f.label == "Colour").unwrap();
        assert_eq!(colour.swatch, Some([0xFF, 0x00, 0x68]));
        assert!(notices(&info).is_empty());
    }

    #[test]
    fn odd_records_are_shown_as_they_are_and_flagged() {
        // The factory record on older firmware, read without a USB device list.
        let mut info = crate::sample_info();
        info.usb = None;
        let mut device = *info.device.bytes();
        device[28] = 0x04;
        info.device = gmk87_assets::usb::DeviceBlock::from_bytes(device);
        info.config = gmk87_assets::usb::mock::MockKeyboard::new().config();
        let g = groups(&info);
        assert_eq!(value(&g, "keyboard", "Firmware"), "V0104");
        assert!(
            g[0].facts
                .iter()
                .all(|f| f.label != "Connection" && f.label != "Name")
        );
        assert!(
            g[3].facts.iter().all(|f| f.label != "VIA protocol"),
            "V0104 has no such setting"
        );
        assert_eq!(value(&g, "lighting", "Colour"), "Rainbow");
        assert_eq!(value(&g, "lighting", "Effect"), "Wave");
        assert_eq!(value(&g, "lighting", "Lighting"), "On");
        assert_eq!(value(&g, "lighting", "Speed"), "3/5");
        assert_eq!(value(&g, "lighting", "Indicator colour"), "Rainbow");
        assert_eq!(
            value(&g, "screen", "Clock last set"),
            "2023-12-04 09:00:00 (Sunday)"
        );

        // The running firmware is newer than the one that set up the settings.
        let mut info = crate::sample_info();
        info.usb.as_mut().unwrap().firmware_version = 0x0113;
        let g = groups(&info);
        assert_eq!(value(&g, "keyboard", "Firmware"), "V0113");
        assert_eq!(value(&g, "keyboard", "Settings set up by"), "V0112");

        // What a 48-byte write by an older tool leaves behind.
        let mut bytes = *crate::sample_info().config.bytes();
        bytes[48] = 0xFF;
        bytes[49] = 0xFF;
        bytes[1] = 0;
        bytes[45] = 0;
        bytes[33] = 7;
        bytes[34] = 80;
        bytes[35] = 0xAB;
        let mut info = crate::sample_info();
        info.config = ConfigRecord::from_bytes(bytes);
        let g = groups(&info);
        assert_eq!(
            value(&g, "lighting", "Lighting"),
            "On",
            "the effect called Off leaves the indicator lit"
        );
        assert_eq!(value(&g, "lighting", "Effect"), "Off");
        assert_eq!(value(&g, "keys", "Key scan mode"), "Alternate fast mode");
        assert_eq!(value(&g, "keys", "VIA protocol"), "255");
        assert_eq!(value(&g, "screen", "Showing"), "Unknown (7)");
        assert_eq!(
            value(&g, "screen", "Free"),
            "97 frames counted, but only 90 fit"
        );
        assert_eq!(value(&g, "screen", "Clock last set"), "Not a valid time");
        let n = notices(&info);
        assert_eq!(n.len(), 2, "{n:?}");
        assert!(n[0].contains("FF FF") && n[1].contains("80 + 17"));

        info.config = ConfigRecord::from_bytes([0xFF; 64]);
        let n = notices(&info);
        assert!(n.len() == 1 && n[0].contains("blank"), "{n:?}");
    }

    #[test]
    fn a_failed_read_says_what_to_do() {
        let at = |error| problem(&Failure::at(error, Stage::Connect));
        assert_eq!(at(UsbError::NotFound).title, "No keyboard found");
        assert!(at(UsbError::Ambiguous(2)).body.starts_with("2 GMK87"));
        let denied = at(UsbError::Io(
            "opening /dev/hidraw4: Permission denied (os error 13)".into(),
        ));
        assert_eq!(denied.code, Some(UDEV_RULE));
        assert!(denied.body.contains("/dev/hidraw4") && denied.body.contains("udev"));
        let silent = problem(&Failure::at(
            UsbError::NoReply {
                sent: [4, 7, 0, 3, 4, 0, 0, 0],
                waited: Duration::from_secs(5),
            },
            Stage::ReadConfig,
        ));
        assert!(silent.body.contains("wired USB mode") && silent.code.is_none());
        let other = at(UsbError::Io("the cable fell out".into()));
        assert!(other.body.contains("the cable fell out"));
    }
}
