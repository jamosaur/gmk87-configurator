//! The 64-byte request and the check of its 8-byte reply (spec section 3).

use super::{MAX_PAYLOAD, REPLY_LEN, REPORT_ID, REQUEST_LEN, UsbError};

/// The nine commands the keyboard handles. No other value is ever put in byte 3: an unknown
/// command is answered with an error, but probing for commands has erased a keyboard before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Command {
    Start = 0x01,
    Finish = 0x02,
    ReadDevice = 0x03,
    ReadConfig = 0x05,
    WriteConfig = 0x06,
    SlotData = 0x21,
    StartupData = 0x22,
    EraseSlots = 0x23,
    ClockData = 0x24,
}

impl Command {
    /// For decoding only (the mock, log output). Nothing builds a `Packet` from a raw byte.
    pub fn from_byte(b: u8) -> Option<Command> {
        Some(match b {
            0x01 => Command::Start,
            0x02 => Command::Finish,
            0x03 => Command::ReadDevice,
            0x05 => Command::ReadConfig,
            0x06 => Command::WriteConfig,
            0x21 => Command::SlotData,
            0x22 => Command::StartupData,
            0x23 => Command::EraseSlots,
            0x24 => Command::ClockData,
            _ => return None,
        })
    }

    /// Reply bytes 4-7 carry data instead of echoing the request.
    pub fn is_read(self) -> bool {
        matches!(self, Command::ReadDevice | Command::ReadConfig)
    }
}

/// One request: report ID, checksum, command, length, 24-bit position, payload, zero padding.
#[derive(Clone, PartialEq, Eq)]
pub struct Packet([u8; REQUEST_LEN]);

impl std::fmt::Debug for Packet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Packet({})", super::hex(&self.0))
    }
}

impl Packet {
    /// Private to `usb`: only `Link`'s typed methods build packets.
    pub(super) fn new(cmd: Command, pos: u32, payload: &[u8]) -> Result<Packet, UsbError> {
        if payload.len() > MAX_PAYLOAD {
            return Err(UsbError::Invalid(format!(
                "a payload of {} bytes: at most {MAX_PAYLOAD} fit",
                payload.len()
            )));
        }
        if pos > 0x00FF_FFFF {
            return Err(UsbError::Invalid(format!(
                "position {pos:#x} does not fit in 24 bits"
            )));
        }
        let mut p = [0u8; REQUEST_LEN];
        p[0] = REPORT_ID;
        p[3] = cmd as u8;
        p[4] = payload.len() as u8;
        p[5..8].copy_from_slice(&pos.to_le_bytes()[..3]);
        p[8..8 + payload.len()].copy_from_slice(payload);
        let sum = checksum(&p);
        p[1..3].copy_from_slice(&sum.to_le_bytes());
        Ok(Packet(p))
    }

    pub fn bytes(&self) -> &[u8; REQUEST_LEN] {
        &self.0
    }

    /// The first 8 bytes: what an acknowledging reply repeats.
    pub fn header(&self) -> [u8; REPLY_LEN] {
        let mut h = [0u8; REPLY_LEN];
        h.copy_from_slice(&self.0[..REPLY_LEN]);
        h
    }

    pub fn position(&self) -> u32 {
        u32::from_le_bytes([self.0[5], self.0[6], self.0[7], 0])
    }
}

/// Sum of bytes 3..=63. At most 61 * 255 = 15,555, so it cannot wrap.
pub fn checksum(p: &[u8; REQUEST_LEN]) -> u16 {
    p[3..].iter().map(|&b| u16::from(b)).sum()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// The request's first 8 bytes came back.
    Echo,
    /// Bytes 4-7 of the reply to a read command.
    Data([u8; 4]),
}

