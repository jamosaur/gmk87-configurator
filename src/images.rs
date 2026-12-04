//! The Images tab: the keyboard's two image slots, side by side.
//!
//! The slots share 90 blocks of the screen's flash, a frame to a block. Slot 1 starts where slot
//! 0 ends, and the keyboard erases the slots from the start of slot 0 only. So slot 0 can be
//! replaced alone when it keeps its length; anything else sends both slots. Each slot has the
//! Startup tab's editor, with a length of its own. Nothing reaches the keyboard until "Send to
//! keyboard" has been confirmed, and what the slots hold cannot be read back. "Default" opens
//! the images a slot came with (`gmk87_assets::defaults`) as if they were a GIF, to send in the
//! same way.

use crate::app::{Editor, Reading};
use crate::startup::{self, CLICK_HINT, Running, heading, note, panel};
use crate::studio::{self, Look, Studio, Which};
use crate::ui::rgb8;
use gmk87_assets::clip::Fill;
use gmk87_assets::defaults;
use gmk87_assets::usb::{ConfigRecord, DisplayMode, Failure, SLOT_CAPACITY};
use rune::{El, TextStyle, col, el, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Dialog, Kit, SegmentedControl, Slider, Spinner};

/// As wide as the window at its narrowest lets it be.
const PAGE_W: f32 = 1290.0;
/// A slot's column is half the page: the GIF's picture, and beside it the screen at its own size.
const LOOK: Look = Look {
    source_box: (349.0, 215.0),
    screen_scale: 1.0,
    thumb: (64.0, 36.0),
    zoom_width: 180.0,
};
/// The frame times the page offers, in milliseconds. The keyboard's default is 100.
pub const INTERVAL: (u16, u16) = (20, 1000);
const SHOWS: [DisplayMode; 3] = [DisplayMode::Clock, DisplayMode::Slot0, DisplayMode::Slot1];
const SLOT_COLOURS: [[u8; 3]; 2] = [[86, 156, 255], [92, 200, 140]];
/// Estimates: the erase from the measured rate of the other erases, the data from the startup
/// upload's packets.
const ERASE_PER_FRAME: f32 = 0.345;
const SEND_PER_FRAME: f32 = 2.35;
/// What a slot's pictures from the factory are called on the page, in a file's name's place.
pub const DEFAULT_NAME: &str = "Default images";

pub struct Slot {
    pub studio: Studio,
    /// With no GIF: give the slot up, instead of keeping what the keyboard has in it.
    pub empty: bool,
}

/// What one slot is to become.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// As the keyboard has it.
    Keep,
    Empty,
    /// Frames from the GIF, this many.
    New(usize),
}

/// What a job of this page does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A settings write: no image is sent or erased.
    Settings,
    /// Slot 0 alone; slot 1 is kept.
    Slot0,
    Both,
}

/// What "Send to keyboard" would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    Nothing,
    Settings {
        empty: [bool; 2],
    },
    /// Slot 0 alone, with as many frames as it has; slot 1 is kept.
    Slot0 {
        frames: usize,
    },
    Both {
        frames: [usize; 2],
    },
    /// Why nothing can be sent as the page stands.
    Blocked(String),
}

impl Plan {
    pub fn kind(&self) -> Option<Kind> {
        match self {
            Plan::Settings { .. } => Some(Kind::Settings),
            Plan::Slot0 { .. } => Some(Kind::Slot0),
            Plan::Both { .. } => Some(Kind::Both),
            Plan::Nothing | Plan::Blocked(_) => None,
        }
    }

    /// How many blocks the upload erases and writes.
    pub fn blocks(&self) -> usize {
        match self {
            Plan::Slot0 { frames } => *frames,
            Plan::Both { frames } => frames[0] + frames[1],
            _ => 0,
        }
    }
}

/// How the last job for this page ended.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Saved {
        at: String,
    },
    /// Stopped by the user part-way.
    Stopped(Kind),
    Failed(Failure),
}

