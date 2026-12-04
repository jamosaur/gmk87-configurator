//! The background thread that does all device work for the GUI (spec section 7.10).
//!
//! Jobs run one at a time. For each the thread opens the keyboard, discards stale reports, runs
//! the operation and closes the device again: nothing is held between jobs, so a replug in
//! between needs no handling.

use super::link::{Confirmed, Link};
use super::ops::{
    self, Done, Failure, Hooks, Progress, Slot0Upload, SlotSettings, SlotUpload, Stage,
};
use super::record::{ClockTime, ConfigRecord, DeviceBlock, DisplayMode};
use super::transport::{Found, Opened};
use super::update::{self, Flashed, Release, Running, UpdateFailure, UpdateHooks, UpdateProgress};
use super::via::{
    self, Dialect, KeyChange, Keymap, MacroBuffer, MatrixState, OpenedVia, ViaError, ViaHooks,
    ViaLink, ViaProgress,
};
use super::{Frame, UsbError, backup};
use crate::artwork::Artwork;
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

pub enum Job {
    /// Read the device block and the settings. Changes nothing.
    ReadInfo,
    /// Change settings; the keyboard's clock is set to the time now as well.
    WriteConfig(Box<dyn Fn(&mut ConfigRecord) + Send>),
    RestoreConfig(ConfigRecord),
    ReplaceClock(Box<Artwork>, Confirmed),
    ReplaceStartup(Vec<Frame>, Confirmed),
    /// Both slots (spec section 5.6). Run on a keyboard by its owner.
    UploadSlots {
        slot0: Vec<Frame>,
        slot1: Vec<Frame>,
        show: DisplayMode,
        interval_ms: u16,
        ok: Confirmed,
    },
    /// Slot 0 alone, slot 1 kept. Never run on hardware (spec section 5.6.1).
    ReplaceSlot0 {
        frames: Vec<Frame>,
        show: DisplayMode,
        interval_ms: u16,
        ok: Confirmed,
    },
    /// What the screen shows, the slots' pace, and slots given up: a settings write.
    SlotSettings(SlotSettings),
    /// Work on the VIA interface. It runs on this same thread, so never beside a screen job:
    /// during a screen-flash erase the keyboard answers nothing (`specs/via-comms.md` 2.5).
    Via(ViaJob),
    /// Work on the firmware update interface.
    Update(UpdateJob),
}

/// Jobs on the update interface (`usb::update`). A flash of V0111 has been run on a keyboard
/// by its owner.
pub enum UpdateJob {
    /// Asks which firmware build the keyboard runs. Changes nothing.
    Identify,
    /// Replaces the firmware with one of the vendor's builds, then waits for the keyboard to
    /// restart. It cannot be cancelled: stopping halfway gains nothing, the keyboard keeps its
    /// firmware either way.
    Flash(Release, Confirmed),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateEvent {
    Progress(UpdateProgress),
    Identified(Running),
    /// The keyboard accepted the image. `now` is the version in the USB device list once it
    /// was back, `None` when it had not come back in time.
    Flashed {
        flashed: Flashed,
        now: Option<u16>,
    },
    Failed(UpdateFailure),
}

/// How the worker reaches the update interface.
pub struct UpdateAccess {
    pub open: Open,
    /// The update interface of every connected keyboard, from the device list. Opens nothing.
    pub find: Box<dyn Fn() -> Result<Vec<Found>, UsbError> + Send>,
}

impl UpdateAccess {
    /// For a worker that is given no update interface: every update job fails as "not found".
    pub fn none() -> UpdateAccess {
        UpdateAccess {
            open: Box::new(|| Err(UsbError::NotFound)),
            find: Box::new(|| Ok(Vec::new())),
        }
    }

