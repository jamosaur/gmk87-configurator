//! Editor state and behaviour for the Rune front end. The view is in `ui.rs`; all data handling
//! lives in the library modules.

use crate::firmware::{Doing, Flasher};
use crate::images::{self, Images, Kind, Plan};
use crate::keys::Keys;
use crate::macros::Macros;
use crate::startup::{Outcome, Startup, Task};
use crate::studio::{Studio, Which};
use crate::timesync::TimeSync;
use crate::via::{Task as ViaTask, Via};
use gmk87_assets::artwork::{Artwork, IMAGE_COUNT, ImageAsset, LAYOUT, SCREEN_H, SCREEN_W, idx};
use gmk87_assets::compose::{DATE_DIGIT_X, PreviewState, TIME_DIGIT_X, compose};
use gmk87_assets::edit::{Change, History, polygon, polyline};
use gmk87_assets::facegen::{self, FaceSpec, PALETTES};
use gmk87_assets::layers::{
    BACKGROUND, Blend, CLEAR, Document, Layer, Rgba, Stack, TextSpec, opaque, screen_piece,
};
use gmk87_assets::lights::Sim;
use gmk87_assets::presets::{self, PRESETS};
use gmk87_assets::text::Fonts;
use gmk87_assets::usb::{
    ClockTime, ConfigRecord, Confirmed, DisplayMode, Event, Failure, Info, Job, SlotSettings,
    UpdateJob, ViaJob, Worker, backup,
};
use gmk87_assets::{pngio, project, rgb565};
use rune::{
    CloseResponse, Cursor, FileDialogOptions, Key, KeyEvent, Phase, Pixels, Tx, Waker, WheelEvent,
};
use rune_kit::{ComboboxOption, ComboboxState, Hsv};
use std::cell::Cell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

pub const TITLE: &str = "GMK87 configurator";
pub const ZOOM_MIN: f32 = 1.0;
pub const ZOOM_MAX: f32 = 24.0;
/// Largest pencil size and line thickness, in pixels.
pub const SIZE_MAX: u32 = 16;
pub const FONT_SIZE_MIN: u32 = 6;
pub const FONT_SIZE_MAX: u32 = 72;
/// Key of the scroll viewport around the canvas.
pub const CANVAS_SCROLL: &str = "canvas-scroll";
/// Key of the scrolling list of images.
pub const IMAGE_LIST: &str = "image-list";
/// Space between the canvas viewport's edge and the canvas's frame, in points.
pub const CANVAS_PAD: f32 = 16.0;
/// Width of the frame around the canvas, in points.
pub const CANVAS_FRAME: f32 = 1.0;

/// What is known about the keyboard: the last read of it, and how the read now is going.
#[derive(Default)]
pub struct Keyboard {
    /// The last successful read. Dropped when a read fails, so the page never shows a keyboard
    /// that has since been unplugged.
    pub info: Option<Info>,
    pub reading: Reading,
    /// The local time of that read, `20:15:30`.
    pub read_at: Option<String>,
}

#[derive(Default, Debug, PartialEq)]
pub enum Reading {
    /// Nothing has been read and nothing is being read.
    #[default]
    Never,
    Busy,
    Done,
    Failed(Failure),
}

/// The Lighting tab: the settings on the page, and the picture of them.
pub struct Lighting {
    /// The lights as the page has them. Only its lighting bytes matter.
    pub draft: ConfigRecord,
    /// The page's settings were changed by hand since they were last in step with the keyboard.
    pub touched: bool,
    /// The moving picture of the lights.
    pub sim: Sim,
    /// The preview is running. Only the snapshots turn it off, to hold a picture still.
    pub playing: bool,
    /// The frame clock when the preview last moved.
    last_step: Option<f64>,
    /// A light changed since the window was last told so.
    moved: bool,
    pub saving: bool,
    /// How the last save went: when it was done, or what went wrong.
    pub outcome: Option<Result<String, Failure>>,
}

impl Default for Lighting {
    fn default() -> Lighting {
        Lighting {
            draft: ConfigRecord::factory(),
            touched: false,
            sim: Sim::new(),
            playing: true,
            last_step: None,
            moved: false,
            saving: false,
            outcome: None,
        }
    }
}

/// A setting of the keys that the Home tab can turn on and off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySetting {
    Nkro,
    WinLock,
    WasdSwap,
}

impl KeySetting {
    pub fn id(self) -> &'static str {
        match self {
            KeySetting::Nkro => "nkro",
            KeySetting::WinLock => "win-lock",
            KeySetting::WasdSwap => "wasd-swap",
        }
    }

    /// As a status line names it.
    pub fn name(self) -> &'static str {
        match self {
            KeySetting::Nkro => "N-key rollover",
            KeySetting::WinLock => "the Windows key lock",
            KeySetting::WasdSwap => "the WASD and arrow swap",
        }
    }

    pub fn get(self, record: &ConfigRecord) -> bool {
        match self {
            KeySetting::Nkro => record.nkro(),
            KeySetting::WinLock => record.win_lock(),
            KeySetting::WasdSwap => record.wasd_swapped(),
        }
    }

    pub fn set(self, record: &mut ConfigRecord, on: bool) {
        match self {
            KeySetting::Nkro => record.set_nkro(on),
            KeySetting::WinLock => record.set_win_lock(on),
            KeySetting::WasdSwap => record.set_wasd_swapped(on),
        }
    }
}

/// A job handed to the keyboard thread whose answer is still to come.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Sent {
    Read,
    Lighting,
    /// The startup animation, or the settings put back after one that did not finish.
    Startup(Task),
    Images(Kind),
    TimeSync,
    Clock,
    /// One of the Home tab's switches.
    KeySetting,
    /// The screen put on the clock, after its artwork was sent.
    ShowClock,
}

/// What the Startup and Images tabs had open, kept from one run to the next.
#[derive(Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct Session {
    #[serde(default)]
    startup: Option<crate::studio::Saved>,
    #[serde(default)]
    slots: [Option<crate::studio::Saved>; 2],
    /// The clock preset that was chosen, by its id.
    #[serde(default)]
    clock_preset: Option<String>,
    /// What the Clock tab was showing.
    #[serde(default)]
    clock_mode: Option<String>,
    #[serde(default)]
    clock_face: Option<FaceSaved>,
}

/// The clock artwork on its way to the keyboard.
#[derive(Default)]
pub struct ClockSend {
    /// The "replace the artwork?" question is up.
    pub asking: bool,
    pub job: Option<crate::startup::Running>,
    /// The artwork went through, and the screen is being made to show it.
    pub refresh: Option<Refresh>,
    /// "Flash complete" is up until it is answered.
    pub done: bool,
    /// The screen could not be made to draw the new artwork: "Flash complete" says to plug
    /// the keyboard in again.
    pub replug: bool,
}

/// Making the screen show clock artwork that was just sent. The keyboard draws the clock from
/// a copy it loaded earlier, and loads it again when what the screen shows changes: so a
/// screen on an image slot is put on the clock, and a screen already on the clock is put on
/// an image slot and back. Each step is a settings write (`specs/usb-comms.md` section 5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    /// The settings are being read, to see what the screen shows.
    Reading,
    /// The screen was on the clock and is being put on an image slot.
    ToSlot,
    /// The screen is being put on the clock.
    ToClock,
}

/// The local time as the keyboard's clock takes it.
pub fn local_now() -> ClockTime {
    let now = jiff::ZonedDateTime::now();
    ClockTime {
        year: (now.year() - 2000).clamp(0, 99) as u8,
        month: now.month() as u8,
        day: now.day() as u8,
        weekday: now.weekday().to_sunday_zero_offset() as u8,
        hour: now.hour() as u8,
        minute: now.minute() as u8,
        second: now.second() as u8,
    }
}

/// Where this program keeps its own files (backups of the keyboard's settings).
pub fn data_dir() -> PathBuf {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|home| home.join(".local/share")))
    };
    base.unwrap_or_else(std::env::temp_dir)
        .join("gmk87-configurator")
}

/// The parts of the configurator, shown as tabs down the left side of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Home,
    Lighting,
    Keys,
    Macros,
    Clock,
    Startup,
    TimeSync,
    Images,
    Firmware,
    /// The raw data, at the foot of the tab bar.
    Debug,
}

impl Section {
    pub const ALL: [Section; 10] = [
        Section::Home,
        Section::Lighting,
        Section::Keys,
        Section::Macros,
        Section::Clock,
        Section::Startup,
        Section::TimeSync,
        Section::Images,
        Section::Firmware,
        Section::Debug,
    ];

    /// The tab shows the keyboard's settings, which the keyboard's own keys change: they are
    /// read again when it is opened.
    pub fn shows_settings(self) -> bool {
        !matches!(self, Section::Keys | Section::Macros | Section::Clock)
    }

    /// A short name for element keys.
    pub fn id(self) -> &'static str {
        match self {
            Section::Home => "home",
            Section::Lighting => "lighting",
            Section::Keys => "keys",
            Section::Macros => "macros",
            Section::Clock => "clock",
            Section::Startup => "startup",
            Section::TimeSync => "time-sync",
            Section::Images => "images",
            Section::Firmware => "firmware",
            Section::Debug => "debug",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Section::Home => "Home",
            Section::Lighting => "Lighting",
            Section::Keys => "Keys",
            Section::Macros => "Macros",
            Section::Clock => "Clock",
            Section::Startup => "Startup",
            Section::TimeSync => "Time sync",
            Section::Images => "Images",
            Section::Firmware => "Firmware",
            Section::Debug => "Debug",
        }
    }

    pub fn index(self) -> usize {
        Section::ALL.iter().position(|&s| s == self).unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pencil,
    Eraser,
    Line,
    Poly,
    Text,
    Move,
    Pick,
    Fill,
}

impl Tool {
    pub const ALL: [Tool; 8] = [
        Tool::Pencil,
        Tool::Eraser,
        Tool::Line,
        Tool::Poly,
        Tool::Text,
        Tool::Move,
        Tool::Pick,
        Tool::Fill,
    ];
    pub const LABELS: [&'static str; 8] = [
        "Pencil", "Eraser", "Line", "Poly", "Text", "Move", "Pick", "Fill",
    ];
}

/// An action that waits for the user to confirm discarding unsaved changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pending {
    Open,
    Reset,
    /// Put a copy of this preset in the editor.
    Preset(usize),
    /// Put a copy of the face drawn from a theme and a font in the editor.
    Face,
    Quit,
}

/// What the Clock tab shows: the faces that come with the program, a face drawn from a colour
/// theme and a font, or the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockMode {
    Presets,
    Theme,
    Custom,
}

impl ClockMode {
    pub const ALL: [ClockMode; 3] = [ClockMode::Presets, ClockMode::Theme, ClockMode::Custom];
    pub const LABELS: [&'static str; 3] = ["Presets", "Theme", "Custom"];

    /// Its name in the session file.
    fn id(self) -> &'static str {
        match self {
            ClockMode::Presets => "presets",
            ClockMode::Theme => "theme",
            ClockMode::Custom => "custom",
        }
    }
}

/// The Clock tab's Theme mode: what the face is drawn from, and the face.
pub struct Face {
    /// A place in `PALETTES`, and a place in that palette's accents.
    pub palette: usize,
    pub accent: usize,
    /// `None` until the fonts have been loaded: then the system's default.
    pub family: Option<String>,
    pub bold: bool,
    /// The face as drawn, or why it could not be.
    pub art: Option<Artwork>,
    pub error: Option<String>,
    pub surface: Pixels,
    pub combo: ComboboxState,
}

impl Default for Face {
    fn default() -> Self {
        Face {
            palette: 0,
            accent: 0,
            family: None,
            bold: true,
            art: None,
            error: None,
            surface: Pixels::new(),
            combo: ComboboxState::default(),
        }
    }
}

/// The Theme mode's choices, as the session file keeps them.
#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct FaceSaved {
    palette: String,
    accent: usize,
    family: Option<String>,
    bold: bool,
}

/// Something being placed that isn't in the image yet: it shows as a preview on the canvas and
/// becomes one undo step when finished. Pixel coordinates may lie outside the image.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Draft {
    #[default]
    None,
    /// The line tool's first point; the next click ends the line.
    Line { from: (i32, i32) },
    /// The polygon's corners so far.
    Poly { points: Vec<(i32, i32)> },
    /// Text being typed, with its top-left corner. `editing` is the text layer being changed;
    /// without it the text becomes a new layer.
    Text {
        at: (i32, i32),
        text: String,
        editing: Option<usize>,
    },
}

/// A change in progress while the pointer is held (a pencil stroke, a fill, a layer move, an
/// opacity drag): one undo step once it ends.
struct Stroke {
    image: usize,
    before: Stack,
    last: Option<(i32, i32)>,
    origin: (i32, i32),
    source: Option<MoveSource>,
}