pub struct Images {
    pub slots: [Slot; 2],
    /// What the screen is to show, when that is not what the keyboard has.
    pub show: Option<DisplayMode>,
    /// How long each frame is to stay, when that is not what the keyboard has.
    pub interval_ms: Option<u16>,
    /// The question before an upload is up.
    pub asking: bool,
    /// The box that accepts the erase is ticked.
    pub accepted: bool,
    pub job: Option<(Kind, Running)>,
    /// An upload went through: the window that says so is up until it is acknowledged.
    pub replaced: Option<Kind>,
    pub outcome: Option<Outcome>,
}

impl Default for Images {
    fn default() -> Images {
        // A slot's pictures go round and round, so too few of them are repeated.
        let slot = || Slot {
            studio: Studio::new(1, Fill::Repeat),
            empty: false,
        };
        Images {
            slots: [slot(), slot()],
            show: None,
            interval_ms: None,
            asking: false,
            accepted: false,
            job: None,
            replaced: None,
            outcome: None,
        }
    }
}

impl Images {
    pub fn state(&self, i: usize) -> State {
        let slot = &self.slots[i];
        match (&slot.studio.clip, slot.empty) {
            (Some(_), _) => State::New(slot.studio.length),
            (None, true) => State::Empty,
            (None, false) => State::Keep,
        }
    }

    /// How many frames slot `i` is to have. A kept slot has what the keyboard counts, which is
    /// not known without one.
    pub fn planned(&self, i: usize, keyboard: Option<&ConfigRecord>) -> Option<usize> {
        match self.state(i) {
            State::New(frames) => Some(frames),
            State::Empty => Some(0),
            State::Keep => keyboard
                .map(|record| usize::from([record.slot_frames().0, record.slot_frames().1][i])),
        }
    }

    /// How many frames slot `i` can have beside the other one.
    pub fn room(&self, i: usize, keyboard: Option<&ConfigRecord>) -> usize {
        SLOT_CAPACITY
            .saturating_sub(self.planned(1 - i, keyboard).unwrap_or(0))
            .max(1)
    }

    /// The length a GIF starts with in slot `i`: a fixed one, or else as many frames as the GIF
    /// has, up to the room given. Slot 0 beside a kept slot 1 takes the length it has on the
    /// keyboard, since only that leaves slot 1 where it is.
    pub fn length_rule(&self, i: usize, keyboard: Option<&ConfigRecord>) -> (Option<usize>, usize) {
        let fixed = match (i, self.state(1), keyboard.map(ConfigRecord::slot_frames)) {
            (0, State::Keep, Some((n0, n1))) if n0 > 0 && n1 > 0 => Some(usize::from(n0)),
            _ => None,
        };
        (fixed, self.room(i, keyboard))
    }

    /// Puts a decoded GIF in slot `i` at once, at the length a newly opened one gets.
    pub fn show_clip(
        &mut self,
        i: usize,
        keyboard: Option<&ConfigRecord>,
        name: &str,
        clip: gmk87_assets::clip::Clip,
    ) {
        let (fixed, room) = self.length_rule(i, keyboard);
        let length = fixed.unwrap_or(clip.frames.len().clamp(1, room));
        self.slots[i].empty = false;
        self.outcome = None;
        self.slots[i].studio.show_clip(name, clip, Some(length));
    }

    /// Puts the pictures slot `i` came with in it, as they are: at the length the slot had from
    /// the factory, whatever it has now, and at the factory's time for each frame.
    pub fn show_default(&mut self, i: usize) -> Result<(), String> {
        let clip = defaults::slot(i)?;
        let length = clip.frames.len();
        self.slots[i].empty = false;
        self.outcome = None;
        self.interval_ms = Some(defaults::interval_ms());
        self.slots[i]
            .studio
            .show_clip(DEFAULT_NAME, clip, Some(length));
        Ok(())
    }

    pub fn show(&self, keyboard: Option<&ConfigRecord>) -> DisplayMode {
        self.show
            .or_else(|| keyboard.and_then(ConfigRecord::display_mode))
            .unwrap_or(DisplayMode::Clock)
    }

    pub fn interval(&self, keyboard: Option<&ConfigRecord>) -> u16 {
        self.interval_ms
            .or_else(|| keyboard.map(ConfigRecord::frame_interval_ms))
            .unwrap_or(100)
    }

