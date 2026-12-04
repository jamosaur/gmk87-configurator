//! The Keys tab: what each key and the knob does on each of the four layers, and a key tester.
//!
//! The key map is read from the keyboard when the program starts, and again when the user
//! asks. Changes are kept here until they
//! are written, and only the keys that differ are written.

use crate::app::Editor;
use crate::startup::{heading, note, panel};
use crate::ui::rgb8;
use crate::via::{CLOSE_VIA, Question, Task};
use gmk87_assets::lights::{self, BOARD_H, BOARD_W};
use gmk87_assets::usb::via::keycode::choices;
use gmk87_assets::usb::via::keymap::matrix_of_light;
use gmk87_assets::usb::via::{
    Firmware, KeyAddr, KeyChange, Keycode, Keymap, MatrixState, Risk, Turn, backup,
};
use gmk87_assets::usb::{Confirmed, ViaJob};
use rune::{Color, El, FileDialogOptions, TextStyle, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, SegmentedControl};
use std::path::PathBuf;

const UNIT: f32 = 42.0;
const GAP: f32 = 2.5;
const CASE: f32 = 14.0;
const CASE_COLOUR: [u8; 3] = [14, 15, 17];
const CAP_COLOUR: [u8; 3] = [38, 40, 45];
const EDGE_COLOUR: [u8; 3] = [58, 61, 68];
const DIM: [u8; 3] = [120, 123, 130];
const LEGEND: [u8; 3] = [214, 216, 222];
const CHOSEN: [u8; 3] = [86, 156, 255];
const EDITED: [u8; 3] = [255, 176, 96];
const DOWN: [u8; 3] = [92, 200, 140];

const LAYER_NAMES: [&str; 4] = ["Layer 0", "Layer 1 (Fn held)", "Layer 2", "Layer 3"];
/// The knob's three places in the key map, with what the user does there.
const KNOB: [(u8, u8, &str); 3] = [(7, 0, "Turn left"), (0, 14, "Press"), (7, 1, "Turn right")];
/// The changes a list names before it says how many more there are.
const LISTED: usize = 8;

#[derive(Default)]
pub struct Keys {
    /// The key map as the keyboard last gave it.
    pub map: Option<Keymap>,
    /// A write ended badly: the map is read again before anything more is written.
    pub stale: bool,
    /// What the user changed and has not written yet.
    pub edits: Vec<(KeyAddr, Keycode)>,
    pub layer: u8,
    /// The chosen key's row and column.
    pub selected: Option<(u8, u8)>,
    /// Which group of codes the picker shows.
    pub group: usize,
    /// Keys written and read back by the write that is running, or by the last one.
    pub written: usize,
    /// Why the last read or key test failed.
    pub failure: Option<String>,
    /// The key tester: what is down now, what has been down, and the knob's steps each way.
    pub matrix: Option<MatrixState>,
    pub seen: Vec<(u8, u8)>,
    pub turns: [u32; 2],
}

impl Keys {
    /// What the key will do once the changes are written.
    pub fn code(&self, at: KeyAddr) -> Option<Keycode> {
        self.edits
            .iter()
            .find(|(edited, _)| *edited == at)
            .map(|(_, code)| *code)
            .or_else(|| self.map.as_ref().map(|map| map.get(at)))
    }

    pub fn edited(&self, at: KeyAddr) -> bool {
        self.edits.iter().any(|(edited, _)| *edited == at)
    }

    /// The key map with the changes in it.
    pub fn pending(&self) -> Option<Keymap> {
        let mut map = self.map.clone()?;
        for (at, code) in &self.edits {
            map.set(*at, *code);
        }
        Some(map)
    }

    /// The keys that differ, in the order of the key map: where, what is there, what it becomes.
    pub fn changes(&self) -> Vec<(KeyAddr, Keycode, Keycode)> {
        match (&self.map, self.pending()) {
            (Some(map), Some(pending)) => map.diff(&pending),
            _ => Vec::new(),
        }
    }

    /// Sets what a key will do. A code that says the same as the keyboard's is no change.
    pub fn set(&mut self, at: KeyAddr, code: Keycode, firmware: Firmware) {
        let Some(map) = &self.map else { return };
        self.edits.retain(|(edited, _)| *edited != at);
        if map.get(at).canonical(firmware) != code.canonical(firmware) {
            self.edits.push((at, code));
        }
    }

