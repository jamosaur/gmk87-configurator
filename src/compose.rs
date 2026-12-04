//! Composes a 240x135 preview of the whole clock face from the artwork.

use crate::artwork::{Artwork, ImageAsset, SCREEN_H, SCREEN_W, idx};

/// X positions of the four time digits (H H : M M).
///
/// The first position (x=16) comes from the image headers. The stock
/// firmware adds hard-coded offsets of +32, +80 and +112 for the other three
/// (static analysis, firmware/docs/stock-screen-flash-usb.md; not checked on
/// hardware).
pub const TIME_DIGIT_X: [u16; 4] = [16, 48, 96, 128];
/// X positions of the two date (day-of-month) digits.
///
/// x=192 comes from the header; the stock firmware adds a hard-coded +16 for
/// the second digit (same source as above).
pub const DATE_DIGIT_X: [u16; 2] = [192, 208];

/// Which states the preview shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewState {
    /// 0..=5: 2.4G, BT1, BT2, BT3, Wired, Blank.
    pub connection: usize,
    pub indicator_a_on: bool,
    pub indicator_w_on: bool,
    /// 0..=6: charging, empty, low, one bar, two bars, three bars, full.
    pub battery: usize,
    /// Four digits 0..=9: H H M M.
    pub time: [u8; 4],
    pub pm: bool,
    /// 1..=12.
    pub month: u8,
    /// 1..=31 (shown as two digits).
    pub day: u8,
}

impl Default for PreviewState {
    fn default() -> Self {
        PreviewState {
            connection: 4,
            indicator_a_on: true,
            indicator_w_on: false,
            battery: 6,
            time: [1, 2, 3, 4],
            pm: true,
            month: 12,
            day: 3,
        }
    }
}

/// Copy `img` onto the screen buffer with its top-left at (x, y), clipped.
/// Only the rows the header describes are drawn: the stock firmware takes the
/// rectangle from the header, so the W indicators show 31 of their 32 stored
/// rows (static analysis; not checked on hardware).
fn blit(screen: &mut [u16], img: &ImageAsset, x: usize, y: usize) {
    let (w, h) = (img.width(), img.header_height());
    for row in 0..h {
        let sy = y + row;
        if sy >= SCREEN_H {
            break;
        }
        for col in 0..w {
            let sx = x + col;
            if sx >= SCREEN_W {
                break;
            }
            screen[sy * SCREEN_W + sx] = img.pixels[row * w + col];
        }
    }
}

fn blit_at_header(screen: &mut [u16], img: &ImageAsset) {
    blit(screen, img, img.header[0] as usize, img.header[1] as usize);
}

/// Compose the clock face. Returns 240*135 RGB565 pixels, row-major.
pub fn compose(art: &Artwork, st: &PreviewState) -> Vec<u16> {
    let mut s = vec![0u16; SCREEN_W * SCREEN_H];
    let im = |i: usize| &art.images[i];
    blit_at_header(&mut s, im(idx::BACKGROUND));
    blit_at_header(&mut s, im(idx::CONNECTION + st.connection.min(5)));
    blit_at_header(
        &mut s,
        im(if st.indicator_a_on {
            idx::IND_A_ON
        } else {
            idx::IND_A_OFF
        }),
    );
    blit_at_header(
        &mut s,
        im(if st.indicator_w_on {
            idx::IND_W_ON
        } else {
            idx::IND_W_OFF
        }),
    );
    blit_at_header(&mut s, im(idx::BATTERY + st.battery.min(6)));

    for (pos, &d) in st.time.iter().enumerate() {
        let img = im(idx::TIME_DIGIT + d.min(9) as usize);
        blit(
            &mut s,
            img,
            TIME_DIGIT_X[pos] as usize,
            img.header[1] as usize,
        );
    }
    blit_at_header(&mut s, im(idx::COLON));
    blit_at_header(&mut s, im(if st.pm { idx::PM } else { idx::AM }));

    let day = st.day.clamp(1, 31);
    for (pos, d) in [day / 10, day % 10].into_iter().enumerate() {
        let img = im(idx::DATE_DIGIT + d as usize);
        blit(
            &mut s,
            img,
            DATE_DIGIT_X[pos] as usize,
            img.header[1] as usize,
        );
    }
    blit_at_header(
        &mut s,
        im(idx::MONTH + (st.month.clamp(1, 12) - 1) as usize),
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compose_places_images() {
        let mut art = Artwork::default_artwork();
        // Give the relevant images unique solid colours.
        let fill = |art: &mut Artwork, i: usize, c: u16| {
            art.images[i].pixels.iter_mut().for_each(|p| *p = c)
        };
        fill(&mut art, idx::BACKGROUND, 0x0001);
        fill(&mut art, idx::TIME_DIGIT + 7, 0x0007);
        fill(&mut art, idx::DATE_DIGIT + 2, 0x0102);
        fill(&mut art, idx::DATE_DIGIT + 5, 0x0105);
        fill(&mut art, idx::MONTH + 1, 0x0202);
        fill(&mut art, idx::COLON, 0x0303);
        fill(&mut art, idx::IND_W_OFF, 0x0404);
        let st = PreviewState {
            time: [0, 7, 0, 7],
            day: 25,
            month: 2,
            indicator_w_on: false,
            ..Default::default()
        };
        let s = compose(&art, &st);
        let at = |x: usize, y: usize| s[y * SCREEN_W + x];
        assert_eq!(at(239, 134), 0x0001); // background corner
        assert_eq!(at(48, 48), 0x0007); // second time digit, firmware offset +32
        assert_eq!(at(128 + 31, 48 + 55), 0x0007); // fourth time digit
        assert_eq!(at(80, 50), 0x0303); // colon
        assert_eq!(at(192, 48), 0x0102); // date tens
        assert_eq!(at(208, 71), 0x0105); // date units
        assert_eq!(at(192, 72), 0x0202); // month FEB
        assert_eq!(at(128, 30), 0x0404); // last row the W indicator's header covers
        assert_eq!(at(128, 31), 0x0001); // its 32nd stored row is not drawn
    }
}