    /// What sending would do, given the keyboard's settings as last read.
    pub fn plan(&self, keyboard: Option<&ConfigRecord>) -> Plan {
        let Some(record) = keyboard else {
            return Plan::Blocked(
                "No keyboard connected: the images can be prepared here, but not sent.".into(),
            );
        };
        let (n0, n1) = record.slot_frames();
        let have = [usize::from(n0), usize::from(n1)];
        let states = [self.state(0), self.state(1)];
        for (i, slot) in self.slots.iter().enumerate() {
            if slot.studio.clip.is_some() && slot.studio.slots().is_none() {
                return Plan::Blocked(format!("No frames are chosen for slot {i}."));
            }
        }
        let count = |i: usize| match states[i] {
            State::New(frames) => frames,
            State::Empty => 0,
            State::Keep => have[i],
        };
        let frames = [count(0), count(1)];
        if frames[0] + frames[1] > SLOT_CAPACITY {
            return Plan::Blocked(format!(
                "Slot 0 with {} frames and slot 1 with {} make {}: the two hold {SLOT_CAPACITY} together.",
                frames[0],
                frames[1],
                frames[0] + frames[1]
            ));
        }
        let show = self.show(keyboard);
        for (i, mode) in [(0, DisplayMode::Slot0), (1, DisplayMode::Slot1)] {
            if show == mode && frames[i] == 0 {
                return Plan::Blocked(format!(
                    "The screen is set to show slot {i}, which would have no frames."
                ));
            }
        }
        let settings_differ = record.display_mode() != Some(show)
            || record.frame_interval_ms() != self.interval(keyboard);
        let settings = |empty: [bool; 2]| {
            if frames != have || settings_differ {
                Plan::Settings { empty }
            } else {
                Plan::Nothing
            }
        };
        match states {
            [State::Keep, State::Keep] => settings([false, false]),
            [State::Keep, State::Empty] => settings([false, true]),
            [State::Empty, State::Empty] => settings([true, true]),
            [State::Empty, State::Keep] if have[1] == 0 => settings([true, false]),
            [State::Empty, State::Keep] => Plan::Blocked(
                "Slot 1 starts where slot 0 ends, so slot 0 can't be emptied while slot 1 is kept. Empty both, or open a GIF for slot 1 as well."
                    .into(),
            ),
            [State::Keep, State::New(_)] if have[0] == 0 => Plan::Both { frames },
            [State::Keep, State::New(_)] => Plan::Blocked(
                "The keyboard erases its image slots from the start of slot 0, so slot 1 can't be replaced while slot 0 is kept. Open a GIF for slot 0 as well, or empty slot 0."
                    .into(),
            ),
            [State::New(_), State::Keep] if have[1] == 0 => Plan::Both { frames },
            [State::New(new), State::Keep] if new == have[0] => Plan::Slot0 { frames: new },
            [State::New(_), State::Keep] if have[0] == 0 => Plan::Blocked(
                "Slot 0 is empty on the keyboard, so slot 1 begins where slot 0's frames would go. Open a GIF for slot 1 as well, or empty slot 1."
                    .into(),
            ),
            [State::New(new), State::Keep] => Plan::Blocked(format!(
                "Slot 1 starts where slot 0 ends. Slot 0 has {} frames on the keyboard and {new} here, which would move slot 1. Make slot 0 {} frames long, or open a GIF for slot 1 as well, or empty slot 1.",
                have[0], have[0]
            )),
            _ => Plan::Both { frames },
        }
    }

    /// A job of this page has gone to the keyboard; `frames` is how many it sends.
    pub fn started(&mut self, kind: Kind, frames: usize) {
        self.asking = false;
        self.outcome = None;
        self.job = Some((
            kind,
            Running::sending(frames * gmk87_assets::usb::FRAME_BYTES),
        ));
    }
}