    pub fn begin_test(&mut self) {
        self.matrix = None;
        self.seen.clear();
        self.turns = [0, 0];
    }

    pub fn tested(&mut self, state: MatrixState) {
        for at in state.pressed() {
            if !self.seen.contains(&at) {
                self.seen.push(at);
            }
        }
        match state.knob() {
            Some(Turn::Anticlockwise) => self.turns[0] += 1,
            Some(Turn::Clockwise) => self.turns[1] += 1,
            None => {}
        }
        self.matrix = Some(state);
    }
}

/// Whether a matrix position is one of the 85 keys or the knob.
fn on_the_board(row: u8, col: u8) -> bool {
    KNOB.iter().any(|(r, c, _)| (*r, *c) == (row, col))
        || lights::keys()
            .iter()
            .any(|key| matrix_of_light(key.led) == Some((row, col)))
}

/// What a position is called: the key that sits there from the factory, or the knob.
pub fn place(at: KeyAddr, firmware: Firmware) -> String {
    match (at.row(), at.col()) {
        (7, 0) => "Knob, turned left".into(),
        (7, 1) => "Knob, turned right".into(),
        (0, 14) => "Knob, pressed".into(),
        (row, col) if on_the_board(row, col) => {
            let factory = Keymap::factory().get(KeyAddr::new(0, row, col).expect("in range"));
            format!("{} key", factory.label(firmware))
        }
        (row, col) => format!("Row {row}, column {col}"),
    }
}

/// A code, as the lists name it.
fn named(code: Keycode, firmware: Firmware) -> String {
    format!("{} ({:04X})", code.label(firmware), code.0)
}

impl Editor {
    pub fn select_key(&mut self, row: u8, col: u8) {
        if self.keys.map.is_some() && self.via.task.is_none() {
            self.keys.selected = if self.keys.selected == Some((row, col)) {
                None
            } else {
                Some((row, col))
            };
        }
    }

    fn selected_addr(&self) -> Option<KeyAddr> {
        let (row, col) = self.keys.selected?;
        KeyAddr::new(self.keys.layer, row, col)
            .ok()
            .filter(|at| !at.is_slide_switch())
    }

    /// Gives the chosen key a code from the picker.
    pub fn pick_code(&mut self, code: Keycode) {
        let firmware = self.firmware();
        // The picker offers nothing that is refused; this holds for any other caller too.
        if matches!(code.risk(firmware), Risk::Refused(_)) {
            return;
        }
        if let Some(at) = self.selected_addr() {
            self.keys.set(at, code, firmware);
        }
    }

    /// Takes the change off the chosen key.
    pub fn undo_key(&mut self) {
        if let Some(at) = self.selected_addr() {
            self.keys.edits.retain(|(edited, _)| *edited != at);
        }
    }

    pub fn discard_keys(&mut self) {
        self.keys.edits.clear();
    }

    /// There are changes, the map they were made on is the keyboard's, and the connection is free.
    pub fn can_write_keys(&self) -> bool {
        !self.keys.stale && !self.keys.changes().is_empty() && self.via_free()
    }

    /// The write the user confirmed: every change, with the confirmations its question named.
    pub fn keys_job(&mut self) -> Option<ViaJob> {
        let firmware = self.firmware();
        let (map, pending) = (self.keys.map.clone()?, self.keys.pending()?);
        let mut changes = Vec::new();
        for (at, _, new) in map.diff(&pending) {
            match new.checked(firmware, Some(Confirmed::by_user())) {
                Ok(code) => changes.push(KeyChange { at, code }),
                Err(e) => {
                    self.error("The keys were not written", e.to_string());
                    return None;
                }
            }
        }
        let no_fn = (map.has_fn(firmware) && !pending.has_fn(firmware)).then(Confirmed::by_user);
        Some(ViaJob::ChangeKeys { changes, no_fn })
    }

