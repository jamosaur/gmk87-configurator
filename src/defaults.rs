//! What the keyboard's screen flash holds when it leaves the factory: the startup animation and
//! the pictures of the two image slots, to put back.
//!
//! They are in the program as GIFs (`assets/default-*.gif`), which hold the same frames as the
//! flash dumps beside them (`assets/default-*.bin`, one frame at the start of each 0x10000
//! bytes) in a fifth of the room: a frame of the GIF, put on the screen whole, is the frame of
//! the dump bit for bit. The tests below hold them to that. Being GIFs, they go through the
//! editor exactly as a GIF the user opens does.

use crate::clip::{self, Clip};
use crate::usb::ConfigRecord;

const STARTUP_GIF: &[u8] = include_bytes!("../assets/default-startup.gif");
const SLOT_GIFS: [&[u8]; 2] = [
    include_bytes!("../assets/default-slot-0.gif"),
    include_bytes!("../assets/default-slot-1.gif"),
];

/// The startup animation: as many frames as the keyboard plays, each the screen's size.
pub fn startup() -> Result<Clip, String> {
    clip::decode_gif(STARTUP_GIF)
}

/// The pictures of image slot 0 or 1: as many frames as the slot has from the factory.
pub fn slot(i: usize) -> Result<Clip, String> {
    clip::decode_gif(SLOT_GIFS[i.min(1)])
}

/// How long each frame of a slot stays, from the factory.
pub fn interval_ms() -> u16 {
    ConfigRecord::factory().frame_interval_ms()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artwork::{SCREEN_H, SCREEN_W};
    use crate::clip::{Fit, Framing};
    use crate::usb::mock::MockKeyboard;
    use crate::usb::{BLOCK, FRAME_BYTES, Frame, STARTUP_FRAMES};

    const STARTUP_BIN: &[u8] = include_bytes!("../assets/default-startup.bin");
    const SLOT_BINS: [&[u8]; 2] = [
        include_bytes!("../assets/default-slot-0.bin"),
        include_bytes!("../assets/default-slot-1.bin"),
    ];

    /// The frames of a flash dump: one at the start of each block, and nothing after it.
    fn dumped(bin: &[u8]) -> Vec<Frame> {
        let (blocks, rest) = bin.as_chunks::<{ BLOCK as usize }>();
        assert!(rest.is_empty(), "whole blocks");
        assert!(
            blocks
                .iter()
                .all(|block| block[FRAME_BYTES..].iter().all(|&b| b == 0xFF)),
            "the rest of a block is erased flash"
        );
        blocks
            .iter()
            .map(|block| Frame::from_bytes(&block[..FRAME_BYTES]).unwrap())
            .collect()
    }

    #[test]
    fn the_gifs_hold_the_frames_of_the_flash_dumps_exactly() {
        let record = MockKeyboard::new().config();
        assert_eq!(
            record,
            ConfigRecord::factory(),
            "the mock keyboard has the factory record"
        );
        let (n0, n1) = record.slot_frames();
        let all = [
            (
                "startup",
                startup(),
                STARTUP_BIN,
                STARTUP_FRAMES,
                clip::FRAME_MS,
            ),
            (
                "slot 0",
                slot(0),
                SLOT_BINS[0],
                usize::from(n0),
                u32::from(interval_ms()),
            ),
            (
                "slot 1",
                slot(1),
                SLOT_BINS[1],
                usize::from(n1),
                u32::from(interval_ms()),
            ),
        ];
        for (name, clip, bin, count, frame_ms) in all {
            let (clip, frames) = (clip.unwrap(), dumped(bin));
            assert_eq!(
                (clip.frames.len(), frames.len(), clip.left_out),
                (count, count, 0),
                "{name}"
            );
            assert_eq!(
                (clip.size, clip.kept()),
                ((SCREEN_W, SCREEN_H), (SCREEN_W, SCREEN_H)),
                "{name}: the screen's size, kept whole"
            );
            assert!(
                clip.delays_ms.iter().all(|&ms| ms == frame_ms),
                "{name} plays at the keyboard's pace"
            );
            for (k, (picture, frame)) in clip.frames.iter().zip(&frames).enumerate() {
                assert!(
                    clip::render(picture, &Framing::default()) == *frame,
                    "{name}, frame {k}"
                );
            }
            // However the editor is told to fit it: the picture has the screen's shape.
            for fit in Fit::ALL {
                assert!(
                    clip::render(
                        &clip.frames[0],
                        &Framing {
                            fit,
                            ..Framing::default()
                        }
                    ) == frames[0],
                    "{name}, {fit:?}"
                );
            }
        }
        assert_eq!((n0, n1, interval_ms()), (73, 17, 100));
    }
}
