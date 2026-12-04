//! Self-contained project file (`*.gmk87clock`, JSON).
//!
//! ```json
//! { "format": "gmk87-clock-artwork", "version": 1,
//!   "images": [ { "index": 0, "name": "Background",
//!                 "x0": 0, "y0": 0, "x1": 240, "y1": 135, "stored_height": 135,
//!                 "rgb565_be_base64": "<width*stored_height*2 bytes, base64>" }, ... ] }
//! ```
//! Header values are stored verbatim and `stored_height` separately, so the
//! W-indicator 31/32 quirk survives a round trip.
//!
//! Version 3 is layered. `rgb565_be_base64` is still the finished image, as the firmware gets it,
//! so a tool that only wants the artwork reads it exactly as before. On top of that:
//!
//! ```json
//! "background_rgb565_be_base64": "<the opaque background under the layers>",
//! "layers": [ { "name": "Layer 1", "visible": true, "opacity": 100, "blend": "normal",
//!               "rgba_base64": "<width*stored_height*4 bytes, straight alpha>" }, ... ]
//! ```
//! Layers are listed bottom first. Only image 0, the Background, has an opaque background (left
//! out when it has no layers, as it is then the finished image). Every other image is its layers
//! alone: where they are transparent the Background image shows, and the finished image has that
//! piece of it baked in. A text layer also has `"text"`: what it says, its font, size, colour
//! and position, so it stays editable; its `rgba_base64` is that text as last drawn, so the file
//! opens the same on a machine without the font.
//!
//! Version 2 had layers over an opaque background in every image, and version 1 none. Both are
//! still read: see [`from_json_layered`].

use crate::artwork::{Artwork, IMAGE_COUNT, ImageAsset, LAYOUT, idx};
use crate::layers::{
    ARTWORK_LAYER, BACKGROUND, Blend, Document, Layer, Stack, TextSpec, backdrop, key_out,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

pub const FORMAT_ID: &str = "gmk87-clock-artwork";
/// The newest version this build reads and writes.
pub const FORMAT_VERSION: u32 = 3;
pub const EXTENSION: &str = "gmk87clock";

#[derive(Serialize, Deserialize)]
struct ProjectFile {
    format: String,
    version: u32,
    images: Vec<ImageEntry>,
}

#[derive(Serialize, Deserialize)]
struct ImageEntry {
    index: usize,
    /// Informational only; ignored on load.
    name: String,
    x0: u16,
    y0: u16,
    x1: u16,
    y1: u16,
    stored_height: u16,
    /// The flattened image.
    rgb565_be_base64: String,
    /// Present only when the image has layers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    background_rgb565_be_base64: Option<String>,
    /// Bottom first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    layers: Vec<LayerEntry>,
}

#[derive(Serialize, Deserialize)]
struct LayerEntry {
    name: String,
    visible: bool,
    opacity: u8,
    blend: Blend,
    /// For a text layer, `text` is what it says and how; these pixels are that text as last drawn.
    rgba_base64: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<TextSpec>,
}

fn encode_565(pixels: &[u16]) -> String {
    let mut bytes = Vec::with_capacity(pixels.len() * 2);
    for p in pixels {
        bytes.extend_from_slice(&p.to_be_bytes());
    }
    B64.encode(&bytes)
}

fn decode_565(i: usize, what: &str, text: &str) -> Result<Vec<u16>, String> {
    let bytes = B64
        .decode(text.as_bytes())
        .map_err(|err| format!("image {i}: bad base64 in {what}: {err}"))?;
    if bytes.len() % 2 != 0 {
        return Err(format!("image {i}: odd number of pixel bytes in {what}"));
    }
    Ok(bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_be_bytes(c))
        .collect())
}

