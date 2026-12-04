//! The test plan of `specs/via-comms.md` section 8, for the commands this program can send.

use super::backup;
use super::keycode::{Keycode, Kind, Risk, choices};
use super::keymap::{KeyAddr, Keymap, MatrixState, Turn, matrix_of_light};
use super::link::ViaLink;
use super::macros::{self, MacroBuffer, Step};
use super::mock::{MockVia, SharedVia, ViaFault};
use super::ops::{self, KeyChange, ViaHooks, ViaProgress};
use super::packet::{ViaCommand, ViaPacket, check_reply};
use super::transport::framed;
use super::{Dialect, Firmware, MACRO_BYTES, Op, PACKET_LEN, ViaError, allows};
use crate::usb::mock::{MockKeyboard, SharedMock};
use crate::usb::record::tests::WRITE_TIME;
use crate::usb::{Confirmed, Event, Job, UsbError, ViaEvent, ViaJob, Worker};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const V: Firmware = Firmware::V0112;

fn link(mock: MockVia) -> ViaLink<MockVia> {
    let version = mock.firmware.bcd();
    ViaLink::new(mock, version).unwrap()
}

/// A packet: the bytes given, then zeros.
fn padded(bytes: &[u8]) -> [u8; PACKET_LEN] {
    let mut p = [0u8; PACKET_LEN];
    p[..bytes.len()].copy_from_slice(bytes);
    p
}

fn addr(layer: u8, row: u8, col: u8) -> KeyAddr {
    KeyAddr::new(layer, row, col).unwrap()
}

fn change(layer: u8, row: u8, col: u8, code: u16) -> KeyChange {
    KeyChange {
        at: addr(layer, row, col),
        code: Keycode(code)
            .checked(V, Some(Confirmed::by_user()))
            .unwrap(),
    }
}

/// What an operation was told and what it asked for.
#[derive(Default)]
struct Seen {
    progress: Vec<ViaProgress>,
    keymaps: Vec<Keymap>,
    macros: Vec<MacroBuffer>,
    /// Packets the keyboard had received when each backup was asked for.
    fail_backup: bool,
}

/// Runs `f` with hooks that record into a [`Seen`].
fn run<R>(seen: &mut Seen, f: impl FnOnce(&mut ViaHooks) -> R) -> R {
    let cancel = AtomicBool::new(false);
    let fail = seen.fail_backup;
    let Seen {
        progress,
        keymaps,
        macros,
        ..
    } = seen;
    let mut on_progress = |p| progress.push(p);
    let mut save_keymap = |map: &Keymap, _: Dialect| {
        keymaps.push(map.clone());
        if fail {
            Err("the disk is full".to_string())
        } else {
            Ok(())
        }
    };
    let mut save_macros = |buffer: &MacroBuffer, _: Dialect| {
        macros.push(buffer.clone());
        if fail {
            Err("the disk is full".to_string())
        } else {
            Ok(())
        }
    };
    f(&mut ViaHooks {
        progress: &mut on_progress,
        cancel: &cancel,
        save_keymap: &mut save_keymap,
        save_macros: &mut save_macros,
    })
}

/// The example image of section 4.19: macro 0 types "hi", macro 1 taps Enter.
fn example_image() -> MacroBuffer {
    MacroBuffer::from_macros(&[b"hi".to_vec(), vec![1, 1, 0x28]]).unwrap()
}

// ------------------------------------------------------------ golden packets

#[test]
fn every_command_writes_exactly_its_golden_packet() {
    let mut l = link(MockVia::new());
    l.protocol_version().unwrap(); // G1
    l.matrix_state().unwrap(); // G2
    l.layer_count().unwrap(); // G3
    l.macro_count().unwrap(); // G4
    l.macro_buffer_size().unwrap(); // G5
    l.keymap_read(0, 0, 28).unwrap(); // G6
    l.keymap_read(0, 224, 16).unwrap(); // G7
    l.keymap_read(1, 56, 28).unwrap(); // G8
    l.keymap_read(3, 224, 16).unwrap(); // G9
    l.keymap_read(0, 90, 2).unwrap(); // G10
    l.keymap_read(3, 238, 2).unwrap(); // G11
    l.set_keycode(addr(0, 3, 0), Keycode(0x00E0).checked(V, None).unwrap())
        .unwrap(); // G12
    l.set_keycode(addr(1, 7, 1), Keycode(0x00A9).checked(V, None).unwrap())
        .unwrap(); // G13
    l.macro_read(0, 28).unwrap(); // G34
    l.macro_read(476, 28).unwrap(); // G35
    l.macro_read(504, 8).unwrap(); // G36
    let image = example_image();
    let chunks = image.chunks();
    l.macro_begin().unwrap(); // G37
    l.macro_data(0, &chunks[0].1).unwrap(); // G38
    l.macro_data(476, &[0; 28]).unwrap(); // G39
    l.macro_data(484, &[0; 28]).unwrap(); // G40
    l.macro_commit().unwrap(); // G41
    let golden: [&[u8]; 21] = [
        &[0x01],
        &[0x02, 0x03],
        &[0x11],
        &[0x0C],
        &[0x0D],
        &[0x12, 0x00, 0x00, 0x1C],
        &[0x12, 0x00, 0xE0, 0x10],
        &[0x12, 0x01, 0x28, 0x1C],
        &[0x12, 0x03, 0xB0, 0x10],
        &[0x12, 0x00, 0x5A, 0x02],
        &[0x12, 0x03, 0xBE, 0x02],
        &[0x05, 0x00, 0x03, 0x00, 0x00, 0xE0],
        &[0x05, 0x01, 0x07, 0x01, 0x00, 0xA9],
        &[0x0E, 0x00, 0x00, 0x1C],
        &[0x0E, 0x01, 0xDC, 0x1C],
        &[0x0E, 0x01, 0xF8, 0x08],
        &[0x0F, 0x01, 0xFF, 0x01, 0xFF],
        &[0x0F, 0x00, 0x00, 0x1C, 0x68, 0x69, 0x00, 0x01, 0x01, 0x28],
        &[0x0F, 0x01, 0xDC, 0x1C],
        &[0x0F, 0x01, 0xE4, 0x1C],
        &[0x0F, 0x01, 0xFF, 0x01],
    ];
    assert_eq!(l.exchanges(), 21);
    let mock = l.into_transport();
    assert_eq!(mock.written.len(), golden.len());
    for (i, (got, want)) in mock.written.iter().zip(golden).enumerate() {
        assert_eq!(*got, padded(want), "packet {i}");
    }
    // What goes to the HID layer for G1: report number 0, then the packet. 33 bytes.
    let report = framed(&padded(&[0x01]));
    assert_eq!(
        (report.len(), report[0], report[1], &report[2..]),
        (33, 0, 1, &[0u8; 31][..])
    );
}

#[test]
fn only_nine_command_bytes_exist() {
    let bytes: Vec<u8> = ViaCommand::ALL.iter().map(|c| *c as u8).collect();
    assert_eq!(
        bytes,
        [0x01, 0x02, 0x05, 0x0C, 0x0D, 0x0E, 0x0F, 0x11, 0x12]
    );
    for b in 0..=255u8 {
        assert_eq!(
            ViaCommand::from_byte(b).is_some(),
            bytes.contains(&b),
            "{b:02X}"
        );
    }
    // The ones the firmware handles and this program must never send.
    assert!(
        [0x10, 0x13, 0x07, 0x08, 0x09, 0x14, 0x15]
            .iter()
            .all(|b| ViaCommand::from_byte(*b).is_none())
    );
}