/// What the plan does, in a line.
pub fn plan_line(plan: &Plan) -> String {
    let count = |n: usize| {
        if n == 1 {
            "1 frame".to_string()
        } else {
            format!("{n} frames")
        }
    };
    match plan {
        Plan::Nothing => "Nothing to send: both slots stay as the keyboard has them.".into(),
        Plan::Settings {
            empty: [false, false],
        } => "Saves the settings. No image is sent or erased.".into(),
        Plan::Settings { empty } => {
            let which = if empty[0] {
                "Both slots are"
            } else {
                "Slot 1 is"
            };
            format!("Saves the settings. {which} counted as empty; no image is sent or erased.")
        }
        Plan::Slot0 { frames } => format!("Sends slot 0 ({}). Slot 1 is kept.", count(*frames)),
        Plan::Both { frames } => {
            let part = |i: usize| {
                if frames[i] == 0 {
                    format!("slot {i} empty")
                } else {
                    format!("{} in slot {i}", count(frames[i]))
                }
            };
            format!("Sends both slots: {}, {}.", part(0), part(1))
        }
        Plan::Blocked(why) => why.clone(),
    }
}

/// About how long an upload of `frames` frames takes, in words.
pub fn about(frames: usize) -> String {
    let seconds = frames as f32 * (ERASE_PER_FRAME + SEND_PER_FRAME);
    if seconds < 90.0 {
        format!("about {:.0} seconds", (seconds / 5.0).ceil() * 5.0)
    } else {
        format!("about {:.0} minutes", (seconds / 60.0).ceil())
    }
}

// --------------------------------------------------------------------- view

fn keyboard(s: &Editor) -> Option<&ConfigRecord> {
    s.keyboard.info.as_ref().map(|info| &info.config)
}

/// Where the page stands, in a line.
pub fn standing(s: &Editor) -> String {
    match (&s.keyboard.info, &s.keyboard.reading) {
        (Some(info), _) => {
            let (n0, n1) = info.config.slot_frames();
            let free = SLOT_CAPACITY.saturating_sub(usize::from(n0) + usize::from(n1));
            format!("On the keyboard: {n0} frames in slot 0, {n1} in slot 1, {free} blocks free.")
        }
        (None, Reading::Busy) => "Reading the keyboard…".into(),
        _ => "No keyboard connected: the images can be prepared here, but not sent.".into(),
    }
}

fn header(s: &Editor, plan: &Plan, k: &Kit) -> El {
    let title = TextStyle {
        size: 22.0,
        line_height: 0.0,
        ..k.ty.body_medium
    };
    let settings_only = matches!(plan, Plan::Settings { .. });
    let send = Button::new(if settings_only {
        "Save settings"
    } else {
        "Send to keyboard"
    })
    .variant(ButtonVariant::Contrast)
    .disabled(!s.can_send_images())
    .help(if settings_only {
        "Write these settings to the keyboard. Its clock is set to the time now as well."
    } else {
        "Erase the slots' old images and write these frames in their place. You are asked first."
    })
    .on_press(|s: &mut Editor| s.ask_images())
    .build(k)
    .key("images-send");
    let defaults = Button::new("Default images")
        .disabled(s.images.job.is_some())
        .help("Open the images the keyboard came with in both slots, to send again.")
        .on_press(|s: &mut Editor| s.open_default_images(&[0, 1]))
        .build(k)
        .key("images-defaults");
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text("Images").font(title).color(k.c.text_base))
                .child(
                    text(standing(s))
                        .key("images-standing")
                        .font(k.ty.ui)
                        .color(k.c.text_muted),
                ),
        )
        .child(defaults)
        .child(send)
}