/// A layer being moved: its pixels, and its text's position, as they were when the move began.
type MoveSource = (Arc<Vec<Rgba>>, Option<(i32, i32)>);

pub struct Editor {
    /// The tab that is showing. The clock artwork below stays loaded whichever it is.
    pub section: Section,
    /// The thread that talks to the keyboard. `None` until `attach_keyboard`: the tests and the
    /// snapshot scenes never get one that opens a real device.
    usb: Option<Worker>,
    pub keyboard: Keyboard,
    /// The jobs the keyboard thread has been given, oldest first: it answers them in order.
    sent: VecDeque<Sent>,
    pub lighting: Lighting,
    pub startup: Startup,
    pub images: Images,
    pub time_sync: TimeSync,
    /// The job on the keyboard's VIA interface, which the Keys and Macros tabs share.
    pub via: Via,
    pub keys: Keys,
    pub macros: Macros,
    /// The Firmware tab, and the job on the keyboard's update interface.
    pub flasher: Flasher,
    /// One of the Home tab's switches is being written to the keyboard.
    pub key_setting_saving: bool,
    /// The Debug tab: the byte under the pointer and the byte that was clicked.
    pub debug: crate::debug::Debug,
    /// The loading screen is up: the keyboard is being read for the first time.
    pub loading: Option<crate::loading::Loading>,
    /// Where the backups are kept, once a keyboard has been attached.
    pub backup_dir: Option<PathBuf>,
    pub clock_send: ClockSend,
    pub clock_mode: ClockMode,
    /// The chosen preset: its place in `PRESETS`.
    pub preset: usize,
    /// Each preset as the screen would show it, in the preview's state.
    pub preset_surfaces: Vec<Pixels>,
    pub face: Face,
    /// Makes the window look at its state again; other threads call it when they have news.
    wake: Option<Waker>,
    /// The second the Time sync tab last showed.
    ticked: u8,
    /// Where the open GIFs are remembered; nowhere in tests and snapshots.
    session_file: Option<PathBuf>,
    /// What that file holds.
    session_last: String,
    /// An editor has changed since the file was written, and the frame clock when it last was.
    session_dirty: bool,
    session_at: f64,
    /// The window was asked to close while the keyboard was busy: close it when the job is done.
    quit_when_idle: bool,
    /// The flattened artwork: always `doc.flatten_all()`. Every image is opaque here, with the
    /// Background image baked into the others wherever they are transparent. This is what the
    /// clock preview, PNG export and the firmware blob use.
    pub art: Artwork,
    /// Every image's layers.
    pub doc: Document,
    saved: Document,
    /// `doc != saved`, kept up to date by `refresh_dirty`.
    pub dirty: bool,
    pub path: Option<PathBuf>,
    pub selected: usize,
    /// The layer being edited in each image (a layer id: 0 is the background).
    pub active: Vec<usize>,
    pub tool: Tool,
    pub pencil_size: u32,
    pub eraser_size: u32,
    pub line_width: u32,
    pub poly_width: u32,
    /// Fill the polygon's inside as well as drawing its outline.
    pub poly_fill: bool,
    /// Loaded the first time the text tool is used: scanning the system's fonts takes a moment.
    pub fonts: Option<Fonts>,
    pub font_options: Vec<ComboboxOption>,
    pub font_family: Option<String>,
    /// Pixels per em.
    pub font_size: u32,
    /// Antialias text. Off, each pixel is fully the text colour or untouched.
    pub smooth_text: bool,
    pub font_combo: ComboboxState,
    pub draft: Draft,
    /// Current drawing colour, always RGB565.
    pub color: u16,
    /// The colour picker's own value (before rounding to RGB565).
    pub picker: Hsv,
    pub zoom: f32,
    /// Keep the zoom at the largest whole step that shows all of the selected image. On until
    /// the zoom is set by hand.
    pub fit: bool,
    /// The canvas viewport's rectangle in the window, `[x, y, w, h]`; zero until it is laid out.
    pub viewport: [f32; 4],
    /// The editor pane's top-left corner in the window.
    pub pane: [f32; 2],
    /// How far the canvas viewport is scrolled, kept up to date by the view.
    pub scroll: Rc<Cell<[f32; 2]>>,
    /// How far the image list is scrolled, kept by its `on_scroll_offset`.
    pub list_scroll: Rc<Cell<[f32; 2]>>,
    /// Where the canvas and the image list were scrolled to when the clock tab was last left.
    parked_scroll: ([f32; 2], [f32; 2]),
    pub grid: bool,
    /// Show the Background image behind the other images, as the screen will. Off, a
    /// chequerboard marks where they are transparent.
    pub backdrop_shown: bool,
    pub history: History<Stack>,
    stroke: Option<Stroke>,
    pub preview: PreviewState,
    /// Set when the digits can't look right everywhere: see `check_repeats`.
    pub repeat_warning: Option<String>,
    /// One GPU image per artwork slot, shown in the list and on the canvas.
    pub surfaces: Vec<Pixels>,
    pub preview_surface: Pixels,
    /// Pixel under the pointer on the canvas.
    pub hover: Option<(usize, usize)>,
    /// Collapsed image-list groups, by the group's first slot index.
    pub collapsed: Vec<usize>,
    /// Which drop-down is open, by its key.
    pub open_select: Option<&'static str>,
    pub status: String,
    pub message: Option<(String, String)>,
    pub pending: Option<Pending>,
    title: String,
}

fn rgba(px: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(px.len() * 4);
    for &p in px {
        out.extend_from_slice(&rgb565::to_rgb888(p));
        out.push(255);
    }
    out
}

/// Two greys in 4-pixel squares, standing for "nothing here".
fn chequerboard(w: usize, h: usize) -> Vec<u16> {
    let (light, dark) = (
        rgb565::from_rgb888([104, 104, 104]),
        rgb565::from_rgb888([72, 72, 72]),
    );
    (0..w * h)
        .map(|i| {
            if (i % w / 4 + i / w / 4).is_multiple_of(2) {
                light
            } else {
                dark
            }
        })
        .collect()
}

fn project_filters(options: FileDialogOptions) -> FileDialogOptions {
    options
        .filter("GMK87 clock project", &[project::EXTENSION])
        .filter("All files", &["*"])
}

impl Editor {
    pub fn new() -> Self {
        let art = Artwork::default_artwork();
        let doc = Document::from_artwork(&art);
        let mut ed = Editor {
            section: Section::Home,
            usb: None,
            keyboard: Keyboard::default(),
            sent: VecDeque::new(),
            lighting: Lighting::default(),
            startup: Startup::default(),
            images: Images::default(),
            time_sync: TimeSync::default(),
            via: Via::default(),
            keys: Keys::default(),
            macros: Macros::default(),
            flasher: Flasher::default(),
            key_setting_saving: false,
            debug: crate::debug::Debug::default(),
            loading: None,
            backup_dir: None,
            clock_send: ClockSend::default(),
            clock_mode: ClockMode::Presets,
            preset: 0,
            preset_surfaces: PRESETS.iter().map(|_| Pixels::new()).collect(),
            face: Face::default(),
            wake: None,
            ticked: 0,
            session_file: None,
            session_last: String::new(),
            session_dirty: false,
            session_at: 0.0,
            quit_when_idle: false,
            saved: doc.clone(),
            dirty: false,
            path: None,
            selected: 0,
            // Each image's top layer, which for the Background image is its background.
            active: doc.stacks.iter().map(|s| s.len() - 1).collect(),
            tool: Tool::Pencil,
            pencil_size: 1,
            eraser_size: 4,
            line_width: 1,
            poly_width: 1,
            poly_fill: false,
            fonts: None,
            font_options: Vec::new(),
            font_family: None,
            font_size: 16,
            smooth_text: true,
            font_combo: ComboboxState::default(),
            draft: Draft::None,
            color: 0xFFFF,
            picker: Hsv::from_srgb8([255, 255, 255]),
            zoom: 2.0,
            fit: true,
            viewport: [0.0; 4],
            pane: [0.0; 2],
            scroll: Rc::new(Cell::new([0.0; 2])),
            list_scroll: Rc::new(Cell::new([0.0; 2])),
            parked_scroll: ([0.0; 2], [0.0; 2]),
            grid: true,
            backdrop_shown: true,
            history: History::default(),
            stroke: None,
            preview: PreviewState::default(),
            repeat_warning: None,
            surfaces: (0..IMAGE_COUNT).map(|_| Pixels::new()).collect(),
            preview_surface: Pixels::new(),
            hover: None,
            collapsed: Vec::new(),
            open_select: None,
            status: "Loaded built-in default artwork".into(),
            message: None,
            pending: None,
            title: String::new(),
            doc,
            art,
        };
        ed.upload_all();
        ed.upload_presets();
        ed
    }

    pub fn img(&self) -> &ImageAsset {
        &self.art.images[self.selected]
    }

    /// The selected image's layers.
    pub fn stack(&self) -> &Stack {
        &self.doc.stacks[self.selected]
    }

    /// The layer the tools draw on, in the selected image.
    pub fn active_id(&self) -> usize {
        self.active[self.selected]
    }

    pub fn modal_open(&self) -> bool {
        self.loading.is_some()
            || self.pending.is_some()
            || self.message.is_some()
            || self.startup.asking
            || self.startup.job.is_some()
            || self.images.asking
            || self.images.job.is_some()
            || self.images.replaced.is_some()
            || self.clock_send.asking
            || self.clock_send.job.is_some()
            || self.clock_send.done
            || self.clock_send.refresh.is_some()
            || self.via.asking.is_some()
            || self.via.task.is_some_and(ViaTask::writes)
            || self.flasher.asking.is_some()
            || matches!(self.flasher.doing, Some(Doing::Flash(_)))
    }

    // ------------------------------------------------------------ GPU images

    fn upload_preview(&mut self) {
        let px = compose(&self.art, &self.preview);
        self.preview_surface
            .set(SCREEN_W as u32, SCREEN_H as u32, rgba(&px));
    }

    fn upload_presets(&mut self) {
        for (surface, art) in self.preset_surfaces.iter_mut().zip(presets::artworks()) {
            surface.set(
                SCREEN_W as u32,
                SCREEN_H as u32,
                rgba(&compose(art, &self.preview)),
            );
        }
    }

    fn upload_face(&mut self) {
        if let Some(art) = &self.face.art {
            self.face.surface.set(
                SCREEN_W as u32,
                SCREEN_H as u32,
                rgba(&compose(art, &self.preview)),
            );
        }
    }

    /// The selected image's layers with the draft drawn in, if there is one.
    fn draft_stack(&mut self) -> Option<Stack> {
        let i = self.selected;
        let id = self.active[i];
        let (w, h) = (self.doc.stacks[i].width, self.doc.stacks[i].height);
        let hover = self.hover.map(|(x, y)| (x as i32, y as i32));
        match self.draft.clone() {
            Draft::None => None,
            Draft::Line { from } => {
                let mut stack = self.doc.stacks[i].clone();
                let points = [from, hover.unwrap_or(from)];
                stack.paint(
                    id,
                    &polyline(&points, false, self.line_width, w, h),
                    self.color,
                );
                Some(stack)
            }
            Draft::Poly { mut points } => {
                points.extend(hover);
                let mut stack = self.doc.stacks[i].clone();
                // Filled, it shows as it would if closed here; an outline stays open.
                let px = if self.poly_fill && points.len() >= 3 {
                    polygon(&points, self.poly_width, true, w, h)
                } else {
                    polyline(&points, false, self.poly_width, w, h)
                };
                stack.paint(id, &px, self.color);
                Some(stack)
            }
            Draft::Text { at, text, editing } => {
                let spec = self.text_spec(at, &text)?;
                let (mut pixels, advance) = self.render_text(&spec, w, h);
                // A caret, so an empty draft still shows where the text will go.
                let x = at.0 + advance as i32;
                let caret = [(x, at.1), (x, at.1 + self.font_size as i32 - 1)];
                for at in polyline(&caret, false, 1, w, h) {
                    pixels[at] = opaque(self.color);
                }
                let mut stack = self.doc.stacks[i].clone();
                let shown = match editing {
                    Some(layer) if stack.layer(layer).is_some() => layer,
                    _ => stack.add_layer(id, "preview"),
                };
                if let Some(layer) = stack.layer_mut(shown) {
                    layer.pixels = Arc::new(pixels);
                }
                Some(stack)
            }
        }
    }

    /// The text layer the current font, size and colour would make of `text` at `at`.
    fn text_spec(&self, at: (i32, i32), text: &str) -> Option<TextSpec> {
        let font = self.font_family.clone()?;
        let font_file = self
            .fonts
            .as_ref()
            .and_then(|f| f.file_of(&font))
            .map(PathBuf::from);
        Some(TextSpec {
            text: text.to_string(),
            font,
            font_file,
            size: self.font_size,
            color: self.color,
            at,
            smooth: self.smooth_text,
        })
    }

