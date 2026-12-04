//! Parsing and re-serialising the clock artwork blob (flash 0x000000-0x03FFFF).
//!
//! Layout: 53 images back to back from offset 0, then zero bytes up to
//! 0x40000. Each image is an 8-byte header of four big-endian u16 values
//! `x0, y0, x1, y1`, followed by `width * stored_height` RGB565 big-endian
//! pixels, row by row.
//!
//! Quirk: the two "W" indicator images (offsets 0x018D68 and 0x019370) have a
//! header of (128,0)-(152,31), i.e. 31 rows, but 32 rows are stored. We keep
//! the header exactly as stored and keep the true stored height separately.

/// Size of the clock-artwork region in flash (four 64 KB blocks).
pub const BLOB_SIZE: usize = 0x40000;
/// Offset at which the last image ends; everything after is zero padding.
pub const IMAGES_END: usize = 0x0308C8;
pub const IMAGE_COUNT: usize = 53;
pub const SCREEN_W: usize = 240;
pub const SCREEN_H: usize = 135;
const HEADER_LEN: usize = 8;

/// Known-good copy of flash blocks 0-3, embedded as the default artwork.
pub static DEFAULT_BLOB: &[u8] = include_bytes!("../assets/default-clock.bin");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Background,
    Connection,
    IndicatorA,
    IndicatorW,
    Battery,
    TimeDigit,
    Colon,
    AmPm,
    Month,
    DateDigit,
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::Background => "Background",
            Group::Connection => "Connection icons",
            Group::IndicatorA => "Indicator A",
            Group::IndicatorW => "Indicator W",
            Group::Battery => "Battery",
            Group::TimeDigit => "Time digits",
            Group::Colon => "Colon",
            Group::AmPm => "AM / PM",
            Group::Month => "Months",
            Group::DateDigit => "Date digits",
        }
    }
}

/// Fixed description of one image slot. The firmware reads each image from a
/// fixed offset with a fixed size, so these never change.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub group: Group,
    pub name: &'static str,
    /// File-name stem used for PNG export (matches flash-extracted/clock/).
    pub slug: &'static str,
    /// Header as stored in the default artwork: x0, y0, x1, y1.
    pub header: [u16; 4],
    /// Number of pixel rows actually stored (may differ from y1 - y0).
    pub stored_height: u16,
}

impl Slot {
    pub fn width(&self) -> u16 {
        self.header[2] - self.header[0]
    }
    pub fn record_len(&self) -> usize {
        HEADER_LEN + self.width() as usize * self.stored_height as usize * 2
    }
}

const fn s(
    group: Group,
    name: &'static str,
    slug: &'static str,
    header: [u16; 4],
    stored_height: u16,
) -> Slot {
    Slot {
        group,
        name,
        slug,
        header,
        stored_height,
    }
}

use Group::*;
const BG: [u16; 4] = [0, 0, 240, 135];
const CONN: [u16; 4] = [0, 0, 88, 32];
const IND_A: [u16; 4] = [96, 0, 120, 32];
const IND_W: [u16; 4] = [128, 0, 152, 31]; // 31-row header, 32 rows stored
const BAT: [u16; 4] = [176, 0, 224, 32];
const TIME: [u16; 4] = [16, 48, 48, 104];
const COLON: [u16; 4] = [80, 48, 96, 104];
const AMPM: [u16; 4] = [162, 48, 186, 72];
const MON: [u16; 4] = [192, 72, 224, 104];
const DATE: [u16; 4] = [192, 48, 208, 72];

