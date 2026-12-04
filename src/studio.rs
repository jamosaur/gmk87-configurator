//! The GIF editor the Startup and Images tabs share: a GIF, the part of its picture that goes
//! on the screen, and the frames that are used for a run of a given length.

use crate::app::Editor;
use crate::ui::rgb8;
use gmk87_assets::artwork::{SCREEN_H, SCREEN_W};
use gmk87_assets::clip::{self, Clip, Fill, Fit, Framing, Picture, ZOOM_MAX};
use gmk87_assets::rgb565;
use gmk87_assets::usb::Frame;
use rune::{Color, Cursor, El, ImageFilter, Phase, Pixels, Shape, Waker, canvas, el, row, text};
use rune_kit::{Button, Checkbox, Kit, SegmentedControl, Slider};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

/// The small pictures in the list of frames, as they are made.
pub const THUMB: (usize, usize) = (96, 54);

type Loaded = Result<(Clip, Vec<Picture>), String>;

/// The kinds of file an editor reads, by the ends of their names.
pub const KINDS: [&str; 2] = ["gif", "png"];

/// What is kept of an editor's work between runs: the file, and what was done with it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Saved {
    pub path: PathBuf,
    /// How many frames the file had: the rest is only put back onto a file with as many.
    pub frames: usize,
    /// "crop", "whole" or "stretch".
    pub fit: String,
    pub zoom: f32,
    pub centre: [f32; 2],
    /// The frames used, by number.
    pub chosen: Vec<usize>,
    pub length: usize,
    /// "stretch", "repeat" or "hold".
    pub fill: String,
}

const FITS: [(Fit, &str); 3] = [
    (Fit::Crop, "crop"),
    (Fit::Whole, "whole"),
    (Fit::Stretch, "stretch"),
];
const FILLS: [(Fill, &str); 3] = [
    (Fill::Stretch, "stretch"),
    (Fill::Repeat, "repeat"),
    (Fill::HoldLast, "hold"),
];

/// One of the program's GIF editors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Startup,
    /// Image slot 0 or 1.
    Slot(usize),
}

impl Which {
    /// The start of the keys of this editor's controls.
    pub fn key(self) -> &'static str {
        match self {
            Which::Startup => "startup",
            Which::Slot(0) => "slot0",
            Which::Slot(_) => "slot1",
        }
    }
}

pub struct Studio {
    pub clip: Option<Clip>,
    /// The GIF's file name.
    pub name: String,
    /// The file it was read from, when it came from one.
    pub path: Option<PathBuf>,
    /// A GIF being read on its own thread, by name and file.
    loading: Option<(String, PathBuf, Receiver<Loaded>)>,
    /// The work of an earlier run, waiting for its file to be read.
    resume: Option<Saved>,
    pub framing: Framing,
    /// For each frame of the GIF, whether it is used.
    pub chosen: Vec<bool>,
    /// How many frames the keyboard gets.
    pub length: usize,
    pub fill: Fill,
    /// The fill a newly opened GIF starts with.
    first_fill: Fill,
    /// The frame last clicked: a Shift-click takes the run from it.
    anchor: Option<usize>,
    /// The GIF frame both pictures show.
    pub cursor: usize,
    /// Which of the keyboard's frames the playback is at.
    pub slot: usize,
    pub playing: bool,
    /// The frame clock at which the playback moves on.
    due: Option<f64>,
    pub source: Pixels,
    /// Which frame `source` holds.
    source_holds: Option<usize>,
    pub screen: Pixels,
    pub thumbs: Vec<Pixels>,
    /// The crop's centre when a drag of it began.
    grab: [f32; 2],
}

impl Studio {
    /// An editor with no GIF, for a run of `length` frames.
    pub fn new(length: usize, fill: Fill) -> Studio {
        Studio {
            clip: None,
            name: String::new(),
            path: None,
            loading: None,
            resume: None,
            framing: Framing::default(),
            chosen: Vec::new(),
            length,
            fill,
            first_fill: fill,
            anchor: None,
            cursor: 0,
            slot: 0,
            playing: true,
            due: None,
            source: Pixels::new(),
            source_holds: None,
            screen: Pixels::new(),
            thumbs: Vec::new(),
            grab: [0.5; 2],
        }
    }

    // ------------------------------------------------------------ the GIF