    /// The real keyboard.
    pub fn usb() -> UpdateAccess {
        UpdateAccess {
            open: Box::new(update::transport::open),
            find: Box::new(update::transport::find),
        }
    }
}

/// Jobs on the VIA interface.
pub enum ViaJob {
    ReadKeymap,
    /// Writes the keys that differ, each read back. `no_fn` confirms a change that takes the
    /// last Fn key off the base layer.
    ChangeKeys {
        changes: Vec<KeyChange>,
        no_fn: Option<Confirmed>,
    },
    ReadMacros,
    WriteMacros(Box<MacroBuffer>, Confirmed),
    /// Polls the key matrix until cancelled, with an event for every change.
    WatchMatrix,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViaEvent {
    Progress(ViaProgress),
    /// A `ReadKeymap` job finished, or a `ChangeKeys` job: the map as it is now.
    Keymap {
        dialect: Dialect,
        keymap: Box<Keymap>,
        written: bool,
    },
    Macros {
        dialect: Dialect,
        macros: Box<MacroBuffer>,
    },
    /// The macros were written, read back and matched.
    MacrosWritten {
        dialect: Dialect,
        macros: Box<MacroBuffer>,
    },
    Matrix(MatrixState),
    /// The key matrix is no longer watched.
    MatrixEnded,
    Failed(ViaError),
    /// The keyboard was unplugged and plugged back in after a macro write that was cut short:
    /// macros can be written again.
    MacroWritesUsable,
}

/// Finds and opens the keyboard's VIA interface for one job.
pub type OpenVia = Box<dyn Fn() -> Result<OpenedVia, UsbError> + Send>;

/// How the worker reaches the VIA interface.
pub struct ViaAccess {
    pub open: OpenVia,
    /// Whether a keyboard's VIA interface is in the device list. Opens nothing.
    pub present: Box<dyn Fn() -> Result<bool, UsbError> + Send>,
}

impl ViaAccess {
    /// For a worker that is given no VIA interface: every VIA job fails as "not found".
    pub fn none() -> ViaAccess {
        ViaAccess {
            open: Box::new(|| Err(UsbError::NotFound)),
            present: Box::new(|| Ok(false)),
        }
    }

    /// The real keyboard.
    pub fn usb() -> ViaAccess {
        ViaAccess {
            open: Box::new(via::transport::open),
            present: Box::new(via::transport::present),
        }
    }
}

/// What a read of the keyboard returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub device: DeviceBlock,
    pub config: ConfigRecord,
    /// What the USB device list says, when the keyboard is a USB device.
    pub usb: Option<Found>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Progress(Progress),
    /// A `ReadInfo` job finished.
    Info(Info),
    /// Any other job finished.
    Done(Done),
    Failed(Failure),
    Via(ViaEvent),
    Update(UpdateEvent),
}

/// Finds and opens the keyboard for one job.
pub type Open = Box<dyn Fn() -> Result<Opened, UsbError> + Send>;
/// Called after every event, from the worker thread, so the GUI looks at its receiver.
pub type Wake = Arc<dyn Fn() + Send + Sync>;
/// The local time: the GUI's business, since `std` has no local clock.
pub type Now = Box<dyn Fn() -> ClockTime + Send>;

pub struct Worker {
    jobs: Option<Sender<Job>>,
    pub events: Receiver<Event>,
    cancel: Arc<AtomicBool>,
    closing: Arc<AtomicBool>,
    /// Jobs submitted and not yet finished.
    unfinished: Arc<AtomicUsize>,
    thread: Option<JoinHandle<()>>,
}

/// How often the device list is looked at while macro writes wait for a replug.
const REPLUG_POLL: Duration = Duration::from_millis(500);
/// After an update: how often the device list is looked at, how long the keyboard may take to
/// leave it, and how long to be back.
const RESTART_POLL: Duration = Duration::from_millis(100);
const RESTART_LEAVE: Duration = Duration::from_secs(4);
const RESTART_LIMIT: Duration = Duration::from_secs(25);

struct Context {
    open: Open,
    via: ViaAccess,
    update: UpdateAccess,
    /// A macro write was cut short: none is started until the keyboard has gone and come back.
    macros_blocked: Cell<bool>,
    /// The keyboard was seen to be gone since then.
    seen_gone: Cell<bool>,
    wake: Wake,
    now: Now,
    backup_dir: PathBuf,
    events: Sender<Event>,
    cancel: Arc<AtomicBool>,
    /// The worker is being dropped: a job that would run for ever ends.
    closing: Arc<AtomicBool>,
}

impl Worker {
    /// Starts the thread without a VIA interface. Backups of the settings go to `backup_dir`.
    pub fn spawn(open: Open, wake: Wake, backup_dir: PathBuf, now: Now) -> Worker {
        Worker::spawn_with_via(open, ViaAccess::none(), wake, backup_dir, now)
    }

