//! The two operations: ask the keyboard which firmware it runs, and replace it.
//!
//! [`Wire`] is the only code that writes to the transport. It sends the four reports of
//! [`Report`] and nothing else, and after the first missing or unexpected reply it sends
//! nothing more: the keyboard then gives up by itself and keeps the firmware it had.

use super::packet::{Report, status_of};
use super::{
    QUIET, RECORD, REPLY_TIMEOUT, REPORT_ID, REPORT_LEN, Release, SETTLE, STATUS_TIMEOUT,
    STRAY_LIMIT, Step, UpdateError, UpdateFailure,
};
use crate::usb::UsbError;
use crate::usb::link::Confirmed;
use crate::usb::transport::Transport;
use std::time::{Duration, Instant};

/// What the keyboard says about the firmware it is running (section 3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Running {
    /// Image bytes 2 to 5: zero in every vendor build.
    pub version: u32,
    /// The running image's last four bytes, which tell the builds apart.
    pub crc: u32,
}

impl Running {
    /// The vendor build with this checksum, if it is one this program knows.
    pub fn release(&self) -> Option<Release> {
        Release::from_crc(self.crc)
    }
}

/// An update the keyboard accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flashed {
    pub release: Release,
    /// What it ran before.
    pub was: Running,
    /// From Start to the keyboard's result.
    pub took: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateProgress {
    /// Waiting for the keyboard to be silent and asking which firmware it runs.
    Checking,
    Starting,
    /// `reports` of `total` data reports have been sent and answered.
    Data {
        reports: u32,
        total: u32,
        elapsed: Duration,
    },
    /// The image is with the keyboard, which is checking it.
    Finishing,
    /// The keyboard accepted the image and is restarting.
    Restarting,
}

pub struct UpdateHooks<'a> {
    pub progress: &'a mut dyn FnMut(UpdateProgress),
}

struct Wire<'a, T: Transport> {
    t: &'a mut T,
    failed: bool,
}

impl<T: Transport> Wire<'_, T> {
    fn fail<R>(&mut self, result: Result<R, UpdateError>) -> Result<R, UpdateError> {
        self.failed |= result.is_err();
        result
    }

    /// Waits for a key press to end and then for silence. A reply the keyboard cannot send at
    /// once, because a key report is in the way, may hang its firmware (section 3.10).
    fn settle(&mut self) -> Result<(), UpdateError> {
        self.t.pause(SETTLE);
        let mut strays = 0;
        loop {
            match self.t.read(QUIET) {
                Ok(None) => return Ok(()),
                Ok(Some(_)) => {
                    strays += 1;
                    if strays > STRAY_LIMIT {
                        return self.fail(Err(UpdateError::InUse));
                    }
                }
                Err(e) => return self.fail(Err(e.into())),
            }
        }
    }

    fn send(&mut self, report: &Report) -> Result<(), UpdateError> {
        if self.failed {
            return Err(UsbError::Stopped.into());
        }
        let sent = self.t.write(report.bytes()).map_err(UpdateError::from);
        self.fail(sent)
    }

    /// The next report 5. Key, media and mouse reports share the endpoint and are skipped.
    fn reply(&mut self, sent: &Report, timeout: Duration) -> Result<[u8; REPORT_LEN], UpdateError> {
        let deadline = Instant::now() + timeout;
        let mut strays = 0;
        let result = loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.t.read(left) {
                Err(e) => break Err(e.into()),
                Ok(None) => {
                    break Err(UpdateError::NoReply {
                        sent: sent.head(),
                        waited: timeout,
                    });
                }
                Ok(Some(got)) if got.first() == Some(&REPORT_ID) => {
                    break <[u8; REPORT_LEN]>::try_from(got.as_slice()).map_err(|_| {
                        UpdateError::BadReply {
                            sent: sent.head(),
                            got,
                        }
                    });
                }
                Ok(Some(_)) => {
                    strays += 1;
                    if strays > STRAY_LIMIT {
                        break Err(UpdateError::InUse);
                    }
                }
            }
        };
        self.fail(result)
    }

    /// Section 3.4: `05 01 08 00`, then the version and the checksum of the running image.
    fn query(&mut self) -> Result<Running, UpdateError> {
        let query = Report::query();
        self.send(&query)?;
        let got = self.reply(&query, REPLY_TIMEOUT)?;
        if got[..4] != [REPORT_ID, 0x01, 0x08, 0x00] {
            return self.fail(Err(UpdateError::BadReply {
                sent: query.head(),
                got: got.to_vec(),
            }));
        }
        let word = |at: usize| u32::from_le_bytes([got[at], got[at + 1], got[at + 2], got[at + 3]]);
        Ok(Running {
            version: word(4),
            crc: word(8),
        })
    }

    /// Sends a report that the keyboard answers by sending it back (sections 3.5 and 3.6). In
    /// the report that carries block 2 the keyboard has changed the boot mark's `K` to FF, at
    /// `mark`, before it answers.
    fn echoed(&mut self, report: &Report, mark: Option<usize>) -> Result<(), UpdateError> {
        self.send(report)?;
        let got = self.reply(report, REPLY_TIMEOUT)?;
        let mut expected = *report.bytes();
        if let Some(at) = mark.filter(|&at| got[at] == 0xFF) {
            expected[at] = 0xFF;
        }
        if got == expected {
            return Ok(());
        }
        let error = match status_of(&got) {
            Some(code) if code != 0 => UpdateError::Refused(code),
            _ => UpdateError::BadReply {
                sent: report.head(),
                got: got.to_vec(),
            },
        };
        self.fail(Err(error))
    }
}