/// Serialise artwork alone, with no layers (version 1): every image as the firmware has it.
pub fn to_json(art: &Artwork) -> Result<String, String> {
    art.validate()?;
    let images = art
        .images
        .iter()
        .enumerate()
        .map(|(i, img)| entry(i, img, None, Vec::new()));
    let pf = ProjectFile {
        format: FORMAT_ID.into(),
        version: 1,
        images: images.collect(),
    };
    serde_json::to_string_pretty(&pf).map_err(|e| e.to_string())
}

fn entry(
    i: usize,
    img: &ImageAsset,
    background: Option<String>,
    layers: Vec<LayerEntry>,
) -> ImageEntry {
    ImageEntry {
        index: i,
        name: LAYOUT[i].slug.to_string(),
        x0: img.header[0],
        y0: img.header[1],
        x1: img.header[2],
        y1: img.header[3],
        stored_height: img.stored_height,
        rgb565_be_base64: encode_565(&img.pixels),
        background_rgb565_be_base64: background,
        layers,
    }
}

/// Serialise the layered document (version 3). `art` is `doc` flattened; it supplies each
/// image's header and the finished pixels.
pub fn to_json_layered(art: &Artwork, doc: &Document) -> Result<String, String> {
    art.validate()?;
    if doc.stacks.len() != IMAGE_COUNT {
        return Err(format!(
            "expected {IMAGE_COUNT} layer stacks, got {}",
            doc.stacks.len()
        ));
    }
    let mut images = Vec::with_capacity(IMAGE_COUNT);
    for (i, (img, stack)) in art.images.iter().zip(&doc.stacks).enumerate() {
        if (stack.width, stack.height) != (img.width(), img.height()) {
            return Err(format!(
                "image {i} ({}): layers are {}x{}, expected {}x{}",
                LAYOUT[i].name,
                stack.width,
                stack.height,
                img.width(),
                img.height()
            ));
        }
        if stack.background.is_some() != (i == idx::BACKGROUND) {
            return Err(format!(
                "image {i} ({}): only the Background image has an opaque background",
                LAYOUT[i].name
            ));
        }
        // An opaque background with no layers over it is the finished image, already written.
        let background = stack
            .background
            .as_ref()
            .filter(|_| !stack.layers.is_empty())
            .map(|own| encode_565(own));
        let layers = stack
            .layers
            .iter()
            .map(|l| LayerEntry {
                name: l.name.clone(),
                visible: l.visible,
                opacity: l.opacity.min(100),
                blend: l.blend,
                rgba_base64: B64.encode(l.pixels.as_flattened()),
                text: l.text.clone(),
            })
            .collect();
        images.push(entry(i, img, background, layers));
    }
    let pf = ProjectFile {
        format: FORMAT_ID.into(),
        version: FORMAT_VERSION,
        images,
    };
    serde_json::to_string_pretty(&pf).map_err(|e| e.to_string())
}

/// Parse a project, discarding any layers: the flattened artwork only.
pub fn from_json(text: &str) -> Result<Artwork, String> {
    from_json_layered(text).map(|(art, _)| art)
}

