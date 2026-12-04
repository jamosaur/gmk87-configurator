//! The Lighting tab: the backlight and the indicator light, with a moving picture of them.
//!
//! The controls change a copy of the keyboard's settings. Nothing is sent until Save, which
//! writes only the lighting bytes that were changed here.

use crate::app::{Editor, Reading};
use crate::ui::rgb8;
use gmk87_assets::lights::{self, BOARD_H, BOARD_W, Key};
use gmk87_assets::usb::record::{
    BACKLIGHT_EFFECTS, BRIGHTNESS_MAX, INDICATOR_COLOURS, IndicatorMode, SPEED_MAX,
};
use gmk87_assets::usb::{ConfigRecord, Failure};
use rune::{Color, El, TextStyle, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Kit, Select, Slider, Switch};

/// Pixels to a key unit in the preview.
const UNIT: f32 = 42.0;
/// The gap around each keycap, and the case around the keys.
const GAP: f32 = 2.5;
const CASE: f32 = 14.0;
const PAGE_W: f32 = 1040.0;
const LABEL_W: f32 = 92.0;
const INDICATOR_W: f32 = 340.0;

/// The colour of a light driven with these values. A light's output follows its value in
/// a straight line, which is how `Color` counts too, so half the value shows as half the light
/// (and looks a good deal brighter than half to the eye, as it does on the keyboard).
pub fn led_colour(c: [u8; 3]) -> Color {
    Color {
        r: f32::from(c[0]) / 255.0,
        g: f32::from(c[1]) / 255.0,
        b: f32::from(c[2]) / 255.0,
        a: 1.0,
    }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: 1.0,
    }
}

const CASE_COLOUR: [u8; 3] = [14, 15, 17];
const CAP_COLOUR: [u8; 3] = [38, 40, 45];
const LEGEND_COLOUR: [u8; 3] = [120, 123, 130];
const WHITE: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};

/// A light's value as the firmware sends it, brought up to the full range for the screen: at
/// full brightness the firmware's effects reach only `LED_FULL` of 255.
fn shown(rgb: [u8; 3]) -> [u8; 3] {
    rgb.map(|v| (u32::from(v) * 255 / u32::from(lights::LED_FULL)).min(255) as u8)
}

/// How bright a light looks, 0 to 1: the eye takes the strongest channel.
fn glow(rgb: [u8; 3]) -> f32 {
    f32::from(rgb[0].max(rgb[1]).max(rgb[2])) / 255.0
}

fn panel(k: &Kit) -> El {
    col()
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .radius(10.0)
        .fill(k.c.surface_raised_base)
}

// ------------------------------------------------------------------ preview

fn keycap(k: &Kit, key: &Key, rgb: [u8; 3]) -> El {
    let rgb = shown(rgb);
    let (light, lit) = (led_colour(rgb), glow(rgb));
    let (cap_colour, legend_colour) = (rgb8(CAP_COLOUR), rgb8(LEGEND_COLOUR));
    let led = usize::from(key.led);
    let legend = TextStyle {
        size: if key.label.chars().count() > 2 {
            10.0
        } else {
            12.0
        },
        ..k.ty.ui
    };
    let mut cap = el()
        .key(format!("light-{led}"))
        .absolute(CASE + key.x * UNIT + GAP, CASE + key.y * UNIT + GAP)
        .size(key.w * UNIT - 2.0 * GAP, UNIT - 2.0 * GAP)
        .radius(7.0)
        .fill(mix(cap_colour, light, 0.42 * lit))
        .border(1.5, mix(cap_colour, light, 0.9 * lit))
        .center()
        .label(if key.label.is_empty() {
            "Space".to_string()
        } else {
            key.label.to_string()
        })
        .on_press(move |s: &mut Editor| s.press_light(led));
    if lit > 0.02 {
        cap = cap.shadow(
            0.0,
            18.0,
            Color {
                a: 0.55 * lit,
                ..light
            },
        );
    }
    cap.child(
        text(key.label)
            .font(legend)
            .color(mix(legend_colour, mix(light, WHITE, 0.55), lit))
            .a11y_hidden(),
    )
}

