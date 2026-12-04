//! The operations against the mock keyboard (spec section 8.2).

use super::link::{CONFIG_PAUSE, FINISH_PAUSE, FIRST_SLOT_PAUSE};
use super::mock::{Fault, MockKeyboard, SharedMock};
use super::ops::*;
use super::record::IndicatorMode;
use super::record::tests::{after_write, before_write, device_block};
use super::*;
use crate::artwork::{Artwork, DEFAULT_BLOB};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

const NOW: ClockTime = ClockTime {
    year: 26,
    month: 12,
    day: 3,
    weekday: 4,
    hour: 20,
    minute: 15,
    second: 30,
};

/// The caller's side of an operation: what it was told, what it was asked to save.
struct Desk {
    kb: SharedMock,
    progress: RefCell<Vec<Progress>>,
    /// Each backup, with the number of reports the keyboard had received when it was saved.
    backups: RefCell<Vec<(ConfigRecord, usize)>>,
    cancel: AtomicBool,
    /// Cancel once this many data bytes are reported done.
    cancel_at: Option<u64>,
    backup_fails: bool,
}

impl Desk {
    fn new(kb: MockKeyboard) -> Desk {
        Desk {
            kb: SharedMock::new(kb),
            progress: RefCell::new(Vec::new()),
            backups: RefCell::new(Vec::new()),
            cancel: AtomicBool::new(false),
            cancel_at: None,
            backup_fails: false,
        }
    }

    /// Opens a connection and runs `op` with this desk's hooks.
    fn run<R>(&self, op: impl FnOnce(&mut Link<SharedMock>, &mut Hooks) -> R) -> R {
        let mut link = Link::new(self.kb.clone()).unwrap();
        let mut progress = |p: Progress| {
            if let (Some(at), Progress::Data { done, .. }) = (self.cancel_at, &p)
                && *done >= at
            {
                self.cancel.store(true, Ordering::SeqCst);
            }
            self.progress.borrow_mut().push(p);
        };
        let mut save_backup = |record: &ConfigRecord| {
            if self.backup_fails {
                return Err("the disk is full".to_string());
            }
            let seen = self.kb.with(|kb| kb.written.len());
            self.backups.borrow_mut().push((*record, seen));
            Ok(())
        };
        let now = || NOW;
        let mut hooks = Hooks {
            progress: &mut progress,
            cancel: &self.cancel,
            now: &now,
            save_backup: &mut save_backup,
        };
        op(&mut link, &mut hooks)
    }

    fn commands(&self) -> Vec<u8> {
        self.kb.with(|kb| kb.commands())
    }

    fn written(&self) -> usize {
        self.kb.with(|kb| kb.written.len())
    }

    fn clean(&self) {
        self.kb
            .with(|kb| assert!(kb.violations.is_empty(), "{:?}", kb.violations));
    }
}

fn ok() -> Confirmed {
    Confirmed::by_user()
}

fn reads() -> Vec<u8> {
    vec![0x05; 16]
}

