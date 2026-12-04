//! Packets of the VIA interface (sections 3 and 7.5): 32 bytes out, the same 32 back with the
//! answer written over some of them.

use super::{PACKET_LEN, ViaError};
use crate::usb::UsbError;

/// Every command byte this program can send. No packet is ever built from a raw byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ViaCommand {
    ProtocolVersion = 0x01,
    MatrixState = 0x02,
    SetKeycode = 0x05,
    MacroCount = 0x0C,
    MacroBufferSize = 0x0D,
    MacroRead = 0x0E,
    MacroWrite = 0x0F,
    LayerCount = 0x11,
    KeymapRead = 0x12,
}

impl ViaCommand {
    pub const ALL: [ViaCommand; 9] = [
        ViaCommand::ProtocolVersion,
        ViaCommand::MatrixState,
        ViaCommand::SetKeycode,
        ViaCommand::MacroCount,
        ViaCommand::MacroBufferSize,
        ViaCommand::MacroRead,
        ViaCommand::MacroWrite,
        ViaCommand::LayerCount,
        ViaCommand::KeymapRead,
    ];

    /// For decoding only (tests, log output).
    pub fn from_byte(b: u8) -> Option<ViaCommand> {
        ViaCommand::ALL.into_iter().find(|c| *c as u8 == b)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ViaPacket([u8; PACKET_LEN]);

impl ViaPacket {
    /// Private to `via`: only `ViaLink`'s typed methods build packets. `args` are bytes 1.. .
    pub(super) fn new(cmd: ViaCommand, args: &[u8]) -> Result<ViaPacket, UsbError> {
        if args.len() > PACKET_LEN - 1 {
            return Err(UsbError::Invalid(format!(
                "{} argument bytes do not fit a packet",
                args.len()
            )));
        }
        let mut p = [0u8; PACKET_LEN];
        p[0] = cmd as u8;
        p[1..1 + args.len()].copy_from_slice(args);
        Ok(ViaPacket(p))
    }

    pub fn bytes(&self) -> &[u8; PACKET_LEN] {
        &self.0
    }

    /// The first 8 bytes, for error values.
    pub fn head(&self) -> [u8; 8] {
        self.0[..8].try_into().expect("8 of 32 bytes")
    }
}

/// Section 3.3, rules 1 to 4. `may_change` has bit i set when the handler may write reply byte i.
pub fn check_reply(
    sent: &ViaPacket,
    got: &[u8],
    may_change: u32,
) -> Result<[u8; PACKET_LEN], ViaError> {
    let want = sent.bytes();
    let bad = || {
        ViaError::Usb(UsbError::BadReply {
            sent: sent.head(),
            got: got.to_vec(),
        })
    };
    let rep: [u8; PACKET_LEN] = got.try_into().map_err(|_| bad())?;
    let same_but = |skip: u32| (0..PACKET_LEN).all(|i| skip >> i & 1 == 1 || rep[i] == want[i]);
    // The reply of a command without a handler has the shape of a version reply that says 9.
    if want[0] != 0x01 && rep[0] == 0x01 && rep[2] == 0x09 && same_but(0b101) {
        return Err(ViaError::Unhandled { sent: sent.head() });
    }
    if rep[0] != want[0] || !same_but(may_change) {
        return Err(bad());
    }
    Ok(rep)
}
