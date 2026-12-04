//! What the Keys and Macros tabs share: one job at a time on the keyboard's VIA interface, the
//! question asked before each, and the window that stays up while one writes.
//!
//! The key map and the macros are read once when the program starts (`loading`). After that
//! nothing is sent on this interface unless the user asked for it there and then. A read starts
//! at once. A write is asked about first: the question lists what will change, and when a change
//! has a consequence worth stopping for, it is named and must be ticked.

use crate::app::Editor;
use crate::startup::note;
use crate::ui::rgb8;
use gmk87_assets::usb::via::{Dialect, Firmware, ViaError, ViaProgress};
use gmk87_assets::usb::{ViaEvent, ViaJob};
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Dialog, Kit, Progress};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    ReadKeys,
    WriteKeys,
    ReadMacros,
    WriteMacros,
    /// The key tester: runs until it is stopped.
    Test,
}

impl Task {
    pub fn writes(self) -> bool {
        matches!(self, Task::WriteKeys | Task::WriteMacros)
    }
}

#[derive(Default)]
pub struct Via {
    /// The job that is with the keyboard.
    pub task: Option<Task>,
    /// How far it is, in exchanges with the keyboard.
    pub steps: Option<(u32, u32)>,
    pub stopping: bool,
    /// The firmware and VIA mode the last job found.
    pub dialect: Option<Dialect>,
    /// The job the user is being asked about.
    pub asking: Option<Task>,
    /// The tick under the question of a write that has consequences.
    pub accepted: bool,
}

pub const CLOSE_VIA: &str = "Close the VIA app, and any browser tab with it, first: two programs talking to the keyboard at once get each other's answers.";

/// What a question says: its title, what will happen, lines of detail (the amber ones are
/// consequences the user must have seen), and what its button is called.
pub struct Question {
    pub title: String,
    pub words: String,
    pub lines: Vec<(String, bool)>,
    pub confirm: &'static str,
}

impl Question {
    /// It names a consequence: the write waits for a tick as well.
    pub fn warns(&self) -> bool {
        self.lines.iter().any(|(_, warns)| *warns)
    }
}

/// What is asked before a write.
fn question(s: &Editor, task: Task) -> Option<Question> {
    match task {
        Task::WriteKeys => Some(crate::keys::question(s)),
        Task::WriteMacros => Some(crate::macros::question(s)),
        Task::ReadKeys | Task::ReadMacros | Task::Test => None,
    }
}

impl Editor {
    /// The firmware version: from the VIA interface when a job has run, else from the USB
    /// device list.
    pub fn firmware(&self) -> Firmware {
        let listed = || {
            self.keyboard
                .info
                .as_ref()
                .and_then(|info| info.usb.as_ref())
                .map(|usb| Firmware::from_bcd(usb.firmware_version))
        };
        self.via
            .dialect
            .map(|d| d.firmware)
            .or_else(listed)
            .unwrap_or(Firmware::V0112)
    }

    /// There is a connection and nothing is using it or being asked about.
    pub fn via_free(&self) -> bool {
        self.via.task.is_none() && self.via.asking.is_none() && self.can_refresh()
    }

    /// Starts a read, or asks before a write.
    pub fn ask_via(&mut self, task: Task) {
        if !self.via_free() {
            return;
        }
        if task.writes() {
            self.via.asking = Some(task);
            self.via.accepted = false;
        } else {
            self.start_via(task);
        }
    }

    /// The user's answer to the question: a write with consequences needs its tick as well.
    pub fn confirm_via(&mut self) {
        let Some(task) = self.via.asking else { return };
        if question(self, task).is_some_and(|q| q.warns()) && !self.via.accepted {
            return;
        }
        self.via.asking = None;
        self.start_via(task);
    }

