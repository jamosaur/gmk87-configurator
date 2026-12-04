//! The Firmware tab: the vendor's firmware builds that are part of this program, and putting
//! one of them on the keyboard.
//!
//! Nothing is sent on the keyboard's update interface unless the user asked for it there and
//! then. Both jobs are asked about: the question "which firmware do you run?" until it has gone
//! well once in this run of the program, a flash every time, with a tick. After a flash the
//! keyboard is read again as it is when the program starts (`loading`).
//!
//! A flash of V0111 has been run on a keyboard by its owner, and went through.

use crate::app::Editor;
use crate::startup::{heading, note, panel};
use crate::ui::rgb8;
use gmk87_assets::usb::update::{
    Flashed, KEYBOARD_LIMIT, Release, Running, UpdateFailure, UpdateProgress,
};
use gmk87_assets::usb::{Confirmed, UpdateEvent, UpdateJob};
use rune::{El, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Dialog, Kit, Progress};

const LIST_W: f32 = 700.0;
const SIDE_W: f32 = 440.0;
const WARN: [u8; 3] = [255, 176, 96];
const CHOSEN: [u8; 3] = [96, 165, 250];

pub const NO_WAY_BACK: &str = "If a new firmware does not start, there is no way back over USB: the keyboard would need a hardware programmer. A transfer that fails or is cut off is different: it leaves the firmware the keyboard has.";
pub const HANDS_OFF: &str = "Use the mouse to confirm, and do not touch the keyboard, keys or knob, until it has restarted. Close the VIA app and the vendor's programs first.";

/// What the user is being asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Check,
    Flash,
}

/// The job that is with the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    Check,
    Flash(Release),
}

pub struct Flasher {
    /// The build chosen in the list.
    pub selected: Release,
    pub asking: Option<Ask>,
    /// The tick under the flash question.
    pub accepted: bool,
    pub doing: Option<Doing>,
    pub progress: Option<UpdateProgress>,
    /// What the keyboard said it runs, the last time it was asked.
    pub running: Option<Running>,
    /// The check has gone well in this run of the program: it is not asked about again.
    pub checked: bool,
    /// Why the last job did not go through, for the page.
    pub failure: Option<String>,
}

impl Default for Flasher {
    fn default() -> Self {
        Flasher {
            selected: Release::V0112,
            asking: None,
            accepted: false,
            doing: None,
            progress: None,
            running: None,
            checked: false,
            failure: None,
        }
    }
}

/// `V0112` for 0x0112.
fn version(bcd: u16) -> String {
    format!("V{bcd:04X}")
}

