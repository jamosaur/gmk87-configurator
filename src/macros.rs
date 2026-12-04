//! The Macros tab: the keyboard's 16 macros, each as a line of text.
//!
//! What a macro's bytes mean is read from the firmware's macro player.

use crate::app::Editor;
use crate::startup::{heading, note, panel};
use crate::ui::rgb8;
use crate::via::{CLOSE_VIA, Question, Task};
use gmk87_assets::usb::via::macros as codec;
use gmk87_assets::usb::via::{MACRO_BYTES, MACRO_COUNT, MacroBuffer};
use gmk87_assets::usb::{Confirmed, ViaJob};
use rune::{El, TextEdit, TextStyle, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Progress, TextInput};

const LIST_W: f32 = 836.0;
const HELP_W: f32 = 400.0;
const INPUT_W: f32 = 640.0;
const WARN: [u8; 3] = [255, 176, 96];

pub struct Macros {
    /// The macros as the keyboard last gave them, or took them.
    pub stored: Option<MacroBuffer>,
    /// One line of text for each macro.
    pub edits: Vec<TextEdit>,
    /// A macro write was cut short: none is started until the keyboard has been replugged.
    pub blocked: bool,
    /// Why the last read failed.
    pub failure: Option<String>,
}

impl Default for Macros {
    fn default() -> Self {
        Macros {
            stored: None,
            edits: vec![TextEdit::default(); MACRO_COUNT],
            blocked: false,
            failure: None,
        }
    }
}

impl Macros {
    /// Each macro's bytes, or why its text is not a macro.
    pub fn bytes(&self) -> Vec<Result<Vec<u8>, String>> {
        self.edits
            .iter()
            .map(|edit| codec::parse(&edit.text).and_then(|steps| codec::encode(&steps)))
            .collect()
    }

    /// Bytes of the 512 the macros take, each with the 00 that ends it. `None` when a text is
    /// not a macro.
    pub fn used(&self) -> Option<usize> {
        let bytes: Result<Vec<Vec<u8>>, String> = self.bytes().into_iter().collect();
        bytes.ok().map(|macros| MacroBuffer::used(&macros))
    }

    /// The buffer to write, or why there is none.
    pub fn image(&self) -> Result<MacroBuffer, String> {
        let mut macros = Vec::new();
        for (i, bytes) in self.bytes().into_iter().enumerate() {
            macros.push(bytes.map_err(|e| format!("Macro {i}: {e}"))?);
        }
        MacroBuffer::from_macros(&macros)
            .and_then(MacroBuffer::writable)
            .map_err(|e| e.to_string())
    }

    /// The page holds something other than the keyboard does.
    pub fn changed(&self) -> bool {
        match (&self.stored, self.image()) {
            (Some(stored), Ok(image)) => *stored != image,
            (Some(_), Err(_)) => true,
            (None, _) => false,
        }
    }

    /// Puts the keyboard's macros on the page.
    fn show(&mut self, buffer: &MacroBuffer) {
        for (edit, bytes) in self.edits.iter_mut().zip(buffer.macros()) {
            *edit = TextEdit::new(codec::to_text(&codec::decode(&bytes)));
        }
    }
}

impl Editor {
    pub fn can_write_macros(&self) -> bool {
        let m = &self.macros;
        m.stored.is_some() && !m.blocked && m.changed() && m.image().is_ok() && self.via_free()
    }

    /// The write the user confirmed.
    pub fn macros_job(&mut self) -> Option<ViaJob> {
        match self.macros.image() {
            Ok(image) => Some(ViaJob::WriteMacros(Box::new(image), Confirmed::by_user())),
            Err(e) => {
                self.error("The macros were not written", e);
                None
            }
        }
    }

    /// A read ended well, or a write did: then the macros were read back and matched.
    pub fn macros_arrived(&mut self, buffer: &MacroBuffer, written: bool) {
        self.macros.failure = None;
        self.macros.stored = Some(buffer.clone());
        if written {
            self.status = "Macros written, read back and matched".into();
            self.message = Some((
                "Macros written".into(),
                "All 16 macros were written, then read back from the keyboard and matched. The macros as they were before are saved with the backups.".into(),
            ));
        } else {
            self.macros.show(buffer);
            self.status = "Macros read".into();
        }
    }
}