fn seq(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

// ------------------------------------------------------------------ reads

#[test]
fn reading_returns_both_blocks_in_sixteen_exchanges_each() {
    let desk = Desk::new(MockKeyboard::new().with_record(after_write()));
    desk.kb.with(|kb| kb.device_block = *device_block().bytes());
    let (device, config) = desk.run(|link, _| read_info(link)).unwrap();
    assert_eq!((device, config), (device_block(), after_write()));
    desk.kb.with(|kb| {
        assert_eq!(kb.written.len(), 32);
        for (i, report) in kb.written.iter().enumerate() {
            assert_eq!(report[3], if i < 16 { 0x03 } else { 0x05 });
            assert_eq!(
                &report[4..8],
                &[4, (i % 16 * 4) as u8, 0, 0],
                "length 4, positions 0 to 60"
            );
        }
        assert!(kb.pauses.is_empty() && kb.erased.is_empty() && kb.config_writes == 0);
    });
    desk.clean();
}

#[test]
fn a_read_stops_at_the_first_missing_or_wrong_reply() {
    let desk = Desk::new(MockKeyboard::new().fault(7, Fault::NoReply));
    desk.run(|link, _| {
        assert!(matches!(link.read_config(), Err(UsbError::NoReply { .. })));
        assert!(link.is_stopped());
        assert_eq!(link.read_config(), Err(UsbError::Stopped));
        assert_eq!(link.read_device_block(), Err(UsbError::Stopped));
    });
    assert_eq!(desk.written(), 8, "nothing after the unanswered request");

    // A reply to some other command.
    let desk = Desk::new(
        MockKeyboard::new().fault(2, Fault::Garbage(vec![0x04, 0x11, 0x00, 0x03, 0, 0, 0, 0])),
    );
    desk.run(|link, _| assert!(matches!(link.read_config(), Err(UsbError::BadReply { .. }))));
    assert_eq!(desk.written(), 3);

    let desk = Desk::new(MockKeyboard::new().fault(0, Fault::WriteError));
    desk.run(|link, _| assert!(matches!(link.read_config(), Err(UsbError::Io(_)))));
    assert_eq!(desk.written(), 1);

    // A device block without its signature is not a GMK87 answering.
    let desk = Desk::new(MockKeyboard::new());
    desk.kb.with(|kb| kb.device_block[0] = 0);
    assert!(matches!(
        desk.run(|link, _| read_info(link)),
        Err(UsbError::Mismatch { .. })
    ));
    assert_eq!(desk.written(), 16, "the settings are not read after that");
}

// ---------------------------------------------------------------- settings

#[test]
fn a_settings_write_backs_up_writes_fifty_bytes_and_reads_back() {
    for record in [after_write(), before_write()] {
        let desk = Desk::new(MockKeyboard::new().with_record(record));
        let done = desk
            .run(|link, hooks| write_config(link, hooks, &|r| r.set_backlight_brightness(3)))
            .unwrap();
        assert_eq!(
            desk.commands(),
            seq(&[&reads(), &[0x01, 0x06, 0x02], &reads()])
        );
        assert_eq!(done.packets, 35);
        assert!(!done.cancelled && done.erase_reply.is_none() && done.warning.is_none());
        desk.kb.with(|kb| {
            assert_eq!(kb.written[17][4], 50, "always 50 bytes");
            assert_eq!(kb.record[2], 3, "the change");
            assert_eq!(
                kb.record[48..50],
                record.bytes()[48..50],
                "bytes 48-49 go back as they were read"
            );
            assert_eq!(
                kb.record[50..],
                [0xFF; 14],
                "and the rest of a new record stays erased"
            );
            assert_eq!(
                kb.clock_sets,
                vec![NOW.to_bytes()],
                "the clock is set to the time now"
            );
            assert_eq!(kb.config_writes, 1);
            assert_eq!(kb.pauses, vec![FINISH_PAUSE, CONFIG_PAUSE]);
            assert_eq!(done.config, Some(kb.config()));
        });
        assert_eq!(
            *desk.backups.borrow(),
            vec![(record, 16)],
            "saved after the read, before anything is written"
        );
        desk.clean();
    }
}

#[test]
fn an_empty_edit_is_a_time_sync() {
    let desk = Desk::new(MockKeyboard::new().with_record(after_write()));
    desk.run(|link, hooks| write_config(link, hooks, &|_| {}))
        .unwrap();
    let now = desk.kb.with(|kb| kb.config());
    assert_eq!(now.time(), Some(NOW));
    assert!(now.same_settings(after_write().bytes()));
}

#[test]
fn a_settings_write_is_refused_or_stopped_before_it_can_do_harm() {
    let wrote = |desk: &Desk| desk.commands().contains(&0x06);

    let desk = Desk::new(MockKeyboard::new().with_record(ConfigRecord::from_bytes([0xFF; 64])));
    let f = desk
        .run(|link, hooks| write_config(link, hooks, &|_| {}))
        .unwrap_err();
    assert_eq!(
        (f.error.clone(), f.stage),
        (UsbError::BlankConfig, Stage::ReadConfig)
    );
    assert!(!wrote(&desk) && desk.backups.borrow().is_empty());

    let mut desk = Desk::new(MockKeyboard::new());
    desk.backup_fails = true;
    let f = desk
        .run(|link, hooks| write_config(link, hooks, &|_| {}))
        .unwrap_err();
    assert!(
        matches!(f.error, UsbError::Backup(_)) && f.stage == Stage::Backup && !f.config_changed
    );
    assert!(!wrote(&desk));

    // The keyboard acknowledges the write and keeps its old record.
    let desk = Desk::new(MockKeyboard::new().fault(17, Fault::IgnoreConfigWrite));
    let f = desk
        .run(|link, hooks| write_config(link, hooks, &|r| r.set_backlight_speed(4)))
        .unwrap_err();
    assert!(matches!(f.error, UsbError::Mismatch { .. }) && f.stage == Stage::VerifyConfig);
    assert!(f.config_changed && f.backup == Some(MockKeyboard::new().config()));

    let desk = Desk::new(MockKeyboard::new().fault(17, Fault::NoReply));
    let f = desk
        .run(|link, hooks| write_config(link, hooks, &|_| {}))
        .unwrap_err();
    assert!(
        matches!(f.error, UsbError::NoReply { .. })
            && f.stage == Stage::WriteConfig
            && f.config_changed
    );
    assert_eq!(
        desk.commands().last(),
        Some(&0x06),
        "no 0x02 after an unanswered request"
    );
    assert_eq!((desk.written(), f.packets_acknowledged), (18, 17));

    // The frame counts say what is in the flash: a settings edit can't change them.
    let desk = Desk::new(MockKeyboard::new());
    let f = desk
        .run(|link, hooks| write_config(link, hooks, &|r| r.set_slot_frames(10, 17)))
        .unwrap_err();
    assert!(matches!(f.error, UsbError::Invalid(_)) && f.stage == Stage::Preflight);
    assert!(!wrote(&desk) && desk.backups.borrow().is_empty());

    let mut empty = MockKeyboard::new().config();
    empty.set_slot_frames(0, 17);
    let desk = Desk::new(MockKeyboard::new().with_record(empty));
    let f = desk
        .run(|link, hooks| write_config(link, hooks, &|r| r.set_display_mode(DisplayMode::Slot0)))
        .unwrap_err();
    assert!(matches!(f.error, UsbError::Invalid(_)));
    assert!(!wrote(&desk));
    desk.run(|link, hooks| write_config(link, hooks, &|r| r.set_display_mode(DisplayMode::Slot1)))
        .unwrap();
    assert_eq!(desk.kb.with(|kb| kb.record[33]), 2);
}

#[test]
fn a_restore_takes_the_backups_settings_and_the_keyboards_own_tail() {
    let mut now = after_write();
    now.set_slot_frames(0, 0);
    now.set_indicator_mode(IndicatorMode::Off);
    let desk = Desk::new(MockKeyboard::new().with_record(now));
    // The backup is from before the keyboard's tail was repaired: FF FF in bytes 48-49.
    let done = desk
        .run(|link, hooks| restore_config(link, hooks, &before_write()))
        .unwrap();
    assert_eq!(
        desk.commands(),
        seq(&[&reads(), &[0x01, 0x06, 0x02], &reads()])
    );
    let back = done.config.unwrap();
    assert_eq!(back.bytes()[..35], before_write().bytes()[..35]);
    assert_eq!(back.slot_frames(), (73, 17));
    assert_eq!(back.time(), Some(NOW), "not the time in the backup");
    assert_eq!(
        back.tail(),
        [0x00, 0x0B],
        "as the keyboard has them, not from the file"
    );
    assert_eq!(
        *desk.backups.borrow(),
        vec![(now, 16)],
        "what was there is backed up first"
    );

    let desk = Desk::new(MockKeyboard::new());
    let f = desk
        .run(|link, hooks| restore_config(link, hooks, &ConfigRecord::from_bytes([0xFF; 64])))
        .unwrap_err();
    assert!(matches!(f.error, UsbError::Invalid(_)));
    assert_eq!(desk.written(), 0);
}

// ------------------------------------------------------------------- clock

/// A keyboard whose clock blocks hold old data, so a missing erase shows.
fn worn() -> MockKeyboard {
    let mut kb = MockKeyboard::new();
    kb.flash[..0x4_0000].fill(0x00);
    kb.flash[0x4_0000..].fill(0xA5);
    kb
}

#[test]
fn the_data_is_cut_into_56_byte_chunks() {
    let frame = Frame::solid(0x1234).to_bytes();
    let parts: Vec<_> = chunks(0, &frame).collect();
    assert_eq!(parts.len(), 1158);
    assert_eq!(
        parts.last().map(|(pos, c)| (*pos, c.len())),
        Some((64792, 8))
    );
    let clock: Vec<_> = chunks(0, &DEFAULT_BLOB[..CLOCK_SEND_LEN]).collect();
    assert_eq!(clock.len(), 3551);
    assert!(clock.iter().all(|(_, c)| c.len() == 56));
    assert_eq!(clock.last().map(|(pos, _)| *pos), Some(0x030890));
    assert_eq!(
        chunks(0x2_0000, &frame).nth(1).map(|(pos, _)| pos),
        Some(0x2_0038)
    );
}

#[test]
fn replacing_the_clock_artwork_erases_once_and_writes_it_all() {
    let desk = Desk::new(worn());
    let art = Artwork::default_artwork();
    let done = desk
        .run(|link, hooks| replace_clock_artwork(link, hooks, &art, ok()))
        .unwrap();
    assert_eq!(
        desk.commands(),
        seq(&[&reads(), &vec![0x24; 3551], &[0x02]]),
        "3,552 + 16 reports"
    );
    assert!(done.erase_reply.is_some() && !done.cancelled && done.config.is_none());
    assert_eq!(done.packets, 3568);
    desk.kb.with(|kb| {
        assert_eq!(kb.erased, vec![0, 1, 2, 3]);
        assert!(kb.flash[..CLOCK_SEND_LEN] == DEFAULT_BLOB[..CLOCK_SEND_LEN]);
        assert!(
            kb.flash[CLOCK_SEND_LEN..0x4_0000]
                .iter()
                .all(|&b| b == 0xFF),
            "the padding stays erased"
        );
        assert!(
            kb.flash[0x4_0000..].iter().all(|&b| b == 0xA5),
            "nothing past block 3 is touched"
        );
        let erasing = kb
            .written
            .iter()
            .filter(|r| r[3] == 0x24 && r[5..8] == [0, 0, 0])
            .count();
        assert_eq!(erasing, 1, "one position-0 packet");
        assert!(!kb.frozen, "the session was ended");
        assert_eq!(kb.pauses, vec![FINISH_PAUSE]);
        assert_eq!(
            kb.config_writes, 0,
            "the settings and the clock's time are not touched"
        );
    });
    let progress = desk.progress.borrow();
    assert_eq!(progress[0], Progress::Stage(Stage::Preflight));
    assert!(matches!(progress[1], Progress::Erasing { blocks: 4, .. }));
    assert!(progress.contains(&Progress::Data {
        done: CLOCK_SEND_LEN as u64,
        total: CLOCK_SEND_LEN as u64
    }));
    desk.clean();
}

#[test]
fn a_clock_upload_that_loses_the_keyboard_sends_nothing_more() {
    let art = Artwork::default_artwork();
    let desk = Desk::new(worn().fault(16, Fault::NoReply));
    let f = desk
        .run(|link, hooks| replace_clock_artwork(link, hooks, &art, ok()))
        .unwrap_err();
    assert!(matches!(f.error, UsbError::NoReply { .. }) && f.stage == Stage::Erase);
    assert!(f.screen_frozen && f.incomplete == Some(Region::Clock) && !f.config_changed);
    assert_eq!(desk.written(), 17);
    assert!(
        f.recovery().contains("unplug") && f.recovery().contains("clock artwork"),
        "{}",
        f.recovery()
    );

    let desk = Desk::new(worn().fault(500, Fault::NoReply));
    let f = desk
        .run(|link, hooks| replace_clock_artwork(link, hooks, &art, ok()))
        .unwrap_err();
    assert!(f.stage == Stage::Data && f.screen_frozen && f.incomplete == Some(Region::Clock));
    assert_eq!(desk.written(), 501);
    assert!(
        !desk.commands().contains(&0x02),
        "not even the closing packet"
    );

    let desk = Desk::new(worn().fault(600, Fault::Status(0xFF)));
    let f = desk
        .run(|link, hooks| replace_clock_artwork(link, hooks, &art, ok()))
        .unwrap_err();
    assert!(matches!(f.error, UsbError::Rejected { status: 0xFF, .. }));
    assert_eq!(desk.written(), 601);

    // The keyboard doesn't answer the harmless read: nothing is erased.
    let desk = Desk::new(worn().fault(3, Fault::NoReply));
    let f = desk
        .run(|link, hooks| replace_clock_artwork(link, hooks, &art, ok()))
        .unwrap_err();
    assert!(f.stage == Stage::Preflight && !f.screen_frozen && f.incomplete.is_none());
    assert!(desk.kb.with(|kb| kb.erased.is_empty()));
}

#[test]
fn a_cancelled_clock_upload_still_ends_its_session() {
    let mut desk = Desk::new(worn());
    desk.cancel_at = Some(56 * 100);
    let art = Artwork::default_artwork();
    let done = desk
        .run(|link, hooks| replace_clock_artwork(link, hooks, &art, ok()))
        .unwrap();
    assert!(done.cancelled);
    assert_eq!(desk.commands().last(), Some(&0x02));
    desk.kb.with(|kb| {
        assert!(!kb.frozen);
        assert!(
            kb.flash[..56 * 100] == DEFAULT_BLOB[..56 * 100],
            "what was sent is there"
        );
        assert!(
            kb.flash[0x3_0000..0x4_0000].iter().all(|&b| b == 0xFF),
            "the rest is erased and not written"
        );
        assert!(kb.written.len() < 1000);
    });
    desk.clean();
}

// ----------------------------------------------------------------- startup

/// 34 frames that differ from each other; frame 5 is white, which is what erased flash shows.
fn animation() -> Vec<Frame> {
    (0..STARTUP_FRAMES as u16)
        .map(|k| {
            if k == 5 {
                Frame::solid(0xFFFF)
            } else {
                Frame::solid(0x0103 * (k + 1))
            }
        })
        .collect()
}

/// A keyboard with the factory counts (73 + 17), old data in the startup blocks and images in
/// every slot block.
fn loaded() -> MockKeyboard {
    let mut kb = MockKeyboard::new();
    kb.flash[0x4_0000..0x26_0000].fill(0x00);
    kb.flash[0x26_0000..].fill(0x5A);
    kb
}

#[test]
fn replacing_the_startup_animation_keeps_the_slot_images() {
    let desk = Desk::new(loaded());
    let frames = animation();
    let orig = MockKeyboard::new().config();
    let done = desk
        .run(|link, hooks| replace_startup_animation(link, hooks, &frames, ok()))
        .unwrap();
    assert!(!done.cancelled && done.warning.is_none() && done.erase_reply.is_some());
    desk.kb.with(|kb| {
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
            let block = kb.block(4 + k);
            assert!(block[..FRAME_BYTES] == frame.to_bytes()[..], "frame {k}");
            assert!(block[FRAME_BYTES..].iter().all(|&b| b == 0xFF));
        }
        assert_eq!(kb.config_writes, 2, "counts to zero, then back");
        assert!(
            kb.config().same_settings(orig.bytes()),
            "the settings are as they were"
        );
        assert_eq!(kb.config().slot_frames(), (73, 17));
        assert_eq!(kb.config().time(), Some(NOW));
        assert_eq!(done.config, Some(kb.config()));
        assert!(!kb.frozen);

        // One erasing packet, sent right after a read that showed both counts at 0.
        let erasing: Vec<usize> = (0..kb.written.len())
            .filter(|&i| kb.written[i][3] == 0x22 && kb.written[i][5..8] == [0, 0, 0])
            .collect();
        assert_eq!(erasing, vec![35]);
        assert!(kb.written[19..35].iter().all(|r| r[3] == 0x05));
        // The white frame was not sent: 33 frames of 1,158 chunks, one of them the erase packet.
        let data = kb.written.iter().filter(|r| r[3] == 0x22).count();
        assert_eq!(data, 33 * 1158);
        let tail = &kb.commands()[kb.written.len() - 20..];
        assert_eq!(tail, seq(&[&[0x02, 0x01, 0x06, 0x02], &reads()]));
    });
    assert_eq!(*desk.backups.borrow(), vec![(orig, 16)]);
    desk.clean();
}