    /// A read or a write ended well: `map` is what the keyboard holds, each written key read back.
    pub fn keys_arrived(&mut self, map: Keymap, written: bool) {
        let firmware = self.firmware();
        self.keys.stale = false;
        self.keys.failure = None;
        // Changes that are on the keyboard now are changes no longer.
        self.keys
            .edits
            .retain(|(at, code)| map.get(*at).canonical(firmware) != code.canonical(firmware));
        self.keys.map = Some(map);
        if written {
            let count = self.keys.written;
            let keys = if count == 1 {
                "1 key was".to_string()
            } else {
                format!("{count} keys were")
            };
            self.status = format!("{keys} written, read back and matched");
            self.message = Some((
                "Keys written".into(),
                format!(
                    "{keys} written; each was read back from the keyboard and matched. The key map as it was before is saved with the backups, and Restore a backup can put it back."
                ),
            ));
        } else {
            self.status = "Key map read".into();
        }
    }

    /// Asks for a key map backup to restore.
    pub fn restore_keys(&mut self, tx: &mut Tx) {
        if self.keys.map.is_none() {
            return;
        }
        let options = FileDialogOptions {
            title: "Open a key map backup".into(),
            directory: self.backup_dir.clone(),
            ..Default::default()
        }
        .filter("Key map backup", &["json"])
        .filter("All files", &["*"]);
        tx.open_file(options, |s: &mut Editor, result, _| match result {
            Ok(Some(path)) => s.load_keys_backup(path),
            Ok(None) => {}
            Err(e) => s.error("Open failed", e.to_string()),
        });
    }

    /// Makes the changes that would put a backup's key map back. Nothing is written until the
    /// user writes them like any other changes.
    pub fn load_keys_backup(&mut self, path: PathBuf) {
        let firmware = self.firmware();
        let Some(map) = self.keys.map.clone() else {
            return;
        };
        let saved = match backup::load_keymap(&path) {
            Ok(saved) => saved,
            Err(e) => return self.error("Not a key map backup", e),
        };
        if saved.firmware != firmware {
            return self.error(
                "This backup is from another firmware",
                format!("It was read from firmware {} and this keyboard has {firmware}. The two number their key codes differently, so it is not restored.", saved.firmware),
            );
        }
        self.keys.edits.clear();
        let mut skipped = 0;
        for (at, _, code) in map.diff(&saved.keymap) {
            // The slide switch's place is never written, and neither is a blank code.
            if at.is_slide_switch() || matches!(code.risk(firmware), Risk::Refused(_)) {
                skipped += 1;
            } else {
                self.keys.set(at, code, firmware);
            }
        }
        let count = self.keys.edits.len();
        let left_out = if skipped == 0 {
            String::new()
        } else {
            format!(" ({skipped} left out: they are never written)")
        };
        self.status = match count {
            0 => format!("The keyboard already has the key map of {}", saved.read_at),
            1 => format!(
                "1 key differs from the backup of {}{left_out}. Write it to restore.",
                saved.read_at
            ),
            n => format!(
                "{n} keys differ from the backup of {}{left_out}. Write them to restore.",
                saved.read_at
            ),
        };
    }
}

/// The codes among the changes that are asked about, each with its consequence.
fn risks(s: &Editor) -> Vec<(KeyAddr, Keycode, &'static str)> {
    let firmware = s.firmware();
    s.keys
        .changes()
        .into_iter()
        .filter_map(|(at, _, new)| match new.risk(firmware) {
            Risk::NeedsConfirmation(why) => Some((at, new, why)),
            _ => None,
        })
        .collect()
}

/// The changes would take the last Fn key off the base layer.
fn loses_fn(s: &Editor) -> bool {
    let firmware = s.firmware();
    match (&s.keys.map, s.keys.pending()) {
        (Some(map), Some(pending)) => map.has_fn(firmware) && !pending.has_fn(firmware),
        _ => false,
    }
}

fn change_line(at: KeyAddr, old: Keycode, new: Keycode, firmware: Firmware) -> String {
    format!(
        "Layer {} · {}: {} → {}",
        at.layer(),
        place(at, firmware),
        named(old, firmware),
        named(new, firmware)
    )
}

