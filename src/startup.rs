//! The Startup tab: a GIF made into the animation the keyboard plays when it starts.
//!
//! The page holds the GIF, the part of its picture that goes on the screen and the frames that
//! are used. Nothing reaches the keyboard until "Send to keyboard" has been confirmed; that
//! erases the old animation, which cannot be read back. "Default animation" opens the one the
//! keyboard came with (`gmk87_assets::defaults`) as if it were a GIF, to send in the same way.

use crate::app::{Editor, Reading};
use crate::studio::{self, Look, Studio, Which};
use gmk87_assets::artwork::{SCREEN_H, SCREEN_W};
use gmk87_assets::clip::{Clip, FRAME_MS, Fill, HOLD_MS};
use gmk87_assets::defaults;
use gmk87_assets::usb::{ConfigRecord, Failure, Progress, STARTUP_FRAMES, Stage};
use rune::{El, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Kit, Spinner};
use std::time::{Duration, Instant};

const PAGE_W: f32 = 1100.0;
/// The screen is drawn at twice its size, and the GIF's own picture in a box as tall.
const LOOK: Look = Look {
    source_box: (540.0, SCREEN_H as f32 * 2.0),
    screen_scale: 2.0,
    thumb: (96.0, 54.0),
    zoom_width: 200.0,
};
const WHICH: Which = Which::Startup;
/// What the animation the keyboard came with is called on the page, in a file's name's place.
pub const DEFAULT_NAME: &str = "Default animation";

/// What the keyboard thread is doing for a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Send,
    Restore,
}

/// A page's job that is with the keyboard now.
#[derive(Debug, PartialEq)]
pub struct Running {
    pub task: Task,
    pub stage: Option<Stage>,
    /// The erase packet is out and not yet answered; how long the erase is expected to take.
    pub erasing: Option<Duration>,
    /// Bytes dealt with, out of how many.
    pub data: Option<(u64, u64)>,
    /// Stop was pressed; the job is winding up.
    pub stopping: bool,
    /// How many bytes the job is expected to send, when the page knows: it sizes the erase's
    /// share of the bar before the first byte is counted.
    pub expect_bytes: u64,
    /// When the erase packet went out, and how long its answer took.
    erase_began: Option<Instant>,
    erase_took: Option<Duration>,
}

/// About how long one byte of data takes: 56 to a packet, a packet every 2.03 ms (measured on
/// the startup upload).
const SECONDS_PER_BYTE: f32 = 0.00203 / 56.0;

impl Running {
    pub fn new(task: Task) -> Running {
        Running {
            task,
            stage: None,
            erasing: None,
            data: None,
            stopping: false,
            expect_bytes: 0,
            erase_began: None,
            erase_took: None,
        }
    }

    /// A job that is expected to send this many bytes after its erase.
    pub fn sending(bytes: usize) -> Running {
        Running {
            expect_bytes: bytes as u64,
            ..Running::new(Task::Send)
        }
    }

    pub fn progress(&mut self, progress: Progress) {
        if self.erasing.is_some() && !matches!(progress, Progress::Erasing { .. }) {
            self.erase_took = self.erase_began.map(|began| began.elapsed());
        }
        match progress {
            Progress::Stage(stage) => (self.stage, self.erasing) = (Some(stage), None),
            Progress::Erasing { expected, .. } => {
                (self.erasing, self.erase_began) = (Some(expected), Some(Instant::now()))
            }
            // The operations announce no stage for their data: the first count is the announcement.
            Progress::Data { done, total } => {
                (self.stage, self.data, self.erasing) =
                    (Some(Stage::Data), Some((done, total)), None);
            }
        }
    }

    /// How far along the erase and the data are together, 0 to 1. The keyboard says nothing
    /// while it erases, so that share is the clock against the time an erase of this size is
    /// expected to take; the data is counted. `None` outside those two.
    pub fn part(&self) -> Option<f32> {
        if let Some(expected) = self.erasing {
            let (expected, bytes) = (
                expected.as_secs_f32().max(0.001),
                self.expect_bytes.max(1) as f32,
            );
            let spent = self
                .erase_began
                .map_or(0.0, |began| began.elapsed().as_secs_f32());
            // Never quite full: only the keyboard's answer ends the erase.
            return Some(spent.min(expected * 0.97) / (expected + bytes * SECONDS_PER_BYTE));
        }
        match (self.stage, self.data) {
            (Some(Stage::Data), Some((done, total))) => {
                let (erase, data) = (
                    self.erase_took.map_or(0.0, |took| took.as_secs_f32()),
                    total.max(1) as f32 * SECONDS_PER_BYTE,
                );
                Some((erase + done as f32 / total.max(1) as f32 * data) / (erase + data))
            }
            _ => None,
        }
    }
}