/// The indicator light: a thin bar of perspex under PgDn with three lights in a line behind
/// it, which it blends into one another.
fn indicator_light(leds: &[[u8; 3]; lights::LEDS]) -> El {
    let (w, h) = (lights::INDICATOR_W * UNIT, lights::INDICATOR_H * UNIT);
    let perspex = rgb8([52, 54, 60]);
    let lit: Vec<[u8; 3]> = lights::INDICATOR_LEDS
        .iter()
        .map(|&i| shown(leds[i]))
        .collect();
    // Lit perspex goes pale where the light is strongest, as the bar does on the keyboard.
    let shade = |rgb: [u8; 3]| {
        mix(
            perspex,
            mix(led_colour(rgb), WHITE, 0.35 * glow(rgb)),
            glow(rgb),
        )
    };
    let stops = [
        (0.0, shade(lit[0])),
        (0.2, shade(lit[0])),
        (0.5, shade(lit[1])),
        (0.8, shade(lit[2])),
        (1.0, shade(lit[2])),
    ];
    let strength = lit.iter().map(|&rgb| glow(rgb)).fold(0.0, f32::max);
    let mut bar = el()
        .key("light-indicator-lamp")
        .absolute(
            CASE + lights::INDICATOR_X * UNIT,
            CASE + lights::INDICATOR_Y * UNIT,
        )
        .size(w, h)
        .radius(h / 2.0)
        .fill(perspex)
        .linear_gradient(std::f32::consts::FRAC_PI_2, stops)
        .label("Indicator light");
    if strength > 0.02 {
        bar = bar.shadow(
            0.0,
            14.0,
            Color {
                a: 0.6 * strength,
                ..led_colour(lit[1])
            },
        );
    }
    bar
}

/// The keyboard with its lights as the simulation has them.
fn board(s: &Editor, k: &Kit) -> El {
    let leds = s.lighting.sim.leds();
    let mut board = el()
        .key("light-board")
        .size(BOARD_W * UNIT + 2.0 * CASE, BOARD_H * UNIT + 2.0 * CASE)
        .radius(16.0)
        .fill(rgb8(CASE_COLOUR));
    for key in lights::keys() {
        board = board.child(keycap(k, &key, leds[usize::from(key.led)]));
    }
    board = board.child(indicator_light(leds));
    // The screen and the knob, top right, for the look of the thing.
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
                .border(1.0, rgb8(LEGEND_COLOUR))
                .a11y_hidden(),
        )
}

/// What the keyboard's firmware (V0112) does with these settings. Its keys can be clicked:
/// some effects answer to typing.
fn preview(s: &Editor, k: &Kit) -> El {
    col()
        .key("light-preview")
        .w_full()
        .items_center()
        .child(board(s, k))
}

// ----------------------------------------------------------------- controls

/// A named line of a card.
fn line(k: &Kit, label: &str, control: El) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            text(label.to_string())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .w(LABEL_W),
        )
        .child(control)
}

/// A 0..=`max` slider with its value in words beside it.
fn level(
    k: &Kit,
    key: &'static str,
    label: &str,
    value: u8,
    max: u8,
    words: String,
    set: impl Fn(&mut ConfigRecord, u8) + 'static,
) -> El {
    let slider = Slider::new(key, f32::from(value.min(max)))
        .range(0.0..=f32::from(max))
        .step(1.0)
        .label(label)
        .hide_label()
        .width(130.0)
        .on_change(move |s: &mut Editor, v: f32, _| {
            let v = v.round().clamp(0.0, f32::from(max)) as u8;
            s.edit_lighting(|r| set(r, v));
        })
        .build(k);
    line(
        k,
        label,
        row()
            .gap(12.0)
            .items_center()
            .child(slider)
            .child(text(words).font(k.ty.ui).color(k.c.text_base)),
    )
}

fn swatch(
    key: String,
    rgb: [u8; 3],
    name: &str,
    chosen: bool,
    on_press: impl Fn(&mut Editor) + 'static,
) -> El {
    let mut e = el()
        .key(key)
        .size(20.0, 20.0)
        .radius(5.0)
        .fill(led_colour(rgb))
        .label(name.to_string())
        .on_press(on_press);
    if chosen {
        e = e.outline(2.0, 2.0, WHITE);
    }
    e
}

fn effects(s: &Editor, k: &Kit) -> El {
    let current = usize::from(s.lighting.draft.backlight_effect());
    let mut grid = row().grow(1.0).min_w(0.0).gap(6.0).flex_wrap();
    for (i, name) in BACKLIGHT_EFFECTS.iter().enumerate() {
        let variant = if i == current {
            ButtonVariant::Contrast
        } else {
            ButtonVariant::Neutral
        };
        grid = grid.child(
            Button::new(*name)
                .variant(variant)
                .on_press(move |s: &mut Editor| {
                    s.edit_lighting(|r| r.set_backlight_effect(i as u8))
                })
                .build(k)
                .key(format!("effect-{i}")),
        );
    }
    row()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(
            text("Effect")
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .w(LABEL_W),
        )
        .child(grid)
}