    /// Starts reading a GIF on a thread of its own; `take_loaded` picks it up. `wake` makes the
    /// window look when it is ready.
    pub fn open(&mut self, path: PathBuf, wake: Option<Waker>) {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let (result, loaded) = channel();
        self.loading = Some((name, path.clone(), loaded));
        self.resume = None;
        let read = move || {
            let clip = std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|bytes| clip::decode(&bytes));
            let _ = result.send(clip.map(|clip| {
                let thumbs = clip
                    .frames
                    .iter()
                    .map(|f| clip::fit_inside(f, THUMB.0, THUMB.1))
                    .collect();
                (clip, thumbs)
            }));
            if let Some(wake) = wake {
                wake();
            }
        };
        if std::thread::Builder::new()
            .name("gmk87-gif".into())
            .spawn(read)
            .is_err()
        {
            self.loading = None;
        }
    }

    pub fn loading(&self) -> Option<&str> {
        self.loading.as_ref().map(|(name, ..)| name.as_str())
    }

    /// Reads the file of an earlier run again; its framing and frames go back on once it is in.
    pub fn reopen(&mut self, saved: Saved, wake: Option<Waker>) {
        self.open(saved.path.clone(), wake);
        self.resume = Some(saved);
    }

    /// What to keep of this editor for the next run. `None` without a file.
    pub fn saved(&self) -> Option<Saved> {
        let (Some(clip), Some(path)) = (&self.clip, &self.path) else {
            // Still reading the file of the last run: that work is not to be lost.
            return self.resume.clone();
        };
        Some(Saved {
            path: path.clone(),
            frames: clip.frames.len(),
            fit: FITS
                .iter()
                .find(|(fit, _)| *fit == self.framing.fit)
                .map_or("crop", |(_, name)| name)
                .into(),
            zoom: self.framing.zoom,
            centre: self.framing.centre,
            chosen: self.chosen_frames(),
            length: self.length,
            fill: FILLS
                .iter()
                .find(|(fill, _)| *fill == self.fill)
                .map_or("stretch", |(_, name)| name)
                .into(),
        })
    }

    /// Puts the framing and the frames of an earlier run back onto the file just read.
    fn resume(&mut self, saved: &Saved) {
        let Some((w, h)) = self.kept() else { return };
        let fit = FITS
            .iter()
            .find(|(_, name)| *name == saved.fit)
            .map_or(Fit::Crop, |(fit, _)| *fit);
        let sound = saved.zoom.is_finite() && saved.centre.iter().all(|c| c.is_finite());
        if sound {
            self.framing = Framing {
                fit,
                zoom: saved.zoom,
                centre: saved.centre,
            }
            .settled(w, h);
        }
        if let Some((fill, _)) = FILLS.iter().find(|(_, name)| *name == saved.fill) {
            self.fill = *fill;
        }
        let chosen: Vec<usize> = saved
            .chosen
            .iter()
            .copied()
            .filter(|&i| i < self.chosen.len())
            .collect();
        if !chosen.is_empty() {
            self.chosen.fill(false);
            for i in chosen {
                self.chosen[i] = true;
            }
        }
        self.refresh();
    }

    /// Takes in a GIF that has been read. `None` while there is nothing new; an error says why
    /// the file could not be used (the editor keeps what it had). `length` is how many frames
    /// the run gets, given the GIF's own number; without it the run keeps its length.
    pub fn take_loaded(
        &mut self,
        length: Option<&dyn Fn(usize) -> usize>,
    ) -> Option<Result<(), String>> {
        let (name, path, loaded) = self.loading.as_ref()?;
        let result = match loaded.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("reading it stopped unexpectedly".into()),
        };
        let (name, path) = (name.clone(), path.clone());
        self.loading = None;
        let resume = self.resume.take();
        Some(match result {
            Ok((clip, thumbs)) => {
                let resume = resume.filter(|saved| saved.frames == clip.frames.len());
                // An editor whose run has a length of its own choosing gets the one it had.
                let length = length.map(|length| match &resume {
                    Some(saved) => saved.length.clamp(1, gmk87_assets::usb::SLOT_CAPACITY),
                    None => length(clip.frames.len()),
                });
                self.show(name, clip, &thumbs, length);
                self.path = Some(path);
                if let Some(saved) = resume {
                    self.resume(&saved);
                }
                Ok(())
            }
            Err(e) => Err(format!("{name}: {e}")),
        })
    }

    /// Puts a decoded GIF in the editor at once, making its small pictures here. It is no file:
    /// one being read is dropped, and the next run does not look for it.
    pub fn show_clip(&mut self, name: &str, clip: Clip, length: Option<usize>) {
        (self.loading, self.resume, self.path) = (None, None, None);
        let thumbs: Vec<Picture> = clip
            .frames
            .iter()
            .map(|f| clip::fit_inside(f, THUMB.0, THUMB.1))
            .collect();
        self.show(name.into(), clip, &thumbs, length);
    }

    /// Puts a GIF in the editor: the largest crop, and as many evenly spaced frames as the run
    /// is long.
    fn show(&mut self, name: String, clip: Clip, thumbs: &[Picture], length: Option<usize>) {
        self.name = name;
        self.framing = Framing::default();
        self.fill = self.first_fill;
        if let Some(length) = length {
            self.length = length.max(1);
        }
        self.chosen = vec![false; clip.frames.len()];
        for i in clip::spread_to(0, clip.frames.len() - 1, self.length) {
            self.chosen[i] = true;
        }
        self.thumbs = thumbs
            .iter()
            .map(|thumb| {
                let pixels = Pixels::new();
                pixels.set(thumb.width as u32, thumb.height as u32, thumb.rgba());
                pixels
            })
            .collect();
        (
            self.anchor,
            self.cursor,
            self.slot,
            self.due,
            self.source_holds,
        ) = (None, 0, 0, None, None);
        self.playing = true;
        self.clip = Some(clip);
        self.refresh();
    }

    /// Takes the GIF away.
    pub fn close(&mut self) {
        *self = Studio::new(self.length, self.first_fill);
    }

    /// Draws the two pictures again: the GIF frame under the cursor, and the screen's view of it.
    fn refresh(&mut self) {
        let Some(clip) = &self.clip else { return };
        let frame = &clip.frames[self.cursor.min(clip.frames.len() - 1)];
        if self.source_holds != Some(self.cursor) {
            self.source
                .set(frame.width as u32, frame.height as u32, frame.rgba());
            self.source_holds = Some(self.cursor);
        }
        // Through the keyboard's own colours, so the picture shows what they do to it.
        let screen = clip::render(frame, &self.framing);
        let rgba = screen.pixels().iter().flat_map(|&p| {
            let [r, g, b] = rgb565::to_rgb888(p);
            [r, g, b, 255]
        });
        self.screen
            .set(SCREEN_W as u32, SCREEN_H as u32, rgba.collect());
    }

    // ----------------------------------------------------------- framing

    fn kept(&self) -> Option<(usize, usize)> {
        self.clip.as_ref().map(Clip::kept)
    }

    pub fn set_fit(&mut self, fit: Fit) {
        self.framing.fit = fit;
        self.refresh();
    }

    pub fn set_zoom(&mut self, zoom: f32) {
        if let Some((w, h)) = self.kept() {
            self.framing = Framing {
                zoom,
                ..self.framing
            }
            .settled(w, h);
            self.refresh();
        }
    }

    /// A drag on the GIF's picture moves the crop with the pointer. `dx`, `dy` are how far the
    /// pointer has gone since the press, as parts of the picture's drawn width and height.
    pub fn drag(&mut self, phase: Phase, dx: f32, dy: f32, cancelled: bool) {
        let Some((w, h)) = self.kept() else { return };
        if self.framing.fit != Fit::Crop {
            return;
        }
        match phase {
            Phase::Down => self.grab = self.framing.settled(w, h).centre,
            Phase::Up if !cancelled => {}
            Phase::Up => self.framing.centre = self.grab,
            _ => {
                self.framing = Framing {
                    centre: [self.grab[0] + dx, self.grab[1] + dy],
                    ..self.framing
                }
                .settled(w, h)
            }
        }
        self.refresh();
    }

    // ------------------------------------------------------------ frames

    /// The chosen frames of the GIF, in order.
    pub fn chosen_frames(&self) -> Vec<usize> {
        (0..self.chosen.len()).filter(|&i| self.chosen[i]).collect()
    }

    /// The GIF frame each of the keyboard's frames shows. `None` with nothing chosen.
    pub fn slots(&self) -> Option<Vec<usize>> {
        clip::schedule_to(&self.chosen_frames(), self.fill, self.length)
    }

    /// A click on a frame chooses it or drops it; with Shift, the whole run from the frame
    /// clicked before goes the way that one went.
    pub fn click_frame(&mut self, i: usize, shift: bool) {
        if i >= self.chosen.len() {
            return;
        }
        match self.anchor.filter(|_| shift) {
            Some(anchor) => {
                let to = self.chosen[anchor];
                self.chosen[anchor.min(i)..=anchor.max(i)].fill(to);
            }
            None => {
                self.chosen[i] = !self.chosen[i];
                self.anchor = Some(i);
            }
        }
        self.look_at(i);
    }

    pub fn choose_all(&mut self, chosen: bool) {
        self.chosen.fill(chosen);
        self.anchor = None;
        self.look_at(self.cursor);
    }

    /// As many frames as the run is long, evenly spaced over the whole GIF.
    pub fn choose_evenly(&mut self) {
        let Some(last) = self.chosen.len().checked_sub(1) else {
            return;
        };
        self.chosen.fill(false);
        for i in clip::spread_to(0, last, self.length) {
            self.chosen[i] = true;
        }
        self.anchor = None;
        self.look_at(self.cursor);
    }

    pub fn set_fill(&mut self, fill: Fill) {
        self.fill = fill;
        self.look_at(self.cursor);
    }

    /// Makes the run `length` frames long. The chosen frames stay chosen.
    pub fn set_length(&mut self, length: usize) {
        self.length = length.max(1);
        self.slot = self.slot.min(self.length - 1);
        self.look_at(self.cursor);
    }

    /// Shows GIF frame `i`, and moves the playback to where the keyboard shows it, if it does.
    fn look_at(&mut self, i: usize) {
        self.cursor = i;
        if let Some(slot) = self
            .slots()
            .and_then(|slots| slots.iter().position(|&frame| frame == i))
        {
            self.slot = slot;
        }
        self.due = None;
        self.refresh();
    }

    // ---------------------------------------------------------- playback

    /// Goes to one of the keyboard's frames and stays there.
    pub fn set_slot(&mut self, slot: usize) {
        self.playing = false;
        self.slot = slot.min(self.length - 1);
        if let Some(slots) = self.slots() {
            self.cursor = slots[self.slot];
        }
        self.refresh();
    }

    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
        self.due = None;
    }

    /// Plays on to the frame clock `now`, round and round: each frame for `frame_ms`, the last
    /// for `hold_ms` more. Returns whether the picture changed and how long until it changes
    /// next.
    pub fn step(&mut self, now: f64, frame_ms: u32, hold_ms: u32) -> (bool, Option<Duration>) {
        let Some(slots) = self.slots().filter(|_| self.playing) else {
            self.due = None;
            return (false, None);
        };
        let length = slots.len();
        let shown_for = |slot: usize| {
            let ms = if slot == length - 1 {
                frame_ms + hold_ms
            } else {
                frame_ms
            };
            f64::from(ms.max(1)) / 1000.0
        };
        self.slot = self.slot.min(length - 1);
        let before = (self.slot, self.cursor);
        // A long gap (the window was hidden) is not played back.
        let mut due = self
            .due
            .filter(|due| now - due < 1.0)
            .unwrap_or(now + shown_for(self.slot));
        while now >= due {
            self.slot = (self.slot + 1) % length;
            due += shown_for(self.slot);
        }
        self.due = Some(due);
        self.cursor = slots[self.slot];
        let changed = before != (self.slot, self.cursor);
        if changed {
            self.refresh();
        }
        (changed, Some(Duration::from_secs_f64((due - now).max(0.0))))
    }

    /// The frames to send: what the keyboard will hold. `None` with no GIF or no frame chosen.
    pub fn frames(&self) -> Option<Vec<Frame>> {
        let (clip, slots) = (self.clip.as_ref()?, self.slots()?);
        let mut made: HashMap<usize, Frame> = HashMap::new();
        let frames = slots.iter().map(|&i| {
            made.entry(i)
                .or_insert_with(|| clip::render(&clip.frames[i], &self.framing))
                .clone()
        });
        Some(frames.collect())
    }
}