/// How the last job for this page ended.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Sent {
        at: String,
        warning: Option<String>,
    },
    /// Stopped by the user part-way: the keyboard holds a partly written animation.
    Stopped,
    Failed(Failure),
    Restored {
        at: String,
    },
    RestoreFailed(Failure),
}

pub struct Startup {
    /// The GIF and what is made of it. The page's own fields are reached through it too.
    pub studio: Studio,
    /// The "replace the animation?" question is up.
    pub asking: bool,
    pub job: Option<Running>,
    pub outcome: Option<Outcome>,
    /// The keyboard's settings from before an upload that did not finish: they wait to be put
    /// back.
    pub restore: Option<ConfigRecord>,
}

impl Default for Startup {
    fn default() -> Startup {
        Startup {
            studio: Studio::new(STARTUP_FRAMES, Fill::default()),
            asking: false,
            job: None,
            outcome: None,
            restore: None,
        }
    }
}

impl std::ops::Deref for Startup {
    type Target = Studio;
    fn deref(&self) -> &Studio {
        &self.studio
    }
}

impl std::ops::DerefMut for Startup {
    fn deref_mut(&mut self) -> &mut Studio {
        &mut self.studio
    }
}

impl Startup {
    /// Takes in a GIF that has been read; see [`Studio::take_loaded`].
    pub fn take_loaded(&mut self) -> Option<Result<(), String>> {
        let loaded = self.studio.take_loaded(None)?;
        if loaded.is_ok() {
            self.outcome = None;
        }
        Some(loaded)
    }

    /// Puts a decoded GIF on the page at once.
    pub fn show_clip(&mut self, name: &str, clip: Clip) {
        self.outcome = None;
        self.studio.show_clip(name, clip, None);
    }

    /// Puts the animation the keyboard came with on the page: each of its frames is one of the
    /// keyboard's, as it is.
    pub fn show_default(&mut self) -> Result<(), String> {
        self.show_clip(DEFAULT_NAME, defaults::startup()?);
        Ok(())
    }

    /// Plays on to the frame clock `now`, at the keyboard's pace, round and round. Returns
    /// whether the picture changed and how long until it changes next.
    pub fn step(&mut self, now: f64) -> (bool, Option<Duration>) {
        if self.job.is_some() {
            return (false, None);
        }
        self.studio.step(now, FRAME_MS, HOLD_MS)
    }

    pub fn started(&mut self, task: Task) {
        self.asking = false;
        self.outcome = None;
        self.job = Some(match task {
            Task::Send => Running::sending(STARTUP_FRAMES * gmk87_assets::usb::FRAME_BYTES),
            Task::Restore => Running::new(task),
        });
    }

    pub fn progress(&mut self, progress: Progress) {
        if let Some(job) = &mut self.job {
            job.progress(progress);
        }
    }
}

// --------------------------------------------------------------------- view

pub const CLICK_HINT: &str = "Click a frame to choose it or drop it. Shift-click takes the whole run from the frame clicked before.";

pub fn panel(k: &Kit) -> El {
    col()
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .radius(10.0)
        .fill(k.c.surface_raised_base)
}

pub fn heading(k: &Kit, title: &str) -> El {
    text(title.to_string())
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
}

pub fn note(k: &Kit, words: impl Into<String>) -> El {
    text(words.into())
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .w_full()
        .wrap()
}

fn source_card(st: &Studio, clip: &Clip, k: &Kit) -> El {
    panel(k)
        .key("startup-source-card")
        .child(heading(k, "From the GIF"))
        .child(studio::source(st, clip, WHICH, &LOOK, k))
        .child(studio::fit_controls(st, WHICH, &LOOK, k))
        .child(note(k, studio::fit_hint(st)))
}

/// Where the playback is, in words.
pub fn position(st: &Studio) -> String {
    studio::position(st).replace("is not used", "is not in the animation")
}