    fn start_via(&mut self, task: Task) {
        let job = match task {
            Task::ReadKeys => Some(ViaJob::ReadKeymap),
            Task::WriteKeys => self.keys_job(),
            Task::ReadMacros => Some(ViaJob::ReadMacros),
            Task::WriteMacros => self.macros_job(),
            Task::Test => Some(ViaJob::WatchMatrix),
        };
        let Some(job) = job else { return };
        if !self.submit_via(job) {
            return;
        }
        self.via.task = Some(task);
        self.via.steps = None;
        self.via.stopping = false;
        match task {
            Task::ReadKeys | Task::Test => self.keys.failure = None,
            Task::ReadMacros => self.macros.failure = None,
            Task::WriteKeys => self.keys.written = 0,
            Task::WriteMacros => {}
        }
        if task == Task::Test {
            self.keys.begin_test();
        }
        self.status = match task {
            Task::ReadKeys => "Reading the key map…",
            Task::WriteKeys => "Writing the keys…",
            Task::ReadMacros => "Reading the macros…",
            Task::WriteMacros => "Writing the macros…",
            Task::Test => "Testing the keys",
        }
        .into();
    }

    /// Stops the key tester, or a key write before its next key.
    pub fn stop_via(&mut self) {
        if matches!(self.via.task, Some(Task::Test | Task::WriteKeys)) && !self.via.stopping {
            self.cancel_job();
            self.via.stopping = true;
        }
    }

    /// The job ended: the connection is free again.
    fn end_via(&mut self, dialect: Option<Dialect>) -> Option<Task> {
        let task = self.via.task.take();
        self.via.steps = None;
        self.via.stopping = false;
        if let Some(dialect) = dialect {
            self.via.dialect = Some(dialect);
        }
        task
    }

    pub fn via_event(&mut self, event: ViaEvent) {
        match event {
            ViaEvent::Progress(ViaProgress::Steps { done, total }) => {
                self.via.steps = Some((done, total))
            }
            ViaEvent::Progress(ViaProgress::KeyWritten { .. }) => self.keys.written += 1,
            ViaEvent::Keymap {
                dialect,
                keymap,
                written,
            } => {
                self.end_via(Some(dialect));
                self.keys_arrived(*keymap, written);
            }
            ViaEvent::Macros { dialect, macros } => {
                self.end_via(Some(dialect));
                self.macros_arrived(&macros, false);
            }
            ViaEvent::MacrosWritten { dialect, macros } => {
                self.end_via(Some(dialect));
                self.macros_arrived(&macros, true);
            }
            ViaEvent::Matrix(state) => self.keys.tested(state),
            ViaEvent::MatrixEnded => {
                self.end_via(None);
                self.keys.matrix = None;
                self.status = "Key test ended".into();
                // The tab that was opened meanwhile could not read the keyboard: it does now.
                if self.section.shows_settings() {
                    self.refresh_keyboard();
                }
            }
            ViaEvent::Failed(error) => {
                let task = self.end_via(None);
                self.via_failed(task, error);
            }
            ViaEvent::MacroWritesUsable => {
                self.macros.blocked = false;
                self.status = "The keyboard was plugged in again: macros can be written".into();
            }
        }
    }

    fn via_failed(&mut self, task: Option<Task>, error: ViaError) {
        let words = error.to_string();
        match task {
            Some(Task::ReadKeys) => {
                self.status = "The key map was not read".into();
                self.keys.failure = Some(words);
            }
            Some(Task::Test) => {
                self.status = "The key test stopped".into();
                self.keys.matrix = None;
                self.keys.failure = Some(words);
            }
            Some(Task::WriteKeys) => {
                // What the keyboard holds now is known only as far as the read-backs went.
                self.keys.stale = true;
                let written = self.keys.written;
                let so_far = match written {
                    0 => "No key was written.".to_string(),
                    1 => "1 key was written, read back and matched before that.".to_string(),
                    n => format!("{n} keys were written, read back and matched before that."),
                };
                if error == ViaError::Cancelled {
                    self.status = "Stopped: not all keys were written".into();
                    self.error(
                        "Stopped",
                        format!(
                            "{so_far} The rest were not sent. Read the key map again to go on."
                        ),
                    );
                } else {
                    self.status = "The keys were not all written".into();
                    self.error(
                        "The keys were not all written",
                        format!("{words}\n\n{so_far} Read the key map again to see how it stands."),
                    );
                }
            }
            Some(Task::ReadMacros) => {
                self.status = "The macros were not read".into();
                self.macros.failure = Some(words);
            }
            Some(Task::WriteMacros) => {
                if matches!(
                    error,
                    ViaError::MacroSessionBroken(_) | ViaError::MacroWritesBlocked
                ) {
                    self.macros.blocked = true;
                }
                self.status = "The macros were not written".into();
                self.error("The macros were not written", words);
            }
            None => {}
        }
    }
}