/// All 53 slots in file order.
pub static LAYOUT: [Slot; IMAGE_COUNT] = [
    s(Background, "Background", "00-background", BG, 135),
    s(Connection, "2.4G", "01-mode-2.4g", CONN, 32),
    s(Connection, "BT1", "02-mode-bt1", CONN, 32),
    s(Connection, "BT2", "03-mode-bt2", CONN, 32),
    s(Connection, "BT3", "04-mode-bt3", CONN, 32),
    s(Connection, "Wired", "05-mode-wired", CONN, 32),
    s(Connection, "Blank", "06-mode-blank", CONN, 32),
    s(IndicatorA, "A on", "07-indicator-a-on", IND_A, 32),
    s(IndicatorA, "A off", "08-indicator-a-off", IND_A, 32),
    s(IndicatorW, "W on", "09-indicator-w-on", IND_W, 32),
    s(IndicatorW, "W off", "10-indicator-w-off", IND_W, 32),
    s(Battery, "Charging", "11-battery-0-charging", BAT, 32),
    s(Battery, "Empty", "12-battery-1-empty", BAT, 32),
    s(Battery, "Low (red)", "13-battery-2-low-red", BAT, 32),
    s(Battery, "One bar", "14-battery-3-one-bar", BAT, 32),
    s(Battery, "Two bars", "15-battery-4-two-bars", BAT, 32),
    s(Battery, "Three bars", "16-battery-5-three-bars", BAT, 32),
    s(Battery, "Full", "17-battery-6-full", BAT, 32),
    s(TimeDigit, "Time 0", "18-time-digit-0", TIME, 56),
    s(TimeDigit, "Time 1", "19-time-digit-1", TIME, 56),
    s(TimeDigit, "Time 2", "20-time-digit-2", TIME, 56),
    s(TimeDigit, "Time 3", "21-time-digit-3", TIME, 56),
    s(TimeDigit, "Time 4", "22-time-digit-4", TIME, 56),
    s(TimeDigit, "Time 5", "23-time-digit-5", TIME, 56),
    s(TimeDigit, "Time 6", "24-time-digit-6", TIME, 56),
    s(TimeDigit, "Time 7", "25-time-digit-7", TIME, 56),
    s(TimeDigit, "Time 8", "26-time-digit-8", TIME, 56),
    s(TimeDigit, "Time 9", "27-time-digit-9", TIME, 56),
    s(Colon, "Colon", "28-colon", COLON, 56),
    s(AmPm, "AM", "29-am", AMPM, 24),
    s(AmPm, "PM", "30-pm", AMPM, 24),
    s(Month, "JAN", "31-month-01-jan", MON, 32),
    s(Month, "FEB", "32-month-02-feb", MON, 32),
    s(Month, "MAR", "33-month-03-mar", MON, 32),
    s(Month, "APR", "34-month-04-apr", MON, 32),
    s(Month, "MAY", "35-month-05-may", MON, 32),
    s(Month, "JUN", "36-month-06-jun", MON, 32),
    s(Month, "JUL", "37-month-07-jul", MON, 32),
    s(Month, "AUG", "38-month-08-aug", MON, 32),
    s(Month, "SEP", "39-month-09-sep", MON, 32),
    s(Month, "OCT", "40-month-10-oct", MON, 32),
    s(Month, "NOV", "41-month-11-nov", MON, 32),
    s(Month, "DEC", "42-month-12-dec", MON, 32),
    s(DateDigit, "Date 0", "43-date-digit-0", DATE, 24),
    s(DateDigit, "Date 1", "44-date-digit-1", DATE, 24),
    s(DateDigit, "Date 2", "45-date-digit-2", DATE, 24),
    s(DateDigit, "Date 3", "46-date-digit-3", DATE, 24),
    s(DateDigit, "Date 4", "47-date-digit-4", DATE, 24),
    s(DateDigit, "Date 5", "48-date-digit-5", DATE, 24),
    s(DateDigit, "Date 6", "49-date-digit-6", DATE, 24),
    s(DateDigit, "Date 7", "50-date-digit-7", DATE, 24),
    s(DateDigit, "Date 8", "51-date-digit-8", DATE, 24),
    s(DateDigit, "Date 9", "52-date-digit-9", DATE, 24),
];

/// First index of each group in `LAYOUT`.
pub mod idx {
    pub const BACKGROUND: usize = 0;
    pub const CONNECTION: usize = 1;
    pub const IND_A_ON: usize = 7;
    pub const IND_A_OFF: usize = 8;
    pub const IND_W_ON: usize = 9;
    pub const IND_W_OFF: usize = 10;
    pub const BATTERY: usize = 11;
    pub const TIME_DIGIT: usize = 18;
    pub const COLON: usize = 28;
    pub const AM: usize = 29;
    pub const PM: usize = 30;
    pub const MONTH: usize = 31;
    pub const DATE_DIGIT: usize = 43;
}

