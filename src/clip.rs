//! Turning a GIF into the keyboard's startup animation.
//!
//! The keyboard plays exactly [`STARTUP_FRAMES`] full-screen frames, one after the other, each
//! for about [`FRAME_MS`], and holds the last one for [`HOLD_MS`] before its usual screen comes
//! up (firmware notes, `stock-screen-flash-usb.md` section 3.3; the tick length is inferred).
//! A GIF has its own size, frame count and timing, so three choices are made here: which part of
//! the picture goes on the screen ([`Framing`]), which of its frames are used, and how they are
//! laid over the keyboard's fixed number of frames ([`schedule`]).

use crate::artwork::{SCREEN_H, SCREEN_W};
use crate::rgb565;
use crate::usb::{Frame, STARTUP_FRAMES};

/// How long the keyboard shows each startup frame.
pub const FRAME_MS: u32 = 150;
/// How long it holds the last one.
pub const HOLD_MS: u32 = 1000;
/// Frames read from one GIF; the rest are left out and counted in [`Clip::left_out`].
pub const MAX_FRAMES: usize = 600;
/// The closest crop: the screen shows 1/8 of the picture's width or height.
pub const ZOOM_MAX: f32 = 8.0;

/// Frames larger than this are kept smaller: four screen pixels each way is as much as a crop
/// can use before it is magnifying anyway.
const KEEP_PIXELS: usize = (SCREEN_W * 4) * (SCREEN_H * 4);
/// Memory for all the frames of one GIF.
const KEEP_BYTES: usize = 384 << 20;

/// One picture: `width * height` pixels, red, green, blue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

impl Picture {
    pub fn solid(width: usize, height: usize, rgb: [u8; 3]) -> Picture {
        Picture {
            width,
            height,
            rgb: rgb.repeat(width * height),
        }
    }

    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let at = 3 * (y * self.width + x);
        [self.rgb[at], self.rgb[at + 1], self.rgb[at + 2]]
    }

    /// Four bytes a pixel, opaque: the form a window image takes.
    pub fn rgba(&self) -> Vec<u8> {
        self.rgb
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect()
    }
}

/// A decoded GIF: every frame as the whole picture it shows (not the patch the file stores).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub frames: Vec<Picture>,
    /// How long the GIF shows each frame.
    pub delays_ms: Vec<u32>,
    /// The picture's size in the file. The frames here are smaller when it was large.
    pub size: (usize, usize),
    /// Frames past [`MAX_FRAMES`] that were not read.
    pub left_out: usize,
}

impl Clip {
    /// The size the frames are kept at.
    pub fn kept(&self) -> (usize, usize) {
        self.frames.first().map_or((0, 0), |f| (f.width, f.height))
    }

    pub fn duration_ms(&self) -> u32 {
        self.delays_ms.iter().sum()
    }
}

/// The size frames of a `width` x `height` GIF with `count` frames are kept at.
fn kept_size(width: usize, height: usize, count: usize) -> (usize, usize) {
    let most = KEEP_PIXELS.min(KEEP_BYTES / (3 * count.max(1)));
    let pixels = width * height;
    if pixels <= most {
        return (width, height);
    }
    let scale = (most as f64 / pixels as f64).sqrt();
    (
        ((width as f64 * scale) as usize).max(1),
        ((height as f64 * scale) as usize).max(1),
    )
}

/// Reads a picture file: a GIF, or a PNG as a clip of one frame.
pub fn decode(bytes: &[u8]) -> Result<Clip, String> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        decode_png(bytes)
    } else if bytes.starts_with(b"GIF8") {
        decode_gif(bytes)
    } else {
        Err("this is neither a GIF nor a PNG".into())
    }
}

