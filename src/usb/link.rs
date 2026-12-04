//! Exchanges with the keyboard: one request, one checked reply (spec sections 2.5, 4 and 6).

use super::packet::{Command, Packet, Reply, check_reply};
use super::record::{ConfigRecord, DeviceBlock};
use super::{
    BLOCK, CLOCK_AREA, CONFIG_WRITE_LEN, MAX_PAYLOAD, RECORD_LEN, SLOT_CAPACITY, STARTUP_AREA,
    Transport, UsbError,
};
use std::time::{Duration, Instant};

/// Reads when a connection opens, to discard replies left by an aborted exchange.
pub const DRAIN_TIMEOUT: Duration = Duration::from_millis(50);
/// More stale reports than this means something else is talking to the keyboard.
pub const DRAIN_LIMIT: usize = 16;
/// Replies that need no erase come after 2-4 ms.
pub const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// Replies to the three erasing packets. Measured: 1.4 s for the clock's 4 blocks, 11.7 s for
/// the startup animation's 34. On a timeout the program only stops, so a long wait costs nothing.
pub const ERASE_TIMEOUT: Duration = Duration::from_secs(120);
/// Between the last data or config packet and the closing `0x02`.
pub const FINISH_PAUSE: Duration = Duration::from_millis(100);
/// After a config write, before it is read back.
pub const CONFIG_PAUSE: Duration = Duration::from_millis(200);
/// After the first slot data packet, as the vendor tool waits.
pub const FIRST_SLOT_PAUSE: Duration = Duration::from_millis(500);

/// Proof at the call site that the user agreed to an erase. Made only by the GUI's confirm dialog.
#[derive(Clone, Copy, Debug)]
pub struct Confirmed(());

impl Confirmed {
    pub fn by_user() -> Confirmed {
        Confirmed(())
    }
}

/// A connection to the keyboard. It owns the transport and is the only code that writes to it:
/// there is one method per kind of packet, each with the firmware's missing bounds built in, and
/// none that takes a command byte. After the first missing, unexpected or rejecting reply it
/// refuses to send anything more.
pub struct Link<T: Transport> {
    t: T,
    acknowledged: u64,
    stopped: bool,
}

impl<T: Transport> Link<T> {
    /// Takes the transport and discards any reports waiting on it.
    pub fn new(mut t: T) -> Result<Link<T>, UsbError> {
        let mut stale = 0;
        while t.read(DRAIN_TIMEOUT)?.is_some() {
            stale += 1;
            if stale > DRAIN_LIMIT {
                return Err(UsbError::Io(format!(
                    "more than {DRAIN_LIMIT} unexpected reports were waiting: is another program talking to the keyboard?"
                )));
            }
        }
        Ok(Link {
            t,
            acknowledged: 0,
            stopped: false,
        })
    }

    /// Requests answered as expected so far.
    pub fn acknowledged(&self) -> u64 {
        self.acknowledged
    }

    /// An exchange failed: nothing more will be sent.
    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    pub fn transport(&self) -> &T {
        &self.t
    }

    pub fn into_transport(self) -> T {
        self.t
    }

    pub(super) fn pause(&mut self, d: Duration) {
        self.t.pause(d);
    }

    fn exchange(
        &mut self,
        cmd: Command,
        pos: u32,
        payload: &[u8],
        timeout: Duration,
    ) -> Result<Reply, UsbError> {
        if self.stopped {
            return Err(UsbError::Stopped);
        }
        let packet = Packet::new(cmd, pos, payload)?;
        let result = (|| {
            self.t.write(packet.bytes())?;
            let sent_at = Instant::now();
            match self.t.read(timeout)? {
                None => Err(UsbError::NoReply {
                    sent: packet.header(),
                    waited: sent_at.elapsed().max(timeout),
                }),
                Some(got) => check_reply(&packet, cmd, &got),
            }
        })();
        match &result {
            Ok(_) => self.acknowledged += 1,
            // Safety rule 4: never send again, not even the closing packet.
            Err(_) => self.stopped = true,
        }
        result
    }

    fn echo(
        &mut self,
        cmd: Command,
        pos: u32,
        payload: &[u8],
        timeout: Duration,
    ) -> Result<(), UsbError> {
        match self.exchange(cmd, pos, payload, timeout)? {
            Reply::Echo => Ok(()),
            Reply::Data(_) => unreachable!("only the two read commands return data"),
        }
    }

    fn read_block(&mut self, cmd: Command) -> Result<[u8; RECORD_LEN], UsbError> {
        let mut out = [0u8; RECORD_LEN];
        for pos in (0..RECORD_LEN).step_by(4) {
            match self.exchange(cmd, pos as u32, &[0; 4], REPLY_TIMEOUT)? {
                Reply::Data(d) => out[pos..pos + 4].copy_from_slice(&d),
                Reply::Echo => unreachable!("a read command returns data"),
            }
        }
        Ok(out)
    }

    /// The settings record: sixteen `0x05` exchanges. Changes nothing on the keyboard.
    pub fn read_config(&mut self) -> Result<ConfigRecord, UsbError> {
        self.read_block(Command::ReadConfig).map(ConfigRecord)
    }

    /// The device block: sixteen `0x03` exchanges. Changes nothing on the keyboard.
    pub fn read_device_block(&mut self) -> Result<DeviceBlock, UsbError> {
        self.read_block(Command::ReadDevice).map(DeviceBlock)
    }

    /// `0x01`: turns on the firmware's fast receive path.
    pub(super) fn start(&mut self) -> Result<(), UsbError> {
        self.echo(Command::Start, 0, &[], REPLY_TIMEOUT)
    }