/// Asks the keyboard which firmware it runs. Changes nothing on it.
pub fn identify<T: Transport>(t: &mut T) -> Result<Running, UpdateFailure> {
    let mut wire = Wire { t, failed: false };
    wire.settle()
        .map_err(|e| UpdateFailure::at(e, Step::Settle))?;
    wire.query()
        .map_err(|e| UpdateFailure::at(e, Step::Identify))
}

/// Replaces the keyboard's firmware with one of the vendor's builds (section 2.4).
///
/// Before Start: the image is checked, the keyboard must be silent, and it must say it runs one
/// of the three builds whose update code was read. Then Start, the image three blocks to a
/// report, each answered before the next is sent, and End. `Ok` means the keyboard reported
/// that the image it read back from its flash matches the image's checksum, and that it is
/// restarting into it.
pub fn flash<T: Transport>(
    t: &mut T,
    release: Release,
    hooks: &mut UpdateHooks,
    _ok: Confirmed,
) -> Result<Flashed, UpdateFailure> {
    let image = release
        .image()
        .map_err(|e| UpdateFailure::at(e, Step::Connect))?;
    let mut wire = Wire { t, failed: false };

    (hooks.progress)(UpdateProgress::Checking);
    wire.settle()
        .map_err(|e| UpdateFailure::at(e, Step::Settle))?;
    let was = wire
        .query()
        .map_err(|e| UpdateFailure::at(e, Step::Identify))?;
    if was.release().is_none() {
        return Err(UpdateFailure::at(
            UpdateError::UnknownBuild { crc: was.crc },
            Step::Identify,
        ));
    }

    (hooks.progress)(UpdateProgress::Starting);
    let began = Instant::now();
    wire.echoed(&Report::start(), None)
        .map_err(|e| UpdateFailure::at(e, Step::Start))?;

    let total = image.data_reports() as u32;
    let (mut block, mut reports) = (0, 0u32);
    while block < image.blocks() {
        let (report, count) = Report::data(&image, block);
        reports += 1;
        // Block 2 holds image bytes 0x20 to 0x2F, which begin with the boot mark.
        let mark = (block..block + count)
            .contains(&2)
            .then(|| 4 + (2 - block) * RECORD + 2);
        wire.echoed(&report, mark)
            .map_err(|e| UpdateFailure::at(e, Step::Data(reports)))?;
        block += count;
        if reports % 8 == 0 || reports == total {
            (hooks.progress)(UpdateProgress::Data {
                reports,
                total,
                elapsed: began.elapsed(),
            });
        }
    }

    (hooks.progress)(UpdateProgress::Finishing);
    let end = Report::end(&image);
    let result = (|| {
        wire.send(&end)?;
        let got = wire.reply(&end, STATUS_TIMEOUT)?;
        match status_of(&got) {
            Some(0) => Ok(()),
            Some(code) => Err(UpdateError::Refused(code)),
            None => Err(UpdateError::BadReply {
                sent: end.head(),
                got: got.to_vec(),
            }),
        }
    })();
    result.map_err(|e| UpdateFailure::at(e, Step::End))?;
    Ok(Flashed {
        release,
        was,
        took: began.elapsed(),
    })
}