#[test]
fn a_reply_is_checked_byte_by_byte() {
    let version = ViaPacket::new(ViaCommand::ProtocolVersion, &[]).unwrap();
    assert_eq!(
        check_reply(&version, &padded(&[1, 0, 0x0B]), 1 << 2).unwrap()[2],
        11
    );
    // A real version 9 is not "no such command".
    assert_eq!(
        check_reply(&version, &padded(&[1, 0, 9]), 1 << 2).unwrap()[2],
        9
    );

    let set = ViaPacket::new(ViaCommand::SetKeycode, &[0, 3, 0, 0x00, 0xE0]).unwrap();
    assert!(check_reply(&set, set.bytes(), 0).is_ok(), "an echo");
    assert_eq!(
        check_reply(&set, &padded(&[1, 0, 9, 0, 0, 0xE0]), 0),
        Err(ViaError::Unhandled { sent: set.head() })
    );

    let read = ViaPacket::new(ViaCommand::KeymapRead, &[0, 0, 28]).unwrap();
    let mut answer = *read.bytes();
    answer[4..].fill(0x55);
    assert!(check_reply(&read, &answer, 0xFFFF_FFF0).is_ok());
    answer[1] = 1;
    assert!(matches!(
        check_reply(&read, &answer, 0xFFFF_FFF0),
        Err(ViaError::Usb(UsbError::BadReply { .. }))
    ));
    for wrong in [31, 33] {
        assert!(matches!(
            check_reply(&version, &vec![0; wrong], 1 << 2),
            Err(ViaError::Usb(UsbError::BadReply { .. }))
        ));
    }
    // A layer count other than 4 passes the echo check and fails the range check.
    let mut l = link(MockVia::new().fault(0, ViaFault::Garbage(padded(&[0x11, 5]).to_vec())));
    assert_eq!(
        l.layer_count(),
        Err(ViaError::OutOfRange {
            what: "the number of layers",
            got: vec![5]
        })
    );
    assert_eq!(
        l.layer_count(),
        Err(UsbError::Stopped.into()),
        "and the link sends nothing more"
    );
    assert_eq!(l.into_transport().written.len(), 1);
}

// ------------------------------------------------------- positions and codes

#[test]
fn key_positions_are_matrix_positions() {
    assert_eq!((addr(0, 3, 0).index(), addr(0, 3, 0).offset()), (45, 90));
    assert_eq!((addr(1, 3, 6).global(), addr(1, 3, 6).offset()), (171, 342));
    assert_eq!((addr(0, 7, 0).index(), addr(0, 7, 1).index()), (105, 106));
    assert_eq!((addr(0, 7, 0).offset(), addr(0, 7, 1).offset()), (210, 212));
    assert_eq!(
        (addr(3, 7, 14).global(), addr(3, 7, 14).offset()),
        (479, 958)
    );
    assert!(
        KeyAddr::new(4, 0, 0).is_err()
            && KeyAddr::new(0, 8, 0).is_err()
            && KeyAddr::new(0, 0, 15).is_err()
    );
    assert_eq!(
        KeyAddr::knob(2, Turn::Anticlockwise).unwrap(),
        addr(2, 7, 0)
    );
    assert_eq!(KeyAddr::knob(2, Turn::Clockwise).unwrap(), addr(2, 7, 1));
    assert!(addr(1, 6, 14).is_slide_switch() && !addr(1, 6, 13).is_slide_switch());
    assert_eq!(KeyAddr::from_index(2, 85).unwrap(), addr(2, 5, 10));
    assert_eq!(Keymap::addrs().count(), 480);

    // The firmware's table gives every one of the 85 lit keys one matrix position, and the
    // factory key under each is the one printed on it.
    let keys = crate::lights::layout::keys();
    let factory = Keymap::factory();
    let mut seen = std::collections::HashSet::new();
    for key in &keys {
        let (row, col) = matrix_of_light(key.led)
            .unwrap_or_else(|| panic!("no matrix position for light {}", key.led));
        assert!(seen.insert((row, col)), "{row},{col} twice");
        let legend = factory.get(addr(0, row, col)).short(V);
        let printed = match key.label {
            "" => "Space",
            "F13" => "PrtSc",
            "Fn" => "Fn",
            other => other,
        };
        // The right-hand modifiers are printed like the left-hand ones.
        assert!(
            legend == printed || legend == format!("R{printed}"),
            "light {} at ({row},{col}): {legend} under {printed}",
            key.led
        );
    }
    assert_eq!(
        matrix_of_light(0x1D),
        Some((5, 4)),
        "Home is wired into the bottom row"
    );
    assert_eq!(matrix_of_light(85), None);
}

#[test]
fn key_codes_are_known_in_both_numberings() {
    for (new, old) in [
        (0x7F0A, 0x5F8A),
        (0x7820, 0x5CC2),
        (0x7C13, 0x5C14),
        (0x7702, 0x5F12),
        (0x5221, 0x5101),
        (0x00CD, 0x00F0),
        (0x00DC, 0x00FC),
    ] {
        assert_eq!(Keycode(new).canonical(V), Keycode(old), "{new:04X}");
        assert_eq!(
            Keycode(new).canonical(Firmware::V0104),
            Keycode(new),
            "V0104 knows the older numbering only"
        );
        assert_eq!(Keycode(old).canonical(V), Keycode(old));
    }
    let confirm = |code: u16, fw| matches!(Keycode(code).risk(fw), Risk::NeedsConfirmation(_));
    for code in [
        0x5F8A, 0x7F0A, 0x5C00, 0x7C00, 0x5F80, 0x5F81, 0x5F82, 0x5F83, 0x7F03, 0x5F88, 0x5F8B,
    ] {
        assert!(confirm(code, V), "{code:04X}");
        assert!(
            Keycode(code).checked(V, None).is_err()
                && Keycode(code).checked(V, Some(Confirmed::by_user())).is_ok()
        );
    }
    for code in [0x7700, 0x7013, 0x5800, 0x1234, 0x5F8D] {
        assert_eq!(Keycode(code).risk(V), Risk::DoesNothing, "{code:04X}");
    }
    assert!(matches!(Keycode(0xFFFF).risk(V), Risk::Refused(_)));
    assert!(
        Keycode(0xFFFF)
            .checked(V, Some(Confirmed::by_user()))
            .is_err(),
        "no confirmation makes FFFF writable"
    );
    for code in [0x0004, 0x00A9, 0x5CC3, 0x5F12, 0x0000, 0x5101] {
        assert_eq!(Keycode(code).risk(V), Risk::None, "{code:04X}");
    }
    // On V0104 everything from 5C00 up is asked about.
    assert!(
        confirm(0x5CC3, Firmware::V0104)
            && confirm(0x5F12, Firmware::V0104)
            && !confirm(0x0004, Firmware::V0104)
    );

    assert_eq!(
        (
            Keycode(0x0004).kind(V),
            Keycode(0x00E1).kind(V),
            Keycode(0x00A9).kind(V)
        ),
        (Kind::Key, Kind::Modifier, Kind::Media)
    );
    assert_eq!(
        (
            Keycode(0x5F10).kind(V),
            Keycode(0x5221).kind(V),
            Keycode(0x5101).kind(V)
        ),
        (Kind::LayerHold(1), Kind::LayerHold(1), Kind::LayerHold(1))
    );
    assert_eq!(
        (
            Keycode(0x422C).kind(V),
            Keycode(0x5F21).kind(V),
            Keycode(0x7711).kind(V)
        ),
        (Kind::LayerTapSpace(2), Kind::Macro(15), Kind::Macro(15))
    );
    assert!(Keycode(0x5221).is_fn(V) && Keycode(0x5F10).is_fn(V) && !Keycode(0x5102).is_fn(V));
    let names = |code: u16| (Keycode(code).short(V), Keycode(code).label(V));
    assert_eq!(names(0x0004), ("A".into(), "A".into()));
    assert_eq!(names(0x0091), ("Lang2".into(), "Language 2".into()));
    assert_eq!(names(0x00A9), ("Vol+".into(), "Volume up".into()));
    assert_eq!(
        names(0x00BE),
        ("Bri-".into(), "Screen brightness down".into())
    );
    assert_eq!(names(0x00E7), ("RWin".into(), "Right Win".into()));
    assert_eq!(names(0x021E), ("⇧1".into(), "Shift + 1".into()));
    assert_eq!(
        names(0x5221),
        ("Fn".into(), "Fn: layer 1 while held".into())
    );
    assert_eq!(names(0x7702), ("M0".into(), "Macro 0".into()));
    assert_eq!(names(0x782A), ("Spd -".into(), "Backlight slower".into()));
    assert_eq!(names(0x1234), ("1234".into(), "Code 1234".into()));
    assert_eq!(
        Keycode(0x5F8A).short(Firmware::V0104),
        "5F8A",
        "V0104's vendor codes are another list"
    );

    // Everything on offer is a code the firmware acts on, has a name, and is in the older
    // numbering; the dangerous ones are few and known.
    let mut asked = Vec::new();
    for (group, codes) in choices(V) {
        assert!(!codes.is_empty(), "{group}");
        for code in codes {
            assert_eq!(code.canonical(V), code, "{code:?} in {group}");
            assert!(
                code.kind(V) != Kind::Unknown && !code.label(V).is_empty(),
                "{code:?} in {group}"
            );
            match code.risk(V) {
                Risk::None => {}
                Risk::NeedsConfirmation(_) => asked.push(code.0),
                other => panic!("{code:?} in {group}: {other:?}"),
            }
        }
    }
    assert_eq!(
        asked,
        [0x5F88, 0x5F80, 0x5F81, 0x5F82, 0x5F83, 0x5C00, 0x5F8A]
    );
    assert!(
        choices(Firmware::V0104)
            .iter()
            .flat_map(|(_, codes)| codes)
            .all(|code| code.0 < 0x5C00)
    );
}