    /// A text layer's pixels and its text's advance. Nothing is drawn when the font is missing.
    fn render_text(&mut self, spec: &TextSpec, w: usize, h: usize) -> (Vec<Rgba>, usize) {
        self.try_render_text(spec, w, h)
            .unwrap_or_else(|| (vec![CLEAR; w * h], 0))
    }

    fn try_render_text(
        &mut self,
        spec: &TextSpec,
        w: usize,
        h: usize,
    ) -> Option<(Vec<Rgba>, usize)> {
        self.ensure_fonts();
        let rendered = self.fonts.as_mut()?.rasterise(spec, w, h);
        if rendered.is_some() && self.font_options.len() != self.fonts.as_ref()?.families().len() {
            // Drawing it loaded the layer's own font file.
            self.refresh_font_options();
        }
        rendered
    }

    /// Refresh image `i`'s surface: its layers (with the draft, if it has one) over the
    /// Background image, or over a chequerboard when that is hidden.
    fn show(&mut self, i: usize) {
        let draft = if i == self.selected {
            self.draft_stack()
        } else {
            None
        };
        let stack = draft.as_ref().unwrap_or(&self.doc.stacks[i]);
        let img = &self.art.images[i];
        let pixels = match &stack.background {
            Some(own) => stack.flatten_over(own),
            None if !self.backdrop_shown => {
                stack.flatten_over(&chequerboard(stack.width, stack.height))
            }
            None if draft.is_none() => img.pixels.clone(),
            None => stack.flatten_over(
                &self
                    .doc
                    .backdrop(i, &self.art.images[idx::BACKGROUND].pixels),
            ),
        };
        self.surfaces[i].set(img.width() as u32, img.height() as u32, rgba(&pixels));
    }

    /// Image `i`'s layers changed: flatten them again and refresh what shows it. The Background
    /// image is behind every other image, so a change to it reaches them all.
    fn reflatten(&mut self, i: usize) {
        if i == idx::BACKGROUND {
            for (j, pixels) in self.doc.flatten_all().into_iter().enumerate() {
                if j == i || pixels != self.art.images[j].pixels {
                    self.art.images[j].pixels = pixels;
                    self.show(j);
                }
            }
        } else {
            let screen = &self.art.images[idx::BACKGROUND].pixels;
            self.art.images[i].pixels = self.doc.flatten(i, screen);
            self.show(i);
        }
        self.upload_preview();
        self.check_repeats();
    }

    /// The keyboard draws each time digit image in four places and each date digit in two, but
    /// an image is opaque by then and can carry only one piece of the Background: the one at
    /// its first place. Where a digit would look different over the piece at another place, the
    /// screen shows the wrong background behind it, and this says so.
    fn check_repeats(&mut self) {
        let screen = &self.art.images[idx::BACKGROUND].pixels;
        let differs = |first: usize, places: &[u16]| {
            (first..first + 10).any(|i| {
                let (stack, img) = (&self.doc.stacks[i], &self.art.images[i]);
                places[1..].iter().any(|&x| {
                    let piece = screen_piece(x, img.header[1], stack.width, stack.height, screen);
                    stack.flatten_over(&piece) != img.pixels
                })
            })
        };
        let which = match (
            differs(idx::TIME_DIGIT, &TIME_DIGIT_X),
            differs(idx::DATE_DIGIT, &DATE_DIGIT_X),
        ) {
            (true, true) => "time and date digits",
            (true, false) => "time digits",
            (false, true) => "date digits",
            (false, false) => {
                self.repeat_warning = None;
                return;
            }
        };
        self.repeat_warning = Some(format!(
            "The Background isn't the same behind all the {which}. Each digit is one image that the \
             keyboard draws in every place, so it carries the Background from its first place only: \
             the other places repeat that piece, as shown here."
        ));
    }

    /// The pointer to show over the canvas: an I-beam over text the Text tool can edit, and
    /// the move arrows when the Move tool has a layer to move.
    pub fn canvas_cursor(&self) -> Cursor {
        match self.tool {
            Tool::Text => match self.hover {
                Some((x, y)) if self.text_layer_at((x as i32, y as i32)).is_some() => Cursor::Text,
                _ => Cursor::Default,
            },
            Tool::Move if self.stack().layer(self.active_id()).is_some() => Cursor::Move,
            Tool::Move => Cursor::NotAllowed,
            _ => Cursor::Default,
        }
    }

    /// Show or hide the Background image behind the other images. A view setting only.
    pub fn set_backdrop_shown(&mut self, shown: bool) {
        self.backdrop_shown = shown;
        self.upload_all();
    }

    fn upload_all(&mut self) {
        for i in 0..IMAGE_COUNT {
            self.show(i);
        }
        self.upload_preview();
    }

    /// Change the preview's clock state (connection, battery, time, ...).
    pub fn edit_preview(&mut self, f: impl FnOnce(&mut PreviewState)) {
        let before = self.preview.clone();
        f(&mut self.preview);
        if self.preview != before {
            self.upload_preview();
            self.upload_presets();
            self.upload_face();
        }
    }

    fn refresh_dirty(&mut self) {
        self.dirty = self.doc != self.saved;
    }

    // ---------------------------------------------------------------- colour

    pub fn set_color(&mut self, c: u16) {
        self.color = c;
        // Keep the picker's hue while passing through greys and black.
        self.picker = Hsv::from_srgb8(rgb565::to_rgb888(c)).keep_hue(self.picker);
        self.show(self.selected);
    }

    pub fn set_picker(&mut self, hsv: Hsv) {
        self.picker = hsv;
        self.color = rgb565::from_rgb888(hsv.to_srgb8());
        self.show(self.selected);
    }

    /// Whether the picker's colour had to be rounded to fit RGB565.
    pub fn picker_rounded(&self) -> bool {
        let raw = self.picker.to_srgb8();
        rgb565::quantize(raw) != raw
    }

    // -------------------------------------------------- tools and selection

    // --------------------------------------------------------------- keyboard

    /// Gives the editor its connection to the keyboard.
    pub fn attach_keyboard(&mut self, worker: Worker) {
        self.usb = Some(worker);
    }

    /// A job is with the keyboard, or waiting for it.
    pub fn keyboard_busy(&self) -> bool {
        self.usb.as_ref().is_some_and(Worker::busy)
    }

    /// There is a connection to read through and it is free.
    pub fn can_refresh(&self) -> bool {
        self.usb.as_ref().is_some_and(|worker| !worker.busy())
    }

    /// Hands the worker a job for the keyboard's VIA interface, when it is free.
    pub(crate) fn submit_via(&mut self, job: ViaJob) -> bool {
        match &self.usb {
            Some(worker) if !worker.busy() => {
                worker.submit(Job::Via(job));
                true
            }
            _ => false,
        }
    }

    /// Hands the worker a job for the keyboard's update interface, when it is free.
    pub(crate) fn submit_update(&mut self, job: UpdateJob) -> bool {
        match &self.usb {
            Some(worker) if !worker.busy() => {
                worker.submit(Job::Update(job));
                true
            }
            _ => false,
        }
    }

    /// The window was asked to close and waits for the keyboard to be free.
    pub(crate) fn closing(&self) -> bool {
        self.quit_when_idle
    }

    /// Asks the job that is running to stop where it safely can.
    pub(crate) fn cancel_job(&self) {
        if let Some(worker) = &self.usb {
            worker.cancel();
        }
    }

    /// Reads the keyboard's device block and settings again. Changes nothing on the keyboard.
    pub fn refresh_keyboard(&mut self) {
        let Some(worker) = &self.usb else { return };
        if worker.busy() {
            return;
        }
        worker.submit(Job::ReadInfo);
        self.sent.push_back(Sent::Read);
        self.keyboard.reading = Reading::Busy;
    }

    // ------------------------------------------------------------ key settings

    /// A switch on the Home tab can be turned: a keyboard has been read and is free.
    pub fn can_set_keys(&self) -> bool {
        self.keyboard.info.is_some()
            && !self.key_setting_saving
            && self.startup.restore.is_none()
            && self.can_refresh()
    }

    /// Turns one of the Home tab's switches, on the keyboard: its thread reads the settings,
    /// backs them up, changes the one byte and reads it back.
    pub fn set_key_setting(&mut self, setting: KeySetting, on: bool) {
        if !self.can_set_keys() {
            return;
        }
        let Some(worker) = &self.usb else { return };
        worker.submit(Job::WriteConfig(Box::new(move |record| {
            setting.set(record, on)
        })));
        self.sent.push_back(Sent::KeySetting);
        self.key_setting_saving = true;
        self.status = format!(
            "Turning {} {}…",
            setting.name(),
            if on { "on" } else { "off" }
        );
    }

    // --------------------------------------------------------------- lighting

    /// The keyboard's settings as last read, if it is there.
    pub fn keyboard_config(&self) -> Option<&ConfigRecord> {
        self.keyboard.info.as_ref().map(|info| &info.config)
    }

    /// The page's lights differ from the keyboard's.
    pub fn lighting_changed(&self) -> bool {
        self.keyboard_config()
            .is_some_and(|config| self.lighting.draft.lighting_differs(config))
    }

    /// Changes the lights on the page. Nothing reaches the keyboard until `apply_lighting`.
    pub fn edit_lighting(&mut self, edit: impl FnOnce(&mut ConfigRecord)) {
        edit(&mut self.lighting.draft);
        self.lighting.touched = true;
        self.lighting.outcome = None;
    }

    /// Puts the keyboard's own lights back on the page.
    pub fn revert_lighting(&mut self) {
        if let Some(config) = self.keyboard_config().copied() {
            self.lighting.draft = config;
        }
        self.lighting.touched = false;
        self.lighting.outcome = None;
    }

    pub fn can_apply_lighting(&self) -> bool {
        self.lighting_changed() && self.can_refresh() && !self.lighting.saving
    }

    /// Writes the page's lights to the keyboard: the keyboard thread reads the settings, backs
    /// them up, changes only the lighting bytes this page changed, and reads them back.
    pub fn apply_lighting(&mut self) {
        if !self.can_apply_lighting() {
            return;
        }
        let (Some(worker), Some(base)) = (&self.usb, self.keyboard_config().copied()) else {
            return;
        };
        let draft = self.lighting.draft;
        worker.submit(Job::WriteConfig(Box::new(move |record| {
            record.take_lighting_changes(&draft, &base)
        })));
        self.sent.push_back(Sent::Lighting);
        self.lighting.saving = true;
        self.lighting.outcome = None;
        self.status = "Saving the lighting to the keyboard…".into();
    }

    /// The keyboard was read: the page follows it unless it holds changes of its own.
    fn lighting_follows(&mut self, config: ConfigRecord) {
        if !self.lighting.touched {
            self.lighting.draft = config;
        }
    }

    /// Moves the preview on to the frame clock `now`. True while it is running.
    fn step_lighting(&mut self, now: f64) -> bool {
        let lighting = &mut self.lighting;
        if self.section != Section::Lighting || !lighting.playing {
            lighting.last_step = None;
            return false;
        }
        // A long gap (the window was hidden) is not played back.
        let elapsed = lighting
            .last_step
            .map_or(0.0, |last| (now - last).clamp(0.0, 0.25));
        lighting.last_step = Some(now);
        if lighting.sim.advance(elapsed, &lighting.draft) {
            lighting.moved = true;
        }
        true
    }

    /// A click on a key of the preview.
    pub fn press_light(&mut self, led: usize) {
        let lighting = &mut self.lighting;
        lighting.sim.press(led, &lighting.draft);
    }

    // ---------------------------------------------------------------- startup

    /// The window's waker, for threads that work for the editor.
    pub fn set_waker(&mut self, wake: Waker) {
        self.wake = Some(wake);
    }

    /// Reopens what the Startup and Images tabs had open when `file` was last written, and
    /// keeps that file up to date from here on.
    pub fn resume_session(&mut self, file: PathBuf) {
        let session: Session = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        self.session_last = serde_json::to_string_pretty(&session).unwrap_or_default();
        self.session_file = Some(file);
        if let Some(i) = session.clock_preset.as_deref().and_then(presets::find) {
            self.preset = i;
        }
        if let Some(saved) = session.clock_face {
            let face = &mut self.face;
            face.palette = facegen::find(&saved.palette).unwrap_or(0);
            face.accent = saved.accent.min(PALETTES[face.palette].accents.len() - 1);
            (face.family, face.bold) = (saved.family, saved.bold);
        }
        if let Some(mode) = ClockMode::ALL
            .into_iter()
            .find(|mode| Some(mode.id()) == session.clock_mode.as_deref())
        {
            self.clock_mode = mode;
        }
        let [slot0, slot1] = session.slots;
        for (which, saved) in [
            (Which::Startup, session.startup),
            (Which::Slot(0), slot0),
            (Which::Slot(1), slot1),
        ] {
            // A file that has gone is forgotten without a word.
            if let Some(saved) = saved.filter(|saved| saved.path.is_file()) {
                let wake = self.wake.clone();
                self.studio_mut(which).reopen(saved, wake);
            }
        }
    }