/// Checks the report read after `sent` (section 3.3). Anything that is not exactly the expected
/// reply is an error; replies are never searched for or skipped.
pub fn check_reply(sent: &Packet, cmd: Command, got: &[u8]) -> Result<Reply, UsbError> {
    let want = sent.header();
    let bad = || UsbError::BadReply {
        sent: want,
        got: got.to_vec(),
    };
    if got.len() < REPLY_LEN || got[..4] != want[..4] {
        return Err(bad());
    }
    if cmd.is_read() {
        return Ok(Reply::Data([got[4], got[5], got[6], got[7]]));
    }
    if got[..REPLY_LEN] == want {
        return Ok(Reply::Echo);
    }
    // A valid echo never has FF or FE in byte 7: no operation uses a position that high.
    if got[4..7] == want[4..7] && matches!(got[7], 0xFE | 0xFF) {
        return Err(UsbError::Rejected {
            sent: want,
            status: got[7],
        });
    }
    Err(bad())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artwork::DEFAULT_BLOB;
    use crate::usb::record::tests::{WRITE_PAYLOAD, unhex};

    fn packet(cmd: Command, pos: u32, payload: &[u8]) -> Packet {
        Packet::new(cmd, pos, payload).unwrap()
    }

    /// The golden packets of section 8.1: header as listed, then the payload, then zeros.
    #[test]
    fn packets_match_the_reference_bytes() {
        use Command::*;
        let zeros = [0u8; 56];
        let red: Vec<u8> = [0xF8, 0x00].repeat(28);
        let mut no_counts = WRITE_PAYLOAD;
        no_counts[34] = 0;
        no_counts[46] = 0;
        let golden: Vec<(&str, Command, u32, &[u8], &str)> = vec![
            ("G1", Start, 0, &[], "04 01 00 01 00 00 00 00"),
            ("G2", Finish, 0, &[], "04 02 00 02 00 00 00 00"),
            ("G3", ReadConfig, 0, &zeros[..4], "04 09 00 05 04 00 00 00"),
            ("G4", ReadConfig, 60, &zeros[..4], "04 45 00 05 04 3C 00 00"),
            ("G5", ReadDevice, 0, &zeros[..4], "04 07 00 03 04 00 00 00"),
            (
                "G6",
                WriteConfig,
                0,
                &WRITE_PAYLOAD,
                "04 9D 04 06 32 00 00 00",
            ),
            ("G7", WriteConfig, 0, &no_counts, "04 43 04 06 32 00 00 00"),
            (
                "G8",
                ClockData,
                0,
                &DEFAULT_BLOB[..56],
                "04 CB 12 24 38 00 00 00",
            ),
            (
                "G9",
                ClockData,
                0x38,
                &DEFAULT_BLOB[56..112],
                "04 60 14 24 38 38 00 00",
            ),
            (
                "G10",
                ClockData,
                0x030890,
                &DEFAULT_BLOB[0x030890..0x0308C8],
                "04 53 2F 24 38 90 08 03",
            ),
            ("G11", StartupData, 0, &zeros, "04 5A 00 22 38 00 00 00"),
            ("G12", StartupData, 0x38, &zeros, "04 92 00 22 38 38 00 00"),
            (
                "G13",
                StartupData,
                0x00FD18,
                &zeros[..8],
                "04 3F 01 22 08 18 FD 00",
            ),
            (
                "G14",
                StartupData,
                0x020000,
                &zeros,
                "04 5C 00 22 38 00 00 02",
            ),
            (
                "G15",
                StartupData,
                0x21FD18,
                &zeros[..8],
                "04 60 01 22 08 18 FD 21",
            ),
            ("G16", EraseSlots, 0, &[], "04 23 00 23 00 00 00 00"),
            ("G17", SlotData, 0, &red, "04 79 1B 21 38 00 00 00"),
            ("G18", SlotData, 0x010000, &red, "04 7A 1B 21 38 00 00 01"),
            (
                "G19",
                SlotData,
                0x00FD18,
                &red[..8],
                "04 1E 05 21 08 18 FD 00",
            ),
            (
                "G20",
                SlotData,
                0x59FD18,
                &red[..8],
                "04 77 05 21 08 18 FD 59",
            ),
        ];
        for (id, cmd, pos, payload, header) in golden {
            let p = packet(cmd, pos, payload);
            let mut want = unhex(header);
            want.extend_from_slice(payload);
            want.resize(REQUEST_LEN, 0);
            assert_eq!(p.bytes().as_slice(), want.as_slice(), "{id}");
            assert_eq!(p.position(), pos, "{id}");
            assert_eq!(Command::from_byte(p.bytes()[3]), Some(cmd), "{id}");
        }
    }

    /// Whole packets that were sent to a keyboard: sections 3.4 and 4.5.
    #[test]
    fn the_captured_packets_are_reproduced_byte_for_byte() {
        let clock = unhex(
            "04 CB 12 24 38 00 00 00 00 00 00 00 00 F0 00 87
             03 B2 03 B2 03 B2 03 B2 03 B2 03 B2 03 B2 03 B2
             03 B2 03 B2 03 B2 03 B2 03 B2 03 B2 03 B2 03 B2
             03 B2 03 B2 03 B2 03 B2 03 B2 03 B2 03 B2 03 B2",
        );
        assert_eq!(
            packet(Command::ClockData, 0, &DEFAULT_BLOB[..56])
                .bytes()
                .as_slice(),
            clock.as_slice()
        );
        let config = unhex(
            "04 9D 04 06 32 00 00 00 00 11 08 00 00 00 FF 00
             68 2A 00 00 00 00 00 00 00 00 02 00 FF 00 00 00
             00 00 00 00 01 09 02 00 06 00 49 10 59 18 04 03
             12 26 00 64 00 01 11 1E 00 0B 00 00 00 00 00 00",
        );
        assert_eq!(
            packet(Command::WriteConfig, 0, &WRITE_PAYLOAD)
                .bytes()
                .as_slice(),
            config.as_slice()
        );
    }

    #[test]
    fn the_checksum_cannot_overflow_and_bad_input_is_refused() {
        let p = packet(Command::ClockData, 0x00FF_FFFF, &[0xFF; 56]);
        assert_eq!(checksum(p.bytes()), 0x24 + 56 + 3 * 255 + 56 * 255);
        assert_eq!(&p.bytes()[1..3], &checksum(p.bytes()).to_le_bytes());
        assert!(matches!(
            Packet::new(Command::ClockData, 0, &[0; 57]),
            Err(UsbError::Invalid(_))
        ));
        assert!(matches!(
            Packet::new(Command::ClockData, 0x100_0000, &[0; 1]),
            Err(UsbError::Invalid(_))
        ));
        assert_eq!(Command::from_byte(0x04), None);
        assert_eq!(Command::from_byte(0x25), None);
    }

    #[test]
    fn replies_are_checked_not_searched_for() {
        let finish = packet(Command::Finish, 0, &[]);
        assert_eq!(
            check_reply(&finish, Command::Finish, &finish.header()),
            Ok(Reply::Echo)
        );
        // A longer buffer is fine: only the first 8 bytes count.
        assert_eq!(
            check_reply(&finish, Command::Finish, finish.bytes()),
            Ok(Reply::Echo)
        );

        let read0 = packet(Command::ReadConfig, 0, &[0; 4]);
        let got = unhex("04 09 00 05 00 11 08 00");
        assert_eq!(
            check_reply(&read0, Command::ReadConfig, &got),
            Ok(Reply::Data([0x00, 0x11, 0x08, 0x00]))
        );
        // Data that ends in FF is data, not an error.
        let read60 = packet(Command::ReadConfig, 60, &[0; 4]);
        let got = unhex("04 45 00 05 FF FF FF FF");
        assert_eq!(
            check_reply(&read60, Command::ReadConfig, &got),
            Ok(Reply::Data([0xFF; 4]))
        );

        let erase = packet(Command::EraseSlots, 0, &[]);
        for status in [0xFF, 0xFE] {
            let mut got = erase.header();
            got[7] = status;
            assert_eq!(
                check_reply(&erase, Command::EraseSlots, &got),
                Err(UsbError::Rejected {
                    sent: erase.header(),
                    status
                })
            );
        }

        let bad = |got: &[u8]| {
            matches!(
                check_reply(&finish, Command::Finish, got),
                Err(UsbError::BadReply { .. })
            )
        };
        assert!(bad(&finish.header()[..7]), "too short");
        assert!(
            bad(&unhex("04 03 00 02 00 00 00 00")),
            "wrong checksum byte"
        );
        assert!(bad(&unhex("04 02 00 01 00 00 00 00")), "wrong command byte");
        assert!(
            bad(&unhex("04 02 00 02 00 00 00 01")),
            "position changed, and not to a status"
        );
        assert!(
            bad(&unhex("04 02 00 02 01 00 00 FF")),
            "a status with a changed length is not a rejection"
        );
    }
}
