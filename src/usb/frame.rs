//! One screen frame as the flash holds it.

use super::FRAME_BYTES;
use crate::artwork::{SCREEN_H, SCREEN_W};

/// `SCREEN_W * SCREEN_H` RGB565 pixels, row by row from the top left: one frame of the startup
/// animation or of an image slot. `compose::compose` returns this shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame(Vec<u16>);

impl Frame {
    pub fn new(pixels: Vec<u16>) -> Result<Frame, String> {
        if pixels.len() != SCREEN_W * SCREEN_H {
            return Err(format!(
                "a frame is {SCREEN_W} x {SCREEN_H} = {} pixels, not {}",
                SCREEN_W * SCREEN_H,
                pixels.len()
            ));
        }
        Ok(Frame(pixels))
    }

    /// A frame of one colour.
    pub fn solid(color: u16) -> Frame {
        Frame(vec![color; SCREEN_W * SCREEN_H])
    }

    pub fn pixels(&self) -> &[u16] {
        &self.0
    }

    /// 64,800 bytes, high byte first: the form the flash holds.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.0.iter().flat_map(|p| p.to_be_bytes()).collect()
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Frame, String> {
        if bytes.len() != FRAME_BYTES {
            return Err(format!(
                "a frame is {FRAME_BYTES} bytes, not {}",
                bytes.len()
            ));
        }
        Ok(Frame(
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&b| u16::from_be_bytes(b))
                .collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_big_endian_rgb565_of_exactly_one_screen() {
        let red = Frame::solid(0xF800);
        let bytes = red.to_bytes();
        assert_eq!(bytes.len(), 64_800);
        assert_eq!(&bytes[..4], &[0xF8, 0x00, 0xF8, 0x00]);
        assert_eq!(Frame::from_bytes(&bytes), Ok(red));
        assert!(Frame::new(vec![0; 32_399]).is_err());
        assert!(Frame::new(vec![0; 32_400]).is_ok());
        assert!(Frame::from_bytes(&bytes[..64_799]).is_err());
        assert!(
            Frame::from_bytes(&[0; 65_536]).is_err(),
            "a whole block is not a frame"
        );
    }
}
