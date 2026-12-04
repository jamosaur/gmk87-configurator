//! The update protocol against the mock receiver. The golden bytes are those of
//! `stock-firmware-update.md` section 2.3, and each release's whole stream of reports is
//! compared with the checksum of the same stream built by a separate program.

use super::mock::{MockUpdater, SharedUpdater, UpdateFault};
use super::packet::{Report, status_of};
use super::*;
use crate::usb::link::Confirmed;
use crate::usb::worker::{Event, Job, UpdateEvent, UpdateJob, ViaAccess, Worker};
use crate::usb::{ClockTime, UsbError};
use std::sync::Arc;

fn hexed(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.bytes().filter(u8::is_ascii_hexdigit).collect();
    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn padded(text: &str) -> [u8; REPORT_LEN] {
    let mut report = [0xFF; REPORT_LEN];
    let head = hexed(text);
    report[..head.len()].copy_from_slice(&head);
    report
}

/// Runs a flash and returns its result with every progress report.
fn run(
    kb: &mut MockUpdater,
    release: Release,
) -> (Result<Flashed, UpdateFailure>, Vec<UpdateProgress>) {
    let mut seen = Vec::new();
    let mut progress = |p| seen.push(p);
    let result = flash(
        kb,
        release,
        &mut UpdateHooks {
            progress: &mut progress,
        },
        Confirmed::by_user(),
    );
    (result, seen)
}

/// The reports of a whole update of `release`: Start, the data, End.
fn stream(release: Release) -> Vec<Report> {
    let image = release.image().unwrap();
    let mut all = vec![Report::start()];
    let mut block = 0;
    while block < image.blocks() {
        let (report, count) = Report::data(&image, block);
        all.push(report);
        block += count;
    }
    all.push(Report::end(&image));
    all
}

#[test]
fn the_checksums_are_the_ones_the_keyboard_uses() {
    assert_eq!(crc16(b"123456789"), 0x4B37);
    // CRC-32 without the final inversion.
    assert_eq!(crc32(b"123456789"), 0x340B_C6D9);
}

#[test]
fn the_three_images_are_the_vendors() {
    for (release, size, blocks, reports) in [
        (Release::V0112, 0x22014, 8706, 2902),
        (Release::V0111, 0x22254, 8742, 2914),
        (Release::V0104, 0x20534, 8276, 2759),
    ] {
        let image = release.image().unwrap_or_else(|e| panic!("{release}: {e}"));
        assert_eq!(image.bytes().len(), size, "{release}");
        assert_eq!(image.crc(), release.crc(), "{release}");
        assert_eq!(
            (image.blocks(), image.data_reports()),
            (blocks, reports),
            "{release}"
        );
        assert_eq!(Release::from_crc(image.crc()), Some(release));
        assert_eq!(Release::from_bcd(release.bcd()), Some(release));
        // The image's USB device descriptor (2.00, EP0 of 8 bytes, 320F:5055) carries the
        // version the keyboard will be listed with.
        let head = hexed("12 01 00 02 00 00 00 08 0F 32 55 50");
        let at: Vec<usize> = image
            .bytes()
            .windows(head.len())
            .enumerate()
            .filter(|(_, w)| *w == head)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(at.len(), 1, "{release}: one device descriptor");
        let bcd = u16::from_le_bytes([image.bytes()[at[0] + 12], image.bytes()[at[0] + 13]]);
        assert_eq!(bcd, release.bcd(), "{release}");
        // Bytes 2 to 5, which the version request returns, are zero in every build.
        assert_eq!(image.bytes()[2..6], [0; 4]);
    }
    assert_eq!(Release::from_crc(0x1234_5678), None);
    assert_eq!(Release::from_bcd(0x0105), None);
}

#[test]
fn an_image_the_keyboard_would_refuse_is_refused_here() {
    let good = Release::V0112.bytes().to_vec();
    assert!(Image::check(&good).is_ok());

    let mut flipped = good.clone();
    flipped[0x1000] ^= 1;
    assert!(Image::check(&flipped).unwrap_err().contains("checksum"));

    let mut unmarked = good.clone();
    unmarked[0x20] = 0xFF;
    assert!(Image::check(&unmarked).unwrap_err().contains("KNLT"));

    let mut resized = good.clone();
    resized[0x18] ^= 0x10;
    assert!(Image::check(&resized).unwrap_err().contains("header says"));

    // A size that is not 4 more than a multiple of 16, said truthfully in the header.
    let mut odd = good[..good.len() - 8].to_vec();
    let size = odd.len() as u32;
    odd[0x18..0x1C].copy_from_slice(&size.to_le_bytes());
    assert!(Image::check(&odd).unwrap_err().contains("multiple of 16"));

    let mut huge = vec![0xFF; BANK + 4];
    huge[0x18..0x1C].copy_from_slice(&((BANK + 4) as u32).to_le_bytes());
    assert!(Image::check(&huge).unwrap_err().contains("room for"));

    assert!(Image::check(&[0; 16]).is_err());
}

#[test]
fn the_reports_are_the_updaters() {
    assert_eq!(*Report::start().bytes(), padded("05 02 02 00 01 FF"));

    let mut query = [0u8; REPORT_LEN];
    query[..4].copy_from_slice(&[0x05, 0x01, 0x00, 0x00]);
    query[4..33].fill(0xFF);
    assert_eq!(*Report::query().bytes(), query);

    let image = Release::V0112.image().unwrap();
    let (first, count) = Report::data(&image, 0);
    assert_eq!(count, 3);
    assert_eq!(
        *first.bytes(),
        padded(
            "05 02 3c 00
             00 00 25 a0 00 00 00 00 5d 02 00 00 00 00 00 00 00 00 80 cc
             01 00 00 00 00 00 00 00 00 00 14 20 02 00 00 00 00 00 00 c7
             02 00 4b 4e 4c 54 00 00 3b 17 97 01 08 e0 93 81 81 7d 74 d4"
        )
    );
    let (last, count) = Report::data(&image, 8703);
    assert_eq!(count, 3);
    assert_eq!(
        *last.bytes(),
        padded(
            "05 02 3c 00
             ff 21 fe ff 00 00 00 00 00 00 04 03 02 01 ff ff 00 00 48 0f
             00 22 ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff 89 3e
             01 22 4c 00 33 4d ff ff ff ff ff ff ff ff ff ff ff ff 27 78"
        )
    );
    assert_eq!(
        *Report::end(&image).bytes(),
        padded("05 02 06 00 02 ff 01 22 ff dd")
    );

    // V0104's last data report carries two blocks.
    let old = Release::V0104.image().unwrap();
    let (last, count) = Report::data(&old, 8274);
    assert_eq!(count, 2);
    assert_eq!(last.bytes()[..4], [0x05, 0x02, 0x28, 0x00]);
    assert_eq!(last.bytes()[44..], [0xFF; 20]);
    assert_eq!(
        Report::end(&old).bytes()[..10],
        hexed("05 02 06 00 02 ff 53 20 ad df")[..]
    );
}

#[test]
fn every_report_of_every_release_matches_a_second_implementation() {
    for (release, checksum) in [
        (Release::V0112, 0xE8F0_1271u32),
        (Release::V0111, 0x433A_A3DD),
        (Release::V0104, 0x6E4A_8818),
    ] {
        let bytes: Vec<u8> = stream(release)
            .iter()
            .flat_map(|report| *report.bytes())
            .collect();
        assert_eq!(crc32(&bytes), checksum, "{release}");
    }
}

#[test]
fn the_keyboard_says_which_build_it_runs() {
    let mut kb = MockUpdater::running(Release::V0111);
    let running = identify(&mut kb).unwrap();
    assert_eq!(
        running,
        Running {
            version: 0,
            crc: 0xB890_4DD7
        }
    );
    assert_eq!(running.release(), Some(Release::V0111));
    assert_eq!(kb.written, vec![*Report::query().bytes()]);
    assert_eq!(kb.restarts, 0);
}

#[test]
fn an_update_sends_the_updaters_stream_and_the_keyboard_restarts_into_it() {
    let mut kb = MockUpdater::running(Release::V0112);
    let (result, seen) = run(&mut kb, Release::V0111);
    let flashed = result.unwrap();
    assert_eq!(
        (flashed.release, flashed.was.release()),
        (Release::V0111, Some(Release::V0112))
    );

    // The version request, then exactly the updater's reports.
    let mut expected = vec![*Report::query().bytes()];
    expected.extend(stream(Release::V0111).iter().map(|report| *report.bytes()));
    assert_eq!(kb.written.len(), 1 + 1 + 2914 + 1);
    assert!(kb.written == expected);

    // It restarted into the other bank, which holds the image byte for byte.
    assert_eq!((kb.restarts, kb.running, kb.dead), (1, BANK, false));
    assert_eq!(kb.image(), Release::V0111.bytes());
    assert_eq!(kb.bcd(), 0x0111);
    // The old image lost its boot mark and nothing else.
    assert_eq!(kb.flash[0x20], 0x00);
    assert_eq!(kb.flash[..0x20], Release::V0112.bytes()[..0x20]);
    assert_eq!(kb.flash[0x21..0x22014], Release::V0112.bytes()[0x21..]);

    assert_eq!(
        seen[..2],
        [UpdateProgress::Checking, UpdateProgress::Starting]
    );
    assert_eq!(seen.last(), Some(&UpdateProgress::Finishing));
    let data: Vec<(u32, u32)> = seen
        .iter()
        .filter_map(|p| {
            if let UpdateProgress::Data { reports, total, .. } = p {
                Some((*reports, *total))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(data.first(), Some(&(8, 2914)));
    assert_eq!(data.last(), Some(&(2914, 2914)));
    assert!(data.windows(2).all(|w| w[0].0 < w[1].0));
}

#[test]
fn updates_alternate_between_the_two_banks() {
    let mut kb = MockUpdater::running(Release::V0112);
    for (release, bank) in [
        (Release::V0104, BANK),
        (Release::V0111, 0),
        (Release::V0112, BANK),
        (Release::V0112, 0),
    ] {
        let (result, _) = run(&mut kb, release);
        result.unwrap_or_else(|e| panic!("{release}: {e}"));
        assert!(kb.gone, "it restarts after an update");
        assert!(kb.listed() || kb.listed() || kb.listed(), "and comes back");
        assert_eq!(kb.running, bank, "{release}");
        // The bank was written over an older, longer or shorter image: it must still be exact.
        assert_eq!(kb.image(), release.bytes(), "{release}");
        assert_eq!(identify(&mut kb).unwrap().release(), Some(release));
    }
}

#[test]
fn nothing_is_sent_to_a_keyboard_in_use() {
    let mut kb = MockUpdater::running(Release::V0112);
    kb.strays = STRAY_LIMIT + 1;
    let (result, _) = run(&mut kb, Release::V0111);
    let failure = result.unwrap_err();
    assert_eq!(
        (failure.error.clone(), failure.step),
        (UpdateError::InUse, Step::Settle)
    );
    assert!(!failure.started());
    assert!(kb.written.is_empty());

    // A key let go just before is waited out.
    let mut kb = MockUpdater::running(Release::V0112);
    kb.strays = 3;
    assert_eq!(identify(&mut kb).unwrap().release(), Some(Release::V0112));
}

#[test]
fn nothing_is_sent_to_a_build_this_program_does_not_know() {
    // A well-formed image that is none of the three: V0112 with one changed byte and its
    // checksum made right again.
    let mut image = Release::V0112.bytes().to_vec();
    image[0x1000] ^= 1;
    let n = image.len();
    let crc = crc32(&image[..n - 4]);
    image[n - 4..].copy_from_slice(&crc.to_le_bytes());
    assert!(Image::check(&image).is_ok());
    let mut flash = vec![0xFF; 2 * BANK];
    flash[..n].copy_from_slice(&image);
    let mut kb = MockUpdater::with_flash(flash);

    assert_eq!(identify(&mut kb).unwrap().release(), None);
    kb.written.clear();
    let (result, _) = run(&mut kb, Release::V0112);
    let failure = result.unwrap_err();
    assert_eq!(
        (failure.error.clone(), failure.step),
        (UpdateError::UnknownBuild { crc }, Step::Identify)
    );
    assert_eq!(kb.written, vec![*Report::query().bytes()]);
    assert_eq!(failure.recovery(), "Nothing was changed on the keyboard.");
}

/// The write a fault strikes: 0 is the version request, 1 is Start, 2 the first data report.
const QUERY: usize = 0;
const START: usize = 1;
const DATA: usize = 2;
/// End of a V0111 update.
const END: usize = 2 + 2914;

#[test]
fn a_missing_reply_ends_the_update_and_the_old_firmware_stays() {
    for (at, step) in [
        (QUERY, Step::Identify),
        (START, Step::Start),
        (DATA, Step::Data(1)),
        (DATA + 1, Step::Data(2)),
        (DATA + 1000, Step::Data(1001)),
        (END - 1, Step::Data(2914)),
    ] {
        let mut kb = MockUpdater::running(Release::V0112);
        kb.faults.push((at, UpdateFault::NoReply));
        let (result, _) = run(&mut kb, Release::V0111);
        let failure = result.unwrap_err();
        assert!(
            matches!(failure.error, UpdateError::NoReply { .. }),
            "{at}: {failure}"
        );
        assert_eq!(failure.step, step);
        assert_eq!(failure.started(), at >= START);
        // Nothing after the report that went unanswered.
        assert_eq!(kb.written.len(), at + 1, "{at}");
        // The cable pulled and put back: the old firmware runs.
        kb.replug();
        assert!(!kb.dead, "{at}");
        assert_eq!(
            identify(&mut kb).unwrap().release(),
            Some(Release::V0112),
            "{at}"
        );
    }
}

#[test]
fn a_pulled_cable_leaves_a_keyboard_that_starts() {
    for at in [
        QUERY,
        START,
        DATA,
        DATA + 1,
        DATA + 85,
        DATA + 86,
        DATA + 2000,
        END - 1,
        END,
    ] {
        let mut kb = MockUpdater::running(Release::V0112);
        kb.faults.push((at, UpdateFault::Unplugged));
        let (result, _) = run(&mut kb, Release::V0111);
        let failure = result.unwrap_err();
        assert!(
            matches!(failure.error, UpdateError::Usb(UsbError::Io(_))),
            "{at}: {failure}"
        );
        assert_eq!(kb.written.len(), at, "{at}: nothing after the failed write");
        kb.replug();
        assert!(!kb.dead, "{at}");
        assert_eq!(
            identify(&mut kb).unwrap().release(),
            Some(Release::V0112),
            "{at}"
        );
        // And it takes the update at the next try, over what the first try left behind.
        let (again, _) = run(&mut kb, Release::V0111);
        again.unwrap_or_else(|e| panic!("{at}: {e}"));
        assert_eq!(kb.image(), Release::V0111.bytes(), "{at}");
    }
}

#[test]
fn an_answer_that_is_not_the_echo_ends_the_update() {
    let mut kb = MockUpdater::running(Release::V0112);
    let mut wrong = *stream(Release::V0111)[6].bytes();
    wrong[30] ^= 0x01;
    kb.faults
        .push((DATA + 5, UpdateFault::Garbage(wrong.to_vec())));
    let (result, _) = run(&mut kb, Release::V0111);
    let failure = result.unwrap_err();
    assert!(
        matches!(failure.error, UpdateError::BadReply { .. }),
        "{failure}"
    );
    assert_eq!(failure.step, Step::Data(6));
    assert_eq!(kb.written.len(), DATA + 6);
    assert!(
        failure
            .recovery()
            .contains("gives up two minutes after the start")
    );

    // A report 5 that is too short.
    let mut kb = MockUpdater::running(Release::V0112);
    kb.faults.push((
        START,
        UpdateFault::Garbage(vec![0x05, 0x02, 0x02, 0x00, 0x01, 0xFF]),
    ));
    let (result, _) = run(&mut kb, Release::V0111);
    let failure = result.unwrap_err();
    assert!(matches!(failure.error, UpdateError::BadReply { .. }));
    assert_eq!((failure.step, kb.written.len()), (Step::Start, 2));

    // An answer to the version request that is not one.
    let mut kb = MockUpdater::running(Release::V0112);
    kb.faults.push((
        QUERY,
        UpdateFault::Garbage(Report::start().bytes().to_vec()),
    ));
    let failure = identify(&mut kb).unwrap_err();
    assert!(matches!(failure.error, UpdateError::BadReply { .. }));
    assert_eq!(failure.step, Step::Identify);
}

#[test]
fn the_keyboards_own_refusals_are_reported_and_it_keeps_its_firmware() {
    // A bit lost on the way: the keyboard's record checksum catches it.
    let mut kb = MockUpdater::running(Release::V0112);
    kb.faults.push((DATA + 40, UpdateFault::Corrupt));
    let (result, _) = run(&mut kb, Release::V0111);
    let failure = result.unwrap_err();
    assert_eq!(
        (failure.error.clone(), failure.step),
        (UpdateError::Refused(3), Step::Data(41))
    );
    assert_eq!(kb.written.len(), DATA + 41);
    assert_eq!(
        failure.recovery(),
        "The keyboard keeps the firmware it had and restarts by itself."
    );
    assert_eq!((kb.restarts, kb.running), (1, 0));
    assert!(kb.listed() || kb.listed() || kb.listed());
    assert_eq!(identify(&mut kb).unwrap().release(), Some(Release::V0112));

    // Its two minutes ran out.
    let mut kb = MockUpdater::running(Release::V0112);
    kb.faults.push((DATA + 2500, UpdateFault::TimedOut));
    let (result, _) = run(&mut kb, Release::V0111);
    let failure = result.unwrap_err();
    assert_eq!(
        (failure.error.clone(), failure.step),
        (UpdateError::Refused(13), Step::Data(2501))
    );
    assert!(failure.to_string().contains("longer than the two minutes"));
    assert_eq!((kb.restarts, kb.running), (1, 0));
}

#[test]
fn a_result_that_does_not_arrive_is_not_called_a_success() {
    let mut kb = MockUpdater::running(Release::V0112);
    kb.faults.push((END, UpdateFault::NoReply));
    let (result, _) = run(&mut kb, Release::V0111);
    let failure = result.unwrap_err();
    assert!(matches!(failure.error, UpdateError::NoReply { .. }));
    assert_eq!(failure.step, Step::End);
    assert!(failure.recovery().contains("result did not arrive"));
    // The keyboard did take it.
    assert_eq!(kb.image(), Release::V0111.bytes());
}

#[test]
fn only_the_four_reports_are_ever_written() {
    let mut kb = MockUpdater::running(Release::V0104);
    run(&mut kb, Release::V0112).0.unwrap();
    for report in &kb.written {
        let len = usize::from(u16::from_le_bytes([report[2], report[3]]));
        match (report[0], report[1]) {
            (0x05, 0x01) => assert_eq!(len, 0),
            (0x05, 0x02) => assert!(matches!(len, 2 | 6 | 20 | 40 | 60), "length {len}"),
            other => panic!("report {other:02X?}"),
        }
        assert_eq!(status_of(report), None);
    }
    assert_eq!((kb.count(1), kb.count(2)), (1, 2 + 2902));
}

fn worker(kb: &SharedUpdater) -> Worker {
    let now = || ClockTime {
        year: 26,
        month: 12,
        day: 4,
        weekday: 5,
        hour: 9,
        minute: 0,
        second: 0,
    };
    let dir = std::env::temp_dir().join(format!("gmk87-update-{}", std::process::id()));
    Worker::spawn_all(
        Box::new(|| Err(UsbError::NotFound)),
        ViaAccess::none(),
        kb.access(),
        Arc::new(|| {}),
        dir,
        Box::new(now),
    )
}

fn next(worker: &Worker) -> Event {
    worker
        .events
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("an event from the worker")
}

#[test]
fn the_worker_updates_and_waits_for_the_keyboard_to_come_back() {
    let kb = SharedUpdater::new(MockUpdater::running(Release::V0112));
    let worker = worker(&kb);

    worker.submit(Job::Update(UpdateJob::Identify));
    assert_eq!(
        next(&worker),
        Event::Update(UpdateEvent::Identified(Running {
            version: 0,
            crc: 0x4D33_004C
        }))
    );

    worker.submit(Job::Update(UpdateJob::Flash(
        Release::V0111,
        Confirmed::by_user(),
    )));
    let mut seen = Vec::new();
    let (flashed, now) = loop {
        match next(&worker) {
            Event::Update(UpdateEvent::Progress(p)) => seen.push(p),
            Event::Update(UpdateEvent::Flashed { flashed, now }) => break (flashed, now),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(flashed.release, Release::V0111);
    // The version comes from the device list after the restart, not from what was sent.
    assert_eq!(now, Some(0x0111));
    assert_eq!(seen.first(), Some(&UpdateProgress::Checking));
    assert_eq!(seen.last(), Some(&UpdateProgress::Restarting));
    assert!(!worker.busy());

    // A second job finds the keyboard there again, running the new build.
    worker.submit(Job::Update(UpdateJob::Identify));
    assert_eq!(
        next(&worker),
        Event::Update(UpdateEvent::Identified(Running {
            version: 0,
            crc: 0xB890_4DD7
        }))
    );
}

#[test]
fn the_worker_reports_a_failed_update() {
    let kb = SharedUpdater::new(MockUpdater::running(Release::V0112));
    kb.with(|kb| kb.faults.push((DATA + 10, UpdateFault::NoReply)));
    let worker = worker(&kb);
    worker.submit(Job::Update(UpdateJob::Flash(
        Release::V0104,
        Confirmed::by_user(),
    )));
    let failure = loop {
        match next(&worker) {
            Event::Update(UpdateEvent::Progress(_)) => {}
            Event::Update(UpdateEvent::Failed(failure)) => break failure,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(failure.step, Step::Data(11));

    // A keyboard that is not there.
    kb.with(|kb| kb.gone = true);
    kb.with(|kb| kb.dead = true);
    worker.submit(Job::Update(UpdateJob::Identify));
    match next(&worker) {
        Event::Update(UpdateEvent::Failed(failure)) => {
            assert_eq!(
                (failure.error.clone(), failure.step),
                (UpdateError::Usb(UsbError::NotFound), Step::Connect)
            );
        }
        other => panic!("{other:?}"),
    }
}
