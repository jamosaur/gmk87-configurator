//! The Rune view: a pure function of the editor state.

use crate::app::{
    CANVAS_FRAME, CANVAS_PAD, CANVAS_SCROLL, ClockMode, Draft, Editor, FONT_SIZE_MAX,
    FONT_SIZE_MIN, IMAGE_LIST, Pending, SIZE_MAX, Section, Tool, ZOOM_MAX, ZOOM_MIN,
};
use gmk87_assets::artwork::{IMAGE_COUNT, LAYOUT, SCREEN_H, SCREEN_W, idx};
use gmk87_assets::compose::PreviewState;
use gmk87_assets::facegen::PALETTES;
use gmk87_assets::layers::{BACKGROUND, Blend};
use gmk87_assets::presets::PRESETS;
use gmk87_assets::rgb565;
use rune::{
    Color, Cx, El, Icon, ImageFilter, Orientation, Phase, ScrollSpec, Shape, Tx, canvas, col, el,
    icon, row, text,
};
use rune_kit::headless::{TabItem, Tabs};
use rune_kit::{
    Button, ButtonVariant, Checkbox, Collapsible, ColorPicker, Combobox, Dialog, Kit, Progress,
    ScrollBar, SegmentedControl, Select, Slider, glyphs,
};

/// Width of the section tabs down the left side.
const NAV_W: f32 = 84.0;

const LIST_W: f32 = 264.0;
/// Height of the layers panel under the image list.
const LAYERS_H: f32 = 300.0;
const PREVIEW_SCALE: f32 = 2.0;
const PREVIEW_W: f32 = SCREEN_W as f32 * PREVIEW_SCALE;
const PREVIEW_H: f32 = SCREEN_H as f32 * PREVIEW_SCALE;
/// The grid is hidden below this zoom, where its lines would cover the pixels.
const GRID_MIN_ZOOM: f32 = 6.0;

/// A colour given as on a screen (sRGB bytes). `Color` itself is linear light.
pub fn rgb8(c: [u8; 3]) -> Color {
    let channel = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    Color {
        r: channel(c[0]),
        g: channel(c[1]),
        b: channel(c[2]),
        a: 1.0,
    }
}

fn hline(k: &Kit) -> El {
    el().w_full().h(1.0).fill(k.c.border_base)
}

fn vline(k: &Kit) -> El {
    el().w(1.0).h_full().fill(k.c.border_base)
}

fn label(k: &Kit, s: impl Into<String>) -> El {
    text(s.into()).font(k.ty.ui).color(k.c.text_muted)
}

fn button(
    k: &Kit,
    key: &'static str,
    title: &str,
    help: &str,
    enabled: bool,
    f: impl Fn(&mut Editor, &mut Tx) + 'static,
) -> El {
    let mut b = Button::new(title).disabled(!enabled).on_press_tx(f);
    if !help.is_empty() {
        b = b.help(help);
    }
    b.build(k).key(key)
}

pub fn view(s: &Editor, cx: &mut Cx<Editor>) -> El {
    let k = Kit::neutral(true);
    let mut layer = Vec::new();
    if s.loading.is_some() {
        // Nothing of the program is there to be pressed until the keyboard has been read.
        dialogs(s, &k, &mut layer);
        return rune_kit::root(
            col().fill(k.c.page).child(crate::loading::screen(s, &k)),
            layer,
        );
    }
    let page = match s.section {
        Section::Home => crate::home::page(s, &k),
        Section::Lighting => crate::lighting::page(s, &k, &mut layer),
        Section::Clock => clock_section(s, &k, &mut layer, cx.window_size().0),
        Section::Startup => crate::startup::page(s, &k),
        Section::Images => crate::images::page(s, &k),
        Section::TimeSync => crate::timesync::page(s, &k),
        Section::Keys => crate::keys::page(s, &k),
        Section::Macros => crate::macros::page(s, &k),
        Section::Firmware => crate::firmware::page(s, &k),
        Section::Debug => crate::debug::page(s, &k),
    };
    let (tabs, page) = section_tabs(s, &k, page, cx.window_size().1);
    let base = col()
        .fill(k.c.page)
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(tabs)
                .child(vline(&k))
                .children(page),
        )
        .child(hline(&k))
        .child(status_bar(s, &k));
    crate::startup::dialogs(s, &k, &mut layer);
    crate::images::dialogs(s, &k, &mut layer);
    clock_send_dialogs(s, &k, &mut layer);
    crate::via::dialogs(s, &k, &mut layer);
    crate::firmware::dialogs(s, &k, &mut layer);
    dialogs(s, &k, &mut layer);
    rune_kit::root(base, layer)
}

// ------------------------------------------------------------- section tabs

static HOME: Icon = Icon {
    name: "gmk87-home",
    view: 16.0,
    body: r#"<path d="M2.5 7.5L8 2.5L13.5 7.5V13.5H9.5V10H6.5V13.5H2.5V7.5Z" stroke="currentColor" stroke-linejoin="round"/>"#,
};
static LIGHTING: Icon = Icon {
    name: "gmk87-lighting",
    view: 16.0,
    body: concat!(
        r#"<circle cx="8" cy="8" r="2.5" stroke="currentColor"/>"#,
        r#"<path d="M8 1.5V3.5M8 12.5V14.5M1.5 8H3.5M12.5 8H14.5M3.4 3.4L4.8 4.8M11.2 11.2L12.6 12.6M3.4 12.6L4.8 11.2M11.2 4.8L12.6 3.4" stroke="currentColor" stroke-linecap="round"/>"#
    ),
};
static KEYS: Icon = Icon {
    name: "gmk87-keys",
    view: 16.0,
    body: concat!(
        r#"<rect x="2" y="2.5" width="12" height="11" rx="2" stroke="currentColor"/>"#,
        r#"<rect x="4.5" y="4.5" width="7" height="5.5" rx="1" stroke="currentColor"/>"#
    ),
};
static MACROS: Icon = Icon {
    name: "gmk87-macros",
    view: 16.0,
    body: concat!(
        r#"<rect x="1.5" y="5.5" width="4" height="5" rx="1" stroke="currentColor"/>"#,
        r#"<rect x="10.5" y="5.5" width="4" height="5" rx="1" stroke="currentColor"/>"#,
        r#"<path d="M6.5 8H9.5M8.25 6.5L9.75 8L8.25 9.5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#
    ),
};
static STARTUP: Icon = Icon {
    name: "gmk87-startup",
    view: 16.0,
    body: concat!(
        r#"<rect x="1.5" y="3" width="13" height="10" rx="1.5" stroke="currentColor"/>"#,
        r#"<path d="M6.75 5.75V10.25L10.5 8Z" stroke="currentColor" stroke-linejoin="round"/>"#
    ),
};
static TIME_SYNC: Icon = Icon {
    name: "gmk87-time-sync",
    view: 16.0,
    body: concat!(
        r#"<path d="M13.5 8A5.5 5.5 0 0 0 3.6 4.7M2.5 8A5.5 5.5 0 0 0 12.4 11.3" stroke="currentColor" stroke-linecap="round"/>"#,
        r#"<path d="M3.5 2V5H6.5M12.5 14V11H9.5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#
    ),
};
static IMAGES: Icon = Icon {
    name: "gmk87-images",
    view: 16.0,
    body: concat!(
        r#"<rect x="2" y="3" width="12" height="10" rx="1.5" stroke="currentColor"/>"#,
        r#"<circle cx="5.5" cy="6.5" r="1" fill="currentColor"/>"#,
        r#"<path d="M2.5 11.5L6 8.5L8.5 10.5L10.5 9L13.5 11.5" stroke="currentColor" stroke-linejoin="round"/>"#
    ),
};