#[test]
fn the_startup_erase_is_not_sent_unless_the_counts_read_zero() {
    let frames = animation();
    let run = |kb: MockKeyboard| {
        let desk = Desk::new(kb);
        let f = desk
            .run(|link, hooks| replace_startup_animation(link, hooks, &frames, ok()))
            .unwrap_err();
        (desk, f)
    };

    // The keyboard acknowledges the zeroing write and keeps its counts.
    let (desk, f) = run(loaded().fault(17, Fault::IgnoreConfigWrite));
    assert!(matches!(f.error, UsbError::Mismatch { .. }) && f.stage == Stage::VerifyConfig);
    assert!(!f.screen_frozen && f.incomplete.is_none());
    desk.kb
        .with(|kb| assert!(kb.erased.is_empty() && !kb.commands().contains(&0x22)));

    // A key on the keyboard changes the record between the write and the read-back.
    let (desk, f) = run(loaded().fault(18, Fault::KeyPress(2, 4)));
    assert!(
        matches!(f.error, UsbError::Mismatch { .. })
            && f.stage == Stage::VerifyConfig
            && f.config_changed
    );
    assert_eq!(f.backup, Some(MockKeyboard::new().config()));
    desk.kb
        .with(|kb| assert!(kb.erased.is_empty() && !kb.commands().contains(&0x22)));

    // The read-back itself goes unanswered.
    let (desk, f) = run(loaded().fault(25, Fault::NoReply));
    assert!(f.stage == Stage::VerifyConfig && f.config_changed && !f.screen_frozen);
    assert_eq!(desk.written(), 26);

    // Wrong input is refused before anything is sent.
    let desk = Desk::new(loaded());
    let f = desk
        .run(|link, hooks| replace_startup_animation(link, hooks, &frames[..33], ok()))
        .unwrap_err();
    assert!(matches!(f.error, UsbError::Invalid(_)) && f.stage == Stage::Preflight);
    assert_eq!(desk.written(), 0);
}