#[test]
fn the_matrix_state_is_two_bytes_a_row() {
    let state = |bytes: &[u8]| MatrixState(padded(bytes)[2..].try_into().unwrap());
    assert!(state(&[2, 4]).pressed().is_empty());
    let a = state(&[2, 4, 0, 0, 0, 0, 0, 0, 0, 2]);
    assert_eq!((a.pressed(), a.knob()), (vec![(3, 1)], None));
    assert_eq!(
        state(&[2, 4, 0, 0, 0, 0, 0, 0, 0x20]).pressed(),
        [(3, 13)],
        "Enter"
    );
    let step = state(&[2, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2]);
    assert_eq!(
        (step.pressed(), step.knob()),
        (vec![], Some(Turn::Clockwise))
    );
    assert!(!a.is_down(8, 0) && !a.is_down(0, 15));

    let mut l = link(
        MockVia::new()
            .fault(1, ViaFault::Matrix(3, 1, true))
            .fault(2, ViaFault::Knob(Turn::Clockwise)),
    );
    l.protocol_version().unwrap();
    assert_eq!(l.matrix_state().unwrap().pressed(), [(3, 1)]);
    let turned = l.matrix_state().unwrap();
    assert_eq!(
        (turned.pressed(), turned.knob()),
        (vec![(3, 1)], Some(Turn::Clockwise))
    );
    assert_eq!(
        l.matrix_state().unwrap().knob(),
        None,
        "a step shows in one reply only"
    );
    // V0104 answers 03 in byte 1; V0112 must answer 04.
    assert!(
        link(MockVia::with(Firmware::V0104, 9))
            .matrix_state()
            .is_ok()
    );
    assert!(
        link(MockVia::with(Firmware::Other(0x0105), 9))
            .matrix_state()
            .is_ok()
    );
    let odd = MockVia::new().fault(0, ViaFault::Garbage(padded(&[2, 3]).to_vec()));
    assert!(matches!(
        link(odd).matrix_state(),
        Err(ViaError::OutOfRange { .. })
    ));
}

#[test]
fn the_macro_buffer_is_cut_into_19_packets_of_28() {
    let image = example_image();
    assert_eq!(&image.bytes()[..8], [0x68, 0x69, 0, 1, 1, 0x28, 0, 0]);
    let chunks = image.chunks();
    let offsets: Vec<u16> = chunks.iter().map(|(o, _)| *o).collect();
    assert_eq!(
        offsets,
        [
            0, 28, 56, 84, 112, 140, 168, 196, 224, 252, 280, 308, 336, 364, 392, 420, 448, 476,
            484
        ]
    );
    let mut numbered = [0u8; MACRO_BYTES];
    for (i, b) in numbered.iter_mut().enumerate() {
        *b = (i % 251) as u8 + 1;
    }
    numbered[511] = 0;
    let numbered = MacroBuffer::from_bytes(numbered);
    for (offset, data) in numbered.chunks() {
        assert_eq!(
            data[..],
            numbered.bytes()[usize::from(offset)..usize::from(offset) + 28]
        );
    }

    let macros = image.macros();
    assert_eq!(
        (
            macros.len(),
            &macros[0][..],
            &macros[1][..],
            macros[2].len()
        ),
        (16, &b"hi"[..], &[1, 1, 0x28][..], 0)
    );
    assert_eq!(MacroBuffer::used(&macros), 2 + 1 + 3 + 1 + 14);
    assert!(
        MacroBuffer::from_macros(&[vec![b'a'; 511]]).is_ok(),
        "511 bytes and the last 00"
    );
    assert!(MacroBuffer::from_macros(&[vec![b'a'; 512]]).is_err());
    assert!(
        MacroBuffer::from_macros(&[vec![b'a'; 255], vec![b'b'; 256]]).is_err(),
        "513 with the terminators"
    );
    assert!(
        MacroBuffer::from_macros(&[vec![1, 0, 2]]).is_err(),
        "a 00 inside a macro"
    );
    assert!(MacroBuffer::from_macros(&vec![vec![b'a']; 17]).is_err());
    assert!(
        MacroBuffer::from_macros(&[vec![0xFF; 4]]).is_err(),
        "would look like an empty record"
    );
    assert!(MacroBuffer::from_bytes([0xFF; MACRO_BYTES]).is_blank());
    assert_eq!(MacroBuffer::from_hex(&image.to_hex()), Ok(image.clone()));
    assert!(MacroBuffer::from_hex("00").is_err());
    // A buffer with fewer than 16 terminators still gives 16 macros.
    assert_eq!(
        MacroBuffer::from_bytes([b'x'; MACRO_BYTES]).macros().len(),
        16
    );
}

#[test]
fn a_macro_reads_as_text_and_back() {
    use Step::*;
    let bytes = [
        b"Hi ".to_vec(),
        vec![
            1, 1, 0x28, 1, 2, 0xE1, b'a', 1, 3, 0xE1, 1, 4, b'2', b'5', b'0', b'|', 0xFF, b'{',
        ],
    ]
    .concat();
    let steps = macros::decode(&bytes);
    assert_eq!(
        steps,
        [
            Text("Hi ".into()),
            Tap(0x28),
            Down(0xE1),
            Text("a".into()),
            Up(0xE1),
            Delay(250),
            Raw(0xFF),
            Text("{".into())
        ]
    );
    assert_eq!(macros::encode(&steps).unwrap(), bytes);
    let text = macros::to_text(&steps);
    assert_eq!(text, "Hi {Enter}{+LeftShift}a{-LeftShift}{250ms}{#FF}{{");
    assert_eq!(macros::parse(&text).unwrap(), steps);
    // Names are forgiving; numbers work for any usage.
    assert_eq!(
        macros::parse("{ enter }{+shift}{-Left Shift}{0x66}{F5}{ 10 ms }").unwrap(),
        [
            Tap(0x28),
            Down(0xE1),
            Up(0xE1),
            Tap(0x66),
            Tap(0x3E),
            Delay(10)
        ]
    );
    assert_eq!(
        macros::parse("{-}{=}{--}{→}").unwrap(),
        [Tap(0x2D), Tap(0x2E), Up(0x2D), Tap(0x4F)],
        "a key's legend is a name for it too"
    );
    for wrong in [
        "{",
        "{}",
        "{NoSuchKey}",
        "{+}",
        "{#00}",
        "{#GG}",
        "{0x00}",
        "{99999999999ms}",
    ] {
        assert!(macros::parse(wrong).is_err(), "{wrong}");
    }
    assert!(
        macros::encode(&[Text("é".into())]).is_err()
            && macros::encode(&[Tap(0)]).is_err()
            && macros::encode(&[Raw(0)]).is_err()
    );
    // Bytes that are not a whole action are kept as they are.
    let broken = [1, 9, b'x', 1, 4, b'5', 1];
    assert_eq!(macros::encode(&macros::decode(&broken)).unwrap(), broken);
    assert_eq!(
        macros::decode(&[1, 4, b'5']),
        [Raw(1), Raw(4), Text("5".into())]
    );

    assert!(macros::warnings(&macros::parse("abc XYZ 019{Enter}").unwrap()).is_empty());
    let warned = macros::warnings(&macros::parse("a!b!{+Shift}{#FF}").unwrap());
    assert_eq!(warned.len(), 3, "{warned:?}");
    assert!(
        warned[0].contains("; ! will probably type nothing"),
        "{}",
        warned[0]
    );
}