fn backlight(s: &Editor, k: &Kit) -> El {
    let r = &s.lighting.draft;
    let on = Switch::new(!r.backlight_off())
        .label("Backlight")
        .hide_label()
        .on_toggle(|s: &mut Editor| s.edit_lighting(|r| r.set_backlight_off(!r.backlight_off())))
        .build(k)
        .key("backlight-on");
    let speed = SPEED_MAX - r.backlight_speed().min(SPEED_MAX);
    let rainbow = Checkbox::new(r.backlight_rainbow())
        .label("Rainbow")
        .on_toggle(|s: &mut Editor| {
            s.edit_lighting(|r| r.set_backlight_rainbow(!r.backlight_rainbow()))
        })
        .build(k)
        .key("backlight-rainbow");
    let mut wheel = row().grow(1.0).min_w(0.0).gap(4.0).flex_wrap();
    for (i, &rgb) in lights::WHEEL.iter().enumerate() {
        let chosen = !r.backlight_rainbow()
            && usize::from(r.backlight_wheel()) == i
            && r.backlight_rgb() == rgb;
        wheel = wheel.child(swatch(
            format!("wheel-{i}"),
            rgb,
            &format!("Colour {}", i + 1),
            chosen,
            move |s| {
                s.edit_lighting(|r| {
                    r.set_backlight_rainbow(false);
                    r.set_backlight_wheel(i as u8);
                    r.set_backlight_rgb(rgb);
                })
            },
        ));
    }
    let effect = r.backlight_effect();
    let colour: El = match effect {
        // These run through the rainbow whatever the colour is set to.
        4 | 11 | 12 | 18 => text("This effect always uses the whole rainbow.")
            .font(k.ty.ui)
            .color(k.c.text_muted),
        // Trigger colour has four colour sets of its own.
        17 => {
            let mut sets = row().gap(4.0).items_center();
            for (i, &rgb) in lights::TRIGGER_COLOURS.iter().enumerate() {
                let chosen = usize::from(r.trigger_colour()) == i;
                sets = sets.child(swatch(
                    format!("trigger-{i}"),
                    rgb,
                    &format!("Colour set {}", i + 1),
                    chosen,
                    move |s| s.edit_lighting(|r| r.set_trigger_colour(i as u8)),
                ));
            }
            col().gap(8.0).child(sets).child(
                text("It shifts from this colour as you type, and drifts back.")
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            )
        }
        _ => col()
            .grow(1.0)
            .min_w(0.0)
            .gap(10.0)
            .child(rainbow)
            .child(wheel),
    };
    let reverse = Checkbox::new(r.backlight_reversed())
        .label("Reverse")
        .on_toggle(|s: &mut Editor| {
            s.edit_lighting(|r| r.set_backlight_reversed(!r.backlight_reversed()))
        })
        .build(k)
        .key("backlight-reverse");
    let speed_words = match effect {
        17 | 18 => "This effect keeps pace with your typing".to_string(),
        _ => format!("{} of {}", speed + 1, SPEED_MAX + 1),
    };
    let saturation = u32::from(r.backlight_saturation());
    panel(k)
        .key("light-backlight")
        .child(text("Backlight").font(k.ty.ui_medium).color(k.c.text_base))
        .child(line(k, "On", on))
        .child(effects(s, k))
        .child(level(
            k,
            "backlight-brightness",
            "Brightness",
            r.backlight_brightness(),
            BRIGHTNESS_MAX,
            format!("{} of {BRIGHTNESS_MAX}", r.backlight_brightness()),
            |r, v| r.set_backlight_brightness(v),
        ))
        .child(level(
            k,
            "backlight-speed",
            "Speed",
            speed,
            SPEED_MAX,
            speed_words,
            |r, v| r.set_backlight_speed(SPEED_MAX - v),
        ))
        .child(line(k, "Direction", reverse))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_start()
                .child(
                    text("Colour")
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .w(LABEL_W),
                )
                .child(colour),
        )
        .child(level(
            k,
            "backlight-saturation",
            "Saturation",
            r.backlight_saturation(),
            255,
            format!("{}%", (saturation * 100 + 127) / 255),
            |r, v| r.set_backlight_saturation(v),
        ))
}