/// The 90 blocks as a bar: slot 0, slot 1, and what is free.
fn budget(s: &Editor, k: &Kit) -> El {
    let record = keyboard(s);
    let planned = [s.images.planned(0, record), s.images.planned(1, record)];
    let used: usize = planned.iter().flatten().sum();
    let mut bar = row()
        .key("images-budget")
        .w_full()
        .h(12.0)
        .radius(6.0)
        .fill(k.c.bg_deep)
        .gap(2.0);
    for i in 0..2 {
        if let Some(frames) = planned[i].filter(|&frames| frames > 0) {
            let kept = s.images.state(i) == State::Keep;
            bar = bar.child(
                el().grow(frames as f32)
                    .h_full()
                    .radius(6.0)
                    .fill(rgb8(SLOT_COLOURS[i]))
                    .opacity(if kept { 0.45 } else { 1.0 }),
            );
        }
    }
    if used < SLOT_CAPACITY {
        bar = bar.child(el().grow((SLOT_CAPACITY - used) as f32).h_full());
    }
    let part = |i: usize| match (planned[i], s.images.state(i)) {
        (None, _) => format!("Slot {i}: kept"),
        (Some(frames), State::Keep) => format!("Slot {i}: {frames} frames, kept"),
        (Some(_), State::Empty) => format!("Slot {i}: emptied"),
        (Some(frames), State::New(_)) => format!("Slot {i}: {frames} frames, new"),
    };
    let rest = if used > SLOT_CAPACITY {
        format!(
            "{} more than the {SLOT_CAPACITY} the slots hold",
            used - SLOT_CAPACITY
        )
    } else {
        format!("{} of {SLOT_CAPACITY} free", SLOT_CAPACITY - used)
    };
    let legend = |i: usize| {
        row()
            .gap(6.0)
            .items_center()
            .child(
                el().size(10.0, 10.0)
                    .radius(3.0)
                    .fill(rgb8(SLOT_COLOURS[i])),
            )
            .child(text(part(i)).font(k.ty.ui).color(k.c.text_base))
    };
    col().w_full().gap(8.0).child(bar).child(
        row()
            .w_full()
            .gap(18.0)
            .items_center()
            .child(legend(0))
            .child(legend(1))
            .child(spacer())
            .child(
                text(rest)
                    .key("images-free")
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            ),
    )
}

/// What the screen shows and how fast the slots play.
fn settings_row(s: &Editor, k: &Kit) -> El {
    let record = keyboard(s);
    let (show, interval) = (s.images.show(record), s.images.interval(record));
    let shows = SegmentedControl::new(
        &["Clock", "Slot 0", "Slot 1"],
        SHOWS.iter().position(|&mode| mode == show),
    )
    .label("What the screen shows")
    .fit()
    .on_pick(|s: &mut Editor, i, _| s.set_image_show(SHOWS[i]))
    .build(k)
    .key("images-show");
    let pace = Slider::new(
        "images-interval",
        f32::from(interval.clamp(INTERVAL.0, INTERVAL.1)),
    )
    .range(f32::from(INTERVAL.0)..=f32::from(INTERVAL.1))
    .step(10.0)
    .label("Time for each frame")
    .hide_label()
    .width(220.0)
    .on_change(|s: &mut Editor, v: f32, _| s.set_image_interval(v.round() as u16))
    .build(k);
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(text("The screen shows").font(k.ty.ui).color(k.c.text_muted))
        .child(shows)
        .child(el().w(12.0))
        .child(text("Each frame stays").font(k.ty.ui).color(k.c.text_muted))
        .child(pace)
        .child(
            text(format!(
                "{interval} ms ({:.1} frames a second)",
                1000.0 / f32::from(interval.max(1))
            ))
            .key("images-pace")
            .font(k.ty.ui)
            .color(k.c.text_base),
        )
}

fn plan_panel(s: &Editor, plan: &Plan, k: &Kit) -> El {
    let blocked = matches!(plan, Plan::Blocked(_)) && keyboard(s).is_some();
    let mut line = plan_line(plan);
    if s.startup.restore.is_some() {
        line =
            "The keyboard's settings wait to be put back; nothing else is sent before that.".into();
    }
    let colour = if blocked {
        rgb8([255, 176, 96])
    } else {
        k.c.text_base
    };
    panel(k)
        .key("images-plan-panel")
        .child(
            text(line)
                .key("images-plan")
                .font(k.ty.ui_medium)
                .color(colour)
                .w_full()
                .wrap(),
        )
        .child(budget(s, k))
        .child(settings_row(s, k))
}

/// How the chosen frames meet the slot's length, in words.
pub fn tally(st: &Studio) -> String {
    let (chosen, all, length) = (
        st.chosen.iter().filter(|c| **c).count(),
        st.chosen.len(),
        st.length,
    );
    match chosen {
        0 => "None chosen. Click frames to choose them.".into(),
        n if n < length => format!("{n} of {all} chosen, laid over the slot's {length}:"),
        n if n == length => format!("{n} of {all} chosen: one for each frame of the slot."),
        n => format!("{n} of {all} chosen: {length} evenly spaced ones are used."),
    }
}