#[test]
fn a_startup_upload_that_loses_the_keyboard_says_what_it_left() {
    let frames = animation();
    let orig = MockKeyboard::new().config();

    let desk = Desk::new(loaded().fault(35, Fault::NoReply));
    let f = desk
        .run(|link, hooks| replace_startup_animation(link, hooks, &frames, ok()))
        .unwrap_err();
    assert!(matches!(f.error, UsbError::NoReply { .. }) && f.stage == Stage::Erase);
    assert!(f.config_changed && f.screen_frozen && f.incomplete == Some(Region::Startup));
    assert_eq!(f.backup, Some(orig));
    assert_eq!(desk.written(), 36);
    let advice = f.recovery();
    assert!(
        advice.contains("restore") && advice.contains("After restoring the settings"),
        "{advice}"
    );

    let desk = Desk::new(loaded().fault(2000, Fault::NoReply));
    let f = desk
        .run(|link, hooks| replace_startup_animation(link, hooks, &frames, ok()))
        .unwrap_err();
    assert!(
        f.stage == Stage::Data
            && f.config_changed
            && f.screen_frozen
            && f.incomplete == Some(Region::Startup)
    );
    desk.kb.with(|kb| {
        assert_eq!(kb.written.len(), 2001);
        assert_eq!(
            kb.config_writes, 1,
            "the counts stay at zero: no write after the failure"
        );
        assert_eq!(
            kb.commands().iter().filter(|&&c| c == 0x02).count(),
            1,
            "only the one that ended the config write"
        );
        assert!(kb.flash[0x26_0000..].iter().all(|&b| b == 0x5A));
    });

    // The last settings write is acknowledged and ignored: the animation is complete, the
    // counts are still zero.
    let last_write = {
        let desk = Desk::new(loaded());
        desk.run(|link, hooks| replace_startup_animation(link, hooks, &frames, ok()))
            .unwrap();
        desk.commands().iter().rposition(|&c| c == 0x06).unwrap()
    };
    let desk = Desk::new(loaded().fault(last_write, Fault::IgnoreConfigWrite));
    let f = desk
        .run(|link, hooks| replace_startup_animation(link, hooks, &frames, ok()))
        .unwrap_err();
    assert!(
        f.stage == Stage::RestoreConfig
            && f.config_changed
            && !f.screen_frozen
            && f.incomplete.is_none()
    );
    assert_eq!(f.backup, Some(orig));
    assert_eq!(desk.kb.with(|kb| kb.config().slot_frames()), (0, 0));
}

#[test]
fn a_cancelled_startup_upload_ends_its_session_and_restores_the_counts() {
    let mut desk = Desk::new(loaded());
    desk.cancel_at = Some(3 * FRAME_BYTES as u64);
    let frames = animation();
    let done = desk
        .run(|link, hooks| replace_startup_animation(link, hooks, &frames, ok()))
        .unwrap();
    assert!(done.cancelled);
    desk.kb.with(|kb| {
        assert!(!kb.frozen);
        assert_eq!(kb.config().slot_frames(), (73, 17));
        assert_eq!(kb.config_writes, 2);
        assert!(kb.block(4)[..FRAME_BYTES] == frames[0].to_bytes()[..]);
        assert!(
            kb.block(30).iter().all(|&b| b == 0xFF),
            "erased and not reached"
        );
        assert!(kb.flash[0x26_0000..].iter().all(|&b| b == 0x5A));
    });
    desk.clean();
}