/// What is asked before the keys are written.
pub fn question(s: &Editor) -> Question {
    let firmware = s.firmware();
    let changes = s.keys.changes();
    let count = changes.len();
    let mut lines: Vec<(String, bool)> = changes
        .iter()
        .take(LISTED)
        .map(|(at, old, new)| (change_line(*at, *old, *new, firmware), false))
        .collect();
    if count > LISTED {
        lines.push((format!("…and {} more.", count - LISTED), false));
    }
    for (at, code, why) in risks(s) {
        lines.push((
            format!(
                "{} on layer {}, code {:04X}: {why}.",
                place(at, firmware),
                at.layer(),
                code.0
            ),
            true,
        ));
    }
    if loses_fn(s) {
        lines.push((
            "This leaves the base layer without an Fn key. Layer 1 cannot be reached then, and neither can the keys on it, the keyboard's reset among them.".into(),
            true,
        ));
    }
    lines.push((CLOSE_VIA.into(), false));
    Question {
        title: if count == 1 { "Write 1 key to the keyboard?".into() } else { format!("Write {count} keys to the keyboard?") },
        words: "The key map is read and saved to a backup file first. Then each key is written and read back, one at a time. The keyboard stores every write at once: the keys work the new way straight away, and stay so when it is unplugged.".into(),
        lines,
        confirm: "Write",
    }
}

// ------------------------------------------------------------------ view

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// One key of the drawing: what it will do on the layer shown, and how it stands.
fn cap(s: &Editor, k: &Kit, (row, col): (u8, u8), printed: &str, width: f32) -> El {
    let firmware = s.firmware();
    let keys = &s.keys;
    let testing = s.via.task == Some(Task::Test);
    let at = KeyAddr::new(keys.layer, row, col).expect("a key of the board");
    let code = keys.code(at);
    let legend = code.map_or_else(|| printed.to_string(), |code| code.short(firmware));
    let (cap, edge, dim, bright) = (rgb8(CAP_COLOUR), rgb8(EDGE_COLOUR), rgb8(DIM), rgb8(LEGEND));
    let down = testing && keys.matrix.as_ref().is_some_and(|m| m.is_down(row, col));
    let seen = testing && keys.seen.contains(&(row, col));
    let chosen = !testing && keys.selected == Some((row, col));
    let edited = !testing && keys.edited(at);
    let (fill, border, ink) = if down {
        (mix(cap, rgb8(DOWN), 0.75), rgb8(DOWN), rgb8([10, 20, 14]))
    } else if seen {
        (
            mix(cap, rgb8(DOWN), 0.22),
            mix(cap, rgb8(DOWN), 0.7),
            bright,
        )
    } else if chosen {
        (mix(cap, rgb8(CHOSEN), 0.35), rgb8(CHOSEN), bright)
    } else if edited {
        (mix(cap, rgb8(EDITED), 0.16), rgb8(EDITED), rgb8(EDITED))
    } else {
        (
            cap,
            edge,
            if code.is_some() || testing {
                bright
            } else {
                dim
            },
        )
    };
    let size = match legend.chars().count() {
        0..=2 => 12.0,
        3..=4 => 10.5,
        5 => 9.5,
        _ => 8.5,
    };
    let name = match code {
        Some(code) => format!("{}: {}", place(at, firmware), code.label(firmware)),
        None => place(at, firmware),
    };
    let mut e = el()
        .key(format!("key-{row}-{col}"))
        .size(width, UNIT - 2.0 * GAP)
        .radius(7.0)
        .fill(fill)
        .border(if chosen || down { 2.0 } else { 1.5 }, border)
        .center()
        .label(name)
        .child(
            text(legend)
                .font(TextStyle { size, ..k.ty.ui })
                .color(ink)
                .a11y_hidden(),
        );
    if keys.map.is_some() && !testing {
        e = e.on_press(move |s: &mut Editor| s.select_key(row, col));
    }
    e
}

fn board(s: &Editor, k: &Kit) -> El {
    let mut board = el()
        .key("keys-board")
        .size(BOARD_W * UNIT + 2.0 * CASE, BOARD_H * UNIT + 2.0 * CASE)
        .radius(16.0)
        .fill(rgb8(CASE_COLOUR));
    for key in lights::keys() {
        let Some(at) = matrix_of_light(key.led) else {
            continue;
        };
        let printed = if key.label.is_empty() {
            "Space"
        } else {
            key.label
        };
        board = board.child(
            cap(s, k, at, printed, key.w * UNIT - 2.0 * GAP)
                .absolute(CASE + key.x * UNIT + GAP, CASE + key.y * UNIT + GAP),
        );
    }
    // The screen and the knob, top right, for the look of the thing: the knob's keys are below.
    let top = CASE + GAP;
    board
        .child(
            el().absolute(CASE + lights::SCREEN_X * UNIT + GAP, top)
                .size(lights::SCREEN_W * UNIT - 2.0 * GAP, UNIT - 2.0 * GAP)
                .radius(4.0)
                .fill(rgb8([4, 4, 6]))
                .border(1.0, rgb8(CAP_COLOUR))
                .a11y_hidden(),
        )
        .child(
            el().absolute(CASE + 17.25 * UNIT + GAP, top)
                .size(UNIT - 2.0 * GAP, UNIT - 2.0 * GAP)
                .radius((UNIT - 2.0 * GAP) / 2.0)
                .fill(rgb8(CAP_COLOUR))
                .border(1.0, rgb8(DIM))
                .a11y_hidden(),
        )
}