    /// Writes down what the Startup and Images tabs have open, if that has changed.
    pub fn save_session(&mut self) {
        self.session_dirty = false;
        let Some(file) = &self.session_file else {
            return;
        };
        let session = Session {
            startup: self.startup.studio.saved(),
            slots: [
                self.images.slots[0].studio.saved(),
                self.images.slots[1].studio.saved(),
            ],
            clock_preset: Some(PRESETS[self.preset].id.into()),
            clock_mode: Some(self.clock_mode.id().into()),
            clock_face: Some(FaceSaved {
                palette: PALETTES[self.face.palette].id.into(),
                accent: self.face.accent,
                family: self.face.family.clone(),
                bold: self.face.bold,
            }),
        };
        let Ok(json) = serde_json::to_string_pretty(&session) else {
            return;
        };
        if json == self.session_last {
            return;
        }
        let write = || {
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            // Whole or not at all: a file cut short would lose everything.
            let draft = file.with_extension("json.new");
            std::fs::write(&draft, &json)?;
            std::fs::rename(&draft, file)
        };
        match write() {
            Ok(()) => self.session_last = json,
            Err(e) => self.status = format!("The open GIFs could not be remembered: {e}"),
        }
    }

    /// Files dropped on one of the GIF editors: the first of them is opened in it.
    pub fn drop_files(&mut self, which: Which, files: &[PathBuf]) {
        if self.modal_open() {
            return;
        }
        if let Some(file) = files.first() {
            self.load_gif_for(which, file.clone());
        }
    }

    /// One of the GIF editors, to look at or to play.
    pub fn studio_mut(&mut self, which: Which) -> &mut Studio {
        match which {
            Which::Startup => &mut self.startup.studio,
            Which::Slot(i) => &mut self.images.slots[i.min(1)].studio,
        }
    }

    /// One of the GIF editors, to change what it makes: an old result no longer describes it.
    pub fn edit_studio(&mut self, which: Which) -> &mut Studio {
        match which {
            Which::Startup => self.startup.outcome = None,
            Which::Slot(_) => self.images.outcome = None,
        }
        self.session_dirty = true;
        self.studio_mut(which)
    }

    /// Asks for a GIF and puts it in one of the editors.
    pub fn open_gif(&mut self, which: Which, tx: &mut Tx) {
        let title = match which {
            Which::Startup => "Open a GIF for the startup animation".to_string(),
            Which::Slot(i) => format!("Open a GIF for image slot {i}"),
        };
        let options = FileDialogOptions {
            title,
            ..Default::default()
        }
        .filter("GIF animation or PNG picture", &crate::studio::KINDS)
        .filter("All files", &["*"]);
        tx.open_file(options, move |s: &mut Editor, result, _| match result {
            Ok(Some(path)) => s.load_gif_for(which, path),
            Ok(None) => {}
            Err(e) => s.error("Open failed", e.to_string()),
        });
    }

    /// Reads a GIF for one of the editors, on a thread of its own: `poll` takes it in.
    pub fn load_gif_for(&mut self, which: Which, path: PathBuf) {
        self.status = format!("Reading {}…", path.display());
        let wake = self.wake.clone();
        self.studio_mut(which).open(path, wake);
    }

    /// Puts the animation the keyboard came with on the Startup tab. Nothing is sent: that is
    /// "Send to keyboard" and its question, as for any GIF.
    pub fn open_default_startup(&mut self) {
        if self.modal_open() {
            return;
        }
        match self.startup.show_default() {
            Ok(()) => self.status = "Opened the default animation".into(),
            Err(e) => self.error("The default animation could not be opened", e),
        }
        self.session_dirty = true;
    }

    /// Puts the images these slots came with on the Images tab, with the factory's time for
    /// each frame. Nothing is sent: that is "Send to keyboard" and its question, as for any GIF.
    pub fn open_default_images(&mut self, slots: &[usize]) {
        if self.modal_open() {
            return;
        }
        for &i in slots {
            if let Err(e) = self.images.show_default(i.min(1)) {
                self.error("The default images could not be opened", e);
                return;
            }
        }
        self.status = match slots {
            [i] => format!("Opened the default images for slot {i}"),
            _ => "Opened the default images".to_string(),
        };
        self.session_dirty = true;
    }

    /// There is an animation to send and a free connection to send it through.
    pub fn can_send_startup(&self) -> bool {
        // Settings that wait to be put back go first: an upload would take them for the
        // keyboard's own and write them back at its end.
        self.startup.slots().is_some()
            && self.startup.job.is_none()
            && self.startup.restore.is_none()
            && self.can_refresh()
    }

    /// Sends the animation. Called by the confirming button of the question only: this erases.
    pub fn send_startup(&mut self) {
        self.startup.asking = false;
        if !self.can_send_startup() {
            return;
        }
        let (Some(worker), Some(frames)) = (&self.usb, self.startup.frames()) else {
            return;
        };
        worker.submit(Job::ReplaceStartup(frames, Confirmed::by_user()));
        self.sent.push_back(Sent::Startup(Task::Send));
        self.startup.started(Task::Send);
        self.status = "Sending the startup animation to the keyboard…".into();
    }

    /// Stops the animation being sent, between two packets. The job still ends its session and
    /// puts the settings back.
    pub fn stop_startup(&mut self) {
        if let (Some(worker), Some(job)) = (&self.usb, &mut self.startup.job) {
            worker.cancel();
            job.stopping = true;
        }
    }

    /// Writes back the settings the keyboard had before an upload that did not finish.
    pub fn restore_settings(&mut self) {
        let (Some(worker), Some(record)) = (&self.usb, self.startup.restore) else {
            return;
        };
        if worker.busy() {
            return;
        }
        worker.submit(Job::RestoreConfig(record));
        self.sent.push_back(Sent::Startup(Task::Restore));
        self.startup.started(Task::Restore);
        self.status = "Putting the keyboard's settings back…".into();
    }

    /// Looks for the mark an unfinished upload leaves in the backup folder: its settings wait
    /// to be put back.
    pub fn check_pending_restore(&mut self, backups: &Path) {
        if let Some((_, record)) = backup::pending(backups) {
            self.startup.restore = Some(record);
        }
        // A macro write that was cut short in an earlier run still stands in the way.
        self.macros.blocked = gmk87_assets::usb::via::backup::macro_block(backups);
        self.backup_dir = Some(backups.to_path_buf());
    }

    // ------------------------------------------------------------- time sync

    pub fn can_sync_time(&self) -> bool {
        self.keyboard.info.is_some()
            && !self.time_sync.saving
            && self.startup.restore.is_none()
            && self.can_refresh()
    }

    /// Sets the keyboard's clock to the time now: a write of its settings as they are.
    pub fn sync_time(&mut self) {
        if !self.can_sync_time() {
            return;
        }
        let Some(worker) = &self.usb else { return };
        worker.submit(Job::WriteConfig(Box::new(|_| {})));
        self.sent.push_back(Sent::TimeSync);
        self.time_sync.saving = true;
        self.time_sync.outcome = None;
        self.status = "Setting the keyboard's clock…".into();
    }

    // -------------------------------------------------------- clock artwork

    /// There is a free connection to send the clock artwork through. Whether a keyboard is on
    /// it is found out by the upload's own first step, a read.
    pub fn can_send_clock(&self) -> bool {
        self.clock_send.job.is_none()
            && self.can_refresh()
            && (self.clock_mode != ClockMode::Theme || self.face.art.is_some())
    }

    /// What "Send to keyboard" sends: the chosen preset, the face drawn from the theme, or
    /// what the editor holds. `None` when the theme's face could not be drawn.
    pub fn clock_art(&self) -> Option<Artwork> {
        match self.clock_mode {
            ClockMode::Presets => presets::artworks().get(self.preset).cloned(),
            ClockMode::Theme => self.face.art.clone(),
            ClockMode::Custom => Some(self.art.clone()),
        }
    }

    /// Draws the Theme mode's face if it has not been drawn yet. The first time, this loads
    /// the system's fonts, which takes a moment.
    pub fn ensure_face(&mut self) {
        if self.face.art.is_none() && self.face.error.is_none() {
            self.draw_face();
        }
    }

    fn draw_face(&mut self) {
        self.ensure_fonts();
        let Some(fonts) = &mut self.fonts else { return };
        let face = &mut self.face;
        // A font remembered from another run may be gone: the default stands in.
        if face
            .family
            .as_ref()
            .is_none_or(|family| !fonts.families().contains(family))
        {
            face.family = fonts.default_family();
        }
        let Some(family) = face.family.clone() else {
            (face.art, face.error) = (None, Some("No fonts were found on this computer.".into()));
            return;
        };
        let spec = FaceSpec {
            palette: face.palette,
            accent: face.accent,
            family,
            bold: face.bold,
        };
        match facegen::generate(fonts, &spec) {
            Ok(art) => (face.art, face.error) = (Some(art), None),
            Err(e) => (face.art, face.error) = (None, Some(e)),
        }
        self.upload_face();
    }

    /// Changes what the Theme mode's face is drawn from, and draws it again.
    pub fn edit_face(&mut self, change: impl FnOnce(&mut Face)) {
        change(&mut self.face);
        let face = &mut self.face;
        face.palette = face.palette.min(PALETTES.len() - 1);
        face.accent = face.accent.min(PALETTES[face.palette].accents.len() - 1);
        self.session_dirty = true;
        self.draw_face();
    }

    /// The clock editor is on screen.
    pub(crate) fn editor_shown(&self) -> bool {
        self.section == Section::Clock && self.clock_mode == ClockMode::Custom
    }

    /// Switches the Clock tab between the presets and the editor. The editor keeps its work.
    pub fn set_clock_mode(&mut self, mode: ClockMode, tx: &mut Tx) {
        if mode == self.clock_mode {
            return;
        }
        self.end_stroke(false);
        self.finish_draft();
        self.hover = None;
        self.open_select = None;
        self.park_editor();
        self.clock_mode = mode;
        self.session_dirty = true;
        self.unpark_editor(tx);
        self.face_shown();
    }

    /// The Theme mode has come on screen: its face is drawn, if it has not been.
    fn face_shown(&mut self) {
        if self.section == Section::Clock && self.clock_mode == ClockMode::Theme {
            self.ensure_face();
        }
    }

    pub fn select_preset(&mut self, i: usize) {
        if i < PRESETS.len() && i != self.preset {
            self.preset = i;
            self.session_dirty = true;
        }
    }

    /// The canvas and the image list are taken down with the editor, and come back scrolled to
    /// the top left: where they were is kept, and put back.
    fn park_editor(&mut self) {
        if self.editor_shown() {
            self.parked_scroll = (self.scroll.get(), self.list_scroll.get());
        }
    }

    fn unpark_editor(&mut self, tx: &mut Tx) {
        if self.editor_shown() {
            let ([x, y], [list_x, list_y]) = self.parked_scroll;
            tx.scroll_to_instant(CANVAS_SCROLL, x, y);
            tx.scroll_to_instant(IMAGE_LIST, list_x, list_y);
        }
    }

    /// "Send to keyboard" on the Clock tab: asks first, unless the artwork cannot be sent at all.
    pub fn ask_clock(&mut self) {
        if !self.can_send_clock() {
            return;
        }
        self.finish_draft();
        let Some(art) = self.clock_art() else { return };
        match art.to_blob() {
            Ok(_) => self.clock_send.asking = true,
            Err(e) => self.error("This artwork can't be sent", e),
        }
    }

    /// Sends the clock artwork. Called by the confirming button of the question only: it erases.
    pub fn send_clock(&mut self) {
        self.clock_send.asking = false;
        if !self.can_send_clock() {
            return;
        }
        let (Some(worker), Some(art)) = (&self.usb, self.clock_art()) else {
            return;
        };
        worker.submit(Job::ReplaceClock(Box::new(art), Confirmed::by_user()));
        self.sent.push_back(Sent::Clock);
        self.clock_send.job = Some(crate::startup::Running::sending(
            gmk87_assets::usb::CLOCK_SEND_LEN,
        ));
        self.status = "Sending the clock artwork to the keyboard…".into();
    }

    /// Stops the artwork being sent, between two packets. The job still ends its session.
    pub fn stop_clock(&mut self) {
        if let (Some(worker), Some(job)) = (&self.usb, &mut self.clock_send.job) {
            worker.cancel();
            job.stopping = true;
        }
    }