#[test]
fn with_empty_slots_the_startup_upload_writes_no_settings() {
    let mut record = MockKeyboard::new().config();
    record.set_slot_frames(0, 0);
    let desk = Desk::new(loaded().with_record(record));
    let done = desk
        .run(|link, hooks| replace_startup_animation(link, hooks, &animation(), ok()))
        .unwrap();
    assert_eq!(done.config, None);
    desk.kb.with(|kb| {
        assert_eq!(kb.config_writes, 0);
        assert_eq!(kb.erased, (4..=37).collect::<Vec<u8>>());
        assert_eq!(kb.commands()[..33], seq(&[&reads(), &reads(), &[0x22]]));
        assert!(kb.clock_sets.is_empty());
    });
    assert_eq!(
        desk.backups.borrow().len(),
        1,
        "the record is saved all the same"
    );
    desk.clean();
}

// ------------------------------------------------------------------- slots

fn images(count: usize, tint: u16) -> Vec<Frame> {
    (0..count as u16).map(|i| Frame::solid(tint + i)).collect()
}

#[test]
fn a_slot_upload_sets_the_counts_erases_and_places_slot_1_after_slot_0() {
    let desk = Desk::new(loaded());
    let (slot0, slot1) = (images(2, 0x1000), images(3, 0x2000));
    let upload = SlotUpload {
        slot0: &slot0,
        slot1: &slot1,
        show: DisplayMode::Slot1,
        interval_ms: 250,
    };
    let done = desk
        .run(|link, hooks| upload_slot_images(link, hooks, &upload, ok()))
        .unwrap();
    assert_eq!(
        desk.commands(),
        seq(&[
            &reads(),
            &[0x01, 0x06, 0x02],
            &reads(),
            &[0x23, 0x01],
            &vec![0x21; 5 * 1158],
            &[0x02]
        ])
    );
    assert!(done.erase_reply.is_some() && !done.cancelled);
    desk.kb.with(|kb| {
        assert_eq!(kb.erased, vec![38, 39, 40, 41, 42]);
        for (i, frame) in slot0.iter().chain(&slot1).enumerate() {
            assert!(
                kb.block(38 + i)[..FRAME_BYTES] == frame.to_bytes()[..],
                "frame {i}"
            );
        }
        assert!(
            kb.flash[0x28_0000..0x28_0000 + 4] == slot1[0].to_bytes()[..4],
            "slot 1 starts where slot 0 ends"
        );
        assert!(
            kb.block(43).iter().all(|&b| b == 0x5A),
            "blocks past the new counts are left alone"
        );
        assert!(
            kb.flash[0x4_0000..0x26_0000].iter().all(|&b| b == 0x00),
            "and so is the startup animation"
        );
        let record = kb.config();
        assert_eq!(record.display_mode(), Some(DisplayMode::Slot1));
        assert_eq!(
            (record.slot_frames(), record.frame_interval_ms()),
            ((2, 3), 250)
        );
        assert_eq!(done.config, Some(record));
        assert_eq!(
            kb.pauses,
            vec![FINISH_PAUSE, CONFIG_PAUSE, FIRST_SLOT_PAUSE, FINISH_PAUSE]
        );
        assert!(!kb.frozen);
    });
    desk.clean();
}

#[test]
fn a_slot_upload_checks_its_input_and_survives_a_frozen_screen() {
    let none: Vec<Frame> = Vec::new();
    let refuse = |slot0: &[Frame], slot1: &[Frame], show| {
        let desk = Desk::new(loaded());
        let upload = SlotUpload {
            slot0,
            slot1,
            show,
            interval_ms: 100,
        };
        let f = desk
            .run(|link, hooks| upload_slot_images(link, hooks, &upload, ok()))
            .unwrap_err();
        assert!(
            matches!(f.error, UsbError::Invalid(_)) && f.stage == Stage::Preflight,
            "{f}"
        );
        assert_eq!(desk.written(), 0);
    };
    refuse(&images(46, 0), &images(45, 0), DisplayMode::Clock);
    refuse(&images(1, 0), &none, DisplayMode::Slot1);
    refuse(&none, &images(1, 0), DisplayMode::Slot0);

    // A session someone left open: the 0x02 of the settings write clears the freeze flag, or
    // the erase would do nothing and the new images would be written over the old.
    let desk = Desk::new(loaded());
    desk.kb.with(|kb| kb.frozen = true);
    let (slot0, slot1) = (images(1, 0x1000), images(1, 0x2000));
    let upload = SlotUpload {
        slot0: &slot0,
        slot1: &slot1,
        show: DisplayMode::Slot0,
        interval_ms: 100,
    };
    desk.run(|link, hooks| upload_slot_images(link, hooks, &upload, ok()))
        .unwrap();
    desk.kb.with(|kb| {
        assert_eq!(kb.erased, vec![38, 39]);
        assert!(kb.block(39)[..FRAME_BYTES] == slot1[0].to_bytes()[..]);
    });

    let desk = Desk::new(loaded().fault(35, Fault::NoReply));
    let f = desk
        .run(|link, hooks| upload_slot_images(link, hooks, &upload, ok()))
        .unwrap_err();
    assert!(
        f.stage == Stage::Erase
            && f.screen_frozen
            && f.config_changed
            && f.incomplete == Some(Region::Slots)
    );
    assert_eq!(desk.written(), 36);

    // Clearing both slots is a settings write and nothing else.
    let desk = Desk::new(loaded());
    let upload = SlotUpload {
        slot0: &none,
        slot1: &none,
        show: DisplayMode::Clock,
        interval_ms: 100,
    };
    desk.run(|link, hooks| upload_slot_images(link, hooks, &upload, ok()))
        .unwrap();
    assert_eq!(
        desk.commands(),
        seq(&[&reads(), &[0x01, 0x06, 0x02], &reads()])
    );
    desk.kb.with(|kb| {
        assert_eq!(kb.config().slot_frames(), (0, 0));
        assert!(kb.erased.is_empty() && kb.flash[0x26_0000..].iter().all(|&b| b == 0x5A));
    });
}