/// Parse a project of any supported version into the flattened artwork and its layers.
///
/// In versions 1 and 2 every image was opaque. Reading those, an image's opaque pixels become
/// its bottom layer, transparent wherever they match the Background image behind them, so the
/// image looks the same and the Background now shows through it.
pub fn from_json_layered(text: &str) -> Result<(Artwork, Document), String> {
    let pf: ProjectFile =
        serde_json::from_str(text).map_err(|e| format!("not a valid project file: {e}"))?;
    if pf.format != FORMAT_ID {
        return Err(format!(
            "unknown format {:?} (expected {FORMAT_ID:?})",
            pf.format
        ));
    }
    if pf.version == 0 || pf.version > FORMAT_VERSION {
        return Err(format!(
            "unsupported project version {} (this build reads up to {FORMAT_VERSION})",
            pf.version
        ));
    }
    if pf.images.len() != IMAGE_COUNT {
        return Err(format!(
            "expected {IMAGE_COUNT} images, found {}",
            pf.images.len()
        ));
    }
    let opaque_images = pf.version < 3;
    let mut images = Vec::with_capacity(IMAGE_COUNT);
    let mut stacks: Vec<Stack> = Vec::with_capacity(IMAGE_COUNT);
    // The flattened Background image, which is read first.
    let mut screen = Vec::new();
    for (i, e) in pf.images.into_iter().enumerate() {
        if e.index != i {
            return Err(format!("image entry {i} has index {}", e.index));
        }
        let mut img = ImageAsset {
            header: [e.x0, e.y0, e.x1, e.y1],
            stored_height: e.stored_height,
            pixels: decode_565(i, "the image", &e.rgb565_be_base64)?,
        };
        let slot = &LAYOUT[i];
        if img.header != slot.header || img.stored_height != slot.stored_height {
            return Err(format!(
                "image {i} ({}): header {:?} with {} stored rows, expected {:?} with {}",
                slot.name, img.header, img.stored_height, slot.header, slot.stored_height
            ));
        }
        let (w, h) = (img.width(), img.height());
        if img.pixels.len() != w * h {
            return Err(format!(
                "image {i} ({}): {} pixels, expected {}",
                slot.name,
                img.pixels.len(),
                w * h
            ));
        }
        // The opaque pixels under the entry's layers, if it has any.
        let opaque = match &e.background_rgb565_be_base64 {
            Some(text) => Some(decode_565(i, "the background", text)?),
            None if i == idx::BACKGROUND || opaque_images => Some(img.pixels.clone()),
            None => None,
        };
        if let Some(opaque) = &opaque
            && opaque.len() != w * h
        {
            return Err(format!(
                "image {i}: background has {} pixels, expected {}",
                opaque.len(),
                w * h
            ));
        }
        let mut stack = match opaque {
            Some(own) if i == idx::BACKGROUND => Stack::new(w, h, own),
            Some(painted) if opaque_images => {
                let mut stack = Stack::transparent(w, h);
                let behind = backdrop(i, w, h, &screen);
                let id = stack.add_layer(BACKGROUND, ARTWORK_LAYER);
                stack.replace_rgba(id, key_out(&painted, &behind));
                stack
            }
            Some(_) => {
                return Err(format!(
                    "image {i} ({}): only the Background image has an opaque background",
                    slot.name
                ));
            }
            None => Stack::transparent(w, h),
        };
        for (n, l) in e.layers.into_iter().enumerate() {
            let bytes = B64
                .decode(l.rgba_base64.as_bytes())
                .map_err(|err| format!("image {i}, layer {n}: bad base64: {err}"))?;
            if bytes.len() != w * h * 4 {
                return Err(format!(
                    "image {i}, layer {n} ({:?}): {} bytes, expected {}",
                    l.name,
                    bytes.len(),
                    w * h * 4
                ));
            }
            if l.opacity > 100 {
                return Err(format!(
                    "image {i}, layer {n}: opacity {} is over 100",
                    l.opacity
                ));
            }
            stack.layers.push(Layer {
                name: l.name,
                visible: l.visible,
                opacity: l.opacity,
                blend: l.blend,
                pixels: Arc::new(bytes.as_chunks::<4>().0.to_vec()),
                text: l.text,
            });
        }
        // The layers are the truth: the stored flattened image is for other tools to read.
        if i == idx::BACKGROUND {
            screen = stack.flatten();
            img.pixels = screen.clone();
        }
        images.push(img);
        stacks.push(stack);
    }
    let doc = Document { stacks };
    for (img, pixels) in images.iter_mut().zip(doc.flatten_all()) {
        img.pixels = pixels;
    }
    let art = Artwork { images };
    art.validate()?;
    Ok((art, doc))
}