fn screen_card(st: &Studio, k: &Kit) -> El {
    let seconds = (STARTUP_FRAMES as u32 * FRAME_MS + HOLD_MS) as f32 / 1000.0;
    panel(k)
        .key("startup-screen-card")
        .w(LOOK.screen().0 + 32.0)
        .child(heading(k, "On the keyboard"))
        .child(studio::screen(st, WHICH, &LOOK))
        .child(row().w_full().gap(16.0).items_center().child(studio::play(st, WHICH, k)).child(studio::scrub(st, WHICH, 220.0, k)))
        .child(text(position(st)).key("startup-position").font(k.ty.ui).color(k.c.text_base))
        .child(note(
            k,
            format!(
                "The keyboard shows each of its {STARTUP_FRAMES} frames for about {:.2} seconds and holds the last for a second: about {seconds:.0} seconds in all, once.",
                FRAME_MS as f32 / 1000.0
            ),
        ))
}

/// How the chosen frames meet the keyboard's fixed number, in words.
pub fn tally(st: &Studio) -> String {
    let (chosen, all) = (st.chosen.iter().filter(|c| **c).count(), st.chosen.len());
    match chosen {
        0 => "None chosen. Click frames to choose them.".into(),
        n if n < STARTUP_FRAMES => format!(
            "{n} of {all} chosen. The keyboard plays {STARTUP_FRAMES}, so these are laid over them:"
        ),
        n if n == STARTUP_FRAMES => {
            format!("{n} of {all} chosen: one for each of the keyboard's frames.")
        }
        n => format!(
            "{n} of {all} chosen. The keyboard plays {STARTUP_FRAMES}: evenly spaced ones are used, and the rest (dimmed) are left out."
        ),
    }
}

fn frames_card(st: &Studio, clip: &Clip, k: &Kit) -> El {
    let mut summary = row().grow(1.0).min_w(0.0).gap(12.0).items_center().child(
        text(tally(st))
            .key("startup-tally")
            .font(k.ty.ui)
            .color(k.c.text_base),
    );
    if let Some(fill) = studio::fill_control(st, WHICH, k) {
        summary = summary.child(fill);
    }
    let mut top = row().w_full().gap(8.0).items_center().child(summary);
    for button in studio::pick_buttons(WHICH, k) {
        top = top.child(button);
    }
    let mut card = panel(k)
        .key("startup-frames-card")
        .child(heading(k, "Frames"))
        .child(top)
        .child(studio::strip(st, clip, WHICH, &LOOK, k))
        .child(note(k, CLICK_HINT));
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

/// Where the page stands, in a line.
pub fn standing(s: &Editor) -> String {
    let st = &s.startup;
    if let Some(name) = st.loading() {
        return format!("Reading {name}…");
    }
    let Some(clip) = &st.clip else {
        return "Make the animation the keyboard plays when it starts from a GIF.".into();
    };
    let about = format!(
        "{}: {} × {}, {} frames, {:.1} s",
        st.name,
        clip.size.0,
        clip.size.1,
        clip.frames.len() + clip.left_out,
        clip.duration_ms() as f32 / 1000.0
    );
    match (&s.keyboard.info, &s.keyboard.reading) {
        (Some(_), _) | (None, Reading::Busy) => format!("{about}."),
        _ => format!(
            "{about}. No keyboard connected: the animation can be prepared here, but not sent."
        ),
    }
}

fn header(s: &Editor, k: &Kit) -> El {
    let title = TextStyle {
        size: 22.0,
        line_height: 0.0,
        ..k.ty.body_medium
    };
    let open = Button::new(if s.startup.clip.is_some() {
        "Open another GIF…"
    } else {
        "Open GIF…"
    })
    .disabled(s.startup.job.is_some())
    .on_press_tx(|s: &mut Editor, tx| s.open_gif(WHICH, tx))
    .build(k)
    .key("startup-open");
    let default = Button::new("Default animation")
        .disabled(s.startup.job.is_some())
        .help("Open the animation the keyboard came with, to send again.")
        .on_press(|s: &mut Editor| s.open_default_startup())
        .build(k)
        .key("startup-default");
    let send = Button::new("Send to keyboard")
        .variant(ButtonVariant::Contrast)
        .disabled(!s.can_send_startup())
        .help("Erase the keyboard's startup animation and write these frames in its place. You are asked first.")
        .on_press(|s: &mut Editor| s.startup.asking = s.can_send_startup())
        .build(k)
        .key("startup-send");
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text("Startup animation").font(title).color(k.c.text_base))
                .child(
                    text(standing(s))
                        .key("startup-standing")
                        .font(k.ty.ui)
                        .color(k.c.text_muted),
                ),
        )
        .child(default)
        .child(open)
        .child(send)
}