/// Reads a PNG as a clip of one frame (of an animated PNG, the first picture). Transparent
/// parts come out black, as in a GIF.
pub fn decode_png(bytes: &[u8]) -> Result<Clip, String> {
    let problem = |e: png::DecodingError| format!("this is not a PNG that can be read: {e}");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(problem)?;
    let size = reader.output_buffer_size().ok_or("the PNG is too large")?;
    let mut buffer = vec![0u8; size];
    let frame = reader.next_frame(&mut buffer).map_err(problem)?;
    let (width, height) = (frame.width as usize, frame.height as usize);
    if width == 0 || height == 0 {
        return Err("the PNG has no size".into());
    }
    let channels = match frame.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return Err("the PNG's colours could not be read".into()),
    };
    if frame.bit_depth != png::BitDepth::Eight {
        return Err(format!(
            "the PNG's colour depth ({:?}) is not supported",
            frame.bit_depth
        ));
    }
    let mut rgb = Vec::with_capacity(width * height * 3);
    for line in buffer.chunks(frame.line_size).take(height) {
        for px in line[..width * channels].chunks(channels) {
            let colour = if channels <= 2 {
                [px[0]; 3]
            } else {
                [px[0], px[1], px[2]]
            };
            let alpha = if channels % 2 == 0 {
                u32::from(px[channels - 1])
            } else {
                255
            };
            rgb.extend(colour.map(|c| ((u32::from(c) * alpha + 127) / 255) as u8));
        }
    }
    let shown = Picture { width, height, rgb };
    let (keep_w, keep_h) = kept_size(width, height, 1);
    let kept = if (keep_w, keep_h) == (width, height) {
        shown
    } else {
        resample(
            &shown,
            [0.0, 0.0, width as f32, height as f32],
            keep_w,
            keep_h,
        )
    };
    Ok(Clip {
        frames: vec![kept],
        delays_ms: vec![100],
        size: (width, height),
        left_out: 0,
    })
}

/// Reads a GIF. Transparent parts come out black, as nothing is behind them on the screen.
pub fn decode_gif(bytes: &[u8]) -> Result<Clip, String> {
    let problem = |e: gif::DecodingError| format!("this is not a GIF that can be read: {e}");

    // A first pass over the frame headers only, to know how many frames there are.
    let mut options = gif::DecodeOptions::new();
    options.skip_frame_decoding(true);
    let mut headers = options.read_info(bytes).map_err(problem)?;
    let mut total = 0usize;
    while headers.next_frame_info().map_err(problem)?.is_some() {
        total += 1;
    }
    if total == 0 {
        return Err("the GIF has no frames".into());
    }

    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options.read_info(bytes).map_err(problem)?;
    let (width, height) = (usize::from(decoder.width()), usize::from(decoder.height()));
    if width == 0 || height == 0 {
        return Err("the GIF has no size".into());
    }
    let count = total.min(MAX_FRAMES);
    let (keep_w, keep_h) = kept_size(width, height, count);
    let whole = [0.0, 0.0, width as f32, height as f32];

    // The picture as it stands: each frame of the file is a patch laid onto it.
    let mut canvas = vec![0u8; width * height * 4];
    let mut frames = Vec::with_capacity(count);
    let mut delays_ms = Vec::with_capacity(count);
    while frames.len() < count {
        let Some(frame) = decoder.read_next_frame().map_err(problem)? else {
            break;
        };
        let (left, top) = (usize::from(frame.left), usize::from(frame.top));
        let (patch_w, patch_h) = (usize::from(frame.width), usize::from(frame.height));
        let restore = (frame.dispose == gif::DisposalMethod::Previous).then(|| canvas.clone());
        for y in 0..patch_h.min(height.saturating_sub(top)) {
            for x in 0..patch_w.min(width.saturating_sub(left)) {
                let from = 4 * (y * patch_w + x);
                if frame.buffer[from + 3] != 0 {
                    let to = 4 * ((top + y) * width + left + x);
                    canvas[to..to + 4].copy_from_slice(&frame.buffer[from..from + 4]);
                }
            }
        }
        let shown = Picture {
            width,
            height,
            rgb: canvas
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| {
                    if p[3] == 0 {
                        [0, 0, 0]
                    } else {
                        [p[0], p[1], p[2]]
                    }
                })
                .collect(),
        };
        frames.push(if (keep_w, keep_h) == (width, height) {
            shown
        } else {
            resample(&shown, whole, keep_w, keep_h)
        });
        // A delay of 0 or 1 hundredths is played as a tenth of a second by browsers.
        delays_ms.push(if frame.delay < 2 {
            100
        } else {
            u32::from(frame.delay) * 10
        });
        match frame.dispose {
            gif::DisposalMethod::Background => {
                for y in top..(top + patch_h).min(height) {
                    canvas[4 * (y * width + left.min(width))
                        ..4 * (y * width + (left + patch_w).min(width))]
                        .fill(0);
                }
            }
            gif::DisposalMethod::Previous => canvas = restore.expect("saved above"),
            _ => {}
        }
    }
    if frames.is_empty() {
        return Err("the GIF has no frames".into());
    }
    Ok(Clip {
        left_out: total - frames.len(),
        frames,
        delays_ms,
        size: (width, height),
    })
}