/// The knob's three entries of the key map, and during a test how often it has stepped.
fn knob(s: &Editor, k: &Kit) -> El {
    let testing = s.via.task == Some(Task::Test);
    let mut strip = row()
        .key("keys-knob")
        .w_full()
        .gap(14.0)
        .items_center()
        .child(text("Knob").font(k.ty.ui_medium).color(k.c.text_base));
    for (i, (r, c, what)) in KNOB.into_iter().enumerate() {
        let mut words = what.to_string();
        if testing && i != 1 {
            let steps = s.keys.turns[i / 2];
            words = format!("{what}: {steps} step{}", if steps == 1 { "" } else { "s" });
        }
        strip = strip.child(
            row()
                .gap(6.0)
                .items_center()
                .child(
                    text(words)
                        .key(format!("keys-knob-{i}"))
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                )
                .child(cap(s, k, (r, c), "", 62.0)),
        );
    }
    strip
}

/// Where the page stands, in a line.
pub fn standing(s: &Editor) -> String {
    let keys = &s.keys;
    match s.via.task {
        Some(Task::ReadKeys) => return "Reading the key map…".into(),
        Some(Task::WriteKeys) => return "Writing the keys…".into(),
        Some(Task::Test) => {
            let seen = keys
                .seen
                .iter()
                .filter(|(row, col)| !KNOB.iter().any(|(r, c, _)| (r, c) == (row, col)))
                .count();
            return format!(
                "Testing: press each key and turn the knob. {seen} of {} keys seen.",
                lights::KEY_COUNT
            );
        }
        _ => {}
    }
    if keys.map.is_none() {
        return "The key map has not been read from the keyboard yet.".into();
    }
    if keys.stale {
        return "The last write did not finish: read the key map again.".into();
    }
    let about = s.via.dialect.map_or(String::new(), |d| {
        format!("Firmware {}, VIA mode {}. ", d.firmware, d.protocol)
    });
    match keys.changes().len() {
        0 => format!("{about}No changes."),
        1 => format!("{about}1 change not written yet."),
        n => format!("{about}{n} changes not written yet."),
    }
}

fn header(s: &Editor, k: &Kit) -> El {
    let title = TextStyle {
        size: 22.0,
        line_height: 0.0,
        ..k.ty.body_medium
    };
    let testing = s.via.task == Some(Task::Test);
    let read = Button::new(if s.keys.map.is_some() {
        "Read again"
    } else {
        "Read from keyboard"
    })
    .variant(if s.keys.map.is_some() && !s.keys.stale {
        ButtonVariant::Neutral
    } else {
        ButtonVariant::Contrast
    })
    .disabled(!s.via_free())
    .help("Read the key map from the keyboard. Changes that are not written yet are kept.")
    .on_press(|s: &mut Editor| s.ask_via(Task::ReadKeys))
    .build(k)
    .key("keys-read");
    let test = if testing {
        Button::new(if s.via.stopping {
            "Stopping…"
        } else {
            "Stop the test"
        })
        .variant(ButtonVariant::Contrast)
        .disabled(s.via.stopping)
        .on_press(|s: &mut Editor| s.stop_via())
        .build(k)
        .key("keys-test")
    } else {
        Button::new("Test the keys")
            .disabled(!s.via_free())
            .help("Light each key up here as it is pressed, to find one that does not answer.")
            .on_press(|s: &mut Editor| s.ask_via(Task::Test))
            .build(k)
            .key("keys-test")
    };
    let restore = Button::new("Restore a backup…")
        .disabled(s.keys.map.is_none() || s.keys.stale || !s.via_free())
        .help("Open a key map backup and make the changes that put it back. Nothing is written until you write them.")
        .on_press_tx(|s: &mut Editor, tx| s.restore_keys(tx))
        .build(k)
        .key("keys-restore");
    row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text("Keys").font(title).color(k.c.text_base))
                .child(
                    text(standing(s))
                        .key("keys-standing")
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .w_full()
                        .wrap(),
                ),
        )
        .child(restore)
        .child(test)
        .child(read)
}