// --------------------------------------------------------------------- view

/// The sizes one tab draws its editor at.
#[derive(Clone, Copy)]
pub struct Look {
    /// The box the GIF's own picture is shown in.
    pub source_box: (f32, f32),
    /// How many points one of the screen's pixels takes.
    pub screen_scale: f32,
    /// The small pictures in the list of frames.
    pub thumb: (f32, f32),
    pub zoom_width: f32,
}

impl Look {
    pub fn screen(&self) -> (f32, f32) {
        (
            SCREEN_W as f32 * self.screen_scale,
            SCREEN_H as f32 * self.screen_scale,
        )
    }
}

/// Everything outside the crop darkened, and a line round it.
fn crop_overlay(region: [f32; 4], scale: f32, size: (f32, f32)) -> Shape {
    let [x, y, w, h] = region.map(|v| v * scale);
    let (dim, line) = (
        Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.62,
        },
        Color::WHITE,
    );
    Shape::new()
        .rect([0.0, 0.0, size.0, y], dim)
        .rect([0.0, y + h, size.0, size.1 - y - h], dim)
        .rect([0.0, y, x, h], dim)
        .rect([x + w, y, size.0 - x - w, h], dim)
        .rect([x, y, w, 1.5], line)
        .rect([x, y + h - 1.5, w, 1.5], line)
        .rect([x, y, 1.5, h], line)
        .rect([x + w - 1.5, y, 1.5, h], line)
}

