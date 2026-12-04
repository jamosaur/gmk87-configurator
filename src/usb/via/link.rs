//! Exchanges on the VIA interface (sections 2.5 and 7.9): one request, one checked reply.
//!
//! [`ViaLink`] owns the transport and is the only code that writes to it. Its methods are the
//! commands, with the bounds the firmware does not enforce built in. Nothing here takes a
//! command byte.

use super::keycode::CheckedKeycode;
use super::keymap::{KeyAddr, MatrixState};
use super::packet::{ViaCommand, ViaPacket, check_reply};
use super::transport::ViaTransport;
use super::{
    DATA_MAX, DRAIN_LIMIT, DRAIN_TIMEOUT, Dialect, Firmware, LAYER_BYTES, LAYERS, MACRO_BYTES,
    MACRO_COUNT, Op, PACKET_LEN,
};
use super::{REPLY_TIMEOUT, ViaError, allows};
use crate::usb::UsbError;
use std::time::Instant;

pub struct ViaLink<T: ViaTransport> {
    t: T,
    firmware: Firmware,
    protocol: Option<u8>,
    exchanges: u64,
    stopped: bool,
}

/// The bits 4 .. 4 + size: the data bytes of a read's reply.
fn data_bits(size: u8) -> u32 {
    (((1u64 << size) - 1) << 4) as u32
}

impl<T: ViaTransport> ViaLink<T> {
    /// Discards what a program before this one left unread. More than a handful of stale
    /// reports means another program is using the interface.
    pub fn new(mut t: T, firmware_version: u16) -> Result<ViaLink<T>, ViaError> {
        let mut stale = 0;
        while t.read(DRAIN_TIMEOUT)?.is_some() {
            stale += 1;
            if stale > DRAIN_LIMIT {
                return Err(UsbError::Io(
                    "the keyboard keeps sending on its VIA interface: another program (the VIA app?) is using it".into(),
                )
                .into());
            }
        }
        Ok(ViaLink {
            t,
            firmware: Firmware::from_bcd(firmware_version),
            protocol: None,
            exchanges: 0,
            stopped: false,
        })
    }

    pub fn firmware(&self) -> Firmware {
        self.firmware
    }

    /// Exchanges that got their expected reply.
    pub fn exchanges(&self) -> u64 {
        self.exchanges
    }

    pub fn pause(&mut self, d: std::time::Duration) {
        self.t.pause(d)
    }

    /// Ends the connection and hands the transport back.
    pub fn into_transport(self) -> T {
        self.t
    }

    fn require(&self, op: Op, what: &'static str) -> Result<(), ViaError> {
        if allows(self.firmware, op) {
            Ok(())
        } else {
            Err(ViaError::Firmware {
                version: self.firmware.bcd(),
                what,
            })
        }
    }

    fn exchange(
        &mut self,
        cmd: ViaCommand,
        args: &[u8],
        may_change: u32,
    ) -> Result<[u8; PACKET_LEN], ViaError> {
        if self.stopped {
            return Err(UsbError::Stopped.into());
        }
        let result = (|| {
            let p = ViaPacket::new(cmd, args)?;
            self.t.write(p.bytes())?;
            let t0 = Instant::now();
            match self.t.read(REPLY_TIMEOUT)? {
                None => Err(UsbError::NoReply {
                    sent: p.head(),
                    waited: t0.elapsed().max(REPLY_TIMEOUT),
                }
                .into()),
                Some(got) => check_reply(&p, &got, may_change),
            }
        })();
        match &result {
            Ok(_) => self.exchanges += 1,
            // Nothing was sent.
            Err(ViaError::Usb(UsbError::Invalid(_))) => {}
            // Never send again on this link.
            Err(_) => self.stopped = true,
        }
        result
    }

    /// `01`. The one command that has been sent to a keyboard.
    pub fn protocol_version(&mut self) -> Result<Dialect, ViaError> {
        let reply = self.exchange(ViaCommand::ProtocolVersion, &[], 1 << 2)?;
        if self.firmware == Firmware::V0104 && reply[2] != 9 {
            self.stopped = true;
            return Err(ViaError::OutOfRange {
                what: "the protocol version of firmware V0104",
                got: vec![reply[2]],
            });
        }
        self.protocol = Some(reply[2]);
        Ok(Dialect {
            firmware: self.firmware,
            protocol: reply[2],
        })
    }

    /// `02`. Changes nothing but the two knob bits, which a reply carries once.
    pub fn matrix_state(&mut self) -> Result<MatrixState, ViaError> {
        let reply = self.exchange(ViaCommand::MatrixState, &[0x03], !1)?;
        let fits = match self.firmware {
            Firmware::V0104 => reply[1] == 0x03,
            Firmware::V0111 | Firmware::V0112 => reply[1] == 0x04,
            Firmware::Other(_) => matches!(reply[1], 0x03 | 0x04),
        };
        if !fits {
            self.stopped = true;
            return Err(ViaError::OutOfRange {
                what: "the key matrix state",
                got: reply[..2].to_vec(),
            });
        }
        Ok(MatrixState(reply[2..].try_into().expect("30 of 32 bytes")))
    }