/// The slot's length, with the keyboard's own length a click away when it matters.
fn length_row(s: &Editor, i: usize, k: &Kit) -> El {
    let st = &s.images.slots[i].studio;
    let which = Which::Slot(i);
    let slider = Slider::new(format!("slot{i}-length"), st.length as f32)
        .range(1.0..=SLOT_CAPACITY as f32)
        .step(1.0)
        .label("Frames in the slot")
        .hide_label()
        .width(190.0)
        .on_change(move |s: &mut Editor, v: f32, _| {
            s.edit_studio(which).set_length(v.round().max(1.0) as usize)
        })
        .build(k);
    let mut line = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(text("Length").font(k.ty.ui).color(k.c.text_muted))
        .child(slider)
        .child(
            text(format!("{} frames", st.length))
                .key(format!("slot{i}-frames"))
                .font(k.ty.ui)
                .color(k.c.text_base),
        );
    let on_keyboard = keyboard(s)
        .map(|record| usize::from([record.slot_frames().0, record.slot_frames().1][i]))
        .filter(|&n| n > 0 && n != st.length);
    if let Some(n) = on_keyboard {
        line = line.child(spacer()).child(
            Button::new(format!("As on the keyboard: {n}"))
                .help("Give the slot as many frames as it has on the keyboard.")
                .on_press(move |s: &mut Editor| s.edit_studio(which).set_length(n))
                .build(k)
                .key(format!("slot{i}-match")),
        );
    }
    line
}

fn slot_state(s: &Editor, i: usize) -> String {
    let slot = &s.images.slots[i];
    if let Some(name) = slot.studio.loading() {
        return format!("Reading {name}…");
    }
    match (
        &slot.studio.clip,
        s.images.state(i),
        s.images.planned(i, keyboard(s)),
    ) {
        (Some(clip), ..) => format!(
            "{}: {} × {}, {} frames",
            slot.studio.name,
            clip.size.0,
            clip.size.1,
            clip.frames.len() + clip.left_out
        ),
        (None, State::Empty, _) => "Given up: the keyboard will count no frames in it.".into(),
        (None, _, Some(0)) => "Empty on the keyboard.".into(),
        (None, _, Some(frames)) => format!("Kept as the keyboard has it: {frames} frames."),
        (None, _, None) => "Kept as the keyboard has it.".into(),
    }
}