/// The GIF's own picture in its box, with the crop drawn over it and dragged on it.
pub fn source(st: &Studio, clip: &Clip, which: Which, look: &Look, k: &Kit) -> El {
    let kept = clip.kept();
    let scale = (look.source_box.0 / kept.0 as f32).min(look.source_box.1 / kept.1 as f32);
    let size = (kept.0 as f32 * scale, kept.1 as f32 * scale);
    let mut picture = el()
        .key(format!("{}-source", which.key()))
        .size(size.0, size.1)
        .pixels(&st.source)
        .label("The GIF's picture");
    if st.framing.fit == Fit::Crop {
        let region = st.framing.region(kept.0, kept.1);
        picture = picture
            .cursor(Cursor::Move)
            .on_drag(move |s: &mut Editor, d, _| {
                let cancelled = d.phase == Phase::Up && d.cancelled();
                s.edit_studio(which)
                    .drag(d.phase, d.dx / size.0, d.dy / size.1, cancelled);
            })
            .child(
                canvas(crop_overlay(region, scale, size))
                    .absolute(0.0, 0.0)
                    .size(size.0, size.1),
            );
    }
    el().w_full()
        .h(look.source_box.1)
        .radius(6.0)
        .fill(k.c.bg_deep)
        .center()
        .child(picture)
}