/// One image: its header exactly as stored, the true stored height, and pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageAsset {
    /// x0, y0, x1, y1 exactly as stored in the 8-byte header.
    pub header: [u16; 4],
    /// Rows actually stored (32 for the W indicators even though y1-y0 = 31).
    pub stored_height: u16,
    /// RGB565 pixels, row-major, `width * stored_height` entries.
    pub pixels: Vec<u16>,
}

impl ImageAsset {
    pub fn width(&self) -> usize {
        self.header[2].saturating_sub(self.header[0]) as usize
    }
    pub fn height(&self) -> usize {
        self.stored_height as usize
    }
    pub fn header_height(&self) -> usize {
        self.header[3].saturating_sub(self.header[1]) as usize
    }
    pub fn get(&self, x: usize, y: usize) -> u16 {
        self.pixels[y * self.width() + x]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artwork {
    pub images: Vec<ImageAsset>,
}

fn be16(b: &[u8], off: usize) -> u16 {
    u16::from_be_bytes([b[off], b[off + 1]])
}

impl Artwork {
    /// The embedded default artwork.
    pub fn default_artwork() -> Artwork {
        Artwork::parse(DEFAULT_BLOB).expect("embedded default artwork must parse")
    }

    /// Parse a 0x40000-byte clock-artwork blob.
    pub fn parse(blob: &[u8]) -> Result<Artwork, String> {
        if blob.len() != BLOB_SIZE {
            return Err(format!("expected {BLOB_SIZE} bytes, got {}", blob.len()));
        }
        let mut off = 0usize;
        let mut images = Vec::with_capacity(IMAGE_COUNT);
        for (i, slot) in LAYOUT.iter().enumerate() {
            let header = [
                be16(blob, off),
                be16(blob, off + 2),
                be16(blob, off + 4),
                be16(blob, off + 6),
            ];
            if header != slot.header {
                return Err(format!(
                    "image {i} ({}) at {off:#08x}: header {header:?}, expected {:?}",
                    slot.name, slot.header
                ));
            }
            let w = slot.width() as usize;
            let h = slot.stored_height as usize;
            let start = off + HEADER_LEN;
            let end = start + w * h * 2;
            if end > blob.len() {
                return Err(format!("image {i} runs past end of blob"));
            }
            let pixels = blob[start..end]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&c| u16::from_be_bytes(c))
                .collect();
            images.push(ImageAsset {
                header,
                stored_height: slot.stored_height,
                pixels,
            });
            off = end;
        }
        if off != IMAGES_END {
            return Err(format!(
                "images end at {off:#08x}, expected {IMAGES_END:#08x}"
            ));
        }
        if blob[off..].iter().any(|&b| b != 0) {
            return Err("non-zero bytes after the last image (would not round-trip)".into());
        }
        Ok(Artwork { images })
    }

    /// Check that the artwork has the exact shape the firmware expects:
    /// 53 images, headers and stored sizes identical to the default layout.
    pub fn validate(&self) -> Result<(), String> {
        if self.images.len() != IMAGE_COUNT {
            return Err(format!(
                "expected {IMAGE_COUNT} images, got {}",
                self.images.len()
            ));
        }
        for (i, (img, slot)) in self.images.iter().zip(LAYOUT.iter()).enumerate() {
            if img.header != slot.header {
                return Err(format!(
                    "image {i} ({}): header {:?}, expected {:?}",
                    slot.name, img.header, slot.header
                ));
            }
            if img.stored_height != slot.stored_height {
                return Err(format!(
                    "image {i} ({}): stored height {}, expected {}",
                    slot.name, img.stored_height, slot.stored_height
                ));
            }
            let n = img.width() * img.height();
            if img.pixels.len() != n {
                return Err(format!(
                    "image {i} ({}): {} pixels, expected {n}",
                    slot.name,
                    img.pixels.len()
                ));
            }
        }
        Ok(())
    }

    /// Serialise back to the 0x40000-byte flash layout (zero padded).
    /// Not exposed in the UI; exists so a write-back feature can be added later.
    pub fn to_blob(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let mut out = Vec::with_capacity(BLOB_SIZE);
        for img in &self.images {
            for v in img.header {
                out.extend_from_slice(&v.to_be_bytes());
            }
            for &p in &img.pixels {
                out.extend_from_slice(&p.to_be_bytes());
            }
        }
        debug_assert_eq!(out.len(), IMAGES_END);
        out.resize(BLOB_SIZE, 0);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_offsets_match_manifest() {
        // Offsets from flash-extracted/manifest.json.
        let expected: [usize; IMAGE_COUNT] = [
            0x000000, 0x00fd28, 0x011330, 0x012938, 0x013f40, 0x015548, 0x016b50, 0x018158,
            0x018760, 0x018d68, 0x019370, 0x019978, 0x01a580, 0x01b188, 0x01bd90, 0x01c998,
            0x01d5a0, 0x01e1a8, 0x01edb0, 0x01fbb8, 0x0209c0, 0x0217c8, 0x0225d0, 0x0233d8,
            0x0241e0, 0x024fe8, 0x025df0, 0x026bf8, 0x027a00, 0x028108, 0x028590, 0x028a18,
            0x029220, 0x029a28, 0x02a230, 0x02aa38, 0x02b240, 0x02ba48, 0x02c250, 0x02ca58,
            0x02d260, 0x02da68, 0x02e270, 0x02ea78, 0x02ed80, 0x02f088, 0x02f390, 0x02f698,
            0x02f9a0, 0x02fca8, 0x02ffb0, 0x0302b8, 0x0305c0,
        ];
        let mut off = 0;
        for (i, slot) in LAYOUT.iter().enumerate() {
            assert_eq!(off, expected[i], "slot {i}");
            off += slot.record_len();
        }
        assert_eq!(off, IMAGES_END);
        assert_eq!(LAYOUT[9].record_len(), 0x608);
    }

    #[test]
    fn default_blob_parses_to_53_images_with_expected_sizes() {
        let art = Artwork::default_artwork();
        assert_eq!(art.images.len(), 53);
        let sizes = |r: std::ops::Range<usize>, w: usize, h: usize, pos: (u16, u16)| {
            for i in r {
                let img = &art.images[i];
                assert_eq!((img.width(), img.height()), (w, h), "image {i}");
                assert_eq!((img.header[0], img.header[1]), pos, "image {i}");
                assert_eq!(img.pixels.len(), w * h);
            }
        };
        sizes(0..1, 240, 135, (0, 0));
        sizes(1..7, 88, 32, (0, 0));
        sizes(7..9, 24, 32, (96, 0));
        sizes(9..11, 24, 32, (128, 0));
        sizes(11..18, 48, 32, (176, 0));
        sizes(18..28, 32, 56, (16, 48));
        sizes(28..29, 16, 56, (80, 48));
        sizes(29..31, 24, 24, (162, 48));
        sizes(31..43, 32, 32, (192, 72));
        sizes(43..53, 16, 24, (192, 48));
        // The 31/32 quirk is preserved.
        for i in [9, 10] {
            assert_eq!(art.images[i].header, [128, 0, 152, 31]);
            assert_eq!(art.images[i].header_height(), 31);
            assert_eq!(art.images[i].stored_height, 32);
        }
    }

    #[test]
    fn reserialising_default_gives_identical_bytes() {
        let art = Artwork::default_artwork();
        let blob = art.to_blob().unwrap();
        assert_eq!(blob.len(), BLOB_SIZE);
        assert!(
            blob == DEFAULT_BLOB,
            "re-serialised blob differs from the original"
        );
    }

    #[test]
    fn edited_pixel_lands_at_expected_offset() {
        let mut art = Artwork::default_artwork();
        // Last pixel of image 10 (W off, 24x32 stored): the 32nd row is kept.
        let img = &mut art.images[10];
        let n = img.pixels.len();
        img.pixels[n - 1] = 0xABCD;
        let blob = art.to_blob().unwrap();
        let off = 0x019370 + 0x608 - 2;
        assert_eq!(&blob[off..off + 2], &[0xAB, 0xCD]);
        assert_eq!(Artwork::parse(&blob).unwrap(), art);
    }

    #[test]
    fn parse_rejects_wrong_size_and_bad_header() {
        assert!(Artwork::parse(&DEFAULT_BLOB[..1000]).is_err());
        let mut b = DEFAULT_BLOB.to_vec();
        b[0x00fd28 + 4] ^= 0xFF;
        assert!(Artwork::parse(&b).is_err());
    }
}