#[test]
fn slot_0_alone_is_replaced_with_slot_1_counted_out_meanwhile() {
    // The factory counts, the screen on slot 1, and a session someone left open.
    let mut kb = loaded();
    kb.record[33] = 2;
    kb.ram[33] = 2;
    kb.frozen = true;
    let desk = Desk::new(kb);
    let orig = desk.kb.with(|kb| kb.config());
    let frames = images(73, 0x1000);
    let upload = Slot0Upload {
        frames: &frames,
        show: DisplayMode::Slot1,
        interval_ms: 250,
    };
    let done = desk
        .run(|link, hooks| replace_slot0_images(link, hooks, &upload, ok()))
        .unwrap();
    assert_eq!(
        desk.commands(),
        seq(&[
            &reads(),
            &[0x01, 0x06, 0x02],
            &reads(),
            &[0x23, 0x01],
            &vec![0x21; 73 * 1158],
            &[0x02, 0x01, 0x06, 0x02],
            &reads()
        ])
    );
    assert!(done.erase_reply.is_some() && !done.cancelled && done.warning.is_none());
    desk.kb.with(|kb| {
        assert_eq!(
            kb.erased,
            (38..38 + 73).collect::<Vec<u8>>(),
            "slot 0's blocks and no others"
        );
        assert!(
            kb.flash[0x26_0000 + 73 * 0x1_0000..]
                .iter()
                .all(|&b| b == 0x5A),
            "slot 1 is intact"
        );
        assert!(
            kb.flash[0x4_0000..0x26_0000].iter().all(|&b| b == 0x00),
            "and so is the startup animation"
        );
        for (i, frame) in frames.iter().enumerate() {
            assert!(
                kb.block(38 + i)[..FRAME_BYTES] == frame.to_bytes()[..],
                "frame {i}"
            );
        }
        // For the erase the record counted no frame in slot 1 and kept the screen off it.
        let hidden = &kb.written[17];
        assert_eq!(
            (hidden[3], hidden[8 + 33], hidden[8 + 34], hidden[8 + 46]),
            (0x06, 0, 73, 0)
        );
        let record = kb.config();
        assert_eq!(
            (record.slot_frames(), record.frame_interval_ms()),
            ((73, 17), 250),
            "the count is back"
        );
        assert_eq!(record.display_mode(), Some(DisplayMode::Slot1));
        assert_eq!((record.time(), done.config), (Some(NOW), Some(record)));
        assert_eq!(kb.config_writes, 2);
        assert!(!kb.frozen && kb.violations.is_empty());
    });
    assert_eq!(*desk.backups.borrow(), vec![(orig, 16)]);
    desk.clean();

    // With nothing in slot 1 there is no count to hide: one settings write.
    let mut kb = loaded();
    (kb.record[34], kb.record[46], kb.ram[34], kb.ram[46]) = (2, 0, 2, 0);
    let desk = Desk::new(kb);
    let frames = images(2, 0x3000);
    let upload = Slot0Upload {
        frames: &frames,
        show: DisplayMode::Slot0,
        interval_ms: 100,
    };
    desk.run(|link, hooks| replace_slot0_images(link, hooks, &upload, ok()))
        .unwrap();
    desk.kb.with(|kb| {
        assert_eq!((kb.erased.clone(), kb.config_writes), (vec![38, 39], 1));
        assert_eq!(*kb.commands().last().unwrap(), 0x02);
        assert_eq!(kb.config().display_mode(), Some(DisplayMode::Slot0));
    });
}

#[test]
fn slot_0_alone_is_refused_at_another_length_and_says_what_a_failure_left() {
    let refuse = |count: usize, show| {
        let desk = Desk::new(loaded());
        let frames = images(count, 0);
        let upload = Slot0Upload {
            frames: &frames,
            show,
            interval_ms: 100,
        };
        let f = desk
            .run(|link, hooks| replace_slot0_images(link, hooks, &upload, ok()))
            .unwrap_err();
        assert!(
            matches!(f.error, UsbError::Invalid(_))
                && f.stage == Stage::Preflight
                && !f.config_changed,
            "{f}"
        );
        desk.kb.with(|kb| {
            assert!(kb.config_writes == 0 && kb.erased.is_empty() && !kb.commands().contains(&0x23))
        });
        assert!(desk.backups.borrow().is_empty());
        desk.written()
    };
    assert_eq!(refuse(0, DisplayMode::Clock), 0);
    assert_eq!(
        refuse(72, DisplayMode::Clock),
        16,
        "one frame fewer would move slot 1"
    );
    assert_eq!(refuse(74, DisplayMode::Clock), 16);

    let frames = images(73, 0x1000);
    let upload = Slot0Upload {
        frames: &frames,
        show: DisplayMode::Clock,
        interval_ms: 100,
    };
    let orig = MockKeyboard::new().config();

    // The keyboard acknowledges the write that hides slot 1 and keeps its count: no erase.
    let desk = Desk::new(loaded().fault(17, Fault::IgnoreConfigWrite));
    let f = desk
        .run(|link, hooks| replace_slot0_images(link, hooks, &upload, ok()))
        .unwrap_err();
    assert!(
        matches!(f.error, UsbError::Mismatch { .. })
            && f.stage == Stage::VerifyConfig
            && f.incomplete.is_none()
    );
    desk.kb
        .with(|kb| assert!(kb.erased.is_empty() && !kb.commands().contains(&0x23)));

    // The erase is carried out and never answered.
    let desk = Desk::new(loaded().fault(35, Fault::NoReply));
    let f = desk
        .run(|link, hooks| replace_slot0_images(link, hooks, &upload, ok()))
        .unwrap_err();
    assert!(
        f.stage == Stage::Erase
            && f.screen_frozen
            && f.config_changed
            && f.incomplete == Some(Region::Slot0)
    );
    assert_eq!((f.backup, desk.written()), (Some(orig), 36));
    let advice = f.recovery();
    assert!(
        advice.contains("restore")
            && advice.contains("After restoring the settings")
            && advice.contains("first image slot"),
        "{advice}"
    );
    desk.kb.with(|kb| {
        assert_eq!(
            kb.config().slot_frames(),
            (73, 0),
            "slot 1 stays counted out until the settings are restored"
        );
        assert!(
            kb.flash[0x26_0000 + 73 * 0x1_0000..]
                .iter()
                .all(|&b| b == 0x5A),
            "its images are still there"
        );
    });

    // Cancelled in the data: the session is ended and slot 1 is counted again.
    let mut desk = Desk::new(loaded());
    desk.cancel_at = Some(3 * FRAME_BYTES as u64);
    let done = desk
        .run(|link, hooks| replace_slot0_images(link, hooks, &upload, ok()))
        .unwrap();
    assert!(done.cancelled);
    desk.kb.with(|kb| {
        assert_eq!(kb.config().slot_frames(), (73, 17));
        assert!(kb.commands().iter().filter(|&&c| c == 0x21).count() < 5 * 1158 && !kb.frozen);
        assert!(
            kb.flash[0x26_0000 + 73 * 0x1_0000..]
                .iter()
                .all(|&b| b == 0x5A)
        );
    });

    // The full upload's failure after its erase does not send anyone to the backup: the counts
    // on the keyboard are the new ones.
    let desk = Desk::new(loaded().fault(35, Fault::NoReply));
    let (slot0, slot1) = (images(1, 0), images(1, 0));
    let both = SlotUpload {
        slot0: &slot0,
        slot1: &slot1,
        show: DisplayMode::Clock,
        interval_ms: 100,
    };
    let f = desk
        .run(|link, hooks| upload_slot_images(link, hooks, &both, ok()))
        .unwrap_err();
    assert!(
        f.recovery().contains("not to be restored") && !f.recovery().contains("After restoring"),
        "{}",
        f.recovery()
    );
}