#[test]
fn key_maps_round_trip_and_differ_key_by_key() {
    let factory = Keymap::factory();
    assert_eq!(Keymap::from_hex(&factory.to_hex()), Ok(factory.clone()));
    assert_eq!(factory.to_hex().len(), 1920);
    assert!(Keymap::from_hex("12").is_err() && Keymap::from_hex(&"zz".repeat(960)).is_err());
    let mut other = factory.clone();
    other.set(addr(0, 3, 0), Keycode(0x00E0));
    assert_eq!(
        factory.diff(&other),
        [(addr(0, 3, 0), Keycode(0x0039), Keycode(0x00E0))]
    );
    assert!(factory.has_fn(V) && factory.oddities(V).is_empty() && factory.blank_layer().is_none());
    other.set(addr(0, 5, 10), Keycode(0x0004));
    other.set(addr(2, 6, 14), Keycode(0x0004));
    assert_eq!(other.oddities(V).len(), 2, "{:?}", other.oddities(V));
    assert_eq!(Keymap::from_bytes([0xFF; 960]).blank_layer(), Some(0));
    // Layers 2 and 3 are the base layer with the Fn key's stored code.
    assert_eq!(
        factory.diff(&{
            let mut m = factory.clone();
            for i in 0..120 {
                m.set(
                    KeyAddr::from_index(0, i).unwrap(),
                    factory.get(KeyAddr::from_index(2, i).unwrap()),
                );
            }
            m
        }),
        [(addr(0, 5, 10), Keycode(0x5221), Keycode(0x5F10))]
    );
}

// ------------------------------------------------------------ operations

#[test]
fn detect_reads_the_mode_and_a_dead_link_stays_dead() {
    assert_eq!(
        ops::detect(&mut link(MockVia::new())),
        Ok(Dialect {
            firmware: V,
            protocol: 11
        })
    );
    let nine = ops::detect(&mut link(MockVia::with(V, 9))).unwrap();
    assert!(nine.protocol == 9 && !nine.needs_repair());
    assert!(
        ops::detect(&mut link(MockVia::with(V, 0xFF)))
            .unwrap()
            .needs_repair()
    );
    assert_eq!(
        ops::detect(&mut link(MockVia::with(Firmware::V0104, 11)))
            .unwrap()
            .protocol,
        9,
        "V0104 always says 9"
    );

    let mut l = link(
        MockVia::new()
            .with_stale_replies(3)
            .fault(0, ViaFault::NoReply),
    );
    assert!(matches!(
        ops::detect(&mut l),
        Err(ViaError::Usb(UsbError::NoReply { .. }))
    ));
    assert_eq!(ops::detect(&mut l), Err(UsbError::Stopped.into()));
    let mock = l.into_transport();
    assert_eq!(mock.written.len(), 1, "nothing is resent");
    assert!(
        mock.violations.is_empty(),
        "the stale reports were drained first: {:?}",
        mock.violations
    );
    assert!(
        ViaLink::new(MockVia::new().with_stale_replies(40), 0x0112).is_err(),
        "another program is talking"
    );
    let mut l = link(MockVia::new().fault(0, ViaFault::WriteError));
    assert!(matches!(
        ops::detect(&mut l),
        Err(ViaError::Usb(UsbError::Io(_)))
    ));
}

#[test]
fn the_whole_key_map_is_read_in_38_exchanges() {
    let mut seen = Seen::default();
    let mut l = link(MockVia::new());
    let (dialect, map) = run(&mut seen, |hooks| ops::read_keymap(&mut l, hooks)).unwrap();
    let mock = l.into_transport();
    assert_eq!((dialect.protocol, &map), (11, &Keymap::factory()));
    assert_eq!(mock.commands(), [vec![0x01, 0x11], vec![0x12; 36]].concat());
    assert!(mock.violations.is_empty(), "{:?}", mock.violations);
    assert_eq!(
        seen.progress.last(),
        Some(&ViaProgress::Steps {
            done: 38,
            total: 38
        })
    );
    assert!(seen.keymaps.is_empty(), "a read saves nothing");
    // The replies the spec reconstructs from the firmware image (section 4.6).
    let reply = |i: usize| {
        let mut m = MockVia::new();
        crate::usb::via::ViaTransport::write(&mut m, &mock.written[i]).unwrap();
        m.buffer
    };
    assert_eq!(
        reply(2)[..],
        padded(&[
            0x12, 0, 0, 0x1C, 0, 0x29, 0, 0x3A, 0, 0x3B, 0, 0x3C, 0, 0x3D, 0, 0x3E, 0, 0x3F, 0,
            0x40, 0, 0x41, 0, 0x42, 0, 0x43, 0, 0x44, 0, 0x45, 0, 0x46
        ])[..]
    );
    assert_eq!(
        reply(9)[..],
        padded(&[
            0x12, 0, 0xC4, 0x1C, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x5F, 0x8B, 0, 0xAA, 0, 0xA9
        ])[..]
    );
    assert_eq!(mock.written[13][..4], [0x12, 0x01, 0x28, 0x1C]);
    assert_eq!(
        reply(13)[4..],
        [
            0x78, 0x20, 0, 0x49, 0, 0x2B, 0x7F, 0x01, 0x7F, 0x02, 0x7F, 0x03, 0x7F, 0x00, 0, 0x17,
            0, 0x1C, 0, 0x18, 0, 0x0C, 0, 0x12, 0, 0x13, 0x78, 0x26
        ]
    );

    // Cut short at packet 20: exactly 21 packets were written.
    let mut l = link(MockVia::new().fault(20, ViaFault::NoReply));
    assert!(matches!(
        run(&mut Seen::default(), |hooks| ops::read_keymap(
            &mut l, hooks
        )),
        Err(ViaError::Usb(UsbError::NoReply { .. }))
    ));
    assert_eq!(l.into_transport().written.len(), 21);
    let mut wrong = padded(&[0x12, 0, 0, 0x1C]);
    wrong[2] = 7;
    let mut l = link(MockVia::new().fault(2, ViaFault::Garbage(wrong.to_vec())));
    assert!(matches!(
        run(&mut Seen::default(), |hooks| ops::read_keymap(
            &mut l, hooks
        )),
        Err(ViaError::Usb(UsbError::BadReply { .. }))
    ));

    // Bounds the firmware does not have.
    let mut l = link(MockVia::new());
    for (layer, start, size) in [
        (0, 0, 30),
        (0, 0, 0),
        (0, 226, 16),
        (4, 0, 2),
        (0, 1, 2),
        (0, 0, 3),
    ] {
        assert!(
            matches!(
                l.keymap_read(layer, start, size),
                Err(ViaError::Usb(UsbError::Invalid(_)))
            ),
            "{layer} {start} {size}"
        );
    }
    assert!(matches!(
        l.macro_read(500, 28),
        Err(ViaError::Usb(UsbError::Invalid(_)))
    ));
    assert!(matches!(
        l.macro_read(0, 29),
        Err(ViaError::Usb(UsbError::Invalid(_)))
    ));
    assert!(
        l.into_transport().written.is_empty(),
        "a refused request is not sent"
    );
}