fn write_atomically(json: String, path: &Path) -> Result<(), String> {
    // Write to a temporary sibling and rename so a failed write never
    // truncates an existing project.
    let tmp = path.with_extension("tmp-save");
    std::fs::write(&tmp, json).map_err(|e| format!("writing {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("renaming to {}: {e}", path.display()))
}

pub fn save_file(art: &Artwork, path: &Path) -> Result<(), String> {
    write_atomically(to_json(art)?, path)
}

pub fn load_file(path: &Path) -> Result<Artwork, String> {
    load_project(path).map(|(art, _)| art)
}

/// Save the artwork with its layers.
pub fn save_project(art: &Artwork, doc: &Document, path: &Path) -> Result<(), String> {
    write_atomically(to_json_layered(art, doc)?, path)
}

/// Load the artwork with its layers (none for a version 1 file).
pub fn load_project(path: &Path) -> Result<(Artwork, Document), String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    from_json_layered(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_round_trips_exactly() {
        let art = Artwork::default_artwork();
        let back = from_json(&to_json(&art).unwrap()).unwrap();
        assert_eq!(back, art);
        assert_eq!(back.images[9].header, [128, 0, 152, 31]);
        assert_eq!(back.images[9].stored_height, 32);
        assert!(back.to_blob().unwrap() == crate::artwork::DEFAULT_BLOB);
    }

    #[test]
    fn edited_artwork_round_trips_through_a_file() {
        let mut art = Artwork::default_artwork();
        // Touch every image with a distinctive pattern, including the
        // hidden 32nd row of the W indicators.
        for (i, img) in art.images.iter_mut().enumerate() {
            for (j, p) in img.pixels.iter_mut().enumerate() {
                if (i + j) % 7 == 0 {
                    *p = (i as u16).wrapping_mul(997) ^ (j as u16);
                }
            }
        }
        let dir = std::env::temp_dir().join(format!("gmk87-proj-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.gmk87clock");
        save_file(&art, &path).unwrap();
        let back = load_file(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(back, art);
    }

    #[test]
    fn rejects_bad_files() {
        let good = to_json(&Artwork::default_artwork()).unwrap();
        assert!(from_json("{}").is_err());
        // A version 2 file needn't have layers; a newer version is refused.
        assert!(from_json(&good.replacen("\"version\": 1", "\"version\": 2", 1)).is_ok());
        assert!(from_json(&good.replacen("\"version\": 1", "\"version\": 4", 1)).is_err());
        assert!(from_json(&good.replacen("\"version\": 1", "\"version\": 0", 1)).is_err());
        assert!(from_json(&good.replacen(FORMAT_ID, "something-else", 1)).is_err());
        // Changing a header (and so the size) is refused.
        assert!(from_json(&good.replacen("\"y1\": 31", "\"y1\": 32", 1)).is_err());
    }

    fn layered() -> (Artwork, Document) {
        let mut art = Artwork::default_artwork();
        let mut doc = Document::from_artwork(&art);
        // A digit: its artwork layer, plus ink and a text layer above.
        let stack = &mut doc.stacks[20];
        let low = stack.add_layer(1, "ink");
        stack.paint(low, &[0, 5, 9], 0xF800);
        let high = stack.add_layer(low, "glow");
        stack.paint(high, &[5, 6], 0xFFFF);
        stack.layers[2].text = Some(TextSpec {
            text: "12:34".into(),
            font: "Some Sans".into(),
            font_file: Some("/fonts/some sans.ttf".into()),
            size: 14,
            color: 0xFFFF,
            at: (-2, 3),
            smooth: true,
        });
        stack.layers[2].opacity = 40;
        stack.layers[2].blend = Blend::Screen;
        stack.layers[1].visible = false;
        // And a layer over the Background image, which shows through everything else.
        let stack = &mut doc.stacks[idx::BACKGROUND];
        let id = stack.add_layer(BACKGROUND, "stripe");
        stack.paint(
            id,
            &(0..240 * 135).filter(|i| i % 7 == 0).collect::<Vec<_>>(),
            0x001F,
        );
        for (img, pixels) in art.images.iter_mut().zip(doc.flatten_all()) {
            img.pixels = pixels;
        }
        (art, doc)
    }

    #[test]
    fn layers_round_trip_and_the_flattened_image_is_still_there() {
        let (art, doc) = layered();
        let json = to_json_layered(&art, &doc).unwrap();
        assert!(json.contains("\"version\": 3"));
        assert!(json.contains("\"blend\": \"screen\""));
        assert!(json.contains("\"text\": \"12:34\"") && json.contains("\"font\": \"Some Sans\""));
        assert_eq!(
            json.matches("\"font\"").count(),
            1,
            "only the text layer has text"
        );
        assert_eq!(
            json.matches("background_rgb565_be_base64").count(),
            1,
            "only image 0 has a background"
        );
        let (art2, doc2) = from_json_layered(&json).unwrap();
        assert_eq!(doc2, doc);
        assert_eq!(art2, art);
        assert_ne!(art, Artwork::default_artwork(), "the layers show");
        assert_ne!(
            art.images[30],
            Artwork::default_artwork().images[30],
            "the stripe shows through PM"
        );
        // A reader that ignores layers gets the finished image.
        assert_eq!(from_json(&json).unwrap(), art);
        assert!(art2.to_blob().is_ok());
    }

    #[test]
    fn older_files_open_with_their_painted_backgrounds_made_transparent() {
        // Version 1: flattened images only.
        let art = Artwork::default_artwork();
        let (art1, doc1) = from_json_layered(&to_json(&art).unwrap()).unwrap();
        assert_eq!(art1, art);
        assert_eq!(doc1, Document::from_artwork(&art));

        // Version 2: an opaque background under the layers of any image.
        let mut pf: ProjectFile = serde_json::from_str(&to_json(&art).unwrap()).unwrap();
        pf.version = 2;
        let digit = &art.images[20];
        let mut ink = vec![[0u8; 4]; digit.pixels.len()];
        ink[3] = [255, 0, 0, 255];
        pf.images[20].background_rgb565_be_base64 = Some(encode_565(&digit.pixels));
        pf.images[20].layers = vec![LayerEntry {
            name: "ink".into(),
            visible: true,
            opacity: 100,
            blend: Blend::Normal,
            rgba_base64: B64.encode(ink.as_flattened()),
            text: None,
        }];
        let (art2, doc2) = from_json_layered(&serde_json::to_string(&pf).unwrap()).unwrap();
        let stack = &doc2.stacks[20];
        assert!(stack.background.is_none());
        assert_eq!((stack.name(1), stack.name(2)), (ARTWORK_LAYER, "ink"));
        assert_eq!(
            stack.layers[0],
            Document::from_artwork(&art).stacks[20].layers[0]
        );
        assert_eq!(art2.images[20].pixels[3], 0xF800);
        assert_eq!(art2.images[20].pixels[4..], digit.pixels[4..]);
        assert_eq!(art2.images[21], art.images[21]);
    }

    #[test]
    fn rejects_malformed_layers() {
        let (art, doc) = layered();
        let json = to_json_layered(&art, &doc).unwrap();
        assert!(
            from_json_layered(&json.replacen("\"opacity\": 40", "\"opacity\": 140", 1)).is_err()
        );
        assert!(
            from_json_layered(&json.replacen("\"blend\": \"screen\"", "\"blend\": \"sparkle\"", 1))
                .is_err()
        );
        // A layer of the wrong size.
        let mut short = doc.clone();
        short.stacks[20].layers[0].pixels = Arc::new(vec![[0; 4]; 3]);
        let bad = to_json_layered(&art, &short).unwrap_or_default();
        assert!(bad.is_empty() || from_json_layered(&bad).is_err());
        // In version 3 only the Background image has an opaque background.
        let mut pf: ProjectFile = serde_json::from_str(&json).unwrap();
        pf.images[20].background_rgb565_be_base64 = Some(encode_565(&art.images[20].pixels));
        assert!(from_json_layered(&serde_json::to_string(&pf).unwrap()).is_err());
    }
}