#[test]
fn slot_settings_are_a_settings_write_and_emptying_a_slot_erases_nothing() {
    let run = |settings: SlotSettings| {
        let desk = Desk::new(loaded());
        let result = desk.run(|link, hooks| write_slot_settings(link, hooks, &settings));
        (desk, result)
    };
    let (desk, done) = run(SlotSettings {
        show: DisplayMode::Slot0,
        interval_ms: 40,
        empty: [false, false],
    });
    assert_eq!(
        desk.commands(),
        seq(&[&reads(), &[0x01, 0x06, 0x02], &reads()])
    );
    desk.kb.with(|kb| {
        let record = kb.config();
        assert_eq!(
            (
                record.display_mode(),
                record.frame_interval_ms(),
                record.slot_frames()
            ),
            (Some(DisplayMode::Slot0), 40, (73, 17))
        );
        assert_eq!(done.unwrap().config, Some(record));
        assert!(record.same_settings(&{
            let mut want = MockKeyboard::new().config();
            want.set_display_mode(DisplayMode::Slot0);
            want.set_frame_interval_ms(40);
            want.bytes()[..CONFIG_WRITE_LEN].to_vec()
        }));
    });
    assert_eq!(desk.backups.borrow().len(), 1);

    let (desk, done) = run(SlotSettings {
        show: DisplayMode::Slot0,
        interval_ms: 100,
        empty: [false, true],
    });
    assert!(done.is_ok());
    desk.kb.with(|kb| {
        assert_eq!(kb.config().slot_frames(), (73, 0));
        assert!(
            kb.erased.is_empty() && kb.flash[0x26_0000..].iter().all(|&b| b == 0x5A),
            "the frames stay in the flash"
        );
    });
    let (desk, done) = run(SlotSettings {
        show: DisplayMode::Clock,
        interval_ms: 100,
        empty: [true, true],
    });
    assert!(done.is_ok());
    assert_eq!(desk.kb.with(|kb| kb.config().slot_frames()), (0, 0));

    // Slot 1 would be looked for where slot 0 began; and the screen can't show an empty slot.
    for settings in [
        SlotSettings {
            show: DisplayMode::Clock,
            interval_ms: 100,
            empty: [true, false],
        },
        SlotSettings {
            show: DisplayMode::Slot1,
            interval_ms: 100,
            empty: [false, true],
        },
        SlotSettings {
            show: DisplayMode::Slot0,
            interval_ms: 100,
            empty: [true, true],
        },
    ] {
        let (desk, result) = run(settings);
        let f = result.unwrap_err();
        assert!(
            matches!(f.error, UsbError::Invalid(_)) && f.stage == Stage::Preflight,
            "{f}"
        );
        assert_eq!((desk.written(), desk.backups.borrow().len()), (16, 0));
    }
}

// ---------------------------------------------------------------- property

/// Whatever request goes unanswered, nothing is sent after it, and the startup erase never goes
/// out while the keyboard counts frames in the slots.
#[test]
fn after_any_unanswered_request_nothing_more_is_written() {
    let art = Artwork::default_artwork();
    // Mostly white frames, so the startup run is short enough to repeat many times.
    let frames: Vec<Frame> = (0..STARTUP_FRAMES as u16)
        .map(|k| {
            if k % 11 == 0 {
                Frame::solid(k + 1)
            } else {
                Frame::solid(0xFFFF)
            }
        })
        .collect();
    let (slot0, slot1) = (images(1, 0x1000), images(1, 0x2000));
    let upload = SlotUpload {
        slot0: &slot0,
        slot1: &slot1,
        show: DisplayMode::Slot0,
        interval_ms: 100,
    };
    let first = images(2, 0x3000);
    let alone = Slot0Upload {
        frames: &first,
        show: DisplayMode::Slot1,
        interval_ms: 100,
    };
    let settings = SlotSettings {
        show: DisplayMode::Clock,
        interval_ms: 50,
        empty: [false, true],
    };
    // A keyboard with two frames in slot 0 and one in slot 1, for the upload of slot 0 alone.
    let small = || {
        let mut kb = loaded();
        (kb.record[34], kb.record[46], kb.ram[34], kb.ram[46]) = (2, 1, 2, 1);
        kb
    };
    type Op<'a> = (&'a str, Box<dyn Fn(&Desk) -> Result<Done, Failure> + 'a>);
    let ops: Vec<Op> = vec![
        (
            "slot 0",
            Box::new(|d: &Desk| {
                d.run(|link, hooks| replace_slot0_images(link, hooks, &alone, ok()))
            }),
        ),
        (
            "slot settings",
            Box::new(|d: &Desk| d.run(|link, hooks| write_slot_settings(link, hooks, &settings))),
        ),
        (
            "settings",
            Box::new(|d: &Desk| {
                d.run(|link, hooks| write_config(link, hooks, &|r| r.set_backlight_speed(1)))
            }),
        ),
        (
            "restore",
            Box::new(|d: &Desk| d.run(|link, hooks| restore_config(link, hooks, &after_write()))),
        ),
        (
            "clock",
            Box::new(|d: &Desk| {
                d.run(|link, hooks| replace_clock_artwork(link, hooks, &art, ok()))
            }),
        ),
        (
            "startup",
            Box::new(|d: &Desk| {
                d.run(|link, hooks| replace_startup_animation(link, hooks, &frames, ok()))
            }),
        ),
        (
            "slots",
            Box::new(|d: &Desk| {
                d.run(|link, hooks| upload_slot_images(link, hooks, &upload, ok()))
            }),
        ),
    ];
    let mut seed = 0x2545_F491u32;
    let mut next = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % below
    };
    for (name, op) in &ops {
        let keyboard = || if *name == "slot 0" { small() } else { loaded() };
        let whole = Desk::new(keyboard());
        op(&whole).unwrap_or_else(|f| panic!("{name}: {f}"));
        whole.clean();
        let reports = whole.written();
        // The first and last reports, and a spread in between.
        let mut indices = vec![0, 15, 16, 17, 18, 19, 34, 35, 36, reports - 2, reports - 1];
        indices.extend((0..14).map(|_| next(reports)));
        for index in indices.into_iter().filter(|&i| i < reports) {
            let desk = Desk::new(keyboard().fault(index, Fault::NoReply));
            let f = op(&desk).expect_err(name);
            assert!(
                matches!(f.error, UsbError::NoReply { .. }),
                "{name} at {index}: {f}"
            );
            assert_eq!(
                desk.written(),
                index + 1,
                "{name}: reports after the unanswered one at {index}"
            );
            assert_eq!(f.packets_acknowledged, index as u64, "{name} at {index}");
            desk.clean();
        }
    }
}