    /// A 100 ms pause, then `0x02`: ends a session and lets the screen run again.
    pub(super) fn finish(&mut self) -> Result<(), UsbError> {
        self.pause(FINISH_PAUSE);
        self.echo(Command::Finish, 0, &[], REPLY_TIMEOUT)
    }

    /// `0x01`, `0x06` with the 50 bytes at position 0, 100 ms, `0x02`, 200 ms. The caller has
    /// saved a backup and built the payload from a record it just read.
    pub(super) fn write_config_raw(
        &mut self,
        payload: &[u8; CONFIG_WRITE_LEN],
    ) -> Result<(), UsbError> {
        if payload[0] > 1 {
            return Err(UsbError::Invalid(format!(
                "record byte 0 is {:#04x}; the keyboard takes only 0 or 1",
                payload[0]
            )));
        }
        self.start()?;
        self.echo(Command::WriteConfig, 0, payload, REPLY_TIMEOUT)?;
        self.finish()?;
        self.pause(CONFIG_PAUSE);
        Ok(())
    }

    /// `0x24` at position 0: erases blocks 0-3, freezes the screen and programs `first`, bytes
    /// 0..56 of the blob. Sent once per upload and never again. Returns how long the reply took.
    pub(super) fn erase_clock_and_begin(
        &mut self,
        first: &[u8; MAX_PAYLOAD],
        _ok: Confirmed,
    ) -> Result<Duration, UsbError> {
        let sent_at = Instant::now();
        self.echo(Command::ClockData, 0, first, ERASE_TIMEOUT)?;
        Ok(sent_at.elapsed())
    }

    /// `0x24` after the erase: `0 < pos` and `pos + len <= 0x40000`.
    pub(super) fn clock_data(&mut self, pos: u32, data: &[u8]) -> Result<(), UsbError> {
        check_data("clock", pos, data, CLOCK_AREA)?;
        self.echo(Command::ClockData, pos, data, REPLY_TIMEOUT)
    }

    /// `0x22` at position 0: erases the startup animation's blocks 4-37, and after them one
    /// block for every frame the settings say the image slots hold. So this reads the settings
    /// first and sends nothing unless both counts are 0 and `check` accepts the record too. The
    /// only code that builds this packet. Returns the record read and how long the reply took.
    pub(super) fn erase_startup_and_begin(
        &mut self,
        first: &[u8; MAX_PAYLOAD],
        check: impl FnOnce(&ConfigRecord) -> Result<(), UsbError>,
        _ok: Confirmed,
    ) -> Result<(ConfigRecord, Duration), UsbError> {
        let record = self.read_config()?;
        let (slot0, slot1) = record.slot_frames();
        if slot0 != 0 || slot1 != 0 {
            return Err(UsbError::Mismatch {
                what: "slot frame counts before the startup erase",
                expected: vec![0, 0],
                got: vec![slot0, slot1],
            });
        }
        check(&record)?;
        let sent_at = Instant::now();
        self.echo(Command::StartupData, 0, first, ERASE_TIMEOUT)?;
        Ok((record, sent_at.elapsed()))
    }

    /// `0x22` after the erase: `0 < pos` and `pos + len <= 0x220000`, an offset into the startup
    /// area.
    pub(super) fn startup_data(&mut self, pos: u32, data: &[u8]) -> Result<(), UsbError> {
        check_data("startup", pos, data, STARTUP_AREA)?;
        self.echo(Command::StartupData, pos, data, REPLY_TIMEOUT)
    }

    /// `0x23`: erases the blocks of both image slots, as many as the settings count. The reply
    /// comes when the erase is done. Returns how long that took.
    pub(super) fn erase_slots(&mut self, _ok: Confirmed) -> Result<Duration, UsbError> {
        let sent_at = Instant::now();
        self.echo(Command::EraseSlots, 0, &[], ERASE_TIMEOUT)?;
        Ok(sent_at.elapsed())
    }

    /// `0x21`: `pos + len <= frames * 0x10000`, an offset into the slot area, where `frames` is
    /// the number of frames in both slots together. Position 0 is ordinary here.
    pub(super) fn slot_data(
        &mut self,
        pos: u32,
        data: &[u8],
        frames: usize,
    ) -> Result<(), UsbError> {
        if frames > SLOT_CAPACITY {
            return Err(UsbError::Invalid(format!(
                "{frames} frames: the slots hold {SLOT_CAPACITY}"
            )));
        }
        check_bounds("slot", pos, data, frames as u32 * BLOCK)?;
        self.echo(Command::SlotData, pos, data, REPLY_TIMEOUT)
    }
}

fn check_bounds(what: &str, pos: u32, data: &[u8], end: u32) -> Result<(), UsbError> {
    if data.is_empty() || data.len() > MAX_PAYLOAD {
        return Err(UsbError::Invalid(format!(
            "a {what} data packet carries 1-{MAX_PAYLOAD} bytes, not {}",
            data.len()
        )));
    }
    if u64::from(pos) + data.len() as u64 > u64::from(end) {
        return Err(UsbError::Invalid(format!(
            "{what} data at {pos:#x} + {} runs past the end of its area ({end:#x})",
            data.len()
        )));
    }
    Ok(())
}

/// Bounds for the two commands whose position-0 packet erases: that packet has its own method.
fn check_data(what: &str, pos: u32, data: &[u8], end: u32) -> Result<(), UsbError> {
    if pos == 0 {
        return Err(UsbError::Invalid(format!(
            "{what} data at position 0 would erase again"
        )));
    }
    check_bounds(what, pos, data, end)
}