    fn clock_done(&mut self, done: gmk87_assets::usb::Done) {
        self.clock_send.job = None;
        if done.cancelled {
            self.status = "Stopped: the clock artwork is only partly sent".into();
            self.message = Some((
                "Stopped part-way".into(),
                "The keyboard's old clock artwork is erased and the new one is only partly there: what is missing shows as white. Send the artwork again when you are ready.".into(),
            ));
        } else {
            self.status = "Clock artwork sent to the keyboard".into();
            // No settings are written while a restore of them is on offer, or while closing.
            if self.startup.restore.is_none() && self.can_refresh() && !self.closing() {
                self.refresh_keyboard();
                self.clock_send.refresh = Some(Refresh::Reading);
            } else {
                self.clock_refreshed(false);
            }
        }
    }

    /// The upload is over: "Flash complete", and whether the screen was made to show it.
    fn clock_refreshed(&mut self, shown: bool) {
        let send = &mut self.clock_send;
        (send.refresh, send.done, send.replug) = (None, true, !shown);
        if shown {
            self.status = "Clock artwork sent: the screen shows the clock".into();
        }
    }

    /// Writes what the screen shows, as a step of showing the new clock artwork.
    fn show_on_screen(&mut self, mode: DisplayMode, step: Refresh) {
        let Some(worker) = &self.usb else {
            return self.clock_refreshed(false);
        };
        worker.submit(Job::WriteConfig(Box::new(move |record| {
            record.set_display_mode(mode)
        })));
        self.sent.push_back(Sent::ShowClock);
        self.clock_send.refresh = Some(step);
        self.status = "Switching the screen to the clock…".into();
    }

    /// Moves on when the read of the settings has ended: to the clock if the screen shows an
    /// image slot, and through an image slot if it shows the clock already. True if anything
    /// changed.
    pub(crate) fn step_clock_refresh(&mut self) -> bool {
        if self.clock_send.refresh != Some(Refresh::Reading)
            || self.keyboard.reading == Reading::Busy
        {
            return false;
        }
        let read = (self.keyboard.reading == Reading::Done)
            .then(|| self.keyboard.info.as_ref().map(|info| info.config))
            .flatten();
        match read.filter(|_| !self.closing()) {
            Some(config) if config.display_mode() != Some(DisplayMode::Clock) => {
                self.show_on_screen(DisplayMode::Clock, Refresh::ToClock)
            }
            Some(config) => match config.slot_frames() {
                // A slot with nothing in it cannot be shown.
                (0, 0) => self.clock_refreshed(false),
                (0, _) => self.show_on_screen(DisplayMode::Slot1, Refresh::ToSlot),
                _ => self.show_on_screen(DisplayMode::Slot0, Refresh::ToSlot),
            },
            None => self.clock_refreshed(false),
        }
        true
    }

    // ----------------------------------------------------------------- images

    fn keyboard_record(&self) -> Option<&ConfigRecord> {
        self.keyboard.info.as_ref().map(|info| &info.config)
    }

    /// What the Images tab would send as it stands.
    pub fn images_plan(&self) -> Plan {
        self.images.plan(self.keyboard_record())
    }

    /// There is something for the Images tab to send and a free connection to send it through.
    pub fn can_send_images(&self) -> bool {
        self.images_plan().kind().is_some()
            && self.images.job.is_none()
            && self.startup.restore.is_none()
            && self.can_refresh()
    }

    pub fn set_image_show(&mut self, show: DisplayMode) {
        self.images.show = Some(show);
        self.images.outcome = None;
    }

    pub fn set_image_interval(&mut self, ms: u16) {
        self.images.interval_ms = Some(ms.clamp(images::INTERVAL.0, images::INTERVAL.1));
        self.images.outcome = None;
    }

    pub fn toggle_slot_empty(&mut self, slot: usize) {
        let slot = &mut self.images.slots[slot.min(1)];
        slot.empty = !slot.empty;
        self.images.outcome = None;
    }

    /// "Send to keyboard" on the Images tab: settings are saved at once, an upload asks first.
    pub fn ask_images(&mut self) {
        if !self.can_send_images() {
            return;
        }
        match self.images_plan().kind() {
            Some(Kind::Settings) => self.send_images(),
            Some(_) => (self.images.asking, self.images.accepted) = (true, false),
            None => {}
        }
    }

    /// Sends what the Images tab plans. For an upload this is called by the confirming button
    /// of the question only, with its box ticked: it erases.
    pub fn send_images(&mut self) {
        let plan = self.images_plan();
        let accepted = self.images.accepted;
        (self.images.asking, self.images.accepted) = (false, false);
        if !self.can_send_images() {
            return;
        }
        let record = self.keyboard_record();
        let (show, interval_ms) = (self.images.show(record), self.images.interval(record));
        let frames = |i: usize| self.images.slots[i].studio.frames().unwrap_or_default();
        let job = match plan {
            Plan::Settings { empty } => Job::SlotSettings(SlotSettings {
                show,
                interval_ms,
                empty,
            }),
            Plan::Slot0 { .. } if accepted => Job::ReplaceSlot0 {
                frames: frames(0),
                show,
                interval_ms,
                ok: Confirmed::by_user(),
            },
            Plan::Both { .. } if accepted => Job::UploadSlots {
                slot0: frames(0),
                slot1: frames(1),
                show,
                interval_ms,
                ok: Confirmed::by_user(),
            },
            _ => return,
        };
        let (Some(worker), Some(kind)) = (&self.usb, plan.kind()) else {
            return;
        };
        worker.submit(job);
        self.sent.push_back(Sent::Images(kind));
        self.images.started(kind, plan.blocks());
        self.status = if kind == Kind::Settings {
            "Saving the settings…"
        } else {
            "Sending the images to the keyboard…"
        }
        .into();
    }

    /// Stops the images being sent, between two packets. The job still ends its session.
    pub fn stop_images(&mut self) {
        if let (Some(worker), Some((_, job))) = (&self.usb, &mut self.images.job) {
            worker.cancel();
            job.stopping = true;
        }
    }

    /// A job of the Images tab came to a good end.
    fn images_done(&mut self, kind: Kind, done: gmk87_assets::usb::Done) {
        self.images.job = None;
        let at = local_now().time();
        if let (Some(config), Some(info)) = (done.config, &mut self.keyboard.info) {
            info.config = config;
            self.keyboard.read_at = Some(at.clone());
            self.lighting_follows(config);
        }
        // The keyboard has them now.
        (self.images.show, self.images.interval_ms) = (None, None);
        (self.images.outcome, self.status) = match kind {
            Kind::Settings => (
                Some(images::Outcome::Saved { at }),
                "Settings saved to the keyboard".to_string(),
            ),
            _ if done.cancelled => (
                Some(images::Outcome::Stopped(kind)),
                "Stopped: the images are only partly sent".to_string(),
            ),
            _ => {
                self.images.replaced = Some(kind);
                (None, "Images replaced".to_string())
            }
        };
    }

    fn images_failed(&mut self, kind: Kind, failure: Failure) {
        self.images.job = None;
        // The old settings are worth putting back only while the slots still hold what they
        // count: after the erase of an upload of both slots they do not.
        let old_counts_hold = match kind {
            Kind::Slot0 => true,
            Kind::Both => failure.incomplete.is_none(),
            Kind::Settings => false,
        };
        if failure.config_changed && failure.backup.is_some() && old_counts_hold {
            self.startup.restore = failure.backup;
        }
        self.status = if kind == Kind::Settings {
            "The settings were not saved"
        } else {
            "The images were not sent"
        }
        .into();
        self.images.outcome = Some(images::Outcome::Failed(failure));
    }

    /// A job of the Startup tab came to a good end.
    fn startup_done(&mut self, task: Task, done: gmk87_assets::usb::Done) {
        self.startup.job = None;
        let at = local_now().time();
        if let (Some(config), Some(info)) = (done.config, &mut self.keyboard.info) {
            info.config = config;
            self.keyboard.read_at = Some(at.clone());
            self.lighting_follows(config);
        }
        self.startup.restore = None;
        (self.startup.outcome, self.status) = match task {
            Task::Send if done.cancelled => (
                Some(Outcome::Stopped),
                "Stopped: the startup animation is only partly sent".to_string(),
            ),
            Task::Send => (
                Some(Outcome::Sent {
                    at,
                    warning: done.warning,
                }),
                "Startup animation sent to the keyboard".to_string(),
            ),
            Task::Restore => (
                Some(Outcome::Restored { at }),
                "The keyboard's settings were put back".to_string(),
            ),
        };
    }

    fn startup_failed(&mut self, task: Task, failure: Failure) {
        self.startup.job = None;
        match task {
            Task::Send => {
                // The settings were changed for the upload and not put back: keep the ones from
                // before it, to offer them.
                if failure.config_changed && failure.backup.is_some() {
                    self.startup.restore = failure.backup;
                }
                self.status = "The startup animation was not sent".into();
                self.startup.outcome = Some(Outcome::Failed(failure));
            }
            Task::Restore => {
                self.status = "The keyboard's settings were not put back".into();
                self.startup.outcome = Some(Outcome::RestoreFailed(failure));
            }
        }
    }

    /// Takes in what the keyboard thread has reported. True if anything arrived.
    fn take_keyboard_events(&mut self) -> bool {
        let Some(worker) = &self.usb else {
            return false;
        };
        let events: Vec<Event> = worker.events.try_iter().collect();
        let any = !events.is_empty();
        for event in events {
            // Each job ends with one of Info, Done and Failed, and they come in the order sent.
            match event {
                Event::Via(event) => self.via_event(event),
                Event::Update(event) => self.update_event(event),
                Event::Progress(progress) => {
                    match (
                        self.sent.front(),
                        &mut self.images.job,
                        &mut self.clock_send.job,
                    ) {
                        (Some(Sent::Startup(_)), ..) => self.startup.progress(progress),
                        (Some(Sent::Images(_)), Some((_, job)), _) => job.progress(progress),
                        (Some(Sent::Clock), _, Some(job)) => job.progress(progress),
                        _ => {}
                    }
                }
                Event::Info(info) => {
                    self.sent.pop_front();
                    self.lighting_follows(info.config);
                    self.keyboard.info = Some(info);
                    self.keyboard.read_at = Some(local_now().time());
                    self.keyboard.reading = Reading::Done;
                }
                Event::Done(done) => match self.sent.pop_front() {
                    Some(Sent::Startup(task)) => self.startup_done(task, done),
                    Some(Sent::Images(kind)) => self.images_done(kind, done),
                    Some(Sent::Clock) => self.clock_done(done),
                    Some(Sent::TimeSync) => {
                        self.time_sync.saving = false;
                        if let (Some(config), Some(info)) = (done.config, &mut self.keyboard.info) {
                            info.config = config;
                            self.keyboard.read_at = Some(local_now().time());
                            self.lighting_follows(config);
                            self.time_sync.outcome = config.time().map(Ok);
                        }
                        self.status = "The keyboard's clock is set".into();
                    }
                    Some(Sent::KeySetting) => {
                        self.key_setting_saving = false;
                        if let (Some(config), Some(info)) = (done.config, &mut self.keyboard.info) {
                            info.config = config;
                            self.keyboard.read_at = Some(local_now().time());
                            self.lighting_follows(config);
                        }
                        self.status = "Setting saved to the keyboard".into();
                    }
                    Some(Sent::ShowClock) => {
                        if let (Some(config), Some(info)) = (done.config, &mut self.keyboard.info) {
                            info.config = config;
                            self.keyboard.read_at = Some(local_now().time());
                            self.lighting_follows(config);
                        }
                        match self.clock_send.refresh {
                            Some(Refresh::ToSlot) if !self.closing() => {
                                self.show_on_screen(DisplayMode::Clock, Refresh::ToClock)
                            }
                            Some(Refresh::ToSlot) => self.clock_refreshed(false),
                            _ => self.clock_refreshed(true),
                        }
                    }
                    Some(Sent::Lighting) => {
                        self.lighting.saving = false;
                        self.lighting.touched = false;
                        let at = local_now().time();
                        if let (Some(config), Some(info)) = (done.config, &mut self.keyboard.info) {
                            info.config = config;
                            self.keyboard.read_at = Some(at.clone());
                            self.lighting.draft = config;
                        }
                        self.lighting.outcome = Some(Ok(at));
                        self.status = "Lighting saved to the keyboard".into();
                    }
                    _ => {}
                },
                Event::Failed(failure) => match self.sent.pop_front() {
                    Some(Sent::Startup(task)) => self.startup_failed(task, failure),
                    Some(Sent::Images(kind)) => self.images_failed(kind, failure),
                    Some(Sent::Clock) => {
                        self.clock_send.job = None;
                        self.error("The clock artwork was not sent", failure.to_string());
                    }
                    Some(Sent::TimeSync) => {
                        self.time_sync.saving = false;
                        self.status = "The keyboard's clock was not set".into();
                        self.time_sync.outcome = Some(Err(failure));
                    }
                    Some(Sent::KeySetting) => {
                        self.key_setting_saving = false;
                        self.status = "The setting was not saved".into();
                        self.error("The setting was not saved", failure.to_string());
                    }
                    Some(Sent::ShowClock) => {
                        self.clock_send.refresh = None;
                        self.error("The screen was not switched", format!("The clock artwork was sent, but the screen could not be put on the clock.\n\n{failure}"));
                    }
                    Some(Sent::Lighting) => {
                        self.lighting.saving = false;
                        self.status = "The lighting was not saved".into();
                        self.lighting.outcome = Some(Err(failure));
                    }
                    _ => {
                        self.keyboard.info = None;
                        self.keyboard.read_at = None;
                        self.keyboard.reading = Reading::Failed(failure);
                    }
                },
            }
        }
        any
    }