/// The part of the job that is done, for a bar.
fn part(steps: Option<(u32, u32)>) -> Option<f32> {
    steps
        .filter(|(_, total)| *total > 0)
        .map(|(done, total)| done as f32 / total as f32)
}

pub fn dialogs(s: &Editor, k: &Kit, layer: &mut Vec<El>) {
    if let Some(question) = s.via.asking.and_then(|task| question(s, task)) {
        let warns = question.warns();
        let amber = rgb8([255, 176, 96]);
        let mut body = col().w_full().padding(16.0).gap(12.0);
        for (i, (line, warns)) in question.lines.iter().enumerate() {
            let colour = if *warns { amber } else { k.c.text_base };
            body = body.child(
                text(line.clone())
                    .key(format!("via-ask-line-{i}"))
                    .font(k.ty.ui)
                    .color(colour)
                    .w_full()
                    .wrap(),
            );
        }
        if warns {
            body = body.child(
                Checkbox::new(s.via.accepted)
                    .label("I have read that, and want to write")
                    .on_toggle(|s: &mut Editor| s.via.accepted = !s.via.accepted)
                    .build(k)
                    .key("via-ask-accept"),
            );
        }
        let go = Button::new(question.confirm)
            .variant(if warns {
                ButtonVariant::Danger
            } else {
                ButtonVariant::Contrast
            })
            .disabled(warns && !s.via.accepted)
            .on_press(|s: &mut Editor| s.confirm_via())
            .build(k)
            .key("via-ask-go");
        body = body.child(
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(
                    Button::new("Cancel")
                        .on_press(|s: &mut Editor| s.via.asking = None)
                        .build(k)
                        .key("via-ask-cancel"),
                )
                .child(go),
        );
        Dialog::new("via-ask", question.title)
            .open(true)
            .description(question.words)
            .width(560.0)
            .fit()
            .child(body)
            .on_close(|s: &mut Editor| s.via.asking = None)
            .build(k, layer);
    }
    if let Some(task) = s.via.task.filter(|task| task.writes()) {
        let keys = task == Task::WriteKeys;
        let line = match (s.via.steps, keys) {
            (None, _) => "Connecting…".to_string(),
            (Some((done, total)), true) => format!(
                "Step {done} of {total} · {} written and read back",
                s.keys.written
            ),
            (Some((done, total)), false) => format!("Step {done} of {total}"),
        };
        let mut body = col()
            .w_full()
            .padding(16.0)
            .gap(14.0)
            .child(
                text(line.clone())
                    .key("via-job-line")
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .w_full()
                    .wrap(),
            )
            .child(Progress::new(part(s.via.steps)).build(k).label(line))
            .child(note(k, "Do not unplug the keyboard."));
        if keys {
            body = body.child(
                row().w_full().justify_end().child(
                    Button::new(if s.via.stopping {
                        "Stopping…"
                    } else {
                        "Stop"
                    })
                    .disabled(s.via.stopping)
                    .help("Stop before the next key. The keys already written stay written.")
                    .on_press(|s: &mut Editor| s.stop_via())
                    .build(k)
                    .key("via-stop"),
                ),
            );
        } else {
            body = body.child(note(k, "This cannot be stopped: a macro write that is cut short leaves the keyboard unable to take another until it is unplugged and plugged in again."));
        }
        Dialog::new(
            "via-job",
            if keys {
                "Writing the keys"
            } else {
                "Writing the macros"
            },
        )
        .open(true)
        .width(460.0)
        .fit()
        .close_button(false)
        .click_outside(false)
        .child(body)
        .on_close(|_: &mut Editor| {})
        .build(k, layer);
    }
}