/// The changes that wait to be written, with the buttons that write or drop them.
fn changes_card(s: &Editor, k: &Kit) -> El {
    let firmware = s.firmware();
    let changes = s.keys.changes();
    let mut card = panel(k)
        .key("keys-changes")
        .child(heading(k, "Changes to write"));
    if changes.is_empty() {
        return card.child(note(k, "None. Choose a key above, then what it should do."));
    }
    for (i, (at, old, new)) in changes.iter().take(LISTED).enumerate() {
        card = card.child(
            text(change_line(*at, *old, *new, firmware))
                .key(format!("keys-change-{i}"))
                .font(k.ty.ui)
                .color(k.c.text_base)
                .w_full()
                .wrap(),
        );
    }
    if changes.len() > LISTED {
        card = card.child(note(k, format!("…and {} more.", changes.len() - LISTED)));
    }
    card.child(
        row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .child(
                Button::new("Discard")
                    .on_press(|s: &mut Editor| s.discard_keys())
                    .build(k)
                    .key("keys-discard"),
            )
            .child(
                Button::new("Write to keyboard…")
                    .variant(ButtonVariant::Contrast)
                    .disabled(!s.can_write_keys())
                    .on_press(|s: &mut Editor| s.ask_via(Task::WriteKeys))
                    .build(k)
                    .key("keys-write"),
            ),
    )
}

/// The chosen key and the codes it can be given.
fn picker(s: &Editor, k: &Kit) -> El {
    let firmware = s.firmware();
    let mut card = panel(k).key("keys-picker");
    if s.via.task == Some(Task::Test) {
        let others: Vec<String> = s
            .keys
            .matrix
            .as_ref()
            .map(|m| m.pressed())
            .unwrap_or_default()
            .into_iter()
            .filter(|(row, col)| !on_the_board(*row, *col))
            .map(|(row, col)| {
                if (row, col) == (6, 14) {
                    "the slide switch".to_string()
                } else {
                    format!("row {row}, column {col}")
                }
            })
            .collect();
        card = card.key("keys-test-card").child(heading(k, "Key test")).child(note(
            k,
            "A key lights up while it is down and stays marked once it has been seen. The knob's steps are counted. The keys still type into whatever program has the keyboard, so keep this window in front: it ignores the keyboard while the test runs. Stop the test with the mouse.",
        ));
        if !others.is_empty() {
            card = card.child(
                text(format!("Also closed: {}.", others.join(", ")))
                    .key("keys-test-others")
                    .font(k.ty.ui)
                    .color(k.c.text_base),
            );
        }
        return card;
    }
    let Some(map) = &s.keys.map else {
        return card
            .child(heading(k, "The key map"))
            .child(note(k, "Read the key map from the keyboard to see and change what each key does. Reading changes nothing on the keyboard."))
            .child(note(k, "The keyboard is reached over its VIA interface, by its cable. Nothing is sent there until you ask."));
    };
    let Some(at) = s.selected_addr() else {
        return card.child(heading(k, "No key chosen")).child(note(k, "Choose a key on the keyboard, or one of the knob's three, to change what it does on this layer."));
    };
    let (now, then) = (map.get(at), s.keys.code(at).unwrap_or(map.get(at)));
    card = card
        .child(heading(
            k,
            &format!("{} · layer {}", place(at, firmware), at.layer()),
        ))
        .child(
            text(format!("On the keyboard: {}", named(now, firmware)))
                .key("keys-selected-now")
                .font(k.ty.ui)
                .color(k.c.text_base)
                .w_full()
                .wrap(),
        );
    if s.keys.edited(at) {
        card = card.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    text(format!("Will become: {}", named(then, firmware)))
                        .key("keys-selected-new")
                        .font(k.ty.ui)
                        .color(rgb8(EDITED))
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                )
                .child(
                    Button::new("Undo")
                        .control_size(ControlSize::Regular)
                        .on_press(|s: &mut Editor| s.undo_key())
                        .build(k)
                        .key("keys-undo"),
                ),
        );
        if let Risk::NeedsConfirmation(why) = then.risk(firmware) {
            card = card.child(
                text(format!("Careful: {why}."))
                    .key("keys-selected-risk")
                    .font(k.ty.ui)
                    .color(rgb8(EDITED))
                    .w_full()
                    .wrap(),
            );
        }
    }
    let groups = choices(firmware);
    let group = s.keys.group.min(groups.len() - 1);
    let mut tabs = row().w_full().flex_wrap().gap(4.0);
    for (i, (name, _)) in groups.iter().enumerate() {
        tabs = tabs.child(
            Button::new(*name)
                .control_size(ControlSize::Regular)
                .variant(if i == group {
                    ButtonVariant::Outline
                } else {
                    ButtonVariant::GhostMuted
                })
                .pressed(i == group)
                .on_press(move |s: &mut Editor| s.keys.group = i)
                .build(k)
                .key(format!("keys-group-{i}")),
        );
    }
    let mut codes = row().w_full().flex_wrap().gap(4.0);
    for code in &groups[group].1 {
        let code = *code;
        let short = code.short(firmware);
        let risky = matches!(code.risk(firmware), Risk::NeedsConfirmation(_));
        let is_set = then.canonical(firmware) == code;
        codes = codes.child(
            Button::new(if short.is_empty() {
                "Nothing".to_string()
            } else {
                short
            })
            .control_size(ControlSize::Regular)
            .variant(if is_set {
                ButtonVariant::Contrast
            } else if risky {
                ButtonVariant::Warning
            } else {
                ButtonVariant::Neutral
            })
            .pressed(is_set)
            .help(code.label(firmware))
            .on_press(move |s: &mut Editor| s.pick_code(code))
            .build(k)
            .key(format!("keys-code-{:04X}", code.0)),
        );
    }
    card.child(tabs).child(codes)
}

