//! PNG import/export for single images.

use crate::artwork::ImageAsset;
use crate::rgb565;
use std::io::Cursor;

/// Encode an image (all stored rows) as an 8-bit RGB PNG.
pub fn export_png(img: &ImageAsset) -> Result<Vec<u8>, String> {
    let (w, h) = (img.width(), img.height());
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        let data: Vec<u8> = img
            .pixels
            .iter()
            .flat_map(|&p| rgb565::to_rgb888(p))
            .collect();
        writer.write_image_data(&data).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// Result of a PNG import.
pub struct Imported {
    /// Opaque RGB565: any alpha channel ignored. For the Background image.
    pub pixels: Vec<u16>,
    /// The same colours (already rounded to RGB565) with the PNG's alpha kept. For a layer.
    pub rgba: Vec<[u8; 4]>,
    /// Whether the PNG has an alpha channel.
    pub had_alpha: bool,
}

/// Decode a PNG and convert it to RGB565. The PNG must be exactly
/// `width` x `height`; anything else is refused (sizes are fixed by firmware).
/// `pixels` ignores any alpha channel (the screen has no transparency); `rgba` keeps it.
pub fn import_png(bytes: &[u8], width: usize, height: usize) -> Result<Imported, String> {
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec
        .read_info()
        .map_err(|e| format!("not a readable PNG: {e}"))?;
    let (pw, ph) = {
        let info = reader.info();
        (info.width as usize, info.height as usize)
    };
    if (pw, ph) != (width, height) {
        return Err(format!(
            "PNG is {pw}x{ph}, but this image must be exactly {width}x{height}; not imported"
        ));
    }
    let size = reader.output_buffer_size().ok_or("PNG too large")?;
    let mut buf = vec![0u8; size];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("decoding PNG: {e}"))?;
    let (channels, had_alpha) = match frame.color_type {
        png::ColorType::Grayscale => (1, false),
        png::ColorType::GrayscaleAlpha => (2, true),
        png::ColorType::Rgb => (3, false),
        png::ColorType::Rgba => (4, true),
        png::ColorType::Indexed => return Err("unexpected indexed output".into()),
    };
    if frame.bit_depth != png::BitDepth::Eight {
        return Err(format!("unsupported bit depth {:?}", frame.bit_depth));
    }
    let stride = frame.line_size;
    let mut pixels = Vec::with_capacity(width * height);
    let mut rgba = Vec::with_capacity(width * height);
    for y in 0..height {
        let row = &buf[y * stride..];
        for x in 0..width {
            let px = &row[x * channels..x * channels + channels];
            let rgb = if channels <= 2 {
                [px[0]; 3]
            } else {
                [px[0], px[1], px[2]]
            };
            let color = rgb565::from_rgb888(rgb);
            let [r, g, b] = rgb565::to_rgb888(color);
            let alpha = if had_alpha { px[channels - 1] } else { 255 };
            pixels.push(color);
            rgba.push(if alpha == 0 { [0; 4] } else { [r, g, b, alpha] });
        }
    }
    Ok(Imported {
        pixels,
        rgba,
        had_alpha,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artwork::{Artwork, LAYOUT};

    #[test]
    fn export_then_import_is_lossless() {
        let art = Artwork::default_artwork();
        for img in &art.images {
            let png = export_png(img).unwrap();
            let back = import_png(&png, img.width(), img.height()).unwrap();
            assert_eq!(back.pixels, img.pixels);
            assert!(!back.had_alpha);
        }
    }

    #[test]
    fn alpha_is_kept_for_layers_and_dropped_for_opaque_pixels() {
        let mut png = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png, 2, 1);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer
                .write_image_data(&[255, 0, 0, 128, 9, 9, 9, 0])
                .unwrap();
            writer.finish().unwrap();
        }
        let imp = import_png(&png, 2, 1).unwrap();
        assert!(imp.had_alpha);
        assert_eq!(imp.pixels, vec![0xF800, rgb565::from_rgb888([9, 9, 9])]);
        assert_eq!(imp.rgba, vec![[255, 0, 0, 128], [0, 0, 0, 0]]);

        let art = Artwork::default_artwork();
        let opaque = import_png(&export_png(&art.images[18]).unwrap(), 32, 56).unwrap();
        assert!(opaque.rgba.iter().all(|p| p[3] == 255));
    }

    #[test]
    fn size_mismatch_is_refused() {
        let art = Artwork::default_artwork();
        let digit = &art.images[18]; // 32x56
        let png = export_png(digit).unwrap();
        let err = import_png(&png, 16, 24).err().expect("must refuse");
        assert!(err.contains("32x56"), "{err}");
        // Off by one row (the W-indicator quirk): 24x32 PNG into a 24x31 target.
        let w = &art.images[9];
        assert!(import_png(&export_png(w).unwrap(), 24, 31).is_err());
        assert!(import_png(b"not a png", 1, 1).is_err());
    }

    #[test]
    fn rgba_and_gray_pngs_import() {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 2, 1);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[255, 0, 0, 0, 0, 0, 255, 128]).unwrap();
        }
        let imp = import_png(&out, 2, 1).unwrap();
        assert_eq!(imp.pixels, vec![0xF800, 0x001F]);
        assert!(imp.had_alpha);

        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 1, 1);
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[255]).unwrap();
        }
        assert_eq!(import_png(&out, 1, 1).unwrap().pixels, vec![0xFFFF]);
    }

    /// Cross-check the decoder against the reference renderings, when they
    /// are present next to this crate (read-only).
    #[test]
    fn matches_reference_pngs_if_present() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../flash-extracted/clock");
        if !dir.is_dir() {
            eprintln!("reference PNGs not found, skipping");
            return;
        }
        let art = Artwork::default_artwork();
        for (i, slot) in LAYOUT.iter().enumerate() {
            let path = dir.join(format!("{}.png", slot.slug));
            let bytes = std::fs::read(&path).unwrap();
            let img = &art.images[i];
            let imp = import_png(&bytes, img.width(), img.height()).unwrap();
            assert_eq!(imp.pixels, img.pixels, "{}", slot.slug);
            // And our export is pixel-identical to the reference rendering.
            let mut dec = png::Decoder::new(Cursor::new(&bytes));
            dec.set_transformations(png::Transformations::normalize_to_color8());
            let mut r = dec.read_info().unwrap();
            let mut buf = vec![0; r.output_buffer_size().unwrap()];
            r.next_frame(&mut buf).unwrap();
            let ours: Vec<u8> = img
                .pixels
                .iter()
                .flat_map(|&p| rgb565::to_rgb888(p))
                .collect();
            assert_eq!(&buf[..ours.len()], &ours[..], "{}", slot.slug);
        }
    }
}