/// What is asked before the macros are written.
pub fn question(s: &Editor) -> Question {
    let mut lines = Vec::new();
    if let Some(used) = s.macros.used() {
        lines.push((
            format!("They take {used} of the keyboard's {MACRO_BYTES} bytes."),
            false,
        ));
    }
    lines.push((
        "Once the write has begun it cannot be stopped. If it is cut short, by a pulled cable or a keyboard that stops answering, the keyboard keeps its old macros and takes no macro write until it has been unplugged and plugged in again.".into(),
        false,
    ));
    lines.push((CLOSE_VIA.into(), false));
    Question {
        title: "Write the macros to the keyboard?".into(),
        words: "All 16 macros are replaced by the ones on this page. The keyboard's macros are read and saved to a backup file first, and after the write they are read back and compared.".into(),
        lines,
        confirm: "Write",
    }
}

/// Where the page stands, in a line.
pub fn standing(s: &Editor) -> String {
    let m = &s.macros;
    match s.via.task {
        Some(Task::ReadMacros) => return "Reading the macros…".into(),
        Some(Task::WriteMacros) => return "Writing the macros…".into(),
        _ => {}
    }
    if m.stored.is_none() {
        return "The macros have not been read from the keyboard yet.".into();
    }
    match m.image() {
        Err(e) => format!("Not ready to write. {e}"),
        Ok(_) if m.changed() => "Changes not written yet.".into(),
        Ok(_) => "The same as on the keyboard.".into(),
    }
}

fn macro_row(s: &Editor, k: &Kit, i: usize, bytes: &Result<Vec<u8>, String>) -> El {
    let warn = rgb8(WARN);
    let read = s.macros.stored.is_some();
    let input = TextInput::new(&s.macros.edits[i])
        .label(format!("Macro {i}"))
        .placeholder(if read { "Empty" } else { "" })
        .text_style(k.ty.mono)
        .width(Some(INPUT_W))
        .invalid(bytes.is_err())
        .read_only(!read || s.via.task.is_some())
        .on_edit(move |s: &mut Editor| &mut s.macros.edits[i])
        .build(k)
        .key(format!("macro-{i}"));
    let size = match bytes {
        Ok(bytes) if bytes.is_empty() => String::new(),
        Ok(bytes) => format!("{} bytes", bytes.len()),
        Err(_) => "–".into(),
    };
    let mut line = col().w_full().gap(4.0).child(
        row()
            .w_full()
            .gap(10.0)
            .items_center()
            .child(
                text(format!("M{i}"))
                    .font(k.ty.mono)
                    .color(k.c.text_muted)
                    .w(34.0),
            )
            .child(input)
            .child(
                text(size)
                    .key(format!("macro-{i}-size"))
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            ),
    );
    let remark = match bytes {
        Err(e) => Some(e.clone()),
        Ok(_) => codec::parse(&s.macros.edits[i].text)
            .ok()
            .map(|steps| codec::warnings(&steps).join(" "))
            .filter(|w| !w.is_empty()),
    };
    if let Some(remark) = remark {
        line = line.child(
            row().w_full().child(el_gap(44.0)).child(
                text(remark)
                    .key(format!("macro-{i}-note"))
                    .font(k.ty.small)
                    .color(warn)
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap(),
            ),
        );
    }
    line
}