// ------------------------------------------------------------------ worker

mod worker {
    use super::*;
    use crate::usb::worker::{Event, Info, Job, Worker};
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("gmk87-worker-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn spawn(kb: &SharedMock, dir: &std::path::Path) -> (Worker, Arc<AtomicUsize>) {
        let wakes = Arc::new(AtomicUsize::new(0));
        let counter = wakes.clone();
        let wake = Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        (
            Worker::spawn(kb.opener(), wake, dir.to_path_buf(), Box::new(|| NOW)),
            wakes,
        )
    }

    /// Events up to and including the one that ends a job.
    fn until_end(worker: &Worker) -> Vec<Event> {
        let mut events = Vec::new();
        loop {
            let event = worker
                .events
                .recv_timeout(Duration::from_secs(60))
                .expect("the job ends");
            let last = !matches!(event, Event::Progress(_));
            events.push(event);
            if last {
                return events;
            }
        }
    }

    #[test]
    fn jobs_run_in_order_and_report_through_events() {
        let dir = scratch("order");
        let kb = SharedMock::new(MockKeyboard::new());
        let (worker, wakes) = spawn(&kb, &dir);
        assert!(!worker.busy());
        worker.submit(Job::ReadInfo);
        worker.submit(Job::WriteConfig(Box::new(|r| {
            r.set_backlight_brightness(2)
        })));
        worker.submit(Job::ReadInfo);

        let first = until_end(&worker);
        let factory = MockKeyboard::new();
        let info = Info {
            device: DeviceBlock::from_bytes(factory.device_block),
            config: factory.config(),
            usb: None,
        };
        assert_eq!(first, vec![Event::Info(info)]);
        let second = until_end(&worker);
        assert!(
            matches!(second.last(), Some(Event::Done(done)) if done.packets == 35),
            "{second:?}"
        );
        assert!(second.contains(&Event::Progress(Progress::Stage(Stage::WriteConfig))));
        match until_end(&worker).pop() {
            Some(Event::Info(info)) => assert_eq!(
                info.config.backlight_brightness(),
                2,
                "the read after the write"
            ),
            other => panic!("{other:?}"),
        }
        assert!(!worker.busy());
        assert!(
            wakes.load(Ordering::SeqCst) >= 3 + second.len() - 1,
            "a wake for every event"
        );

        // The write's backup is on disk, and nothing is waiting to be restored.
        let saved = backup::load(&dir.join(backup::file_name(NOW))).unwrap();
        assert_eq!(saved, factory.config());
        assert_eq!(backup::pending(&dir), None);
        worker.shutdown();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_keyboard_that_cannot_be_opened_fails_the_job_and_not_the_worker() {
        let dir = scratch("open");
        let tries = Arc::new(AtomicUsize::new(0));
        let counter = tries.clone();
        let kb = SharedMock::new(MockKeyboard::new());
        let opener = kb.opener();
        let open = Box::new(move || {
            if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                Err(UsbError::NotFound)
            } else {
                opener()
            }
        });
        let worker = Worker::spawn(open, Arc::new(|| {}), dir.clone(), Box::new(|| NOW));
        worker.submit(Job::ReadInfo);
        match until_end(&worker).pop() {
            Some(Event::Failed(f)) => {
                assert_eq!(
                    (f.error.clone(), f.stage),
                    (UsbError::NotFound, Stage::Connect)
                );
                assert_eq!(f.recovery(), "");
            }
            other => panic!("{other:?}"),
        }
        worker.submit(Job::ReadInfo);
        assert!(
            matches!(until_end(&worker).pop(), Some(Event::Info(_))),
            "plugged in now"
        );
        assert_eq!(kb.with(|kb| kb.written.len()), 32);
    }

    #[test]
    fn cancel_reaches_the_running_job_and_shutdown_waits_for_its_closing_steps() {
        let dir = scratch("cancel");
        let kb = SharedMock::new(worn());
        // The opener holds the job at its start until the test has asked for the cancel.
        let (entered, has_entered) = mpsc::channel();
        let (go, gate) = mpsc::channel::<()>();
        let opener = kb.opener();
        let open = Box::new(move || {
            entered.send(()).unwrap();
            gate.recv().unwrap();
            opener()
        });
        let worker = Worker::spawn(open, Arc::new(|| {}), dir.clone(), Box::new(|| NOW));
        worker.submit(Job::ReplaceClock(
            Box::new(Artwork::default_artwork()),
            ok(),
        ));
        has_entered.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(worker.busy());
        worker.cancel();
        go.send(()).unwrap();
        // Shutting down returns only when the job has ended its session.
        let events = worker.events.try_iter().count();
        assert_eq!(events, 0, "still at the gate");
        drop(worker);
        kb.with(|kb| {
            assert_eq!(kb.commands().last(), Some(&0x02));
            assert_eq!(kb.erased, vec![0, 1, 2, 3]);
            assert!(!kb.frozen);
            assert_eq!(
                kb.written.len(),
                16 + 1 + 1,
                "the erase packet, then straight to the end"
            );
        });
    }

    #[test]
    fn a_startup_job_that_is_cut_short_leaves_its_backup_waiting_to_be_restored() {
        let dir = scratch("pending");
        let kb = SharedMock::new(loaded().fault(40, Fault::NoReply));
        let (worker, _) = spawn(&kb, &dir);
        worker.submit(Job::ReplaceStartup(animation(), ok()));
        match until_end(&worker).pop() {
            Some(Event::Failed(f)) => assert!(f.config_changed && f.stage == Stage::Data),
            other => panic!("{other:?}"),
        }
        let factory = MockKeyboard::new().config();
        let (file, record) = backup::pending(&dir).expect("a restore is pending");
        assert_eq!(record, factory);
        assert_eq!(kb.with(|kb| kb.config().slot_frames()), (0, 0));

        // Restoring it puts the counts back and clears the mark.
        worker.submit(Job::RestoreConfig(record));
        assert!(matches!(until_end(&worker).pop(), Some(Event::Done(_))));
        assert_eq!(kb.with(|kb| kb.config().slot_frames()), (73, 17));
        assert_eq!(backup::pending(&dir), None);
        assert!(file.exists(), "the backup itself is kept");

        // A run that comes to a good end leaves nothing pending.
        worker.submit(Job::ReplaceStartup(animation(), ok()));
        assert!(matches!(until_end(&worker).pop(), Some(Event::Done(_))));
        assert_eq!(backup::pending(&dir), None);
        drop(worker);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