/// A whole number with spaces between the thousands.
fn spaced(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

impl Editor {
    /// The version in the USB device list: the firmware that is running.
    pub fn listed_firmware(&self) -> Option<u16> {
        self.keyboard.info.as_ref().map(crate::home::firmware)
    }

    /// A keyboard has been read, and nothing is using it or being asked about.
    pub fn flasher_free(&self) -> bool {
        self.keyboard.info.is_some()
            && self.flasher.asking.is_none()
            && self.flasher.doing.is_none()
            && self.via.task.is_none()
            && self.can_refresh()
    }

    pub fn select_firmware(&mut self, release: Release) {
        if self.flasher.doing.is_none() {
            self.flasher.selected = release;
        }
    }

    /// Asks the keyboard which build it runs, after a question the first time.
    pub fn ask_firmware_check(&mut self) {
        if !self.flasher_free() {
            return;
        }
        if self.flasher.checked {
            self.start_update(Doing::Check);
        } else {
            self.flasher.asking = Some(Ask::Check);
        }
    }

    pub fn ask_flash(&mut self) {
        if self.flasher_free() {
            self.flasher.asking = Some(Ask::Flash);
            self.flasher.accepted = false;
        }
    }

    /// The user's answer to the question: a flash needs its tick as well.
    pub fn confirm_firmware(&mut self) {
        match self.flasher.asking {
            Some(Ask::Check) => {
                self.flasher.asking = None;
                self.start_update(Doing::Check);
            }
            Some(Ask::Flash) if self.flasher.accepted => {
                self.flasher.asking = None;
                self.start_update(Doing::Flash(self.flasher.selected));
            }
            _ => {}
        }
    }

    fn start_update(&mut self, doing: Doing) {
        let job = match doing {
            Doing::Check => UpdateJob::Identify,
            Doing::Flash(release) => UpdateJob::Flash(release, Confirmed::by_user()),
        };
        if !self.submit_update(job) {
            return;
        }
        self.flasher.doing = Some(doing);
        self.flasher.progress = None;
        self.flasher.failure = None;
        self.status = match doing {
            Doing::Check => "Asking the keyboard which firmware it runs…".into(),
            Doing::Flash(release) => format!("Flashing {release}…"),
        };
    }

    pub fn update_event(&mut self, event: UpdateEvent) {
        match event {
            UpdateEvent::Progress(progress) => self.flasher.progress = Some(progress),
            UpdateEvent::Identified(running) => {
                self.flasher.doing = None;
                self.flasher.checked = true;
                self.flasher.running = Some(running);
                self.status = match running.release() {
                    Some(release) => {
                        format!("The keyboard says it runs the vendor's {release} build")
                    }
                    None => "The keyboard runs a build this program does not know".into(),
                };
            }
            UpdateEvent::Flashed { flashed, now } => self.flashed(flashed, now),
            UpdateEvent::Failed(failure) => self.update_failed(failure),
        }
    }

    fn flashed(&mut self, flashed: Flashed, now: Option<u16>) {
        let release = flashed.release;
        self.flasher.doing = None;
        self.flasher.progress = None;
        // What the other tabs read came from the firmware that is gone.
        self.flasher.running = None;
        self.via.dialect = None;
        if self.keys.map.is_some() {
            self.keys.stale = true;
        }
        self.macros = crate::macros::Macros {
            blocked: self.macros.blocked,
            ..Default::default()
        };
        let took = format!("The transfer took {:.0} s.", flashed.took.as_secs_f32());
        let accepted = "The keyboard checked the image it had received against the image's checksum, accepted it and restarted.";
        let (title, words) = match now {
            Some(bcd) if bcd == release.bcd() => (
                format!("{release} is on the keyboard"),
                "Firmware flash was successful".to_string(),
            ),
            Some(bcd) => (
                "The keyboard restarted with another version".to_string(),
                format!(
                    "{accepted} But it is back on USB listed as {}, not {release}. {took}",
                    version(bcd)
                ),
            ),
            None => (
                "The keyboard has not come back yet".to_string(),
                format!(
                    "{accepted} It has not appeared on USB again since. {took}\n\nGive it a moment, then press Refresh on the Home tab. If it stays away, unplug it and plug it back in."
                ),
            ),
        };
        self.status = title.clone();
        self.flasher.failure = (now != Some(release.bcd())).then(|| words.clone());
        self.message = Some((title, words));
        if now.is_some() {
            // Everything the tabs show, as the new firmware gives it.
            self.load_keyboard();
        } else {
            self.refresh_keyboard();
        }
    }

    fn update_failed(&mut self, failure: UpdateFailure) {
        let doing = self.flasher.doing.take();
        self.flasher.progress = None;
        let words = failure.to_string();
        let title = match doing {
            Some(Doing::Flash(_)) => "The firmware was not flashed",
            _ => "The keyboard was not asked",
        };
        self.flasher.failure = Some(words.clone());
        if matches!(doing, Some(Doing::Flash(_))) {
            self.error(title, words);
        } else {
            self.status = title.into();
        }
    }
}

/// Where the page stands, in a line.
pub fn standing(s: &Editor) -> String {
    match s.flasher.doing {
        Some(Doing::Check) => return "Asking the keyboard which firmware it runs…".into(),
        Some(Doing::Flash(release)) => return format!("Flashing {release}…"),
        None => {}
    }
    let Some(listed) = s.listed_firmware() else {
        return "No keyboard has been read. Plug it in by its cable and press Refresh on the Home tab.".into();
    };
    let listed = format!("The keyboard is listed on USB as {}.", version(listed));
    match s.flasher.running {
        Some(running) => match running.release() {
            Some(release) => format!(
                "{listed} Asked, it says it runs the vendor's {release} build (checksum {:08X}).",
                running.crc
            ),
            None => format!(
                "{listed} Asked, it gives checksum {:08X}, which is none of the builds here: this program will not flash it.",
                running.crc
            ),
        },
        None => listed,
    }
}

fn release_row(s: &Editor, k: &Kit, release: Release) -> El {
    let title = TextStyle {
        size: 18.0,
        line_height: 0.0,
        ..k.ty.body_medium
    };
    let chosen = s.flasher.selected == release;
    let on_keyboard = s.listed_firmware() == Some(release.bcd());
    let image = release.bytes();
    let mut name = row()
        .gap(10.0)
        .items_center()
        .child(text(release.name()).font(title).color(k.c.text_base));
    if let Some(dated) = release.dated() {
        name = name.child(text(dated).font(k.ty.ui).color(k.c.text_muted));
    }
    if on_keyboard {
        name = name.child(
            el().px(8.0)
                .py(2.0)
                .radius(6.0)
                .fill(k.c.surface_raised_hover)
                .child(
                    text("On the keyboard now")
                        .key(format!("firmware-now-{}", release.name()))
                        .font(k.ty.small_medium)
                        .color(k.c.text_base),
                ),
        );
    }
    let facts = format!(
        "{} bytes · checksum {:08X} · from {}",
        spaced(image.len()),
        release.crc(),
        release.vendor_file()
    );
    let body = col().grow(1.0).min_w(0.0).gap(5.0).child(name).child(
        text(facts)
            .font(k.ty.small)
            .color(k.c.text_muted)
            .w_full()
            .wrap(),
    );
    let mark = el()
        .size(16.0, 16.0)
        .radius(8.0)
        .border(1.5, if chosen { rgb8(CHOSEN) } else { k.c.icon_muted })
        .center()
        .child(el().size(8.0, 8.0).radius(4.0).fill(if chosen {
            rgb8(CHOSEN)
        } else {
            k.c.surface_raised_base
        }));
    let card = row()
        .key(format!("firmware-{}", release.name()))
        .w_full()
        .padding(14.0)
        .gap(14.0)
        .items_center()
        .radius(10.0)
        .border(
            1.5,
            if chosen {
                rgb8(CHOSEN)
            } else {
                k.c.surface_raised_hover
            },
        )
        .label(format!(
            "{}{}",
            release.name(),
            if chosen { ", chosen" } else { "" }
        ))
        .child(mark)
        .child(body);
    if s.flasher.doing.is_none() {
        card.on_press(move |s: &mut Editor| s.select_firmware(release))
    } else {
        card
    }
}

pub fn page(s: &Editor, k: &Kit) -> El {
    let title = TextStyle {
        size: 22.0,
        line_height: 0.0,
        ..k.ty.body_medium
    };
    let f = &s.flasher;
    let free = s.flasher_free();
    let check = Button::new("Ask the keyboard")
        .disabled(!free)
        .help("Ask the keyboard which firmware build it runs. Changes nothing on it.")
        .on_press(|s: &mut Editor| s.ask_firmware_check())
        .build(k)
        .key("firmware-check");
    let flash = Button::new(format!("Flash {}…", f.selected))
        .variant(ButtonVariant::Danger)
        .disabled(!free)
        .on_press(|s: &mut Editor| s.ask_flash())
        .build(k)
        .key("firmware-flash");
    let header = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text("Firmware").font(title).color(k.c.text_base))
                .child(
                    text(standing(s))
                        .key("firmware-standing")
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .w_full()
                        .wrap(),
                ),
        )
        .child(check)
        .child(flash);
    let mut body = col().w(LIST_W + 16.0 + SIDE_W).gap(14.0).child(header);
    if let Some(words) = &f.failure {
        body = body.child(
            panel(k)
                .key("firmware-failure")
                .child(heading(k, "It did not go through"))
                .child(
                    text(words.clone())
                        .font(k.ty.ui)
                        .color(rgb8(WARN))
                        .w_full()
                        .wrap(),
                ),
        );
    }
    let mut list = panel(k).key("firmware-list");
    for release in Release::ALL {
        list = list.child(release_row(s, k, release));
    }
    let side = panel(k)
        .key("firmware-about")
        .child(heading(k, "What a flash does"))
        .child(note(k, "The keyboard has no separate update mode. The firmware it is running takes the new image in, writes it beside itself, checks it, and restarts into it."))
        .child(note(k, "It should take under a minute, and the keyboard gives up after two. Meanwhile it does nothing else: expect the keys, the lights and the screen to stop."))
        .child(note(k, "The lighting, the key map, the macros and the screen's images are kept apart from the firmware, and a flash does not touch them. What another version makes of them is not known. The keyboard's own reset is Fn + Space, held for 3 seconds."))
        .child(text(NO_WAY_BACK).font(k.ty.ui).color(rgb8(WARN)).w_full().wrap());
    body = body.child(
        row()
            .w_full()
            .gap(16.0)
            .items_start()
            .child(el().w(LIST_W).child(list))
            .child(el().w(SIDE_W).child(side)),
    );
    col().grow(1.0).h_full().min_w(0.0).min_h(0.0).child(
        col()
            .key("firmware-page")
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

/// How far a flash is, in words and as a part of the whole.
fn progress_line(progress: Option<UpdateProgress>) -> (String, Option<f32>) {
    match progress {
        None => ("Connecting…".into(), None),
        Some(UpdateProgress::Checking) => {
            ("Asking the keyboard which firmware it runs…".into(), None)
        }
        Some(UpdateProgress::Starting) => ("Starting the update…".into(), Some(0.0)),
        Some(UpdateProgress::Data {
            reports,
            total,
            elapsed,
        }) => (
            format!(
                "Packet {} of {} · {} s of the {} the keyboard allows",
                spaced(reports as usize),
                spaced(total as usize),
                elapsed.as_secs(),
                KEYBOARD_LIMIT.as_secs()
            ),
            Some(reports as f32 / total.max(1) as f32),
        ),
        Some(UpdateProgress::Finishing) => (
            "All of it is sent. The keyboard is checking the image…".into(),
            Some(1.0),
        ),
        Some(UpdateProgress::Restarting) => (
            "Accepted. Waiting for the keyboard to restart…".into(),
            Some(1.0),
        ),
    }
}

pub fn dialogs(s: &Editor, k: &Kit, layer: &mut Vec<El>) {
    let f = &s.flasher;
    let amber = rgb8(WARN);
    if let Some(ask) = f.asking {
        let line = |i: usize, words: String, warns: bool| {
            text(words)
                .key(format!("firmware-ask-line-{i}"))
                .font(k.ty.ui)
                .color(if warns { amber } else { k.c.text_base })
                .w_full()
                .wrap()
        };
        let listed = s
            .listed_firmware()
            .map_or("a version that was not read".to_string(), version);
        let (title, words, lines, confirm) = match ask {
            Ask::Check => (
                "Ask the keyboard which firmware it runs?".to_string(),
                "Sends the version request of the vendor's updater on the keyboard's update interface. The answer tells the three builds apart. It changes nothing on the keyboard.".to_string(),
                vec![(HANDS_OFF.to_string(), false)],
                "Ask",
            ),
            Ask::Flash => {
                let release = f.selected;
                let what = if s.listed_firmware() == Some(release.bcd()) {
                    format!("The keyboard is listed as {listed} already: the same build is written again.")
                } else {
                    format!("The keyboard is listed as {listed}. Its firmware is replaced by the vendor's {release} build.")
                };
                (
                    format!("Flash {release} to the keyboard?"),
                    format!("{what} It is asked which build it runs first, and nothing more is sent unless that is one of the three in this program."),
                    vec![
                        (NO_WAY_BACK.to_string(), true),
                        ("Once it has begun it cannot be stopped from here. Keep the keyboard plugged in: it restarts by itself when it is done, in about a minute.".to_string(), false),
                        (HANDS_OFF.to_string(), false),
                    ],
                    "Flash",
                )
            }
        };
        let mut body = col().w_full().padding(16.0).gap(12.0);
        for (i, (words, warns)) in lines.into_iter().enumerate() {
            body = body.child(line(i, words, warns));
        }
        let flashing = ask == Ask::Flash;
        if flashing {
            body = body.child(
                Checkbox::new(f.accepted)
                    .label("I have read that, and want to flash this keyboard")
                    .on_toggle(|s: &mut Editor| s.flasher.accepted = !s.flasher.accepted)
                    .build(k)
                    .key("firmware-ask-accept"),
            );
        }
        body = body.child(
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(
                    Button::new("Cancel")
                        .on_press(|s: &mut Editor| s.flasher.asking = None)
                        .build(k)
                        .key("firmware-ask-cancel"),
                )
                .child(
                    Button::new(confirm)
                        .variant(if flashing {
                            ButtonVariant::Danger
                        } else {
                            ButtonVariant::Contrast
                        })
                        .disabled(flashing && !f.accepted)
                        .on_press(|s: &mut Editor| s.confirm_firmware())
                        .build(k)
                        .key("firmware-ask-go"),
                ),
        );
        Dialog::new("firmware-ask", title)
            .open(true)
            .description(words)
            .width(580.0)
            .fit()
            .child(body)
            .on_close(|s: &mut Editor| s.flasher.asking = None)
            .build(k, layer);
    }
    if let Some(Doing::Flash(release)) = f.doing {
        let (line, part) = progress_line(f.progress);
        let body = col()
            .w_full()
            .padding(16.0)
            .gap(14.0)
            .child(text(line.clone()).key("firmware-job-line").font(k.ty.ui).color(k.c.text_base).w_full().wrap())
            .child(Progress::new(part).build(k).label(line))
            .child(text("Do not unplug the keyboard, and do not press its keys or turn its knob.").font(k.ty.ui).color(amber).w_full().wrap())
            .child(note(k, "This cannot be stopped from here. If it fails, the keyboard keeps the firmware it had."));
        Dialog::new("firmware-job", format!("Flashing {release}"))
            .open(true)
            .width(480.0)
            .fit()
            .close_button(false)
            .click_outside(false)
            .child(body)
            .on_close(|_: &mut Editor| {})
            .build(k, layer);
    }
}