    /// Switches tab. Leaving the clock editor finishes whatever was being drawn or typed there,
    /// because its keys and pointer stop reaching it.
    pub fn set_section(&mut self, section: Section, tx: &mut Tx) {
        if section == self.section {
            return;
        }
        self.end_stroke(false);
        self.finish_draft();
        self.hover = None;
        self.open_select = None;
        // The key test belongs to its tab.
        if self.via.task == Some(ViaTask::Test) {
            self.stop_via();
        }
        self.park_editor();
        self.section = section;
        if section.shows_settings() {
            // The keyboard's own keys change its settings, so what was read may be stale.
            self.refresh_keyboard();
        }
        self.unpark_editor(tx);
        self.face_shown();
    }

    pub fn select(&mut self, i: usize) {
        if i < IMAGE_COUNT && i != self.selected {
            self.end_stroke(false);
            self.finish_draft();
            self.selected = i;
            self.hover = None;
            self.apply_fit();
        }
    }

    pub fn set_tool(&mut self, tool: Tool) {
        if tool == self.tool {
            return;
        }
        self.end_stroke(false);
        self.finish_draft();
        self.tool = tool;
        if tool == Tool::Text {
            self.ensure_fonts();
        }
    }

    pub fn set_line_width(&mut self, px: u32) {
        self.line_width = px.clamp(1, SIZE_MAX);
        self.show(self.selected);
    }

    pub fn set_poly_width(&mut self, px: u32) {
        self.poly_width = px.clamp(1, SIZE_MAX);
        self.show(self.selected);
    }

    /// Set the zoom by hand, which turns fitting off.
    pub fn set_poly_fill(&mut self, fill: bool) {
        self.poly_fill = fill;
        self.show(self.selected);
    }

    pub fn set_zoom(&mut self, zoom: f32) {
        self.fit = false;
        self.zoom = zoom.round().clamp(ZOOM_MIN, ZOOM_MAX);
    }

    pub fn set_fit(&mut self, fit: bool) {
        self.fit = fit;
        self.apply_fit();
    }

    /// The view reports where the canvas viewport is.
    pub fn set_viewport(&mut self, rect: [f32; 4]) {
        self.viewport = rect;
        self.apply_fit();
    }

    /// The largest whole zoom at which all of the selected image shows.
    pub fn fit_zoom(&self) -> Option<f32> {
        let [_, _, vw, vh] = self.viewport;
        let margin = 2.0 * (CANVAS_PAD + CANVAS_FRAME);
        let (w, h) = (self.img().width() as f32, self.img().height() as f32);
        (vw > margin && vh > margin).then(|| {
            ((vw - margin) / w)
                .min((vh - margin) / h)
                .floor()
                .clamp(ZOOM_MIN, ZOOM_MAX)
        })
    }

    fn apply_fit(&mut self) {
        if self.fit
            && let Some(zoom) = self.fit_zoom()
        {
            self.zoom = zoom;
        }
    }

    /// Where the canvas's top-left corner is inside the viewport's scrolled content at `zoom`:
    /// centred when the canvas is smaller than the viewport, else just inside the padding.
    pub fn canvas_origin(&self, zoom: f32) -> [f32; 2] {
        let size = [
            self.img().width() as f32 * zoom,
            self.img().height() as f32 * zoom,
        ];
        [0, 1].map(|axis| {
            let room = self.viewport[axis + 2] - 2.0 * (CANVAS_PAD + CANVAS_FRAME) - size[axis];
            CANVAS_PAD + CANVAS_FRAME + (room / 2.0).floor().max(0.0)
        })
    }

    /// How far the viewport can scroll at `zoom`.
    fn scroll_max(&self, zoom: f32) -> [f32; 2] {
        let size = [
            self.img().width() as f32 * zoom,
            self.img().height() as f32 * zoom,
        ];
        [0, 1].map(|axis| {
            (size[axis] + 2.0 * (CANVAS_PAD + CANVAS_FRAME) - self.viewport[axis + 2]).max(0.0)
        })
    }

    /// Zoom by hand, keeping the image point under `at` (a point in the window) where it is:
    /// the canvas viewport is scrolled to make up for the canvas changing size.
    pub fn zoom_about(&mut self, zoom: f32, at: [f32; 2], tx: &mut Tx) {
        let old = self.zoom;
        self.set_zoom(zoom);
        let new = self.zoom;
        if new == old || self.viewport[2] <= 0.0 {
            return;
        }
        let (scroll, from, to) = (
            self.scroll.get(),
            self.canvas_origin(old),
            self.canvas_origin(new),
        );
        let limit = self.scroll_max(new);
        let target = [0, 1].map(|axis| {
            // The pointer within the viewport, and within the canvas.
            let in_view = at[axis] - self.viewport[axis];
            let on_canvas = in_view + scroll[axis] - from[axis];
            (to[axis] + on_canvas * new / old - in_view).clamp(0.0, limit[axis])
        });
        self.scroll.set(target);
        tx.scroll_to_instant(CANVAS_SCROLL, target[0], target[1]);
    }

    /// Zoom from the slider: about the middle of the viewport.
    pub fn zoom_centred(&mut self, zoom: f32, tx: &mut Tx) {
        let [x, y, w, h] = self.viewport;
        self.zoom_about(zoom, [x + w / 2.0, y + h / 2.0], tx);
    }

    /// A wheel event over the editor pane, at a point in the pane's own points. A mouse wheel
    /// zooms one step a notch about the pointer; a trackpad's two-finger scroll, and
    /// Shift + wheel, still pan the canvas.
    pub fn wheel(&mut self, e: WheelEvent, tx: &mut Tx) -> bool {
        if (e.precise && !e.notch) || e.touch || e.mods.shift || e.dy == 0.0 {
            return false;
        }
        let at = [self.pane[0] + e.x, self.pane[1] + e.y];
        self.zoom_about(self.zoom + e.dy.signum(), at, tx);
        true
    }

    /// The image pixel under a point given in the canvas element's own points.
    pub fn pixel_at(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        let (w, h) = (self.img().width() as i32, self.img().height() as i32);
        let (px, py) = self.pixel_signed(x, y);
        (px >= 0 && py >= 0 && px < w && py < h).then_some((px as usize, py as usize))
    }

    /// Like `pixel_at`, but also for points outside the image.
    fn pixel_signed(&self, x: f32, y: f32) -> (i32, i32) {
        (
            (x / self.zoom).floor() as i32,
            (y / self.zoom).floor() as i32,
        )
    }

    /// The pointer moved over the canvas without a button held.
    pub fn hover_at(&mut self, at: Option<(f32, f32)>) {
        let hover = at.and_then(|(x, y)| self.pixel_at(x, y));
        if hover != self.hover {
            self.hover = hover;
            if self.draft != Draft::None {
                self.show(self.selected);
            }
        }
    }

    // --------------------------------------------------------------- drawing

    fn begin_stroke(&mut self, at: (i32, i32)) {
        if self.stroke.is_none() {
            self.stroke = Some(Stroke {
                image: self.selected,
                before: self.stack().clone(),
                last: None,
                origin: at,
                source: None,
            });
        }
    }

    /// A primary-button gesture on the canvas, at a point in the canvas's own points. `clicks`
    /// is 2 for the second press of a double click.
    pub fn pointer(&mut self, phase: Phase, x: f32, y: f32, clicks: u32, cancelled: bool) {
        if phase == Phase::Down {
            // Whatever was still open (an opacity change, say) is finished first.
            self.end_stroke(false);
        }
        let p = self.pixel_signed(x, y);
        self.hover = self.pixel_at(x, y);
        let i = self.selected;
        let id = self.active[i];
        let (w, h) = (self.stack().width, self.stack().height);
        match (phase, self.tool) {
            (Phase::Up, _) => self.end_stroke(cancelled),

            (Phase::Down, Tool::Pencil) => {
                if self.can_paint() {
                    self.begin_stroke(p);
                    self.stroke_to(p);
                }
            }
            (Phase::Down, Tool::Eraser) => {
                if id == BACKGROUND && self.has_background() {
                    self.status =
                        "The background is opaque and can't be erased. Pick a layer above it."
                            .into();
                } else if self.can_paint() {
                    self.begin_stroke(p);
                    self.stroke_to(p);
                }
            }
            (Phase::Move, Tool::Pencil | Tool::Eraser) => self.stroke_to(p),

            (Phase::Down, Tool::Fill) => {
                // One fill per press, however far the pointer then moves.
                if let Some((fx, fy)) = self.hover
                    && self.can_paint()
                {
                    self.begin_stroke(p);
                    if self.doc.stacks[i].fill(id, fx, fy, self.color) {
                        self.dirty = true;
                        self.reflatten(i);
                    }
                }
            }

            (Phase::Down | Phase::Move, Tool::Pick) => self.pick_at(x, y),

            (Phase::Down, Tool::Move) => match self.stack().layer(id) {
                Some(layer) => {
                    let source = (layer.pixels.clone(), layer.text.as_ref().map(|t| t.at));
                    self.begin_stroke(p);
                    if let Some(st) = &mut self.stroke {
                        st.source = Some(source);
                    }
                }
                None => {
                    self.status = "Only layers can be moved. Pick one in the layers list.".into();
                }
            },
            (Phase::Move, Tool::Move) => {
                if let Some(st) = &self.stroke
                    && let Some((source, text_at)) = st.source.clone()
                {
                    let (dx, dy) = (p.0 - st.origin.0, p.1 - st.origin.1);
                    self.move_layer_to(i, id, &source, text_at, (dx, dy));
                    self.dirty = true;
                    self.reflatten(i);
                }
            }

            (Phase::Down, Tool::Line) => match std::mem::take(&mut self.draft) {
                Draft::Line { from } => {
                    let before = self.stack().clone();
                    let px = polyline(&[from, p], false, self.line_width, w, h);
                    self.doc.stacks[i].paint(id, &px, self.color);
                    self.finish(i, before);
                }
                _ => {
                    if self.can_paint() {
                        self.draft = Draft::Line { from: p };
                    }
                }
            },

            (Phase::Down, Tool::Poly) => {
                if clicks >= 2 {
                    // The double click's first press already added this corner.
                    self.close_polygon();
                } else if let Draft::Poly { points } = &mut self.draft {
                    points.push(p);
                } else if self.can_paint() {
                    self.draft = Draft::Poly { points: vec![p] };
                }
            }

            (Phase::Down, Tool::Text) => {
                self.finish_draft();
                self.ensure_fonts();
                if let Some(layer) = self.text_layer_at(p) {
                    self.edit_text(layer);
                } else if self.font_family.is_some() {
                    self.draft = Draft::Text {
                        at: p,
                        text: String::new(),
                        editing: None,
                    };
                } else {
                    self.status = "No fonts were found. Use Load font… to add one.".into();
                }
            }

            (Phase::Move, _) => {}
        }
        self.show(self.selected);
    }

    /// Whether the selected image has an opaque background of its own. Only the Background
    /// image does; the bottom of the others is the Background image showing through.
    pub fn has_background(&self) -> bool {
        self.stack().background.is_some()
    }

    /// Whether the drawing tools can paint on the active layer. A text layer stays text, and
    /// an image with no layers has nothing of its own to paint on.
    fn can_paint(&mut self) -> bool {
        let id = self.active_id();
        if id == BACKGROUND && !self.has_background() {
            self.status = "This image has no layers, only the Background image showing through. \
                           Add a layer to draw on."
                .into();
            return false;
        }
        let name = match self.stack().layer(id) {
            Some(layer) if layer.text.is_some() => layer.name.clone(),
            _ => return true,
        };
        self.status = format!(
            "“{name}” is a text layer: edit it with the Text tool, or add a layer to draw on."
        );
        false
    }