/// Crop, Fit or Stretch, and the zoom of the crop.
pub fn fit_controls(st: &Studio, which: Which, look: &Look, k: &Kit) -> El {
    let fit = Fit::ALL.iter().position(|&f| f == st.framing.fit);
    let mut controls = row().w_full().gap(12.0).items_center().child(
        SegmentedControl::new(&Fit::LABELS, fit)
            .label("How the picture fits the screen")
            .on_pick(move |s: &mut Editor, i, _| s.edit_studio(which).set_fit(Fit::ALL[i]))
            .build(k)
            .key(format!("{}-fit", which.key())),
    );
    if st.framing.fit == Fit::Crop {
        let zoom = Slider::new(format!("{}-zoom", which.key()), st.framing.zoom)
            .range(1.0..=ZOOM_MAX)
            .step(0.05)
            .label("Zoom")
            .hide_label()
            .width(look.zoom_width)
            .on_change(move |s: &mut Editor, v: f32, _| s.edit_studio(which).set_zoom(v))
            .build(k);
        controls = controls
            .child(text("Zoom").font(k.ty.ui).color(k.c.text_muted))
            .child(zoom)
            .child(
                text(format!("{:.1}×", st.framing.zoom))
                    .font(k.ty.ui)
                    .color(k.c.text_base),
            );
    }
    controls
}

pub fn fit_hint(st: &Studio) -> &'static str {
    match st.framing.fit {
        Fit::Crop => "Drag the picture to choose the part that shows.",
        Fit::Whole => "All of the picture, with black where it does not reach the screen's edges.",
        Fit::Stretch => "All of the picture, pulled to the screen's shape.",
    }
}

/// The keyboard's screen with the frame the playback is at.
pub fn screen(st: &Studio, which: Which, look: &Look) -> El {
    let size = look.screen();
    el().key(format!("{}-screen", which.key()))
        .size(size.0, size.1)
        .pixels(&st.screen)
        .image_filter(ImageFilter::Nearest)
        .label("The keyboard's screen")
}

/// The Play box.
pub fn play(st: &Studio, which: Which, k: &Kit) -> El {
    Checkbox::new(st.playing)
        .label("Play")
        .on_toggle(move |s: &mut Editor| {
            let st = s.studio_mut(which);
            st.set_playing(!st.playing);
        })
        .build(k)
        .key(format!("{}-play", which.key()))
}