#[test]
fn a_key_is_read_written_and_read_back_after_a_backup() {
    let mut seen = Seen::default();
    let mut l = link(MockVia::new());
    let changes = [
        change(0, 3, 0, 0x00E0),
        change(0, 7, 1, 0x00AB),
        change(3, 0, 0, 0x0029),
    ];
    let (_, after) = run(&mut seen, |hooks| {
        ops::change_keys(&mut l, hooks, &changes, None)
    })
    .unwrap();
    let mock = l.into_transport();
    // The third key already held its code: read once, not written.
    assert_eq!(
        mock.commands()[38..],
        [0x12, 0x05, 0x12, 0x12, 0x05, 0x12, 0x12]
    );
    assert_eq!(
        seen.keymaps,
        [Keymap::factory()],
        "the backup is the map as it was, saved once"
    );
    assert_eq!(after.get(addr(0, 3, 0)), Keycode(0x00E0));
    assert_eq!(mock.stored_keymap(), after, "the flash holds it");
    assert_eq!(
        Keymap::from_bytes(mock.layers),
        after,
        "and so does the RAM"
    );
    assert_eq!(after.diff(&Keymap::factory()).len(), 2);
    assert_eq!(
        (
            mock.layer_logs[0].programs,
            mock.layer_logs[3].programs,
            mock.layer_logs[0].erases
        ),
        (2, 0, 0)
    );
    assert!(mock.violations.is_empty(), "{:?}", mock.violations);
    let written: Vec<_> = seen
        .progress
        .iter()
        .filter(|p| matches!(p, ViaProgress::KeyWritten { .. }))
        .collect();
    assert_eq!(
        written,
        [
            &ViaProgress::KeyWritten {
                at: addr(0, 3, 0),
                old: Keycode(0x0039),
                new: Keycode(0x00E0)
            },
            &ViaProgress::KeyWritten {
                at: addr(0, 7, 1),
                old: Keycode(0x00A9),
                new: Keycode(0x00AB)
            },
        ]
    );
    assert_eq!(
        seen.progress
            .iter()
            .rfind(|p| matches!(p, ViaProgress::Steps { .. })),
        Some(&ViaProgress::Steps {
            done: 47,
            total: 47
        })
    );
}

#[test]
fn a_key_write_that_fails_is_never_repeated() {
    // The keyboard echoes the write and does not do it: the read-back shows that.
    let mut l = link(MockVia::new().fault(39, ViaFault::DropWrite));
    let result = run(&mut Seen::default(), |hooks| {
        ops::change_keys(
            &mut l,
            hooks,
            &[change(0, 3, 0, 0x00E0), change(0, 3, 1, 0x0005)],
            None,
        )
    });
    assert_eq!(
        result,
        Err(UsbError::Mismatch {
            what: "key code",
            expected: vec![0x00, 0xE0],
            got: vec![0x00, 0x39]
        }
        .into())
    );
    let mock = l.into_transport();
    assert_eq!(
        mock.commands()[38..],
        [0x12, 0x05, 0x12],
        "no second write, and the next key is not touched"
    );
    assert_eq!(mock.stored_keymap(), Keymap::factory());

    // No backup, no write.
    let mut seen = Seen {
        fail_backup: true,
        ..Seen::default()
    };
    let mut l = link(MockVia::new());
    let result = run(&mut seen, |hooks| {
        ops::change_keys(&mut l, hooks, &[change(0, 3, 0, 0x00E0)], None)
    });
    assert_eq!(
        result,
        Err(UsbError::Backup("the disk is full".into()).into())
    );
    assert!(!l.into_transport().commands().contains(&0x05));

    // An unanswered write: nothing after it.
    let mut l = link(MockVia::new().fault(39, ViaFault::NoReply));
    assert!(
        run(&mut Seen::default(), |hooks| ops::change_keys(
            &mut l,
            hooks,
            &[change(0, 3, 0, 0x00E0)],
            None
        ))
        .is_err()
    );
    assert_eq!(l.into_transport().written.len(), 40);

    // A blank layer: the log was misread or is empty, so no key is written.
    let mut blank = MockVia::new();
    blank.layer_logs[2].sector.fill(0xFF);
    let mut l = link(blank);
    assert_eq!(
        run(&mut Seen::default(), |hooks| ops::change_keys(
            &mut l,
            hooks,
            &[change(0, 3, 0, 0x00E0)],
            None
        )),
        Err(ViaError::BlankLayer(2))
    );
    assert!(!l.into_transport().commands().contains(&0x05));

    // Stopped by the user between two keys.
    let cancel = AtomicBool::new(true);
    let mut l = link(MockVia::new());
    let (mut p, mut k, mut m) = (|_| {}, |_: &Keymap, _| Ok(()), |_: &MacroBuffer, _| Ok(()));
    let mut hooks = ViaHooks {
        progress: &mut p,
        cancel: &cancel,
        save_keymap: &mut k,
        save_macros: &mut m,
    };
    assert_eq!(
        ops::read_keymap(&mut l, &mut hooks),
        Err(ViaError::Cancelled)
    );
    assert_eq!(
        l.into_transport().commands(),
        [0x01, 0x11],
        "it stops before the next read"
    );
}

#[test]
fn keys_that_must_not_be_written_are_not() {
    // The slide switch's place, by the operation and by the link itself.
    let mut l = link(MockVia::new());
    let switch = KeyChange {
        at: addr(1, 6, 14),
        code: Keycode(0x0004).checked(V, None).unwrap(),
    };
    assert!(matches!(
        run(&mut Seen::default(), |hooks| ops::change_keys(
            &mut l,
            hooks,
            &[switch],
            None
        )),
        Err(ViaError::Usb(UsbError::Invalid(_)))
    ));
    assert!(l.set_keycode(switch.at, switch.code).is_err());
    assert!(l.into_transport().written.is_empty());

    // The mode switch, which factory-resets: only with the user's confirmation.
    assert!(matches!(
        Keycode(0x5F8A).checked(V, None),
        Err(ViaError::Keycode {
            code: 0x5F8A,
            risk: Risk::NeedsConfirmation(_)
        })
    ));
    let mut l = link(MockVia::new());
    let (_, after) = run(&mut Seen::default(), |hooks| {
        ops::change_keys(&mut l, hooks, &[change(3, 0, 1, 0x5F8A)], None)
    })
    .unwrap();
    assert_eq!(after.get(addr(3, 0, 1)), Keycode(0x5F8A));

    // Taking the last Fn key off the base layer is asked about; a second Fn key is not.
    let mut l = link(MockVia::new());
    assert_eq!(
        run(&mut Seen::default(), |hooks| ops::change_keys(
            &mut l,
            hooks,
            &[change(0, 5, 10, 0x0004)],
            None
        )),
        Err(ViaError::LosesFn)
    );
    assert!(!l.into_transport().commands().contains(&0x05));
    let mut l = link(MockVia::new());
    let moved = [change(0, 5, 10, 0x0004), change(0, 5, 11, 0x5101)];
    assert!(
        run(&mut Seen::default(), |hooks| ops::change_keys(
            &mut l, hooks, &moved, None
        ))
        .is_ok(),
        "the Fn key was moved, not removed"
    );
    let mut l = link(MockVia::new());
    let confirmed = run(&mut Seen::default(), |hooks| {
        ops::change_keys(
            &mut l,
            hooks,
            &[change(0, 5, 10, 0x0004)],
            Some(Confirmed::by_user()),
        )
    });
    assert!(confirmed.is_ok_and(|(_, map)| !map.has_fn(V)));

    // A firmware version that was never read gets no writes, and not even the first packet.
    let mut l = link(MockVia::with(Firmware::Other(0x0105), 9));
    let result = run(&mut Seen::default(), |hooks| {
        ops::change_keys(&mut l, hooks, &[change(0, 3, 0, 0x00E0)], None)
    });
    assert_eq!(
        result,
        Err(ViaError::Firmware {
            version: 0x0105,
            what: "change keys"
        })
    );
    assert!(l.into_transport().written.is_empty());
}