    /// The pencil or eraser moved to `p` with the button held.
    fn stroke_to(&mut self, p: (i32, i32)) {
        let erase = self.tool == Tool::Eraser;
        let size = if erase {
            self.eraser_size
        } else {
            self.pencil_size
        };
        let color = self.color;
        let Some(st) = &mut self.stroke else { return };
        let from = st.last.replace(p).unwrap_or(p);
        let i = st.image;
        let id = self.active[i];
        let stack = &mut self.doc.stacks[i];
        let px = polyline(&[from, p], false, size, stack.width, stack.height);
        if erase {
            stack.erase(id, &px);
        } else {
            stack.paint(id, &px, color);
        }
        self.dirty = true;
        self.reflatten(i);
    }

    /// Puts layer `id` of image `i` at `by` pixels from where its move began. Text moves by its
    /// position, so nothing is lost off the edges; other layers move their pixels.
    fn move_layer_to(
        &mut self,
        i: usize,
        id: usize,
        source: &[Rgba],
        text_at: Option<(i32, i32)>,
        by: (i32, i32),
    ) {
        let (w, h) = (self.doc.stacks[i].width, self.doc.stacks[i].height);
        let moved = text_at.and_then(|at| {
            let mut spec = self.doc.stacks[i].layer(id)?.text.clone()?;
            spec.at = (at.0 + by.0, at.1 + by.1);
            // Without its font the text can still be moved, as the pixels it was last drawn as.
            let pixels = self.try_render_text(&spec, w, h).map(|(pixels, _)| pixels);
            Some((spec, pixels))
        });
        match moved {
            Some((spec, pixels)) => {
                if pixels.is_none() {
                    self.doc.stacks[i].shift_from(id, source, by.0, by.1);
                }
                if let Some(layer) = self.doc.stacks[i].layer_mut(id) {
                    if let Some(pixels) = pixels {
                        layer.pixels = Arc::new(pixels);
                    }
                    layer.text = Some(spec);
                }
            }
            None => self.doc.stacks[i].shift_from(id, source, by.0, by.1),
        }
    }

    /// The topmost visible text layer whose text is under image pixel `p`.
    fn text_layer_at(&self, p: (i32, i32)) -> Option<usize> {
        let stack = self.stack();
        (1..stack.len()).rev().find(|&id| {
            let Some(layer) = stack.layer(id) else {
                return false;
            };
            layer.visible
                && layer.text.is_some()
                && layer.bounds(stack.width).is_some_and(|(x0, y0, x1, y1)| {
                    (x0 as i32..=x1 as i32).contains(&p.0) && (y0 as i32..=y1 as i32).contains(&p.1)
                })
        })
    }

    /// Start changing text layer `id`: its text, font, size and colour become the current ones.
    pub fn edit_text(&mut self, id: usize) {
        let Some(spec) = self.stack().layer(id).and_then(|l| l.text.clone()) else {
            return;
        };
        self.finish_draft();
        self.end_stroke(false);
        self.ensure_fonts();
        self.active[self.selected] = id;
        self.font_size = spec.size.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX);
        self.smooth_text = spec.smooth;
        // Drawing it once loads the font from its file if it isn't an installed one.
        let (w, h) = (self.stack().width, self.stack().height);
        if self.try_render_text(&spec, w, h).is_some() {
            self.font_family = Some(spec.font.clone());
        } else {
            self.status = format!(
                "The font “{}” isn't available: the text will use {} instead.",
                spec.font,
                self.font_family.as_deref().unwrap_or("no font")
            );
        }
        self.draft = Draft::Text {
            at: spec.at,
            text: spec.text,
            editing: Some(id),
        };
        self.set_color(spec.color);
    }

    fn end_stroke(&mut self, cancelled: bool) {
        let Some(st) = self.stroke.take() else { return };
        if cancelled {
            self.doc.stacks[st.image] = st.before;
            self.reflatten(st.image);
            self.refresh_dirty();
        } else {
            self.finish(st.image, st.before);
        }
    }

    /// Image `i` was edited from `before`: record one undo step and refresh everything.
    fn finish(&mut self, i: usize, before: Stack) {
        let after = self.doc.stacks[i].clone();
        self.history.push(Change {
            image: i,
            before,
            after,
        });
        self.clamp_active(i);
        self.reflatten(i);
        self.refresh_dirty();
    }

    fn clamp_active(&mut self, i: usize) {
        self.active[i] = self.active[i].min(self.doc.stacks[i].len() - 1);
    }

    /// The polygon tool's double click: join the last corner to the first. With only one
    /// corner there is nothing to join, so the polygon is dropped.
    fn close_polygon(&mut self) {
        let Draft::Poly { points } = std::mem::take(&mut self.draft) else {
            return;
        };
        if points.len() < 2 {
            self.status = "Polygon cancelled".into();
            return;
        }
        let i = self.selected;
        let before = self.stack().clone();
        let stack = &mut self.doc.stacks[i];
        let px = polygon(
            &points,
            self.poly_width,
            self.poly_fill,
            stack.width,
            stack.height,
        );
        stack.paint(self.active[i], &px, self.color);
        self.finish(i, before);
    }

    /// Text goes on a layer of its own, above the active one, and stays text: it can be
    /// edited, restyled and moved until the image is exported. Emptying a text layer removes it.
    fn commit_text(&mut self, at: (i32, i32), text: &str, editing: Option<usize>) {
        let i = self.selected;
        let before = self.stack().clone();
        let editing = editing.filter(|&id| before.layer(id).is_some_and(|l| l.text.is_some()));
        if text.trim().is_empty() {
            if let Some(id) = editing {
                self.doc.stacks[i].remove_layer(id);
                self.finish(i, before);
            }
            return;
        }
        let Some(spec) = self.text_spec(at, text) else {
            return;
        };
        let (pixels, _) = self.render_text(&spec, before.width, before.height);
        let short: String = text.chars().take(16).collect();
        let stack = &mut self.doc.stacks[i];
        let id = editing.unwrap_or_else(|| stack.add_layer(self.active[i], ""));
        if let Some(layer) = stack.layer_mut(id) {
            *layer = Layer {
                name: format!("Text: {short}"),
                pixels: Arc::new(pixels),
                text: Some(spec),
                ..layer.clone()
            };
        }
        self.active[i] = id;
        self.finish(i, before);
    }

    /// Leaving the draft: typed text is kept, an unfinished line or polygon is dropped.
    pub fn finish_draft(&mut self) {
        match std::mem::take(&mut self.draft) {
            Draft::Text { at, text, editing } => self.commit_text(at, &text, editing),
            Draft::None => return,
            _ => {}
        }
        self.show(self.selected);
    }

    pub fn cancel_draft(&mut self) {
        if self.draft != Draft::None {
            self.draft = Draft::None;
            self.show(self.selected);
        }
    }

    /// A key while text is being typed on the canvas. True when the key was used.
    pub fn type_text(&mut self, ev: &KeyEvent) -> bool {
        let Draft::Text { text, .. } = &mut self.draft else {
            return false;
        };
        match &ev.key {
            Key::Text(typed) if !ev.mods.cmd => text.push_str(typed),
            Key::Backspace => {
                text.pop();
            }
            Key::Enter => {
                self.finish_draft();
                return true;
            }
            _ => return false,
        }
        self.show(self.selected);
        true
    }

    /// Right click on the canvas: pick up the colour, whatever the tool.
    pub fn pick_at(&mut self, x: f32, y: f32) {
        if let Some((x, y)) = self.pixel_at(x, y) {
            let c = self.img().get(x, y);
            self.set_color(c);
        }
    }

    pub fn undo(&mut self) {
        if self.draft != Draft::None {
            return self.cancel_draft();
        }
        self.end_stroke(false);
        if let Some((i, stack)) = self.history.undo() {
            self.restore(i, stack);
        }
    }

    pub fn redo(&mut self) {
        self.end_stroke(false);
        if self.draft == Draft::None
            && let Some((i, stack)) = self.history.redo()
        {
            self.restore(i, stack);
        }
    }

    fn restore(&mut self, i: usize, stack: Stack) {
        self.doc.stacks[i] = stack;
        self.selected = i;
        self.hover = None;
        self.apply_fit();
        self.clamp_active(i);
        self.reflatten(i);
        self.refresh_dirty();
    }

    // ---------------------------------------------------------------- layers

    pub fn set_active(&mut self, id: usize) {
        // With no background of its own, an image's bottom isn't something to work on.
        let lowest = if self.has_background() { BACKGROUND } else { 1 };
        if (lowest..self.stack().len()).contains(&id) {
            self.end_stroke(false);
            self.finish_draft();
            self.active[self.selected] = id;
        }
    }

    /// One undoable change to the selected image's layers. `f` returns the layer to make
    /// active, or `None` when it changed nothing.
    fn edit_layers(&mut self, f: impl FnOnce(&mut Stack, usize) -> Option<usize>) {
        self.end_stroke(false);
        self.finish_draft();
        let i = self.selected;
        let before = self.stack().clone();
        if let Some(active) = f(&mut self.doc.stacks[i], self.active[i]) {
            self.active[i] = active;
            self.finish(i, before);
        }
    }

    /// A new transparent layer above the active one.
    pub fn add_layer(&mut self) {
        self.edit_layers(|stack, active| Some(stack.add_layer(active, stack.fresh_name())));
    }

    pub fn delete_layer(&mut self) {
        self.edit_layers(|stack, active| stack.remove_layer(active).then(|| active - 1));
    }

    pub fn move_layer(&mut self, up: bool) {
        self.edit_layers(|stack, active| stack.reorder(active, up));
    }

    pub fn toggle_visible(&mut self, id: usize) {
        self.edit_layers(|stack, active| {
            let layer = stack.layer_mut(id)?;
            layer.visible = !layer.visible;
            Some(active)
        });
    }

    pub fn set_blend(&mut self, blend: Blend) {
        self.edit_layers(|stack, active| {
            stack.layer_mut(active)?.blend = blend;
            Some(active)
        });
    }

    /// The opacity slider: a drag is one undo step, recorded when it ends (`done`).
    pub fn set_opacity(&mut self, percent: u8, done: bool) {
        let i = self.selected;
        let id = self.active[i];
        if self.doc.stacks[i].layer(id).is_none() {
            return;
        }
        self.finish_draft();
        self.begin_stroke((0, 0));
        if let Some(layer) = self.doc.stacks[i].layer_mut(id) {
            layer.opacity = percent.min(100);
        }
        self.reflatten(i);
        if done {
            self.end_stroke(false);
        } else {
            self.dirty = true;
        }
    }

    // ----------------------------------------------------------------- fonts

    /// Scan the system's fonts the first time they are needed.
    pub fn ensure_fonts(&mut self) {
        if self.fonts.is_none() {
            let fonts = Fonts::system();
            self.font_family = fonts.default_family();
            self.fonts = Some(fonts);
            self.refresh_font_options();
        }
    }

    fn refresh_font_options(&mut self) {
        self.font_options = self
            .fonts
            .iter()
            .flat_map(|f| f.families())
            .map(|name| ComboboxOption::new(name.clone(), name.clone()))
            .collect();
    }

    pub fn set_font(&mut self, family: &str) {
        self.font_family = Some(family.to_string());
        self.show(self.selected);
    }

    pub fn set_font_size(&mut self, px: u32) {
        self.font_size = px.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX);
        self.show(self.selected);
    }

    pub fn set_smooth_text(&mut self, smooth: bool) {
        self.smooth_text = smooth;
        self.show(self.selected);
    }

    pub fn load_font(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Load a font file".into(),
            ..Default::default()
        }
        .filter("Font files", &["ttf", "otf", "ttc", "otc"])
        .filter("All files", &["*"]);
        tx.open_file(options, |s: &mut Editor, result, _| match result {
            Ok(Some(path)) => s.load_font_from(path),
            Ok(None) => {}
            Err(e) => s.error("Font not loaded", e.to_string()),
        });
    }

    pub fn load_font_from(&mut self, path: PathBuf) {
        self.ensure_fonts();
        let loaded = self.fonts.as_mut().map(|f| f.load_file(&path));
        match loaded {
            Some(Ok(family)) => {
                self.status = format!("Loaded font {family} from {}", path.display());
                self.refresh_font_options();
                self.set_font(&family);
            }
            Some(Err(e)) => self.error("Font not loaded", e),
            None => {}
        }
    }

    // -------------------------------------------------------------- file ops

    fn replace_document(&mut self, art: Artwork, doc: Document, path: Option<PathBuf>) {
        // Start on each image's top layer, which is the background when there are none.
        self.active = doc.stacks.iter().map(|s| s.len() - 1).collect();
        self.saved = doc.clone();
        self.doc = doc;
        self.art = art;
        self.path = path;
        self.history.clear();
        self.stroke = None;
        self.draft = Draft::None;
        self.hover = None;
        self.dirty = false;
        self.apply_fit();
        self.upload_all();
        self.check_repeats();
    }

    pub(crate) fn error(&mut self, title: &str, text: String) {
        self.status = format!("{title}: {text}");
        self.message = Some((title.into(), text));
    }

    /// Run `p` now, or ask first when there are unsaved changes.
    pub fn request(&mut self, p: Pending, tx: &mut Tx) {
        self.finish_draft();
        if self.dirty {
            self.pending = Some(p);
        } else {
            self.perform(p, tx);
        }
    }

    /// The user chose "Discard changes" in the unsaved-changes dialog.
    pub fn confirm_pending(&mut self, tx: &mut Tx) {
        if let Some(p) = self.pending.take() {
            self.perform(p, tx);
        }
    }

    fn perform(&mut self, p: Pending, tx: &mut Tx) {
        match p {
            Pending::Open => {
                let options = project_filters(FileDialogOptions {
                    title: "Open clock project".into(),
                    directory: self.project_dir(),
                    ..Default::default()
                });
                tx.open_file(options, |s: &mut Editor, result, _| match result {
                    Ok(Some(path)) => s.load(path),
                    Ok(None) => {}
                    Err(e) => s.error("Open failed", e.to_string()),
                });
            }
            Pending::Reset => {
                let art = Artwork::default_artwork();
                let doc = Document::from_artwork(&art);
                self.replace_document(art, doc, None);
                self.status = "Reset to built-in default artwork (unsaved project)".into();
            }
            Pending::Preset(i) => {
                let Some(art) = presets::artworks().get(i).cloned() else {
                    return;
                };
                let doc = Document::from_artwork(&art);
                self.replace_document(art, doc, None);
                self.set_clock_mode(ClockMode::Custom, tx);
                self.status = format!(
                    "Editing a copy of the {} preset (unsaved project)",
                    PRESETS[i].name
                );
            }
            Pending::Face => {
                let Some(art) = self.face.art.clone() else {
                    return;
                };
                let doc = Document::from_artwork(&art);
                self.replace_document(art, doc, None);
                self.set_clock_mode(ClockMode::Custom, tx);
                self.status = format!(
                    "Editing a copy of the {} face (unsaved project)",
                    PALETTES[self.face.palette].name
                );
            }
            // `close_window` bypasses `on_close_request`, so this doesn't ask again.
            Pending::Quit if self.keyboard_busy() => {
                if let Some(worker) = &self.usb {
                    worker.cancel();
                }
                self.quit_when_idle = true;
            }
            Pending::Quit => tx.close_window(),
        }
    }

    fn project_dir(&self) -> Option<PathBuf> {
        self.path
            .as_ref()
            .and_then(|p| p.parent())
            .map(PathBuf::from)
    }

    pub fn load(&mut self, path: PathBuf) {
        match project::load_project(&path) {
            Ok((art, doc)) => {
                self.status = format!("Opened {}", path.display());
                self.replace_document(art, doc, Some(path));
                // A project is the editor's.
                self.clock_mode = ClockMode::Custom;
            }
            Err(e) => self.error("Open failed", e),
        }
    }

    pub fn save(&mut self, tx: &mut Tx) {
        self.finish_draft();
        match self.path.clone() {
            Some(p) => self.save_to(p),
            None => self.save_as(tx),
        }
    }

    pub fn save_as(&mut self, tx: &mut Tx) {
        self.finish_draft();
        let options = project_filters(FileDialogOptions {
            title: "Save clock project".into(),
            directory: self.project_dir(),
            file_name: Some(format!("clock.{}", project::EXTENSION)),
            ..Default::default()
        });
        tx.save_file(options, |s: &mut Editor, result, _| match result {
            Ok(Some(mut path)) => {
                if path.extension().is_none_or(|e| e != project::EXTENSION) {
                    let mut name = path.into_os_string();
                    name.push(format!(".{}", project::EXTENSION));
                    path = name.into();
                }
                s.save_to(path);
            }
            Ok(None) => {}
            Err(e) => s.error("Save failed", e.to_string()),
        });
    }

    pub fn save_to(&mut self, path: PathBuf) {
        match project::save_project(&self.art, &self.doc, &path) {
            Ok(()) => {
                self.saved = self.doc.clone();
                self.dirty = false;
                self.status = format!("Saved {}", path.display());
                self.path = Some(path);
            }
            Err(e) => self.error("Save failed", e),
        }
    }

    /// Import a PNG into the active layer of the selected image.
    pub fn import_png(&mut self, tx: &mut Tx) {
        self.finish_draft();
        // The dialog doesn't block: import into what was selected when it opened.
        let (image, layer) = (self.selected, self.active_id());
        let options = FileDialogOptions {
            title: format!(
                "Import PNG into {} / {}",
                LAYOUT[image].name,
                self.stack().name(layer)
            ),
            ..Default::default()
        }
        .filter("PNG image", &["png"]);
        tx.open_file(options, move |s: &mut Editor, result, _| match result {
            Ok(Some(path)) => s.import_png_from(image, layer, path),
            Ok(None) => {}
            Err(e) => s.error("Import refused", e.to_string()),
        });
    }

    pub fn import_png_from(&mut self, i: usize, layer: usize, path: PathBuf) {
        let (w, h) = (self.doc.stacks[i].width, self.doc.stacks[i].height);
        if layer >= self.doc.stacks[i].len() {
            return self.error(
                "Import refused",
                "the layer it was for no longer exists".into(),
            );
        }
        if self.doc.stacks[i]
            .layer(layer)
            .is_some_and(|l| l.text.is_some())
        {
            return self.error(
                "Import refused",
                "a text layer can't hold a picture: pick another layer, or add one".into(),
            );
        }
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                return self.error("Import refused", format!("reading {}: {e}", path.display()));
            }
        };
        if layer == BACKGROUND && self.doc.stacks[i].background.is_none() {
            return self.error(
                "Import refused",
                "this image has no layers to import into: add one first".into(),
            );
        }
        match pngio::import_png(&bytes, w, h) {
            Ok(imp) => {
                self.end_stroke(false);
                self.finish_draft();
                let before = self.doc.stacks[i].clone();
                // A layer keeps the PNG's transparency; the opaque background can't.
                if layer == BACKGROUND {
                    self.doc.stacks[i].replace(layer, imp.pixels);
                } else {
                    self.doc.stacks[i].replace_rgba(layer, imp.rgba);
                }
                self.selected = i;
                self.active[i] = layer;
                self.apply_fit();
                self.finish(i, before);
                self.status = format!(
                    "Imported {} into {} / {} (converted to RGB565{})",
                    path.display(),
                    LAYOUT[i].name,
                    self.doc.stacks[i].name(layer),
                    match (imp.had_alpha, layer == BACKGROUND) {
                        (true, true) => "; alpha channel ignored",
                        (true, false) => "; transparency kept",
                        (false, _) => "",
                    }
                );
            }
            Err(e) => self.error("Import refused", e),
        }
    }

    /// Export the selected image as the firmware gets it: all visible layers flattened, over the
    /// Background image where they are transparent.
    pub fn export_png(&mut self, tx: &mut Tx) {
        self.finish_draft();
        let target = self.selected;
        let options = FileDialogOptions {
            title: format!("Export {} as PNG", LAYOUT[target].name),
            file_name: Some(format!("{}.png", LAYOUT[target].slug)),
            ..Default::default()
        }
        .filter("PNG image", &["png"]);
        tx.save_file(options, move |s: &mut Editor, result, _| match result {
            Ok(Some(path)) => s.export_png_to(target, path),
            Ok(None) => {}
            Err(e) => s.error("Export failed", e.to_string()),
        });
    }

    pub fn export_png_to(&mut self, i: usize, path: PathBuf) {
        let res = pngio::export_png(&self.art.images[i])
            .and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string()));
        match res {
            Ok(()) => {
                self.status = format!("Exported {} to {}", LAYOUT[i].name, path.display());
            }
            Err(e) => self.error("Export failed", e),
        }
    }

    // ------------------------------------------------------------ app hooks

    /// The app's name, and the clock project's file once there is one.
    pub fn window_title(&self) -> String {
        match &self.path {
            Some(path) => format!(
                "{TITLE} - {}{}",
                path.display(),
                if self.dirty { " *" } else { "" }
            ),
            None => TITLE.to_string(),
        }
    }
}