/// The settings that wait to be put back, with the button that does it.
pub fn restore_panel(s: &Editor, k: &Kit) -> El {
    let put_back = Button::new("Put the settings back")
        .variant(ButtonVariant::Contrast)
        .disabled(!s.can_refresh() || s.startup.job.is_some())
        .help("Write the settings the keyboard had before the upload, from the backup. Its clock is set to the time now.")
        .on_press(|s: &mut Editor| s.restore_settings())
        .build(k)
        .key("startup-restore");
    panel(k)
        .key("startup-restore-panel")
        .child(heading(k, "The keyboard's settings are waiting to be put back"))
        .child(note(
            k,
            "An upload did not finish. For it the keyboard was told that image slots are empty which are not, \
             so it cannot show them until its settings are put back; the images themselves are still there. \
             Unplug the keyboard, plug it in again, then put the settings back.",
        ))
        .child(row().child(put_back))
}

fn outcome_panel(k: &Kit, outcome: &Outcome) -> El {
    let (title, lines): (&str, Vec<String>) = match outcome {
        Outcome::Sent { at, warning } => (
            "Sent to the keyboard",
            [
                Some(format!("Finished at {at}. Unplug the keyboard and plug it in again to see it play.")),
                Some("The keyboard acknowledged every packet. What it stored cannot be read back, so it was not checked.".into()),
                warning.clone(),
            ]
            .into_iter()
            .flatten()
            .collect(),
        ),
        Outcome::Stopped => (
            "Stopped part-way",
            vec![
                "The keyboard's old animation is erased and the new one is only partly there: what is missing shows as white. \
                 Its settings were put back. Send the animation again when you are ready."
                    .into(),
            ],
        ),
        Outcome::Failed(failure) => ("The animation was not sent", vec![failure.to_string()]),
        Outcome::Restored { at } => ("Settings put back", vec![format!("The keyboard has the settings from the backup again, as of {at}.")]),
        Outcome::RestoreFailed(failure) => ("The settings were not put back", vec![failure.to_string()]),
    };
    let mut card = panel(k).key("startup-outcome").child(heading(k, title));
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

fn welcome(s: &Editor, k: &Kit) -> El {
    let mut card = panel(k).key("startup-welcome").items_center().padding(40.0);
    if let Some(name) = s.startup.loading() {
        return card.child(Spinner::new().build(k)).child(
            text(format!("Reading {name}…"))
                .font(k.ty.ui)
                .color(k.c.text_base),
        );
    }
    card = card.child(text("No GIF is open").font(k.ty.ui_medium).color(k.c.text_base)).child(
        text(format!(
            "When it starts, the keyboard plays {STARTUP_FRAMES} frames on its {SCREEN_W} × {SCREEN_H} screen. Open a GIF or drop one here (a PNG gives a still picture), choose the part of its picture that shows and the frames to use, then send it to the keyboard."
        ))
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .max_w(520.0)
        .wrap(),
    );
    card
}

pub fn page(s: &Editor, k: &Kit) -> El {
    let st = &s.startup;
    let mut body = col().w_full().max_w(PAGE_W).gap(14.0).child(header(s, k));
    if st.restore.is_some() {
        body = body.child(restore_panel(s, k));
    }
    if let Some(outcome) = &st.outcome {
        body = body.child(outcome_panel(k, outcome));
    }
    body = match &st.clip {
        Some(clip) => body
            .child(
                row()
                    .w_full()
                    .gap(16.0)
                    .items_start()
                    .child(
                        el().grow(1.0)
                            .min_w(0.0)
                            .child(source_card(&st.studio, clip, k)),
                    )
                    .child(screen_card(&st.studio, k)),
            )
            .child(frames_card(&st.studio, clip, k)),
        None => body.child(welcome(s, k)),
    };
    // (The tab takes the outer element's key for its own.)
    let page = col()
        .key("startup-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(22.0)
        .pb(0.0)
        .items_center()
        .scroll(rune::ScrollSpec::default())
        .on_drop_files(|s: &mut Editor, files, _| {
            s.drop_files(crate::studio::Which::Startup, files)
        })
        .accepts_extensions(&crate::studio::KINDS)
        .child(body)
        .child(crate::ui::scroll_end(22.0));
    col().grow(1.0).h_full().min_w(0.0).min_h(0.0).child(page)
}

// ------------------------------------------------------------------ dialogs

/// What the job is doing, in a line, and how far along it is (0 to 1) when that is known.
pub fn job_line(job: &Running) -> (String, Option<f32>) {
    job_line_with(job, |about| {
        format!(
            "Erasing the old animation. The keyboard does not react for about {:.0} seconds.",
            about.as_secs_f32()
        )
    })
}

/// [`job_line`] with a page's own words for the erase, given how long it is expected to take.
pub fn job_line_with(job: &Running, erasing: impl Fn(Duration) -> String) -> (String, Option<f32>) {
    if job.stopping {
        return (
            "Stopping: ending the session and putting the settings back…".into(),
            None,
        );
    }
    if let Some(about) = job.erasing {
        return (erasing(about), job.part());
    }
    match (job.stage, job.part()) {
        // One number for the bar and the words: the erase and the data together.
        (Some(Stage::Data), Some(part)) => (
            format!("Sending the frames: {:.0}%", part * 100.0),
            Some(part),
        ),
        (Some(stage), _) => {
            let words = stage.to_string();
            let mut letters = words.chars();
            let first = letters
                .next()
                .map(|c| c.to_uppercase().collect::<String>())
                .unwrap_or_default();
            (format!("{first}{}…", letters.as_str()), None)
        }
        (None, _) => ("Connecting to the keyboard…".into(), None),
    }
}

/// Stopping is possible between data packets only, which is when the bar moves.
pub fn can_stop(job: &Running) -> bool {
    job.task == Task::Send
        && !job.stopping
        && job.erasing.is_none()
        && job.stage == Some(Stage::Data)
}

/// A job window's Stop button: its help, and what it does.
pub type Stop<'a> = Option<(&'a str, fn(&mut Editor))>;

/// The window that stays up while a job is with the keyboard: what it is doing, a bar, and Stop
/// when the job can be stopped (`stop` is its help and what it does).
pub fn job_window(
    k: &Kit,
    layer: &mut Vec<El>,
    key: &'static str,
    title: &str,
    job: &Running,
    (line, part): (String, Option<f32>),
    stop: Stop,
) {
    let mut body = col()
        .w_full()
        .padding(16.0)
        .gap(14.0)
        .child(
            text(line.clone())
                .key(format!("{key}-line"))
                .font(k.ty.ui)
                .color(k.c.text_base)
                .w_full()
                .wrap(),
        )
        .child(rune_kit::Progress::new(part).build(k).label(line))
        .child(note(k, "Do not unplug the keyboard."));
    if let Some((help, stop)) = stop {
        body = body.child(
            row().w_full().justify_end().child(
                Button::new(if job.stopping { "Stopping…" } else { "Stop" })
                    .disabled(!can_stop(job))
                    .help(help)
                    .on_press(stop)
                    .build(k)
                    .key(format!("{}-stop", key.trim_end_matches("-job"))),
            ),
        );
    }
    Dialog::new(key, title)
        .open(true)
        .width(460.0)
        .fit()
        .close_button(false)
        .click_outside(false)
        .child(body)
        .on_close(|_: &mut Editor| {})
        .build(k, layer);
}

pub fn dialogs(s: &Editor, k: &Kit, layer: &mut Vec<El>) {
    let st = &s.startup;
    if st.asking {
        let buttons = row()
            .w_full()
            .padding(16.0)
            .justify_end()
            .gap(8.0)
            .child(
                Button::new("Cancel")
                    .on_press(|s: &mut Editor| s.startup.asking = false)
                    .build(k)
                    .key("startup-ask-cancel"),
            )
            .child(
                Button::new("Erase and send")
                    .variant(ButtonVariant::Danger)
                    .on_press(|s: &mut Editor| s.send_startup())
                    .build(k)
                    .key("startup-ask-send"),
            );
        Dialog::new("startup-ask", "Replace the startup animation?")
            .open(true)
            .description(
                "The keyboard's startup animation is erased and these frames are written in its place. The old animation cannot be read back from the keyboard, so this cannot be undone.\n\n\
                 It takes about a minute and a half. For the first 12 seconds or so the keyboard does not react to anything. Do not unplug it until it is done.\n\n\
                 The keyboard's settings are backed up first. Its clock artwork and its images are not touched; its clock is set to the time now.",
            )
            .width(500.0)
            .fit()
            .child(buttons)
            .on_close(|s: &mut Editor| s.startup.asking = false)
            .build(k, layer);
    }
    if let Some(job) = &st.job {
        let sending = job.task == Task::Send;
        let title = if sending {
            "Sending to the keyboard"
        } else {
            "Putting the settings back"
        };
        let stop: Stop = sending.then_some((
            "Stop sending. The keyboard is left with a partly written animation; its settings are put back.",
            |s: &mut Editor| s.stop_startup(),
        ));
        job_window(k, layer, "startup-job", title, job, job_line(job), stop);
    }
}