// ------------------------------------------------------------------ scaling

/// For each of `out` pixels along one axis, the source pixels it takes and their weights, when
/// `out` pixels show the stretch of source from `start`, `length` long. Shrinking averages all
/// the source a pixel covers; magnifying blends the two nearest, and takes nothing from outside
/// the stretch.
fn taps(start: f32, length: f32, out: usize, limit: usize) -> Vec<Vec<(usize, f32)>> {
    let step = length / out as f32;
    let edge = limit.saturating_sub(1) as f32;
    let first = start.floor().clamp(0.0, edge);
    let last = ((start + length).ceil() - 1.0).clamp(first, edge);
    (0..out)
        .map(|i| {
            let (from, to) = (start + i as f32 * step, start + (i + 1) as f32 * step);
            if step > 1.0 {
                let mut taps = Vec::new();
                let mut at = from.floor();
                while at < to {
                    let cover = (at + 1.0).min(to) - at.max(from);
                    if cover > 0.0 {
                        taps.push((at.clamp(first, last) as usize, cover / step));
                    }
                    at += 1.0;
                }
                taps
            } else {
                // Pixel centres are at .5: the middle of the output pixel, between two of them.
                let centre = ((from + to) / 2.0 - 0.5).clamp(first, last);
                let low = centre.floor();
                let t = centre - low;
                vec![(low as usize, 1.0 - t), ((low + 1.0).min(last) as usize, t)]
            }
        })
        .collect()
}

/// The part `[x, y, w, h]` of `src`, in its pixels, scaled to `width` x `height`.
pub fn resample(src: &Picture, region: [f32; 4], width: usize, height: usize) -> Picture {
    let across = taps(region[0], region[2], width, src.width);
    let down = taps(region[1], region[3], height, src.height);
    let mut rgb = Vec::with_capacity(width * height * 3);
    for rows in &down {
        for columns in &across {
            let mut sum = [0f32; 3];
            for &(y, wy) in rows {
                for &(x, wx) in columns {
                    let at = 3 * (y * src.width + x);
                    let weight = wx * wy;
                    sum[0] += weight * f32::from(src.rgb[at]);
                    sum[1] += weight * f32::from(src.rgb[at + 1]);
                    sum[2] += weight * f32::from(src.rgb[at + 2]);
                }
            }
            rgb.extend(sum.map(|c| (c + 0.5).clamp(0.0, 255.0) as u8));
        }
    }
    Picture { width, height, rgb }
}

/// `src` whole and undistorted inside `width` x `height`, centred, with black where it does
/// not reach.
pub fn fit_inside(src: &Picture, width: usize, height: usize) -> Picture {
    let scale = (width as f32 / src.width as f32).min(height as f32 / src.height as f32);
    let w = ((src.width as f32 * scale).round() as usize).clamp(1, width);
    let h = ((src.height as f32 * scale).round() as usize).clamp(1, height);
    let small = resample(src, [0.0, 0.0, src.width as f32, src.height as f32], w, h);
    let (left, top) = ((width - w) / 2, (height - h) / 2);
    let mut out = Picture::solid(width, height, [0, 0, 0]);
    for y in 0..h {
        let to = 3 * ((top + y) * width + left);
        out.rgb[to..to + 3 * w].copy_from_slice(&small.rgb[3 * y * w..3 * (y + 1) * w]);
    }
    out
}