/// A line of the help: what to write, and what it does.
fn syntax(k: &Kit, written: &str, does: &str) -> El {
    row()
        .w_full()
        .gap(10.0)
        .child(
            text(written.to_string())
                .font(k.ty.mono)
                .color(k.c.text_base)
                .w(170.0),
        )
        .child(
            text(does.to_string())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
}

fn el_gap(width: f32) -> El {
    rune::el().w(width)
}

pub fn page(s: &Editor, k: &Kit) -> El {
    let title = TextStyle {
        size: 22.0,
        line_height: 0.0,
        ..k.ty.body_medium
    };
    let m = &s.macros;
    let read = Button::new(if m.stored.is_some() { "Read again" } else { "Read from keyboard" })
        .variant(if m.stored.is_some() { ButtonVariant::Neutral } else { ButtonVariant::Contrast })
        .disabled(!s.via_free())
        .help("Read the 16 macros from the keyboard. Changes on this page that are not written are dropped.")
        .on_press(|s: &mut Editor| s.ask_via(Task::ReadMacros))
        .build(k)
        .key("macros-read");
    let write = Button::new("Write to keyboard…")
        .variant(ButtonVariant::Contrast)
        .disabled(!s.can_write_macros())
        .on_press(|s: &mut Editor| s.ask_via(Task::WriteMacros))
        .build(k)
        .key("macros-write");
    let header = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text("Macros").font(title).color(k.c.text_base))
                .child(
                    text(standing(s))
                        .key("macros-standing")
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .w_full()
                        .wrap(),
                ),
        )
        .child(read)
        .child(write);
    let mut body = col().w(LIST_W + 16.0 + HELP_W).gap(14.0).child(header);
    if m.blocked {
        body = body.child(
            panel(k)
                .key("macros-blocked")
                .child(heading(k, "Unplug the keyboard and plug it back in"))
                .child(text("A macro write was cut short. The keyboard kept its old macros, and it takes no macro write until it has restarted. Unplug its cable and plug it in again while this program is running; the Write button comes back by itself.").font(k.ty.ui).color(rgb8(WARN)).w_full().wrap()),
        );
    }
    if let Some(failure) = &m.failure {
        body = body.child(
            panel(k)
                .key("macros-failure")
                .child(heading(k, "The macros were not read"))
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
    let bytes = m.bytes();
    let mut list = panel(k).key("macros-list").gap(8.0);
    if m.stored.is_none() {
        list = list.child(note(k, "Read the macros from the keyboard to see and change them. Reading changes nothing on the keyboard."));
    }
    for (i, macro_bytes) in bytes.iter().enumerate() {
        list = list.child(macro_row(s, k, i, macro_bytes));
    }
    let used = m.used();
    let words = match used {
        Some(used) if used > MACRO_BYTES => format!(
            "{used} of {MACRO_BYTES} bytes: {} too many",
            used - MACRO_BYTES
        ),
        Some(used) => format!("{used} of {MACRO_BYTES} bytes used"),
        None => "A macro above is not written the way a macro is".into(),
    };
    let part = used.map(|used| (used as f32 / MACRO_BYTES as f32).min(1.0));
    list = list.child(
        row()
            .w_full()
            .gap(12.0)
            .items_center()
            .child(
                rune::el()
                    .w(240.0)
                    .child(Progress::new(part).build(k).label(words.clone())),
            )
            .child(text(words).key("macros-used").font(k.ty.ui).color(
                if used.is_some_and(|u| u <= MACRO_BYTES) {
                    k.c.text_muted
                } else {
                    rgb8(WARN)
                },
            )),
    );
    let help = panel(k)
        .key("macros-help")
        .child(heading(k, "How a macro is written"))
        .child(note(k, "Plain text is typed as it stands. Letters, digits and spaces are safe; the firmware probably types nothing for other characters, so press those by key."))
        .child(syntax(k, "{Enter}  {Tab}  {F5}", "press a key and let it go"))
        .child(syntax(k, "{+LeftShift}", "hold a key down"))
        .child(syntax(k, "{-LeftShift}", "let it go again"))
        .child(syntax(k, "{250ms}", "wait"))
        .child(syntax(k, "{{", "a { character"))
        .child(note(k, "A key runs a macro when it has that macro's code: on the Keys tab, choose a key and give it one from the Macros group."));
    body = body.child(
        row()
            .w_full()
            .gap(16.0)
            .items_start()
            .child(rune::el().w(LIST_W).child(list))
            .child(rune::el().w(HELP_W).child(help)),
    );
    col().grow(1.0).h_full().min_w(0.0).min_h(0.0).child(
        col()
            .key("macros-page")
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