#[test]
fn the_seventeenth_write_of_a_layer_erases_its_sector_and_keeps_the_map() {
    let mut mock = MockVia::new();
    let mut want = Keymap::factory();
    for i in 0..17u16 {
        let code = 0x0004 + i;
        want.set(addr(2, 1, 1), Keycode(code));
        let mut l = link(mock);
        run(&mut Seen::default(), |hooks| {
            ops::change_keys(&mut l, hooks, &[change(2, 1, 1, code)], None)
        })
        .unwrap();
        mock = l.into_transport();
    }
    assert_eq!(
        (
            mock.layer_logs[2].erases,
            mock.layer_logs[2].programs,
            mock.layer_logs[2].position
        ),
        (1, 17, 240)
    );
    assert_eq!(mock.stored_keymap(), want);
    mock.restart();
    assert_eq!(
        (mock.stored_keymap(), Keymap::from_bytes(mock.layers)),
        (want.clone(), want),
        "and a restart finds the newest record"
    );
    assert!(mock.violations.is_empty());
}

#[test]
fn the_macros_are_read_in_22_exchanges() {
    let mut stored = MockVia::new();
    stored.store_macros(example_image().bytes());
    let mut l = link(stored);
    let (_, macros) = run(&mut Seen::default(), |hooks| {
        ops::read_macros(&mut l, hooks)
    })
    .unwrap();
    let mock = l.into_transport();
    assert_eq!(macros, example_image());
    assert_eq!(
        mock.commands(),
        [vec![0x01, 0x0C, 0x0D], vec![0x0E; 19]].concat()
    );
    assert_eq!(
        mock.written[21][..4],
        [0x0E, 0x01, 0xF8, 0x08],
        "the last read is 8 bytes at 504"
    );
    assert!(mock.violations.is_empty());
    // V0104's macro read is a stub: not even asked.
    let mut l = link(MockVia::with(Firmware::V0104, 9));
    assert_eq!(
        run(&mut Seen::default(), |hooks| ops::read_macros(
            &mut l, hooks
        )),
        Err(ViaError::Firmware {
            version: 0x0104,
            what: "read macros"
        })
    );
    assert!(l.into_transport().written.is_empty());
}

#[test]
fn the_macros_are_written_in_the_one_allowed_sequence() {
    let image = example_image();
    let mut seen = Seen::default();
    let mut l = link(MockVia::new());
    run(&mut seen, |hooks| {
        ops::write_macros(&mut l, hooks, &image, Confirmed::by_user())
    })
    .unwrap();
    let mock = l.into_transport();
    assert_eq!(
        mock.commands(),
        [
            vec![0x01, 0x0C, 0x0D],
            vec![0x0E; 19],
            vec![0x0F; 21],
            vec![0x0E; 19]
        ]
        .concat()
    );
    let writes: Vec<&[u8; 32]> = mock.written.iter().filter(|p| p[0] == 0x0F).collect();
    assert_eq!(
        writes[0][..5],
        [0x0F, 0x01, 0xFF, 0x01, 0xFF],
        "the start marker"
    );
    assert_eq!(
        writes[20][..5],
        [0x0F, 0x01, 0xFF, 0x01, 0x00],
        "the commit"
    );
    let data = &writes[1..20];
    assert!(
        data.iter().all(|p| p[3] == 0x1C),
        "every data packet has size 28"
    );
    assert_eq!(
        data.iter().filter(|p| p[1..3] == [0, 0]).count(),
        1,
        "offset 0 is sent exactly once"
    );
    assert_eq!(data[0][1..3], [0, 0]);
    assert_eq!(mock.stored_macros(), image.bytes());
    assert_eq!((mock.macro_log.programs, mock.macro_log.position), (1, 512));
    assert_eq!(
        seen.macros,
        [MacroBuffer::from_bytes([0; MACRO_BYTES])],
        "what was stored before is backed up first"
    );
    assert_eq!(
        seen.progress.last(),
        Some(&ViaProgress::Steps {
            done: 62,
            total: 62
        })
    );
    assert!(mock.violations.is_empty(), "{:?}", mock.violations);

    // Seven writes fill the sector; the next record erases it.
    let mut mock = MockVia::new();
    for n in 0..7u8 {
        let image = MacroBuffer::from_macros(&[vec![b'a' + n; 20]]).unwrap();
        let mut l = link(mock);
        run(&mut Seen::default(), |hooks| {
            ops::write_macros(&mut l, hooks, &image, Confirmed::by_user())
        })
        .unwrap();
        mock = l.into_transport();
        assert_eq!(mock.stored_macros(), image.bytes());
    }
    assert_eq!((mock.macro_log.erases, mock.macro_log.position), (1, 0));
    assert!(mock.violations.is_empty());

    // Refusals before anything is sent.
    let mut l = link(MockVia::with(Firmware::V0104, 9));
    assert!(matches!(
        run(&mut Seen::default(), |hooks| ops::write_macros(
            &mut l,
            hooks,
            &image,
            Confirmed::by_user()
        )),
        Err(ViaError::Firmware { .. })
    ));
    assert!(l.into_transport().written.is_empty());
    let mut bad = *image.bytes();
    bad[511] = 7;
    let mut l = link(MockVia::new());
    assert!(
        run(&mut Seen::default(), |hooks| ops::write_macros(
            &mut l,
            hooks,
            &MacroBuffer::from_bytes(bad),
            Confirmed::by_user()
        ))
        .is_err()
    );
    assert!(l.into_transport().written.is_empty());
    let mut seen = Seen {
        fail_backup: true,
        ..Seen::default()
    };
    let mut l = link(MockVia::new());
    assert!(matches!(
        run(&mut seen, |hooks| ops::write_macros(
            &mut l,
            hooks,
            &image,
            Confirmed::by_user()
        )),
        Err(ViaError::Usb(UsbError::Backup(_)))
    ));
    assert!(
        !l.into_transport().commands().contains(&0x0F),
        "no backup, no write"
    );
}

#[test]
fn a_macro_write_cut_short_is_broken_and_a_restart_finds_the_old_macros() {
    let old = MacroBuffer::from_macros(&[b"old".to_vec()]).unwrap();
    let mut stored = MockVia::new();
    stored.store_macros(old.bytes());
    // Packet 22 is the marker, 23 the data at offset 0, 24 at 28, 25 at 56.
    let mut l = link(stored.fault(25, ViaFault::NoReply));
    let result = run(&mut Seen::default(), |hooks| {
        ops::write_macros(&mut l, hooks, &example_image(), Confirmed::by_user())
    });
    assert!(
        matches!(&result, Err(ViaError::MacroSessionBroken(cause)) if matches!(**cause, ViaError::Usb(UsbError::NoReply { .. }))),
        "{result:?}"
    );
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("Unplug the keyboard")
    );
    let mut mock = l.into_transport();
    assert_eq!(
        mock.written.len(),
        26,
        "nothing after the unanswered packet: no commit"
    );
    assert_eq!(
        mock.stored_macros(),
        [0xFF; MACRO_BYTES],
        "until a restart the keyboard reads an empty record"
    );
    mock.restart();
    assert_eq!(
        mock.stored_macros(),
        old.bytes(),
        "after it, the macros from before"
    );

    // The marker unanswered: nothing was begun, so nothing is broken.
    let mut l = link(MockVia::new().fault(22, ViaFault::NoReply));
    let result = run(&mut Seen::default(), |hooks| {
        ops::write_macros(&mut l, hooks, &example_image(), Confirmed::by_user())
    });
    assert!(matches!(
        result,
        Err(ViaError::Usb(UsbError::NoReply { .. }))
    ));
    // The first data packet unanswered: the record position may have moved.
    let mut l = link(MockVia::new().fault(23, ViaFault::NoReply));
    let result = run(&mut Seen::default(), |hooks| {
        ops::write_macros(&mut l, hooks, &example_image(), Confirmed::by_user())
    });
    assert!(matches!(result, Err(ViaError::MacroSessionBroken(_))));
    // The commit echoed and not done: the read-back says so.
    let mut l = link(MockVia::new().fault(42, ViaFault::DropWrite));
    let result = run(&mut Seen::default(), |hooks| {
        ops::write_macros(&mut l, hooks, &example_image(), Confirmed::by_user())
    });
    assert!(
        matches!(
            result,
            Err(ViaError::Usb(UsbError::Mismatch {
                what: "macro buffer",
                ..
            }))
        ),
        "{result:?}"
    );
    assert_eq!(
        l.into_transport()
            .commands()
            .iter()
            .filter(|c| **c == 0x0F)
            .count(),
        21,
        "nothing is written twice"
    );
}