/// Runs at the start of each frame and again after handlers: keeps the window title in step.
pub fn poll(s: &mut Editor, now: f64, tx: &mut Tx) -> bool {
    let title = s.window_title();
    if title != s.title {
        tx.set_title(title.clone());
        s.title = title;
    }
    let mut changed = s.take_keyboard_events();
    changed |= s.step_loading();
    changed |= s.step_clock_refresh();
    if s.step_lighting(now) {
        // Ask for the next frame for as long as the preview runs.
        tx.wake_after(std::time::Duration::ZERO);
        changed |= std::mem::take(&mut s.lighting.moved);
    }
    if let Some(loaded) = s.startup.take_loaded() {
        s.session_dirty = true;
        match loaded {
            Ok(()) => s.status = format!("Opened {}", s.startup.name),
            Err(e) => s.error("That file could not be used", e),
        }
        changed = true;
    }
    for i in 0..2 {
        let record = s.keyboard.info.as_ref().map(|info| info.config);
        // The length the GIF starts with, from the page as it stands before the GIF is on it.
        let (fixed, room) = s.images.length_rule(i, record.as_ref());
        let pick = move |frames: usize| fixed.unwrap_or(frames.clamp(1, room));
        if let Some(loaded) = s.images.slots[i].studio.take_loaded(Some(&pick)) {
            s.session_dirty = true;
            match loaded {
                Ok(()) => {
                    s.images.slots[i].empty = false;
                    s.images.outcome = None;
                    s.status = format!("Opened {} for slot {i}", s.images.slots[i].studio.name);
                }
                Err(e) => s.error("That file could not be used", e),
            }
            changed = true;
        }
    }
    // The keyboard says nothing while it erases: the bar moves by the clock.
    let jobs = [
        s.startup.job.as_ref(),
        s.images.job.as_ref().map(|(_, job)| job),
        s.clock_send.job.as_ref(),
    ];
    if jobs.into_iter().flatten().any(|job| job.erasing.is_some()) {
        tx.wake_after(std::time::Duration::from_millis(100));
        changed = true;
    }
    if s.section == Section::TimeSync {
        // The computer's clock on the page ticks.
        let second = local_now().second;
        changed |= std::mem::replace(&mut s.ticked, second) != second;
        tx.wake_after(std::time::Duration::from_millis(200));
    }
    if s.section == Section::Startup {
        let (moved, next) = s.startup.step(now);
        if let Some(next) = next {
            tx.wake_after(next);
        }
        changed |= moved;
    }
    if s.section == Section::Images && s.images.job.is_none() {
        let interval = u32::from(
            s.images
                .interval(s.keyboard.info.as_ref().map(|info| &info.config)),
        );
        for slot in &mut s.images.slots {
            let (moved, next) = slot.studio.step(now, interval, 0);
            if let Some(next) = next {
                tx.wake_after(next);
            }
            changed |= moved;
        }
    }
    if s.session_dirty {
        // Not on every step of a drag: at most once a second.
        if now - s.session_at >= 1.0 {
            s.save_session();
            s.session_at = now;
        } else {
            tx.wake_after(std::time::Duration::from_secs(1));
        }
    }
    if s.quit_when_idle && !s.keyboard_busy() {
        s.quit_when_idle = false;
        tx.close_window();
    }
    changed
}

/// Keys for the clock editor, wherever the focus is while its tab is showing: typing for the
/// text tool, Escape to drop a draft, and the shortcuts.
pub fn on_key(s: &mut Editor, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // The keys being tested must not press this window's buttons or run its shortcuts.
    if s.via.task == Some(ViaTask::Test) {
        return true;
    }
    // Everything else here belongs to the clock editor.
    if s.modal_open() || tx.text_focused() || !s.editor_shown() {
        return false;
    }
    if s.type_text(ev) {
        return true;
    }
    if ev.key == Key::Escape && s.draft != Draft::None {
        s.cancel_draft();
        return true;
    }
    let shift = ev.mods.shift;
    if ev.is_command('z') {
        if shift { s.redo() } else { s.undo() }
    } else if ev.is_command('y') {
        s.redo();
    } else if ev.is_command('s') {
        if shift { s.save_as(tx) } else { s.save(tx) }
    } else if ev.is_command('o') {
        s.request(Pending::Open, tx);
    } else {
        return false;
    }
    true
}

/// The window's close button: ask first when there are unsaved changes.
pub fn on_close_request(s: &mut Editor, _tx: &mut Tx) -> CloseResponse {
    s.finish_draft();
    s.save_session();
    if s.dirty {
        s.pending = Some(Pending::Quit);
        CloseResponse::Defer
    } else if s.keyboard_busy() {
        // Never leave in the middle of a job: it ends its session with the keyboard first.
        if let Some(worker) = &s.usb {
            worker.cancel();
        }
        s.quit_when_idle = true;
        CloseResponse::Defer
    } else {
        CloseResponse::Close
    }
}