fn indicator(s: &Editor, k: &Kit, layer: &mut Vec<El>) -> El {
    let r = &s.lighting.draft;
    let names: Vec<&'static str> = IndicatorMode::ALL.iter().map(|m| m.label()).collect();
    let mode = Select::new("indicator-mode", &names)
        .label("Indicator light mode")
        .current(r.indicator_mode().map(IndicatorMode::label))
        .width(170.0)
        .open(s.open_select == Some("indicator-mode"))
        .on_toggle(|s: &mut Editor| {
            s.open_select = if s.open_select == Some("indicator-mode") {
                None
            } else {
                Some("indicator-mode")
            }
        })
        .on_close(|s: &mut Editor| s.open_select = None)
        .on_choose(|s: &mut Editor, v: &str, _: &mut Tx| {
            if let Some(mode) = IndicatorMode::ALL.iter().find(|m| m.label() == v) {
                s.edit_lighting(|r| r.set_indicator_mode(*mode));
            }
            s.open_select = None;
        })
        .build(k, layer);
    let rainbow = Checkbox::new(r.indicator_rainbow())
        .label("Rainbow")
        .on_toggle(|s: &mut Editor| {
            s.edit_lighting(|r| r.set_indicator_rainbow(!r.indicator_rainbow()))
        })
        .build(k)
        .key("indicator-rainbow");
    let mut colours = row().gap(4.0);
    for (i, &(name, rgb)) in INDICATOR_COLOURS.iter().enumerate() {
        let chosen = !r.indicator_rainbow() && usize::from(r.indicator_colour()) == i;
        colours = colours.child(swatch(
            format!("indicator-colour-{i}"),
            rgb,
            name,
            chosen,
            move |s| {
                s.edit_lighting(|r| {
                    r.set_indicator_rainbow(false);
                    r.set_indicator_colour(i as u8);
                })
            },
        ));
    }
    panel(k)
        .key("light-indicator")
        .child(
            text("Indicator light")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            text("The light bar under PgDn.")
                .font(k.ty.ui)
                .color(k.c.text_muted),
        )
        .child(line(k, "Mode", mode))
        .child(level(
            k,
            "indicator-level",
            "Brightness",
            r.indicator_level(),
            BRIGHTNESS_MAX,
            format!("{} of {BRIGHTNESS_MAX}", r.indicator_level()),
            |r, v| r.set_indicator_level(v),
        ))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_start()
                .child(
                    text("Colour")
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .w(LABEL_W),
                )
                .child(col().gap(10.0).child(rainbow).child(colours)),
        )
}

// ------------------------------------------------------------------- saving

/// Where the page stands with the keyboard, in a line.
pub fn standing(s: &Editor) -> String {
    let l = &s.lighting;
    if l.saving {
        return "Saving to the keyboard…".into();
    }
    if s.keyboard.info.is_none() {
        return match s.keyboard.reading {
            Reading::Busy => "Reading the keyboard…".into(),
            _ => "No keyboard connected. The lighting can be tried here, but not saved.".into(),
        };
    }
    if s.lighting_changed() {
        return "These changes are not on the keyboard yet.".into();
    }
    match &l.outcome {
        Some(Ok(at)) => format!("Saved to the keyboard at {at}."),
        _ => "This is how the keyboard is set.".into(),
    }
}

fn failure_panel(k: &Kit, failure: &Failure) -> El {
    panel(k)
        .key("light-failure")
        .child(
            text("The lighting was not saved")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            text(failure.to_string())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .w_full()
                .wrap(),
        )
        .child(
            text(failure.recovery())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .w_full()
                .wrap(),
        )
}

fn header(s: &Editor, k: &Kit) -> El {
    let title = TextStyle {
        size: 22.0,
        line_height: 0.0,
        ..k.ty.body_medium
    };
    let revert = Button::new("Revert")
        .disabled(!(s.lighting.touched || s.lighting_changed()) || s.lighting.saving)
        .help("Put the keyboard's own lighting back on this page.")
        .on_press(|s: &mut Editor| s.revert_lighting())
        .build(k)
        .key("light-revert");
    let save = Button::new("Save to keyboard")
        .variant(ButtonVariant::Contrast)
        .disabled(!s.can_apply_lighting())
        .help("Write this lighting to the keyboard. Its settings are backed up first, and its clock is set to the time now.")
        .on_press(|s: &mut Editor| s.apply_lighting())
        .build(k)
        .key("light-save");
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text("Lighting").font(title).color(k.c.text_base))
                .child(
                    text(standing(s))
                        .key("light-standing")
                        .font(k.ty.ui)
                        .color(k.c.text_muted),
                ),
        )
        .child(revert)
        .child(save)
}

pub fn page(s: &Editor, k: &Kit, layer: &mut Vec<El>) -> El {
    let mut body = col().w_full().max_w(PAGE_W).gap(14.0).child(header(s, k));
    if let Some(Err(failure)) = &s.lighting.outcome {
        body = body.child(failure_panel(k, failure));
    }
    body = body.child(preview(s, k)).child(
        row()
            .w_full()
            .gap(16.0)
            .items_start()
            .child(el().grow(1.0).min_w(0.0).child(backlight(s, k)))
            .child(el().w(INDICATOR_W).child(indicator(s, k, layer))),
    );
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