fn slot_card(s: &Editor, i: usize, k: &Kit) -> El {
    let slot = &s.images.slots[i];
    let st = &slot.studio;
    let which = Which::Slot(i);
    let busy = s.images.job.is_some();
    let open = Button::new(if st.clip.is_some() {
        "Open another GIF…"
    } else {
        "Open GIF…"
    })
    .disabled(busy)
    .on_press_tx(move |s: &mut Editor, tx| s.open_gif(which, tx))
    .build(k)
    .key(format!("slot{i}-open"));
    let default = Button::new("Default")
        .disabled(busy)
        .help("Open the images this slot came with, to send again.")
        .on_press(move |s: &mut Editor| s.open_default_images(&[i]))
        .build(k)
        .key(format!("slot{i}-default"));
    let mut top = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            el().size(10.0, 10.0)
                .radius(3.0)
                .fill(rgb8(SLOT_COLOURS[i])),
        )
        .child(heading(k, &format!("Slot {i}")))
        .child(spacer())
        .child(default)
        .child(open);
    if st.clip.is_some() {
        top = top.child(
            Button::new("Remove")
                .disabled(busy)
                .help("Take the GIF away: the slot is kept as the keyboard has it.")
                .on_press(move |s: &mut Editor| s.edit_studio(which).close())
                .build(k)
                .key(format!("slot{i}-close")),
        );
    }
    let mut card = panel(k)
        .key(format!("slot{i}-card"))
        .on_drop_files(move |s: &mut Editor, files, _| s.drop_files(which, files))
        .accepts_extensions(&crate::studio::KINDS)
        .child(top)
        .child(
            text(slot_state(s, i))
                .key(format!("slot{i}-state"))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .w_full()
                .wrap(),
        );
    let Some(clip) = &st.clip else {
        if st.loading().is_some() {
            return card.child(
                row()
                    .w_full()
                    .padding(24.0)
                    .center()
                    .child(Spinner::new().build(k)),
            );
        }
        let empty = Checkbox::new(slot.empty)
            .label("Give this slot up")
            .on_toggle(move |s: &mut Editor| s.toggle_slot_empty(i))
            .build(k)
            .key(format!("slot{i}-empty"));
        return card.child(empty).child(note(
            k,
            "What a slot holds cannot be read back from the keyboard, so it is not shown here. Open a GIF to replace it, or drop one here; a PNG gives a still picture. A slot given up keeps its frames in the flash, but the keyboard no longer counts them.",
        ));
    };
    // The keyboard's screen at its own size, with the playback under it.
    let screen = col()
        .w(LOOK.screen().0)
        .gap(10.0)
        .child(studio::screen(st, which, &LOOK))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(studio::play(st, which, k))
                .child(studio::scrub(st, which, 150.0, k)),
        )
        .child(
            text(studio::position(st))
                .key(format!("slot{i}-position"))
                .font(k.ty.ui)
                .color(k.c.text_base)
                .w_full()
                .wrap(),
        );
    let mut picks = row().w_full().gap(8.0).items_center();
    if let Some(fill) = studio::fill_control(st, which, k) {
        picks = picks.child(fill);
    }
    picks = picks.child(spacer());
    for button in studio::pick_buttons(which, k) {
        picks = picks.child(button);
    }
    card = card
        .child(
            row()
                .w_full()
                .gap(16.0)
                .items_start()
                .child(
                    el().grow(1.0)
                        .min_w(0.0)
                        .child(studio::source(st, clip, which, &LOOK, k)),
                )
                .child(screen),
        )
        .child(studio::fit_controls(st, which, &LOOK, k))
        .child(length_row(s, i, k))
        .child(
            text(tally(st))
                .key(format!("slot{i}-tally"))
                .font(k.ty.ui)
                .color(k.c.text_base)
                .w_full()
                .wrap(),
        )
        .child(picks)
        .child(studio::strip(st, clip, which, &LOOK, k));
    if clip.left_out > 0 {
        card = card.child(note(
            k,
            format!(
                "The GIF has {} more frames after these; they were not read.",
                clip.left_out
            ),
        ));
    }
    card
}

fn outcome_panel(k: &Kit, outcome: &Outcome) -> El {
    let (title, lines): (&str, Vec<String>) = match outcome {
        Outcome::Saved { at } => ("Settings saved", vec![format!("The keyboard has the new settings as of {at}.")]),
        Outcome::Stopped(Kind::Slot0) => (
            "Stopped part-way",
            vec!["Slot 0 is erased and only partly written: what is missing shows as white. Slot 1 is counted again. Send again when you are ready.".into()],
        ),
        Outcome::Stopped(_) => (
            "Stopped part-way",
            vec![
                "The slots are erased and only partly written: what is missing shows as white. The keyboard already counts the new frames. Send again when you are ready."
                    .into(),
            ],
        ),
        Outcome::Failed(failure) => ("The keyboard was not changed as asked", vec![failure.to_string()]),
    };
    let mut card = panel(k).key("images-outcome").child(heading(k, title));
    for line in lines {
        card = card.child(
            text(line)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .w_full()
                .wrap(),
        );
    }
    card
}

pub fn page(s: &Editor, k: &Kit) -> El {
    let plan = s.images.plan(keyboard(s));
    let mut body = col()
        .w_full()
        .max_w(PAGE_W)
        .gap(14.0)
        .child(header(s, &plan, k));
    if s.startup.restore.is_some() {
        body = body.child(startup::restore_panel(s, k));
    }
    if let Some(outcome) = &s.images.outcome {
        body = body.child(outcome_panel(k, outcome));
    }
    body = body.child(plan_panel(s, &plan, k)).child(
        row()
            .w_full()
            .gap(16.0)
            .items_start()
            .child(el().w((PAGE_W - 16.0) / 2.0).child(slot_card(s, 0, k)))
            .child(el().w((PAGE_W - 16.0) / 2.0).child(slot_card(s, 1, k))),
    );
    if s.images.slots.iter().any(|slot| slot.studio.clip.is_some()) {
        body = body.child(note(k, CLICK_HINT));
    }
    col()
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .padding(22.0)
        .pb(0.0)
        .items_center()
        .scroll(rune::ScrollSpec::default())
        .child(body)
        .child(crate::ui::scroll_end(22.0))
}

