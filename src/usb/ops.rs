//! The whole operations of spec section 5, each a fixed sequence of exchanges.
//!
//! Common rules (5.0): a missing, unexpected or rejecting reply ends the operation at once and
//! nothing further is sent, not even the closing `0x02`; cancelling is honoured only between
//! data packets, and a cancelled operation still performs its closing steps; an acknowledged
//! packet proves only that the keyboard's handler returned, never that the data is right.

use super::link::{Confirmed, FIRST_SLOT_PAUSE, Link};
use super::record::{ClockTime, ConfigRecord, DeviceBlock, DisplayMode};
use super::{
    BLOCK, CLOCK_SEND_LEN, CONFIG_WRITE_LEN, Frame, MAX_PAYLOAD, SLOT_CAPACITY, STARTUP_FRAMES,
    Transport, UsbError,
};
use crate::artwork::Artwork;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Measured: 1.37-1.40 s for the clock's 4 blocks, 11.7 s for the startup animation's 34.
const ERASE_PER_BLOCK: Duration = Duration::from_millis(345);
/// A startup erase that takes this long erased more than its 34 blocks.
const STARTUP_ERASE_ALARM: Duration = Duration::from_secs(20);

/// Where an operation is, or where it stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Finding and opening the keyboard.
    Connect,
    Preflight,
    ReadConfig,
    Backup,
    WriteConfig,
    VerifyConfig,
    Erase,
    Data,
    Finish,
    RestoreConfig,
}

impl std::fmt::Display for Stage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Stage::Connect => "connecting to the keyboard",
            Stage::Preflight => "checking before anything is changed",
            Stage::ReadConfig => "reading the settings",
            Stage::Backup => "saving the settings backup",
            Stage::WriteConfig => "writing the settings",
            Stage::VerifyConfig => "reading the settings back",
            Stage::Erase => "erasing",
            Stage::Data => "sending the data",
            Stage::Finish => "ending the session",
            Stage::RestoreConfig => "writing the original settings back",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Clock,
    Startup,
    Slots,
    /// Slot 0 alone, with slot 1 kept and hidden meanwhile (5.6.1).
    Slot0,
}

impl Region {
    fn label(self) -> &'static str {
        match self {
            Region::Clock => "clock artwork",
            Region::Startup => "startup animation",
            Region::Slots => "image slots",
            Region::Slot0 => "first image slot",
        }
    }
}

/// What a failed operation left behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub error: UsbError,
    pub stage: Stage,
    /// The freeze flag is probably set: the screen stays as it is until a replug.
    pub screen_frozen: bool,
    /// The record on the keyboard may differ from `backup` (counts zeroed, or new counts).
    pub config_changed: bool,
    /// A region was erased and is not completely rewritten.
    pub incomplete: Option<Region>,
    /// The settings as they were before the operation, when it had read them.
    pub backup: Option<ConfigRecord>,
    pub packets_acknowledged: u64,
}

impl Failure {
    pub fn at(error: UsbError, stage: Stage) -> Failure {
        Failure {
            error,
            stage,
            screen_frozen: false,
            config_changed: false,
            incomplete: None,
            backup: None,
            packets_acknowledged: 0,
        }
    }

    fn frozen(mut self) -> Failure {
        self.screen_frozen = true;
        self
    }

    fn incomplete(mut self, region: Region) -> Failure {
        self.incomplete = Some(region);
        self
    }

    fn with_backup(mut self, backup: ConfigRecord) -> Failure {
        self.backup = Some(backup);
        self
    }

    fn changed(mut self, changed: bool) -> Failure {
        self.config_changed = changed;
        self
    }