/// The slider that goes through the keyboard's frames by hand.
pub fn scrub(st: &Studio, which: Which, width: f32, k: &Kit) -> El {
    Slider::new(format!("{}-slot", which.key()), (st.slot + 1) as f32)
        .range(1.0..=(st.length.max(2)) as f32)
        .step(1.0)
        .label("Frame")
        .hide_label()
        .width(width)
        .disabled(st.length < 2)
        .on_change(move |s: &mut Editor, v: f32, _| {
            s.studio_mut(which)
                .set_slot(v.round().max(1.0) as usize - 1)
        })
        .build(k)
}

/// Where the playback is, in words.
pub fn position(st: &Studio) -> String {
    match st.slots() {
        None => "No frames are chosen.".into(),
        Some(slots) if slots[st.slot.min(slots.len() - 1)] == st.cursor => {
            format!(
                "Frame {} of {}, from frame {} of the GIF",
                st.slot.min(slots.len() - 1) + 1,
                slots.len(),
                st.cursor + 1
            )
        }
        Some(_) => format!("Frame {} of the GIF is not used", st.cursor + 1),
    }
}

/// How to lay out fewer chosen frames than the run is long; nothing when that is not so.
pub fn fill_control(st: &Studio, which: Which, k: &Kit) -> Option<El> {
    let chosen = st.chosen.iter().filter(|c| **c).count();
    (chosen > 0 && chosen < st.length).then(|| {
        SegmentedControl::new(&Fill::LABELS, Fill::ALL.iter().position(|&f| f == st.fill))
            .label("With fewer frames than the keyboard gets")
            .fit()
            .on_pick(move |s: &mut Editor, i, _| s.edit_studio(which).set_fill(Fill::ALL[i]))
            .build(k)
            .key(format!("{}-fill", which.key()))
    })
}

/// The All, None and Evenly buttons.
pub fn pick_buttons(which: Which, k: &Kit) -> [El; 3] {
    let pick = |title: &'static str, key: &'static str, help: &'static str, f: fn(&mut Studio)| {
        Button::new(title)
            .help(help)
            .on_press(move |s: &mut Editor| f(s.edit_studio(which)))
            .build(k)
            .key(format!("{}-{key}", which.key()))
    };
    [
        pick("All", "all", "Choose every frame of the GIF.", |st| {
            st.choose_all(true)
        }),
        pick("None", "none", "Drop every frame.", |st| {
            st.choose_all(false)
        }),
        pick(
            "Evenly",
            "evenly",
            "Choose as many frames as the keyboard gets, evenly spaced over the whole GIF.",
            Studio::choose_evenly,
        ),
    ]
}

fn thumb(st: &Studio, which: Which, look: &Look, k: &Kit, i: usize, used: bool) -> El {
    let (edge, opacity) = match (used, st.chosen[i]) {
        (true, _) => (rgb8([86, 156, 255]), 1.0),
        (false, true) => (rgb8([120, 124, 134]), 0.7),
        (false, false) => (k.c.surface_raised_base, 0.3),
    };
    let number = text((i + 1).to_string())
        .font(k.ty.small)
        .color(Color::WHITE)
        .a11y_hidden();
    let picture = el()
        .size(look.thumb.0, look.thumb.1)
        .pixels(&st.thumbs[i])
        .opacity(opacity)
        .child(
            el().absolute(2.0, 2.0)
                .px(4.0)
                .radius(3.0)
                .fill(Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.6,
                })
                .child(number),
        );
    let state = match (used, st.chosen[i]) {
        (true, _) => "used",
        (false, true) => "chosen, left out",
        (false, false) => "not chosen",
    };
    let mut frame = el()
        .key(format!("{}-frame-{i}", which.key()))
        .padding(2.0)
        .radius(5.0)
        .fill(edge)
        .label(format!("Frame {}: {state}", i + 1))
        .on_press_tx(move |s: &mut Editor, tx| s.edit_studio(which).click_frame(i, tx.mods().shift))
        .child(picture);
    if i == st.cursor {
        frame = frame.outline(2.0, 1.0, Color::WHITE);
    }
    frame
}

/// Every frame of the GIF as a small picture to click.
pub fn strip(st: &Studio, clip: &Clip, which: Which, look: &Look, k: &Kit) -> El {
    let used = st.slots().unwrap_or_default();
    let mut strip = row().w_full().gap(4.0).flex_wrap();
    for i in 0..clip.frames.len() {
        strip = strip.child(thumb(st, which, look, k, i, used.contains(&i)));
    }
    strip
}
