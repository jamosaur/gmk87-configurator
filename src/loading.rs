//! The loading screen: what the tabs show is read from the keyboard once, when the program
//! starts, so that no tab opens empty.
//!
//! Three reads, one after the other on the keyboard thread: the settings through the screen
//! interface, then the key map and the macros through the VIA interface. All three only read.
//! The first that fails ends the loading and nothing more is sent: the tab it belongs to says
//! what went wrong, and has its own button to read again.
//!
//! Nothing is sent on the firmware update interface. The Firmware tab shows the version from
//! the USB device list, which comes with the settings, and asks the keyboard itself only when
//! it is told to.

use crate::app::{Editor, Reading, TITLE};
use crate::via::Task;
use gmk87_assets::usb::via::{Op, allows};
use rune::{El, TextStyle, col, el, row, text};
use rune_kit::{Kit, Progress};

const WIDTH: f32 = 460.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Settings,
    Keys,
    Macros,
}

impl Stage {
    pub const ALL: [Stage; 3] = [Stage::Settings, Stage::Keys, Stage::Macros];

    pub fn id(self) -> &'static str {
        match self {
            Stage::Settings => "settings",
            Stage::Keys => "keys",
            Stage::Macros => "macros",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Stage::Settings => "Settings",
            Stage::Keys => "Key map",
            Stage::Macros => "Macros",
        }
    }

    /// The tabs that show what it reads.
    fn serves(self) -> &'static str {
        match self {
            Stage::Settings => "For Home, Lighting, Startup, Time sync, Images and Firmware",
            Stage::Keys => "For the Keys tab",
            Stage::Macros => "For the Macros tab",
        }
    }
}

/// The loading screen is up, and this read is with the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loading {
    pub stage: Stage,
}

impl Editor {
    /// Reads everything the tabs show, behind the loading screen. Changes nothing on the
    /// keyboard.
    pub fn load_keyboard(&mut self) {
        if !self.can_refresh() {
            return;
        }
        self.refresh_keyboard();
        self.loading = Some(Loading {
            stage: Stage::Settings,
        });
    }

    /// The macros can be read: by this firmware (`specs/via-comms.md` section 5.0), and not
    /// after a macro write that was cut short, when they read as blank until a replug.
    fn macros_readable(&self) -> bool {
        allows(self.firmware(), Op::ReadMacros) && !self.macros.blocked
    }

    /// Moves on when the read that was running has ended: to the next read, or into the
    /// program. True if anything changed.
    pub(crate) fn step_loading(&mut self) -> bool {
        let Some(Loading { stage }) = self.loading else {
            return false;
        };
        let running = match stage {
            Stage::Settings => self.keyboard.reading == Reading::Busy,
            Stage::Keys | Stage::Macros => self.via.task.is_some(),
        };
        if running {
            return false;
        }
        let read = match stage {
            Stage::Settings => self.keyboard.reading == Reading::Done,
            Stage::Keys => self.keys.map.is_some() && self.keys.failure.is_none(),
            Stage::Macros => false,
        };
        // After a read that failed, and when the window is closing, nothing more is sent.
        let next = match stage {
            _ if !read || self.closing() => None,
            Stage::Settings => Some((Stage::Keys, Task::ReadKeys)),
            Stage::Keys if self.macros_readable() => Some((Stage::Macros, Task::ReadMacros)),
            _ => None,
        };
        self.loading = None;
        if let Some((stage, task)) = next {
            self.ask_via(task);
            if self.via.task == Some(task) {
                self.loading = Some(Loading { stage });
            }
        }
        if self.loading.is_none() {
            let mut parts = Vec::new();
            if self.keyboard.info.is_some() {
                parts.push("settings");
            }
            if self.keys.map.is_some() {
                parts.push("key map");
            }
            if self.macros.stored.is_some() {
                parts.push("macros");
            }
            match parts.as_slice() {
                [] => {}
                [one] => self.status = format!("Read from the keyboard: {one}"),
                [first @ .., last] => {
                    self.status = format!("Read from the keyboard: {} and {last}", first.join(", "))
                }
            }
        }
        true
    }
}

/// Where a read stands, for its line.
fn standing(s: &Editor, at: Stage, stage: Stage) -> (&'static str, String) {
    let (i, now) = (at as usize, stage as usize);
    if i < now {
        return ("done", "Read".into());
    }
    if i > now {
        return ("waiting", "Waiting".into());
    }
    match s.via.steps {
        Some((done, total)) if at != Stage::Settings => {
            ("reading", format!("Reading… {done} of {total}"))
        }
        _ => ("reading", "Reading…".into()),
    }
}

/// How much of the three reads is done.
fn part(s: &Editor, stage: Stage) -> f32 {
    let within = match (stage, s.via.steps) {
        (Stage::Keys | Stage::Macros, Some((done, total))) if total > 0 => {
            done as f32 / total as f32
        }
        _ => 0.0,
    };
    (stage as usize as f32 + within) / Stage::ALL.len() as f32
}

/// The whole window while the keyboard is read for the first time.
pub fn screen(s: &Editor, k: &Kit) -> El {
    let stage = s.loading.map_or(Stage::Settings, |loading| loading.stage);
    let title = TextStyle {
        size: 22.0,
        line_height: 0.0,
        ..k.ty.body_medium
    };
    let mut lines = col().w_full().gap(12.0);
    for at in Stage::ALL {
        let (state, words) = standing(s, at, stage);
        let (dot, colour) = match state {
            "done" => (crate::ui::rgb8([92, 200, 140]), k.c.text_muted),
            "reading" => (crate::ui::rgb8([86, 156, 255]), k.c.text_base),
            _ => (k.c.icon_muted, k.c.text_muted),
        };
        lines = lines.child(
            row()
                .key(format!("loading-{}", at.id()))
                .w_full()
                .gap(10.0)
                .items_center()
                .child(el().w(8.0).h(8.0).radius(4.0).fill(dot))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(at.title()).font(k.ty.ui_medium).color(k.c.text_base))
                        .child(
                            text(at.serves())
                                .font(k.ty.small)
                                .color(k.c.text_muted)
                                .truncate(),
                        ),
                )
                .child(
                    text(words)
                        .key(format!("loading-{}-{state}", at.id()))
                        .font(k.ty.ui)
                        .color(colour),
                ),
        );
    }
    let card = crate::startup::panel(k)
        .key("loading")
        .w(WIDTH)
        .padding(24.0)
        .gap(18.0)
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(text(TITLE).font(title).color(k.c.text_base))
                .child(crate::startup::note(k, "Reading the keyboard, so that every tab has its data. Nothing on the keyboard is changed.")),
        )
        .child(lines)
        .child(Progress::new(Some(part(s, stage))).build(k).label("Reading the keyboard"));
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .justify_center()
        .child(card)
}