    /// What to do now (spec section 5.8), in plain sentences.
    pub fn recovery(&self) -> String {
        let mut steps: Vec<String> = Vec::new();
        let lost_contact = matches!(
            self.error,
            UsbError::NoReply { .. }
                | UsbError::BadReply { .. }
                | UsbError::Rejected { .. }
                | UsbError::Io(_)
        );
        if self.stage == Stage::Connect {
            return String::new();
        }
        if self.screen_frozen || (lost_contact && self.incomplete.is_some()) {
            steps.push(
                "Wait two minutes in case an erase is still running, then unplug the keyboard and plug it in again: its screen stays frozen until then."
                    .into(),
            );
        } else if lost_contact {
            steps.push(
                "Unplug the keyboard, plug it in again and read its settings before trying again."
                    .into(),
            );
        }
        if self.config_changed && self.incomplete == Some(Region::Slots) {
            // The counts were written before the erase and describe what is being sent.
            steps.push("The keyboard's settings already count the new frames; they are not to be restored.".into());
        } else if self.config_changed {
            steps.push(
                "The settings on the keyboard may not be the ones it had (the image slots' frame counts in particular): restore them from the backup."
                    .into(),
            );
        }
        if let Some(region) = self.incomplete {
            let restores = self.config_changed && matches!(region, Region::Startup | Region::Slot0);
            let first = if restores {
                "After restoring the settings, r"
            } else {
                "R"
            };
            steps.push(format!(
                "The {} is erased and not completely rewritten. {first}un the operation again from the start.",
                region.label()
            ));
        }
        steps.join(" ")
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Stopped while {}: {}.", self.stage, self.error)?;
        let recovery = self.recovery();
        if !recovery.is_empty() {
            write!(f, " {recovery}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Stage(Stage),
    /// An erase packet is about to be sent; its reply is expected after about `expected`. The
    /// keyboard may not react to anything until then.
    Erasing {
        blocks: u32,
        expected: Duration,
    },
    /// Data phase: bytes dealt with out of the total.
    Data {
        done: u64,
        total: u64,
    },
}

/// What an operation needs from its caller.
pub struct Hooks<'a> {
    pub progress: &'a mut dyn FnMut(Progress),
    /// Checked between data packets only.
    pub cancel: &'a AtomicBool,
    /// The local time, for the keyboard's clock: every settings write sets it.
    pub now: &'a dyn Fn() -> ClockTime,
    /// Must store the record durably before returning Ok. Called before any config write.
    pub save_backup: &'a mut dyn FnMut(&ConfigRecord) -> Result<(), String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Done {
    /// Requests the keyboard acknowledged. That is all that is known: nothing was verified.
    pub packets: u64,
    pub elapsed: Duration,
    /// How long the erase packet took to be acknowledged.
    pub erase_reply: Option<Duration>,
    pub cancelled: bool,
    /// The record as read back at the end, for operations that write it.
    pub config: Option<ConfigRecord>,
    /// Something the user must be told although the operation ran to its end.
    pub warning: Option<String>,
}

#[derive(Default)]
struct Outcome {
    erase_reply: Option<Duration>,
    cancelled: bool,
    config: Option<ConfigRecord>,
    warning: Option<String>,
}

/// Runs an operation's body and fills in the packet count and the time on either result.
fn run<T: Transport>(
    link: &mut Link<T>,
    body: impl FnOnce(&mut Link<T>) -> Result<Outcome, Failure>,
) -> Result<Done, Failure> {
    let (before, started) = (link.acknowledged(), Instant::now());
    match body(link) {
        Ok(o) => Ok(Done {
            packets: link.acknowledged() - before,
            elapsed: started.elapsed(),
            erase_reply: o.erase_reply,
            cancelled: o.cancelled,
            config: o.config,
            warning: o.warning,
        }),
        Err(mut f) => {
            f.packets_acknowledged = link.acknowledged() - before;
            Err(f)
        }
    }
}

/// Reports data progress at most every 50 ms or every 1 %: there are about 500 packets a second.
struct Meter {
    total: u64,
    last_at: Instant,
    last_done: u64,
}

impl Meter {
    fn new(total: u64) -> Meter {
        Meter {
            total,
            last_at: Instant::now(),
            last_done: 0,
        }
    }

    fn at(&mut self, hooks: &mut Hooks, done: u64) {
        let step = (self.total / 100).max(1);
        if done >= self.total
            || done - self.last_done >= step
            || self.last_at.elapsed() >= Duration::from_millis(50)
        {
            self.last_at = Instant::now();
            self.last_done = done;
            (hooks.progress)(Progress::Data {
                done,
                total: self.total,
            });
        }
    }
}

/// Chunks of one region: (position, bytes). `base` is the position of `data[0]`.
pub fn chunks(base: u32, data: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    data.chunks(MAX_PAYLOAD)
        .enumerate()
        .map(move |(i, c)| (base + (i * MAX_PAYLOAD) as u32, c))
}

fn first_chunk(data: &[u8]) -> [u8; MAX_PAYLOAD] {
    let mut first = [0u8; MAX_PAYLOAD];
    first.copy_from_slice(&data[..MAX_PAYLOAD]);
    first
}

fn read_config<T: Transport>(link: &mut Link<T>, stage: Stage) -> Result<ConfigRecord, Failure> {
    let record = link.read_config().map_err(|e| Failure::at(e, stage))?;
    if record.is_blank() {
        return Err(Failure::at(UsbError::BlankConfig, stage));
    }
    Ok(record)
}

fn save_backup(hooks: &mut Hooks, record: &ConfigRecord) -> Result<(), Failure> {
    (hooks.progress)(Progress::Stage(Stage::Backup));
    (hooks.save_backup)(record).map_err(|e| Failure::at(UsbError::Backup(e), Stage::Backup))
}

/// Sends bytes 0-47 of `record` with the time now and `tail` (5.2 steps 5-7). Returns the
/// payload sent, for the read-back.
fn put_config<T: Transport>(
    link: &mut Link<T>,
    hooks: &mut Hooks,
    record: &ConfigRecord,
    tail: [u8; 2],
) -> Result<[u8; CONFIG_WRITE_LEN], UsbError> {
    let now = (hooks.now)();
    if !now.is_valid() {
        return Err(UsbError::Invalid(format!(
            "{now:?} is not a time the keyboard's clock can hold"
        )));
    }
    let payload = record.write_payload(now, tail);
    link.write_config_raw(&payload)?;
    Ok(payload)
}

/// Reads the record back and compares it with what was sent, time excepted (5.2 steps 8-9).
fn verify_config<T: Transport>(
    link: &mut Link<T>,
    sent: &[u8; CONFIG_WRITE_LEN],
    what: &'static str,
) -> Result<ConfigRecord, UsbError> {
    let back = link.read_config()?;
    if !back.same_settings(sent) {
        return Err(UsbError::Mismatch {
            what,
            expected: sent.to_vec(),
            got: back.bytes()[..CONFIG_WRITE_LEN].to_vec(),
        });
    }
    Ok(back)
}

/// 5.3 and 5.1: the device block and the settings record. Changes nothing on the keyboard.
pub fn read_info<T: Transport>(
    link: &mut Link<T>,
) -> Result<(DeviceBlock, ConfigRecord), UsbError> {
    let device = link.read_device_block()?;
    if !device.has_signature() {
        return Err(UsbError::Mismatch {
            what: "device block signature",
            expected: vec![0xAA, 0x55],
            got: device.bytes()[..2].to_vec(),
        });
    }
    Ok((device, link.read_config()?))
}

/// 5.2: changes settings, and sets the keyboard's clock to the time now (an empty edit is a
/// time sync). `edit` is applied to the record just read, never to an older copy.
pub fn write_config<T: Transport>(
    link: &mut Link<T>,
    hooks: &mut Hooks,
    edit: &dyn Fn(&mut ConfigRecord),
) -> Result<Done, Failure> {
    run(link, |link| {
        (hooks.progress)(Progress::Stage(Stage::ReadConfig));
        let current = read_config(link, Stage::ReadConfig)?;
        let mut edited = current;
        edit(&mut edited);
        edited
            .check_edit(&current)
            .map_err(|e| Failure::at(UsbError::Invalid(e), Stage::Preflight))?;
        save_backup(hooks, &current)?;

        (hooks.progress)(Progress::Stage(Stage::WriteConfig));
        let failed = |e, stage| Failure::at(e, stage).changed(true).with_backup(current);
        let sent = put_config(link, hooks, &edited, current.tail())
            .map_err(|e| failed(e, Stage::WriteConfig))?;
        (hooks.progress)(Progress::Stage(Stage::VerifyConfig));
        let back = verify_config(link, &sent, "settings after the write")
            .map_err(|e| failed(e, Stage::VerifyConfig))?;
        Ok(Outcome {
            config: Some(back),
            ..Outcome::default()
        })
    })
}

/// 5.7: writes a backup's settings back, with the time now and the keyboard's own bytes 48-49.
/// Restoring frame counts is right only while the slot blocks still hold what those counts
/// describe, as after a failed startup operation.
pub fn restore_config<T: Transport>(
    link: &mut Link<T>,
    hooks: &mut Hooks,
    backup: &ConfigRecord,
) -> Result<Done, Failure> {
    run(link, |link| {
        if backup.is_blank() || backup.bytes()[0] > 1 {
            let e = UsbError::Invalid(
                "the backup does not hold a settings record the keyboard would accept".into(),
            );
            return Err(Failure::at(e, Stage::Preflight));
        }
        (hooks.progress)(Progress::Stage(Stage::ReadConfig));
        let current = read_config(link, Stage::ReadConfig)?;
        save_backup(hooks, &current)?;

        (hooks.progress)(Progress::Stage(Stage::WriteConfig));
        let failed = |e, stage| Failure::at(e, stage).changed(true).with_backup(current);
        let sent = put_config(link, hooks, backup, current.tail())
            .map_err(|e| failed(e, Stage::WriteConfig))?;
        (hooks.progress)(Progress::Stage(Stage::VerifyConfig));
        let back = verify_config(link, &sent, "settings after the restore")
            .map_err(|e| failed(e, Stage::VerifyConfig))?;
        Ok(Outcome {
            config: Some(back),
            ..Outcome::default()
        })
    })
}

/// 5.4: erases blocks 0-3 and writes the clock artwork. The settings and the clock's time are
/// not touched. The new artwork shows completely only after the keyboard is replugged.
pub fn replace_clock_artwork<T: Transport>(
    link: &mut Link<T>,
    hooks: &mut Hooks,
    art: &Artwork,
    ok: Confirmed,
) -> Result<Done, Failure> {
    run(link, |link| {
        let blob = art
            .to_blob()
            .map_err(|e| Failure::at(UsbError::Invalid(e), Stage::Preflight))?;
        if blob.len() < CLOCK_SEND_LEN {
            let e = UsbError::Invalid(format!(
                "the clock artwork is {} bytes, not {CLOCK_SEND_LEN}",
                blob.len()
            ));
            return Err(Failure::at(e, Stage::Preflight));
        }
        // The rest of the blob is padding the firmware never reads; it stays erased.
        let data = &blob[..CLOCK_SEND_LEN];
        // Changes nothing, and proves that the keyboard answers before anything is erased.
        (hooks.progress)(Progress::Stage(Stage::Preflight));
        link.read_config()
            .map_err(|e| Failure::at(e, Stage::Preflight))?;

        (hooks.progress)(Progress::Erasing {
            blocks: 4,
            expected: ERASE_PER_BLOCK * 4,
        });
        let partly = |e, stage| Failure::at(e, stage).frozen().incomplete(Region::Clock);
        let erase_reply = link
            .erase_clock_and_begin(&first_chunk(data), ok)
            .map_err(|e| partly(e, Stage::Erase))?;

        let mut meter = Meter::new(data.len() as u64);
        let mut cancelled = false;
        for (pos, chunk) in chunks(0, data).skip(1) {
            if hooks.cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            link.clock_data(pos, chunk)
                .map_err(|e| partly(e, Stage::Data))?;
            meter.at(hooks, pos as u64 + chunk.len() as u64);
        }
        (hooks.progress)(Progress::Stage(Stage::Finish));
        link.finish().map_err(|e| {
            let f = Failure::at(e, Stage::Finish).frozen();
            if cancelled {
                f.incomplete(Region::Clock)
            } else {
                f
            }
        })?;
        Ok(Outcome {
            erase_reply: Some(erase_reply),
            cancelled,
            ..Outcome::default()
        })
    })
}

/// 5.5: erases blocks 4-37 and writes the 34 frames of the startup animation, keeping the
/// images in the slots. The erase command also erases one block per frame the settings count in
/// the slots, so the counts are written as 0 first, checked, and written back at the end. The
/// keyboard does not react for about 12 seconds while it erases.
pub fn replace_startup_animation<T: Transport>(
    link: &mut Link<T>,
    hooks: &mut Hooks,
    frames: &[Frame],
    ok: Confirmed,
) -> Result<Done, Failure> {
    run(link, |link| {
        if frames.len() != STARTUP_FRAMES {
            let e = UsbError::Invalid(format!(
                "the startup animation is {STARTUP_FRAMES} frames, not {}",
                frames.len()
            ));
            return Err(Failure::at(e, Stage::Preflight));
        }
        let data: Vec<Vec<u8>> = frames.iter().map(Frame::to_bytes).collect();

        (hooks.progress)(Progress::Stage(Stage::ReadConfig));
        let orig = read_config(link, Stage::ReadConfig)?;
        save_backup(hooks, &orig)?;

        // Step 4: both counts to 0, unless they already are.
        let zeroing = orig.slot_frames() != (0, 0);
        let mut expected = None;
        if zeroing {
            (hooks.progress)(Progress::Stage(Stage::WriteConfig));
            let mut zeroed = orig;
            zeroed.set_slot_frames(0, 0);
            let sent = put_config(link, hooks, &zeroed, orig.tail()).map_err(|e| {
                Failure::at(e, Stage::WriteConfig)
                    .changed(true)
                    .with_backup(orig)
            })?;
            expected = Some(sent);
        }
        let failed = |e, stage| Failure::at(e, stage).changed(zeroing).with_backup(orig);

        // Steps 5 and 6: the link reads the record again and sends the erase only if both counts
        // read 0 and the rest is what was written (or the original, if nothing was written).
        (hooks.progress)(Progress::Stage(Stage::VerifyConfig));
        (hooks.progress)(Progress::Erasing {
            blocks: STARTUP_FRAMES as u32,
            expected: ERASE_PER_BLOCK * STARTUP_FRAMES as u32,
        });
        let check = |read: &ConfigRecord| {
            let want: Vec<u8> = match expected {
                Some(sent) => sent.to_vec(),
                None => orig.bytes()[..CONFIG_WRITE_LEN].to_vec(),
            };
            if read.same_settings(&want) {
                Ok(())
            } else {
                Err(UsbError::Mismatch {
                    what: "settings before the startup erase",
                    expected: want,
                    got: read.bytes()[..CONFIG_WRITE_LEN].to_vec(),
                })
            }
        };
        let before_erase = link.acknowledged();
        let (_, erase_reply) = link
            .erase_startup_and_begin(&first_chunk(&data[0]), check, ok)
            .map_err(|e| {
                // The erase packet went out only if the sixteen reads before it were all answered
                // and the record passed.
                let read_ok = link.acknowledged() - before_erase >= 16;
                if matches!(e, UsbError::Mismatch { .. }) || !read_ok {
                    failed(e, Stage::VerifyConfig)
                } else {
                    failed(e, Stage::Erase).frozen().incomplete(Region::Startup)
                }
            })?;
        let warning = (erase_reply > STARTUP_ERASE_ALARM).then(|| {
            format!(
                "The erase took {:.1} s instead of about 12: more than the animation's 34 blocks were erased, so the images in the slots are probably lost.",
                erase_reply.as_secs_f32()
            )
        });

        // Step 7. A chunk that is all FF is left out: erased flash already reads FF.
        let total = (STARTUP_FRAMES * super::FRAME_BYTES) as u64;
        let mut meter = Meter::new(total);
        let mut cancelled = false;
        'frames: for (k, frame) in data.iter().enumerate() {
            let base = k as u32 * BLOCK;
            for (pos, chunk) in chunks(base, frame) {
                if pos == 0 {
                    continue; // went out with the erase packet
                }
                if hooks.cancel.load(Ordering::Relaxed) {
                    cancelled = true;
                    break 'frames;
                }
                if chunk.iter().any(|&b| b != 0xFF) {
                    link.startup_data(pos, chunk)
                        .map_err(|e| failed(e, Stage::Data).frozen().incomplete(Region::Startup))?;
                }
                meter.at(
                    hooks,
                    k as u64 * super::FRAME_BYTES as u64 + (pos - base) as u64 + chunk.len() as u64,
                );
            }
        }

        // Steps 8 and 9, also when cancelled.
        (hooks.progress)(Progress::Stage(Stage::Finish));
        let unfinished = |f: Failure| {
            if cancelled {
                f.incomplete(Region::Startup)
            } else {
                f
            }
        };
        link.finish()
            .map_err(|e| unfinished(failed(e, Stage::Finish).frozen()))?;
        let mut config = None;
        if zeroing {
            (hooks.progress)(Progress::Stage(Stage::RestoreConfig));
            let sent = put_config(link, hooks, &orig, orig.tail())
                .map_err(|e| unfinished(failed(e, Stage::RestoreConfig)))?;
            let back = verify_config(link, &sent, "settings after the startup animation")
                .map_err(|e| unfinished(failed(e, Stage::RestoreConfig)))?;
            config = Some(back);
        }
        Ok(Outcome {
            erase_reply: Some(erase_reply),
            cancelled,
            config,
            warning,
        })
    })
}

/// The images for both slots. They are always sent together: the erase covers both, and where
/// slot 1 starts depends on how many frames slot 0 has.
pub struct SlotUpload<'a> {
    pub slot0: &'a [Frame],
    pub slot1: &'a [Frame],
    pub show: DisplayMode,
    pub interval_ms: u16,
}