    /// Starts the thread. Backups of the settings, the key map and the macros go to `backup_dir`.
    pub fn spawn_with_via(
        open: Open,
        via: ViaAccess,
        wake: Wake,
        backup_dir: PathBuf,
        now: Now,
    ) -> Worker {
        Worker::spawn_all(open, via, UpdateAccess::none(), wake, backup_dir, now)
    }

    /// Starts the thread with every interface of the keyboard.
    pub fn spawn_all(
        open: Open,
        via: ViaAccess,
        update: UpdateAccess,
        wake: Wake,
        backup_dir: PathBuf,
        now: Now,
    ) -> Worker {
        let (jobs, job_queue) = channel::<Job>();
        let (events, event_queue) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let closing = Arc::new(AtomicBool::new(false));
        let unfinished = Arc::new(AtomicUsize::new(0));
        let macros_blocked = Cell::new(via::backup::macro_block(&backup_dir));
        let ctx = Context {
            open,
            via,
            update,
            macros_blocked,
            seen_gone: Cell::new(false),
            wake,
            now,
            backup_dir,
            events,
            cancel: cancel.clone(),
            closing: closing.clone(),
        };
        let counter = unfinished.clone();
        let thread = std::thread::Builder::new()
            .name("gmk87-usb".into())
            .spawn(move || {
                loop {
                    let job = if ctx.macros_blocked.get() {
                        match job_queue.recv_timeout(REPLUG_POLL) {
                            Ok(job) => job,
                            Err(RecvTimeoutError::Timeout) => {
                                ctx.watch_for_replug();
                                continue;
                            }
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match job_queue.recv() {
                            Ok(job) => job,
                            Err(_) => break,
                        }
                    };
                    ctx.cancel.store(false, Ordering::SeqCst);
                    let event = ctx.run(job);
                    counter.fetch_sub(1, Ordering::SeqCst);
                    let _ = ctx.events.send(event);
                    (ctx.wake)();
                }
            })
            .expect("starting the USB thread");
        Worker {
            jobs: Some(jobs),
            events: event_queue,
            cancel,
            closing,
            unfinished,
            thread: Some(thread),
        }
    }

    pub fn submit(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            self.unfinished.fetch_add(1, Ordering::SeqCst);
            if jobs.send(job).is_err() {
                self.unfinished.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }

    /// A job is running or waiting.
    pub fn busy(&self) -> bool {
        self.unfinished.load(Ordering::SeqCst) > 0
    }

    /// Asks the running job to stop between data packets. It still ends its session and puts
    /// the settings back.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// Waits for the queued jobs, closing steps included. Dropping the worker does the same.
    pub fn shutdown(self) {}
}

impl Drop for Worker {
    fn drop(&mut self) {
        // The thread ends when the job queue closes; a running job is never cut off, because
        // stopping halfway leaves the screen frozen. The key matrix watch only reads and would
        // never end by itself: it stops between two reads.
        self.closing.store(true, Ordering::SeqCst);
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Context {
    fn send(&self, event: ViaEvent) {
        let _ = self.events.send(Event::Via(event));
        (self.wake)();
    }

    /// While macro writes are blocked: the block ends when the keyboard has been seen to be
    /// gone and is there again. Reads the device list only.
    fn watch_for_replug(&self) {
        match (self.via.present)() {
            Ok(false) => self.seen_gone.set(true),
            Ok(true) if self.seen_gone.get() => {
                self.macros_blocked.set(false);
                self.seen_gone.set(false);
                via::backup::clear_macro_block(&self.backup_dir);
                self.send(ViaEvent::MacroWritesUsable);
            }
            _ => {}
        }
    }

    fn run_via(&self, job: ViaJob) -> ViaEvent {
        if matches!(job, ViaJob::WriteMacros(..)) && self.macros_blocked.get() {
            return ViaEvent::Failed(ViaError::MacroWritesBlocked);
        }
        let opened = match (self.via.open)() {
            Ok(opened) => opened,
            Err(e) => return ViaEvent::Failed(e.into()),
        };
        let mut link = match ViaLink::new(opened.transport, opened.firmware_version) {
            Ok(link) => link,
            Err(e) => return ViaEvent::Failed(e),
        };
        let mut progress = |p| self.send(ViaEvent::Progress(p));
        let mut save_keymap = |keymap: &Keymap, dialect: Dialect| {
            via::backup::save_keymap(&self.backup_dir, keymap, dialect, (self.now)()).map(drop)
        };
        let mut save_macros = |macros: &MacroBuffer, dialect: Dialect| {
            via::backup::save_macros(&self.backup_dir, macros, dialect, (self.now)()).map(drop)
        };
        let mut hooks = ViaHooks {
            progress: &mut progress,
            cancel: &self.cancel,
            save_keymap: &mut save_keymap,
            save_macros: &mut save_macros,
        };
        let result = match job {
            ViaJob::ReadKeymap => {
                via::ops::read_keymap(&mut link, &mut hooks).map(|(dialect, keymap)| {
                    ViaEvent::Keymap {
                        dialect,
                        keymap: Box::new(keymap),
                        written: false,
                    }
                })
            }
            ViaJob::ChangeKeys { changes, no_fn } => via::ops::change_keys(
                &mut link, &mut hooks, &changes, no_fn,
            )
            .map(|(dialect, keymap)| ViaEvent::Keymap {
                dialect,
                keymap: Box::new(keymap),
                written: true,
            }),
            ViaJob::ReadMacros => {
                via::ops::read_macros(&mut link, &mut hooks).map(|(dialect, macros)| {
                    ViaEvent::Macros {
                        dialect,
                        macros: Box::new(macros),
                    }
                })
            }
            ViaJob::WriteMacros(image, ok) => {
                let result = via::ops::write_macros(&mut link, &mut hooks, &image, ok);
                if matches!(result, Err(ViaError::MacroSessionBroken(_))) {
                    // On disk first: the block must outlive this program.
                    via::backup::set_macro_block(&self.backup_dir);
                    self.macros_blocked.set(true);
                    self.seen_gone.set(false);
                }
                result.map(|dialect| ViaEvent::MacrosWritten {
                    dialect,
                    macros: image,
                })
            }
            ViaJob::WatchMatrix => self.watch_matrix(&mut link),
        };
        result.unwrap_or_else(ViaEvent::Failed)
    }

    /// 5.10: polls until cancelled, or until the keyboard stops answering.
    fn watch_matrix(
        &self,
        link: &mut ViaLink<Box<dyn via::ViaTransport + Send>>,
    ) -> Result<ViaEvent, ViaError> {
        via::ops::detect(link)?;
        let mut last = None;
        while !self.cancel.load(Ordering::Relaxed) && !self.closing.load(Ordering::Relaxed) {
            let state = via::ops::read_matrix(link)?;
            // A knob step shows in one reply: every reply that has one is passed on.
            if last != Some(state) || state.knob().is_some() {
                self.send(ViaEvent::Matrix(state));
                last = Some(state);
            }
            link.pause(via::MATRIX_POLL);
        }
        Ok(ViaEvent::MatrixEnded)
    }

    fn run_update(&self, job: UpdateJob) -> UpdateEvent {
        let opened = match (self.update.open)() {
            Ok(opened) => opened,
            Err(e) => return UpdateEvent::Failed(UpdateFailure::at(e, update::Step::Connect)),
        };
        let mut transport = opened.transport;
        let send = |event| {
            let _ = self.events.send(Event::Update(event));
            (self.wake)();
        };
        match job {
            UpdateJob::Identify => match update::identify(&mut transport) {
                Ok(running) => UpdateEvent::Identified(running),
                Err(failure) => UpdateEvent::Failed(failure),
            },
            UpdateJob::Flash(release, ok) => {
                let mut progress = |p| send(UpdateEvent::Progress(p));
                let result = update::flash(
                    &mut transport,
                    release,
                    &mut UpdateHooks {
                        progress: &mut progress,
                    },
                    ok,
                );
                // The keyboard restarts: the interface that was open is no more.
                drop(transport);
                match result {
                    Ok(flashed) => {
                        send(UpdateEvent::Progress(UpdateProgress::Restarting));
                        UpdateEvent::Flashed {
                            flashed,
                            now: self.await_restart(),
                        }
                    }
                    Err(failure) => UpdateEvent::Failed(failure),
                }
            }
        }
    }

    /// After an accepted update the keyboard leaves USB and comes back running the new
    /// firmware. Reads the device list only. Returns the version it is listed with.
    fn await_restart(&self) -> Option<u16> {
        let began = std::time::Instant::now();
        let mut left = false;
        while began.elapsed() < RESTART_LIMIT {
            match (self.update.find)() {
                Ok(found) if found.is_empty() => left = true,
                // Back, or never seen to leave: a restart can be quicker than a look.
                Ok(found) if left || began.elapsed() >= RESTART_LEAVE => {
                    return found.first().map(|f| f.firmware_version);
                }
                _ => {}
            }
            std::thread::sleep(RESTART_POLL);
        }
        None
    }

    fn run(&self, job: Job) -> Event {
        let job = match job {
            Job::Via(job) => return Event::Via(self.run_via(job)),
            Job::Update(job) => return Event::Update(self.run_update(job)),
            job => job,
        };
        let opened = match (self.open)() {
            Ok(opened) => opened,
            Err(e) => return Event::Failed(Failure::at(e, Stage::Connect)),
        };
        let mut link = match Link::new(opened.transport) {
            Ok(link) => link,
            Err(e) => return Event::Failed(Failure::at(e, Stage::Connect)),
        };

        // Cut short, the startup operation leaves both frame counts at 0 and the slot 0 one
        // leaves slot 1's, so their backup is marked as waiting to be restored until the job
        // has come to a good end.
        let marks_pending = matches!(job, Job::ReplaceStartup(..) | Job::ReplaceSlot0 { .. });
        let mut progress = |p| {
            let _ = self.events.send(Event::Progress(p));
            (self.wake)();
        };
        let mut save_backup = |record: &ConfigRecord| {
            let file = backup::save(&self.backup_dir, record, (self.now)())?;
            if marks_pending {
                backup::set_pending(&self.backup_dir, &file)?;
            }
            Ok(())
        };
        let mut hooks = Hooks {
            progress: &mut progress,
            cancel: &self.cancel,
            now: &*self.now,
            save_backup: &mut save_backup,
        };

        let clears_pending = marks_pending || matches!(job, Job::RestoreConfig(_));
        let result = match job {
            Job::ReadInfo => {
                return match ops::read_info(&mut link) {
                    Ok((device, config)) => Event::Info(Info {
                        device,
                        config,
                        usb: opened.found,
                    }),
                    Err(e) => Event::Failed(Failure::at(e, Stage::ReadConfig)),
                };
            }
            Job::WriteConfig(edit) => ops::write_config(&mut link, &mut hooks, &*edit),
            Job::RestoreConfig(record) => ops::restore_config(&mut link, &mut hooks, &record),
            Job::ReplaceClock(art, ok) => {
                ops::replace_clock_artwork(&mut link, &mut hooks, &art, ok)
            }
            Job::ReplaceStartup(frames, ok) => {
                ops::replace_startup_animation(&mut link, &mut hooks, &frames, ok)
            }
            Job::UploadSlots {
                slot0,
                slot1,
                show,
                interval_ms,
                ok,
            } => {
                let upload = SlotUpload {
                    slot0: &slot0,
                    slot1: &slot1,
                    show,
                    interval_ms,
                };
                ops::upload_slot_images(&mut link, &mut hooks, &upload, ok)
            }
            Job::ReplaceSlot0 {
                frames,
                show,
                interval_ms,
                ok,
            } => {
                let upload = Slot0Upload {
                    frames: &frames,
                    show,
                    interval_ms,
                };
                ops::replace_slot0_images(&mut link, &mut hooks, &upload, ok)
            }
            Job::SlotSettings(settings) => {
                ops::write_slot_settings(&mut link, &mut hooks, &settings)
            }
            Job::Via(_) | Job::Update(_) => unreachable!("handled above"),
        };
        match result {
            Ok(done) => {
                if clears_pending {
                    backup::clear_pending(&self.backup_dir);
                }
                Event::Done(done)
            }
            Err(failure) => {
                if marks_pending && !failure.config_changed {
                    backup::clear_pending(&self.backup_dir);
                }
                Event::Failed(failure)
            }
        }
    }
}