static DEBUG: Icon = Icon {
    name: "gmk87-debug",
    view: 16.0,
    body: concat!(
        r#"<rect x="2" y="2.5" width="12" height="11" rx="1.5" stroke="currentColor"/>"#,
        r#"<path d="M4.5 6L6.5 8L4.5 10M8.5 10H11.5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#
    ),
};

static FIRMWARE: Icon = Icon {
    name: "gmk87-firmware",
    view: 16.0,
    body: concat!(
        r#"<rect x="4" y="4" width="8" height="8" rx="1.5" stroke="currentColor"/>"#,
        r#"<path d="M6.5 1.5V4M9.5 1.5V4M6.5 12V14.5M9.5 12V14.5M1.5 6.5H4M1.5 9.5H4M12 6.5H14.5M12 9.5H14.5" stroke="currentColor" stroke-linecap="round"/>"#
    ),
};

fn section_icon(section: Section) -> &'static Icon {
    match section {
        Section::Home => &HOME,
        Section::Lighting => &LIGHTING,
        Section::Keys => &KEYS,
        Section::Macros => &MACROS,
        Section::Clock => &glyphs::CLOCK,
        Section::Startup => &STARTUP,
        Section::TimeSync => &TIME_SYNC,
        Section::Images => &IMAGES,
        Section::Firmware => &FIRMWARE,
        Section::Debug => &DEBUG,
    }
}

fn section_tab(k: &Kit, section: Section, selected: bool) -> El {
    let (ink, glyph, font) = if selected {
        (k.c.text_base, k.c.icon_base, k.ty.small_medium)
    } else {
        (k.c.text_muted, k.c.icon_muted, k.ty.small)
    };
    let tab = col()
        .w_full()
        .h(TAB_H)
        .center()
        .gap(6.0)
        .radius(8.0)
        .child(icon(section_icon(section), 20.0).color(glyph).a11y_hidden())
        .child(text(section.label()).font(font).color(ink).a11y_hidden());
    if selected {
        tab.fill(k.c.surface_raised_hover)
    } else {
        k.interactive(tab)
    }
}

const TAB_H: f32 = 58.0;
const TAB_GAP: f32 = 4.0;
const TAB_PAD: f32 = 6.0;
const STATUS_H: f32 = 28.0;

/// The tabs down the left side, and the showing section's page as their tab panel. Up and Down
/// on a focused tab move to the next section. The Debug tab stands at the foot of the bar, as
/// far below the others as a window `window_h` high leaves room for.
fn section_tabs(s: &Editor, k: &Kit, page: El, window_h: f32) -> (El, Option<El>) {
    let count = Section::ALL.len() as f32;
    let room = window_h - STATUS_H - 1.0 - 2.0 * TAB_PAD - count * TAB_H - (count - 1.0) * TAB_GAP;
    let mut page = Some(page);
    let mut tabs = Tabs::new("section")
        .label("Sections")
        .orientation(Orientation::Vertical)
        .selected(s.section.index())
        .tablist(col().w(NAV_W).h_full().padding(TAB_PAD).gap(TAB_GAP));
    for section in Section::ALL {
        let selected = section == s.section;
        let mut trigger = section_tab(k, section, selected);
        if section == Section::Debug {
            trigger = trigger.mt(room.max(0.0));
        }
        let mut item = TabItem::new(section.id(), section.label()).trigger(trigger);
        if let Some(page) = page.take_if(|_| selected) {
            item = item.panel(page);
        }
        tabs = tabs.tab(item);
    }
    tabs.on_select_tx(|s: &mut Editor, i, _, tx| s.set_section(Section::ALL[i], tx))
        .build_parts()
}

// ------------------------------------------------------------ clock section

/// The Clock tab: the faces that come with the program, or the editor.
fn clock_section(s: &Editor, k: &Kit, layer: &mut Vec<El>, window_w: f32) -> El {
    match s.clock_mode {
        ClockMode::Presets => presets_page(s, k, layer, window_w),
        ClockMode::Theme => theme_page(s, k, layer, window_w),
        ClockMode::Custom => clock_editor(s, k, layer),
    }
}

/// "Presets", "Theme" or "Custom", at the left of the Clock tab's bar.
fn clock_mode_switch(s: &Editor, k: &Kit) -> El {
    SegmentedControl::new(
        &ClockMode::LABELS,
        ClockMode::ALL.iter().position(|&mode| mode == s.clock_mode),
    )
    .label("Clock artwork")
    .width(Some(260.0))
    .on_pick(|s: &mut Editor, i, tx| s.set_clock_mode(ClockMode::ALL[i.min(2)], tx))
    .build(k)
    .key("clock-mode")
}

fn clock_send_button(s: &Editor, k: &Kit) -> El {
    Button::new("Send to keyboard")
        .variant(ButtonVariant::Contrast)
        .disabled(!s.can_send_clock())
        .help("Erase the keyboard's clock artwork and write this artwork in its place. You are asked first.")
        .on_press(|s: &mut Editor| s.ask_clock())
        .build(k)
        .key("clock-send")
}

const PRESET_PAD: f32 = 10.0;
const PRESET_GAP: f32 = 12.0;
const PRESETS_PAD: f32 = 16.0;
/// The line round the chosen preset.
const CHOSEN: [u8; 3] = [86, 156, 255];

/// One preset: the screen as it would show, its name and a line about it. A click chooses it.
fn preset_card(s: &Editor, k: &Kit, i: usize) -> El {
    let preset = &PRESETS[i];
    let card = col()
        .key(format!("preset-{}", preset.id))
        .role("button")
        .label(preset.name)
        .w(SCREEN_W as f32 + 2.0 * PRESET_PAD)
        .padding(PRESET_PAD)
        .gap(8.0)
        .radius(8.0)
        .on_press(move |s: &mut Editor| s.select_preset(i))
        .child(
            el().size(SCREEN_W as f32, SCREEN_H as f32)
                .pixels(&s.preset_surfaces[i])
                .image_filter(ImageFilter::Nearest),
        )
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(text(preset.name).font(k.ty.ui_medium).color(k.c.text_base))
                .child(
                    text(preset.about)
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .w_full()
                        .wrap(),
                ),
        );
    if s.preset == i {
        card.fill(k.c.surface_raised_hover)
            .border(1.5, rgb8(CHOSEN))
    } else {
        k.interactive(card).border(1.5, k.c.border_weak)
    }
}

/// The presets: as many to a row as the window has room for, and the chosen one's preview.
fn presets_page(s: &Editor, k: &Kit, layer: &mut Vec<El>, window_w: f32) -> El {
    let card_w = SCREEN_W as f32 + 2.0 * PRESET_PAD;
    let room = window_w - NAV_W - 1.0 - (PREVIEW_W + 32.0) - 1.0 - 2.0 * PRESETS_PAD;
    let across = (((room + PRESET_GAP) / (card_w + PRESET_GAP)).floor() as usize).clamp(1, 3);
    let mut grid = col().gap(PRESET_GAP);
    for first in (0..PRESETS.len()).step_by(across) {
        let last = (first + across).min(PRESETS.len());
        grid = grid.child(
            row().gap(PRESET_GAP).children(
                (first..last)
                    .map(|i| preset_card(s, k, i))
                    .collect::<Vec<_>>(),
            ),
        );
    }
    let bar = row()
        .key("presets-bar")
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .child(clock_mode_switch(s, k))
        .child(rune::spacer())
        .child(button(
            k,
            "preset-edit",
            "Edit a copy",
            "Open a copy of this preset in the editor",
            true,
            |s, tx| s.request(Pending::Preset(s.preset), tx),
        ))
        .child(clock_send_button(s, k));
    let body = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            col()
                .key("presets")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .min_h(0.0)
                .padding(PRESETS_PAD)
                .pb(0.0)
                .scroll(ScrollSpec::default())
                .child(grid)
                .child(scroll_end(PRESETS_PAD)),
        )
        .child(vline(k))
        .child(preview_pane(s, k, layer, Shown::Preset));
    col()
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .child(bar)
        .child(hline(k))
        .child(body)
}

