//! The Time sync tab: sets the keyboard's clock to this computer's time.
//!
//! The keyboard does not report its running time. Its settings hold the time its clock was last
//! set to, which is all that can be shown of it.

use crate::app::{Editor, Reading, local_now};
use crate::startup::{heading, note, panel};
use gmk87_assets::usb::{ClockTime, Failure};
use rune::{El, TextStyle, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

const PAGE_W: f32 = 760.0;

#[derive(Default)]
pub struct TimeSync {
    /// The write is with the keyboard.
    pub saving: bool,
    /// How the last one ended: the time the clock was set to, or why it was not.
    pub outcome: Option<Result<ClockTime, Failure>>,
}

/// Seconds from `then` to `now`, both local times as the keyboard holds them. `None` when one of
/// them is not a date the calendar has.
pub fn seconds_between(then: &ClockTime, now: &ClockTime) -> Option<i64> {
    let at = |t: &ClockTime| {
        let date =
            jiff::civil::Date::new(2000 + i16::from(t.year), t.month as i8, t.day as i8).ok()?;
        Some(date.at(t.hour as i8, t.minute as i8, t.second as i8, 0))
    };
    Some(at(now)?.duration_since(at(then)?).as_secs())
}

/// How long ago that was, in words.
pub fn ago(seconds: i64) -> String {
    let count = |n: i64, unit: &str| format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
    let span = |s: i64| match s {
        0..60 => count(s, "second"),
        60..3600 => count(s / 60, "minute"),
        3600..86_400 => count(s / 3600, "hour"),
        _ => count(s / 86_400, "day"),
    };
    match seconds {
        ..-4 => format!("{} ahead of this computer's clock", span(-seconds)),
        -4..5 => "just now".into(),
        _ => format!("{} ago", span(seconds)),
    }
}

/// Where the page stands, in a line.
pub fn standing(s: &Editor) -> String {
    if s.time_sync.saving {
        return "Setting the keyboard's clock…".into();
    }
    match (&s.keyboard.info, &s.keyboard.reading, &s.time_sync.outcome) {
        (None, Reading::Busy, _) => "Reading the keyboard…".into(),
        (None, ..) => "No keyboard connected.".into(),
        (Some(_), _, Some(Ok(set))) => format!(
            "The keyboard's clock was set to {} {}.",
            set.date(),
            set.time()
        ),
        (Some(_), ..) => "Set the keyboard's clock to this computer's time.".into(),
    }
}

fn clock_card(
    k: &Kit,
    key: &'static str,
    title: &str,
    time: Option<&ClockTime>,
    lines: Vec<String>,
) -> El {
    let big = TextStyle {
        size: 34.0,
        line_height: 0.0,
        ..k.ty.body_medium
    };
    let mut card = panel(k).key(key).child(heading(k, title));
    card = match time {
        Some(t) => card
            .child(
                text(t.time())
                    .key(format!("{key}-time"))
                    .font(big)
                    .color(k.c.text_base),
            )
            .child(
                text(format!("{}, {}", t.weekday_name(), t.date()))
                    .key(format!("{key}-date"))
                    .font(k.ty.ui)
                    .color(k.c.text_base),
            ),
        None => card.child(text("–").font(big).color(k.c.text_muted)),
    };
    for line in lines {
        card = card.child(note(k, line));
    }
    card
}

pub fn page(s: &Editor, k: &Kit) -> El {
    let title = TextStyle {
        size: 22.0,
        line_height: 0.0,
        ..k.ty.body_medium
    };
    let now = local_now();
    let set = Button::new("Set the keyboard's clock")
        .variant(ButtonVariant::Contrast)
        .disabled(!s.can_sync_time())
        .help("Write this computer's time to the keyboard. Its settings are backed up first; nothing else is changed.")
        .on_press(|s: &mut Editor| s.sync_time())
        .build(k)
        .key("time-sync-set");
    let header = row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text("Time sync").font(title).color(k.c.text_base))
                .child(
                    text(standing(s))
                        .key("time-sync-standing")
                        .font(k.ty.ui)
                        .color(k.c.text_muted),
                ),
        )
        .child(set);

    let last = s.keyboard.info.as_ref().map(|info| info.config.time());
    let keyboard_lines = match &last {
        None => {
            vec!["Connect the keyboard by its cable to see when its clock was last set.".into()]
        }
        Some(None) => vec!["The keyboard's settings do not hold a valid time.".into()],
        Some(Some(then)) => vec![
            match seconds_between(then, &now) {
                Some(seconds) => format!("Its clock was last set {}.", ago(seconds)),
                None => "Its clock was last set at this time.".into(),
            },
            "The keyboard does not report its running time, only when its clock was last set."
                .into(),
        ],
    };
    let mut body = col().w_full().max_w(PAGE_W).gap(14.0).child(header);
    if let Some(Err(failure)) = &s.time_sync.outcome {
        body = body.child(
            panel(k)
                .key("time-sync-failure")
                .child(heading(k, "The clock was not set"))
                .child(
                    text(failure.to_string())
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .w_full()
                        .wrap(),
                ),
        );
    }
    body = body
        .child(
            row()
                .w_full()
                .gap(16.0)
                .items_start()
                .child(rune::el().w((PAGE_W - 16.0) / 2.0).child(clock_card(k, "time-pc", "This computer", Some(&now), Vec::new())))
                .child(rune::el().w((PAGE_W - 16.0) / 2.0).child(clock_card(
                    k,
                    "time-keyboard",
                    "The keyboard, when last set",
                    last.as_ref().and_then(Option::as_ref),
                    keyboard_lines,
                ))),
        )
        .child(note(
            k,
            "Saving from the Lighting or Images tabs, and sending a startup animation or images, sets the keyboard's clock as well: every write of its settings carries the time.",
        ));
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