/// 5.6: replaces the images in both slots. **Never run on hardware**: the sequence is the vendor
/// tool's, with read-backs added. With no frames at all and `show` the clock it only clears the
/// counts and sends no flash command.
pub fn upload_slot_images<T: Transport>(
    link: &mut Link<T>,
    hooks: &mut Hooks,
    upload: &SlotUpload,
    ok: Confirmed,
) -> Result<Done, Failure> {
    run(link, |link| {
        let (n0, n1) = (upload.slot0.len(), upload.slot1.len());
        let total = n0 + n1;
        let refuse = |why: String| Err(Failure::at(UsbError::Invalid(why), Stage::Preflight));
        if total > SLOT_CAPACITY {
            return refuse(format!(
                "{n0} + {n1} frames: the two slots hold {SLOT_CAPACITY} together"
            ));
        }
        match upload.show {
            DisplayMode::Slot0 if n0 == 0 => {
                return refuse("the screen can't show image slot 0 with no frames in it".into());
            }
            DisplayMode::Slot1 if n1 == 0 => {
                return refuse("the screen can't show image slot 1 with no frames in it".into());
            }
            _ => {}
        }

        (hooks.progress)(Progress::Stage(Stage::ReadConfig));
        let orig = read_config(link, Stage::ReadConfig)?;
        save_backup(hooks, &orig)?;

        // Steps 3 and 4: the new counts first, because the erase counts its blocks from them.
        // The 0x02 that ends the write also makes sure the freeze flag is clear, without which
        // the erase would do nothing.
        (hooks.progress)(Progress::Stage(Stage::WriteConfig));
        let mut new = orig;
        new.set_display_mode(upload.show);
        new.set_slot_frames(n0 as u8, n1 as u8);
        new.set_frame_interval_ms(upload.interval_ms);
        let failed = |e, stage| Failure::at(e, stage).changed(true).with_backup(orig);
        let sent = put_config(link, hooks, &new, orig.tail())
            .map_err(|e| failed(e, Stage::WriteConfig))?;
        (hooks.progress)(Progress::Stage(Stage::VerifyConfig));
        let back = verify_config(link, &sent, "settings before the slot erase")
            .map_err(|e| failed(e, Stage::VerifyConfig))?;
        if total == 0 {
            // Clearing both slots: the old frames stay in the flash, unused.
            return Ok(Outcome {
                config: Some(back),
                ..Outcome::default()
            });
        }

        (hooks.progress)(Progress::Erasing {
            blocks: total as u32,
            expected: ERASE_PER_BLOCK * total as u32,
        });
        let partly = |e, stage| failed(e, stage).frozen().incomplete(Region::Slots);
        let erase_reply = link.erase_slots(ok).map_err(|e| partly(e, Stage::Erase))?;
        link.start().map_err(|e| partly(e, Stage::Data))?;

        let data_total = (total * super::FRAME_BYTES) as u64;
        let mut meter = Meter::new(data_total);
        let mut cancelled = false;
        'frames: for (f, frame) in upload.slot0.iter().chain(upload.slot1).enumerate() {
            let (base, bytes) = (f as u32 * BLOCK, frame.to_bytes());
            for (pos, chunk) in chunks(base, &bytes) {
                if hooks.cancel.load(Ordering::Relaxed) {
                    cancelled = true;
                    break 'frames;
                }
                link.slot_data(pos, chunk, total)
                    .map_err(|e| partly(e, Stage::Data))?;
                if pos == 0 {
                    link.pause(FIRST_SLOT_PAUSE);
                }
                meter.at(
                    hooks,
                    f as u64 * super::FRAME_BYTES as u64 + (pos - base) as u64 + chunk.len() as u64,
                );
            }
        }
        (hooks.progress)(Progress::Stage(Stage::Finish));
        link.finish().map_err(|e| {
            let f = failed(e, Stage::Finish).frozen();
            if cancelled {
                f.incomplete(Region::Slots)
            } else {
                f
            }
        })?;
        Ok(Outcome {
            erase_reply: Some(erase_reply),
            cancelled,
            config: Some(back),
            warning: None,
        })
    })
}