pub fn page(s: &Editor, k: &Kit) -> El {
    let testing = s.via.task == Some(Task::Test);
    let layers = SegmentedControl::new(&LAYER_NAMES, Some(usize::from(s.keys.layer)))
        .label("The layer shown")
        .fit()
        .on_pick(|s: &mut Editor, i, _| s.keys.layer = i as u8)
        .build(k)
        .key("keys-layer");
    let board_w = BOARD_W * UNIT + 2.0 * CASE;
    let mut left = col()
        .w(board_w)
        .gap(14.0)
        .child(row().w_full().items_center().child(layers))
        .child(board(s, k))
        .child(knob(s, k));
    if let Some(failure) = &s.keys.failure {
        left = left.child(
            panel(k)
                .key("keys-failure")
                .child(heading(k, "The keyboard did not answer as expected"))
                .child(
                    text(failure.clone())
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .w_full()
                        .wrap(),
                )
                .child(note(k, CLOSE_VIA)),
        );
    }
    if testing {
        // The picker's place holds the test's card.
    } else if let Some(map) = &s.keys.map {
        left = left.child(changes_card(s, k));
        let firmware = s.firmware();
        let mut notes: Vec<String> = map.oddities(firmware);
        if s.via.dialect.is_some_and(|d| d.needs_repair()) {
            notes
                .push("The keyboard's VIA mode byte holds a value its firmware never sets.".into());
        }
        if !notes.is_empty() {
            let mut card = panel(k)
                .key("keys-oddities")
                .child(heading(k, "Not as it left the factory"));
            for line in notes {
                card = card.child(note(k, line));
            }
            left = left.child(card);
        }
    }
    let right = col().grow(1.0).min_w(300.0).gap(14.0).child(picker(s, k)).child(note(
        k,
        "Layer 1 is the layer the Fn key holds. Layers 2 and 3 copy layer 0 at the factory and are reached only by layer keys. The slide switch is part of the key map too and is never changed here.",
    ));
    let body = col().w_full().gap(16.0).child(header(s, k)).child(
        row()
            .w_full()
            .gap(18.0)
            .items_start()
            .child(left)
            .child(right),
    );
    col().grow(1.0).h_full().min_w(0.0).min_h(0.0).child(
        col()
            .key("keys-page")
            .w_full()
            .h_full()
            .padding(22.0)
            .pb(0.0)
            .scroll(rune::ScrollSpec::default())
            .child(body)
            .child(crate::ui::scroll_end(22.0)),
    )
}