const THEME_W: f32 = 196.0;
const THEME_GAP: f32 = 10.0;

/// One colour theme: a strip of its colours over its name. A click chooses it.
fn theme_card(s: &Editor, k: &Kit, i: usize) -> El {
    let palette = &PALETTES[i];
    let mut strip = row()
        .w_full()
        .h(28.0)
        .radius(5.0)
        .fill(rgb8(palette.bg))
        .px(8.0)
        .gap(5.0)
        .items_center()
        .child(el().w(22.0).h(8.0).radius(2.0).fill(rgb8(palette.fg)));
    for (_, colour) in &palette.accents {
        strip = strip.child(el().size(10.0, 10.0).radius(5.0).fill(rgb8(*colour)));
    }
    let chosen = s.face.palette == i;
    let card = col()
        .key(format!("theme-{}", palette.id))
        .role("button")
        .label(palette.name)
        .w(THEME_W)
        .padding(8.0)
        .gap(6.0)
        .radius(8.0)
        .on_press(move |s: &mut Editor| s.edit_face(|face| face.palette = i))
        .child(strip)
        .child(
            text(palette.name)
                .font(if chosen { k.ty.ui_medium } else { k.ty.ui })
                .color(k.c.text_base)
                .truncate(),
        );
    if chosen {
        card.fill(k.c.surface_raised_hover)
            .border(1.5, rgb8(CHOSEN))
    } else {
        k.interactive(card).border(1.5, k.c.border_weak)
    }
}

/// The Theme mode: a face drawn from a colour theme, one of its accents and a font.
fn theme_page(s: &Editor, k: &Kit, layer: &mut Vec<El>, window_w: f32) -> El {
    let face = &s.face;
    let room = window_w - NAV_W - 1.0 - (PREVIEW_W + 32.0) - 1.0 - 2.0 * PRESETS_PAD;
    let across = (((room + THEME_GAP) / (THEME_W + THEME_GAP)).floor() as usize).clamp(1, 4);
    let mut themes = col().gap(THEME_GAP);
    for first in (0..PALETTES.len()).step_by(across) {
        let last = (first + across).min(PALETTES.len());
        themes = themes.child(
            row().gap(THEME_GAP).children(
                (first..last)
                    .map(|i| theme_card(s, k, i))
                    .collect::<Vec<_>>(),
            ),
        );
    }

    let palette = &PALETTES[face.palette.min(PALETTES.len() - 1)];
    let mut accents = row().gap(8.0).items_center();
    for (i, (name, colour)) in palette.accents.iter().enumerate() {
        let chosen = face.accent == i;
        let dot = el()
            .key(format!("accent-{i}"))
            .role("button")
            .label(*name)
            .size(28.0, 28.0)
            .radius(14.0)
            .fill(rgb8(*colour))
            .border(
                2.0,
                if chosen {
                    k.c.text_base
                } else {
                    k.c.border_weak
                },
            )
            .on_press(move |s: &mut Editor| s.edit_face(|face| face.accent = i));
        accents = accents.child(dot);
    }
    accents = accents.child(el().w(4.0)).child(
        text(palette.accents[face.accent.min(palette.accents.len() - 1)].0)
            .key("accent-name")
            .font(k.ty.ui)
            .color(k.c.text_muted),
    );

    let font = Combobox::new(
        "face-font",
        &face.combo,
        &s.font_options,
        |s: &mut Editor| &mut s.face.combo,
    )
    .label("Font")
    .placeholder("No fonts found")
    .search_placeholder("Search fonts")
    .current(face.family.as_deref())
    .width(280.0)
    .on_choose(|s: &mut Editor, id: &str, _| {
        let family = id.to_string();
        s.edit_face(|face| face.family = Some(family));
    })
    .build(k, layer);
    let bold = Checkbox::new(face.bold)
        .label("Bold")
        .on_toggle(|s: &mut Editor| s.edit_face(|face| face.bold = !face.bold))
        .build(k)
        .key("face-bold");

    let heading = |words: &str| {
        text(words.to_string())
            .font(k.ty.body_medium)
            .color(k.c.text_base)
    };
    let mut controls = col()
        .key("theme")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .padding(PRESETS_PAD)
        .pb(0.0)
        .gap(12.0)
        .scroll(ScrollSpec::default())
        .child(heading("Colour theme"))
        .child(themes)
        .child(el().h(4.0))
        .child(heading("Accent"))
        .child(accents)
        .child(el().h(4.0))
        .child(heading("Font"))
        .child(row().gap(16.0).items_center().child(font).child(bold));
    if let Some(error) = &face.error {
        controls = controls.child(
            text(error.clone())
                .key("face-error")
                .font(k.ty.ui)
                .color(rgb8([255, 176, 96]))
                .w_full()
                .wrap(),
        );
    }
    let controls = controls.child(scroll_end(PRESETS_PAD - 12.0));

    let bar = row()
        .key("theme-bar")
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .child(clock_mode_switch(s, k))
        .child(rune::spacer())
        .child(button(
            k,
            "face-edit",
            "Edit a copy",
            "Open a copy of this face in the editor",
            face.art.is_some(),
            |s, tx| s.request(Pending::Face, tx),
        ))
        .child(clock_send_button(s, k));
    let body = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(controls)
        .child(vline(k))
        .child(preview_pane(s, k, layer, Shown::Theme));
    col()
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .child(bar)
        .child(hline(k))
        .child(body)
}

/// The clock artwork editor: its toolbar over the image list, the canvas and the preview.
fn clock_editor(s: &Editor, k: &Kit, layer: &mut Vec<El>) -> El {
    let body = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            col()
                .w(LIST_W)
                .h_full()
                .min_h(0.0)
                .child(image_list(s, k))
                .child(hline(k))
                .child(layers_panel(s, k, layer)),
        )
        .child(vline(k))
        .child(editor_pane(s, k, layer))
        .child(vline(k))
        .child(preview_pane(s, k, layer, Shown::Editor));
    col()
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .child(top_bar(s, k))
        .child(hline(k))
        .child(body)
}

// ------------------------------------------------------------------- top bar

fn top_bar(s: &Editor, k: &Kit) -> El {
    let gap = || el().w(12.0);
    row()
        .key("top-bar")
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .child(clock_mode_switch(s, k))
        .child(gap())
        .child(button(k, "open", "Open…", "Ctrl+O", true, |s, tx| {
            s.request(Pending::Open, tx)
        }))
        .child(button(k, "save", "Save", "Ctrl+S", true, |s, tx| {
            s.save(tx)
        }))
        .child(button(
            k,
            "save-as",
            "Save As…",
            "Ctrl+Shift+S",
            true,
            |s, tx| s.save_as(tx),
        ))
        .child(button(
            k,
            "reset",
            "Reset to defaults",
            "",
            true,
            |s, tx| s.request(Pending::Reset, tx),
        ))
        .child(gap())
        .child(button(
            k,
            "undo",
            "Undo",
            "Ctrl+Z",
            s.history.can_undo(),
            |s, _| s.undo(),
        ))
        .child(button(
            k,
            "redo",
            "Redo",
            "Ctrl+Y",
            s.history.can_redo(),
            |s, _| s.redo(),
        ))
        .child(gap())
        .child(button(
            k,
            "import",
            "Import PNG…",
            "Replace the active layer of the selected image",
            true,
            |s, tx| s.import_png(tx),
        ))
        .child(button(
            k,
            "export",
            "Export PNG…",
            "Save the selected image, layers flattened",
            true,
            |s, tx| s.export_png(tx),
        ))
        .child(rune::spacer())
        .child(clock_send_button(s, k))
}