/// Pins the firmware's size rule in the mock itself: a size under 28 copies far more than it says.
#[test]
fn the_mock_has_the_firmwares_size_rule() {
    use crate::usb::via::ViaTransport;
    let mut mock = MockVia::new();
    let mut packet = padded(&[0x0F, 0x01, 0x2C, 0x0A]);
    packet[4..].fill(0x77);
    mock.write(&packet).unwrap();
    assert!(
        mock.violations
            .iter()
            .any(|v| v.contains("size byte 0A: 252 bytes")),
        "{:?}",
        mock.violations
    );
    assert!(
        mock.violations
            .iter()
            .any(|v| v.contains("behind the packet"))
            && mock
                .violations
                .iter()
                .any(|v| v.contains("behind the staging buffer"))
    );
    let mut mock = MockVia::new();
    mock.write(&padded(&[0x0F, 0x00, 0x10, 0x10, 0x41, 0x42, 0x43]))
        .unwrap();
    assert_eq!(
        mock.macro_stage[16..20],
        [0x41, 0x42, 0, 0],
        "size 16 copies 2 bytes"
    );
    // And the commands a host must never send are noticed.
    for command in [0x13, 0x10, 0x04, 0x0B] {
        let mut mock = MockVia::new();
        mock.write(&padded(&[command])).unwrap();
        assert!(!mock.violations.is_empty(), "{command:02X}");
    }
    let mut mock = MockVia::new();
    mock.write(&padded(&[0x12, 0, 0, 30])).unwrap();
    mock.write(&padded(&[0x01])).unwrap();
    assert_eq!(
        mock.violations.len(),
        2,
        "an oversized read, and a write with a reply unread: {:?}",
        mock.violations
    );
}

#[test]
fn an_unread_firmware_version_gets_reads_only() {
    let other = Firmware::Other(0x0105);
    assert!(
        allows(other, Op::Detect) && allows(other, Op::ReadKeymap) && allows(other, Op::ReadMatrix)
    );
    assert!(
        !allows(other, Op::ChangeKeys)
            && !allows(other, Op::ReadMacros)
            && !allows(other, Op::WriteMacros)
    );
    assert!(
        allows(Firmware::V0104, Op::ChangeKeys)
            && !allows(Firmware::V0104, Op::ReadMacros)
            && !allows(Firmware::V0104, Op::WriteMacros)
    );
    for firmware in [Firmware::V0111, Firmware::V0112] {
        assert!(
            [
                Op::Detect,
                Op::ReadKeymap,
                Op::ChangeKeys,
                Op::ReadMacros,
                Op::WriteMacros,
                Op::ReadMatrix
            ]
            .into_iter()
            .all(|op| allows(firmware, op))
        );
    }
    let mut l = link(MockVia::with(other, 9));
    assert!(
        run(&mut Seen::default(), |hooks| ops::read_keymap(
            &mut l, hooks
        ))
        .is_ok()
    );
    assert!(l.matrix_state().is_ok());
    assert!(matches!(
        l.macro_read(0, 28),
        Err(ViaError::Firmware { .. })
    ));
    assert!(matches!(l.macro_begin(), Err(ViaError::Firmware { .. })));
    assert!(matches!(
        l.set_keycode(addr(0, 0, 0), Keycode(4).checked(other, None).unwrap()),
        Err(ViaError::Firmware { .. })
    ));
    assert!(matches!(
        run(&mut Seen::default(), |hooks| ops::write_macros(
            &mut l,
            hooks,
            &example_image(),
            Confirmed::by_user()
        )),
        Err(ViaError::Firmware { .. })
    ));
    let mock = l.into_transport();
    assert!(
        mock.commands()
            .iter()
            .all(|c| [0x01, 0x11, 0x12, 0x02].contains(c))
            && mock.violations.is_empty()
    );
    assert_eq!(
        (
            Firmware::from_bcd(0x0112),
            Firmware::from_bcd(0x0105),
            Firmware::V0111.to_string()
        ),
        (V, other, "V0111".to_string())
    );
}

/// After any single unanswered request nothing more is written, and whatever happens only the
/// nine commands are ever sent, no read is larger than 28 bytes and no macro data packet has a
/// size other than 28.
#[test]
fn after_any_unanswered_request_nothing_more_is_written() {
    type Op = fn(&mut ViaLink<MockVia>, &mut ViaHooks) -> bool;
    let operations: [(&str, usize, Op); 4] = [
        ("read key map", 38, |l, h| ops::read_keymap(l, h).is_ok()),
        ("change keys", 44, |l, h| {
            ops::change_keys(
                l,
                h,
                &[change(0, 3, 0, 0x00E0), change(1, 0, 0, 0x0004)],
                None,
            )
            .is_ok()
        }),
        ("read macros", 22, |l, h| ops::read_macros(l, h).is_ok()),
        ("write macros", 62, |l, h| {
            ops::write_macros(l, h, &example_image(), Confirmed::by_user()).is_ok()
        }),
    ];
    for (name, packets, operation) in operations {
        let mut l = link(MockVia::new());
        assert!(
            run(&mut Seen::default(), |hooks| operation(&mut l, hooks)),
            "{name} without a fault"
        );
        assert_eq!(l.into_transport().written.len(), packets, "{name}");
        for at in 0..packets {
            let mut l = link(MockVia::new().fault(at, ViaFault::NoReply));
            assert!(
                !run(&mut Seen::default(), |hooks| operation(&mut l, hooks)),
                "{name} with packet {at} unanswered"
            );
            let mock = l.into_transport();
            assert_eq!(mock.written.len(), at + 1, "{name}: packet {at} unanswered");
            assert!(
                mock.violations.is_empty(),
                "{name} at {at}: {:?}",
                mock.violations
            );
            for p in &mock.written {
                assert!(
                    ViaCommand::from_byte(p[0]).is_some(),
                    "{name}: command {:02X}",
                    p[0]
                );
                assert!(
                    !matches!(p[0], 0x0E | 0x12) || p[3] <= 28,
                    "{name}: a read of {} bytes",
                    p[3]
                );
                assert!(
                    p[0] != 0x0F || p[1..3] == [0x01, 0xFF] || p[3] == 28,
                    "{name}: macro data of size {}",
                    p[3]
                );
            }
        }
    }
}