// ------------------------------------------------------------------ framing

/// How a picture of another shape is put on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Fit {
    /// A part of the picture in the screen's shape fills the screen.
    #[default]
    Crop,
    /// All of the picture, undistorted, with black bars where it does not reach.
    Whole,
    /// All of the picture, pulled to the screen's shape.
    Stretch,
}

impl Fit {
    pub const ALL: [Fit; 3] = [Fit::Crop, Fit::Whole, Fit::Stretch];
    pub const LABELS: [&'static str; 3] = ["Crop", "Fit", "Stretch"];
}

/// The part of the picture that goes on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    pub fit: Fit,
    /// For [`Fit::Crop`]: 1 takes the largest part that has the screen's shape; 2 half of that
    /// each way; up to [`ZOOM_MAX`].
    pub zoom: f32,
    /// For [`Fit::Crop`]: the middle of the part, 0 to 1 across and down the picture. Kept
    /// where the part stays inside the picture by [`Framing::region`].
    pub centre: [f32; 2],
}

impl Default for Framing {
    fn default() -> Framing {
        Framing {
            fit: Fit::Crop,
            zoom: 1.0,
            centre: [0.5, 0.5],
        }
    }
}

impl Framing {
    /// The cropped part `[x, y, w, h]` of a `width` x `height` picture, in its pixels.
    pub fn region(&self, width: usize, height: usize) -> [f32; 4] {
        let (w, h) = (width as f32, height as f32);
        let shape = SCREEN_W as f32 / SCREEN_H as f32;
        let (full_w, full_h) = if w / h > shape {
            (h * shape, h)
        } else {
            (w, w / shape)
        };
        let zoom = self.zoom.clamp(1.0, ZOOM_MAX);
        let (part_w, part_h) = (full_w / zoom, full_h / zoom);
        let x = (self.centre[0] * w - part_w / 2.0).clamp(0.0, w - part_w);
        let y = (self.centre[1] * h - part_h / 2.0).clamp(0.0, h - part_h);
        [x, y, part_w, part_h]
    }

    /// The same framing with its centre where [`Framing::region`] puts it.
    pub fn settled(mut self, width: usize, height: usize) -> Framing {
        self.zoom = self.zoom.clamp(1.0, ZOOM_MAX);
        let [x, y, w, h] = self.region(width, height);
        self.centre = [(x + w / 2.0) / width as f32, (y + h / 2.0) / height as f32];
        self
    }
}

/// The screen's picture of `src` under `framing`, in the keyboard's colours.
pub fn render(src: &Picture, framing: &Framing) -> Frame {
    let whole = [0.0, 0.0, src.width as f32, src.height as f32];
    let screen = match framing.fit {
        Fit::Crop => resample(
            src,
            framing.region(src.width, src.height),
            SCREEN_W,
            SCREEN_H,
        ),
        Fit::Whole => fit_inside(src, SCREEN_W, SCREEN_H),
        Fit::Stretch => resample(src, whole, SCREEN_W, SCREEN_H),
    };
    let pixels = screen
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&p| rgb565::from_rgb888(p))
        .collect();
    Frame::new(pixels).expect("a screenful of pixels")
}

// ----------------------------------------------------------------- schedule

/// What happens to the rest of the keyboard's frames when fewer GIF frames are chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Fill {
    /// Each chosen frame is shown for longer, as evenly as it goes.
    #[default]
    Stretch,
    /// The chosen frames play again from the first.
    Repeat,
    /// They play once and the last one stays.
    HoldLast,
}