    fn constant(
        &mut self,
        cmd: ViaCommand,
        bits: u32,
        want: &[u8],
        what: &'static str,
    ) -> Result<(), ViaError> {
        let reply = self.exchange(cmd, &[], bits)?;
        if &reply[1..1 + want.len()] != want {
            self.stopped = true;
            return Err(ViaError::OutOfRange {
                what,
                got: reply[1..1 + want.len()].to_vec(),
            });
        }
        Ok(())
    }

    /// `11`. The answer must be 4.
    pub fn layer_count(&mut self) -> Result<(), ViaError> {
        self.constant(
            ViaCommand::LayerCount,
            1 << 1,
            &[LAYERS as u8],
            "the number of layers",
        )
    }

    /// `0C`. The answer must be 16.
    pub fn macro_count(&mut self) -> Result<(), ViaError> {
        self.constant(
            ViaCommand::MacroCount,
            1 << 1,
            &[MACRO_COUNT as u8],
            "the number of macros",
        )
    }

    /// `0D`. The answer must be 512.
    pub fn macro_buffer_size(&mut self) -> Result<(), ViaError> {
        self.constant(
            ViaCommand::MacroBufferSize,
            0b110,
            &(MACRO_BYTES as u16).to_be_bytes(),
            "the size of the macro buffer",
        )
    }

    /// `12`: `size` bytes of a layer from byte `start`. The firmware limits neither the size nor
    /// the end, so this does: size 1 to 28 and even, start even, nothing past the layer's end.
    pub fn keymap_read(&mut self, layer: u8, start: u8, size: u8) -> Result<Vec<u8>, ViaError> {
        let (begin, len) = (usize::from(start), usize::from(size));
        if usize::from(layer) >= LAYERS
            || len == 0
            || len > DATA_MAX
            || len % 2 == 1
            || begin % 2 == 1
            || begin + len > LAYER_BYTES
        {
            return Err(UsbError::Invalid(format!(
                "a key map read of {size} bytes at {start} of layer {layer} is not allowed"
            ))
            .into());
        }
        let offset = (usize::from(layer) * LAYER_BYTES + begin) as u16;
        let [hi, lo] = offset.to_be_bytes();
        let reply = self.exchange(ViaCommand::KeymapRead, &[hi, lo, size], data_bits(size))?;
        Ok(reply[4..4 + len].to_vec())
    }

    /// `05`. The key acts with its new code at once, and the layer is programmed to flash. The
    /// reply is an echo and proves nothing: read the key back.
    pub fn set_keycode(&mut self, at: KeyAddr, code: CheckedKeycode) -> Result<(), ViaError> {
        self.require(Op::ChangeKeys, "change keys")?;
        if at.is_slide_switch() {
            return Err(UsbError::Invalid(
                "the slide switch's place in the key map is never written".into(),
            )
            .into());
        }
        let [hi, lo] = code.code().to_bytes();
        self.exchange(
            ViaCommand::SetKeycode,
            &[at.layer(), at.row(), at.col(), hi, lo],
            0,
        )
        .map(drop)
    }

    /// `0E`: `size` bytes of the stored macro record. Size 1 to 28, nothing past byte 511.
    pub fn macro_read(&mut self, offset: u16, size: u8) -> Result<Vec<u8>, ViaError> {
        self.require(Op::ReadMacros, "read macros")?;
        let len = usize::from(size);
        if len == 0 || len > DATA_MAX || usize::from(offset) + len > MACRO_BYTES {
            return Err(UsbError::Invalid(format!(
                "a macro read of {size} bytes at {offset} is not allowed"
            ))
            .into());
        }
        let [hi, lo] = offset.to_be_bytes();
        let reply = self.exchange(ViaCommand::MacroRead, &[hi, lo, size], data_bits(size))?;
        Ok(reply[4..4 + len].to_vec())
    }

    // `0F`, in its three forms. For `ops::write_macros` only: any other order corrupts the
    // stored macros (section 4.19).

    /// The start marker: clears the keyboard's staging buffer.
    pub(super) fn macro_begin(&mut self) -> Result<(), ViaError> {
        self.require(Op::WriteMacros, "write macros")?;
        self.exchange(ViaCommand::MacroWrite, &[0x01, 0xFF, 0x01, 0xFF], 0)
            .map(drop)
    }

    /// 28 bytes of the image. The size byte is always 28: every other size does something else.
    pub(super) fn macro_data(
        &mut self,
        offset: u16,
        data: &[u8; DATA_MAX],
    ) -> Result<(), ViaError> {
        self.require(Op::WriteMacros, "write macros")?;
        if usize::from(offset) + DATA_MAX > MACRO_BYTES {
            return Err(UsbError::Invalid(format!(
                "macro data at {offset} would run past the buffer"
            ))
            .into());
        }
        let [hi, lo] = offset.to_be_bytes();
        let mut args = [0u8; 3 + DATA_MAX];
        args[..3].copy_from_slice(&[hi, lo, DATA_MAX as u8]);
        args[3..].copy_from_slice(data);
        self.exchange(ViaCommand::MacroWrite, &args, 0).map(drop)
    }

    /// The commit: programs the staging buffer into flash.
    pub(super) fn macro_commit(&mut self) -> Result<(), ViaError> {
        self.require(Op::WriteMacros, "write macros")?;
        self.exchange(ViaCommand::MacroWrite, &[0x01, 0xFF, 0x01, 0x00], 0)
            .map(drop)
    }
}