// ------------------------------------------------------------------ dialogs

/// What the job is doing, in a line, and how far along it is when that is known.
pub fn job_line(job: &Running) -> (String, Option<f32>) {
    startup::job_line_with(job, |about| {
        format!(
            "Erasing the old images: about {:.0} seconds, by an estimate. Nothing is sent meanwhile.",
            about.as_secs_f32().ceil()
        )
    })
}

/// The question before an upload: which slots are replaced, and how long it takes.
pub fn question(plan: &Plan) -> (String, String) {
    let title = match plan {
        Plan::Slot0 { .. } => "Replace the images in slot 0?",
        Plan::Both { .. } => "Replace the images in both slots?",
        _ => "",
    };
    (
        title.into(),
        format!(
            "It takes {}. Do not unplug the keyboard until it is done.",
            about(plan.blocks())
        ),
    )
}

/// What the tick accepts: the slots are erased, and what they hold cannot be read out first.
pub const NO_WAY_BACK: &str = "This is an irreversible process, existing data cannot be backed up.";

pub fn dialogs(s: &Editor, k: &Kit, layer: &mut Vec<El>) {
    let images = &s.images;
    if images.asking {
        let plan = images.plan(keyboard(s));
        let (title, words) = question(&plan);
        let amber = rgb8([255, 176, 96]);
        let body = col().w_full().padding(16.0).gap(14.0);
        let body = body.child(
            text(NO_WAY_BACK)
                .key("images-ask-warning")
                .font(k.ty.ui)
                .color(amber)
                .w_full()
                .wrap(),
        );
        let accept = Checkbox::new(images.accepted)
            .label("I accept that, and want to send")
            .on_toggle(|s: &mut Editor| s.images.accepted = !s.images.accepted)
            .build(k)
            .key("images-ask-accept");
        let buttons = row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .child(
                Button::new("Cancel")
                    .on_press(|s: &mut Editor| s.images.asking = false)
                    .build(k)
                    .key("images-ask-cancel"),
            )
            .child(
                Button::new("Erase and send")
                    .variant(ButtonVariant::Danger)
                    .disabled(!images.accepted)
                    .on_press(|s: &mut Editor| s.send_images())
                    .build(k)
                    .key("images-ask-send"),
            );
        Dialog::new("images-ask", title)
            .open(true)
            .description(words)
            .width(520.0)
            .fit()
            .child(body.child(accept).child(buttons))
            .on_close(|s: &mut Editor| s.images.asking = false)
            .build(k, layer);
    }
    if let Some((kind, job)) = &images.job {
        let title = if *kind == Kind::Settings {
            "Saving the settings"
        } else {
            "Sending to the keyboard"
        };
        let stop: startup::Stop = (*kind != Kind::Settings).then_some((
            "Stop sending. The keyboard is left with partly written images.",
            |s: &mut Editor| s.stop_images(),
        ));
        startup::job_window(k, layer, "images-job", title, job, job_line(job), stop);
    }
    if images.replaced.is_some() {
        // In the place of the window that showed the upload, until it is acknowledged.
        let body = col().w_full().padding(16.0).gap(14.0).child(
            row().w_full().justify_end().child(
                Button::new("OK")
                    .variant(ButtonVariant::Contrast)
                    .on_press(|s: &mut Editor| s.images.replaced = None)
                    .build(k)
                    .key("images-done-ok"),
            ),
        );
        Dialog::new("images-done", "Images replaced")
            .open(true)
            .width(460.0)
            .fit()
            .close_button(false)
            .click_outside(false)
            .child(body)
            .on_close(|s: &mut Editor| s.images.replaced = None)
            .build(k, layer);
    }
}
