// On Windows a release build is a window alone: no console opens beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod debug;
mod firmware;
mod home;
mod images;
mod keys;
mod lighting;
mod loading;
mod macros;
mod startup;
mod studio;
mod timesync;
mod ui;
mod via;

use app::Editor;
use gmk87_assets::usb;
use rune::{App, AppSpec, Waker};

const WINDOW: (f32, f32) = (1485.0, 880.0);

type Scene = (&'static str, fn(&mut Editor));

/// Named states for headless snapshots: `gmk87-asset-editor --snap out.png --scene digit`.
const SCENES: &[Scene] = &[
    ("digit", |s| {
        clock_editor(s);
        s.select(gmk87_assets::artwork::idx::TIME_DIGIT + 7);
        s.set_zoom(10.0);
    }),
    ("indicator-w", |s| {
        clock_editor(s);
        s.select(gmk87_assets::artwork::idx::IND_W_ON);
        s.set_zoom(12.0);
    }),
    ("unsaved", |s| {
        clock_editor(s);
        s.select(gmk87_assets::artwork::idx::COLON);
        s.set_zoom(12.0);
        s.pointer(rune::Phase::Down, 30.0, 30.0, 1, false);
        s.pointer(rune::Phase::Move, 150.0, 200.0, 1, false);
        s.pointer(rune::Phase::Up, 150.0, 200.0, 1, false);
        s.pending = Some(app::Pending::Reset);
    }),
    // Two layers over the background, one blended, and a polygon half drawn.
    ("layers", |s| {
        clock_editor(s);
        use rune::Phase::{Down, Up};
        s.set_zoom(3.0);
        s.add_layer();
        s.set_color(0xF800);
        s.pencil_size = 6;
        s.pointer(Down, 60.0, 60.0, 1, false);
        s.pointer(rune::Phase::Move, 420.0, 300.0, 1, false);
        s.pointer(Up, 420.0, 300.0, 1, false);
        s.add_layer();
        s.set_blend(gmk87_assets::layers::Blend::Screen);
        s.set_opacity(60, true);
        s.set_color(0x07FF);
        s.set_tool(app::Tool::Poly);
        s.poly_width = 3;
        for (x, y) in [(120.0, 240.0), (300.0, 90.0), (540.0, 210.0)] {
            s.pointer(Down, x, y, 1, false);
            s.pointer(Up, x, y, 1, false);
        }
        s.hover_at(Some((480.0, 330.0)));
    }),
    // A digit with the Background image hidden, so its transparent area shows as a chequerboard.
    ("transparent", |s| {
        clock_editor(s);
        s.select(gmk87_assets::artwork::idx::TIME_DIGIT + 4);
        s.set_backdrop_shown(false);
    }),
    // The Home tab after a read of the development keyboard (the records in specs/usb-comms.md).
    ("home", |s| {
        s.keyboard.info = Some(sample_info());
        s.keyboard.read_at = Some("20:15:30".into());
        s.keyboard.reading = app::Reading::Done;
    }),
    // The Home tab with no keyboard plugged in.
    ("home-missing", |s| {
        let failure = usb::Failure::at(usb::UsbError::NotFound, usb::Stage::Connect);
        s.keyboard.reading = app::Reading::Failed(failure);
    }),
    // The Lighting tab with its preview some way into an effect.
    ("lighting", |s| light_scene(s, 1, true, 400)),
    ("lighting-vortex", |s| light_scene(s, 3, true, 400)),
    ("lighting-rain", |s| light_scene(s, 15, false, 1500)),
    ("lighting-stone", |s| {
        light_scene(s, 8, true, 100);
        s.press_light(0x36);
        let draft = s.lighting.draft;
        s.lighting.sim.run(75, &draft);
    }),
    // The Startup tab before a GIF is opened.
    ("startup-empty", |s| s.section = app::Section::Startup),
    // The Startup tab with a GIF: the file named by GMK87_SCENE_GIF, or a drawn one.
    ("startup", |s| startup_scene(s, 90)),
    // Fewer frames than the keyboard plays, and a closer crop.
    ("startup-few", |s| {
        startup_scene(s, 12);
        s.startup.set_zoom(2.0);
        s.startup.click_frame(3, false);
        s.startup.set_slot(20);
    }),
    // The question before sending, and the job under way.
    ("startup-ask", |s| {
        startup_scene(s, 90);
        s.startup.asking = true;
    }),
    ("startup-sending", |s| {
        startup_scene(s, 90);
        s.startup.started(startup::Task::Send);
        s.startup.progress(usb::Progress::Data {
            done: 930_000,
            total: 2_203_200,
        });
    }),
    // The Startup tab with the animation the keyboard came with opened.
    ("startup-default", |s| {
        s.section = app::Section::Startup;
        s.keyboard.info = Some(sample_info());
        s.keyboard.reading = app::Reading::Done;
        s.open_default_startup();
        s.startup.set_playing(false);
    }),
    // The Time sync tab with a keyboard read, and the question before the clock artwork is sent.
    ("time-sync", |s| {
        s.section = app::Section::TimeSync;
        s.keyboard.info = Some(sample_info());
        s.keyboard.reading = app::Reading::Done;
    }),
    ("clock-ask", |s| {
        clock_editor(s);
        s.clock_send.asking = true;
    }),
    // The Clock tab as it opens: the presets, with one chosen; and the question before it is sent.
    ("clock-presets", |s| {
        s.section = app::Section::Clock;
        s.select_preset(4);
    }),
    // The Theme mode: a face drawn from a colour theme and a font.
    ("clock-theme", |s| {
        s.section = app::Section::Clock;
        s.clock_mode = app::ClockMode::Theme;
        s.edit_face(|face| (face.palette, face.accent) = (4, 0));
    }),
    ("clock-presets-ask", |s| {
        s.section = app::Section::Clock;
        s.select_preset(1);
        s.clock_send.asking = true;
    }),
    // The clock artwork went through.
    ("clock-done", |s| {
        s.section = app::Section::Clock;
        s.select_preset(1);
        s.clock_send.done = true;
    }),
    // The Keys tab: before the key map is read; read, with changes; the question before they
    // are written; the key tester with some keys seen and two down.
    ("keys-empty", |s| {
        s.section = app::Section::Keys;
        s.keyboard.info = Some(sample_info());
    }),
    ("keys", keys_scene),
    ("keys-ask", |s| {
        keys_scene(s);
        s.keys.set(
            usb::via::KeyAddr::new(1, 0, 1).expect("on the board"),
            usb::via::Keycode(0x5F8A),
            usb::via::Firmware::V0112,
        );
        s.via.asking = Some(via::Task::WriteKeys);
    }),
    ("keys-test", |s| {
        keys_scene(s);
        s.keys.edits.clear();
        s.keys.selected = None;
        s.via.task = Some(via::Task::Test);
        let mut bytes = [0u8; 30];
        for (row, col) in [
            (1u8, 1u8),
            (1, 2),
            (1, 3),
            (2, 1),
            (2, 2),
            (3, 1),
            (3, 2),
            (3, 3),
            (0, 14),
        ] {
            bytes[usize::from(row) * 2 + usize::from(col < 8)] |= 1 << (col % 8);
            s.keys.tested(usb::via::MatrixState(bytes));
            bytes = [0u8; 30];
        }
        bytes[3 * 2 + 1] |= 1 << 2;
        bytes[0] |= 1 << 6;
        s.keys.tested(usb::via::MatrixState(bytes));
        s.keys.turns = [3, 5];
    }),
    ("macros", macros_scene),
    ("macros-ask", |s| {
        macros_scene(s);
        s.macros.edits[3] = rune::TextEdit::new("Hello there{Tab}");
        s.via.asking = Some(via::Task::WriteMacros);
    }),
    // The program as it opens: the settings read, the key map on its way.
    ("loading", |s| {
        s.keyboard.info = Some(sample_info());
        s.keyboard.reading = app::Reading::Done;
        s.loading = Some(loading::Loading {
            stage: loading::Stage::Keys,
        });
        s.via.task = Some(via::Task::ReadKeys);
        s.via.steps = Some((17, 38));
    }),
    // The Debug tab with the frame-time bytes held.
    ("debug", |s| {
        s.section = app::Section::Debug;
        s.keyboard.info = Some(sample_info());
        s.keyboard.reading = app::Reading::Done;
        s.keyboard.read_at = Some("12:48:30".into());
        s.debug.pinned = Some((debug::Block::Settings, 43));
    }),
    // The Firmware tab: a keyboard on V0112 with an older build chosen; the question before a
    // flash; a flash under way; one that went through, before the keyboard is read again.
    ("firmware", firmware_scene),
    ("firmware-ask", |s| {
        firmware_scene(s);
        s.flasher.asking = Some(firmware::Ask::Flash);
    }),
    ("firmware-flashing", |s| {
        firmware_scene(s);
        s.flasher.doing = Some(firmware::Doing::Flash(usb::update::Release::V0111));
        let elapsed = std::time::Duration::from_secs(19);
        s.flasher.progress = Some(usb::update::UpdateProgress::Data {
            reports: 1312,
            total: 2914,
            elapsed,
        });
    }),
    ("firmware-done", |s| {
        firmware_scene(s);
        let was = usb::update::Running {
            version: 0,
            crc: usb::update::Release::V0112.crc(),
        };
        let flashed = usb::update::Flashed {
            release: usb::update::Release::V0111,
            was,
            took: std::time::Duration::from_secs(43),
        };
        s.update_event(usb::UpdateEvent::Flashed {
            flashed,
            now: Some(0x0111),
        });
        if let Some(found) = s.keyboard.info.as_mut().and_then(|info| info.usb.as_mut()) {
            found.firmware_version = 0x0111;
        }
    }),
    // The Images tab: nothing opened; slot 0 alone at the keyboard's length; both slots; a
    // plan that cannot be sent; the question before an upload.
    ("images-empty", |s| images_scene(s, None, None)),
    ("images", |s| images_scene(s, Some(13), None)),
    ("images-both", |s| {
        images_scene(s, Some(40), Some(24));
        s.images.slots[1].studio.set_zoom(1.8);
        s.set_image_show(usb::DisplayMode::Slot0);
    }),
    ("images-blocked", |s| images_scene(s, None, Some(24))),
    ("images-ask", |s| {
        images_scene(s, Some(46), Some(44));
        (s.images.asking, s.images.accepted) = (true, false);
    }),
    ("images-done", |s| {
        images_scene(s, Some(46), Some(44));
        s.images.replaced = Some(images::Kind::Both);
    }),
    // The Images tab with the images the keyboard came with opened in both slots.
    ("images-default", |s| {
        images_scene(s, None, None);
        s.open_default_images(&[0, 1]);
        for slot in &mut s.images.slots {
            slot.studio.set_playing(false);
        }
    }),
    // Text on the Background image running behind all four time digits.
    ("repeat", |s| {
        clock_editor(s);
        s.set_tool(app::Tool::Text);
        s.set_font_size(22);
        s.pointer(rune::Phase::Down, 20.0, 150.0, 1, false);
        s.pointer(rune::Phase::Up, 20.0, 150.0, 1, false);
        let key = rune::Key::Text("VCCVCCVCCVCC".into());
        s.type_text(&rune::KeyEvent {
            key,
            mods: rune::Mods::default(),
        });
        s.finish_draft();
    }),
    // Text being typed with the text tool.
    ("text", |s| {
        clock_editor(s);
        s.set_zoom(3.0);
        s.set_tool(app::Tool::Text);
        s.set_font_size(28);
        s.pointer(rune::Phase::Down, 90.0, 120.0, 1, false);
        s.pointer(rune::Phase::Up, 90.0, 120.0, 1, false);
        for word in ["GMK", "87"] {
            let key = rune::Key::Text(word.into());
            s.type_text(&rune::KeyEvent {
                key,
                mods: rune::Mods::default(),
            });
        }
    }),
];

fn app() -> App<Editor> {
    let spec = AppSpec::<Editor> {
        min_size: Some((1425.0, 760.0)),
        scenes: SCENES,
        setup: Some(setup),
        poll: Some(app::poll),
        ..AppSpec::new(app::TITLE, WINDOW, Editor::new, ui::view)
    };
    App::new(spec)
        .on_key_capture(app::on_key)
        .on_close_request(app::on_close_request)
}

/// The Keys tab with the factory key map read, a key chosen and two changes waiting.
fn keys_scene(s: &mut Editor) {
    use usb::via::{Dialect, Firmware, KeyAddr, Keycode, Keymap};
    s.section = app::Section::Keys;
    s.keyboard.info = Some(sample_info());
    s.via.dialect = Some(Dialect {
        firmware: Firmware::V0112,
        protocol: 11,
    });
    s.keys.map = Some(Keymap::factory());
    let at = |row, col| KeyAddr::new(0, row, col).expect("on the board");
    s.keys.set(at(3, 0), Keycode(0x00E0), Firmware::V0112);
    s.keys.set(at(7, 1), Keycode(0x00AB), Firmware::V0112);
    s.keys.selected = Some((3, 0));
    s.keys.group = 4;
}

/// The Firmware tab with a keyboard that runs V0112 and has said so, and V0111 chosen.
fn firmware_scene(s: &mut Editor) {
    use usb::update::{Release, Running};
    s.section = app::Section::Firmware;
    s.keyboard.info = Some(sample_info());
    s.keyboard.reading = app::Reading::Done;
    s.flasher.selected = Release::V0111;
    s.flasher.running = Some(Running {
        version: 0,
        crc: Release::V0112.crc(),
    });
}

/// The Macros tab with three macros read.
fn macros_scene(s: &mut Editor) {
    use usb::via::{MacroBuffer, macros};
    s.section = app::Section::Macros;
    s.keyboard.info = Some(sample_info());
    let texts = [
        "Kind regards",
        "{+LeftCtrl}c{-LeftCtrl}{100ms}{+LeftCtrl}v{-LeftCtrl}",
        "git status{Enter}",
    ];
    let bytes: Vec<Vec<u8>> = texts
        .iter()
        .map(|t| macros::encode(&macros::parse(t).expect("a macro")).expect("a macro"))
        .collect();
    let buffer = MacroBuffer::from_macros(&bytes).expect("they fit");
    s.macros_arrived(&buffer, false);
    s.status = "Macros read".into();
}

/// The Lighting tab with an effect chosen and its preview `ms` into it, standing still.
/// The Clock tab with the editor showing.
fn clock_editor(s: &mut Editor) {
    s.section = app::Section::Clock;
    s.clock_mode = app::ClockMode::Custom;
}

fn light_scene(s: &mut Editor, effect: u8, rainbow: bool, ms: u32) {
    s.section = app::Section::Lighting;
    s.lighting.playing = false;
    s.lighting.draft.set_backlight_effect(effect);
    s.lighting.draft.set_backlight_rainbow(rainbow);
    if !rainbow {
        s.lighting.draft.set_backlight_wheel(27);
        s.lighting
            .draft
            .set_backlight_rgb(gmk87_assets::lights::WHEEL[27]);
    }
    s.lighting.draft.set_indicator_rainbow(true);
    let draft = s.lighting.draft;
    s.lighting.sim.run(ms, &draft);
}

/// A GIF's worth of pictures drawn here: colour bands that slide, with a disc crossing them and
/// a bar along the top that grows with the frame number.
fn drawn_clip(frames: usize, width: usize, height: usize) -> gmk87_assets::clip::Clip {
    use gmk87_assets::clip::{Clip, Picture};
    let bands: [[u8; 3]; 6] = [
        [230, 60, 70],
        [240, 160, 40],
        [240, 220, 60],
        [70, 190, 110],
        [60, 140, 230],
        [150, 90, 210],
    ];
    let pictures = (0..frames).map(|f| {
        let t = f as f32 / frames as f32;
        let (cx, cy, r) = (
            width as f32 * (0.15 + 0.7 * t),
            height as f32 * 0.55,
            height as f32 * 0.18,
        );
        let mut rgb = Vec::with_capacity(width * height * 3);
        for y in 0..height {
            for x in 0..width {
                let band = ((x as f32 / width as f32 + t) * 6.0) as usize % 6;
                let disc = (x as f32 - cx).hypot(y as f32 - cy) < r;
                let bar = y < height / 12 && x * frames <= (f + 1) * width;
                rgb.extend(if disc || bar {
                    [250, 250, 250]
                } else {
                    bands[band]
                });
            }
        }
        Picture { width, height, rgb }
    });
    Clip {
        frames: pictures.collect(),
        delays_ms: vec![40; frames],
        size: (width, height),
        left_out: 0,
    }
}

/// The Images tab with a keyboard connected and drawn GIFs of these many frames in the slots.
fn images_scene(s: &mut Editor, slot0: Option<usize>, slot1: Option<usize>) {
    s.section = app::Section::Images;
    let info = sample_info();
    let record = info.config;
    s.keyboard.info = Some(info);
    s.keyboard.reading = app::Reading::Done;
    for (i, frames) in [slot0, slot1].into_iter().enumerate() {
        if let Some(frames) = frames {
            s.images.show_clip(
                i,
                Some(&record),
                &format!("drawn-{i}.gif"),
                drawn_clip(
                    frames,
                    if i == 0 { 400 } else { 320 },
                    if i == 0 { 300 } else { 180 },
                ),
            );
            s.images.slots[i].studio.set_playing(false);
        }
    }
}

/// The Startup tab with a GIF on it, standing still, and a keyboard connected.
fn startup_scene(s: &mut Editor, frames: usize) {
    s.section = app::Section::Startup;
    s.keyboard.info = Some(sample_info());
    s.keyboard.reading = app::Reading::Done;
    let file = std::env::var_os("GMK87_SCENE_GIF").map(std::path::PathBuf::from);
    let read = file
        .as_ref()
        .and_then(|path| gmk87_assets::clip::decode_gif(&std::fs::read(path).ok()?).ok());
    match (file, read) {
        (Some(path), Some(clip)) => s.startup.show_clip(
            &path.file_name().unwrap_or_default().to_string_lossy(),
            clip,
        ),
        _ => s
            .startup
            .show_clip("drawn.gif", drawn_clip(frames, 400, 300)),
    }
    s.startup.set_playing(false);
}

/// A read of the development keyboard, for snapshots and tests: the device block and the
/// settings record listed in specs/usb-comms.md, with what the USB device list says about it.
fn sample_info() -> usb::Info {
    let config = "001108000000ff00682a00000000000000000200ff00000000000000010902000600491059180403122600640001111e000bffffffffffffffffffffffffffff";
    usb::Info {
        device: usb::DeviceBlock::from_bytes(usb::mock::MockKeyboard::new().device_block),
        config: usb::ConfigRecord::from_hex(config).expect("the sample record"),
        usb: Some(usb::Found {
            path: "/dev/hidraw4".into(),
            firmware_version: 0x0112,
            manufacturer: Some("RDR".into()),
            product: Some("ZUOYA GMK87".into()),
            interface: Some(3),
        }),
    }
}

/// Connects the editor to the real keyboard and reads what every tab shows, behind the loading
/// screen. Not in the tests and not for a headless snapshot: those must never open a device.
fn setup(s: &mut Editor, wake: Waker) {
    s.set_waker(wake.clone());
    let headless = std::env::args().any(|a| a == "--snap" || a == "--tree");
    if cfg!(test) || headless {
        return;
    }
    let backups = app::data_dir().join("backups");
    s.resume_session(app::data_dir().join("session.json"));
    s.check_pending_restore(&backups);
    let worker = usb::Worker::spawn_all(
        Box::new(usb::transport::open),
        usb::ViaAccess::usb(),
        usb::UpdateAccess::usb(),
        wake,
        backups,
        Box::new(app::local_now),
    );
    s.attach_keyboard(worker);
    s.load_keyboard();
}

/// The id the window reports to the desktop (Wayland `app_id`, X11 `WM_CLASS`). A desktop takes
/// the app's name and icon from the desktop entry of this name, which the Linux package carries
/// (`packaging/linux`); with no such entry installed it shows "Unknown".
const APP_ID: &str = "gmk87-configurator";

fn main() {
    rune::set_app_id(APP_ID);
    app().run();
}

/// These drive the real view through Rune's headless runtime: no window or display needed.
#[cfg(test)]
mod tests {
    use super::*;
    use gmk87_assets::artwork::{Artwork, idx};
    use gmk87_assets::project;
    use rune::{
        CloseResponse, Cursor, Env, FileDialogKind, Key, KeyEvent, Mods, Runtime, WheelEvent,
    };

    /// The app as it opens: on the Home tab, with no keyboard attached.
    fn start_home() -> Runtime<Editor> {
        let mut rt = app().headless_runtime(
            WINDOW,
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        rt
    }

    /// The app on the Clock tab, with the editor showing.
    fn start() -> Runtime<Editor> {
        let mut rt = start_home();
        rt.update(|s, tx| {
            s.set_section(app::Section::Clock, tx);
            s.set_clock_mode(app::ClockMode::Custom, tx);
        });
        settle(&mut rt);
        rt
    }

    /// Opens the Clock tab and its editor.
    fn open_editor(rt: &mut Runtime<Editor>) {
        open_section(rt, app::Section::Clock);
        rt.update(|s, tx| s.set_clock_mode(app::ClockMode::Custom, tx));
        settle(rt);
    }

    fn settle(rt: &mut Runtime<Editor>) {
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn click(rt: &mut Runtime<Editor>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element `{key}`"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }

    fn command(rt: &mut Runtime<Editor>, c: char, shift: bool) {
        let mods = Mods {
            cmd: true,
            ctrl: true,
            shift,
            ..Mods::default()
        };
        rt.key(KeyEvent {
            key: Key::Command(c),
            mods,
        });
        settle(rt);
    }

    /// Select the colon image and drag the pencil across it.
    fn draw(rt: &mut Runtime<Editor>) {
        rt.update(|s, _| s.select(idx::COLON));
        settle(rt);
        let (x, y) = rt.find("canvas").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x + 20.0, y + 30.0);
        rt.pointer_up(x + 20.0, y + 30.0);
        settle(rt);
    }

    #[test]
    fn a_pencil_drag_paints_and_ctrl_z_and_ctrl_y_step_through_it() {
        let mut rt = start();
        let original = rt.state.art.clone();
        draw(&mut rt);
        let painted = rt.state.art.clone();
        assert_ne!(painted, original, "the drag changed pixels");
        let white = |art: &Artwork| {
            art.images[idx::COLON]
                .pixels
                .iter()
                .filter(|&&p| p == 0xFFFF)
                .count()
        };
        assert!(
            white(&painted) > white(&original) + 3,
            "a line in the drawing colour"
        );
        assert!(rt.state.dirty && rt.state.history.can_undo());
        assert!(rt.find("unsaved").is_some(), "the status bar says so");

        command(&mut rt, 'z', false);
        assert_eq!(rt.state.art, original);
        assert!(
            !rt.state.dirty,
            "undoing back to the saved artwork is clean again"
        );

        command(&mut rt, 'y', false);
        assert_eq!(rt.state.art, painted);
        command(&mut rt, 'z', false);
        command(&mut rt, 'z', true);
        assert_eq!(rt.state.art, painted, "Ctrl+Shift+Z redoes too");
    }

    /// Select the 88x32 "2.4G" icon at zoom 4, which fits the canvas area whole.
    fn icon(rt: &mut Runtime<Editor>) {
        rt.update(|s, _| {
            s.select(idx::CONNECTION);
            s.set_zoom(4.0);
        });
        settle(rt);
    }

    /// The window point at the middle of image pixel (px, py).
    fn at(rt: &Runtime<Editor>, px: i32, py: i32) -> (f32, f32) {
        let (cx, cy) = rt.find("canvas").unwrap();
        let s = &rt.state;
        let (w, h) = (s.img().width() as f32, s.img().height() as f32);
        (
            cx + (px as f32 + 0.5 - w / 2.0) * s.zoom,
            cy + (py as f32 + 0.5 - h / 2.0) * s.zoom,
        )
    }

    /// A single click on an image pixel, long enough after the last not to pair with it.
    fn tap(rt: &mut Runtime<Editor>, px: i32, py: i32) {
        let (x, y) = at(rt, px, py);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn double_tap(rt: &mut Runtime<Editor>, px: i32, py: i32) {
        let (x, y) = at(rt, px, py);
        rt.pointer_move(x, y);
        for _ in 0..2 {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        }
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn typed(rt: &mut Runtime<Editor>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(rt);
    }

    fn pixel(rt: &Runtime<Editor>, x: usize, y: usize) -> u16 {
        rt.state.img().get(x, y)
    }

    const INK: u16 = 0xF81F;

    #[test]
    fn the_mouse_wheel_zooms_in_the_editor_pane_and_a_trackpad_scroll_does_not() {
        let mut rt = start();
        icon(&mut rt);
        let (x, y) = rt.find("canvas").unwrap();
        rt.wheel_event(WheelEvent::new(0.0, 120.0).at(x, y).notch(true));
        settle(&mut rt);
        assert_eq!(rt.state.zoom, 5.0, "wheel up zooms in");
        rt.wheel_event(WheelEvent::new(0.0, -120.0).at(x, y).notch(true));
        rt.wheel_event(WheelEvent::new(0.0, -120.0).at(x, y).notch(true));
        settle(&mut rt);
        assert_eq!(rt.state.zoom, 3.0, "and down zooms out");

        rt.wheel_event(WheelEvent::new(0.0, -30.0).at(x, y).precise(true));
        settle(&mut rt);
        assert_eq!(rt.state.zoom, 3.0, "a trackpad scroll pans instead");

        // Outside the editor pane the wheel scrolls as usual.
        let (lx, ly) = rt.find("image-3").unwrap();
        rt.wheel_event(WheelEvent::new(0.0, -120.0).at(lx, ly).notch(true));
        settle(&mut rt);
        assert_eq!(rt.state.zoom, 3.0);

        rt.update(|s, tx| {
            s.set_zoom(app::ZOOM_MAX);
            assert!(s.wheel(WheelEvent::new(0.0, 120.0), tx));
            assert_eq!(s.zoom, app::ZOOM_MAX, "it stops at the limits");
        });
    }

    /// The image point under a window point, in image pixels.
    fn under(rt: &Runtime<Editor>, x: f32, y: f32) -> (f32, f32) {
        let (cx, cy) = rt.find("canvas").unwrap();
        let s = &rt.state;
        let (w, h) = (s.img().width() as f32, s.img().height() as f32);
        ((x - cx) / s.zoom + w / 2.0, (y - cy) / s.zoom + h / 2.0)
    }

    #[test]
    fn the_canvas_opens_fitted_to_its_viewport_and_refits_until_zoomed_by_hand() {
        let mut rt = start();
        settle(&mut rt);
        let s = &rt.state;
        assert!(s.fit);
        let [vx, vy, vw, vh] = s.viewport;
        assert!(
            vw > 100.0 && vh > 100.0,
            "the viewport reported its size: {:?}",
            s.viewport
        );
        let (w, h) = (
            s.img().width() as f32 * s.zoom,
            s.img().height() as f32 * s.zoom,
        );
        assert!(
            w < vw && h < vh,
            "all {w}x{h} of the canvas shows in {vw}x{vh}"
        );
        let more = s.zoom + 1.0;
        assert!(
            s.img().width() as f32 * more > vw - 34.0 || s.img().height() as f32 * more > vh - 34.0,
            "and one step more would not"
        );
        // Centred in the viewport.
        let (cx, cy) = rt.find("canvas").unwrap();
        assert!((cx - (vx + vw / 2.0)).abs() <= 1.0 && (cy - (vy + vh / 2.0)).abs() <= 1.0);

        // A smaller image is shown larger.
        let background = rt.state.zoom;
        click(&mut rt, "image-3");
        assert!(
            rt.state.zoom > background,
            "88x32 fits at a higher zoom than 240x135"
        );
        assert_eq!(Some(rt.state.zoom), rt.state.fit_zoom());

        // A zoom set by hand stays, until Fit is ticked again.
        let (x, y) = rt.find("canvas").unwrap();
        rt.wheel_event(WheelEvent::new(0.0, -120.0).at(x, y).notch(true));
        settle(&mut rt);
        let by_hand = rt.state.zoom;
        assert!(!rt.state.fit && Some(by_hand) != rt.state.fit_zoom());
        click(&mut rt, "image-0");
        assert_eq!(rt.state.zoom, by_hand);
        click(&mut rt, "fit");
        assert!(rt.state.fit);
        assert_eq!(rt.state.zoom, background);
    }

    #[test]
    fn wheel_zoom_keeps_the_pixel_under_the_pointer_in_place() {
        let mut rt = start();
        settle(&mut rt);
        // A point right of and below the middle of the background image, and of the viewport.
        let (x, y) = at(&rt, 170, 95);
        let mut anchored = [0, 0];
        // Five steps in, then three back out.
        for dy in [120.0, 120.0, 120.0, 120.0, 120.0, -120.0, -120.0, -120.0] {
            let before = under(&rt, x, y);
            rt.wheel_event(WheelEvent::new(0.0, dy).at(x, y).notch(true));
            settle(&mut rt);
            let s = &rt.state;
            let now = [under(&rt, x, y).0, under(&rt, x, y).1];
            let size = [
                s.img().width() as f32 * s.zoom + 34.0,
                s.img().height() as f32 * s.zoom + 34.0,
            ];
            for axis in 0..2 {
                // While the canvas is smaller than the viewport on an axis it stays centred there.
                if size[axis] > s.viewport[axis + 2] {
                    let was = [before.0, before.1][axis];
                    assert!(
                        (now[axis] - was).abs() <= 0.75,
                        "axis {axis} at zoom {}: pixel {} under the pointer, was {was}",
                        s.zoom,
                        now[axis]
                    );
                    anchored[axis] += 1;
                }
            }
        }
        assert!(
            anchored[0] >= 7 && anchored[1] >= 5,
            "both axes were checked: {anchored:?}"
        );
        let scroll = rt.state.scroll.get();
        assert!(
            scroll[0] > 0.0 && scroll[1] > 0.0,
            "the viewport scrolled to keep it there: {scroll:?}"
        );
    }

    // ------------------------------------------------------------ home tab

    use gmk87_assets::usb::ConfigRecord;
    use gmk87_assets::usb::mock::{MockKeyboard, SharedMock};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn backups(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("gmk87-ui-test-{}-{name}", std::process::id()))
    }

    /// Connects the editor to a mock keyboard, as `setup` connects it to the real one.
    fn attach(rt: &mut Runtime<Editor>, open: usb::worker::Open, name: &str) {
        let worker = usb::Worker::spawn(
            open,
            Arc::new(|| {}),
            backups(name),
            Box::new(app::local_now),
        );
        rt.update(|s, _| s.attach_keyboard(worker));
        settle(rt);
    }

    /// Runs frames until the keyboard thread has nothing left to report.
    fn until_read(rt: &mut Runtime<Editor>) {
        for _ in 0..2000 {
            rt.frame(1.0 / 60.0);
            if !rt.state.keyboard_busy() && rt.state.keyboard.reading != app::Reading::Busy {
                settle(rt);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the keyboard read never finished");
    }

    #[test]
    fn the_home_tab_reads_the_keyboard_and_only_reads_it() {
        let mut rt = start_home();
        assert_eq!(
            rt.state.section,
            app::Section::Home,
            "the app opens on Home"
        );
        assert!(
            rt.find("home-idle").is_some(),
            "nothing is read until a keyboard is attached"
        );
        click(&mut rt, "home-refresh");
        assert_eq!(
            rt.state.keyboard.reading,
            app::Reading::Never,
            "Refresh is off without a connection"
        );

        let kb = SharedMock::new(MockKeyboard::new());
        attach(&mut rt, kb.opener(), "read");
        click(&mut rt, "home-refresh");
        until_read(&mut rt);
        let info = rt
            .state
            .keyboard
            .info
            .clone()
            .expect("the keyboard was read");
        assert_eq!(info.config, kb.with(|kb| kb.config()));
        assert_eq!(info.device.firmware_version(), 0x0112);
        assert!(rt.state.keyboard.read_at.is_some());
        assert!(
            rt.find("home-raw").is_none(),
            "the raw data is on the Debug tab"
        );
        for key in [
            "home-keyboard",
            "home-screen",
            "home-lighting",
            "home-keys",
            "home-nkro",
            "home-win-lock",
            "home-wasd-swap",
            "home-firmware",
        ] {
            assert!(rt.find(key).is_some(), "no `{key}` on the page");
        }
        assert!(
            rt.find("home-idle").is_none()
                && rt.find("home-problem").is_none()
                && rt.find("home-notice").is_none()
        );
        kb.with(|kb| {
            assert_eq!(kb.written.len(), 32);
            assert!(
                kb.commands().iter().all(|c| [0x03, 0x05].contains(c)),
                "only the two read commands"
            );
            assert!(kb.erased.is_empty() && kb.config_writes == 0 && kb.violations.is_empty());
        });

        // The keyboard's own keys change its settings: Refresh, and coming back to the tab,
        // read it again.
        kb.with(|kb| kb.record[2] = 4);
        click(&mut rt, "home-refresh");
        until_read(&mut rt);
        assert_eq!(
            rt.state
                .keyboard
                .info
                .as_ref()
                .unwrap()
                .config
                .backlight_brightness(),
            4
        );
        open_section(&mut rt, app::Section::Clock);
        assert_eq!(
            kb.with(|kb| kb.written.len()),
            64,
            "other tabs leave the keyboard alone"
        );
        kb.with(|kb| kb.record[2] = 7);
        open_section(&mut rt, app::Section::Home);
        until_read(&mut rt);
        assert_eq!(
            rt.state
                .keyboard
                .info
                .as_ref()
                .unwrap()
                .config
                .backlight_brightness(),
            7
        );
        kb.with(|kb| {
            assert_eq!(kb.written.len(), 96);
            assert!(kb.commands().iter().all(|c| [0x03, 0x05].contains(c)));
        });
        assert!(!backups("read").exists(), "a read saves no backup");
    }

    /// Needs a keyboard, so it only runs when asked for:
    /// `cargo test --bin gmk87-asset-editor -- --ignored --nocapture the_connected_keyboard`.
    /// It sends the two read commands and nothing else.
    #[test]
    #[ignore = "talks to a real keyboard (read-only)"]
    fn the_connected_keyboard_shows_on_the_home_tab() {
        let mut rt = start_home();
        attach(&mut rt, Box::new(usb::transport::open), "hardware");
        click(&mut rt, "home-refresh");
        until_read(&mut rt);
        let info = rt
            .state
            .keyboard
            .info
            .clone()
            .unwrap_or_else(|| panic!("{:?}", rt.state.keyboard.reading));
        for group in home::groups(&info) {
            println!("{}", group.title);
            for fact in group.facts {
                println!("  {:<22}{}", fact.label, fact.value);
            }
        }
        println!("notices: {:?}", home::notices(&info));
        assert!(rt.find("home-keyboard").is_some() && rt.find("home-keys").is_some());
        assert!(!backups("hardware").exists(), "a read saves no backup");
    }

    #[test]
    fn a_keyboard_that_is_missing_or_damaged_is_explained_on_the_home_tab() {
        let mut rt = start_home();
        let kb = SharedMock::new(MockKeyboard::new());
        let plugged = Arc::new(AtomicBool::new(false));
        let (is_plugged, opener) = (plugged.clone(), kb.opener());
        let open = Box::new(move || {
            if is_plugged.load(Ordering::SeqCst) {
                opener()
            } else {
                Err(usb::UsbError::NotFound)
            }
        });
        attach(&mut rt, open, "missing");
        click(&mut rt, "home-refresh");
        until_read(&mut rt);
        assert!(
            matches!(&rt.state.keyboard.reading, app::Reading::Failed(f) if f.error == usb::UsbError::NotFound)
        );
        assert!(rt.find("home-problem").is_some() && rt.find("home-keyboard").is_none());

        // Plugged in, with the two bytes an older tool's write leaves erased.
        plugged.store(true, Ordering::SeqCst);
        kb.with(|kb| kb.record[48..50].fill(0xFF));
        click(&mut rt, "home-refresh");
        until_read(&mut rt);
        assert!(rt.state.keyboard.info.is_some());
        assert!(rt.find("home-problem").is_none() && rt.find("home-keyboard").is_some());
        assert!(
            rt.find("home-notice").is_some(),
            "the erased bytes are pointed out"
        );

        // Unplugged again: the page doesn't go on showing a keyboard that isn't there.
        plugged.store(false, Ordering::SeqCst);
        click(&mut rt, "home-refresh");
        until_read(&mut rt);
        assert!(rt.state.keyboard.info.is_none() && rt.find("home-keyboard").is_none());
    }

    #[test]
    fn closing_waits_for_the_keyboard_to_be_done() {
        let mut rt = start_home();
        let kb = SharedMock::new(MockKeyboard::new());
        // The opener holds the read at its start until the test lets it go.
        let (go, gate) = std::sync::mpsc::channel::<()>();
        let opener = kb.opener();
        let open = Box::new(move || {
            gate.recv().ok();
            opener()
        });
        attach(&mut rt, open, "close");
        click(&mut rt, "home-refresh");
        assert!(rt.state.keyboard_busy());
        let mut answer = CloseResponse::Close;
        rt.update(|s, tx| answer = app::on_close_request(s, tx));
        assert_eq!(
            answer,
            CloseResponse::Defer,
            "not while a job is with the keyboard"
        );
        go.send(()).unwrap();
        until_read(&mut rt);
        assert!(!rt.state.keyboard_busy());
        assert_eq!(
            kb.with(|kb| kb.written.len()),
            32,
            "the read ran to its end"
        );
        rt.update(|s, tx| answer = app::on_close_request(s, tx));
        assert_eq!(answer, CloseResponse::Close);
    }

    #[test]
    fn a_switch_on_the_home_tab_writes_its_one_setting() {
        let kb = SharedMock::new(MockKeyboard::new());
        let before = kb.with(|kb| kb.config());
        assert!(before.nkro() && !before.win_lock() && !before.wasd_swapped());
        let mut rt = start_home();
        attach(&mut rt, kb.opener(), "home-switch");
        click(&mut rt, "home-refresh");
        until_read(&mut rt);
        assert_eq!(kb.with(|kb| kb.config_writes), 0);

        click(&mut rt, "home-win-lock");
        until(&mut rt, "the switch is written", |s| {
            !s.key_setting_saving && !s.keyboard_busy()
        });
        let after = kb.with(|kb| kb.config());
        assert!(after.win_lock() && after.nkro() && !after.wasd_swapped());
        assert_eq!(
            (after.bytes()[21], kb.with(|kb| kb.config_writes)),
            (0xFF, 1)
        );
        let differ: Vec<usize> = (0..50)
            .filter(|&i| !(35..42).contains(&i) && before.bytes()[i] != after.bytes()[i])
            .collect();
        assert_eq!(differ, [21], "only its byte, and the clock, are changed");
        assert_eq!(
            rt.state.keyboard.info.as_ref().unwrap().config,
            after,
            "the page shows what was read back"
        );
        assert_eq!(rt.state.status, "Setting saved to the keyboard");
        assert_eq!(
            std::fs::read_dir(backups("home-switch"))
                .expect("the settings were backed up first")
                .count(),
            1
        );

        click(&mut rt, "home-wasd-swap");
        until(&mut rt, "the switch is written", |s| {
            !s.key_setting_saving && !s.keyboard_busy()
        });
        click(&mut rt, "home-nkro");
        until(&mut rt, "the switch is written", |s| {
            !s.key_setting_saving && !s.keyboard_busy()
        });
        click(&mut rt, "home-win-lock");
        until(&mut rt, "the switch is written", |s| {
            !s.key_setting_saving && !s.keyboard_busy()
        });
        let last = kb.with(|kb| kb.config());
        assert!(!last.win_lock() && !last.nkro() && last.wasd_swapped());
        assert_eq!(
            (last.bytes()[19], last.bytes()[20], last.bytes()[21]),
            (0xFF, 0, 0)
        );
        assert_eq!(
            last.tail(),
            before.tail(),
            "the key scan mode and VIA protocol go back as they were read"
        );
        kb.with(|kb| {
            assert!(kb.config_writes == 4 && kb.violations.is_empty() && kb.erased.is_empty())
        });
        let _ = std::fs::remove_dir_all(backups("home-switch"));
    }

    #[test]
    fn the_debug_tab_explains_the_byte_under_the_pointer_and_holds_a_clicked_one() {
        use debug::Block;
        let kb = SharedMock::new(MockKeyboard::new());
        let mut rt = start_home();
        attach(&mut rt, kb.opener(), "debug");
        open_section(&mut rt, app::Section::Debug);
        until_read(&mut rt);
        assert!(
            rt.find("debug-settings").is_some()
                && rt.find("debug-device").is_some()
                && rt.find("debug-settings-63").is_some()
        );
        assert!(
            rt.find("debug-about").is_some() && rt.find("debug-about-name").is_none(),
            "nothing is explained yet"
        );

        let (x, y) = rt.find("debug-settings-3").unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert_eq!(rt.state.debug.shown(), Some((Block::Settings, 3)));
        assert!(rt.find("debug-about-name").is_some() && rt.find("debug-about-held").is_none());
        let (x, y) = rt.find("debug-device-28").unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert_eq!(
            rt.state.debug.shown(),
            Some((Block::Device, 28)),
            "the panel follows the pointer"
        );

        // A click holds the byte while the pointer goes elsewhere; a second click lets go.
        click(&mut rt, "debug-device-28");
        let (x, y) = rt.find("debug-settings-45").unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert_eq!(rt.state.debug.shown(), Some((Block::Device, 28)));
        assert!(rt.find("debug-about-held").is_some());
        click(&mut rt, "debug-device-28");
        assert_eq!(rt.state.debug.pinned, None);
        assert!(rt.find("debug-about-held").is_none());
        kb.with(|kb| {
            assert!(
                kb.config_writes == 0 && kb.written.len() == 32,
                "the page reads once and sends nothing more"
            )
        });
    }

    // -------------------------------------------------------- lighting tab

    /// Runs frames until nothing is with the keyboard and the answer has been taken in.
    fn until_idle(rt: &mut Runtime<Editor>) {
        for _ in 0..2000 {
            rt.frame(1.0 / 60.0);
            let s = &rt.state;
            let jobs = s.startup.job.is_some()
                || s.images.job.is_some()
                || s.clock_send.job.is_some()
                || s.clock_send.refresh.is_some()
                || s.time_sync.saving;
            if !s.keyboard_busy()
                && !s.lighting.saving
                && !jobs
                && s.keyboard.reading != app::Reading::Busy
            {
                settle(rt);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the keyboard never finished");
    }

    /// The app on the Lighting tab with a mock keyboard attached and read.
    fn start_lighting(kb: &SharedMock, name: &str) -> Runtime<Editor> {
        let mut rt = start_home();
        attach(&mut rt, kb.opener(), name);
        open_section(&mut rt, app::Section::Lighting);
        until_idle(&mut rt);
        rt
    }

    #[test]
    fn the_lighting_tab_changes_a_copy_until_it_is_saved() {
        // A keyboard as VIA leaves it: a colour-wheel position no key could set.
        let mut record = *MockKeyboard::new().config().bytes();
        record[9] = 213;
        record[5] = 0;
        record[6..9].copy_from_slice(&[0xAD, 0xA9, 0x6E]);
        let before = ConfigRecord::from_bytes(record);
        let kb = SharedMock::new(MockKeyboard::new().with_record(before));
        let mut rt = start_lighting(&kb, "light-save");
        assert_eq!(
            rt.state.lighting.draft, before,
            "the page starts as the keyboard is set"
        );
        assert!(!rt.state.can_apply_lighting(), "nothing to save yet");
        assert_eq!(
            kb.with(|kb| kb.written.len()),
            32,
            "opening the tab reads the keyboard once"
        );

        click(&mut rt, "effect-5");
        assert!(
            rt.find("backlight-brightness").is_some(),
            "the brightness slider"
        );
        rt.update(|s, _| s.edit_lighting(|r| r.set_backlight_brightness(4)));
        settle(&mut rt);
        assert_eq!(rt.state.lighting.draft.backlight_effect(), 5);
        assert!(rt.state.lighting_changed() && rt.state.can_apply_lighting());
        assert_eq!(
            lighting::standing(&rt.state),
            "These changes are not on the keyboard yet."
        );
        kb.with(|kb| {
            assert!(
                kb.written.len() == 32 && kb.config_writes == 0,
                "nothing is sent while editing"
            )
        });

        // Meanwhile a key on the keyboard itself changes its speed.
        kb.with(|kb| {
            kb.record[3] = 0;
            kb.ram[3] = 0;
        });
        click(&mut rt, "light-save");
        until_idle(&mut rt);
        let after = kb.with(|kb| kb.config());
        assert_eq!(
            (after.backlight_effect(), after.backlight_brightness()),
            (5, 4),
            "what the page changed"
        );
        assert_eq!(
            after.backlight_speed(),
            0,
            "what the keyboard's own key changed stays"
        );
        assert_eq!(
            (after.backlight_wheel(), after.backlight_rgb()),
            (213, [0xAD, 0xA9, 0x6E]),
            "untouched bytes stay"
        );
        for i in (0..35).chain(42..50).filter(|i| ![1, 2, 3].contains(i)) {
            assert_eq!(after.bytes()[i], before.bytes()[i], "byte {i}");
        }
        kb.with(|kb| {
            assert_eq!(kb.config_writes, 1);
            assert_eq!(
                &kb.commands()[32..],
                [&[0x05; 16][..], &[0x01, 0x06, 0x02], &[0x05; 16]].concat()
            );
            assert!(kb.erased.is_empty() && kb.violations.is_empty());
        });
        let saved: Vec<_> = std::fs::read_dir(backups("light-save"))
            .expect("a backup was written")
            .collect();
        assert_eq!(
            saved.len(),
            1,
            "the settings were backed up before the write"
        );
        assert_eq!(rt.state.lighting.draft, after);
        assert_eq!(
            rt.state.keyboard.info.as_ref().unwrap().config,
            after,
            "the Home tab has the new settings too"
        );
        assert!(!rt.state.lighting_changed() && !rt.state.can_apply_lighting());
        assert!(lighting::standing(&rt.state).starts_with("Saved to the keyboard at "));

        // Revert puts the keyboard's lighting back on the page.
        click(&mut rt, "effect-3");
        assert_eq!(rt.state.lighting.draft.backlight_effect(), 3);
        click(&mut rt, "light-revert");
        assert_eq!(rt.state.lighting.draft, after);
        assert_eq!(kb.with(|kb| kb.config_writes), 1);
        std::fs::remove_dir_all(backups("light-save")).ok();
    }

    #[test]
    fn a_save_that_fails_is_explained_and_nothing_more_is_sent() {
        // Report 49 is the settings write: 32 for the first read, 16 to read again, one to start.
        // It never reaches the keyboard (the cable, say).
        let kb = SharedMock::new(MockKeyboard::new().fault(49, usb::mock::Fault::WriteError));
        let mut rt = start_lighting(&kb, "light-reject");
        click(&mut rt, "effect-7");
        click(&mut rt, "light-save");
        until_idle(&mut rt);
        assert!(
            matches!(&rt.state.lighting.outcome, Some(Err(f)) if matches!(f.error, usb::UsbError::Io(_)))
        );
        assert!(rt.find("light-failure").is_some());
        assert_eq!(
            lighting::standing(&rt.state),
            "These changes are not on the keyboard yet."
        );
        kb.with(|kb| {
            let after_read = &kb.commands()[32..];
            assert_eq!(
                after_read,
                [&[0x05; 16][..], &[0x01, 0x06]].concat(),
                "nothing after the failed write, not even the finish"
            );
            assert_eq!(
                kb.config().backlight_effect(),
                1,
                "the keyboard keeps its effect"
            );
        });
        assert_eq!(
            rt.state.lighting.draft.backlight_effect(),
            7,
            "the page keeps what was asked for"
        );
        assert!(
            rt.state.keyboard.info.is_some(),
            "a failed save is not a lost keyboard"
        );
        std::fs::remove_dir_all(backups("light-reject")).ok();
    }

    #[test]
    fn the_preview_plays_the_effect_and_answers_to_clicks() {
        let lit = |rt: &Runtime<Editor>| {
            rt.state.lighting.sim.leds()[..85]
                .iter()
                .filter(|rgb| **rgb != [0; 3])
                .count()
        };
        let mut rt = start_home();
        assert_eq!(lit(&rt), 0);
        settle(&mut rt);
        assert_eq!(lit(&rt), 0, "nothing plays on another tab");
        open_section(&mut rt, app::Section::Lighting);
        assert_eq!(lit(&rt), 85, "the factory effect, Wave, lights every key");
        let before = *rt.state.lighting.sim.leds();
        settle(&mut rt);
        assert_ne!(*rt.state.lighting.sim.leds(), before, "and it moves");

        // Stone is dark until a key is pressed; a click on the picture presses one.
        click(&mut rt, "effect-8");
        assert_eq!(lit(&rt), 0);
        let (x, y) = rt.find("light-54").expect("the H key of the picture");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
        assert!(lit(&rt) > 0, "the ring starts at the key");
        assert_ne!(rt.state.lighting.sim.leds()[54], [0; 3]);
        settle(&mut rt);
        settle(&mut rt);
        assert_eq!(lit(&rt), 0, "and dies away");

        // Held, as the snapshots hold it, the picture stands still. The page has no switch for it.
        click(&mut rt, "effect-3");
        assert!(rt.find("light-play").is_none());
        rt.update(|s, _| s.lighting.playing = false);
        let still = *rt.state.lighting.sim.leds();
        settle(&mut rt);
        assert_eq!(*rt.state.lighting.sim.leds(), still);
        assert!(
            rt.find("light-indicator-lamp").is_some(),
            "the indicator light is drawn"
        );

        // The controls follow the effect: Trigger colour has its own four colours.
        click(&mut rt, "effect-17");
        assert!(rt.find("trigger-2").is_some() && rt.find("wheel-0").is_none());
        click(&mut rt, "trigger-2");
        assert_eq!(rt.state.lighting.draft.trigger_colour(), 2);
        click(&mut rt, "effect-1");
        assert!(rt.find("wheel-0").is_some() && rt.find("trigger-2").is_none());
        click(&mut rt, "backlight-reverse");
        assert!(rt.state.lighting.draft.backlight_reversed());
    }

    #[test]
    fn the_lighting_can_be_tried_without_a_keyboard_but_not_saved() {
        let mut rt = start_home();
        open_section(&mut rt, app::Section::Lighting);
        assert!(lighting::standing(&rt.state).starts_with("No keyboard connected"));
        click(&mut rt, "effect-10");
        click(&mut rt, "wheel-20");
        click(&mut rt, "indicator-colour-3");
        let draft = rt.state.lighting.draft;
        assert_eq!(draft.backlight_effect(), 10);
        assert!(!draft.backlight_rainbow() && draft.backlight_wheel() == 20);
        assert_eq!(draft.backlight_rgb(), gmk87_assets::lights::WHEEL[20]);
        assert!(!draft.indicator_rainbow() && draft.indicator_colour() == 3);
        assert!(!rt.state.can_apply_lighting());
        click(&mut rt, "light-save");
        assert!(!rt.state.lighting.saving);

        // When a keyboard turns up, what was tried stays on the page, ready to save.
        let kb = SharedMock::new(MockKeyboard::new());
        attach(&mut rt, kb.opener(), "light-late");
        open_section(&mut rt, app::Section::Home);
        until_idle(&mut rt);
        open_section(&mut rt, app::Section::Lighting);
        until_idle(&mut rt);
        assert_eq!(rt.state.lighting.draft.backlight_effect(), 10);
        assert!(rt.state.can_apply_lighting());
        assert_eq!(kb.with(|kb| kb.config_writes), 0);
    }

    // --------------------------------------------------------- startup tab

    /// A GIF file written here: `frames` pictures of 64 x 48, each one flat colour of four.
    fn gif_file(name: &str, frames: usize) -> std::path::PathBuf {
        let path = backups(name).with_extension("gif");
        let palette = [200, 40, 40, 40, 200, 40, 40, 40, 200, 220, 220, 60];
        let mut file = std::fs::File::create(&path).unwrap();
        let mut encoder = gif::Encoder::new(&mut file, 64, 48, &palette).unwrap();
        for i in 0..frames {
            let frame = gif::Frame {
                width: 64,
                height: 48,
                delay: 5,
                buffer: vec![(i % 4) as u8; 64 * 48].into(),
                ..gif::Frame::default()
            };
            encoder.write_frame(&frame).unwrap();
        }
        drop(encoder);
        path
    }

    /// A small PNG of one colour, on disk.
    fn png_file(name: &str, rgb: [u8; 3]) -> std::path::PathBuf {
        let path = backups(name).with_extension("png");
        let mut encoder = png::Encoder::new(std::fs::File::create(&path).unwrap(), 48, 27);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&rgb.repeat(48 * 27)).unwrap();
        drop(writer);
        path
    }

    /// Runs frames until the files being read are on their pages (or were refused).
    fn until_loaded(rt: &mut Runtime<Editor>) {
        for _ in 0..2000 {
            rt.frame(1.0 / 60.0);
            let s = &rt.state;
            if s.startup.loading().is_none()
                && s.images
                    .slots
                    .iter()
                    .all(|slot| slot.studio.loading().is_none())
            {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the GIF was never read");
    }

    #[test]
    fn the_startup_tab_makes_an_animation_from_a_gif() {
        use gmk87_assets::clip::{Fill, Fit};
        let mut rt = start_home();
        open_section(&mut rt, app::Section::Startup);
        assert!(rt.find("startup-welcome").is_some() && rt.find("startup-frames-card").is_none());
        assert!(!rt.state.can_send_startup());

        // Open GIF asks for a file and reads it away from the window's thread.
        let path = gif_file("startup-open", 50);
        click(&mut rt, "startup-open");
        let (kind, options) = rt.file_dialog().expect("a file dialog");
        assert!(kind == FileDialogKind::Open && options.title.contains("GIF"));
        rt.resolve_file_dialog(Some(path.clone())).unwrap();
        until_loaded(&mut rt);
        let _ = std::fs::remove_file(&path);
        let st = &rt.state.startup;
        let clip = st.clip.as_ref().expect("the GIF is on the page");
        assert_eq!(
            (clip.frames.len(), clip.size, clip.duration_ms()),
            (50, (64, 48), 2500)
        );
        assert_eq!(
            st.chosen_frames().len(),
            34,
            "as many as the keyboard plays, evenly spaced"
        );
        assert!(st.chosen[0] && st.chosen[49]);
        assert!(
            startup::standing(&rt.state).contains("64 × 48, 50 frames, 2.5 s"),
            "{}",
            startup::standing(&rt.state)
        );
        assert!(startup::standing(&rt.state).contains("No keyboard connected"));
        assert_eq!(
            startup::tally(st),
            "34 of 50 chosen: one for each of the keyboard's frames."
        );
        assert!(
            rt.find("startup-welcome").is_none()
                && rt.find("startup-frame-49").is_some()
                && rt.find("startup-fill").is_none()
        );

        // It plays at the keyboard's pace: 0.15 s a frame.
        assert!(rt.state.startup.playing);
        let from = rt.state.startup.slot;
        settle(&mut rt);
        settle(&mut rt);
        let st = &rt.state.startup;
        assert!(
            (5..=8).contains(&(st.slot - from)),
            "a second is six or seven frames: {}",
            st.slot - from
        );
        assert_eq!(
            st.cursor,
            st.slots().unwrap()[st.slot],
            "the pictures show the frame that is playing"
        );
        click(&mut rt, "startup-play");
        let stopped = rt.state.startup.slot;
        settle(&mut rt);
        assert!(!rt.state.startup.playing && rt.state.startup.slot == stopped);

        // Frames: a click drops one or takes it; the buttons choose in bulk.
        click(&mut rt, "startup-frame-0");
        assert!(!rt.state.startup.chosen[0] && rt.state.startup.chosen_frames().len() == 33);
        assert_eq!(rt.state.startup.cursor, 0, "the clicked frame is shown");
        assert_eq!(
            startup::position(&rt.state.startup),
            "Frame 1 of the GIF is not in the animation"
        );
        assert!(
            rt.find("startup-fill").is_some(),
            "fewer than 34: how to lay them out is asked"
        );
        click(&mut rt, "startup-frame-0");
        assert!(rt.state.startup.chosen[0]);
        assert_eq!(
            startup::position(&rt.state.startup),
            "Frame 1 of 34, from frame 1 of the GIF"
        );
        click(&mut rt, "startup-all");
        assert_eq!(rt.state.startup.chosen_frames().len(), 50);
        assert!(startup::tally(&rt.state.startup).contains("evenly spaced ones are used"));
        click(&mut rt, "startup-none");
        assert!(rt.state.startup.slots().is_none() && rt.state.startup.frames().is_none());
        assert_eq!(
            startup::position(&rt.state.startup),
            "No frames are chosen."
        );
        click(&mut rt, "startup-evenly");
        assert_eq!(rt.state.startup.chosen_frames().len(), 34);
        // A run with Shift, then how few frames fill the keyboard's 34.
        rt.update(|s, _| {
            s.startup.choose_all(false);
            s.startup.click_frame(10, false);
            s.startup.click_frame(13, true);
        });
        settle(&mut rt);
        assert_eq!(rt.state.startup.chosen_frames(), [10, 11, 12, 13]);
        assert_eq!(rt.state.startup.slots().unwrap()[33], 13);
        let (x, y) = rt.find("startup-fill").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert_eq!(rt.state.startup.fill, Fill::Repeat, "the middle choice");
        assert_eq!(rt.state.startup.slots().unwrap()[..5], [10, 11, 12, 13, 10]);

        // The crop: zoom in, then drag it to the left edge.
        assert_eq!(rt.state.startup.framing.fit, Fit::Crop);
        rt.update(|s, _| s.startup.set_zoom(2.0));
        settle(&mut rt);
        assert_eq!(rt.state.startup.framing.centre, [0.5, 0.5]);
        let (x, y) = rt.find("startup-source").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x - 400.0, y);
        rt.pointer_up(x - 400.0, y);
        settle(&mut rt);
        let framing = rt.state.startup.framing;
        assert_eq!(
            framing.centre,
            [0.25, 0.5],
            "as far left as the picture goes"
        );
        assert_eq!(framing.region(64, 48)[..2], [0.0, 15.0]);
        // The other fits use the whole picture and have no crop to drag.
        let (x, y) = rt.find("startup-fit").unwrap();
        rt.pointer_down(x + 77.0, y);
        rt.pointer_up(x + 77.0, y);
        settle(&mut rt);
        assert_eq!(rt.state.startup.framing.fit, Fit::Stretch);
        assert!(rt.find("startup-zoom").is_none());

        // A file that is not a GIF is refused and the page keeps what it had.
        let bad = backups("startup-bad").with_extension("gif");
        std::fs::write(&bad, b"GIF89a but not really").unwrap();
        rt.update(|s, _| s.load_gif_for(studio::Which::Startup, bad.clone()));
        until_loaded(&mut rt);
        settle(&mut rt);
        let _ = std::fs::remove_file(&bad);
        assert!(
            rt.state
                .message
                .as_ref()
                .is_some_and(|(title, _)| title == "That file could not be used")
        );
        assert!(
            rt.state
                .startup
                .clip
                .as_ref()
                .is_some_and(|clip| clip.frames.len() == 50)
        );
        click(&mut rt, "message-ok");
    }

    /// The app on the Startup tab with a mock keyboard attached and read, and a drawn GIF open.
    fn start_startup(open: usb::worker::Open, name: &str) -> Runtime<Editor> {
        let _ = std::fs::remove_dir_all(backups(name));
        let mut rt = start_home();
        attach(&mut rt, open, name);
        open_section(&mut rt, app::Section::Startup);
        until_idle(&mut rt);
        rt.update(|s, _| {
            s.startup.show_clip("drawn.gif", drawn_clip(40, 64, 48));
            s.startup.set_playing(false);
        });
        settle(&mut rt);
        rt
    }

    #[test]
    fn the_startup_animation_is_sent_only_after_the_question() {
        // A keyboard with images in its slots, which the upload must not lose.
        let mut keyboard = MockKeyboard::new();
        keyboard.flash[0x26_0000..].fill(0x5A);
        let kb = SharedMock::new(keyboard);
        let before = kb.with(|kb| kb.config());
        assert_eq!(before.slot_frames(), (73, 17));
        let mut rt = start_startup(kb.opener(), "startup-send");
        assert_eq!(
            kb.with(|kb| kb.written.len()),
            32,
            "opening the tab reads the keyboard once"
        );
        assert!(rt.state.can_send_startup());
        assert!(!startup::standing(&rt.state).contains("No keyboard"));

        // Send asks first; Cancel sends nothing.
        click(&mut rt, "startup-send");
        assert!(rt.state.startup.asking && rt.find("startup-ask-send").is_some());
        assert!(rt.state.modal_open());
        click(&mut rt, "startup-ask-cancel");
        assert!(!rt.state.startup.asking && rt.state.startup.job.is_none());
        kb.with(|kb| assert!(kb.written.len() == 32 && kb.erased.is_empty()));

        let frames = rt.state.startup.frames().expect("34 frames");
        assert_eq!(frames.len(), 34);
        click(&mut rt, "startup-send");
        click(&mut rt, "startup-ask-send");
        until_idle(&mut rt);
        let st = &rt.state.startup;
        assert!(
            st.job.is_none()
                && matches!(
                    st.outcome,
                    Some(startup::Outcome::Sent { warning: None, .. })
                ),
            "{:?}",
            st.outcome
        );
        assert!(
            st.restore.is_none()
                && rt.find("startup-outcome").is_some()
                && rt.find("startup-restore-panel").is_none()
        );
        kb.with(|kb| {
            assert_eq!(
                kb.erased,
                (4..=37).collect::<Vec<u8>>(),
                "the animation's blocks and no others"
            );
            assert!(
                kb.flash[0x26_0000..].iter().all(|&b| b == 0x5A),
                "the images in the slots are intact"
            );
            for (k, frame) in frames.iter().enumerate() {
                assert!(
                    kb.block(4 + k)[..usb::FRAME_BYTES] == frame.to_bytes()[..],
                    "frame {k} is what the page showed"
                );
            }
            assert_eq!(
                kb.config().slot_frames(),
                (73, 17),
                "the frame counts are back"
            );
            assert!(kb.config().same_settings(before.bytes()));
            assert!(kb.violations.is_empty() && !kb.frozen);
            let erasing = kb
                .written
                .iter()
                .filter(|r| r[3] == 0x22 && r[5..8] == [0, 0, 0])
                .count();
            assert_eq!(erasing, 1, "one erasing packet");
        });
        assert_eq!(
            usb::backup::pending(&backups("startup-send")),
            None,
            "nothing waits to be restored"
        );
        assert_eq!(
            std::fs::read_dir(backups("startup-send")).unwrap().count(),
            1,
            "the settings were backed up"
        );
        assert_eq!(
            rt.state.keyboard.info.as_ref().unwrap().config,
            kb.with(|kb| kb.config())
        );
        // A change on the page takes the old result away.
        click(&mut rt, "startup-frame-0");
        assert!(rt.state.startup.outcome.is_none());
    }

    #[test]
    fn a_startup_upload_that_fails_offers_the_settings_back() {
        // The erase packet (report 67: 32 for the tab's read, 35 in the job before it) is
        // carried out and never answered.
        let kb = SharedMock::new(MockKeyboard::new().fault(67, usb::mock::Fault::NoReply));
        let before = kb.with(|kb| kb.config());
        let mut rt = start_startup(kb.opener(), "startup-fail");
        click(&mut rt, "startup-send");
        click(&mut rt, "startup-ask-send");
        until_idle(&mut rt);
        let st = &rt.state.startup;
        let Some(startup::Outcome::Failed(failure)) = &st.outcome else {
            panic!("{:?}", st.outcome)
        };
        assert!(
            failure.stage == usb::Stage::Erase && failure.config_changed && failure.screen_frozen
        );
        assert_eq!(
            st.restore,
            Some(before),
            "the settings from before the upload are kept to put back"
        );
        assert_eq!(
            kb.with(|kb| (kb.written.len(), kb.config().slot_frames())),
            (68, (0, 0)),
            "nothing was sent after it"
        );
        assert!(
            usb::backup::pending(&backups("startup-fail"))
                .is_some_and(|(_, record)| record == before)
        );
        assert!(rt.find("startup-restore-panel").is_some() && rt.find("startup-outcome").is_some());

        // The mark survives the program: the next start finds it.
        let mut again = start_home();
        again.update(|s, _| s.check_pending_restore(&backups("startup-fail")));
        assert_eq!(again.state.startup.restore, Some(before));

        click(&mut rt, "startup-restore");
        until_idle(&mut rt);
        let st = &rt.state.startup;
        assert!(
            matches!(st.outcome, Some(startup::Outcome::Restored { .. })),
            "{:?}",
            st.outcome
        );
        assert!(st.restore.is_none() && rt.find("startup-restore-panel").is_none());
        kb.with(|kb| {
            assert_eq!(kb.config().slot_frames(), (73, 17));
            assert!(kb.config().same_settings(before.bytes()));
        });
        assert_eq!(usb::backup::pending(&backups("startup-fail")), None);
    }

    #[test]
    fn a_startup_upload_can_be_stopped_and_puts_the_settings_back() {
        let kb = SharedMock::new(MockKeyboard::new());
        let before = kb.with(|kb| kb.config());
        // The job's opening of the keyboard waits for the test, so Stop is sure to come first.
        let (reached, at_gate) = std::sync::mpsc::channel::<()>();
        let (go, gate) = std::sync::mpsc::channel::<()>();
        let opener = kb.opener();
        let jobs = std::sync::atomic::AtomicUsize::new(0);
        let open = Box::new(move || {
            // The first opening is the tab's read; the second is the upload.
            if jobs.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1 {
                reached.send(()).ok();
                gate.recv().ok();
            }
            opener()
        });
        let mut rt = start_startup(open, "startup-stop");
        click(&mut rt, "startup-send");
        click(&mut rt, "startup-ask-send");
        at_gate.recv().unwrap();
        assert!(rt.state.startup.job.is_some() && rt.find("startup-job-line").is_some());
        let mut answer = CloseResponse::Close;
        rt.update(|s, tx| answer = app::on_close_request(s, tx));
        assert_eq!(
            answer,
            CloseResponse::Defer,
            "the window does not close under a job"
        );
        rt.update(|s, _| s.stop_startup());
        assert!(
            rt.state
                .startup
                .job
                .as_ref()
                .is_some_and(|job| job.stopping)
        );
        assert!(
            startup::job_line(rt.state.startup.job.as_ref().unwrap())
                .0
                .starts_with("Stopping")
        );
        go.send(()).unwrap();
        for _ in 0..4000 {
            rt.frame(1.0 / 60.0);
            if rt.state.startup.job.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(rt.state.startup.outcome, Some(startup::Outcome::Stopped));
        assert!(rt.state.startup.restore.is_none());
        kb.with(|kb| {
            assert_eq!(kb.erased, (4..=37).collect::<Vec<u8>>(), "it had erased");
            assert!(
                kb.written.iter().filter(|r| r[3] == 0x22).count() < 10,
                "and sent next to nothing"
            );
            assert_eq!(
                *kb.commands().last().unwrap(),
                0x05,
                "it ended by reading the settings back"
            );
            assert!(kb.config().same_settings(before.bytes()) && !kb.frozen);
        });
        assert_eq!(usb::backup::pending(&backups("startup-stop")), None);
    }

    /// The job window is fed by the operation itself here, report by report, as it is in use:
    /// a hand-made report the operation never sends once left the bar standing still.
    #[test]
    fn the_job_window_counts_the_frames_out_as_the_operation_reports_them() {
        use startup::{Task, can_stop, job_line};
        let _ = std::fs::remove_dir_all(backups("startup-reports"));
        let kb = SharedMock::new(MockKeyboard::new());
        let worker = usb::Worker::spawn(
            kb.opener(),
            Arc::new(|| {}),
            backups("startup-reports"),
            Box::new(app::local_now),
        );
        let mut editor = Editor::new();
        startup_scene(&mut editor, 40);
        let frames = editor.startup.frames().expect("34 frames");
        editor.startup.started(Task::Send);
        worker.submit(usb::Job::ReplaceStartup(frames, usb::Confirmed::by_user()));

        // Each report in turn: the line shown, the bar's fill, and whether Stop is offered.
        let mut shown: Vec<(String, Option<f32>, bool)> = Vec::new();
        loop {
            match worker
                .events
                .recv_timeout(std::time::Duration::from_secs(60))
                .expect("the job reports or ends")
            {
                usb::Event::Progress(progress) => {
                    editor.startup.progress(progress);
                    let job = editor.startup.job.as_ref().unwrap();
                    let (line, part) = job_line(job);
                    shown.push((line, part, can_stop(job)));
                }
                usb::Event::Done(done) => break assert!(!done.cancelled),
                other => panic!("{other:?}"),
            }
        }
        let erase = shown
            .iter()
            .position(|(line, ..)| line.starts_with("Erasing"))
            .expect("the erase is announced");
        let finish = shown
            .iter()
            .rposition(|(line, ..)| line.starts_with("Sending the frames: "))
            .expect("the frames are counted");
        assert!(
            shown[..erase]
                .iter()
                .all(|(_, part, stop)| part.is_none() && !stop),
            "no bar and no Stop before the erase"
        );
        assert!(
            shown[erase].1.is_some_and(|part| part < 0.01) && !shown[erase].2,
            "the erase starts the bar; Stop waits"
        );
        let data = &shown[erase + 1..=finish];
        assert!(
            data.len() >= 100,
            "about a report for each hundredth: {}",
            data.len()
        );
        assert!(data.iter().all(
            |(line, part, stop)| line.starts_with("Sending the frames: ")
                && part.is_some()
                && *stop
        ));
        let parts: Vec<f32> = data.iter().filter_map(|(_, part, _)| *part).collect();
        assert!(
            parts.is_sorted() && parts[0] < 0.02 && *parts.last().unwrap() == 1.0,
            "from nothing to all of it"
        );
        assert_eq!(data.last().unwrap().0, "Sending the frames: 100%");
        assert!(
            shown[finish + 1..]
                .iter()
                .all(|(_, part, stop)| part.is_none() && !stop),
            "and none while it finishes"
        );
        assert!(
            shown.len() > finish + 1,
            "it says what it does afterwards too"
        );
    }

    #[test]
    fn the_job_window_says_what_the_keyboard_is_doing() {
        use startup::{Running, Task, job_line};
        let mut job = Running::new(Task::Send);
        assert_eq!(job_line(&job), ("Connecting to the keyboard…".into(), None));
        job.stage = Some(usb::Stage::ReadConfig);
        assert_eq!(job_line(&job).0, "Reading the settings…");
        job.erasing = Some(std::time::Duration::from_millis(11_730));
        assert!(
            job_line(&job)
                .0
                .contains("does not react for about 12 seconds")
        );
        (job.erasing, job.stage, job.data) =
            (None, Some(usb::Stage::Data), Some((550_800, 2_203_200)));
        assert_eq!(
            job_line(&job),
            ("Sending the frames: 25%".into(), Some(0.25))
        );

        // Stop is offered while frames are going out, and only then.
        let kb = SharedMock::new(MockKeyboard::new());
        let mut rt = start_startup(kb.opener(), "startup-window");
        rt.update(|s, _| {
            s.startup.started(Task::Send);
            s.startup.progress(usb::Progress::Erasing {
                blocks: 34,
                expected: std::time::Duration::from_secs(12),
            });
        });
        settle(&mut rt);
        click(&mut rt, "startup-stop");
        assert!(
            !rt.state.startup.job.as_ref().unwrap().stopping,
            "not during the erase"
        );
        rt.update(|s, _| {
            s.startup.progress(usb::Progress::Data {
                done: 10,
                total: 100,
            })
        });
        settle(&mut rt);
        click(&mut rt, "startup-stop");
        assert!(rt.state.startup.job.as_ref().unwrap().stopping);
    }

    // ------------------------------------------- what the keyboard came with

    /// The keyboard's flash as it left the factory, a frame to a block: `assets/default-*.bin`.
    const DEFAULT_STARTUP: &[u8] = include_bytes!("../assets/default-startup.bin");
    const DEFAULT_SLOTS: [&[u8]; 2] = [
        include_bytes!("../assets/default-slot-0.bin"),
        include_bytes!("../assets/default-slot-1.bin"),
    ];

    /// Holds the keyboard's flash from block `first` on to a factory dump of `frames` frames:
    /// frame by frame, over the bytes a frame uses.
    fn assert_holds(kb: &MockKeyboard, first: usize, dump: &[u8], frames: usize, what: &str) {
        let (blocks, rest) = dump.as_chunks::<{ usb::BLOCK as usize }>();
        assert!(
            blocks.len() == frames && rest.is_empty(),
            "{what}: {} bytes are not {frames} blocks",
            dump.len()
        );
        for (k, block) in blocks.iter().enumerate() {
            assert!(
                kb.block(first + k)[..usb::FRAME_BYTES] == block[..usb::FRAME_BYTES],
                "{what}: frame {k} is not the factory's"
            );
        }
    }

    #[test]
    fn the_default_animation_is_opened_like_a_gif_and_sent_as_the_factory_wrote_it() {
        // A keyboard with another animation and with images in its slots.
        let mut keyboard = MockKeyboard::new();
        keyboard.flash[0x04_0000..0x26_0000].fill(0x00);
        keyboard.flash[0x26_0000..].fill(0x5A);
        let kb = SharedMock::new(keyboard);
        let before = kb.with(|kb| kb.config());
        let _ = std::fs::remove_dir_all(backups("startup-default"));
        let mut rt = start_home();
        attach(&mut rt, kb.opener(), "startup-default");
        open_section(&mut rt, app::Section::Startup);
        until_idle(&mut rt);
        assert!(rt.find("startup-welcome").is_some() && !rt.state.can_send_startup());

        // The button puts it on the page as a GIF would be, and sends nothing.
        click(&mut rt, "startup-default");
        let st = &rt.state.startup;
        let clip = st.clip.as_ref().expect("the animation is on the page");
        assert_eq!(
            (
                clip.frames.len(),
                clip.size,
                st.length,
                st.chosen_frames().len()
            ),
            (34, (240, 135), 34, 34)
        );
        assert_eq!(
            startup::standing(&rt.state),
            "Default animation: 240 × 135, 34 frames, 5.1 s."
        );
        assert_eq!(
            startup::tally(st),
            "34 of 34 chosen: one for each of the keyboard's frames."
        );
        assert_eq!(
            st.slots(),
            Some((0..34).collect()),
            "each of the keyboard's frames is one of its own"
        );
        assert!(
            rt.find("startup-welcome").is_none()
                && rt.find("startup-source").is_some()
                && rt.find("startup-screen").is_some()
        );
        assert!(rt.find("startup-frame-33").is_some() && rt.find("startup-fill").is_none());
        assert!(
            st.playing
                && !st.asking
                && st.job.is_none()
                && rt.state.can_send_startup()
                && !rt.state.modal_open()
        );
        assert_eq!(rt.state.status, "Opened the default animation");
        kb.with(|kb| {
            assert!(
                kb.written.len() == 32 && kb.config_writes == 0 && kb.erased.is_empty(),
                "opening it sends nothing"
            )
        });

        // It goes by the usual button and the usual question.
        click(&mut rt, "startup-send");
        assert!(rt.state.startup.asking && rt.state.startup.job.is_none());
        click(&mut rt, "startup-ask-cancel");
        kb.with(|kb| assert!(kb.written.len() == 32 && kb.erased.is_empty()));
        click(&mut rt, "startup-send");
        click(&mut rt, "startup-ask-send");
        until_idle(&mut rt);
        let st = &rt.state.startup;
        assert!(
            matches!(
                st.outcome,
                Some(startup::Outcome::Sent { warning: None, .. })
            ) && st.restore.is_none(),
            "{:?}",
            st.outcome
        );
        kb.with(|kb| {
            assert_holds(
                kb,
                4,
                DEFAULT_STARTUP,
                usb::STARTUP_FRAMES,
                "the startup animation",
            );
            assert_eq!(
                kb.erased,
                (4..=37).collect::<Vec<u8>>(),
                "the animation's blocks and no others"
            );
            assert!(
                kb.flash[0x26_0000..].iter().all(|&b| b == 0x5A),
                "the images in the slots are intact"
            );
            assert!(
                kb.config().same_settings(before.bytes()) && kb.violations.is_empty() && !kb.frozen
            );
            assert_eq!(
                kb.written
                    .iter()
                    .filter(|r| r[3] == 0x22 && r[5..8] == [0, 0, 0])
                    .count(),
                1,
                "one erasing packet"
            );
        });
        assert_eq!(
            std::fs::read_dir(backups("startup-default"))
                .unwrap()
                .count(),
            1,
            "the settings were backed up"
        );
    }

    #[test]
    fn the_defaults_take_the_place_of_a_gif_and_are_not_a_file_for_the_next_run() {
        let mut rt = start_home();
        open_section(&mut rt, app::Section::Startup);
        let path = gif_file("default-over", 50);
        rt.update(|s, _| s.load_gif_for(studio::Which::Startup, path.clone()));
        until_loaded(&mut rt);
        assert!(
            rt.state
                .startup
                .studio
                .saved()
                .is_some_and(|saved| saved.path == path)
        );
        rt.update(|s, _| {
            let st = s.edit_studio(studio::Which::Startup);
            st.set_zoom(2.0);
            st.set_fill(gmk87_assets::clip::Fill::HoldLast);
        });
        // The same file is being read again when the button is pressed: that reading is dropped.
        rt.update(|s, _| s.load_gif_for(studio::Which::Startup, path.clone()));
        click(&mut rt, "startup-default");
        until_loaded(&mut rt);
        settle(&mut rt);
        let _ = std::fs::remove_file(&path);
        let st = &rt.state.startup;
        assert!(
            st.name == startup::DEFAULT_NAME
                && st.clip.as_ref().is_some_and(|clip| clip.frames.len() == 34)
        );
        assert_eq!(
            (st.framing, st.fill),
            (
                gmk87_assets::clip::Framing::default(),
                gmk87_assets::clip::Fill::default()
            ),
            "nothing of the GIF's is kept"
        );
        assert!(
            st.studio.saved().is_none(),
            "the next run has no file to look for"
        );
        assert!(
            startup::standing(&rt.state).contains("No keyboard connected")
                && !rt.state.can_send_startup()
        );

        // The same on the Images tab, a slot at a time; with no keyboard nothing can be sent.
        open_section(&mut rt, app::Section::Images);
        click(&mut rt, "slot1-default");
        let slots = &rt.state.images.slots;
        assert!(
            slots[0].studio.clip.is_none()
                && slots[1].studio.name == images::DEFAULT_NAME
                && slots[1].studio.saved().is_none()
        );
        assert_eq!(
            (slots[1].studio.length, rt.state.images.interval_ms),
            (17, Some(100))
        );
        assert_eq!(rt.state.status, "Opened the default images for slot 1");
        assert!(
            matches!(rt.state.images_plan(), images::Plan::Blocked(why) if why.contains("No keyboard"))
                && !rt.state.can_send_images()
        );
        click(&mut rt, "slot1-close");
        assert!(rt.state.images.slots[1].studio.clip.is_none());

        // Nothing is opened under a question.
        rt.update(|s, _| s.clock_send.asking = true);
        rt.update(|s, _| s.open_default_images(&[0, 1]));
        assert!(
            rt.state
                .images
                .slots
                .iter()
                .all(|slot| slot.studio.clip.is_none())
        );
    }

    // ------------------------------------- files: stills, drops, the next run

    #[test]
    fn a_png_dropped_on_an_editor_is_a_still_picture() {
        let mut rt = start_home();
        open_section(&mut rt, app::Section::Startup);
        let red = png_file("drop-red", [255, 0, 0]);
        let page = rt.find("startup-page").expect("the page takes drops");
        rt.drop_files(
            vec![backups("drop-notes").with_extension("txt")],
            Some(page),
        );
        assert!(
            rt.state.startup.loading().is_none(),
            "only GIFs and PNGs are taken"
        );
        rt.drop_files(vec![red.clone()], Some(page));
        until_loaded(&mut rt);
        let st = &rt.state.startup;
        assert!(
            st.name.ends_with("drop-red.png")
                && st.clip.as_ref().is_some_and(|clip| clip.frames.len() == 1)
        );
        let frames = st.frames().expect("one picture fills the whole animation");
        assert_eq!(frames.len(), usb::STARTUP_FRAMES);
        assert!(
            frames
                .iter()
                .all(|frame| frame.pixels().iter().all(|&p| p == 0xF800)),
            "every frame is the red picture"
        );

        // On the Images tab each slot's card takes its own.
        open_section(&mut rt, app::Section::Images);
        let green = png_file("drop-green", [0, 255, 0]);
        let card = rt.find("slot1-card").expect("slot 1's card");
        rt.drop_files(vec![green], Some(card));
        until_loaded(&mut rt);
        let slots = &rt.state.images.slots;
        assert!(slots[0].studio.clip.is_none(), "slot 0 was not dropped on");
        assert!(
            slots[1].studio.name.ends_with("drop-green.png") && slots[1].studio.length == 1,
            "a still is one frame long"
        );
        assert!(
            slots[1].studio.frames().unwrap()[0]
                .pixels()
                .iter()
                .all(|&p| p == 0x07E0)
        );

        // Nothing is opened under a question.
        rt.update(|s, _| s.clock_send.asking = true);
        rt.update(|s, _| s.drop_files(studio::Which::Slot(0), &[red]));
        assert!(rt.state.images.slots[0].studio.loading().is_none());
    }

    #[test]
    fn the_open_gifs_and_the_work_on_them_come_back_in_the_next_run() {
        use gmk87_assets::clip::{Fill, Fit};
        let file = backups("session").with_extension("json");
        let _ = std::fs::remove_file(&file);
        let (long, short) = (gif_file("session-long", 40), gif_file("session-short", 12));
        let mut rt = start_home();
        rt.update(|s, _| s.resume_session(file.clone()));
        open_section(&mut rt, app::Section::Startup);
        rt.update(|s, _| {
            s.load_gif_for(studio::Which::Startup, long.clone());
            s.load_gif_for(studio::Which::Slot(1), short.clone());
        });
        until_loaded(&mut rt);
        rt.update(|s, _| {
            let st = s.edit_studio(studio::Which::Startup);
            st.set_fit(Fit::Whole);
            st.choose_all(false);
            st.click_frame(3, false);
            st.click_frame(7, false);
            st.set_fill(Fill::HoldLast);
            let slot = s.edit_studio(studio::Which::Slot(1));
            slot.set_length(5);
            slot.set_zoom(2.0);
        });
        let chosen = rt.state.images.slots[1].studio.chosen_frames();
        let framing = rt.state.images.slots[1].studio.framing;
        // The file is written by the window itself, a second or so after the last change.
        for _ in 0..150 {
            rt.frame(1.0 / 60.0);
        }
        let written = std::fs::read_to_string(&file).expect("the session was written");
        assert!(
            written.contains("session-long.gif") && written.contains("session-short.gif"),
            "{written}"
        );

        let mut next = start_home();
        next.update(|s, _| s.resume_session(file.clone()));
        until_loaded(&mut next);
        assert!(next.state.message.is_none());
        let st = &next.state.startup;
        assert!(st.name.ends_with("session-long.gif"));
        assert_eq!(
            (st.framing.fit, st.fill, st.length),
            (Fit::Whole, Fill::HoldLast, usb::STARTUP_FRAMES)
        );
        assert_eq!(st.chosen_frames(), [3, 7]);
        let slots = &next.state.images.slots;
        assert!(slots[0].studio.clip.is_none());
        assert_eq!(
            (
                slots[1].studio.length,
                slots[1].studio.framing,
                slots[1].studio.chosen_frames()
            ),
            (5, framing, chosen)
        );

        // A GIF taken away is forgotten, and so is a file that has gone.
        next.update(|s, _| {
            s.edit_studio(studio::Which::Slot(1)).close();
            s.save_session();
        });
        std::fs::remove_file(&long).unwrap();
        let mut last = start_home();
        last.update(|s, _| s.resume_session(file.clone()));
        until_loaded(&mut last);
        assert!(
            last.state.startup.clip.is_none()
                && last.state.images.slots[1].studio.clip.is_none()
                && last.state.message.is_none()
        );

        // The Clock tab's mode, its preset and its theme are kept too.
        last.update(|s, tx| {
            s.select_preset(3);
            s.face.palette = 5;
            s.face.accent = 2;
            s.face.bold = false;
            s.set_clock_mode(app::ClockMode::Theme, tx);
            s.save_session();
        });
        let mut again = start_home();
        again.update(|s, _| s.resume_session(file.clone()));
        let (st, face) = (&again.state, &again.state.face);
        assert_eq!((st.clock_mode, st.preset), (app::ClockMode::Theme, 3));
        assert_eq!((face.palette, face.accent, face.bold), (5, 2, false));
        assert!(
            face.art.is_none() && st.fonts.is_none(),
            "the face is drawn when its tab is opened, not at start"
        );

        // A file that is not a session is no session, and is replaced by the next one.
        std::fs::write(&file, "{ not json").unwrap();
        let mut broken = start_home();
        broken.update(|s, _| {
            s.resume_session(file.clone());
            s.load_gif_for(studio::Which::Slot(0), short.clone());
        });
        until_loaded(&mut broken);
        broken.update(|s, _| s.save_session());
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("session-short.gif")
        );
    }

    // ------------------------------------------- time sync and clock sending

    #[test]
    fn time_sync_sets_the_clock_and_changes_nothing_else() {
        use timesync::{ago, seconds_between};
        let at = |day, hour, minute, second| usb::ClockTime {
            year: 26,
            month: 12,
            day,
            weekday: 4,
            hour,
            minute,
            second,
        };
        assert_eq!(
            seconds_between(&at(3, 18, 59, 10), &at(3, 19, 0, 0)),
            Some(50)
        );
        assert_eq!(
            seconds_between(&at(3, 18, 0, 0), &at(5, 18, 0, 1)),
            Some(2 * 86_400 + 1)
        );
        assert_eq!(
            seconds_between(
                &usb::ClockTime {
                    month: 2,
                    day: 31,
                    ..at(1, 0, 0, 0)
                },
                &at(3, 0, 0, 0)
            ),
            None,
            "no such day"
        );
        let said: Vec<String> = [
            0,
            4,
            5,
            59,
            60,
            119,
            3600,
            7300,
            86_400,
            9 * 86_400,
            -3,
            -90,
        ]
        .map(ago)
        .into();
        assert_eq!(
            said,
            [
                "just now",
                "just now",
                "5 seconds ago",
                "59 seconds ago",
                "1 minute ago",
                "1 minute ago",
                "1 hour ago",
                "2 hours ago",
                "1 day ago",
                "9 days ago",
                "just now",
                "1 minute ahead of this computer's clock"
            ]
        );

        // Without a keyboard there is nothing to set.
        let mut rt = start_home();
        open_section(&mut rt, app::Section::TimeSync);
        assert!(rt.find("time-pc-time").is_some() && rt.find("time-keyboard-time").is_none());
        assert!(!rt.state.can_sync_time());
        assert_eq!(timesync::standing(&rt.state), "No keyboard connected.");

        let kb = SharedMock::new(MockKeyboard::new());
        let before = kb.with(|kb| kb.config());
        let _ = std::fs::remove_dir_all(backups("time-sync"));
        attach(&mut rt, kb.opener(), "time-sync");
        open_section(&mut rt, app::Section::Home);
        open_section(&mut rt, app::Section::TimeSync);
        until_idle(&mut rt);
        assert!(rt.find("time-keyboard-time").is_some() && rt.state.can_sync_time());
        let reads = kb.with(|kb| kb.written.len());
        assert_eq!(
            kb.with(|kb| kb.config_writes),
            0,
            "looking at the tab writes nothing"
        );

        let around = app::local_now();
        click(&mut rt, "time-sync-set");
        until_idle(&mut rt);
        let after = kb.with(|kb| kb.config());
        let set = after.time().expect("a valid time");
        assert!(
            (0..5).contains(&seconds_between(&around, &set).unwrap()),
            "{set:?} is the time now"
        );
        assert!(
            after.same_settings(before.bytes()),
            "everything but the time is as it was"
        );
        kb.with(|kb| {
            assert_eq!((kb.config_writes, kb.clock_sets.len()), (1, 1));
            assert_eq!(
                &kb.commands()[reads..],
                [&[0x05; 16][..], &[0x01, 0x06, 0x02], &[0x05; 16]].concat()
            );
            assert!(kb.erased.is_empty() && kb.violations.is_empty());
        });
        assert_eq!(
            std::fs::read_dir(backups("time-sync")).unwrap().count(),
            1,
            "the settings were backed up first"
        );
        assert_eq!(rt.state.time_sync.outcome, Some(Ok(set)));
        assert!(timesync::standing(&rt.state).starts_with("The keyboard's clock was set to 20"));
        assert_eq!(rt.state.keyboard.info.as_ref().unwrap().config, after);
    }

    #[test]
    fn the_clock_tab_opens_on_the_presets_and_the_editor_keeps_its_work() {
        use gmk87_assets::presets::{PRESETS, find};
        let mut rt = start_home();
        open_section(&mut rt, app::Section::Clock);
        assert_eq!(
            (rt.state.clock_mode, rt.state.preset),
            (app::ClockMode::Presets, 0)
        );
        assert!(
            rt.find("presets").is_some()
                && rt.find("clock-mode").is_some()
                && rt.find("clock-send").is_some()
        );
        assert!(
            rt.find("canvas").is_none() && rt.find("top-bar").is_none(),
            "the editor is not built"
        );
        for preset in &PRESETS {
            assert!(
                rt.find(&format!("preset-{}", preset.id)).is_some(),
                "{} is offered",
                preset.id
            );
        }
        assert!(
            rt.find("picker").is_none() && rt.find("clock").is_some(),
            "the preview, without the editor's colour"
        );

        click(&mut rt, "preset-sunset");
        assert_eq!(Some(rt.state.preset), find("sunset"));
        assert_eq!(
            rt.state.clock_art().as_ref(),
            Some(&gmk87_assets::presets::artworks()[rt.state.preset])
        );
        assert!(
            !rt.state.dirty && rt.state.art == Artwork::default_artwork(),
            "choosing changes nothing in the editor"
        );

        // The editor's shortcuts are its own: on the presets they do nothing.
        rt.update(|s, tx| s.set_clock_mode(app::ClockMode::Custom, tx));
        settle(&mut rt);
        assert!(
            rt.find("canvas").is_some()
                && rt.find("top-bar").is_some()
                && rt.find("presets").is_none()
        );
        assert_eq!(
            rt.state.clock_art().as_ref(),
            Some(&rt.state.art),
            "the editor's artwork is what would be sent now"
        );
        draw(&mut rt);
        let drawn = rt.state.art.clone();
        rt.update(|s, tx| s.set_clock_mode(app::ClockMode::Presets, tx));
        settle(&mut rt);
        command(&mut rt, 'z', false);
        assert!(
            rt.state.dirty && rt.state.art == drawn,
            "Ctrl+Z on the presets undoes nothing"
        );
        assert_eq!(Some(rt.state.preset), find("sunset"), "the choice is kept");
        rt.update(|s, tx| s.set_clock_mode(app::ClockMode::Custom, tx));
        settle(&mut rt);
        command(&mut rt, 'z', false);
        assert!(!rt.state.dirty, "and in the editor it undoes the stroke");
    }

    #[test]
    fn edit_a_copy_puts_the_preset_in_the_editor_and_asks_before_losing_work() {
        use gmk87_assets::presets::{artworks, find};
        let mut rt = start_home();
        open_section(&mut rt, app::Section::Clock);
        click(&mut rt, "preset-paper");
        click(&mut rt, "preset-edit");
        let paper = find("paper").unwrap();
        assert_eq!(rt.state.clock_mode, app::ClockMode::Custom);
        assert!(rt.state.art == artworks()[paper] && !rt.state.dirty && rt.state.path.is_none());
        assert!(rt.find("canvas").is_some());

        draw(&mut rt);
        let drawn = rt.state.art.clone();
        rt.update(|s, tx| s.set_clock_mode(app::ClockMode::Presets, tx));
        settle(&mut rt);
        click(&mut rt, "preset-amber");
        click(&mut rt, "preset-edit");
        let amber = find("amber").unwrap();
        assert_eq!(rt.state.pending, Some(app::Pending::Preset(amber)));
        assert!(
            rt.state.art == drawn && rt.state.clock_mode == app::ClockMode::Presets,
            "nothing is lost until confirmed"
        );
        click(&mut rt, "unsaved-discard");
        assert!(
            rt.state.art == artworks()[amber]
                && !rt.state.dirty
                && rt.state.clock_mode == app::ClockMode::Custom
        );
    }

    #[test]
    fn a_chosen_preset_is_what_is_sent_to_the_keyboard() {
        use gmk87_assets::presets::{PRESETS, find};
        let kb = SharedMock::new(MockKeyboard::new());
        let mut rt = start_home();
        attach(&mut rt, kb.opener(), "clock-preset");
        open_section(&mut rt, app::Section::Clock);
        click(&mut rt, "preset-terminal");
        let terminal = find("terminal").unwrap();
        let blob = gmk87_assets::presets::artworks()[terminal]
            .to_blob()
            .unwrap();
        assert!(
            blob != rt.state.art.to_blob().unwrap(),
            "not the editor's artwork"
        );

        click(&mut rt, "clock-send");
        assert!(rt.state.clock_send.asking);
        assert_eq!(
            kb.with(|kb| kb.written.len()),
            0,
            "nothing is sent before the answer"
        );
        click(&mut rt, "clock-ask-send");
        until_idle(&mut rt);
        kb.with(|kb| {
            assert_eq!(
                kb.erased,
                vec![0, 1, 2, 3],
                "the clock's blocks and no others"
            );
            assert!(
                kb.flash[..usb::CLOCK_SEND_LEN] == blob[..usb::CLOCK_SEND_LEN],
                "the {} preset",
                PRESETS[terminal].name
            );
            assert!(
                kb.config_writes == 2 && kb.violations.is_empty() && !kb.frozen,
                "the screen goes to an image slot and back"
            );
        });
        assert!(
            rt.state.clock_send.done
                && rt.state.message.is_none()
                && rt.find("clock-done-ok").is_some()
        );
        assert!(
            !rt.state.dirty && rt.state.art == Artwork::default_artwork(),
            "the editor is as it was"
        );
    }

    /// A page scrolled to its end keeps its padding under the last thing on it.
    #[test]
    fn a_scrolled_page_keeps_its_padding_at_the_bottom() {
        let mut rt = start_home();
        open_section(&mut rt, app::Section::Clock);
        let last = format!(
            "preset-{}",
            gmk87_assets::presets::PRESETS.last().unwrap().id
        );
        let (x, y) = rt.find("presets").unwrap();
        for _ in 0..40 {
            rt.wheel_event(WheelEvent::new(0.0, -600.0).at(x, y).precise(true));
            settle(&mut rt);
        }
        let (page, _) = rt.presented("presets").unwrap();
        let (card, _) = rt.presented(&last).unwrap();
        let under = (page[1] + page[3]) - (card[1] + card[3]);
        assert!(
            (15.0..=17.0).contains(&under),
            "{under} points under the last preset"
        );
    }

    /// Uses whatever fonts are installed, so it is skipped on a machine with none.
    #[test]
    fn the_theme_mode_draws_a_face_from_a_theme_an_accent_and_a_font_and_sends_it() {
        use gmk87_assets::facegen::{PALETTES, find};
        let kb = SharedMock::new(MockKeyboard::new());
        let mut rt = start_home();
        attach(&mut rt, kb.opener(), "clock-theme");
        open_section(&mut rt, app::Section::Clock);
        assert!(
            rt.state.face.art.is_none() && rt.state.fonts.is_none(),
            "nothing is drawn, and no fonts are loaded, until the mode is opened"
        );
        rt.update(|s, tx| s.set_clock_mode(app::ClockMode::Theme, tx));
        settle(&mut rt);
        if rt.state.face.family.is_none() {
            assert!(
                rt.state.face.error.is_some() && !rt.state.can_send_clock(),
                "without a font there is nothing to send"
            );
            eprintln!("no system fonts: skipped");
            return;
        }
        let first = rt
            .state
            .face
            .art
            .clone()
            .expect("the face is drawn when the mode opens");
        assert!(
            rt.find("theme").is_some()
                && rt.find("canvas").is_none()
                && rt.find("presets").is_none()
        );
        assert!(
            rt.find("face-bold").is_some()
                && rt.find("clock").is_some()
                && rt.find("picker").is_none()
        );
        for palette in &PALETTES {
            assert!(
                rt.find(&format!("theme-{}", palette.id)).is_some(),
                "{} is offered",
                palette.id
            );
        }

        // Each choice draws the face again.
        click(&mut rt, "theme-nord");
        assert_eq!(Some(rt.state.face.palette), find("nord"));
        let nord = rt.state.face.art.clone().unwrap();
        assert!(nord != first);
        click(&mut rt, "accent-3");
        assert_eq!(rt.state.face.accent, 3);
        let orange = rt.state.face.art.clone().unwrap();
        assert!(orange != nord);
        let bold = rt.state.face.bold;
        click(&mut rt, "face-bold");
        assert_eq!(rt.state.face.bold, !bold);
        rt.update(|s, _| s.edit_face(|face| face.family = Some("No such family".into())));
        settle(&mut rt);
        assert!(
            rt.state.face.art.is_some()
                && rt.state.face.family.as_deref() != Some("No such family"),
            "a font that is gone gives way to the default"
        );
        assert!(
            !rt.state.dirty && rt.state.art == Artwork::default_artwork(),
            "the editor is not touched"
        );

        // What is sent is the face.
        let face = rt.state.face.art.clone().unwrap();
        assert_eq!(rt.state.clock_art().as_ref(), Some(&face));
        let blob = face.to_blob().unwrap();
        click(&mut rt, "clock-send");
        assert!(rt.state.clock_send.asking);
        assert_eq!(
            kb.with(|kb| kb.written.len()),
            0,
            "nothing is sent before the answer"
        );
        click(&mut rt, "clock-ask-send");
        until_idle(&mut rt);
        kb.with(|kb| {
            assert_eq!(
                kb.erased,
                vec![0, 1, 2, 3],
                "the clock's blocks and no others"
            );
            assert!(
                kb.flash[..usb::CLOCK_SEND_LEN] == blob[..usb::CLOCK_SEND_LEN],
                "the face"
            );
            assert!(
                kb.config_writes == 2 && kb.violations.is_empty() && !kb.frozen,
                "the screen goes to an image slot and back"
            );
        });
        click(&mut rt, "clock-done-ok");

        // "Edit a copy" puts it in the editor.
        click(&mut rt, "face-edit");
        assert!(
            rt.state.clock_mode == app::ClockMode::Custom
                && rt.state.art == face
                && !rt.state.dirty
        );
        assert!(rt.find("canvas").is_some());
    }

    /// The keyboard draws the clock from a copy it loaded earlier, and loads it again when what
    /// the screen shows changes: after an upload the screen is put on the clock, by way of an
    /// image slot if it is on the clock already.
    #[test]
    fn after_the_clock_artwork_the_screen_is_made_to_show_it() {
        use usb::DisplayMode::{Clock, Slot0, Slot1};
        // What the screen showed and the slots held, and what each settings write then put in
        // byte 33; whether the user is told to plug the keyboard in again.
        let cases = [
            ("slot", Slot0, (3, 0), vec![0u8], false),
            ("other-slot", Slot1, (3, 2), vec![0], false),
            ("clock", Clock, (3, 2), vec![1, 0], false),
            ("clock-slot-1", Clock, (0, 2), vec![2, 0], false),
            ("clock-alone", Clock, (0, 0), vec![], true),
        ];
        for (name, showing, (n0, n1), writes, replug) in cases {
            let mut record = record_with(n0, n1);
            record.set_display_mode(showing);
            let kb = SharedMock::new(MockKeyboard::new().with_record(record));
            let before = kb.with(|kb| kb.config());
            let folder = format!("clock-refresh-{name}");
            let _ = std::fs::remove_dir_all(backups(&folder));
            let mut rt = start_home();
            attach(&mut rt, kb.opener(), &folder);
            open_section(&mut rt, app::Section::Clock);
            click(&mut rt, "clock-send");
            click(&mut rt, "clock-ask-send");
            until_idle(&mut rt);

            let state = &rt.state.clock_send;
            assert!(
                state.done && state.refresh.is_none() && rt.state.message.is_none(),
                "{name}"
            );
            assert_eq!(state.replug, replug, "{name}");
            assert!(
                rt.find("clock-done-ok").is_some() && rt.find("clock-refresh-line").is_none(),
                "{name}"
            );
            let after = kb.with(|kb| kb.config());
            let shown: Vec<u8> = kb.with(|kb| {
                kb.written
                    .iter()
                    .filter(|report| report[3] == 0x06)
                    .map(|report| report[8 + 33])
                    .collect()
            });
            assert_eq!(
                shown, writes,
                "{name}: what each settings write made the screen show"
            );
            assert_eq!(kb.with(|kb| kb.config_writes), writes.len(), "{name}");
            assert_eq!(
                after.display_mode(),
                Some(Clock),
                "{name}: the screen ends on the clock"
            );
            let differ: Vec<usize> = (0..50)
                .filter(|&i| {
                    !(35..42).contains(&i) && i != 33 && before.bytes()[i] != after.bytes()[i]
                })
                .collect();
            assert!(
                differ.is_empty(),
                "{name}: nothing else is changed: {differ:?}"
            );
            assert_eq!(
                after.tail(),
                before.tail(),
                "{name}: the key scan mode and VIA protocol go back as they were read"
            );
            if !writes.is_empty() {
                assert_eq!(
                    rt.state.keyboard.info.as_ref().unwrap().config,
                    after,
                    "{name}: the page shows what was read back"
                );
                let saved = std::fs::read_dir(backups(&folder))
                    .expect("the settings were backed up first")
                    .count();
                assert_eq!(saved, writes.len(), "{name}: one backup before each write");
            }
            kb.with(|kb| assert!(kb.violations.is_empty() && !kb.frozen, "{name}"));
            click(&mut rt, "clock-done-ok");
            assert!(
                !rt.state.clock_send.done && !rt.state.modal_open(),
                "{name}"
            );
            let _ = std::fs::remove_dir_all(backups(&folder));
        }

        // A settings write that is never answered ends it: nothing more is sent, and it is
        // said. The report to leave unanswered is found by a run that goes through.
        let run = |at: Option<usize>| {
            let mut record = record_with(3, 0);
            record.set_display_mode(Clock);
            let mut keyboard = MockKeyboard::new().with_record(record);
            if let Some(at) = at {
                keyboard = keyboard.fault(at, usb::mock::Fault::NoReply);
            }
            let kb = SharedMock::new(keyboard);
            let mut rt = start_home();
            attach(&mut rt, kb.opener(), "clock-refresh-fails");
            open_section(&mut rt, app::Section::Clock);
            click(&mut rt, "clock-send");
            click(&mut rt, "clock-ask-send");
            until_idle(&mut rt);
            (kb, rt)
        };
        let (kb, _) = run(None);
        let first = kb
            .with(|kb| kb.written.iter().position(|report| report[3] == 0x06))
            .expect("a settings write");
        let (kb, rt) = run(Some(first));
        let (title, text) = rt.state.message.clone().expect("the failure is announced");
        assert!(
            title == "The screen was not switched" && text.contains("The clock artwork was sent"),
            "{title}: {text}"
        );
        assert!(rt.state.clock_send.refresh.is_none() && !rt.state.clock_send.done);
        assert_eq!(
            kb.with(|kb| kb.written.len()),
            first + 1,
            "nothing is sent after the write that went unanswered"
        );
        let _ = std::fs::remove_dir_all(backups("clock-refresh-fails"));
    }

    #[test]
    fn the_clock_artwork_is_sent_only_after_the_question() {
        let mut keyboard = MockKeyboard::new();
        keyboard.flash[0x4_0000..].fill(0x5A);
        let kb = SharedMock::new(keyboard);
        let before = kb.with(|kb| kb.config());
        let mut rt = start_home();
        assert!(!rt.state.can_send_clock(), "not without a keyboard");
        attach(&mut rt, kb.opener(), "clock-send");
        click(&mut rt, "home-refresh");
        until_idle(&mut rt);
        open_editor(&mut rt);
        draw(&mut rt);
        assert!(
            rt.state.dirty && rt.state.can_send_clock(),
            "unsaved artwork can be sent as it is"
        );
        let reads = kb.with(|kb| kb.written.len());

        click(&mut rt, "clock-send");
        assert!(rt.state.clock_send.asking && rt.state.modal_open());
        click(&mut rt, "clock-ask-cancel");
        assert!(!rt.state.clock_send.asking && rt.state.clock_send.job.is_none());
        assert_eq!(
            kb.with(|kb| kb.written.len()),
            reads,
            "Cancel sends nothing"
        );

        let blob = rt.state.art.to_blob().unwrap();
        click(&mut rt, "clock-send");
        click(&mut rt, "clock-ask-send");
        until_idle(&mut rt);
        kb.with(|kb| {
            assert_eq!(
                kb.erased,
                vec![0, 1, 2, 3],
                "the clock's blocks and no others"
            );
            assert!(
                kb.flash[..usb::CLOCK_SEND_LEN] == blob[..usb::CLOCK_SEND_LEN],
                "the artwork on the tab, drawing included"
            );
            assert!(
                kb.flash[0x4_0000..].iter().all(|&b| b == 0x5A),
                "the animation and the images are intact"
            );
            let after = kb.config();
            let differ: Vec<usize> = (0..50)
                .filter(|&i| !(35..42).contains(&i) && before.bytes()[i] != after.bytes()[i])
                .collect();
            assert!(
                differ.is_empty(),
                "the settings end as they were, but for the clock's time: {differ:?}"
            );
            assert!(kb.violations.is_empty() && !kb.frozen);
        });
        assert!(
            rt.state.clock_send.done && rt.state.modal_open() && rt.state.message.is_none(),
            "the result is announced"
        );
        assert!(rt.find("clock-done-ok").is_some() && rt.find("message-ok").is_none());
        let sent = kb.with(|kb| kb.written.len());
        click(&mut rt, "clock-done-ok");
        until_idle(&mut rt);
        assert!(!rt.state.clock_send.done && !rt.state.modal_open());
        assert!(rt.state.dirty, "sending is not saving to a file");
        assert_eq!(kb.with(|kb| kb.written.len()), sent, "OK sends nothing");

        // An erase that is never answered: nothing follows it, and the message says what to do.
        // (Report 48: 32 for the Home tab's read, then the job's own 16 before the erase.)
        let kb = SharedMock::new(MockKeyboard::new().fault(48, usb::mock::Fault::NoReply));
        let mut rt = start_home();
        attach(&mut rt, kb.opener(), "clock-send-fail");
        click(&mut rt, "home-refresh");
        until_idle(&mut rt);
        open_section(&mut rt, app::Section::Clock);
        assert_eq!(
            kb.with(|kb| kb.written.len()),
            32,
            "opening the Clock tab reads nothing"
        );
        click(&mut rt, "clock-send");
        click(&mut rt, "clock-ask-send");
        until_idle(&mut rt);
        assert_eq!(
            kb.with(|kb| kb.written.len()),
            49,
            "nothing after the unanswered erase"
        );
        let (title, text) = rt.state.message.clone().expect("the failure is announced");
        assert!(
            title == "The clock artwork was not sent"
                && text.contains("clock artwork is erased")
                && text.contains("unplug"),
            "{text}"
        );
    }

    #[test]
    fn the_clock_upload_window_can_be_stopped_in_the_data() {
        let kb = SharedMock::new(MockKeyboard::new());
        let mut rt = start_home();
        attach(&mut rt, kb.opener(), "clock-window");
        open_section(&mut rt, app::Section::Clock);
        rt.update(|s, _| {
            s.clock_send.job = Some(startup::Running::new(startup::Task::Send));
            s.clock_send
                .job
                .as_mut()
                .unwrap()
                .progress(usb::Progress::Erasing {
                    blocks: 4,
                    expected: std::time::Duration::from_millis(1380),
                });
        });
        settle(&mut rt);
        assert!(rt.find("clock-job-line").is_some());
        click(&mut rt, "clock-stop");
        assert!(
            !rt.state.clock_send.job.as_ref().unwrap().stopping,
            "not during the erase"
        );
        rt.update(|s, _| {
            s.clock_send
                .job
                .as_mut()
                .unwrap()
                .progress(usb::Progress::Data {
                    done: 50,
                    total: 100,
                })
        });
        settle(&mut rt);
        click(&mut rt, "clock-stop");
        assert!(rt.state.clock_send.job.as_ref().unwrap().stopping);
    }

    // ---------------------------------------------------------- images tab

    /// A settings record like the mock keyboard's, with these frame counts.
    fn record_with(n0: u8, n1: u8) -> ConfigRecord {
        let mut bytes = *MockKeyboard::new().config().bytes();
        (bytes[34], bytes[46]) = (n0, n1);
        ConfigRecord::from_bytes(bytes)
    }

    #[test]
    fn the_images_tab_plans_what_the_slots_allow() {
        use images::{Images, Plan, State};
        let kb = record_with(73, 17);
        let blocked =
            |images: &Images, record: &ConfigRecord, part: &str| match images.plan(Some(record)) {
                Plan::Blocked(why) => assert!(why.contains(part), "{why}"),
                other => panic!("{other:?} instead of a refusal about `{part}`"),
            };
        let mut im = Images::default();
        assert!(matches!(im.plan(None), Plan::Blocked(why) if why.contains("No keyboard")));
        assert_eq!(im.plan(Some(&kb)), Plan::Nothing);
        assert_eq!(
            (
                im.planned(0, Some(&kb)),
                im.planned(1, Some(&kb)),
                im.planned(0, None)
            ),
            (Some(73), Some(17), None)
        );

        // Settings alone, and slots given up: no image is sent.
        im.show = Some(usb::DisplayMode::Slot1);
        assert_eq!(
            im.plan(Some(&kb)),
            Plan::Settings {
                empty: [false, false]
            }
        );
        im.slots[1].empty = true;
        blocked(&im, &kb, "set to show slot 1");
        im.show = None;
        assert_eq!(
            im.plan(Some(&kb)),
            Plan::Settings {
                empty: [false, true]
            }
        );
        im.slots[0].empty = true;
        assert_eq!(
            im.plan(Some(&kb)),
            Plan::Settings {
                empty: [true, true]
            }
        );
        im.slots[1].empty = false;
        blocked(&im, &kb, "can't be emptied while slot 1 is kept");
        im.slots[0].empty = false;
        im.interval_ms = Some(250);
        assert_eq!(
            im.plan(Some(&kb)),
            Plan::Settings {
                empty: [false, false]
            }
        );
        im.interval_ms = None;

        // Slot 0 alone: at the length it has on the keyboard, which is what a GIF opens at.
        im.show_clip(0, Some(&kb), "a.gif", drawn_clip(13, 64, 48));
        assert_eq!(
            (im.state(0), im.slots[0].studio.fill),
            (State::New(73), gmk87_assets::clip::Fill::Repeat)
        );
        assert_eq!(
            im.slots[0].studio.slots().unwrap()[..15],
            [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 0, 1]
        );
        assert_eq!(im.plan(Some(&kb)), Plan::Slot0 { frames: 73 });
        assert_eq!(
            images::plan_line(&im.plan(Some(&kb))),
            "Sends slot 0 (73 frames). Slot 1 is kept."
        );
        im.slots[0].studio.set_length(40);
        blocked(&im, &kb, "Make slot 0 73 frames long");
        im.slots[0].studio.choose_all(false);
        blocked(&im, &kb, "No frames are chosen for slot 0");
        im.slots[0].studio.choose_all(true);

        // With a GIF in slot 1 as well both are sent, at any lengths that fit.
        assert_eq!(im.room(1, Some(&kb)), 50);
        im.show_clip(1, Some(&kb), "b.gif", drawn_clip(60, 64, 48));
        assert_eq!(
            im.state(1),
            State::New(50),
            "as many frames as there is room for"
        );
        assert_eq!(im.plan(Some(&kb)), Plan::Both { frames: [40, 50] });
        assert_eq!(
            images::plan_line(&im.plan(Some(&kb))),
            "Sends both slots: 40 frames in slot 0, 50 frames in slot 1."
        );
        im.slots[1].studio.set_length(51);
        blocked(&im, &kb, "make 91: the two hold 90 together");
        im.slots[1].studio.close();
        im.slots[1].empty = true;
        assert_eq!(im.plan(Some(&kb)), Plan::Both { frames: [40, 0] });

        // Slot 1 alone cannot be: the erase starts at slot 0.
        let mut im = Images::default();
        im.show_clip(1, Some(&kb), "b.gif", drawn_clip(5, 64, 48));
        assert_eq!(im.state(1), State::New(5));
        blocked(&im, &kb, "from the start of slot 0");
        im.slots[0].empty = true;
        assert_eq!(im.plan(Some(&kb)), Plan::Both { frames: [0, 5] });

        // On a keyboard with empty slots nothing stands in the way of either.
        let bare = record_with(0, 0);
        let mut im = Images::default();
        im.show_clip(1, Some(&bare), "b.gif", drawn_clip(5, 64, 48));
        assert_eq!(im.plan(Some(&bare)), Plan::Both { frames: [0, 5] });
        let mut im = Images::default();
        im.show_clip(0, Some(&bare), "a.gif", drawn_clip(5, 64, 48));
        assert_eq!(im.plan(Some(&bare)), Plan::Both { frames: [5, 0] });
        // Slot 1 where slot 0 would begin: a new slot 0 would land on it.
        let odd = record_with(0, 9);
        blocked(&im, &odd, "Slot 0 is empty on the keyboard");
        assert_eq!(
            (images::about(2), images::about(90)),
            (
                "about 10 seconds".to_string(),
                "about 5 minutes".to_string()
            )
        );
    }

    /// The app on the Images tab with a mock keyboard attached and read.
    fn start_images(open: usb::worker::Open, name: &str) -> Runtime<Editor> {
        let _ = std::fs::remove_dir_all(backups(name));
        let mut rt = start_home();
        attach(&mut rt, open, name);
        open_section(&mut rt, app::Section::Images);
        until_idle(&mut rt);
        rt
    }

    /// Puts a drawn GIF in a slot, standing still, at the length a newly opened one gets.
    fn fill_slot(rt: &mut Runtime<Editor>, i: usize, frames: usize) {
        rt.update(|s, _| {
            let record = s.keyboard.info.as_ref().map(|info| info.config);
            s.images.show_clip(
                i,
                record.as_ref(),
                &format!("drawn-{i}.gif"),
                drawn_clip(frames, 64, 48),
            );
            s.images.slots[i].studio.set_playing(false);
        });
        settle(rt);
    }

    /// Answers the question before an upload: the box first, then the button.
    fn confirm_upload(rt: &mut Runtime<Editor>) {
        click(rt, "images-send");
        assert!(rt.state.images.asking && !rt.state.images.accepted && rt.state.modal_open());
        assert!(rt.find("images-ask-warning").is_some() && rt.find("images-ask-untried").is_none());
        click(rt, "images-ask-send");
        assert!(
            rt.state.images.asking && rt.state.images.job.is_none(),
            "not without the box ticked"
        );
        click(rt, "images-ask-accept");
        assert!(rt.state.images.accepted);
        click(rt, "images-ask-send");
    }

    #[test]
    fn the_images_tab_has_an_editor_for_each_slot_side_by_side() {
        use images::{Plan, State};
        use studio::Which;
        let kb = SharedMock::new(MockKeyboard::new());
        let mut rt = start_images(kb.opener(), "images-edit");
        assert_eq!(
            kb.with(|kb| kb.written.len()),
            32,
            "opening the tab reads the keyboard once"
        );
        assert_eq!(
            images::standing(&rt.state),
            "On the keyboard: 73 frames in slot 0, 17 in slot 1, 0 blocks free."
        );
        assert!(rt.find("slot0-card").is_some() && rt.find("slot1-card").is_some());
        assert!(rt.find("slot0-source").is_none() && !rt.state.can_send_images());
        assert_eq!(rt.state.images_plan(), Plan::Nothing);

        // Open GIF on slot 0 asks for a file; beside a kept slot 1 it takes the keyboard's length.
        let path = gif_file("images-open", 20);
        click(&mut rt, "slot0-open");
        let (kind, options) = rt.file_dialog().expect("a file dialog");
        assert!(kind == FileDialogKind::Open && options.title.contains("slot 0"));
        rt.resolve_file_dialog(Some(path.clone())).unwrap();
        for _ in 0..2000 {
            rt.frame(1.0 / 60.0);
            if rt.state.images.slots[0].studio.loading().is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let _ = std::fs::remove_file(&path);
        let st = &rt.state.images.slots[0].studio;
        assert_eq!(
            (
                st.clip.as_ref().map(|clip| clip.frames.len()),
                st.length,
                st.chosen_frames().len()
            ),
            (Some(20), 73, 20)
        );
        assert_eq!(rt.state.images_plan(), Plan::Slot0 { frames: 73 });
        assert!(rt.state.can_send_images());
        assert!(
            rt.find("slot0-source").is_some()
                && rt.find("slot0-screen").is_some()
                && rt.find("slot0-frame-19").is_some()
        );
        assert!(rt.find("slot0-fill").is_some() && rt.find("slot0-match").is_none());
        assert_eq!(
            images::tally(st),
            "20 of 20 chosen, laid over the slot's 73:"
        );

        // It plays at the slots' pace: 100 ms a frame on this keyboard.
        let from = rt.state.images.slots[0].studio.slot;
        settle(&mut rt);
        let moved = rt.state.images.slots[0].studio.slot - from;
        assert!(
            (4..=6).contains(&moved),
            "half a second is five frames: {moved}"
        );
        click(&mut rt, "slot0-play");
        assert!(!rt.state.images.slots[0].studio.playing);

        // The length is the slot's own; at another length slot 1 would move.
        rt.update(|s, _| s.edit_studio(Which::Slot(0)).set_length(10));
        settle(&mut rt);
        assert_eq!(
            images::tally(&rt.state.images.slots[0].studio),
            "20 of 20 chosen: 10 evenly spaced ones are used."
        );
        assert!(matches!(rt.state.images_plan(), Plan::Blocked(_)) && !rt.state.can_send_images());
        click(&mut rt, "slot0-frame-0");
        assert!(!rt.state.images.slots[0].studio.chosen[0]);
        click(&mut rt, "slot0-match");
        assert_eq!(
            (
                rt.state.images.slots[0].studio.length,
                rt.state.images_plan()
            ),
            (73, Plan::Slot0 { frames: 73 })
        );

        // Slot 1 beside it gets the room that is left, and its own crop.
        rt.update(|s, _| s.edit_studio(Which::Slot(0)).set_length(60));
        fill_slot(&mut rt, 1, 40);
        assert_eq!(
            (rt.state.images.state(0), rt.state.images.state(1)),
            (State::New(60), State::New(30))
        );
        assert_eq!(rt.state.images_plan(), Plan::Both { frames: [60, 30] });
        assert!(
            rt.find("slot0-source").is_some() && rt.find("slot1-source").is_some(),
            "both editors at once"
        );
        rt.update(|s, _| s.edit_studio(Which::Slot(1)).set_zoom(2.0));
        settle(&mut rt);
        let (x, y) = rt.find("slot1-source").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x - 400.0, y);
        rt.pointer_up(x - 400.0, y);
        settle(&mut rt);
        assert_eq!(
            rt.state.images.slots[1].studio.framing.centre[0], 0.25,
            "as far left as the picture goes"
        );
        assert_eq!(
            rt.state.images.slots[0].studio.framing.centre,
            [0.5, 0.5],
            "slot 0's crop is its own"
        );
        let (frames0, frames1) = (
            rt.state.images.slots[0].studio.frames().unwrap(),
            rt.state.images.slots[1].studio.frames().unwrap(),
        );
        assert_eq!((frames0.len(), frames1.len()), (60, 30));

        // Remove takes the GIF away; a slot without one is kept, or given up.
        click(&mut rt, "slot1-close");
        assert_eq!(rt.state.images.state(1), State::Keep);
        click(&mut rt, "slot1-empty");
        assert_eq!(
            (rt.state.images.state(1), rt.state.images_plan()),
            (State::Empty, Plan::Both { frames: [60, 0] })
        );
        kb.with(|kb| {
            assert!(
                kb.written.len() == 32 && kb.config_writes == 0,
                "nothing was sent while editing"
            )
        });
    }

    #[test]
    fn slot_0_alone_is_sent_after_the_question_and_slot_1_is_kept() {
        // Two frames in slot 0 and one in slot 1, with images in every block.
        let mut keyboard = MockKeyboard::new().with_record(record_with(2, 1));
        keyboard.flash[0x26_0000..].fill(0x5A);
        let kb = SharedMock::new(keyboard);
        let before = kb.with(|kb| kb.config());
        let mut rt = start_images(kb.opener(), "images-slot0");
        fill_slot(&mut rt, 0, 5);
        assert_eq!(rt.state.images_plan(), images::Plan::Slot0 { frames: 2 });
        let frames = rt.state.images.slots[0].studio.frames().unwrap();

        click(&mut rt, "images-send");
        click(&mut rt, "images-ask-cancel");
        assert!(!rt.state.images.asking);
        kb.with(|kb| assert!(kb.written.len() == 32 && kb.erased.is_empty()));
        confirm_upload(&mut rt);
        until_idle(&mut rt);
        // The window stays up to say so, until it is acknowledged; the page gets no panel.
        assert_eq!(rt.state.images.replaced, Some(images::Kind::Slot0));
        assert!(
            rt.state.modal_open()
                && rt.state.images.outcome.is_none()
                && rt.state.startup.restore.is_none()
        );
        click(&mut rt, "images-done-ok");
        assert!(rt.state.images.replaced.is_none() && !rt.state.modal_open());
        assert!(rt.find("images-done-ok").is_none() && rt.find("images-outcome").is_none());
        kb.with(|kb| {
            assert_eq!(kb.erased, vec![38, 39], "slot 0's blocks and no others");
            assert!(
                kb.flash[0x28_0000..].iter().all(|&b| b == 0x5A),
                "slot 1 is intact"
            );
            for (k, frame) in frames.iter().enumerate() {
                assert!(
                    kb.block(38 + k)[..usb::FRAME_BYTES] == frame.to_bytes()[..],
                    "frame {k} is what the page showed"
                );
            }
            assert_eq!(kb.config().slot_frames(), (2, 1));
            assert!(
                kb.config().same_settings(before.bytes()) && kb.violations.is_empty() && !kb.frozen
            );
        });
        assert_eq!(usb::backup::pending(&backups("images-slot0")), None);
        assert_eq!(
            rt.state.keyboard.info.as_ref().unwrap().config,
            kb.with(|kb| kb.config())
        );
    }

    #[test]
    fn both_slots_are_sent_with_their_new_lengths_and_settings() {
        let mut keyboard = MockKeyboard::new();
        keyboard.flash[0x26_0000..].fill(0x5A);
        let kb = SharedMock::new(keyboard);
        let mut rt = start_images(kb.opener(), "images-both");
        fill_slot(&mut rt, 0, 12);
        fill_slot(&mut rt, 1, 12);
        rt.update(|s, _| {
            s.edit_studio(studio::Which::Slot(0)).set_length(3);
            s.edit_studio(studio::Which::Slot(1)).set_length(2);
            s.set_image_interval(250);
        });
        settle(&mut rt);
        let (x, y) = rt.find("images-show").unwrap();
        rt.pointer_down(x + 60.0, y);
        rt.pointer_up(x + 60.0, y);
        settle(&mut rt);
        assert_eq!(
            rt.state.images.show,
            Some(usb::DisplayMode::Slot1),
            "the last choice of three"
        );
        assert_eq!(
            rt.state.images_plan(),
            images::Plan::Both { frames: [3, 2] }
        );
        let (title, words) = images::question(&rt.state.images_plan());
        assert_eq!(
            (title.as_str(), words.as_str()),
            (
                "Replace the images in both slots?",
                "It takes about 15 seconds. Do not unplug the keyboard until it is done."
            )
        );
        let sent: Vec<usb::Frame> = (0..2)
            .flat_map(|i| rt.state.images.slots[i].studio.frames().unwrap())
            .collect();

        confirm_upload(&mut rt);
        until_idle(&mut rt);
        assert_eq!(rt.state.images.replaced, Some(images::Kind::Both));
        assert_eq!(rt.state.status, "Images replaced");
        click(&mut rt, "images-done-ok");
        assert!(!rt.state.modal_open());
        kb.with(|kb| {
            assert_eq!(kb.erased, vec![38, 39, 40, 41, 42]);
            for (k, frame) in sent.iter().enumerate() {
                assert!(
                    kb.block(38 + k)[..usb::FRAME_BYTES] == frame.to_bytes()[..],
                    "frame {k}"
                );
            }
            assert!(
                kb.block(43).iter().all(|&b| b == 0x5A),
                "blocks past the new counts are left alone"
            );
            let record = kb.config();
            assert_eq!(
                (
                    record.slot_frames(),
                    record.frame_interval_ms(),
                    record.display_mode()
                ),
                ((3, 2), 250, Some(usb::DisplayMode::Slot1))
            );
            assert!(kb.violations.is_empty() && !kb.frozen);
        });
        // The page follows the keyboard again.
        assert_eq!(
            (rt.state.images.show, rt.state.images.interval_ms),
            (None, None)
        );
        assert_eq!(
            images::standing(&rt.state),
            "On the keyboard: 3 frames in slot 0, 2 in slot 1, 85 blocks free."
        );
    }

    #[test]
    fn slot_settings_are_saved_without_a_question_and_without_an_erase() {
        let kb = SharedMock::new(MockKeyboard::new());
        let mut rt = start_images(kb.opener(), "images-settings");
        assert!(!rt.state.can_send_images());
        let (x, y) = rt.find("images-show").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert_eq!(
            rt.state.images.show,
            Some(usb::DisplayMode::Slot0),
            "the middle choice"
        );
        click(&mut rt, "slot1-empty");
        assert_eq!(
            rt.state.images_plan(),
            images::Plan::Settings {
                empty: [false, true]
            }
        );
        click(&mut rt, "images-send");
        assert!(!rt.state.images.asking, "a settings write asks nothing");
        until_idle(&mut rt);
        assert!(
            matches!(rt.state.images.outcome, Some(images::Outcome::Saved { .. })),
            "{:?}",
            rt.state.images.outcome
        );
        kb.with(|kb| {
            assert_eq!(
                (kb.config().display_mode(), kb.config().slot_frames()),
                (Some(usb::DisplayMode::Slot0), (73, 0))
            );
            assert!(
                kb.config_writes == 1 && kb.erased.is_empty() && !kb.commands().contains(&0x23)
            );
        });
        assert_eq!(
            std::fs::read_dir(backups("images-settings"))
                .unwrap()
                .count(),
            1,
            "the settings were backed up"
        );
        assert_eq!(rt.state.images_plan(), images::Plan::Nothing);
    }

    #[test]
    fn a_failed_image_upload_offers_the_settings_back_only_while_they_still_fit() {
        // Slot 0 alone: the erase (report 67) is carried out and never answered. Slot 1 is
        // counted out on the keyboard and its images are still there.
        let kb = SharedMock::new(
            MockKeyboard::new()
                .with_record(record_with(2, 1))
                .fault(67, usb::mock::Fault::NoReply),
        );
        let before = kb.with(|kb| kb.config());
        let mut rt = start_images(kb.opener(), "images-fail");
        fill_slot(&mut rt, 0, 5);
        confirm_upload(&mut rt);
        until_idle(&mut rt);
        let Some(images::Outcome::Failed(failure)) = &rt.state.images.outcome else {
            panic!("{:?}", rt.state.images.outcome)
        };
        assert!(
            failure.stage == usb::Stage::Erase && failure.incomplete == Some(usb::Region::Slot0)
        );
        assert_eq!(rt.state.startup.restore, Some(before));
        assert_eq!(
            kb.with(|kb| (kb.written.len(), kb.config().slot_frames())),
            (68, (2, 0))
        );
        assert!(
            usb::backup::pending(&backups("images-fail"))
                .is_some_and(|(_, record)| record == before)
        );
        assert!(
            rt.find("startup-restore-panel").is_some(),
            "the offer is on this tab too"
        );
        assert!(
            !rt.state.can_send_images() && !rt.state.can_send_startup(),
            "nothing else is sent before that"
        );
        click(&mut rt, "startup-restore");
        until_idle(&mut rt);
        assert_eq!(kb.with(|kb| kb.config().slot_frames()), (2, 1));
        assert!(rt.state.startup.restore.is_none() && rt.find("startup-restore-panel").is_none());
        assert_eq!(usb::backup::pending(&backups("images-fail")), None);

        // Both slots: after the erase the old counts describe nothing, so they are not offered.
        let kb = SharedMock::new(MockKeyboard::new().fault(67, usb::mock::Fault::NoReply));
        let mut rt = start_images(kb.opener(), "images-fail-both");
        fill_slot(&mut rt, 0, 5);
        fill_slot(&mut rt, 1, 5);
        rt.update(|s, _| s.edit_studio(studio::Which::Slot(0)).set_length(2));
        settle(&mut rt);
        confirm_upload(&mut rt);
        until_idle(&mut rt);
        let Some(images::Outcome::Failed(failure)) = &rt.state.images.outcome else {
            panic!("{:?}", rt.state.images.outcome)
        };
        assert!(
            failure.incomplete == Some(usb::Region::Slots)
                && failure.to_string().contains("not to be restored"),
            "{failure}"
        );
        assert!(rt.state.startup.restore.is_none() && rt.find("startup-restore-panel").is_none());
        assert_eq!(
            kb.with(|kb| kb.config().slot_frames()),
            (2, 5),
            "the keyboard counts the new frames"
        );
    }

    #[test]
    fn the_image_upload_window_counts_frames_and_can_be_stopped() {
        let kb = SharedMock::new(MockKeyboard::new());
        let mut rt = start_images(kb.opener(), "images-window");
        rt.update(|s, _| {
            s.images.started(images::Kind::Both, 90);
            let job = &mut s.images.job.as_mut().unwrap().1;
            job.progress(usb::Progress::Erasing {
                blocks: 90,
                expected: std::time::Duration::from_millis(31_050),
            });
        });
        settle(&mut rt);
        let line =
            |rt: &Runtime<Editor>| images::job_line(&rt.state.images.job.as_ref().unwrap().1);
        assert!(
            line(&rt).0.contains("about 32 seconds, by an estimate"),
            "{}",
            line(&rt).0
        );
        click(&mut rt, "images-stop");
        assert!(
            !rt.state.images.job.as_ref().unwrap().1.stopping,
            "not during the erase"
        );
        let mut answer = CloseResponse::Close;
        rt.update(|s, tx| answer = app::on_close_request(s, tx));
        assert_eq!(
            answer,
            CloseResponse::Close,
            "this job was only drawn: the keyboard thread has none"
        );
        // The bar is the erase and the data together: a quarter of 90 frames, after an erase
        // that took this test a moment, is a little over a quarter.
        let part = line(&rt).1.expect("the erase moves the bar by the clock");
        assert!(part > 0.0 && part < 0.14, "{part}");
        rt.update(|s, _| {
            s.images
                .job
                .as_mut()
                .unwrap()
                .1
                .progress(usb::Progress::Data {
                    done: 1_458_000,
                    total: 5_832_000,
                })
        });
        settle(&mut rt);
        let (words, part) = line(&rt);
        assert!(
            matches!(
                words.as_str(),
                "Sending the frames: 25%" | "Sending the frames: 26%"
            ),
            "{words}"
        );
        assert!(
            part.is_some_and(|part| (0.25..0.27).contains(&part)),
            "{part:?}"
        );
        click(&mut rt, "images-stop");
        assert!(rt.state.images.job.as_ref().unwrap().1.stopping);
    }

    #[test]
    fn the_default_images_come_at_the_factory_lengths_and_frame_time() {
        use images::{Images, Plan, State};
        let blocked =
            |images: &Images, record: &ConfigRecord, part: &str| match images.plan(Some(record)) {
                Plan::Blocked(why) => assert!(why.contains(part), "{why}"),
                other => panic!("{other:?} instead of a refusal about `{part}`"),
            };
        // On a keyboard that counts its slots as the factory did, slot 0 can be put back alone.
        let kb = record_with(73, 17);
        let mut im = Images::default();
        im.show_default(0).unwrap();
        assert_eq!(
            (im.state(0), im.state(1), im.interval_ms),
            (State::New(73), State::Keep, Some(100))
        );
        assert_eq!(
            im.slots[0].studio.slots(),
            Some((0..73).collect()),
            "each frame of the slot is one of its own"
        );
        assert_eq!(
            images::tally(&im.slots[0].studio),
            "73 of 73 chosen: one for each frame of the slot."
        );
        assert_eq!(im.plan(Some(&kb)), Plan::Slot0 { frames: 73 });
        // Slot 1 alone cannot be, as with any GIF; both together can.
        let mut im = Images::default();
        im.show_default(1).unwrap();
        assert_eq!(
            (im.state(1), im.slots[1].studio.slots()),
            (State::New(17), Some((0..17).collect()))
        );
        blocked(&im, &kb, "from the start of slot 0");
        im.show_default(0).unwrap();
        assert_eq!(im.plan(Some(&kb)), Plan::Both { frames: [73, 17] });
        assert_eq!(
            images::plan_line(&im.plan(Some(&kb))),
            "Sends both slots: 73 frames in slot 0, 17 frames in slot 1."
        );

        // On a keyboard whose slots were changed since, the lengths and the frame time are the
        // factory's all the same: not the keyboard's, which a GIF would take.
        let mut changed = record_with(5, 3);
        changed.set_frame_interval_ms(250);
        let mut im = Images::default();
        im.show_default(0).unwrap();
        assert_eq!(
            (im.state(0), im.interval(Some(&changed))),
            (State::New(73), 100)
        );
        blocked(
            &im,
            &changed,
            "Slot 0 has 5 frames on the keyboard and 73 here",
        );
        im.show_default(1).unwrap();
        assert_eq!(im.plan(Some(&changed)), Plan::Both { frames: [73, 17] });
        // Beside a GIF there is the room the slots have together, as ever.
        im.slots[1].studio.set_length(18);
        blocked(&im, &changed, "make 91: the two hold 90 together");
    }

    #[test]
    fn the_default_images_are_sent_as_the_factory_wrote_them() {
        // A keyboard whose slots were changed since: other counts, another pace, other pictures.
        let mut record = record_with(5, 3);
        record.set_frame_interval_ms(250);
        let mut keyboard = MockKeyboard::new().with_record(record);
        keyboard.flash[..0x26_0000].fill(0xA5);
        keyboard.flash[0x26_0000..].fill(0x5A);
        let kb = SharedMock::new(keyboard);
        let mut rt = start_images(kb.opener(), "images-default");
        assert_eq!(
            images::standing(&rt.state),
            "On the keyboard: 5 frames in slot 0, 3 in slot 1, 82 blocks free."
        );

        // One button for both slots. They are on the page as GIFs would be, and nothing is sent.
        click(&mut rt, "images-defaults");
        assert_eq!(
            (rt.state.images.state(0), rt.state.images.state(1)),
            (images::State::New(73), images::State::New(17))
        );
        assert_eq!(
            rt.state.images.interval(Some(&record)),
            100,
            "the factory's time for each frame"
        );
        assert_eq!(
            rt.state.images_plan(),
            images::Plan::Both { frames: [73, 17] }
        );
        assert_eq!(rt.state.status, "Opened the default images");
        for (i, last) in [(0, 72), (1, 16)] {
            let st = &rt.state.images.slots[i].studio;
            assert_eq!(
                (st.name.as_str(), st.clip.as_ref().map(|clip| clip.size)),
                (images::DEFAULT_NAME, Some((240, 135)))
            );
            assert!(
                rt.find(&format!("slot{i}-source")).is_some()
                    && rt.find(&format!("slot{i}-screen")).is_some()
            );
            assert!(
                rt.find(&format!("slot{i}-frame-{last}")).is_some()
                    && rt.find(&format!("slot{i}-fill")).is_none()
            );
        }
        assert!(
            rt.state.can_send_images()
                && !rt.state.images.asking
                && rt.state.images.job.is_none()
                && !rt.state.modal_open()
        );
        kb.with(|kb| {
            assert!(
                kb.written.len() == 32 && kb.config_writes == 0 && kb.erased.is_empty(),
                "opening them sends nothing"
            )
        });

        // They go by the usual button and the usual question, with its box.
        let (title, words) = images::question(&rt.state.images_plan());
        assert_eq!(
            (title.as_str(), words.as_str()),
            (
                "Replace the images in both slots?",
                "It takes about 5 minutes. Do not unplug the keyboard until it is done."
            )
        );
        confirm_upload(&mut rt);
        until(&mut rt, "the images are sent", |s| {
            s.images.job.is_none() && !s.keyboard_busy()
        });
        assert_eq!(
            (rt.state.images.replaced, rt.state.images.outcome.as_ref()),
            (Some(images::Kind::Both), None)
        );
        click(&mut rt, "images-done-ok");
        kb.with(|kb| {
            assert_holds(kb, 38, DEFAULT_SLOTS[0], 73, "slot 0");
            assert_holds(kb, 38 + 73, DEFAULT_SLOTS[1], 17, "slot 1");
            assert_eq!(
                kb.erased,
                (38..128).collect::<Vec<u8>>(),
                "the slots' blocks and no others"
            );
            assert!(
                kb.flash[..0x26_0000].iter().all(|&b| b == 0xA5),
                "the clock and the startup animation are intact"
            );
            let now = kb.config();
            assert_eq!(
                (
                    now.slot_frames(),
                    now.frame_interval_ms(),
                    now.display_mode()
                ),
                ((73, 17), 100, record.display_mode())
            );
            assert!(kb.violations.is_empty() && !kb.frozen);
        });
        assert_eq!(
            std::fs::read_dir(backups("images-default"))
                .unwrap()
                .count(),
            1,
            "the settings were backed up"
        );
        assert_eq!(
            images::standing(&rt.state),
            "On the keyboard: 73 frames in slot 0, 17 in slot 1, 0 blocks free."
        );
    }

    /// Clicks a section's tab down the left side.
    fn open_section(rt: &mut Runtime<Editor>, section: app::Section) {
        click(rt, &format!("section-tab-{}", section.index()));
    }

    #[test]
    fn the_tabs_switch_sections_and_the_clock_editor_keeps_its_work() {
        use app::Section;
        let mut rt = start();
        assert!(rt.find("canvas").is_some() && rt.find("top-bar").is_some());
        draw(&mut rt);
        let drawn = rt.state.art.clone();
        assert!(rt.state.dirty);

        for section in Section::ALL {
            open_section(&mut rt, section);
            assert_eq!(rt.state.section, section);
            let keys = rt.find("keys-read").is_some() && rt.find("keys-board").is_some();
            assert_eq!(keys, section == Section::Keys, "the keys tab is built");
            let macros = rt.find("macros-read").is_some() && rt.find("macro-15").is_some();
            assert_eq!(
                macros,
                section == Section::Macros,
                "the macros tab is built"
            );
            let firmware =
                rt.find("firmware-flash").is_some() && rt.find("firmware-V0104").is_some();
            assert_eq!(
                firmware,
                section == Section::Firmware,
                "the firmware tab is built"
            );
            assert_eq!(
                rt.find("debug-page").is_some(),
                section == Section::Debug,
                "the debug tab is built"
            );
            let editor = rt.find("canvas").is_some() && rt.find("top-bar").is_some();
            let home = rt.find("home-refresh").is_some();
            let lighting = rt.find("light-save").is_some();
            let startup = rt.find("startup-open").is_some();
            assert_eq!(
                startup,
                section == Section::Startup,
                "the startup tab is built"
            );
            let images = rt.find("images-send").is_some();
            assert_eq!(
                images,
                section == Section::Images,
                "the images tab is built"
            );
            let time = rt.find("time-sync-set").is_some();
            assert_eq!(
                time,
                section == Section::TimeSync,
                "the time sync tab is built"
            );
            match section {
                Section::Clock => {
                    assert!(editor && !home && !lighting, "the clock tab is the editor")
                }
                Section::Home => assert!(
                    home && !editor && !lighting,
                    "the home tab is the keyboard's page"
                ),
                Section::Lighting => {
                    assert!(lighting && !editor && !home, "the lighting tab is built")
                }
                _ => assert!(
                    !editor && !home && !lighting,
                    "{section:?} has a page of its own"
                ),
            }
            assert!(
                rt.find("unsaved").is_some(),
                "unsaved work is flagged on every tab"
            );
        }

        // Closing from another tab still asks about the clock artwork.
        open_section(&mut rt, Section::Home);
        let mut answer = CloseResponse::Close;
        rt.update(|s, tx| answer = app::on_close_request(s, tx));
        assert_eq!(answer, CloseResponse::Defer);
        settle(&mut rt);
        click(&mut rt, "unsaved-cancel");

        open_section(&mut rt, Section::Clock);
        assert_eq!(rt.state.art, drawn, "nothing was lost on the way");
        assert_eq!(rt.state.selected, idx::COLON);
        command(&mut rt, 'z', false);
        assert!(!rt.state.dirty, "and it can still be undone");
    }

    #[test]
    fn the_clock_editors_keys_do_nothing_on_the_other_tabs() {
        use app::Section;
        let mut rt = start();
        draw(&mut rt);
        let drawn = rt.state.art.clone();
        open_section(&mut rt, Section::Lighting);
        command(&mut rt, 'z', false);
        assert_eq!(rt.state.art, drawn, "Ctrl+Z is the clock editor's");
        command(&mut rt, 'o', false);
        assert!(
            rt.state.pending.is_none() && rt.file_dialog().is_none(),
            "so is Ctrl+O"
        );
        command(&mut rt, 's', false);
        assert!(rt.file_dialog().is_none() && rt.state.dirty, "and Ctrl+S");

        // Up and Down on a tab walk the sections, and wrap.
        typed(&mut rt, Key::Down);
        assert_eq!(rt.state.section, Section::Keys);
        typed(&mut rt, Key::Up);
        typed(&mut rt, Key::Up);
        assert_eq!(rt.state.section, Section::Home);
        typed(&mut rt, Key::Up);
        assert_eq!(rt.state.section, Section::Debug);
        typed(&mut rt, Key::Up);
        assert_eq!(rt.state.section, Section::Firmware);

        // The Debug tab stands at the foot of the bar, apart from the others.
        let (_, firmware) = rt.find("section-tab-8").unwrap();
        let (_, debug) = rt.find("section-tab-9").unwrap();
        assert!(
            debug - firmware > 150.0 && debug > WINDOW.1 - 80.0 && debug < WINDOW.1 - 28.0,
            "{firmware} {debug}"
        );
    }

    #[test]
    fn leaving_the_clock_tab_finishes_the_text_being_typed() {
        use app::Section;
        let mut rt = start();
        icon(&mut rt);
        rt.update(|s, _| {
            s.set_color(INK);
            s.set_tool(app::Tool::Text);
            s.set_font_size(20);
        });
        if rt.state.font_family.is_none() {
            eprintln!("no system fonts: skipped");
            return;
        }
        tap(&mut rt, 4, 4);
        typed(&mut rt, Key::Text("Hi".into()));
        assert_ne!(rt.state.draft, app::Draft::None);
        open_section(&mut rt, Section::Images);
        assert_eq!(rt.state.draft, app::Draft::None);
        assert_eq!(
            rt.state.stack().name(2),
            "Text: Hi",
            "the text was kept, not dropped"
        );
        let kept = rt.state.doc.clone();
        typed(&mut rt, Key::Text("more".into()));
        typed(&mut rt, Key::Backspace);
        assert_eq!(
            rt.state.doc, kept,
            "typing on another tab doesn't reach the artwork"
        );
    }

    #[test]
    fn the_canvas_view_is_where_it_was_left_after_visiting_another_tab() {
        use app::Section;
        let mut rt = start();
        rt.update(|s, tx| s.zoom_centred(12.0, tx));
        settle(&mut rt);
        rt.update(|_, tx| {
            tx.scroll_to_instant(app::CANVAS_SCROLL, 700.0, 400.0);
            tx.scroll_to_instant(app::IMAGE_LIST, 0.0, 600.0);
        });
        settle(&mut rt);
        let (zoom, scroll, list) = (
            rt.state.zoom,
            rt.state.scroll.get(),
            rt.state.list_scroll.get(),
        );
        assert!(
            zoom == 12.0 && scroll[0] > 0.0 && scroll[1] > 0.0,
            "scrolled: {scroll:?}"
        );
        assert!(list[1] > 0.0, "the image list is scrolled too: {list:?}");

        open_section(&mut rt, Section::Startup);
        open_section(&mut rt, Section::Clock);
        assert_eq!((rt.state.zoom, rt.state.scroll.get()), (zoom, scroll));
        assert_eq!(rt.state.list_scroll.get(), list);
        assert!(!rt.state.fit, "a zoom chosen by hand isn't refitted");
    }

    /// Move the pointer over an image pixel and report the cursor shown there.
    fn cursor_over(rt: &mut Runtime<Editor>, px: i32, py: i32) -> Cursor {
        let (x, y) = at(rt, px, py);
        rt.pointer_move(x, y);
        settle(rt);
        rt.cursor()
    }

    #[test]
    fn the_cursor_shows_what_the_text_and_move_tools_will_do() {
        let mut rt = start();
        icon(&mut rt);
        assert_eq!(
            cursor_over(&mut rt, 40, 16),
            Cursor::Default,
            "the pencil has no special cursor"
        );
        rt.update(|s, _| {
            s.set_tool(app::Tool::Text);
            s.set_font_size(20);
        });
        if rt.state.font_family.is_none() {
            eprintln!("no system fonts: skipped");
            return;
        }
        tap(&mut rt, 4, 4);
        typed(&mut rt, Key::Text("Hi".into()));
        typed(&mut rt, Key::Enter);
        let (x0, y0, x1, y1) = rt.state.stack().layers[1].bounds(88).unwrap();
        let (inside, outside) = (((x0 + x1) / 2) as i32, x1 as i32 + 8);
        let mid = ((y0 + y1) / 2) as i32;

        // Text tool: an I-beam over the text it can edit, and only there.
        assert_eq!(cursor_over(&mut rt, inside, mid), Cursor::Text);
        assert_eq!(cursor_over(&mut rt, outside, mid), Cursor::Default);
        // The icon's own artwork is not text.
        click(&mut rt, "layer-visible-2");
        assert_eq!(
            cursor_over(&mut rt, inside, mid),
            Cursor::Default,
            "hidden text can't be clicked"
        );
        click(&mut rt, "layer-visible-2");

        // Move tool: the move arrows wherever there is a layer to move.
        rt.update(|s, _| s.set_tool(app::Tool::Move));
        assert_eq!(cursor_over(&mut rt, outside, mid), Cursor::Move);
        assert_eq!(cursor_over(&mut rt, inside, mid), Cursor::Move);
        // The Background image's opaque background can't be moved.
        click(&mut rt, "image-0");
        assert_eq!(cursor_over(&mut rt, 100, 60), Cursor::NotAllowed);
        click(&mut rt, "layer-add");
        assert_eq!(cursor_over(&mut rt, 100, 60), Cursor::Move);
    }

    #[test]
    fn a_background_that_differs_behind_the_digits_is_called_out() {
        let mut rt = start();
        settle(&mut rt);
        assert!(rt.state.repeat_warning.is_none() && rt.find("repeat-warning").is_none());
        rt.update(|s, _| {
            s.set_color(INK);
            s.pencil_size = 3;
        });
        // In the top-left corner of the second time digit's place, (48, 48), where every digit
        // is transparent: the digits are baked over the first place, (16, 48), which has no dot.
        tap(&mut rt, 49, 49);
        let s = &rt.state;
        assert_eq!(s.art.images[idx::BACKGROUND].get(49, 49), INK);
        assert_ne!(
            s.art.images[idx::TIME_DIGIT + 2].get(1, 1),
            INK,
            "the digit can't show it"
        );
        let warning = s.repeat_warning.clone().expect("the mismatch is reported");
        assert!(
            warning.contains("time digits") && !warning.contains("date"),
            "{warning}"
        );
        assert!(rt.find("repeat-warning").is_some());

        command(&mut rt, 'z', false);
        assert!(rt.state.repeat_warning.is_none());

        // A dot behind the first place is baked into every digit, so the others repeat it.
        tap(&mut rt, 17, 49);
        assert_eq!(rt.state.art.images[idx::TIME_DIGIT + 2].get(1, 1), INK);
        assert!(rt.state.repeat_warning.is_some());
        command(&mut rt, 'z', false);

        // Behind something drawn in one place only, there is nothing to warn about.
        tap(&mut rt, 165, 50);
        assert!(rt.state.repeat_warning.is_none());
    }

    #[test]
    fn the_eraser_clears_a_layer_back_to_transparent() {
        let mut rt = start();
        icon(&mut rt);
        let original = rt.state.art.clone();
        rt.update(|s, _| {
            s.add_layer();
            s.set_color(INK);
            s.pencil_size = 9;
        });
        tap(&mut rt, 40, 16);
        assert_eq!(pixel(&rt, 40, 16), INK);
        assert_eq!(pixel(&rt, 43, 16), INK);

        rt.update(|s, _| {
            s.set_tool(app::Tool::Eraser);
            s.eraser_size = 3;
        });
        tap(&mut rt, 40, 16);
        assert_eq!(
            pixel(&rt, 40, 16),
            original.images[idx::CONNECTION].get(40, 16),
            "the background shows"
        );
        assert_eq!(
            rt.state.stack().layers[1].pixels[16 * 88 + 40],
            [0, 0, 0, 0]
        );
        assert_eq!(
            pixel(&rt, 43, 16),
            INK,
            "outside the eraser it is untouched"
        );
        command(&mut rt, 'z', false);
        assert_eq!(pixel(&rt, 40, 16), INK, "erasing is one undo step");

        // On the artwork layer it lets the Background image through.
        click(&mut rt, "layer-1");
        let (x, y) = (0..88 * 32)
            .map(|i| (i % 88, i / 88))
            .find(|&(x, y)| rt.state.stack().layers[0].pixels[y * 88 + x][3] == 255)
            .expect("the 2.4G icon has ink");
        tap(&mut rt, x as i32, y as i32);
        assert_eq!(rt.state.stack().layers[0].pixels[y * 88 + x], [0, 0, 0, 0]);
        assert_eq!(
            pixel(&rt, x, y),
            rt.state.art.images[idx::BACKGROUND].get(x, y),
            "the icon is at (0, 0)"
        );

        // There is nothing to erase on the Background image's opaque background.
        click(&mut rt, "image-0");
        let before = rt.state.doc.clone();
        tap(&mut rt, 20, 16);
        assert_eq!(rt.state.doc, before);
    }

    #[test]
    fn a_filled_polygon_colours_its_inside() {
        let mut rt = start();
        icon(&mut rt);
        rt.update(|s, _| {
            s.set_color(INK);
            s.set_tool(app::Tool::Poly);
        });
        settle(&mut rt);
        click(&mut rt, "poly-fill");
        assert!(rt.state.poly_fill);
        tap(&mut rt, 10, 5);
        tap(&mut rt, 50, 5);
        double_tap(&mut rt, 50, 25);
        assert_eq!(pixel(&rt, 40, 12), INK, "inside the triangle");
        assert_eq!(pixel(&rt, 45, 8), INK);
        assert_ne!(pixel(&rt, 20, 20), INK, "outside it");
        assert_ne!(pixel(&rt, 60, 12), INK);
    }

    #[test]
    fn text_stays_text_so_it_can_be_edited_and_moved_without_loss() {
        let mut rt = start();
        icon(&mut rt);
        rt.update(|s, _| {
            s.set_color(INK);
            s.set_tool(app::Tool::Text);
            s.set_font_size(20);
            s.set_smooth_text(false);
        });
        if rt.state.font_family.is_none() {
            eprintln!("no system fonts: skipped");
            return;
        }
        tap(&mut rt, 4, 4);
        typed(&mut rt, Key::Text("Hi".into()));
        typed(&mut rt, Key::Enter);
        let spec = rt.state.stack().layers[1]
            .text
            .clone()
            .expect("the layer is still text");
        assert_eq!(
            (spec.text.as_str(), spec.at, spec.size, spec.color),
            ("Hi", (4, 4), 20, INK)
        );
        let inked =
            |rt: &Runtime<Editor>| rt.state.img().pixels.iter().filter(|&&p| p == INK).count();
        let two_letters = inked(&rt);

        // Clicking the text opens it again; more typing changes the same layer.
        rt.update(|s, _| s.set_color(0xFFFF));
        let (x0, _, _, y1) = rt.state.stack().layers[1].bounds(88).unwrap();
        tap(&mut rt, x0 as i32 + 1, y1 as i32 - 1);
        assert_eq!(
            rt.state.draft,
            app::Draft::Text {
                at: (4, 4),
                text: "Hi".into(),
                editing: Some(2)
            }
        );
        assert_eq!(rt.state.color, INK, "its colour is the current one again");
        typed(&mut rt, Key::Text("!!".into()));
        typed(&mut rt, Key::Enter);
        assert_eq!(rt.state.stack().layers.len(), 2);
        assert_eq!(
            rt.state.stack().layers[1].text.as_ref().unwrap().text,
            "Hi!!"
        );
        assert_eq!(rt.state.stack().name(2), "Text: Hi!!");
        assert!(inked(&rt) > two_letters);
        let four = inked(&rt);
        command(&mut rt, 'z', false);
        assert_eq!(
            rt.state.stack().layers[1].text.as_ref().unwrap().text,
            "Hi",
            "an edit is one undo step"
        );
        command(&mut rt, 'y', false);

        // The drawing tools leave a text layer alone.
        rt.update(|s, _| s.set_tool(app::Tool::Pencil));
        let before = rt.state.doc.clone();
        tap(&mut rt, 70, 28);
        assert_eq!(rt.state.doc, before);
        assert!(rt.state.status.contains("text layer"));

        // Moved off the edge and back, nothing is lost: it moves as text, not as pixels.
        rt.update(|s, _| s.set_tool(app::Tool::Move));
        settle(&mut rt);
        let drag = |rt: &mut Runtime<Editor>, from: (i32, i32), to: (i32, i32)| {
            let (a, b) = (at(rt, from.0, from.1), at(rt, to.0, to.1));
            rt.pointer_down(a.0, a.1);
            rt.pointer_move(b.0, b.1);
            rt.pointer_up(b.0, b.1);
            for _ in 0..90 {
                rt.frame(1.0 / 60.0);
            }
        };
        drag(&mut rt, (60, 16), (20, 16));
        assert_eq!(
            rt.state.stack().layers[1].text.as_ref().unwrap().at,
            (-36, 4)
        );
        assert!(inked(&rt) < four, "part of it is off the left edge");
        drag(&mut rt, (20, 16), (60, 16));
        assert_eq!(rt.state.stack().layers[1].text.as_ref().unwrap().at, (4, 4));
        assert_eq!(inked(&rt), four);

        // It is still text after saving and opening.
        let dir = std::env::temp_dir().join(format!("gmk87-ui-text-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("text.gmk87clock");
        let doc = rt.state.doc.clone();
        rt.update(|s, _| {
            s.save_to(path.clone());
            s.load(path.clone());
        });
        settle(&mut rt);
        assert_eq!(rt.state.doc, doc);
        std::fs::remove_dir_all(&dir).unwrap();

        // Emptying the text removes its layer.
        rt.update(|s, _| {
            s.select(idx::CONNECTION);
            s.edit_text(2);
        });
        for _ in 0..4 {
            typed(&mut rt, Key::Backspace);
        }
        typed(&mut rt, Key::Enter);
        assert_eq!(
            rt.state.stack().layers.len(),
            1,
            "only the artwork layer is left"
        );
    }

    #[test]
    fn the_pencil_size_sets_how_wide_a_stroke_is() {
        let mut rt = start();
        icon(&mut rt);
        rt.update(|s, _| {
            s.set_color(INK);
            s.pencil_size = 5;
        });
        tap(&mut rt, 40, 16);
        let inked = rt.state.img().pixels.iter().filter(|&&p| p == INK).count();
        assert_eq!(inked, 21, "one stamp of the round 5 px brush");
        assert_eq!(pixel(&rt, 42, 16), INK);
        assert_ne!(pixel(&rt, 43, 16), INK);
    }

    #[test]
    fn the_line_tool_draws_between_two_clicks() {
        let mut rt = start();
        icon(&mut rt);
        rt.update(|s, _| {
            s.set_color(INK);
            s.set_tool(app::Tool::Line);
            s.set_line_width(3);
        });
        let original = rt.state.art.clone();
        tap(&mut rt, 10, 10);
        assert_eq!(rt.state.draft, app::Draft::Line { from: (10, 10) });
        assert_eq!(
            rt.state.art, original,
            "nothing is drawn until the second click"
        );
        assert!(!rt.state.dirty);

        tap(&mut rt, 60, 10);
        assert_eq!(rt.state.draft, app::Draft::None);
        for x in [10, 35, 60] {
            for y in 9..=11 {
                assert_eq!(pixel(&rt, x, y), INK, "({x}, {y}) is on the 3 px line");
            }
        }
        assert_ne!(pixel(&rt, 35, 13), INK);

        command(&mut rt, 'z', false);
        assert_eq!(rt.state.art, original, "the line is one undo step");

        // Escape drops a line that has only its first point.
        tap(&mut rt, 10, 20);
        typed(&mut rt, Key::Escape);
        assert_eq!(rt.state.draft, app::Draft::None);
        assert_eq!(rt.state.art, original);
    }

    #[test]
    fn a_double_click_closes_the_polygon_back_to_its_first_corner() {
        let mut rt = start();
        icon(&mut rt);
        rt.update(|s, _| {
            s.set_color(INK);
            s.set_tool(app::Tool::Poly);
        });
        let original = rt.state.art.clone();
        tap(&mut rt, 10, 5);
        tap(&mut rt, 50, 5);
        assert_eq!(rt.state.art, original, "corners alone change nothing");
        double_tap(&mut rt, 50, 25);
        assert_eq!(rt.state.draft, app::Draft::None);
        assert_eq!(pixel(&rt, 30, 5), INK, "first edge");
        assert_eq!(pixel(&rt, 50, 15), INK, "second edge");
        assert_eq!(
            pixel(&rt, 30, 15),
            INK,
            "the closing edge from the last corner to the first"
        );
        assert_ne!(pixel(&rt, 40, 12), INK, "an outline, not a filled shape");

        command(&mut rt, 'z', false);
        assert_eq!(rt.state.art, original, "the polygon is one undo step");
    }

    #[test]
    fn a_double_click_with_only_one_corner_cancels_the_polygon() {
        let mut rt = start();
        icon(&mut rt);
        rt.update(|s, _| s.set_tool(app::Tool::Poly));
        let original = rt.state.art.clone();
        double_tap(&mut rt, 20, 20);
        assert_eq!(rt.state.draft, app::Draft::None);
        assert_eq!(rt.state.art, original);
        assert!(!rt.state.dirty && !rt.state.history.can_undo());
    }

    #[test]
    fn layers_keep_what_is_under_them_untouched() {
        let mut rt = start();
        icon(&mut rt);
        let original = rt.state.art.clone();
        let artwork = rt.state.stack().layers[0].clone();
        assert!(
            rt.state.stack().background.is_none(),
            "an icon has no background of its own"
        );
        click(&mut rt, "layer-add");
        assert_eq!(rt.state.stack().layers.len(), 2);
        assert_eq!(rt.state.active_id(), 2, "the new layer is the one drawn on");
        assert!(
            rt.state.stack().layers[1].is_empty(),
            "and it starts transparent"
        );
        assert_eq!(rt.state.art, original, "so the image looks the same");

        rt.update(|s, _| {
            s.set_color(INK);
            s.pencil_size = 3;
        });
        tap(&mut rt, 40, 16);
        assert_eq!(pixel(&rt, 40, 16), INK);
        assert_eq!(
            rt.state.stack().layers[0],
            artwork,
            "the layer below is as it was"
        );

        click(&mut rt, "layer-visible-2");
        assert_eq!(
            rt.state.art, original,
            "hiding the layer shows what is under it again"
        );
        click(&mut rt, "layer-visible-2");
        assert_eq!(pixel(&rt, 40, 16), INK);

        // Blend and opacity change how it combines.
        rt.update(|s, _| s.set_opacity(50, true));
        settle(&mut rt);
        let half = pixel(&rt, 40, 16);
        assert!(half != INK && half != original.images[idx::CONNECTION].get(40, 16));
        rt.update(|s, _| {
            s.set_opacity(100, true);
            s.set_blend(gmk87_assets::layers::Blend::Darken);
        });
        settle(&mut rt);
        assert_ne!(pixel(&rt, 40, 16), INK);

        // Clicking another row draws there instead. The Background image's row is not a layer.
        click(&mut rt, "layer-1");
        assert_eq!(rt.state.active_id(), 1);
        assert!(rt.find("layer-0").is_none() && rt.find("backdrop").is_some());
        click(&mut rt, "layer-2");
        click(&mut rt, "layer-delete");
        assert_eq!(rt.state.stack().layers.len(), 1);
        assert_eq!(
            rt.state.art, original,
            "deleting the layer leaves the original image"
        );

        command(&mut rt, 'z', false);
        assert_eq!(
            rt.state.stack().layers.len(),
            2,
            "deleting a layer can be undone"
        );
    }

    #[test]
    fn the_background_image_shows_through_every_other_image() {
        let mut rt = start();
        settle(&mut rt);
        let original = rt.state.art.clone();
        // Paint a 5 px dot on the Background image at (165, 50). The AM and PM marks are drawn
        // at (162, 48) and are 24x24; nothing else is drawn over that spot.
        rt.update(|s, _| {
            s.set_color(INK);
            s.pencil_size = 5;
        });
        tap(&mut rt, 165, 50);
        let s = &rt.state;
        assert_eq!(s.art.images[idx::BACKGROUND].get(165, 50), INK);
        for i in [idx::AM, idx::PM] {
            let (stack, flat) = (&s.doc.stacks[i], &s.art.images[i]);
            let clear = stack.layers[0].pixels[2 * 24 + 3][3] == 0;
            let expect = if clear {
                INK
            } else {
                original.images[i].get(3, 2)
            };
            assert_eq!(
                flat.get(3, 2),
                expect,
                "image {i} at (3, 2), which is (165, 50) on the screen"
            );
        }
        let changed = (0..53)
            .filter(|&i| s.art.images[i] != original.images[i])
            .collect::<Vec<_>>();
        assert_eq!(
            changed,
            vec![idx::BACKGROUND, idx::AM, idx::PM],
            "only what is over that spot"
        );
        let untouched = gmk87_assets::layers::Document::from_artwork(&original);
        assert_eq!(
            s.doc.stacks[idx::AM],
            untouched.stacks[idx::AM],
            "its own layers are as they were"
        );
        assert_eq!(s.doc.stacks[idx::PM], untouched.stacks[idx::PM]);

        // One undo puts the Background image back, and with it everything it shows through.
        command(&mut rt, 'z', false);
        assert_eq!(rt.state.art, original);

        // Erasing part of an image lets the Background image show there.
        rt.update(|s, _| {
            s.select(idx::PM);
            s.set_zoom(8.0);
            s.set_tool(app::Tool::Eraser);
            s.eraser_size = 24;
        });
        settle(&mut rt);
        tap(&mut rt, 12, 12);
        tap(&mut rt, 4, 4);
        tap(&mut rt, 19, 4);
        tap(&mut rt, 4, 19);
        tap(&mut rt, 19, 19);
        let s = &rt.state;
        assert!(s.stack().layers[0].is_empty(), "all of PM is erased");
        for (n, &p) in s.img().pixels.iter().enumerate() {
            let (x, y) = (n % 24, n / 24);
            assert_eq!(
                p,
                s.art.images[idx::BACKGROUND].get(162 + x, 48 + y),
                "({x}, {y})"
            );
        }

        // Hiding the Background image is a view setting: nothing in the document changes.
        let (art, doc) = (rt.state.art.clone(), rt.state.doc.clone());
        click(&mut rt, "backdrop-visible");
        assert!(!rt.state.backdrop_shown && !rt.state.history.can_redo());
        assert_eq!((&rt.state.art, &rt.state.doc), (&art, &doc));
    }

    #[test]
    fn the_move_tool_shifts_the_active_layer_only() {
        let mut rt = start();
        icon(&mut rt);
        rt.update(|s, _| {
            s.add_layer();
            s.set_color(INK);
        });
        tap(&mut rt, 20, 10);
        let artwork = rt.state.stack().layers[0].clone();
        rt.update(|s, _| s.set_tool(app::Tool::Move));
        settle(&mut rt);

        let (x0, y0) = at(&rt, 30, 12);
        let (x1, y1) = at(&rt, 45, 20);
        rt.pointer_down(x0, y0);
        rt.pointer_move(x1, y1);
        rt.pointer_up(x1, y1);
        settle(&mut rt);
        assert_eq!(pixel(&rt, 35, 18), INK, "the dot moved by (15, 8)");
        assert_ne!(pixel(&rt, 20, 10), INK);
        assert_eq!(rt.state.stack().layers[0], artwork);

        command(&mut rt, 'z', false);
        assert_eq!(pixel(&rt, 20, 10), INK, "a move is one undo step");

        // The Background image's opaque background stays put.
        click(&mut rt, "image-0");
        let (x0, y0) = at(&rt, 30, 12);
        let (x1, y1) = at(&rt, 45, 20);
        let before = rt.state.art.clone();
        rt.pointer_down(x0, y0);
        rt.pointer_move(x1, y1);
        rt.pointer_up(x1, y1);
        settle(&mut rt);
        assert_eq!(rt.state.art, before);
    }

    #[test]
    fn the_text_tool_types_onto_a_new_layer() {
        let mut rt = start();
        icon(&mut rt);
        rt.update(|s, _| {
            s.set_color(INK);
            s.set_tool(app::Tool::Text);
            s.set_font_size(20);
            s.set_smooth_text(false);
        });
        if rt.state.font_family.is_none() {
            eprintln!("no system fonts: skipped");
            return;
        }
        let original = rt.state.art.clone();
        let artwork = rt.state.stack().layers[0].clone();
        tap(&mut rt, 4, 4);
        typed(&mut rt, Key::Text("H".into()));
        typed(&mut rt, Key::Text("ix".into()));
        typed(&mut rt, Key::Backspace);
        assert_eq!(
            rt.state.draft,
            app::Draft::Text {
                at: (4, 4),
                text: "Hi".into(),
                editing: None
            }
        );
        assert_eq!(rt.state.art, original, "typing only previews");
        assert!(!rt.state.dirty);

        typed(&mut rt, Key::Enter);
        assert_eq!(rt.state.draft, app::Draft::None);
        let s = &rt.state;
        assert_eq!(s.stack().layers.len(), 2);
        assert_eq!(s.stack().name(2), "Text: Hi");
        assert_eq!(s.active_id(), 2, "ready to be moved");
        let inked = s.img().pixels.iter().filter(|&&p| p == INK).count();
        assert!(
            inked > 20,
            "the letters are drawn in the colour: {inked} pixels"
        );
        assert_eq!(
            s.stack().layers[0],
            artwork,
            "the artwork under it is untouched"
        );

        command(&mut rt, 'z', false);
        assert_eq!(rt.state.art, original);
        assert_eq!(rt.state.stack().layers.len(), 1);

        // Escape throws the text away; shortcuts typed as text don't fire while typing.
        tap(&mut rt, 4, 4);
        typed(&mut rt, Key::Text("s".into()));
        typed(&mut rt, Key::Escape);
        assert_eq!(rt.state.draft, app::Draft::None);
        assert!(rt.state.stack().layers.len() == 1 && rt.file_dialog().is_none());
    }

    #[test]
    fn typing_goes_to_the_font_search_while_it_is_open_and_to_the_canvas_after() {
        let mut rt = start();
        icon(&mut rt);
        rt.update(|s, _| s.set_tool(app::Tool::Text));
        settle(&mut rt);
        if rt.state.font_options.len() < 2 {
            eprintln!("fewer than two system fonts: skipped");
            return;
        }
        tap(&mut rt, 4, 4);
        typed(&mut rt, Key::Text("a".into()));
        let first = rt.state.font_family.clone();

        click(&mut rt, "font-value-trigger");
        assert!(rt.state.font_combo.is_open());
        typed(&mut rt, Key::Text("z".into()));
        assert_eq!(
            rt.state.draft,
            app::Draft::Text {
                at: (4, 4),
                text: "a".into(),
                editing: None
            },
            "the search took the key"
        );
        typed(&mut rt, Key::Backspace);
        typed(&mut rt, Key::Down);
        typed(&mut rt, Key::Enter);
        assert!(!rt.state.font_combo.is_open());
        assert_ne!(rt.state.font_family, first, "a different font was chosen");
        assert_eq!(
            rt.state.draft,
            app::Draft::Text {
                at: (4, 4),
                text: "a".into(),
                editing: None
            },
            "the text is kept"
        );

        tap(&mut rt, 60, 4);
        typed(&mut rt, Key::Text("b".into()));
        assert_eq!(
            rt.state.draft,
            app::Draft::Text {
                at: (60, 4),
                text: "b".into(),
                editing: None
            }
        );
        assert_eq!(
            rt.state.stack().layers.len(),
            2,
            "clicking elsewhere placed the first text"
        );
    }

    #[test]
    fn layers_survive_saving_and_opening() {
        let mut rt = start();
        icon(&mut rt);
        rt.update(|s, _| {
            s.add_layer();
            s.set_color(INK);
            s.set_blend(gmk87_assets::layers::Blend::Add);
        });
        tap(&mut rt, 30, 10);
        let dir = std::env::temp_dir().join(format!("gmk87-ui-layers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("layered.gmk87clock");
        rt.update(|s, _| s.save_to(path.clone()));
        assert!(!rt.state.dirty);
        let (art, doc) = (rt.state.art.clone(), rt.state.doc.clone());

        rt.update(|s, tx| s.request(app::Pending::Reset, tx));
        assert_eq!(
            rt.state.doc,
            gmk87_assets::layers::Document::from_artwork(&Artwork::default_artwork())
        );
        rt.update(|s, _| s.load(path.clone()));
        settle(&mut rt);
        assert_eq!(rt.state.doc, doc);
        assert_eq!(rt.state.art, art);
        assert_eq!(
            rt.state.active[idx::CONNECTION],
            2,
            "opens on the top layer"
        );
        assert_eq!(
            project::load_file(&path).unwrap(),
            art,
            "the flattened image is in the file too"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn right_click_picks_up_the_colour_under_the_pointer() {
        let mut rt = start();
        rt.update(|s, _| s.select(idx::COLON));
        settle(&mut rt);
        let (x, y) = rt.find("canvas").unwrap();
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(&mut rt);
        let s = &rt.state;
        let (px, py) = (s.img().width() / 2, s.img().height() / 2);
        assert_eq!(s.color, s.img().get(px, py));
        assert_ne!(s.color, 0xFFFF, "it replaced the starting white");
        assert!(!s.dirty, "picking a colour changes no pixels");
    }

    #[test]
    fn clicking_a_list_row_selects_that_image() {
        let mut rt = start();
        click(&mut rt, "image-3");
        assert_eq!(rt.state.selected, 3);
    }

    #[test]
    fn reset_asks_before_discarding_unsaved_changes() {
        let mut rt = start();
        draw(&mut rt);
        click(&mut rt, "reset");
        assert_eq!(rt.state.pending, Some(app::Pending::Reset));
        assert!(rt.state.dirty, "nothing is discarded until confirmed");

        click(&mut rt, "unsaved-cancel");
        assert!(rt.state.pending.is_none() && rt.state.dirty);

        click(&mut rt, "reset");
        click(&mut rt, "unsaved-discard");
        assert!(rt.state.pending.is_none() && !rt.state.dirty);
        assert_eq!(rt.state.art, Artwork::default_artwork());
    }

    #[test]
    fn closing_the_window_with_unsaved_changes_is_deferred() {
        let mut rt = start();
        let mut answer = CloseResponse::Defer;
        rt.update(|s, tx| answer = app::on_close_request(s, tx));
        assert_eq!(answer, CloseResponse::Close);

        draw(&mut rt);
        rt.update(|s, tx| answer = app::on_close_request(s, tx));
        settle(&mut rt);
        assert_eq!(answer, CloseResponse::Defer);
        assert!(rt.find("unsaved-discard").is_some(), "the dialog is up");
    }

    #[test]
    fn save_as_writes_the_project_and_adds_the_extension() {
        let mut rt = start();
        draw(&mut rt);
        assert_eq!(
            rt.state.window_title(),
            "GMK87 configurator",
            "the app's name alone until there is a file"
        );
        click(&mut rt, "save-as");
        let (kind, options) = rt.file_dialog().expect("a Save dialog is open");
        assert_eq!(kind, FileDialogKind::Save);
        assert_eq!(options.file_name.as_deref(), Some("clock.gmk87clock"));

        let dir = std::env::temp_dir().join(format!("gmk87-ui-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        rt.resolve_file_dialog(Some(dir.join("mine"))).unwrap();
        settle(&mut rt);

        let written = dir.join("mine.gmk87clock");
        assert_eq!(rt.state.path.as_deref(), Some(written.as_path()));
        assert!(!rt.state.dirty);
        assert_eq!(
            rt.state.window_title(),
            format!("GMK87 configurator - {}", written.display())
        );
        assert_eq!(project::load_file(&written).unwrap(), rt.state.art);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // ------------------------------------------------------------ keys and macros

    use gmk87_assets::usb::via::mock::{MockVia, SharedVia, ViaFault};
    use gmk87_assets::usb::via::{Firmware, KeyAddr, Keycode, Keymap, MacroBuffer};

    /// Connects the editor to a mock keyboard with a VIA interface, as `setup` does to the real one.
    fn attach_via(rt: &mut Runtime<Editor>, via: &SharedVia, name: &str) -> SharedMock {
        let screen = SharedMock::new(MockKeyboard::new());
        let dir = backups(name);
        let _ = std::fs::remove_dir_all(&dir);
        let worker = usb::Worker::spawn_with_via(
            screen.opener(),
            via.access(),
            Arc::new(|| {}),
            dir.clone(),
            Box::new(app::local_now),
        );
        rt.update(|s, _| {
            s.check_pending_restore(&dir);
            s.attach_keyboard(worker);
        });
        settle(rt);
        screen
    }

    /// Runs frames until the job on the VIA interface has ended.
    fn until_via_idle(rt: &mut Runtime<Editor>) {
        for _ in 0..4000 {
            rt.frame(1.0 / 60.0);
            if rt.state.via.task.is_none() && !rt.state.keyboard_busy() {
                settle(rt);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the VIA job never finished");
    }

    /// Runs frames until `done` holds.
    fn until(rt: &mut Runtime<Editor>, what: &str, done: impl Fn(&Editor) -> bool) {
        for _ in 0..4000 {
            rt.frame(1.0 / 60.0);
            if done(&rt.state) {
                settle(rt);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("never: {what}");
    }

    /// The Keys tab with a mock keyboard whose key map has been read.
    fn start_keys(via: &SharedVia, name: &str) -> (Runtime<Editor>, SharedMock) {
        let mut rt = start_home();
        let screen = attach_via(&mut rt, via, name);
        open_section(&mut rt, app::Section::Keys);
        click(&mut rt, "keys-read");
        until_via_idle(&mut rt);
        assert_eq!(rt.state.keys.map, Some(Keymap::factory()));
        (rt, screen)
    }

    #[test]
    fn the_key_map_is_read_only_when_asked() {
        let via = SharedVia::new(MockVia::new());
        let mut rt = start_home();
        let screen = attach_via(&mut rt, &via, "keys-read");
        open_section(&mut rt, app::Section::Keys);
        until_via_idle(&mut rt);
        assert!(
            via.with(|kb| kb.written.is_empty()),
            "opening the tab sends nothing"
        );
        assert!(
            screen.with(|kb| kb.written.is_empty()),
            "and does not read the screen interface either"
        );
        assert!(rt.find("keys-picker").is_some() && rt.find("keys-changes").is_none());
        assert_eq!(
            keys::standing(&rt.state),
            "The key map has not been read from the keyboard yet."
        );
        click(&mut rt, "key-3-0");
        assert_eq!(
            rt.state.keys.selected, None,
            "no key is chosen before the map is read"
        );

        click(&mut rt, "keys-read");
        assert!(
            rt.find("via-ask-go").is_none() && rt.state.via.asking.is_none(),
            "a read is not asked about"
        );
        until_via_idle(&mut rt);
        assert_eq!(rt.state.keys.map, Some(Keymap::factory()));
        assert_eq!(
            via.with(|kb| kb.commands()),
            [vec![0x01, 0x11], vec![0x12; 36]].concat()
        );
        assert!(rt.find("keys-changes").is_some());
        assert_eq!(
            keys::standing(&rt.state),
            "Firmware V0112, VIA mode 11. No changes."
        );

        click(&mut rt, "keys-read");
        until_via_idle(&mut rt);
        assert_eq!(via.with(|kb| kb.written.len()), 76);
        assert!(via.with(|kb| kb.violations.is_empty()) && screen.with(|kb| kb.written.is_empty()));

        // A keyboard that does not answer: the page says so and nothing is retried.
        let silent = SharedVia::new(MockVia::new().fault(5, ViaFault::NoReply));
        let mut rt = start_home();
        attach_via(&mut rt, &silent, "keys-read-silent");
        open_section(&mut rt, app::Section::Keys);
        click(&mut rt, "keys-read");
        until_via_idle(&mut rt);
        assert!(rt.find("keys-failure").is_some() && rt.state.keys.map.is_none());
        assert_eq!(silent.with(|kb| kb.written.len()), 6);
    }

    #[test]
    fn a_key_is_written_only_after_the_question() {
        let via = SharedVia::new(MockVia::new());
        let (mut rt, screen) = start_keys(&via, "keys-write");
        let read = via.with(|kb| kb.written.len());
        click(&mut rt, "key-3-0");
        assert_eq!(rt.state.keys.selected, Some((3, 0)));
        click(&mut rt, "keys-group-4");
        click(&mut rt, "keys-code-00E0");
        let caps = KeyAddr::new(0, 3, 0).unwrap();
        assert_eq!(
            rt.state.keys.changes(),
            [(caps, Keycode(0x0039), Keycode(0x00E0))]
        );
        assert!(rt.find("keys-selected-new").is_some() && rt.find("keys-change-0").is_some());
        // The same code as the keyboard's is no change; neither is its other numbering.
        click(&mut rt, "keys-group-2");
        click(&mut rt, "keys-code-0039");
        assert!(rt.state.keys.changes().is_empty());
        click(&mut rt, "keys-group-4");
        click(&mut rt, "keys-code-00E0");
        // The knob's turn, on the layer shown.
        click(&mut rt, "key-7-1");
        click(&mut rt, "keys-group-6");
        click(&mut rt, "keys-code-00AB");
        assert_eq!(rt.state.keys.changes().len(), 2);
        assert_eq!(
            via.with(|kb| kb.written.len()),
            read,
            "choosing sends nothing"
        );

        click(&mut rt, "keys-write");
        assert!(rt.find("via-ask-go").is_some() && rt.state.modal_open());
        assert!(
            rt.find("via-ask-accept").is_none(),
            "ordinary changes need no tick"
        );
        click(&mut rt, "via-ask-cancel");
        until_via_idle(&mut rt);
        assert_eq!(
            via.with(|kb| kb.written.len()),
            read,
            "neither the question nor Cancel sends anything"
        );
        click(&mut rt, "keys-write");
        click(&mut rt, "via-ask-go");
        until_via_idle(&mut rt);

        let stored = via.with(|kb| kb.stored_keymap());
        assert_eq!(stored.get(caps), Keycode(0x00E0));
        assert_eq!(stored.get(KeyAddr::new(0, 7, 1).unwrap()), Keycode(0x00AB));
        assert_eq!(
            stored.diff(&Keymap::factory()).len(),
            2,
            "only those two were written"
        );
        assert_eq!(
            via.with(|kb| kb.commands()[read + 38..].to_vec()),
            [0x12, 0x05, 0x12, 0x12, 0x05, 0x12]
        );
        assert_eq!(rt.state.keys.map.as_ref(), Some(&stored));
        assert!(rt.state.keys.edits.is_empty() && rt.state.keys.written == 2);
        let (title, words) = rt.state.message.clone().expect("the result is reported");
        assert_eq!(title, "Keys written");
        assert!(
            words.contains("2 keys were written; each was read back from the keyboard and matched"),
            "{words}"
        );
        let saved: Vec<_> = std::fs::read_dir(backups("keys-write"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(
            saved.len(),
            1,
            "the key map was backed up before the write: {saved:?}"
        );
        assert!(via.with(|kb| kb.violations.is_empty()) && screen.with(|kb| kb.written.is_empty()));

        // The backup puts the old keys back, as changes to write like any others.
        rt.update(|s, _| s.message = None);
        let backup = saved[0].clone();
        rt.update(|s, _| s.load_keys_backup(backup.clone()));
        settle(&mut rt);
        assert_eq!(rt.state.keys.changes().len(), 2);
        assert_eq!(rt.state.keys.pending(), Some(Keymap::factory()));
        assert!(rt.state.message.is_none(), "{:?}", rt.state.message);
        // One from another firmware is not taken.
        let text = std::fs::read_to_string(&backup)
            .unwrap()
            .replace("\"0112\"", "\"0104\"");
        let other = backups("keys-write").join("other.json");
        std::fs::write(&other, text).unwrap();
        rt.update(|s, _| s.discard_keys());
        rt.update(|s, _| s.load_keys_backup(other.clone()));
        assert!(rt.state.keys.edits.is_empty());
        assert_eq!(
            rt.state.message.as_ref().map(|m| m.0.as_str()),
            Some("This backup is from another firmware")
        );
    }

    #[test]
    fn the_question_names_what_a_dangerous_change_does() {
        let via = SharedVia::new(MockVia::new());
        let (mut rt, _) = start_keys(&via, "keys-risk");
        // The reset code on an ordinary key, and the Fn key made into a letter.
        click(&mut rt, "key-1-1");
        let keyboard = keycode_group(&rt, "Keyboard");
        click(&mut rt, &format!("keys-group-{keyboard}"));
        click(&mut rt, "keys-code-5F8A");
        assert!(rt.find("keys-selected-risk").is_some());
        click(&mut rt, "key-5-10");
        click(&mut rt, "keys-group-0");
        click(&mut rt, "keys-code-0004");
        let question = keys::question(&rt.state);
        assert_eq!(question.title, "Write 2 keys to the keyboard?");
        let warned: Vec<&str> = question
            .lines
            .iter()
            .filter(|(_, warns)| *warns)
            .map(|(line, _)| line.as_str())
            .collect();
        assert_eq!(warned.len(), 2, "{warned:?}");
        assert!(
            warned[0].starts_with("1 key on layer 0, code 5F8A: held for 3 seconds")
                && warned[0].contains("factory state"),
            "{}",
            warned[0]
        );
        assert!(
            warned[1].starts_with("This leaves the base layer without an Fn key"),
            "{}",
            warned[1]
        );

        // A change with a consequence waits for its tick.
        let read = via.with(|kb| kb.written.len());
        click(&mut rt, "keys-write");
        assert!(rt.find("via-ask-accept").is_some());
        click(&mut rt, "via-ask-go");
        until_via_idle(&mut rt);
        assert!(
            rt.state.via.asking.is_some(),
            "without the tick the button does nothing"
        );
        assert_eq!(via.with(|kb| kb.written.len()), read);
        // Written with the tick, both go through: the confirmations were the user's.
        click(&mut rt, "via-ask-accept");
        click(&mut rt, "via-ask-go");
        until_via_idle(&mut rt);
        let stored = via.with(|kb| kb.stored_keymap());
        assert_eq!(stored.get(KeyAddr::new(0, 1, 1).unwrap()), Keycode(0x5F8A));
        assert!(!stored.has_fn(Firmware::V0112));
        assert!(
            rt.find("keys-oddities").is_some(),
            "the page says the base layer has no Fn key"
        );
        // The slide switch's place is not on the board and nothing can choose it.
        rt.update(|s, _| {
            s.keys.selected = Some((6, 14));
            s.pick_code(Keycode(0x0004));
        });
        assert!(rt.state.keys.edits.is_empty());
        rt.update(|s, _| {
            s.keys.selected = Some((1, 1));
            s.pick_code(Keycode(0xFFFF));
        });
        assert!(rt.state.keys.edits.is_empty(), "FFFF is never a change");
    }

    /// Which of the picker's groups has this name.
    fn keycode_group(rt: &Runtime<Editor>, name: &str) -> usize {
        usb::via::keycode::choices(rt.state.firmware())
            .iter()
            .position(|(group, _)| *group == name)
            .expect("a group")
    }

    #[test]
    fn a_key_write_that_fails_asks_for_the_map_to_be_read_again() {
        // 38 exchanges of the first read, 38 of the write's own, then read, write (dropped), read.
        let via = SharedVia::new(MockVia::new().fault(77, ViaFault::DropWrite));
        let (mut rt, _) = start_keys(&via, "keys-fail");
        click(&mut rt, "key-3-0");
        click(&mut rt, "keys-group-4");
        click(&mut rt, "keys-code-00E0");
        click(&mut rt, "key-3-1");
        click(&mut rt, "keys-code-00E1");
        click(&mut rt, "keys-write");
        click(&mut rt, "via-ask-go");
        until_via_idle(&mut rt);
        let (title, words) = rt.state.message.clone().expect("the failure is reported");
        assert_eq!(title, "The keys were not all written");
        assert!(
            words.contains("No key was written.") && words.contains("Read the key map again"),
            "{words}"
        );
        assert_eq!(
            via.with(|kb| kb.commands().iter().filter(|c| **c == 0x05).count()),
            1,
            "nothing is written twice, and the second key not at all"
        );
        assert!(rt.state.keys.stale && !rt.state.can_write_keys());
        assert_eq!(rt.state.keys.changes().len(), 2, "the changes are kept");
        rt.update(|s, _| s.message = None);
        settle(&mut rt);
        click(&mut rt, "keys-read");
        until_via_idle(&mut rt);
        assert!(!rt.state.keys.stale && rt.state.can_write_keys());
    }

    #[test]
    fn the_key_test_lights_keys_and_takes_the_keyboard_from_the_window() {
        let via = SharedVia::new(MockVia::new());
        let mut rt = start_home();
        let screen = attach_via(&mut rt, &via, "keys-test");
        open_section(&mut rt, app::Section::Keys);
        click(&mut rt, "keys-test");
        assert!(rt.state.via.asking.is_none(), "the test is not asked about");
        until(&mut rt, "the first state", |s| s.keys.matrix.is_some());
        assert!(rt.find("keys-test-card").is_some());
        via.with(|kb| kb.press(3, 1, true));
        until(&mut rt, "A is down", |s| {
            s.keys.matrix.as_ref().is_some_and(|m| m.is_down(3, 1))
        });
        via.with(|kb| kb.press(3, 1, false));
        via.with(|kb| kb.turn(usb::via::Turn::Clockwise));
        until(&mut rt, "a step of the knob", |s| s.keys.turns == [0, 1]);
        until(&mut rt, "A is up", |s| {
            s.keys.matrix.as_ref().is_some_and(|m| !m.is_down(3, 1))
        });
        assert_eq!(rt.state.keys.seen, [(3, 1)]);
        assert!(
            keys::standing(&rt.state).ends_with("1 of 85 keys seen."),
            "{}",
            keys::standing(&rt.state)
        );
        // The keys being tested do nothing in this window.
        let mut taken = false;
        rt.update(|s, tx| {
            taken = app::on_key(
                s,
                &KeyEvent {
                    key: Key::Command('o'),
                    mods: Mods {
                        cmd: true,
                        ctrl: true,
                        ..Mods::default()
                    },
                },
                tx,
            )
        });
        assert!(taken && rt.state.pending.is_none());
        assert!(
            !rt.state.via_free(),
            "nothing else uses the keyboard meanwhile"
        );

        // Leaving the tab ends the test, and the tab that was opened reads the keyboard after it.
        open_section(&mut rt, app::Section::Home);
        until_via_idle(&mut rt);
        until_idle(&mut rt);
        assert!(rt.state.keys.matrix.is_none() && rt.state.keyboard.info.is_some());
        assert!(
            via.with(|kb| kb.commands().iter().all(|c| matches!(c, 0x01 | 0x02))
                && kb.violations.is_empty())
        );
        assert!(screen.with(|kb| kb.violations.is_empty()));
        // The window closes at once when nothing is running, and waits for a test to end.
        open_section(&mut rt, app::Section::Keys);
        click(&mut rt, "keys-test");
        until(&mut rt, "the test runs again without a question", |s| {
            s.keys.matrix.is_some()
        });
        click(&mut rt, "keys-test");
        until_via_idle(&mut rt);
        assert_eq!(rt.state.status, "Key test ended");
    }

    #[test]
    fn the_macros_are_read_edited_and_written() {
        let stored = MacroBuffer::from_macros(&[b"hi".to_vec(), vec![1, 1, 0x28]]).unwrap();
        let mut keyboard = MockVia::new();
        keyboard.store_macros(stored.bytes());
        let via = SharedVia::new(keyboard);
        let mut rt = start_home();
        let screen = attach_via(&mut rt, &via, "macros");
        open_section(&mut rt, app::Section::Macros);
        until_via_idle(&mut rt);
        assert!(
            via.with(|kb| kb.written.is_empty()),
            "opening the tab sends nothing"
        );
        assert_eq!(
            macros::standing(&rt.state),
            "The macros have not been read from the keyboard yet."
        );
        assert!(!rt.state.can_write_macros());

        click(&mut rt, "macros-read");
        assert!(rt.state.via.asking.is_none(), "a read is not asked about");
        until_via_idle(&mut rt);
        assert_eq!(
            via.with(|kb| kb.commands()),
            [vec![0x01, 0x0C, 0x0D], vec![0x0E; 19]].concat()
        );
        let texts: Vec<&str> = rt
            .state
            .macros
            .edits
            .iter()
            .map(|e| e.text.as_str())
            .collect();
        assert_eq!(texts[..3], ["hi", "{Enter}", ""]);
        assert_eq!(rt.state.macros.used(), Some(2 + 3 + 16));
        assert_eq!(macros::standing(&rt.state), "The same as on the keyboard.");
        assert!(!rt.state.can_write_macros(), "nothing to write");

        // A text that is not a macro stops the write and says why.
        rt.update(|s, _| s.macros.edits[2] = rune::TextEdit::new("{Nope}"));
        settle(&mut rt);
        assert!(rt.find("macro-2-note").is_some() && !rt.state.can_write_macros());
        assert!(
            macros::standing(&rt.state).starts_with("Not ready to write. Macro 2:"),
            "{}",
            macros::standing(&rt.state)
        );
        rt.update(|s, _| {
            s.macros.edits[2] = rune::TextEdit::new("ok{Tab}{+LeftShift}a{-LeftShift}{50ms}")
        });
        settle(&mut rt);
        assert!(rt.state.can_write_macros());
        assert_eq!(macros::standing(&rt.state), "Changes not written yet.");

        let read = via.with(|kb| kb.written.len());
        click(&mut rt, "macros-write");
        assert!(rt.find("via-ask-go").is_some() && rt.find("via-ask-accept").is_none());
        click(&mut rt, "via-ask-cancel");
        until_via_idle(&mut rt);
        assert_eq!(
            via.with(|kb| kb.written.len()),
            read,
            "neither the question nor Cancel sends anything"
        );
        click(&mut rt, "macros-write");
        click(&mut rt, "via-ask-go");
        until_via_idle(&mut rt);

        let want = MacroBuffer::from_macros(&[
            b"hi".to_vec(),
            vec![1, 1, 0x28],
            [
                b"ok".to_vec(),
                vec![
                    1, 1, 0x2B, 1, 2, 0xE1, b'a', 1, 3, 0xE1, 1, 4, b'5', b'0', b'|',
                ],
            ]
            .concat(),
        ])
        .unwrap();
        assert_eq!(via.with(|kb| kb.stored_macros()), want.bytes());
        assert_eq!(
            via.with(|kb| kb.commands()[read..].to_vec()),
            [
                vec![0x01, 0x0C, 0x0D],
                vec![0x0E; 19],
                vec![0x0F; 21],
                vec![0x0E; 19]
            ]
            .concat()
        );
        assert_eq!(
            rt.state.message.as_ref().map(|m| m.0.as_str()),
            Some("Macros written")
        );
        assert_eq!(rt.state.macros.stored.as_ref(), Some(&want));
        assert!(!rt.state.macros.changed() && !rt.state.can_write_macros());
        assert_eq!(
            std::fs::read_dir(backups("macros")).unwrap().count(),
            1,
            "the old macros were backed up first"
        );
        assert!(via.with(|kb| kb.violations.is_empty()) && screen.with(|kb| kb.written.is_empty()));
    }

    #[test]
    fn a_macro_write_cut_short_stops_macro_writes_until_the_keyboard_is_replugged() {
        // 22 exchanges of the read, 22 of the write's own read, the marker, then the data.
        let via = SharedVia::new(MockVia::new().fault(47, ViaFault::NoReply));
        let mut rt = start_home();
        attach_via(&mut rt, &via, "macros-cut");
        open_section(&mut rt, app::Section::Macros);
        click(&mut rt, "macros-read");
        until_via_idle(&mut rt);
        rt.update(|s, _| s.macros.edits[0] = rune::TextEdit::new("abc"));
        settle(&mut rt);
        click(&mut rt, "macros-write");
        click(&mut rt, "via-ask-go");
        until_via_idle(&mut rt);
        assert_eq!(
            via.with(|kb| kb.written.len()),
            48,
            "nothing after the unanswered packet"
        );
        assert_eq!(
            rt.state.message.as_ref().map(|m| m.0.as_str()),
            Some("The macros were not written")
        );
        assert!(rt.state.macros.blocked && !rt.state.can_write_macros());
        rt.update(|s, _| s.message = None);
        settle(&mut rt);
        assert!(rt.find("macros-blocked").is_some());

        // A new run of the program finds the block on disk.
        let mut again = start_home();
        again.update(|s, _| s.check_pending_restore(&backups("macros-cut")));
        assert!(again.state.macros.blocked);

        via.unplug();
        std::thread::sleep(std::time::Duration::from_millis(1200));
        via.plug_in();
        until(&mut rt, "the replug is seen", |s| !s.macros.blocked);
        assert!(rt.find("macros-blocked").is_none() && rt.state.can_write_macros());
        click(&mut rt, "macros-write");
        click(&mut rt, "via-ask-go");
        until_via_idle(&mut rt);
        assert_eq!(
            rt.state.message.as_ref().map(|m| m.0.as_str()),
            Some("Macros written")
        );
        assert_eq!(
            via.with(|kb| kb.stored_macros())[..4],
            [b'a', b'b', b'c', 0]
        );
    }

    // ------------------------------------------------------------------ firmware

    use gmk87_assets::usb::update::Release;
    use gmk87_assets::usb::update::mock::{MockUpdater, SharedUpdater, UpdateFault};

    /// The updater's "which firmware do you run?" report.
    fn version_request() -> [u8; 64] {
        let mut report = [0u8; 64];
        report[..4].copy_from_slice(&[0x05, 0x01, 0x00, 0x00]);
        report[4..33].fill(0xFF);
        report
    }

    /// The Firmware tab with a mock keyboard that has an update interface and has been read.
    fn start_firmware(updater: &SharedUpdater, name: &str) -> (Runtime<Editor>, SharedMock) {
        start_firmware_with(updater, usb::ViaAccess::none(), name)
    }

    fn start_firmware_with(
        updater: &SharedUpdater,
        via: usb::ViaAccess,
        name: &str,
    ) -> (Runtime<Editor>, SharedMock) {
        let mut rt = start_home();
        let screen = SharedMock::new(MockKeyboard::new());
        let dir = backups(name);
        let _ = std::fs::remove_dir_all(&dir);
        let worker = usb::Worker::spawn_all(
            screen.opener(),
            via,
            updater.access(),
            Arc::new(|| {}),
            dir.clone(),
            Box::new(app::local_now),
        );
        rt.update(|s, _| {
            s.check_pending_restore(&dir);
            s.attach_keyboard(worker);
        });
        settle(&mut rt);
        open_section(&mut rt, app::Section::Firmware);
        until_idle(&mut rt);
        assert!(rt.state.keyboard.info.is_some());
        (rt, screen)
    }

    /// Runs frames until the job on the update interface has ended and its answer is in.
    fn until_flasher_idle(rt: &mut Runtime<Editor>) {
        until(rt, "the update job ends", |s| {
            s.flasher.doing.is_none() && s.loading.is_none() && !s.keyboard_busy()
        });
        until_idle(rt);
    }

    #[test]
    fn the_firmware_tab_sends_nothing_until_asked() {
        let updater = SharedUpdater::new(MockUpdater::running(Release::V0112));
        let (mut rt, _) = start_firmware(&updater, "firmware-check");
        assert!(
            updater.with(|kb| kb.written.is_empty()),
            "opening the tab sends nothing on the update interface"
        );
        assert_eq!(
            firmware::standing(&rt.state),
            "The keyboard is listed on USB as V0112."
        );
        assert!(rt.find("firmware-now-V0112").is_some() && rt.find("firmware-now-V0111").is_none());
        for release in Release::ALL {
            assert!(rt.find(&format!("firmware-{release}")).is_some());
        }
        assert_eq!(rt.state.flasher.selected, Release::V0112);
        click(&mut rt, "firmware-V0104");
        assert_eq!(rt.state.flasher.selected, Release::V0104);

        // The check is asked about the first time, and Cancel sends nothing.
        click(&mut rt, "firmware-check");
        assert!(rt.find("firmware-ask-go").is_some() && rt.state.modal_open());
        assert!(
            rt.find("firmware-ask-accept").is_none(),
            "asking needs no tick"
        );
        click(&mut rt, "firmware-ask-cancel");
        until_flasher_idle(&mut rt);
        assert!(updater.with(|kb| kb.written.is_empty()));

        click(&mut rt, "firmware-check");
        click(&mut rt, "firmware-ask-go");
        until_flasher_idle(&mut rt);
        assert_eq!(
            updater.with(|kb| kb.written.clone()),
            vec![version_request()]
        );
        assert_eq!(
            rt.state
                .flasher
                .running
                .and_then(|running| running.release()),
            Some(Release::V0112)
        );
        assert!(
            firmware::standing(&rt.state)
                .ends_with("it says it runs the vendor's V0112 build (checksum 4D33004C)."),
            "{}",
            firmware::standing(&rt.state)
        );
        // It went well once: the next one is not asked about.
        click(&mut rt, "firmware-check");
        assert!(rt.state.flasher.asking.is_none());
        until_flasher_idle(&mut rt);
        assert_eq!(updater.with(|kb| kb.written.len()), 2);
        assert_eq!(updater.with(|kb| kb.restarts), 0);
    }

    #[test]
    fn a_flash_needs_its_tick_and_reads_the_keyboard_again_afterwards() {
        let updater = SharedUpdater::new(MockUpdater::running(Release::V0112));
        let stored = MacroBuffer::from_macros(&[b"hi".to_vec()]).unwrap();
        let mut keyboard = MockVia::new();
        keyboard.store_macros(stored.bytes());
        let via = SharedVia::new(keyboard);
        let (mut rt, screen) = start_firmware_with(&updater, via.access(), "firmware-flash");
        rt.update(|s, _| s.keys.map = Some(Keymap::factory()));
        let read_before = screen.with(|kb| kb.written.len());
        click(&mut rt, "firmware-V0111");
        click(&mut rt, "firmware-flash");
        assert!(
            rt.find("firmware-ask-accept").is_some() && rt.find("firmware-ask-line-1").is_some()
        );
        click(&mut rt, "firmware-ask-go");
        until_flasher_idle(&mut rt);
        assert!(
            rt.state.flasher.asking.is_some(),
            "without the tick the button does nothing"
        );
        assert!(updater.with(|kb| kb.written.is_empty()));
        click(&mut rt, "firmware-ask-cancel");
        until_flasher_idle(&mut rt);
        assert!(
            updater.with(|kb| kb.written.is_empty()),
            "Cancel sends nothing"
        );

        click(&mut rt, "firmware-flash");
        assert!(!rt.state.flasher.accepted, "the tick does not carry over");
        click(&mut rt, "firmware-ask-accept");
        click(&mut rt, "firmware-ask-go");
        until_flasher_idle(&mut rt);

        // The keyboard holds the vendor's image, byte for byte, and restarted into it.
        assert!(
            updater.with(|kb| kb.image() == Release::V0111.bytes() && kb.restarts == 1 && !kb.dead)
        );
        assert_eq!(updater.with(|kb| kb.written.len()), 1 + 1 + 2914 + 1);
        let (title, words) = rt.state.message.clone().expect("the result is reported");
        assert_eq!(
            (title.as_str(), words.as_str()),
            ("V0111 is on the keyboard", "Firmware flash was successful")
        );
        // Everything the tabs show was read again from the firmware that runs now, and only read.
        assert_eq!(screen.with(|kb| kb.written.len()), read_before + 32);
        assert_eq!(screen.with(|kb| kb.config_writes), 0);
        assert_eq!(
            via.with(|kb| kb.commands()),
            [keymap_read(), macro_read()].concat()
        );
        assert!(
            !rt.state.keys.stale
                && rt.state.keys.failure.is_none()
                && rt.state.via.dialect.is_some()
        );
        assert_eq!(rt.state.macros.stored, Some(stored));
        assert!(
            rt.state.flasher.running.is_none(),
            "what the old firmware said of itself is forgotten"
        );
        click(&mut rt, "message-ok");
        assert!(
            rt.find("firmware-done").is_none()
                && rt.find("firmware-failure").is_none()
                && rt.find("firmware-untried").is_none()
        );
        assert!(!rt.state.modal_open() && rt.state.flasher_free());
    }

    #[test]
    fn a_flash_that_fails_says_how_the_keyboard_stands() {
        let updater = SharedUpdater::new(MockUpdater::running(Release::V0112));
        updater.with(|kb| kb.faults.push((2 + 10, UpdateFault::NoReply)));
        let (mut rt, _) = start_firmware(&updater, "firmware-fail");
        click(&mut rt, "firmware-V0104");
        click(&mut rt, "firmware-flash");
        click(&mut rt, "firmware-ask-accept");
        click(&mut rt, "firmware-ask-go");
        until_flasher_idle(&mut rt);
        let (title, words) = rt.state.message.clone().expect("the failure is reported");
        assert_eq!(title, "The firmware was not flashed");
        assert!(
            words.starts_with("At data packet 11: the keyboard did not answer"),
            "{words}"
        );
        assert!(
            words.contains("The keyboard keeps the firmware it had.")
                && words.contains("gives up two minutes after the start"),
            "{words}"
        );
        assert_eq!(
            updater.with(|kb| kb.written.len()),
            2 + 11,
            "nothing after the unanswered packet"
        );
        click(&mut rt, "message-ok");
        assert!(rt.find("firmware-failure").is_some());
        // Replugged, it runs what it ran.
        updater.with(|kb| kb.replug());
        assert_eq!(updater.with(|kb| (kb.dead, kb.bcd())), (false, 0x0112));

        // A keyboard whose firmware is none of the three is asked, and then left alone.
        let mut image = Release::V0112.bytes().to_vec();
        image[0x1000] ^= 1;
        let n = image.len();
        let crc = usb::update::crc32(&image[..n - 4]);
        image[n - 4..].copy_from_slice(&crc.to_le_bytes());
        let mut flash = vec![0xFF; 2 * usb::update::BANK];
        flash[..n].copy_from_slice(&image);
        let other = SharedUpdater::new(MockUpdater::with_flash(flash));
        let (mut rt, _) = start_firmware(&other, "firmware-unknown");
        click(&mut rt, "firmware-flash");
        click(&mut rt, "firmware-ask-accept");
        click(&mut rt, "firmware-ask-go");
        until_flasher_idle(&mut rt);
        let (_, words) = rt.state.message.clone().expect("the refusal is reported");
        assert!(
            words.contains("a firmware build this program does not know")
                && words.contains("Nothing was changed on the keyboard."),
            "{words}"
        );
        assert_eq!(other.with(|kb| kb.written.clone()), vec![version_request()]);
    }

    // ------------------------------------------------------------ loading screen

    /// The program as `setup` starts it: every interface attached and the loading begun. The
    /// keyboard's screen interface cannot be opened until the gate is.
    fn start_loading(
        open: usb::worker::Open,
        via: &SharedVia,
        updater: &SharedUpdater,
        name: &str,
    ) -> (Runtime<Editor>, Arc<AtomicBool>) {
        let mut rt = start_home();
        let gate = Arc::new(AtomicBool::new(false));
        let held = gate.clone();
        let gated: usb::worker::Open = Box::new(move || {
            // A test that fails with the gate shut must still let the thread end.
            let began = std::time::Instant::now();
            while !held.load(Ordering::SeqCst) && began.elapsed().as_secs() < 20 {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            open()
        });
        let dir = backups(name);
        let _ = std::fs::remove_dir_all(&dir);
        let worker = usb::Worker::spawn_all(
            gated,
            via.access(),
            updater.access(),
            Arc::new(|| {}),
            dir.clone(),
            Box::new(app::local_now),
        );
        rt.update(|s, _| {
            s.check_pending_restore(&dir);
            s.attach_keyboard(worker);
            s.load_keyboard();
        });
        settle(&mut rt);
        (rt, gate)
    }

    fn until_read_in(rt: &mut Runtime<Editor>, gate: &AtomicBool) {
        gate.store(true, Ordering::SeqCst);
        until(rt, "the loading ends", |s| {
            s.loading.is_none() && !s.keyboard_busy()
        });
    }

    /// The commands of one key map read and one macro read (`specs/via-comms.md` 5.2, 5.7).
    fn keymap_read() -> Vec<u8> {
        [vec![0x01, 0x11], vec![0x12; 36]].concat()
    }

    fn macro_read() -> Vec<u8> {
        [vec![0x01, 0x0C, 0x0D], vec![0x0E; 19]].concat()
    }

    #[test]
    fn the_program_opens_behind_a_loading_screen_with_every_tab_read() {
        let screen = SharedMock::new(MockKeyboard::new());
        let stored = MacroBuffer::from_macros(&[b"hi".to_vec(), vec![1, 1, 0x28]]).unwrap();
        let mut keyboard = MockVia::new();
        keyboard.store_macros(stored.bytes());
        let via = SharedVia::new(keyboard);
        let updater = SharedUpdater::new(MockUpdater::running(Release::V0112));
        let (mut rt, gate) = start_loading(screen.opener(), &via, &updater, "loading");

        // The loading screen is all there is: no tab to open, no button to press.
        assert!(rt.find("loading").is_some() && rt.state.modal_open());
        assert!(
            rt.find("loading-settings-reading").is_some()
                && rt.find("loading-keys-waiting").is_some()
                && rt.find("loading-macros-waiting").is_some()
        );
        assert!(
            rt.find("section-tab-0").is_none()
                && rt.find("home-refresh").is_none()
                && rt.find("status").is_none()
        );
        assert!(
            via.with(|kb| kb.written.is_empty()),
            "one read at a time: the settings come first"
        );

        until_read_in(&mut rt, &gate);
        assert!(rt.find("loading").is_none() && !rt.state.modal_open());
        assert!(rt.find("section-tab-0").is_some() && rt.find("home-refresh").is_some());
        assert_eq!(rt.state.section, app::Section::Home);
        assert_eq!(
            rt.state.status,
            "Read from the keyboard: settings, key map and macros"
        );

        // Each interface was read once, and only read. The update interface was sent nothing.
        assert_eq!(screen.with(|kb| kb.written.len()), 32);
        assert_eq!(screen.with(|kb| kb.config_writes), 0);
        assert_eq!(
            via.with(|kb| kb.commands()),
            [keymap_read(), macro_read()].concat()
        );
        assert!(
            via.with(|kb| kb.violations.is_empty()),
            "{:?}",
            via.with(|kb| kb.violations.clone())
        );
        assert!(updater.with(|kb| kb.written.is_empty()));

        // Every tab has its data without a read of its own.
        assert!(rt.state.keyboard.info.is_some());
        assert_eq!(rt.state.keys.map, Some(Keymap::factory()));
        assert_eq!(rt.state.macros.stored, Some(stored));
        let sent = via.with(|kb| kb.written.len());
        open_section(&mut rt, app::Section::Keys);
        assert_eq!(
            keys::standing(&rt.state),
            "Firmware V0112, VIA mode 11. No changes."
        );
        click(&mut rt, "key-3-0");
        assert_eq!(
            rt.state.keys.selected,
            Some((3, 0)),
            "a key can be chosen at once"
        );
        open_section(&mut rt, app::Section::Macros);
        assert_eq!(macros::standing(&rt.state), "The same as on the keyboard.");
        assert_eq!(rt.state.macros.edits[0].text, "hi");
        open_section(&mut rt, app::Section::Firmware);
        until_idle(&mut rt);
        assert!(rt.find("firmware-flash").is_some());
        assert_eq!(
            via.with(|kb| kb.written.len()),
            sent,
            "opening the tabs reads nothing more over VIA"
        );
        assert!(
            updater.with(|kb| kb.written.is_empty()),
            "and the update interface is still untouched"
        );
    }

    #[test]
    fn without_a_keyboard_the_loading_ends_and_nothing_else_is_tried() {
        let via = SharedVia::new(MockVia::new());
        let updater = SharedUpdater::new(MockUpdater::running(Release::V0112));
        let (mut rt, gate) = start_loading(
            Box::new(|| Err(usb::UsbError::NotFound)),
            &via,
            &updater,
            "loading-none",
        );
        assert!(rt.find("loading").is_some());
        until_read_in(&mut rt, &gate);
        assert!(rt.find("loading").is_none() && rt.find("home-problem").is_some());
        assert!(
            matches!(&rt.state.keyboard.reading, app::Reading::Failed(f) if f.error == usb::UsbError::NotFound)
        );
        assert!(via.with(|kb| kb.written.is_empty()) && updater.with(|kb| kb.written.is_empty()));
        assert!(
            rt.state.keys.map.is_none()
                && rt.state.keys.failure.is_none()
                && rt.state.macros.stored.is_none()
        );
        assert_eq!(
            rt.state.status, "Loaded built-in default artwork",
            "nothing is claimed to have been read"
        );
    }

    #[test]
    fn the_loading_stops_at_the_first_read_that_fails() {
        // The keyboard stops answering in the middle of the key map.
        let via = SharedVia::new(MockVia::new().fault(10, ViaFault::NoReply));
        let updater = SharedUpdater::new(MockUpdater::running(Release::V0112));
        let screen = SharedMock::new(MockKeyboard::new());
        let (mut rt, gate) = start_loading(screen.opener(), &via, &updater, "loading-fail");
        until_read_in(&mut rt, &gate);
        assert!(rt.find("loading").is_none());
        assert_eq!(
            via.with(|kb| kb.written.len()),
            11,
            "nothing after the packet that got no answer"
        );
        assert!(
            rt.state.keyboard.info.is_some()
                && rt.state.keys.map.is_none()
                && rt.state.macros.stored.is_none()
        );
        assert!(rt.state.keys.failure.is_some() && rt.state.macros.failure.is_none());
        assert_eq!(rt.state.status, "Read from the keyboard: settings");
        // The tab says why, and its own button reads again.
        open_section(&mut rt, app::Section::Keys);
        click(&mut rt, "keys-read");
        until_via_idle(&mut rt);
        assert_eq!(rt.state.keys.map, Some(Keymap::factory()));
    }

    #[test]
    fn the_macros_are_not_asked_of_a_firmware_that_cannot_give_them() {
        let via = SharedVia::new(MockVia::with(Firmware::V0104, 9));
        let updater = SharedUpdater::new(MockUpdater::running(Release::V0104));
        let screen = SharedMock::new(MockKeyboard::new());
        let (mut rt, gate) = start_loading(screen.opener(), &via, &updater, "loading-v0104");
        until_read_in(&mut rt, &gate);
        assert_eq!(via.with(|kb| kb.commands()), keymap_read());
        assert!(
            rt.state.keys.map.is_some()
                && rt.state.macros.stored.is_none()
                && rt.state.macros.failure.is_none()
        );
        assert_eq!(
            rt.state.status,
            "Read from the keyboard: settings and key map"
        );

        // Nor after a macro write that was cut short: until a replug they would read as blank.
        let via = SharedVia::new(MockVia::new());
        let screen = SharedMock::new(MockKeyboard::new());
        let dir = backups("loading-blocked");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        usb::via::backup::set_macro_block(&dir);
        let mut rt = start_home();
        let worker = usb::Worker::spawn_all(
            screen.opener(),
            via.access(),
            usb::UpdateAccess::none(),
            Arc::new(|| {}),
            dir.clone(),
            Box::new(app::local_now),
        );
        rt.update(|s, _| {
            s.check_pending_restore(&dir);
            s.attach_keyboard(worker);
            s.load_keyboard();
        });
        until(&mut rt, "the loading ends", |s| {
            s.loading.is_none() && !s.keyboard_busy()
        });
        assert!(rt.state.macros.blocked);
        assert_eq!(via.with(|kb| kb.commands()), keymap_read());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closing_the_window_while_loading_reads_nothing_more() {
        let via = SharedVia::new(MockVia::new());
        let updater = SharedUpdater::new(MockUpdater::running(Release::V0112));
        let screen = SharedMock::new(MockKeyboard::new());
        let (mut rt, gate) = start_loading(screen.opener(), &via, &updater, "loading-close");
        let mut answer = CloseResponse::Close;
        rt.update(|s, tx| answer = app::on_close_request(s, tx));
        assert_eq!(
            answer,
            CloseResponse::Defer,
            "the read that is running ends first"
        );
        until_read_in(&mut rt, &gate);
        assert!(
            via.with(|kb| kb.written.is_empty()),
            "the key map is not started on the way out"
        );
        rt.update(|s, tx| answer = app::on_close_request(s, tx));
        assert_eq!(answer, CloseResponse::Close);
    }
}