/// New images for slot 0 alone. Slot 1 starts where slot 0 ends, so there must be exactly as
/// many frames as the keyboard counts in slot 0.
pub struct Slot0Upload<'a> {
    pub frames: &'a [Frame],
    pub show: DisplayMode,
    pub interval_ms: u16,
}

/// 5.6.1: replaces the images in slot 0 and keeps slot 1. **Never run on hardware.** The slot
/// erase covers as many blocks as the settings count in both slots, from the start of slot 0;
/// so slot 1's count is written as 0 first, the erase then stops at the end of slot 0, and the
/// count is written back at the end. Meanwhile the keyboard cannot show slot 1.
pub fn replace_slot0_images<T: Transport>(
    link: &mut Link<T>,
    hooks: &mut Hooks,
    upload: &Slot0Upload,
    ok: Confirmed,
) -> Result<Done, Failure> {
    run(link, |link| {
        let n0 = upload.frames.len();
        let refuse = |why: String| Err(Failure::at(UsbError::Invalid(why), Stage::Preflight));
        if n0 == 0 || n0 > SLOT_CAPACITY {
            return refuse(format!(
                "{n0} frames for image slot 0: it takes 1 to {SLOT_CAPACITY}"
            ));
        }

        (hooks.progress)(Progress::Stage(Stage::ReadConfig));
        let orig = read_config(link, Stage::ReadConfig)?;
        let (have0, have1) = orig.slot_frames();
        if usize::from(have0) != n0 {
            return refuse(format!(
                "image slot 0 holds {have0} frames on the keyboard and {n0} were given: slot 1 starts where slot 0 ends, so slot 0 alone can only be replaced by as many frames as it has"
            ));
        }
        if n0 + usize::from(have1) > SLOT_CAPACITY {
            return refuse(format!(
                "the keyboard counts {have0} + {have1} frames, more than its slots hold"
            ));
        }
        if upload.show == DisplayMode::Slot1 && have1 == 0 {
            return refuse("the screen can't show image slot 1 with no frames in it".into());
        }
        save_backup(hooks, &orig)?;

        // The settings at the end, and the ones for the upload: slot 1 counted as empty, so the
        // erase leaves it alone, and not on the screen meanwhile.
        let mut last = orig;
        last.set_display_mode(upload.show);
        last.set_frame_interval_ms(upload.interval_ms);
        let mut hidden = last;
        hidden.set_slot_frames(have0, 0);
        if upload.show == DisplayMode::Slot1 {
            hidden.set_display_mode(DisplayMode::Clock);
        }

        (hooks.progress)(Progress::Stage(Stage::WriteConfig));
        let failed = |e, stage| Failure::at(e, stage).changed(true).with_backup(orig);
        let sent = put_config(link, hooks, &hidden, orig.tail())
            .map_err(|e| failed(e, Stage::WriteConfig))?;
        (hooks.progress)(Progress::Stage(Stage::VerifyConfig));
        // The erase goes out only when the record read back counts no frame in slot 1.
        let mut config = verify_config(link, &sent, "settings before the slot 0 erase")
            .map_err(|e| failed(e, Stage::VerifyConfig))?;

        (hooks.progress)(Progress::Erasing {
            blocks: n0 as u32,
            expected: ERASE_PER_BLOCK * n0 as u32,
        });
        let partly = |e, stage| failed(e, stage).frozen().incomplete(Region::Slot0);
        let erase_reply = link.erase_slots(ok).map_err(|e| partly(e, Stage::Erase))?;
        link.start().map_err(|e| partly(e, Stage::Data))?;

        let mut meter = Meter::new((n0 * super::FRAME_BYTES) as u64);
        let mut cancelled = false;
        'frames: for (f, frame) in upload.frames.iter().enumerate() {
            let (base, bytes) = (f as u32 * BLOCK, frame.to_bytes());
            for (pos, chunk) in chunks(base, &bytes) {
                if hooks.cancel.load(Ordering::Relaxed) {
                    cancelled = true;
                    break 'frames;
                }
                // Bounded by slot 0's own frames: nothing can land in slot 1.
                link.slot_data(pos, chunk, n0)
                    .map_err(|e| partly(e, Stage::Data))?;
                if pos == 0 {
                    link.pause(FIRST_SLOT_PAUSE);
                }
                meter.at(
                    hooks,
                    f as u64 * super::FRAME_BYTES as u64 + (pos - base) as u64 + chunk.len() as u64,
                );
            }
        }

        // The closing steps, also when cancelled: slot 1 is counted again.
        (hooks.progress)(Progress::Stage(Stage::Finish));
        let unfinished = |f: Failure| {
            if cancelled {
                f.incomplete(Region::Slot0)
            } else {
                f
            }
        };
        link.finish()
            .map_err(|e| unfinished(failed(e, Stage::Finish).frozen()))?;
        if hidden != last {
            (hooks.progress)(Progress::Stage(Stage::RestoreConfig));
            let sent = put_config(link, hooks, &last, orig.tail())
                .map_err(|e| unfinished(failed(e, Stage::RestoreConfig)))?;
            config = verify_config(link, &sent, "settings after the slot 0 upload")
                .map_err(|e| unfinished(failed(e, Stage::RestoreConfig)))?;
        }
        Ok(Outcome {
            erase_reply: Some(erase_reply),
            cancelled,
            config: Some(config),
            warning: None,
        })
    })
}