impl Fill {
    pub const ALL: [Fill; 3] = [Fill::Stretch, Fill::Repeat, Fill::HoldLast];
    pub const LABELS: [&'static str; 3] = ["Slow down", "Repeat", "Hold the last"];
}

/// Which chosen frame each of the keyboard's frames shows. With more chosen than the keyboard
/// has, evenly spaced ones are taken, the first and the last among them. `None` when nothing
/// is chosen.
pub fn schedule(chosen: &[usize], fill: Fill) -> Option<[usize; STARTUP_FRAMES]> {
    schedule_to(chosen, fill, STARTUP_FRAMES)
        .map(|slots| slots.try_into().expect("as many as asked for"))
}

/// [`schedule`] for a run of `length` frames, as an image slot has. `None` when nothing is chosen
/// or the run has no frames.
pub fn schedule_to(chosen: &[usize], fill: Fill, length: usize) -> Option<Vec<usize>> {
    let n = chosen.len();
    if n == 0 || length == 0 {
        return None;
    }
    let pick = |k: usize| {
        if n >= length {
            // Evenly spaced, the first and the last among them; a single frame is the first.
            (2 * k * (n - 1) + length.saturating_sub(1)) / (2 * length.saturating_sub(1)).max(1)
        } else {
            match fill {
                Fill::Stretch => k * n / length,
                Fill::Repeat => k % n,
                Fill::HoldLast => k.min(n - 1),
            }
        }
    };
    Some((0..length).map(|k| chosen[pick(k)]).collect())
}

/// As many frames as the keyboard plays, evenly spaced from `first` to `last`; all of them when
/// there are no more than that.
pub fn spread(first: usize, last: usize) -> Vec<usize> {
    spread_to(first, last, STARTUP_FRAMES)
}

/// At most `count` frames, evenly spaced from `first` to `last`; all of them when there are no
/// more than that.
pub fn spread_to(first: usize, last: usize, count: usize) -> Vec<usize> {
    let (first, last) = (first.min(last), first.max(last));
    let all: Vec<usize> = (first..=last).collect();
    if all.len() <= count {
        return all;
    }
    schedule_to(&all, Fill::Stretch, count).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_png_is_a_clip_of_one_frame_with_its_transparent_parts_black() {
        let png_of = |color: png::ColorType, width: u32, height: u32, data: &[u8]| {
            let mut bytes = Vec::new();
            let mut encoder = png::Encoder::new(&mut bytes, width, height);
            encoder.set_color(color);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(data).unwrap();
            drop(writer);
            bytes
        };
        // Red, half-clear green, clear blue, white.
        let rgba = [
            255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 255, 255, 255, 255,
        ];
        let clip = decode(&png_of(png::ColorType::Rgba, 2, 2, &rgba)).unwrap();
        assert_eq!(
            (clip.frames.len(), clip.size, clip.left_out),
            (1, (2, 2), 0)
        );
        assert_eq!(
            clip.frames[0].rgb,
            [255, 0, 0, 0, 128, 0, 0, 0, 0, 255, 255, 255]
        );
        let grey = decode(&png_of(png::ColorType::Grayscale, 3, 1, &[0, 100, 255])).unwrap();
        assert_eq!(grey.frames[0].rgb, [0, 0, 0, 100, 100, 100, 255, 255, 255]);
        let rgb = decode(&png_of(png::ColorType::Rgb, 1, 2, &[1, 2, 3, 4, 5, 6])).unwrap();
        assert_eq!(
            (rgb.kept(), &rgb.frames[0].rgb[..]),
            ((1, 2), &[1, 2, 3, 4, 5, 6][..])
        );
        // One frame fills a run of any length.
        assert_eq!(schedule_to(&[0], Fill::Repeat, 3), Some(vec![0, 0, 0]));
        let whole = png_of(png::ColorType::Rgb, 1, 2, &[1, 2, 3, 4, 5, 6]);
        assert!(
            decode(&whole[..whole.len() - 20]).is_err(),
            "a PNG cut short is refused"
        );
    }

    #[test]
    fn a_run_of_any_length_is_laid_out_like_the_startup_animation() {
        let chosen: Vec<usize> = (10..20).collect();
        assert_eq!(
            schedule_to(&chosen, Fill::Stretch, 4),
            Some(vec![10, 13, 16, 19]),
            "evenly, first and last among them"
        );
        assert_eq!(
            schedule_to(&chosen, Fill::Stretch, 10),
            Some(chosen.clone())
        );
        assert_eq!(
            schedule_to(&chosen, Fill::Repeat, 1),
            Some(vec![10]),
            "a single frame is the first"
        );
        assert_eq!(
            schedule_to(&[3, 5], Fill::Stretch, 5),
            Some(vec![3, 3, 3, 5, 5])
        );
        assert_eq!(
            schedule_to(&[3, 5], Fill::Repeat, 5),
            Some(vec![3, 5, 3, 5, 3])
        );
        assert_eq!(
            schedule_to(&[3, 5], Fill::HoldLast, 5),
            Some(vec![3, 5, 5, 5, 5])
        );
        assert_eq!(
            (
                schedule_to(&[], Fill::Stretch, 5),
                schedule_to(&[1], Fill::Stretch, 0)
            ),
            (None, None)
        );
        let all: Vec<usize> = (0..90).collect();
        assert_eq!(
            schedule_to(&all, Fill::Stretch, STARTUP_FRAMES).unwrap()[..],
            schedule(&all, Fill::Stretch).unwrap()[..]
        );
        assert_eq!(
            (spread_to(0, 9, 3), spread_to(4, 6, 90), spread_to(0, 99, 1)),
            (vec![0, 5, 9], vec![4, 5, 6], vec![0])
        );
    }

    /// A GIF made here: each frame is `(left, top, width, height, colour index, disposal)`.
    type Patch = (u16, u16, u16, u16, u8, gif::DisposalMethod);
    fn gif_of(width: u16, height: u16, palette: &[u8], patches: &[Patch], delay: u16) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = gif::Encoder::new(&mut bytes, width, height, palette).unwrap();
            for &(left, top, w, h, index, dispose) in patches {
                let frame = gif::Frame {
                    left,
                    top,
                    width: w,
                    height: h,
                    delay,
                    dispose,
                    transparent: Some(0),
                    buffer: vec![index; usize::from(w) * usize::from(h)].into(),
                    ..gif::Frame::default()
                };
                encoder.write_frame(&frame).unwrap();
            }
        }
        bytes
    }

    // Index 0 is the transparent one.
    const PALETTE: [u8; 12] = [9, 9, 9, 255, 0, 0, 0, 255, 0, 0, 0, 255];
    const RED: [u8; 3] = [255, 0, 0];
    const GREEN: [u8; 3] = [0, 255, 0];
    const BLUE: [u8; 3] = [0, 0, 255];
    const BLACK: [u8; 3] = [0, 0, 0];

    #[test]
    fn a_gifs_patches_are_laid_onto_the_picture_as_its_disposal_says() {
        use gif::DisposalMethod::{Background, Keep, Previous};
        let bytes = gif_of(
            4,
            2,
            &PALETTE,
            &[
                (0, 0, 4, 2, 1, Keep),       // all red
                (0, 0, 2, 2, 2, Previous),   // green on the left, taken away again
                (2, 0, 2, 2, 3, Background), // blue on the right, then cleared
                (0, 0, 1, 1, 0, Keep),       // a transparent patch: changes nothing
            ],
            7,
        );
        let clip = decode_gif(&bytes).unwrap();
        assert_eq!(
            (clip.size, clip.frames.len(), clip.left_out),
            ((4, 2), 4, 0)
        );
        assert_eq!(clip.delays_ms, [70; 4]);
        assert_eq!(clip.duration_ms(), 280);
        let row = |frame: usize| {
            (0..4)
                .map(|x| clip.frames[frame].pixel(x, 1))
                .collect::<Vec<_>>()
        };
        assert_eq!(row(0), [RED, RED, RED, RED]);
        assert_eq!(row(1), [GREEN, GREEN, RED, RED]);
        assert_eq!(
            row(2),
            [RED, RED, BLUE, BLUE],
            "the green patch was put back to what was there"
        );
        assert_eq!(
            row(3),
            [RED, RED, BLACK, BLACK],
            "the blue patch was cleared, and nothing is behind it"
        );
        assert!(decode_gif(b"not a gif at all").is_err());
        assert_eq!(
            decode(b"not a gif at all").unwrap_err(),
            "this is neither a GIF nor a PNG"
        );
        assert_eq!(
            decode(&bytes).unwrap().frames,
            clip.frames,
            "a GIF is told by its first bytes"
        );
        assert!(decode_gif(&bytes[..20]).is_err());
    }

    #[test]
    fn a_large_gif_is_kept_smaller_and_a_long_one_is_cut() {
        assert_eq!(kept_size(500, 280, 100), (500, 280));
        let (w, h) = kept_size(1920, 1080, 30);
        assert!((w, h) == (960, 540), "{w} x {h}");
        // Many frames: less of each, but still more than the screen.
        let (w, h) = kept_size(1920, 1080, MAX_FRAMES);
        assert!(
            w * h * 3 * MAX_FRAMES <= KEEP_BYTES && w >= 2 * SCREEN_W,
            "{w} x {h}"
        );

        let patches: Vec<Patch> = (0..MAX_FRAMES + 5)
            .map(|i| (0, 0, 1, 1, 1 + (i % 3) as u8, gif::DisposalMethod::Keep))
            .collect();
        let clip = decode_gif(&gif_of(1, 1, &PALETTE, &patches, 0)).unwrap();
        assert_eq!((clip.frames.len(), clip.left_out), (MAX_FRAMES, 5));
        assert_eq!(
            clip.delays_ms[0], 100,
            "no delay given plays as a tenth of a second"
        );
    }

    #[test]
    fn shrinking_averages_and_magnifying_blends() {
        // Left half black, right half white, 8 wide.
        let mut src = Picture::solid(8, 2, BLACK);
        for y in 0..2 {
            for x in 4..8 {
                src.rgb[3 * (y * 8 + x)..][..3].copy_from_slice(&[255; 3]);
            }
        }
        let whole = [0.0, 0.0, 8.0, 2.0];
        assert_eq!(resample(&src, whole, 8, 2), src, "the same size is a copy");
        let small = resample(&src, whole, 2, 1);
        assert_eq!((small.pixel(0, 0), small.pixel(1, 0)), (BLACK, [255; 3]));
        // Three output pixels over eight: the middle one covers both halves equally.
        let odd = resample(&src, whole, 3, 1);
        assert_eq!(odd.pixel(1, 0), [128; 3]);
        // Twice the size: the edge between the halves is blended, the ends are not.
        let big = resample(&src, whole, 16, 4);
        assert_eq!((big.pixel(0, 0), big.pixel(15, 3)), (BLACK, [255; 3]));
        assert_eq!((big.pixel(7, 0), big.pixel(8, 0)), ([64; 3], [191; 3]));
        // A part of it.
        assert_eq!(
            resample(&src, [4.0, 0.0, 4.0, 2.0], 5, 5),
            Picture::solid(5, 5, [255; 3])
        );
    }

    #[test]
    fn the_crop_has_the_screens_shape_and_stays_inside_the_picture() {
        let close = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
        let f = Framing::default();
        assert!(
            close(f.region(480, 270), [0.0, 0.0, 480.0, 270.0]),
            "the same shape: all of it"
        );
        assert!(
            close(f.region(200, 200), [0.0, 43.75, 200.0, 112.5]),
            "a square: its middle band"
        );
        assert!(
            close(f.region(640, 135), [200.0, 0.0, 240.0, 135.0]),
            "a wide strip: its middle"
        );
        let zoomed = Framing { zoom: 2.0, ..f };
        assert!(close(zoomed.region(480, 270), [120.0, 67.5, 240.0, 135.0]));
        // Pushed towards a corner it stops at the edge.
        let corner = Framing {
            zoom: 2.0,
            centre: [0.95, 0.0],
            ..f
        };
        assert!(close(corner.region(480, 270), [240.0, 0.0, 240.0, 135.0]));
        assert_eq!(corner.settled(480, 270).centre, [0.75, 0.25]);
        assert_eq!(Framing { zoom: 99.0, ..f }.settled(480, 270).zoom, ZOOM_MAX);
    }

    #[test]
    fn the_three_fits_put_a_square_picture_on_the_screen_differently() {
        // Top half red, bottom half blue.
        let mut src = Picture::solid(100, 100, RED);
        src.rgb[3 * 50 * 100..].copy_from_slice(&BLUE.repeat(50 * 100));
        let (red, blue) = (rgb565::from_rgb888(RED), rgb565::from_rgb888(BLUE));
        let at = |frame: &Frame, x: usize, y: usize| frame.pixels()[y * SCREEN_W + x];

        let crop = render(&src, &Framing::default());
        assert_eq!(
            (at(&crop, 0, 0), at(&crop, 239, 134)),
            (red, blue),
            "the middle band, edge to edge"
        );
        let whole = render(
            &src,
            &Framing {
                fit: Fit::Whole,
                ..Framing::default()
            },
        );
        assert_eq!(
            (at(&whole, 0, 67), at(&whole, 239, 67)),
            (0, 0),
            "black bars left and right"
        );
        assert_eq!((at(&whole, 120, 0), at(&whole, 120, 134)), (red, blue));
        assert_eq!(
            (at(&whole, 51, 10), at(&whole, 52, 10)),
            (0, red),
            "135 wide, centred"
        );
        assert_eq!((at(&whole, 186, 10), at(&whole, 187, 10)), (red, 0));
        let stretch = render(
            &src,
            &Framing {
                fit: Fit::Stretch,
                ..Framing::default()
            },
        );
        assert_eq!(
            (
                at(&stretch, 0, 0),
                at(&stretch, 239, 134),
                at(&stretch, 0, 66),
                at(&stretch, 0, 68)
            ),
            (red, blue, red, blue)
        );
        // The top of the picture only: all red.
        let top = render(
            &src,
            &Framing {
                zoom: 4.0,
                centre: [0.5, 0.0],
                ..Framing::default()
            },
        );
        assert!(top.pixels().iter().all(|&p| p == red));
    }

    #[test]
    fn the_chosen_frames_are_laid_over_the_keyboards_thirty_four() {
        assert_eq!(schedule(&[], Fill::Stretch), None);
        let all: Vec<usize> = (0..34).collect();
        assert_eq!(
            schedule(&all, Fill::Repeat).unwrap().to_vec(),
            all,
            "34 chosen: one each"
        );

        let three = [5, 7, 9];
        let stretch = schedule(&three, Fill::Stretch).unwrap();
        assert_eq!(
            (
                stretch[0],
                stretch[11],
                stretch[12],
                stretch[22],
                stretch[23],
                stretch[33]
            ),
            (5, 5, 7, 7, 9, 9)
        );
        let repeat = schedule(&three, Fill::Repeat).unwrap();
        assert_eq!(repeat[..7], [5, 7, 9, 5, 7, 9, 5]);
        let hold = schedule(&three, Fill::HoldLast).unwrap();
        assert_eq!((hold[..4].to_vec(), hold[33]), (vec![5, 7, 9, 9], 9));

        // More than fit: evenly spaced, first and last kept, never backwards.
        let many: Vec<usize> = (100..200).collect();
        for fill in Fill::ALL {
            let slots = schedule(&many, fill).unwrap();
            assert_eq!((slots[0], slots[33]), (100, 199));
            assert!(
                slots.windows(2).all(|w| w[1] > w[0] && w[1] - w[0] <= 4),
                "{slots:?}"
            );
        }

        assert_eq!(spread(3, 6), [3, 4, 5, 6]);
        assert_eq!(spread(6, 3), [3, 4, 5, 6]);
        let picked = spread(0, 99);
        assert_eq!((picked.len(), picked[0], picked[33]), (34, 0, 99));
        assert_eq!(schedule(&picked, Fill::Stretch).unwrap().to_vec(), picked);
    }
}