/// About how long the clock artwork takes to send, in seconds: the erase, then some 3,550
/// packets at 2 ms each.
const CLOCK_SEND_SECONDS: u32 = 10;

/// The question before the clock artwork is sent, the window while it is, and the word that
/// it went through.
fn clock_send_dialogs(s: &Editor, k: &Kit, layer: &mut Vec<El>) {
    if s.clock_send.asking {
        let buttons = row()
            .w_full()
            .padding(16.0)
            .justify_end()
            .gap(8.0)
            .child(
                Button::new("Cancel")
                    .on_press(|s: &mut Editor| s.clock_send.asking = false)
                    .build(k)
                    .key("clock-ask-cancel"),
            )
            .child(
                Button::new("Erase and send")
                    .variant(ButtonVariant::Danger)
                    .on_press(|s: &mut Editor| s.send_clock())
                    .build(k)
                    .key("clock-ask-send"),
            );
        let (what, back) = match s.clock_mode {
            ClockMode::Presets => (
                format!(
                    "the {} preset is written in its place",
                    PRESETS[s.preset].name
                ),
                "the Stock preset is the artwork the keyboard came with",
            ),
            ClockMode::Theme => (
                format!(
                    "the {} face in {} is written in its place",
                    PALETTES[s.face.palette].name,
                    s.face.family.as_deref().unwrap_or("the chosen font")
                ),
                "the Stock preset is the artwork the keyboard came with",
            ),
            ClockMode::Custom => (
                format!(
                    "the artwork on this tab is written in its place: all {} images, as they are now, saved to a file or not",
                    s.art.images.len()
                ),
                "\"Reset to defaults\" brings back the artwork the keyboard came with, to send again",
            ),
        };
        Dialog::new("clock-ask", "Replace the clock artwork?")
            .open(true)
            .description(format!(
                "The keyboard's clock artwork is erased and {what}. The artwork on the keyboard cannot be read back, so this cannot be undone; {back}.\n\n\
                 It takes about {CLOCK_SEND_SECONDS} seconds. For the first second or two the keyboard does not react to anything. Do not unplug it until it is done.\n\n\
                 The keyboard's settings, its startup animation and its images are not touched."
            ))
            .width(500.0)
            .fit()
            .child(buttons)
            .on_close(|s: &mut Editor| s.clock_send.asking = false)
            .build(k, layer);
    }
    if let Some(job) = &s.clock_send.job {
        let line = crate::startup::job_line_with(job, |about| {
            format!(
                "Erasing the old artwork. The keyboard does not react for about {:.0} seconds.",
                about.as_secs_f32().ceil()
            )
        });
        let line = (
            line.0.replace("Sending the frames", "Sending the artwork"),
            line.1,
        );
        let stop: crate::startup::Stop = Some((
            "Stop sending. The keyboard is left with partly written clock artwork.",
            |s: &mut Editor| s.stop_clock(),
        ));
        crate::startup::job_window(
            k,
            layer,
            "clock-job",
            "Sending to the keyboard",
            job,
            line,
            stop,
        );
    }
    if s.clock_send.refresh.is_some() {
        // In the place of the window that showed the upload, for the second or so this takes.
        let line = "Switching the screen to the clock…";
        let body = col()
            .w_full()
            .padding(16.0)
            .gap(14.0)
            .child(
                text(line)
                    .key("clock-refresh-line")
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .w_full()
                    .wrap(),
            )
            .child(Progress::new(None).build(k).label(line));
        Dialog::new("clock-refresh", "Sending to the keyboard")
            .open(true)
            .width(460.0)
            .fit()
            .close_button(false)
            .click_outside(false)
            .child(body)
            .on_close(|_: &mut Editor| {})
            .build(k, layer);
    }
    if s.clock_send.done {
        let buttons = row().w_full().padding(16.0).justify_end().child(
            Button::new("OK")
                .variant(ButtonVariant::Contrast)
                .on_press(|s: &mut Editor| s.clock_send.done = false)
                .build(k)
                .key("clock-done-ok"),
        );
        let mut dialog = Dialog::new("clock-done", "Flash complete")
            .open(true)
            .width(460.0)
            .fit()
            .close_button(false)
            .click_outside(false);
        if s.clock_send.replug {
            dialog = dialog
                .description("Unplug the keyboard and plug it in again to see the new artwork.");
        }
        dialog
            .child(buttons)
            .on_close(|s: &mut Editor| s.clock_send.done = false)
            .build(k, layer);
    }
}

// ---------------------------------------------------------------- image list

fn image_row(s: &Editor, k: &Kit, j: usize) -> El {
    let img = &s.art.images[j];
    let (w, h) = (img.width() as f32, img.height() as f32);
    let scale = (64.0 / w).min(32.0 / h);
    let thumb = el()
        .size(w * scale, h * scale)
        .pixels(&s.surfaces[j])
        .image_filter(ImageFilter::Nearest);
    let selected = s.selected == j;
    let name = format!("{j:02}  {}", LAYOUT[j].name);
    let line = row()
        .key(format!("image-{j}"))
        .role("button")
        .label(name.clone())
        .w_full()
        .h(40.0)
        .px(8.0)
        .gap(10.0)
        .items_center()
        .radius(6.0)
        .on_press(move |s: &mut Editor| s.select(j))
        .child(el().size(64.0, 32.0).center().child(thumb))
        .child(
            text(name)
                .font(if selected { k.ty.ui_medium } else { k.ty.ui })
                .color(if selected {
                    k.c.text_base
                } else {
                    k.c.text_muted
                }),
        );
    if selected {
        line.fill(k.c.surface_raised_hover)
    } else {
        k.interactive(line)
    }
}

fn image_list(s: &Editor, k: &Kit) -> El {
    let scroll = s.list_scroll.clone();
    let mut list = col()
        .key(IMAGE_LIST)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(8.0)
        .pb(0.0)
        .gap(4.0)
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |at| scroll.set(at.offset));
    let mut i = 0;
    while i < IMAGE_COUNT {
        let group = LAYOUT[i].group;
        let start = i;
        while i < IMAGE_COUNT && LAYOUT[i].group == group {
            i += 1;
        }
        let slot = &LAYOUT[start];
        let title = format!(
            "{}  ({}x{})",
            group.label(),
            slot.width(),
            slot.stored_height
        );
        let open = !s.collapsed.contains(&start);
        let mut section = Collapsible::new(title, open)
            .ghost()
            .arrow_always()
            .on_toggle(
                move |s: &mut Editor| match s.collapsed.iter().position(|&g| g == start) {
                    Some(at) => {
                        s.collapsed.remove(at);
                    }
                    None => s.collapsed.push(start),
                },
            );
        if open {
            let mut rows = col().w_full().gap(2.0);
            for j in start..i {
                rows = rows.child(image_row(s, k, j));
            }
            section = section.child(rows);
        }
        list = list.child(section.build(k).key(format!("group-{start}")));
    }
    list.child(scroll_end(8.0 - 4.0))
}

// -------------------------------------------------------------- layers panel