/// What the screen shows and how fast the slots play, and slots given up. Emptying a slot is a
/// settings write and nothing else: its frames stay in the flash, uncounted. Slot 0 can be
/// emptied only together with slot 1, which would otherwise be looked for in the wrong place.
pub struct SlotSettings {
    pub show: DisplayMode,
    pub interval_ms: u16,
    pub empty: [bool; 2],
}

/// 5.2 for the image slots' settings; clearing both counts is the end of 5.6.
pub fn write_slot_settings<T: Transport>(
    link: &mut Link<T>,
    hooks: &mut Hooks,
    settings: &SlotSettings,
) -> Result<Done, Failure> {
    run(link, |link| {
        (hooks.progress)(Progress::Stage(Stage::ReadConfig));
        let current = read_config(link, Stage::ReadConfig)?;
        let (have0, have1) = current.slot_frames();
        let (n0, n1) = (
            if settings.empty[0] { 0 } else { have0 },
            if settings.empty[1] { 0 } else { have1 },
        );
        let refuse = |why: &str| Err(Failure::at(UsbError::Invalid(why.into()), Stage::Preflight));
        if n0 != have0 && n1 != 0 {
            return refuse(
                "image slot 1 starts where slot 0 ends, so slot 0 can't be emptied while slot 1 is kept",
            );
        }
        match settings.show {
            DisplayMode::Slot0 if n0 == 0 => {
                return refuse("the screen can't show image slot 0 with no frames in it");
            }
            DisplayMode::Slot1 if n1 == 0 => {
                return refuse("the screen can't show image slot 1 with no frames in it");
            }
            _ => {}
        }
        save_backup(hooks, &current)?;

        (hooks.progress)(Progress::Stage(Stage::WriteConfig));
        let mut new = current;
        new.set_display_mode(settings.show);
        new.set_frame_interval_ms(settings.interval_ms);
        new.set_slot_frames(n0, n1);
        let failed = |e, stage| Failure::at(e, stage).changed(true).with_backup(current);
        let sent = put_config(link, hooks, &new, current.tail())
            .map_err(|e| failed(e, Stage::WriteConfig))?;
        (hooks.progress)(Progress::Stage(Stage::VerifyConfig));
        let back = verify_config(link, &sent, "settings after the write")
            .map_err(|e| failed(e, Stage::VerifyConfig))?;
        Ok(Outcome {
            config: Some(back),
            ..Outcome::default()
        })
    })
}