// ------------------------------------------------------------ files, worker

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gmk87-via-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn backups_name_their_firmware_and_are_never_overwritten() {
    let dir = scratch("backup");
    let dialect = Dialect {
        firmware: V,
        protocol: 11,
    };
    let first = backup::save_keymap(&dir, &Keymap::factory(), dialect, WRITE_TIME).unwrap();
    let second = backup::save_keymap(&dir, &Keymap::factory(), dialect, WRITE_TIME).unwrap();
    assert_eq!(
        first.file_name().unwrap(),
        "keymap-backup-20261203-185910.json"
    );
    assert_eq!(
        second.file_name().unwrap(),
        "keymap-backup-20261203-185910-2.json"
    );
    let loaded = backup::load_keymap(&first).unwrap();
    assert_eq!(
        (
            loaded.keymap,
            loaded.firmware,
            loaded.protocol,
            loaded.read_at.as_str()
        ),
        (Keymap::factory(), V, 11, "2026-12-03 18:59:10")
    );
    let text = std::fs::read_to_string(&first).unwrap();
    assert!(
        text.contains("\"firmware\": \"0112\"") && text.contains("\"protocol\": 11"),
        "{text}"
    );
    let macros = backup::save_macros(&dir, &example_image(), dialect, WRITE_TIME).unwrap();
    assert_eq!(
        macros.file_name().unwrap(),
        "macros-backup-20261203-185910.json"
    );
    assert_eq!(backup::load_macros(&macros), Ok((example_image(), V)));
    assert!(
        backup::load_keymap(&macros).is_err() && backup::load_macros(&first).is_err(),
        "one kind is not the other"
    );
    assert!(!backup::macro_block(&dir));
    backup::set_macro_block(&dir);
    assert!(backup::macro_block(&dir));
    backup::clear_macro_block(&dir);
    assert!(!backup::macro_block(&dir));
    std::fs::remove_dir_all(&dir).unwrap();
}

fn worker(screen: &SharedMock, via: &SharedVia, name: &str) -> (Worker, PathBuf) {
    let dir = scratch(name);
    let worker = Worker::spawn_with_via(
        screen.opener(),
        via.access(),
        Arc::new(|| {}),
        dir.clone(),
        Box::new(|| WRITE_TIME),
    );
    (worker, dir)
}

/// The next event that is not a progress report.
fn next(worker: &Worker) -> Event {
    loop {
        match worker
            .events
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("an event")
        {
            Event::Progress(_) | Event::Via(ViaEvent::Progress(_)) => {}
            event => return event,
        }
    }
}

#[test]
fn via_jobs_and_screen_jobs_run_one_after_the_other() {
    let (screen, via) = (
        SharedMock::new(MockKeyboard::new()),
        SharedVia::new(MockVia::new()),
    );
    let (worker, dir) = worker(&screen, &via, "worker");
    worker.submit(Job::Via(ViaJob::ReadKeymap));
    worker.submit(Job::ReadInfo);
    worker.submit(Job::Via(ViaJob::ChangeKeys {
        changes: vec![change(0, 3, 0, 0x00E0)],
        no_fn: None,
    }));
    worker.submit(Job::Via(ViaJob::ReadMacros));
    assert!(
        matches!(next(&worker), Event::Via(ViaEvent::Keymap { written: false, keymap, .. }) if *keymap == Keymap::factory())
    );
    assert!(matches!(next(&worker), Event::Info(_)));
    let changed = match next(&worker) {
        Event::Via(ViaEvent::Keymap {
            written: true,
            keymap,
            ..
        }) => *keymap,
        other => panic!("{other:?}"),
    };
    assert_eq!(changed.get(addr(0, 3, 0)), Keycode(0x00E0));
    assert!(matches!(next(&worker), Event::Via(ViaEvent::Macros { .. })));
    assert!(!worker.busy());
    // The key map was backed up before the write, with the firmware it came from.
    let backups: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(backups.len(), 1, "{backups:?}");
    assert_eq!(
        backup::load_keymap(&backups[0]).unwrap().keymap,
        Keymap::factory()
    );
    assert!(via.with(|kb| kb.violations.is_empty()) && screen.with(|kb| kb.violations.is_empty()));

    // A worker without a VIA interface says so.
    let plain = Worker::spawn(
        screen.opener(),
        Arc::new(|| {}),
        dir.clone(),
        Box::new(|| WRITE_TIME),
    );
    plain.submit(Job::Via(ViaJob::ReadKeymap));
    assert_eq!(
        next(&plain),
        Event::Via(ViaEvent::Failed(UsbError::NotFound.into()))
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_key_matrix_is_watched_until_it_is_cancelled() {
    let (screen, via) = (
        SharedMock::new(MockKeyboard::new()),
        SharedVia::new(MockVia::new()),
    );
    let (worker, dir) = worker(&screen, &via, "matrix");
    worker.submit(Job::Via(ViaJob::WatchMatrix));
    assert_eq!(
        next(&worker),
        Event::Via(ViaEvent::Matrix(MatrixState([0; 30]))),
        "the state at the start"
    );
    via.with(|kb| kb.press(3, 1, true));
    assert!(
        matches!(next(&worker), Event::Via(ViaEvent::Matrix(state)) if state.pressed() == [(3, 1)])
    );
    via.with(|kb| kb.turn(Turn::Anticlockwise));
    assert!(
        matches!(next(&worker), Event::Via(ViaEvent::Matrix(state)) if state.knob() == Some(Turn::Anticlockwise))
    );
    assert!(
        matches!(next(&worker), Event::Via(ViaEvent::Matrix(state)) if state.knob().is_none() && state.pressed() == [(3, 1)])
    );
    assert!(worker.busy(), "it runs until it is told to stop");
    worker.cancel();
    assert_eq!(next(&worker), Event::Via(ViaEvent::MatrixEnded));
    assert!(via.with(
        |kb| kb.commands().iter().all(|c| matches!(c, 0x01 | 0x02)) && kb.violations.is_empty()
    ));
    // A worker that is dropped while it watches ends the watch instead of waiting for ever.
    worker.submit(Job::Via(ViaJob::WatchMatrix));
    assert!(matches!(next(&worker), Event::Via(ViaEvent::Matrix(_))));
    drop(worker);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn after_a_macro_write_cut_short_none_is_started_until_a_replug() {
    let screen = SharedMock::new(MockKeyboard::new());
    let via = SharedVia::new(MockVia::new().fault(25, ViaFault::NoReply));
    let (worker, dir) = worker(&screen, &via, "replug");
    let write = || {
        Job::Via(ViaJob::WriteMacros(
            Box::new(example_image()),
            Confirmed::by_user(),
        ))
    };
    worker.submit(write());
    assert!(matches!(
        next(&worker),
        Event::Via(ViaEvent::Failed(ViaError::MacroSessionBroken(_)))
    ));
    assert!(
        backup::macro_block(&dir),
        "the block is on disk, for the next run of the program"
    );
    let sent = via.with(|kb| kb.written.len());
    worker.submit(write());
    assert_eq!(
        next(&worker),
        Event::Via(ViaEvent::Failed(ViaError::MacroWritesBlocked))
    );
    assert_eq!(
        via.with(|kb| kb.written.len()),
        sent,
        "refused without a packet"
    );
    // Reading is still allowed.
    worker.submit(Job::Via(ViaJob::ReadKeymap));
    assert!(matches!(next(&worker), Event::Via(ViaEvent::Keymap { .. })));

    // A new run of the program starts blocked as well, and stays so while the keyboard stays.
    let again = Worker::spawn_with_via(
        screen.opener(),
        via.access(),
        Arc::new(|| {}),
        dir.clone(),
        Box::new(|| WRITE_TIME),
    );
    again.submit(write());
    assert_eq!(
        next(&again),
        Event::Via(ViaEvent::Failed(ViaError::MacroWritesBlocked))
    );
    drop(again);

    via.unplug();
    std::thread::sleep(std::time::Duration::from_millis(1200));
    assert!(backup::macro_block(&dir), "gone is not back");
    via.plug_in();
    assert_eq!(next(&worker), Event::Via(ViaEvent::MacroWritesUsable));
    assert!(!backup::macro_block(&dir));
    worker.submit(write());
    assert!(matches!(
        next(&worker),
        Event::Via(ViaEvent::MacrosWritten { .. })
    ));
    assert_eq!(via.with(|kb| kb.stored_macros()), example_image().bytes());
    let _ = std::fs::remove_dir_all(&dir);
}