/// The bottom row for an image with no background of its own: the Background image showing
/// through. It can be hidden, to see what is transparent, but not drawn on.
fn backdrop_row(s: &Editor, k: &Kit) -> El {
    row()
        .key("backdrop")
        .w_full()
        .h(30.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .child(
            Checkbox::new(s.backdrop_shown)
                .on_toggle(|s: &mut Editor| s.set_backdrop_shown(!s.backdrop_shown))
                .build(k)
                .key("backdrop-visible")
                .label("Show the Background image behind"),
        )
        .child(
            text("Background image")
                .font(k.ty.ui)
                .color(k.c.text_faint)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(text("behind").font(k.ty.small).color(k.c.text_faint))
}

fn layer_row(s: &Editor, k: &Kit, id: usize) -> El {
    let stack = s.stack();
    let selected = s.active_id() == id;
    let name = stack.name(id).to_string();
    let lead = match stack.layer(id) {
        Some(layer) => Checkbox::new(layer.visible)
            .on_toggle(move |s: &mut Editor| s.toggle_visible(id))
            .build(k)
            .key(format!("layer-visible-{id}"))
            .label(format!("Show {name}")),
        // The background is always shown.
        None => el().size(16.0, 16.0),
    };
    let mut detail = String::new();
    if let Some(layer) = stack.layer(id) {
        if layer.text.is_some() {
            detail = "text".to_string();
        }
        if layer.blend != Blend::Normal {
            detail = format!("{detail} {}", layer.blend.label())
                .trim()
                .to_string();
        }
        if layer.opacity < 100 {
            detail = format!("{detail} {}%", layer.opacity).trim().to_string();
        }
    } else {
        detail = "opaque".into();
    }
    let title = row()
        .key(format!("layer-{id}"))
        .role("button")
        .label(name.clone())
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .gap(8.0)
        .items_center()
        .on_press(move |s: &mut Editor| s.set_active(id))
        .child(
            text(name)
                .font(if selected { k.ty.ui_medium } else { k.ty.ui })
                .color(if selected {
                    k.c.text_base
                } else {
                    k.c.text_muted
                })
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(text(detail).font(k.ty.small).color(k.c.text_faint));
    let line = row()
        .w_full()
        .h(30.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .child(lead)
        .child(title);
    if selected {
        line.fill(k.c.surface_raised_hover)
    } else {
        k.interactive(line)
    }
}

fn layers_panel(s: &Editor, k: &Kit, layer: &mut Vec<El>) -> El {
    let stack = s.stack();
    let active = s.active_id();
    let top = stack.len() - 1;
    let buttons = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .child(button(
            k,
            "layer-add",
            "Add",
            "New transparent layer above the active one",
            true,
            |s, _| s.add_layer(),
        ))
        .child(button(
            k,
            "layer-delete",
            "Delete",
            "",
            active != BACKGROUND,
            |s, _| s.delete_layer(),
        ))
        .child(button(
            k,
            "layer-up",
            "Up",
            "",
            active != BACKGROUND && active < top,
            |s, _| s.move_layer(true),
        ))
        .child(button(k, "layer-down", "Down", "", active > 1, |s, _| {
            s.move_layer(false)
        }));

    let settings = match stack.layer(active) {
        Some(l) => {
            let names: Vec<&'static str> = Blend::ALL.iter().map(|b| b.label()).collect();
            let blend = Select::new("blend", &names)
                .label("Blend mode")
                .current(Some(l.blend.label()))
                .width(150.0)
                .open(s.open_select == Some("blend"))
                .on_toggle(|s: &mut Editor| {
                    s.open_select = if s.open_select == Some("blend") { None } else { Some("blend") }
                })
                .on_close(|s: &mut Editor| s.open_select = None)
                .on_choose(|s: &mut Editor, v: &str, _: &mut Tx| {
                    if let Some(b) = Blend::ALL.iter().find(|b| b.label() == v) {
                        s.set_blend(*b);
                    }
                    s.open_select = None;
                })
                .build(k, layer);
            let opacity = Slider::new("opacity", l.opacity as f32)
                .range(0.0..=100.0)
                .step(1.0)
                .label("Opacity")
                .hide_label()
                .width(110.0)
                .on_change(|s: &mut Editor, v: f32, done| {
                    s.set_opacity(v.round().clamp(0.0, 100.0) as u8, done)
                })
                .build(k);
            col()
                .w_full()
                .gap(8.0)
                .child(row().gap(8.0).items_center().child(label(k, "Blend").w(56.0)).child(blend))
                .child(
                    row()
                        .gap(8.0)
                        .items_center()
                        .child(label(k, "Opacity").w(56.0))
                        .child(opacity)
                        .child(
                            text(format!("{}%", l.opacity))
                                .key("opacity-value")
                                .font(k.ty.mono)
                                .color(k.c.text_muted),
                        ),
                )
        }
        None => col().w_full().child(
            text(if s.has_background() {
                "The background is opaque and always at the bottom. Add a layer to draw without changing it."
            } else {
                "No layers: only the Background image shows here. Add a layer to draw on."
            })
            .font(k.ty.small)
            .color(k.c.text_faint)
            .w_full()
            .wrap(),
        ),
    };

    // Top layer first, the background last.
    let mut rows = col()
        .key("layer-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(2.0)
        .scroll(ScrollSpec::default());
    for id in (1..stack.len()).rev() {
        rows = rows.child(layer_row(s, k, id));
    }
    rows = rows.child(if s.has_background() {
        layer_row(s, k, BACKGROUND)
    } else {
        backdrop_row(s, k)
    });
    col()
        .key("layers")
        .w_full()
        .h(LAYERS_H)
        .padding(8.0)
        .gap(8.0)
        .child(
            text(format!("Layers: {}", LAYOUT[s.selected].name))
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .w_full()
                .truncate(),
        )
        .child(buttons)
        .child(el().w_full().h(64.0).child(settings))
        .child(rows)
}

// --------------------------------------------------------------- editor pane

fn channel(k: &Kit, key: &'static str, name: &str, value: u16, max: u16, shift: u32) -> El {
    let mask = max << shift;
    row()
        .gap(6.0)
        .items_center()
        .child(
            text(format!("{name} {value:>2}"))
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .w(44.0),
        )
        .child(
            Slider::new(key, value as f32)
                .range(0.0..=max as f32)
                .step(1.0)
                .label(name)
                .hide_label()
                .width(110.0)
                .on_change(move |s: &mut Editor, v: f32, _| {
                    let v = (v.round() as u16).min(max);
                    s.set_color((s.color & !mask) | (v << shift));
                })
                .build(k),
        )
}

/// A 1..=`max` slider with its value written beside it.
fn amount(
    k: &Kit,
    key: &'static str,
    title: &str,
    value: u32,
    range: (u32, u32),
    set: fn(&mut Editor, u32),
) -> El {
    row()
        .gap(8.0)
        .items_center()
        .child(label(k, format!("{title} {value} px")).w(120.0))
        .child(
            Slider::new(key, value as f32)
                .range(range.0 as f32..=range.1 as f32)
                .step(1.0)
                .label(title)
                .hide_label()
                .width(140.0)
                .on_change(move |s: &mut Editor, v: f32, _| {
                    set(s, (v.round().max(0.0) as u32).clamp(range.0, range.1))
                })
                .build(k),
        )
}

/// The selected tool's settings, and a line saying how to use it.
fn tool_options(s: &Editor, k: &Kit, layer: &mut Vec<El>) -> El {
    let target = s.stack().name(s.active_id()).to_string();
    let controls = row().w_full().h(32.0).gap(12.0).items_center();
    let (controls, second): (El, El) = match s.tool {
        Tool::Pencil => (
            controls.child(amount(
                k,
                "pencil-size",
                "Size",
                s.pencil_size,
                (1, SIZE_MAX),
                |s, v| s.pencil_size = v,
            )),
            hint(k, format!("Drag to draw on “{target}”.")),
        ),
        Tool::Eraser => (
            controls.child(amount(
                k,
                "eraser-size",
                "Size",
                s.eraser_size,
                (1, SIZE_MAX),
                |s, v| s.eraser_size = v,
            )),
            hint(
                k,
                if s.active_id() == BACKGROUND {
                    "There is nothing to erase here: pick a layer.".to_string()
                } else {
                    format!("Drag to make “{target}” transparent again.")
                },
            ),
        ),
        Tool::Line => (
            controls.child(amount(
                k,
                "line-width",
                "Thickness",
                s.line_width,
                (1, SIZE_MAX),
                |s, v| s.set_line_width(v),
            )),
            hint(
                k,
                match s.draft {
                    Draft::Line { .. } => "Click where the line ends. Esc cancels.".to_string(),
                    _ => format!(
                        "Click where the line starts, then where it ends. Draws on “{target}”."
                    ),
                },
            ),
        ),
        Tool::Poly => (
            controls
                .child(amount(
                    k,
                    "poly-width",
                    "Thickness",
                    s.poly_width,
                    (1, SIZE_MAX),
                    |s, v| s.set_poly_width(v),
                ))
                .child(
                    Checkbox::new(s.poly_fill)
                        .label("Fill")
                        .on_toggle(|s: &mut Editor| s.set_poly_fill(!s.poly_fill))
                        .build(k)
                        .key("poly-fill"),
                ),
            hint(
                k,
                match &s.draft {
                    Draft::Poly { points } => format!(
                        "{} corner{} placed. Double-click to close the polygon. Esc cancels.",
                        points.len(),
                        if points.len() == 1 { "" } else { "s" }
                    ),
                    _ => format!("Click each corner; double-click to close. Draws on “{target}”."),
                },
            ),
        ),
        Tool::Text => {
            let font = Combobox::new("font", &s.font_combo, &s.font_options, |s: &mut Editor| {
                &mut s.font_combo
            })
            .label("Font")
            .placeholder("No fonts found")
            .search_placeholder("Search fonts")
            .current(s.font_family.as_deref())
            .width(240.0)
            .on_choose(|s: &mut Editor, id: &str, _| s.set_font(id))
            .build(k, layer);
            let load = button(
                k,
                "load-font",
                "Load font…",
                "Use a TTF or OTF file",
                true,
                |s, tx| s.load_font(tx),
            );
            let size = amount(
                k,
                "font-size",
                "Size",
                s.font_size,
                (FONT_SIZE_MIN, FONT_SIZE_MAX),
                |s, v| s.set_font_size(v),
            );
            let smooth = Checkbox::new(s.smooth_text)
                .label("Smooth edges")
                .on_toggle(|s: &mut Editor| s.set_smooth_text(!s.smooth_text))
                .build(k)
                .key("smooth");
            (
                controls.child(font).child(load),
                row()
                    .w_full()
                    .h(32.0)
                    .gap(16.0)
                    .items_center()
                    .child(size)
                    .child(smooth),
            )
        }
        Tool::Move => (
            controls.child(label(
                k,
                if s.active_id() == BACKGROUND {
                    "Only layers can be moved: pick one in the layers list.".to_string()
                } else {
                    format!("Drag on the canvas to move “{target}”.")
                },
            )),
            hint(
                k,
                if s.stack()
                    .layer(s.active_id())
                    .is_some_and(|l| l.text.is_some())
                {
                    "Text can go past the edge and come back whole.".to_string()
                } else {
                    "What leaves the image is cut off when the drag ends.".to_string()
                },
            ),
        ),
        Tool::Pick => (
            controls.child(label(
                k,
                "Click or drag to pick up the colour under the pointer.",
            )),
            hint(
                k,
                "Right click picks up a colour with any tool.".to_string(),
            ),
        ),
        Tool::Fill => (
            controls.child(label(
                k,
                format!("Click to fill an area of “{target}” with the colour."),
            )),
            hint(
                k,
                "On a layer, a transparent area counts as one colour.".to_string(),
            ),
        ),
    };
    let nothing_to_draw_on = s.active_id() == BACKGROUND && !s.has_background();
    let second = match (&s.tool, &s.draft) {
        (Tool::Pencil | Tool::Eraser | Tool::Line | Tool::Poly | Tool::Fill | Tool::Move, _)
            if nothing_to_draw_on =>
        {
            hint(k, "This image has no layers of its own yet: add one in the layers list.".to_string())
        }
        (Tool::Text, Draft::Text { editing: Some(_), .. }) => col().w_full().gap(4.0).child(second).child(hint(
            k,
            "Editing the text. Enter keeps the change; Esc drops it. Emptied, the layer is removed.".to_string(),
        )),
        (Tool::Text, Draft::Text { .. }) => col().w_full().gap(4.0).child(second).child(hint(
            k,
            "Type the text. Enter puts it on its own layer, where it stays editable; Esc cancels.".to_string(),
        )),
        (Tool::Text, _) => col().w_full().gap(4.0).child(second).child(hint(
            k,
            "Click where new text starts, or click text that is there to change it.".to_string(),
        )),
        _ => second,
    };
    // A fixed height, so the canvas doesn't jump when the tool changes.
    col()
        .key("tool-options")
        .w_full()
        .h(92.0)
        .gap(6.0)
        .child(controls)
        .child(second)
}

fn hint(k: &Kit, s: String) -> El {
    text(s)
        .key("hint")
        .font(k.ty.small)
        .color(k.c.text_faint)
        .w_full()
        .truncate()
}

fn tool_rows(s: &Editor, k: &Kit, layer: &mut Vec<El>) -> El {
    let tool = Tool::ALL.iter().position(|&t| t == s.tool);
    let tools = row().w_full().items_center().child(
        SegmentedControl::new(&Tool::LABELS, tool)
            .label("Tool")
            .fit()
            .on_pick(|s: &mut Editor, i, _| s.set_tool(Tool::ALL[i.min(Tool::ALL.len() - 1)]))
            .build(k)
            .key("tools"),
    );

    let c = s.color;
    let actual = rgb565::to_rgb888(c);
    let mut colour = row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(label(k, "Colour"))
        .child(
            el().key("swatch")
                .size(36.0, 20.0)
                .radius(3.0)
                .fill(rgb8(actual))
                .border(1.0, k.c.border_strong),
        )
        .child(
            text(format!(
                "{}  rgb({}, {}, {})",
                rgb565::hex565(c),
                actual[0],
                actual[1],
                actual[2]
            ))
            .key("colour-value")
            .font(k.ty.mono)
            .color(k.c.text_base),
        );
    if s.picker_rounded() {
        colour = colour.child(
            text("(picker colour rounded to RGB565)")
                .font(k.ty.small)
                .color(k.c.text_faint),
        );
    }
    let channels = row()
        .w_full()
        .gap(20.0)
        .items_center()
        .child(channel(k, "red", "R5", c >> 11, 31, 11))
        .child(channel(k, "green", "G6", (c >> 5) & 0x3f, 63, 5))
        .child(channel(k, "blue", "B5", c & 0x1f, 31, 0));
    col()
        .w_full()
        .gap(10.0)
        .child(tools)
        .child(tool_options(s, k, layer))
        .child(hline(k))
        .child(colour)
        .child(channels)
}

/// Zoom and grid, shown under the canvas beside the pixel readout.
fn view_controls(s: &Editor, k: &Kit) -> El {
    row()
        .gap(8.0)
        .items_center()
        .child(
            label(k, format!("Zoom {:.0}×", s.zoom))
                .key("zoom-value")
                .w(64.0),
        )
        .child(
            Slider::new("zoom", s.zoom)
                .range(ZOOM_MIN..=ZOOM_MAX)
                .step(1.0)
                .label("Zoom")
                .hide_label()
                .width(120.0)
                .on_change_tx(|s: &mut Editor, v: f32, _, tx| s.zoom_centred(v, tx))
                .build(k),
        )
        .child(
            Checkbox::new(s.fit)
                .label("Fit")
                .on_toggle(|s: &mut Editor| s.set_fit(!s.fit))
                .build(k)
                .key("fit"),
        )
        .child(
            Checkbox::new(s.grid)
                .label("Grid")
                .on_toggle(|s: &mut Editor| s.grid = !s.grid)
                .build(k)
                .key("grid"),
        )
}

/// Pixel grid and, for the images that store more rows than their header says, a line at the
/// header's last row.
fn overlay(s: &Editor, w: usize, h: usize) -> Option<Shape> {
    let z = s.zoom;
    let (cw, ch) = (w as f32 * z, h as f32 * z);
    let header_h = s.img().header_height();
    let grid = s.grid && z >= GRID_MIN_ZOOM;
    if !grid && header_h >= h {
        return None;
    }
    let mut shape = Shape::new();
    if grid {
        let ink = Color::WHITE.alpha(0.11);
        for x in 1..w {
            shape = shape.rect([x as f32 * z - 0.5, 0.0, 1.0, ch], ink);
        }
        for y in 1..h {
            shape = shape.rect([0.0, y as f32 * z - 0.5, cw, 1.0], ink);
        }
    }
    if header_h < h {
        let orange = rgb8([255, 160, 0]);
        shape = shape.rect([0.0, header_h as f32 * z - 0.5, cw, 1.0], orange);
    }
    Some(shape)
}

fn canvas_area(s: &Editor, k: &Kit) -> El {
    let img = s.img();
    let (w, h) = (img.width(), img.height());
    let (cw, ch) = (w as f32 * s.zoom, h as f32 * s.zoom);
    let mut surface = el()
        .key("canvas")
        .size(cw, ch)
        .pixels(&s.surfaces[s.selected])
        .image_filter(ImageFilter::Nearest)
        .cursor(s.canvas_cursor())
        .on_drag(|s: &mut Editor, d, _| {
            let cancelled = d.phase == Phase::Up && d.cancelled();
            s.pointer(d.phase, d.x, d.y, d.clicks, cancelled);
        })
        .on_secondary_press_local(|s: &mut Editor, p, _| s.pick_at(p.x, p.y))
        .on_pointer_move_local(|s: &mut Editor, p, _| s.hover_at(Some((p.x, p.y))))
        .on_hover_change(|s: &mut Editor, inside, _| {
            if !inside {
                s.hover_at(None);
            }
        });
    if let Some(shape) = overlay(s, w, h) {
        surface = surface.child(canvas(shape).absolute(0.0, 0.0).size(cw, ch));
    }
    // A one-point frame outside the image, so it never covers edge pixels. It is centred while
    // it is smaller than the viewport; `Editor::canvas_origin` says where, and anchored zooming
    // relies on the same numbers.
    let origin = s.canvas_origin(s.zoom);
    let outer = CANVAS_PAD + CANVAS_FRAME;
    let framed = el()
        .absolute(origin[0] - outer, origin[1] - outer)
        .size(cw + 2.0 * CANVAS_FRAME, ch + 2.0 * CANVAS_FRAME)
        .padding(CANVAS_FRAME)
        .fill(k.c.border_strong)
        .child(surface);
    let holder = el()
        .size(
            (cw + 2.0 * CANVAS_FRAME).max(s.viewport[2] - 2.0 * CANVAS_PAD),
            (ch + 2.0 * CANVAS_FRAME).max(s.viewport[3] - 2.0 * CANVAS_PAD),
        )
        .child(framed);
    let scroll = s.scroll.clone();
    el().key(CANVAS_SCROLL)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .radius(8.0)
        .fill(k.c.bg_deep)
        .padding(CANVAS_PAD)
        .scroll_xy()
        .on_scroll_offset(move |at| scroll.set(at.offset))
        .child(holder)
        .scroll_bars_xy(k)
        .on_layout(|s: &mut Editor, rect| s.set_viewport(rect))
}

fn editor_pane(s: &Editor, k: &Kit, layer: &mut Vec<El>) -> El {
    let i = s.selected;
    let slot = &LAYOUT[i];
    let img = s.img();
    let (w, h) = (img.width(), img.height());
    let header_h = img.header_height();
    let [x0, y0, x1, y1] = img.header;
    let mut info = format!(
        "{:02}  {} / {}   {}x{} px   header ({x0},{y0})-({x1},{y1})",
        i,
        slot.group.label(),
        slot.name,
        w,
        h
    );
    if header_h != h {
        info +=
            &format!("   note: header says {header_h} rows, {h} are stored (all rows editable)");
    }
    let readout = match s.hover {
        Some((x, y)) => {
            let c = img.get(x, y);
            let rgb = rgb565::to_rgb888(c);
            format!(
                "({x}, {y})  {}  rgb({}, {}, {})",
                rgb565::hex565(c),
                rgb[0],
                rgb[1],
                rgb[2]
            )
        }
        None => "Wheel: zoom.  Right click: pick.".into(),
    };
    col()
        .key("editor")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .padding(12.0)
        .gap(10.0)
        // A mouse wheel anywhere in the pane zooms; `Editor::wheel` lets trackpad scrolls through.
        .on_wheel(|s: &mut Editor, e, tx| s.wheel(e, tx))
        .on_layout(|s: &mut Editor, [x, y, _, _]| s.pane = [x, y])
        .child(tool_rows(s, k, layer))
        .child(
            text(info)
                .key("info")
                .font(k.ty.ui)
                .color(k.c.text_base)
                .w_full()
                .wrap(),
        )
        .child(canvas_area(s, k))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(
                    text(readout)
                        .key("readout")
                        .font(k.ty.mono)
                        .color(k.c.text_muted)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(view_controls(s, k)),
        )
}

// -------------------------------------------------------------- preview pane

#[allow(clippy::too_many_arguments)]
fn choice(
    s: &Editor,
    k: &Kit,
    layer: &mut Vec<El>,
    key: &'static str,
    title: &str,
    names: Vec<&'static str>,
    current: usize,
    set: fn(&mut PreviewState, usize),
) -> El {
    let options = names.clone();
    Select::new(key, &names)
        .label(title)
        .current(names.get(current).copied())
        .width(170.0)
        .open(s.open_select == Some(key))
        .on_toggle(move |s: &mut Editor| {
            s.open_select = if s.open_select == Some(key) {
                None
            } else {
                Some(key)
            }
        })
        .on_close(|s: &mut Editor| s.open_select = None)
        .on_choose(move |s: &mut Editor, v: &str, _: &mut Tx| {
            if let Some(i) = options.iter().position(|n| *n == v) {
                s.edit_preview(|p| set(p, i));
            }
            s.open_select = None;
        })
        .build(k, layer)
}

fn number(
    k: &Kit,
    key: &'static str,
    title: &str,
    value: u8,
    range: (u8, u8),
    set: fn(&mut PreviewState, u8),
) -> El {
    row()
        .gap(8.0)
        .items_center()
        .child(
            text(format!("{value:02}"))
                .font(k.ty.mono)
                .color(k.c.text_base)
                .w(22.0),
        )
        .child(
            Slider::new(key, value as f32)
                .range(range.0 as f32..=range.1 as f32)
                .step(1.0)
                .label(title)
                .hide_label()
                .width(96.0)
                .on_change(move |s: &mut Editor, v: f32, _| {
                    let v = (v.round() as u8).clamp(range.0, range.1);
                    s.edit_preview(|p| set(p, v));
                })
                .build(k),
        )
}

fn pair(a: El, b: El) -> El {
    row().gap(14.0).items_center().child(a).child(b)
}

fn field(k: &Kit, title: &str, control: El) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(label(k, title).w(76.0))
        .child(control)
}

/// Whose artwork the preview pane shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    Editor,
    Preset,
    Theme,
}

/// The whole screen as the keyboard would show it, and what state it is shown in: for the
/// editor's artwork, the chosen preset, or the face drawn from the theme.
fn preview_pane(s: &Editor, k: &Kit, layer: &mut Vec<El>, shown: Shown) -> El {
    let p = &s.preview;
    let editing = shown == Shown::Editor;
    let (title, surface) = match shown {
        Shown::Editor => ("Clock preview".to_string(), &s.preview_surface),
        Shown::Preset => (
            PRESETS[s.preset].name.to_string(),
            &s.preset_surfaces[s.preset],
        ),
        Shown::Theme => (PALETTES[s.face.palette].name.to_string(), &s.face.surface),
    };
    let names =
        |from: usize, n: usize| (from..from + n).map(|i| LAYOUT[i].name).collect::<Vec<_>>();
    let (hh, mm) = (p.time[0] * 10 + p.time[1], p.time[2] * 10 + p.time[3]);

    let connection = choice(
        s,
        k,
        layer,
        "connection",
        "Connection",
        names(idx::CONNECTION, 6),
        p.connection,
        |p, i| p.connection = i,
    );
    let indicators = row()
        .gap(16.0)
        .items_center()
        .child(
            Checkbox::new(p.indicator_a_on)
                .label("A on")
                .on_toggle(|s: &mut Editor| {
                    s.edit_preview(|p| p.indicator_a_on = !p.indicator_a_on)
                })
                .build(k)
                .key("indicator-a"),
        )
        .child(
            Checkbox::new(p.indicator_w_on)
                .label("W on")
                .on_toggle(|s: &mut Editor| {
                    s.edit_preview(|p| p.indicator_w_on = !p.indicator_w_on)
                })
                .build(k)
                .key("indicator-w"),
        );
    let battery = choice(
        s,
        k,
        layer,
        "battery",
        "Battery",
        names(idx::BATTERY, 7),
        p.battery,
        |p, i| p.battery = i,
    );
    let hour = number(k, "hour", "Hour", hh, (0, 23), |p, v| {
        p.time[0] = v / 10;
        p.time[1] = v % 10;
    });
    let minute = number(k, "minute", "Minute", mm, (0, 59), |p, v| {
        p.time[2] = v / 10;
        p.time[3] = v % 10;
    });
    let am_pm = SegmentedControl::new(&["AM", "PM"], Some(p.pm as usize))
        .label("AM or PM")
        .width(Some(96.0))
        .on_pick(|s: &mut Editor, i, _| s.edit_preview(|p| p.pm = i == 1))
        .build(k)
        .key("am-pm");
    let day = number(k, "day", "Day", p.day, (1, 31), |p, v| p.day = v);
    let month = choice(
        s,
        k,
        layer,
        "month",
        "Month",
        names(idx::MONTH, 12),
        (p.month as usize).saturating_sub(1),
        |p, i| p.month = i as u8 + 1,
    );

    let mut pane = col()
        .key("preview")
        .w(PREVIEW_W + 32.0)
        .h_full()
        .padding(16.0)
        .pb(0.0)
        .gap(10.0)
        .scroll(ScrollSpec::default())
        .child(text(title).key("preview-title").font(k.ty.body_medium).color(k.c.text_base))
        .child(
            el().key("clock")
                .size(PREVIEW_W, PREVIEW_H)
                .pixels(surface)
                .image_filter(ImageFilter::Nearest),
        )
        .child(
            text("Time digits 2-4 (x=48, 96, 128) and the second date digit (x=208) are reconstructed positions.")
                .font(k.ty.small)
                .color(k.c.text_faint)
                .w_full()
                .wrap(),
        );
    if let Some(warning) = s.repeat_warning.as_ref().filter(|_| editing) {
        pane = pane.child(
            text(warning.clone())
                .key("repeat-warning")
                .font(k.ty.small)
                .color(rgb8([230, 160, 40]))
                .w_full()
                .wrap(),
        );
    }
    let pane = pane
        .child(hline(k))
        .child(field(k, "Connection", pair(connection, indicators)))
        .child(field(k, "Battery", battery))
        .child(field(k, "Time", pair(pair(hour, minute), am_pm)))
        .child(field(k, "Date", pair(day, month)));
    if !editing {
        return pane.child(scroll_end(16.0 - 10.0));
    }
    pane.child(hline(k))
        .child(
            ColorPicker::new(s.picker)
                .label("Drawing colour")
                .size(PREVIEW_W, 140.0)
                .on_change(|s: &mut Editor, hsv, _| s.set_picker(hsv))
                .build(k)
                .key("picker"),
        )
        .child(scroll_end(16.0 - 10.0))
}

/// The bottom padding of a page that scrolls, as its last child. A scroll container's own
/// bottom padding is not part of what it scrolls over, so the last thing on a long page would
/// touch the edge: the pages give that padding up (`.pb(0.0)`) and end with this. In a
/// container with a gap, the gap before it counts towards the padding.
pub fn scroll_end(pad: f32) -> El {
    el().w(1.0).h(pad)
}

// ------------------------------------------------------- status bar, dialogs

fn status_bar(s: &Editor, k: &Kit) -> El {
    let mut bar = row()
        .key("status")
        .w_full()
        .h(STATUS_H)
        .px(12.0)
        .gap(12.0)
        .items_center()
        .child(
            text(s.status.clone())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .shrink()
                .truncate(),
        );
    if s.dirty {
        bar = bar.child(
            text("• unsaved changes")
                .key("unsaved")
                .font(k.ty.ui)
                .color(rgb8([230, 160, 40])),
        );
    }
    bar
}

fn dialogs(s: &Editor, k: &Kit, layer: &mut Vec<El>) {
    if s.pending.is_some() {
        let buttons = row()
            .w_full()
            .padding(16.0)
            .justify_end()
            .gap(8.0)
            .child(
                Button::new("Cancel")
                    .on_press(|s: &mut Editor| s.pending = None)
                    .build(k)
                    .key("unsaved-cancel"),
            )
            .child(
                Button::new("Discard changes")
                    .variant(ButtonVariant::Danger)
                    .on_press_tx(|s: &mut Editor, tx| s.confirm_pending(tx))
                    .build(k)
                    .key("unsaved-discard"),
            );
        Dialog::new("unsaved-dialog", "Unsaved changes")
            .open(true)
            .description("The current artwork has changes that have not been saved. Discard them?")
            .width(420.0)
            .fit()
            .child(buttons)
            .on_close(|s: &mut Editor| s.pending = None)
            .build(k, layer);
    }
    if let Some((title, body)) = &s.message {
        let ok = row().w_full().padding(16.0).justify_end().child(
            Button::new("OK")
                .on_press(|s: &mut Editor| s.message = None)
                .build(k)
                .key("message-ok"),
        );
        Dialog::new("message-dialog", title.clone())
            .open(true)
            .description(body.clone())
            .width(460.0)
            .fit()
            .child(ok)
            .on_close(|s: &mut Editor| s.message = None)
            .build(k, layer);
    }
}
