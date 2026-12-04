//! RGB565 <-> RGB888 conversion.
//!
//! Pixels are stored on the device as 16-bit RGB565 (5 bits red, 6 green,
//! 5 blue), big-endian in flash. In memory we keep them as plain `u16`.

/// Expand an RGB565 value to 8-bit-per-channel RGB by bit replication
/// (`r8 = r5 << 3 | r5 >> 2`). This matches the reference PNG renderings in
/// `flash-extracted/clock/` exactly.
pub fn to_rgb888(v: u16) -> [u8; 3] {
    let r5 = ((v >> 11) & 0x1f) as u8;
    let g6 = ((v >> 5) & 0x3f) as u8;
    let b5 = (v & 0x1f) as u8;
    [
        (r5 << 3) | (r5 >> 2),
        (g6 << 2) | (g6 >> 4),
        (b5 << 3) | (b5 >> 2),
    ]
}

/// Convert an 8-bit RGB colour to the nearest RGB565 value (round to nearest
/// per channel).
pub fn from_rgb888(rgb: [u8; 3]) -> u16 {
    let r5 = (rgb[0] as u32 * 31 + 127) / 255;
    let g6 = (rgb[1] as u32 * 63 + 127) / 255;
    let b5 = (rgb[2] as u32 * 31 + 127) / 255;
    ((r5 << 11) | (g6 << 5) | b5) as u16
}

/// The colour the device will actually show for `rgb`, after rounding to RGB565.
pub fn quantize(rgb: [u8; 3]) -> [u8; 3] {
    to_rgb888(from_rgb888(rgb))
}

/// Format an RGB565 value as `0xRRRR` text for display.
pub fn hex565(v: u16) -> String {
    format!("0x{v:04X}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rgb565_value_round_trips() {
        for v in 0..=u16::MAX {
            assert_eq!(from_rgb888(to_rgb888(v)), v, "value {v:#06x}");
        }
    }

    #[test]
    fn known_values() {
        assert_eq!(to_rgb888(0x0000), [0, 0, 0]);
        assert_eq!(to_rgb888(0xFFFF), [255, 255, 255]);
        assert_eq!(to_rgb888(0xF800), [255, 0, 0]);
        assert_eq!(to_rgb888(0x07E0), [0, 255, 0]);
        assert_eq!(to_rgb888(0x001F), [0, 0, 255]);
        assert_eq!(from_rgb888([255, 255, 255]), 0xFFFF);
        assert_eq!(from_rgb888([255, 0, 0]), 0xF800);
        // r5 = 1 expands to 8, r5 = 24 to 198 (seen in the reference PNGs).
        assert_eq!(to_rgb888(1 << 11)[0], 8);
        assert_eq!(to_rgb888(24 << 11)[0], 198);
    }

    #[test]
    fn rounding_is_to_nearest_and_idempotent() {
        for c in 0..=255u8 {
            let q = quantize([c, c, c]);
            // Quantising an already-quantised colour changes nothing.
            assert_eq!(quantize(q), q);
            // Red/blue steps are ~8.2 apart, so the error is at most ~4.1.
            assert!((q[0] as i32 - c as i32).abs() <= 5, "c={c} q={q:?}");
            assert!((q[1] as i32 - c as i32).abs() <= 3, "c={c} q={q:?}");
        }
    }
}
