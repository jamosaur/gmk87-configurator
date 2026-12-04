//! Layers. Every image is a stack of RGBA layers, each transparent until drawn on. Only the
//! Background image has an opaque bottom of its own. Every other image is transparent at the
//! bottom: what shows there is the Background image, at the place the firmware draws that image
//! on the screen. The firmware has no transparency, so flattening an image ([`Document::flatten`])
//! bakes that piece of the Background in, and that is what `Artwork` holds.
//!
//! Layers are addressed by a *layer id*: 0 is the bottom (the opaque background, or the
//! Background image showing through), `n` is the n-th layer above it.

use crate::artwork::{Artwork, LAYOUT, SCREEN_H, SCREEN_W, idx};
use crate::edit::flood_fill;
use crate::rgb565;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

/// Straight-alpha sRGB.
pub type Rgba = [u8; 4];
pub const CLEAR: Rgba = [0, 0, 0, 0];
pub const BACKGROUND: usize = 0;

/// How a layer's colour combines with what is below it, before its alpha is applied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Add,
    Difference,
}

impl Blend {
    pub const ALL: [Blend; 8] = [
        Blend::Normal,
        Blend::Multiply,
        Blend::Screen,
        Blend::Overlay,
        Blend::Darken,
        Blend::Lighten,
        Blend::Add,
        Blend::Difference,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Blend::Normal => "Normal",
            Blend::Multiply => "Multiply",
            Blend::Screen => "Screen",
            Blend::Overlay => "Overlay",
            Blend::Darken => "Darken",
            Blend::Lighten => "Lighten",
            Blend::Add => "Add",
            Blend::Difference => "Difference",
        }
    }

    /// One channel: `base` is what is below, `top` is this layer.
    pub fn mix(self, base: u8, top: u8) -> u8 {
        let (b, t) = (base as u32, top as u32);
        let div = |v: u32| (v + 127) / 255;
        let v = match self {
            Blend::Normal => t,
            Blend::Multiply => div(b * t),
            Blend::Screen => 255 - div((255 - b) * (255 - t)),
            Blend::Overlay => {
                if b < 128 {
                    div(2 * b * t)
                } else {
                    255 - div(2 * (255 - b) * (255 - t))
                }
            }
            Blend::Darken => b.min(t),
            Blend::Lighten => b.max(t),
            Blend::Add => b + t,
            Blend::Difference => b.abs_diff(t),
        };
        v.min(255) as u8
    }
}

/// Text that a layer shows. The layer keeps it as text, so it can be edited, restyled and moved
/// without loss; it only becomes pixels for good when the image is flattened for export.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSpec {
    pub text: String,
    /// Font family name.
    pub font: String,
    /// The file the font was loaded from, when it isn't an installed font.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_file: Option<PathBuf>,
    /// Pixels per em.
    pub size: u32,
    /// RGB565.
    pub color: u16,
    /// Top-left of the line, in image pixels. May lie outside the image.
    pub at: (i32, i32),
    /// Antialiased edges. Off, each pixel is fully the colour or untouched.
    pub smooth: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    /// 0..=100 percent.
    pub opacity: u8,
    pub blend: Blend,
    /// `width * height` pixels, row-major. Shared so that undo snapshots are cheap.
    pub pixels: Arc<Vec<Rgba>>,
    /// Set on a text layer, whose `pixels` are then only this text as last drawn: tools don't
    /// paint on it, and changing the text redraws them.
    pub text: Option<TextSpec>,
}

impl Layer {
    pub fn transparent(name: impl Into<String>, width: usize, height: usize) -> Layer {
        Layer {
            name: name.into(),
            visible: true,
            opacity: 100,
            blend: Blend::Normal,
            pixels: Arc::new(vec![CLEAR; width * height]),
            text: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.pixels.iter().all(|p| p[3] == 0)
    }

    /// The smallest rectangle holding everything drawn on the layer, as inclusive pixel
    /// corners (x0, y0, x1, y1) in an image `width` wide. `None` for an empty layer.
    pub fn bounds(&self, width: usize) -> Option<(usize, usize, usize, usize)> {
        let mut found: Option<(usize, usize, usize, usize)> = None;
        for (i, p) in self.pixels.iter().enumerate() {
            if p[3] > 0 {
                let (x, y) = (i % width, i / width);
                found = Some(match found {
                    Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                    None => (x, y, x, y),
                });
            }
        }
        found
    }
}

/// A fully opaque pixel of an RGB565 colour.
pub fn opaque(color: u16) -> Rgba {
    let [r, g, b] = rgb565::to_rgb888(color);
    [r, g, b, 255]
}

/// `top` drawn over `under` with coverage `alpha` (straight alpha, source-over).
fn over(under: Rgba, top: [u8; 3], alpha: u8) -> Rgba {
    let (a, ua) = (alpha as u32, under[3] as u32);
    let out_a = a + (ua * (255 - a) + 127) / 255;
    if out_a == 0 {
        return CLEAR;
    }
    let ch = |t: u8, u: u8| {
        let num = t as u32 * a * 255 + u as u32 * ua * (255 - a);
        ((num + out_a * 255 / 2) / (out_a * 255)).min(255) as u8
    };
    [
        ch(top[0], under[0]),
        ch(top[1], under[1]),
        ch(top[2], under[2]),
        out_a.min(255) as u8,
    ]
}

/// Draws a coverage mask (0..=255 per pixel, `cw` wide) in `color` onto `pixels` (`w` wide, `h`
/// high) with its top-left at (x, y), clipped. With `smooth` off, coverage is thresholded to
/// fully on or off.
#[allow(clippy::too_many_arguments)]
pub fn stamp(
    pixels: &mut [Rgba],
    w: usize,
    h: usize,
    x: i32,
    y: i32,
    cw: usize,
    coverage: &[u8],
    color: u16,
    smooth: bool,
) {
    if cw == 0 {
        return;
    }
    let rgb = rgb565::to_rgb888(color);
    for (j, row) in coverage.chunks(cw).enumerate() {
        for (i, &cov) in row.iter().enumerate() {
            let a = if smooth {
                cov
            } else if cov >= 128 {
                255
            } else {
                0
            };
            let (px, py) = (x + i as i32, y + j as i32);
            if a > 0 && px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                let at = &mut pixels[py as usize * w + px as usize];
                *at = over(*at, rgb, a);
            }
        }
    }
}

/// One image's layers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stack {
    pub width: usize,
    pub height: usize,
    /// The opaque bottom, RGB565, `width * height` pixels. Only the Background image has one;
    /// the others show the Background image through wherever their layers are transparent.
    pub background: Option<Arc<Vec<u16>>>,
    /// Bottom first. Layer id `n` is `layers[n - 1]`.
    pub layers: Vec<Layer>,
}

impl Stack {
    pub fn new(width: usize, height: usize, background: Vec<u16>) -> Stack {
        assert_eq!(background.len(), width * height);
        Stack {
            width,
            height,
            background: Some(Arc::new(background)),
            layers: Vec::new(),
        }
    }

    /// A stack with no bottom of its own.
    pub fn transparent(width: usize, height: usize) -> Stack {
        Stack {
            width,
            height,
            background: None,
            layers: Vec::new(),
        }
    }

    /// Number of layer ids: the background plus the layers above it.
    pub fn len(&self) -> usize {
        self.layers.len() + 1
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    pub fn layer(&self, id: usize) -> Option<&Layer> {
        id.checked_sub(1).and_then(|i| self.layers.get(i))
    }

    pub fn layer_mut(&mut self, id: usize) -> Option<&mut Layer> {
        id.checked_sub(1).and_then(|i| self.layers.get_mut(i))
    }

    pub fn name(&self, id: usize) -> &str {
        self.layer(id).map_or("Background", |l| l.name.as_str())
    }

    /// The layers composited over the stack's own background, as RGB565. A stack without one
    /// is flattened over black: use [`Stack::flatten_over`] or [`Document::flatten`] for those.
    pub fn flatten(&self) -> Vec<u16> {
        match &self.background {
            Some(own) => self.flatten_over(own),
            None => self.flatten_over(&vec![0; self.width * self.height]),
        }
    }

    /// The layers composited over `backdrop` (`width * height` RGB565 pixels) in place of the
    /// stack's own background.
    pub fn flatten_over(&self, backdrop: &[u16]) -> Vec<u16> {
        assert_eq!(backdrop.len(), self.width * self.height);
        let visible: Vec<&Layer> = self
            .layers
            .iter()
            .filter(|l| l.visible && l.opacity > 0)
            .collect();
        if visible.is_empty() {
            return backdrop.to_vec();
        }
        backdrop
            .iter()
            .enumerate()
            .map(|(i, &bg)| {
                let mut acc = rgb565::to_rgb888(bg);
                let mut touched = false;
                for layer in &visible {
                    let p = layer.pixels[i];
                    // 0..=25500
                    let a = p[3] as u32 * layer.opacity.min(100) as u32;
                    if a == 0 {
                        continue;
                    }
                    touched = true;
                    for c in 0..3 {
                        let mixed = layer.blend.mix(acc[c], p[c]) as u32;
                        let base = acc[c] as u32;
                        acc[c] = ((base * (25500 - a) + mixed * a + 12750) / 25500) as u8;
                    }
                }
                // Pixels no layer covers keep the backdrop's exact value.
                if touched {
                    rgb565::from_rgb888(acc)
                } else {
                    bg
                }
            })
            .collect()
    }

    // ------------------------------------------------------------ structure

    /// Adds a transparent layer directly above layer `above` and returns its id.
    pub fn add_layer(&mut self, above: usize, name: impl Into<String>) -> usize {
        let at = above.min(self.layers.len());
        self.layers
            .insert(at, Layer::transparent(name, self.width, self.height));
        at + 1
    }

    /// Removes a layer. The background can't be removed.
    pub fn remove_layer(&mut self, id: usize) -> bool {
        match id.checked_sub(1) {
            Some(i) if i < self.layers.len() => {
                self.layers.remove(i);
                true
            }
            _ => false,
        }
    }

    /// Moves a layer one step up (`up`) or down the stack and returns its new id. The background
    /// stays at the bottom, so nothing moves below id 1.
    pub fn reorder(&mut self, id: usize, up: bool) -> Option<usize> {
        let i = id.checked_sub(1)?;
        let j = if up { i + 1 } else { i.checked_sub(1)? };
        if i >= self.layers.len() || j >= self.layers.len() {
            return None;
        }
        self.layers.swap(i, j);
        Some(j + 1)
    }

    /// A name no existing layer has: "Layer 1", "Layer 2", ...
    pub fn fresh_name(&self) -> String {
        (1..)
            .map(|n| format!("Layer {n}"))
            .find(|name| self.layers.iter().all(|l| &l.name != name))
            .expect("some number is unused")
    }

    // -------------------------------------------------------------- drawing

    /// Sets the pixels at `indices` (row-major) to an opaque colour on layer `id`.
    pub fn paint(&mut self, id: usize, indices: &[usize], color: u16) {
        if indices.is_empty() {
            return;
        }
        if let Some(layer) = self.layer_mut(id) {
            let px = Arc::make_mut(&mut layer.pixels);
            let c = opaque(color);
            for &i in indices {
                px[i] = c;
            }
        } else if id == BACKGROUND
            && let Some(own) = &mut self.background
        {
            let px = Arc::make_mut(own);
            for &i in indices {
                px[i] = color;
            }
        }
    }

    /// Flood-fills the region of layer `id` around (x, y): on a layer, a transparent region
    /// fills too. Returns true if anything changed.
    pub fn fill(&mut self, id: usize, x: usize, y: usize, color: u16) -> bool {
        let (w, h) = (self.width, self.height);
        if let Some(layer) = self.layer_mut(id) {
            flood_fill(
                Arc::make_mut(&mut layer.pixels).as_mut_slice(),
                w,
                h,
                x,
                y,
                opaque(color),
            )
        } else if id == BACKGROUND
            && let Some(own) = &mut self.background
        {
            flood_fill(Arc::make_mut(own).as_mut_slice(), w, h, x, y, color)
        } else {
            false
        }
    }

    /// Replaces all of layer `id` with opaque pixels.
    pub fn replace(&mut self, id: usize, pixels: Vec<u16>) {
        assert_eq!(pixels.len(), self.width * self.height);
        if let Some(layer) = self.layer_mut(id) {
            layer.pixels = Arc::new(pixels.into_iter().map(opaque).collect());
        } else if id == BACKGROUND && self.background.is_some() {
            self.background = Some(Arc::new(pixels));
        }
    }

    /// Replaces all of layer `id` with pixels that keep their own transparency. The opaque
    /// background can't take them.
    pub fn replace_rgba(&mut self, id: usize, pixels: Vec<Rgba>) {
        assert_eq!(pixels.len(), self.width * self.height);
        if let Some(layer) = self.layer_mut(id) {
            layer.pixels = Arc::new(pixels);
        }
    }

    /// Makes the pixels at `indices` of layer `id` transparent again. The background is opaque,
    /// so there it does nothing. Returns true if anything changed.
    pub fn erase(&mut self, id: usize, indices: &[usize]) -> bool {
        let Some(layer) = self.layer_mut(id) else {
            return false;
        };
        if indices.iter().all(|&i| layer.pixels[i] == CLEAR) {
            return false;
        }
        let px = Arc::make_mut(&mut layer.pixels);
        for &i in indices {
            px[i] = CLEAR;
        }
        true
    }

    /// Sets layer `id` to `source` moved by (dx, dy). What moves off the edge is clipped, and
    /// what moves in is transparent. The background can't be moved.
    pub fn shift_from(&mut self, id: usize, source: &[Rgba], dx: i32, dy: i32) {
        let (w, h) = (self.width as i32, self.height as i32);
        let Some(layer) = self.layer_mut(id) else {
            return;
        };
        let mut out = vec![CLEAR; source.len()];
        for y in 0..h {
            let sy = y - dy;
            if sy < 0 || sy >= h {
                continue;
            }
            for x in 0..w {
                let sx = x - dx;
                if sx >= 0 && sx < w {
                    out[(y * w + x) as usize] = source[(sy * w + sx) as usize];
                }
            }
        }
        layer.pixels = Arc::new(out);
    }
}

/// The pixels of an opaque image that differ from what is behind it; where it matches, it is
/// transparent. This is how artwork with its background painted in becomes a layer.
pub fn key_out(pixels: &[u16], backdrop: &[u16]) -> Vec<Rgba> {
    pixels
        .iter()
        .zip(backdrop)
        .map(|(&p, &b)| if p == b { CLEAR } else { opaque(p) })
        .collect()
}

/// Name of the layer that artwork without layers is turned into.
pub const ARTWORK_LAYER: &str = "Artwork";

/// Every image's layers, in the artwork's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub stacks: Vec<Stack>,
}

impl Document {
    /// Layers for artwork that has none. The Background image becomes an opaque background.
    /// Every other image becomes one layer holding the pixels that differ from the Background
    /// image where it is drawn, so its painted-in background turns transparent. Flattened, the
    /// result is the artwork again, pixel for pixel.
    pub fn from_artwork(art: &Artwork) -> Document {
        let screen = &art.images[idx::BACKGROUND];
        let mut doc = Document {
            stacks: vec![Stack::new(
                screen.width(),
                screen.height(),
                screen.pixels.clone(),
            )],
        };
        for (i, img) in art.images.iter().enumerate().skip(1) {
            let mut stack = Stack::transparent(img.width(), img.height());
            let id = stack.add_layer(BACKGROUND, ARTWORK_LAYER);
            let backdrop = backdrop(i, stack.width, stack.height, &screen.pixels);
            stack.replace_rgba(id, key_out(&img.pixels, &backdrop));
            doc.stacks.push(stack);
        }
        doc
    }

    /// The Background image, flattened: what is behind every other image.
    pub fn screen(&self) -> Vec<u16> {
        self.stacks[idx::BACKGROUND].flatten()
    }

    /// The part of `screen` (the flattened Background image) that is behind image `i`.
    pub fn backdrop(&self, i: usize, screen: &[u16]) -> Vec<u16> {
        backdrop(i, self.stacks[i].width, self.stacks[i].height, screen)
    }

    /// Image `i` as the firmware gets it: opaque, with the Background image baked in wherever
    /// its layers are transparent. `screen` is [`Document::screen`].
    pub fn flatten(&self, i: usize, screen: &[u16]) -> Vec<u16> {
        let stack = &self.stacks[i];
        match &stack.background {
            Some(own) => stack.flatten_over(own),
            None => stack.flatten_over(&self.backdrop(i, screen)),
        }
    }

    /// Every image flattened, in order.
    pub fn flatten_all(&self) -> Vec<Vec<u16>> {
        let screen = self.screen();
        (0..self.stacks.len())
            .map(|i| {
                if i == idx::BACKGROUND {
                    screen.clone()
                } else {
                    self.flatten(i, &screen)
                }
            })
            .collect()
    }
}

/// The `w` x `h` piece of the 240x135 `screen` at the place the firmware draws image `i`: the
/// top-left corner its header gives. Images drawn in several places (the time and date digits)
/// have only this first place. Past the screen's edge, the edge pixel repeats.
pub fn backdrop(i: usize, w: usize, h: usize, screen: &[u16]) -> Vec<u16> {
    let [x0, y0, _, _] = LAYOUT[i].header;
    screen_piece(x0, y0, w, h, screen)
}

/// The `w` x `h` piece of the 240x135 `screen` with its top-left at (x0, y0). Past the screen's
/// edge, the edge pixel repeats.
pub fn screen_piece(x0: u16, y0: u16, w: usize, h: usize, screen: &[u16]) -> Vec<u16> {
    assert_eq!(screen.len(), SCREEN_W * SCREEN_H);
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let sy = (y0 as usize + y).min(SCREEN_H - 1);
        for x in 0..w {
            let sx = (x0 as usize + x).min(SCREEN_W - 1);
            out.push(screen[sy * SCREEN_W + sx]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: u16 = 0xF800;
    const WHITE: u16 = 0xFFFF;

    fn own(s: &Stack) -> Arc<Vec<u16>> {
        s.background.clone().expect("this stack has a background")
    }

    fn stack() -> Stack {
        // 3x2, mid grey.
        Stack::new(3, 2, vec![rgb565::from_rgb888([128, 128, 128]); 6])
    }

    #[test]
    fn a_new_layer_is_transparent_and_changes_nothing() {
        let mut s = stack();
        let before = s.flatten();
        let id = s.add_layer(BACKGROUND, "Layer 1");
        assert_eq!(id, 1);
        assert!(s.layers[0].is_empty());
        assert_eq!(s.flatten(), before);
        assert_eq!(
            s.flatten(),
            own(&s).to_vec(),
            "untouched pixels keep the exact value"
        );
    }

    #[test]
    fn painting_a_layer_leaves_the_background_alone() {
        let mut s = stack();
        let bg = own(&s);
        let id = s.add_layer(BACKGROUND, "ink");
        s.paint(id, &[0, 4], RED);
        assert_eq!(own(&s), bg, "non-destructive");
        let flat = s.flatten();
        assert_eq!((flat[0], flat[4]), (RED, RED));
        assert_eq!(flat[1], bg[1]);

        s.layers[0].visible = false;
        assert_eq!(s.flatten(), bg.to_vec(), "a hidden layer doesn't show");
        s.layers[0].visible = true;
        assert!(s.remove_layer(id));
        assert_eq!(
            s.flatten(),
            bg.to_vec(),
            "and deleting it restores the image"
        );
        assert!(!s.remove_layer(BACKGROUND), "the background stays");
    }

    #[test]
    fn opacity_and_blend_modes_combine_with_what_is_below() {
        let mut s = stack();
        let id = s.add_layer(BACKGROUND, "white");
        s.paint(id, &[0], WHITE);
        let grey = rgb565::to_rgb888(own(&s)[0])[0] as i32;

        s.layers[0].opacity = 50;
        let half = rgb565::to_rgb888(s.flatten()[0])[0] as i32;
        assert!(
            (half - (grey + 255) / 2).abs() <= 8,
            "{half} is halfway from {grey} to 255"
        );

        s.layers[0].opacity = 100;
        s.layers[0].blend = Blend::Multiply;
        assert_eq!(
            s.flatten()[0],
            own(&s)[0],
            "multiplying by white changes nothing"
        );
        s.layers[0].blend = Blend::Difference;
        let inv = rgb565::to_rgb888(s.flatten()[0])[0] as i32;
        assert!(
            (inv - (255 - grey)).abs() <= 8,
            "difference with white inverts"
        );

        assert_eq!(Blend::Screen.mix(0, 200), 200);
        assert_eq!(Blend::Add.mix(200, 200), 255);
        assert_eq!(Blend::Darken.mix(10, 200), 10);
        assert_eq!(Blend::Lighten.mix(10, 200), 200);
        assert_eq!(Blend::Overlay.mix(0, 255), 0);
        assert_eq!(Blend::Overlay.mix(255, 0), 255);
    }

    #[test]
    fn layers_stack_in_order_and_reorder() {
        let mut s = stack();
        let low = s.add_layer(BACKGROUND, "low");
        let high = s.add_layer(low, "high");
        assert_eq!((low, high), (1, 2));
        s.paint(low, &[0], RED);
        s.paint(high, &[0], WHITE);
        assert_eq!(s.flatten()[0], WHITE, "the upper layer covers the lower");

        assert_eq!(s.reorder(high, false), Some(1));
        assert_eq!(s.name(2), "low");
        assert_eq!(s.flatten()[0], RED);
        assert_eq!(s.reorder(2, true), None, "already on top");
        assert_eq!(
            s.reorder(1, false),
            None,
            "nothing goes below the background"
        );
        assert_eq!(s.fresh_name(), "Layer 1");
    }

    #[test]
    fn fill_shift_and_stamp_work_on_a_layer() {
        let mut s = stack();
        let id = s.add_layer(BACKGROUND, "l");
        // Filling the empty layer covers all of it.
        assert!(s.fill(id, 0, 0, RED));
        assert!(s.layers[0].pixels.iter().all(|p| p[3] == 255));
        assert!(!s.fill(id, 0, 0, RED));

        // One pixel moved right and down; the rest becomes transparent.
        let mut one = vec![CLEAR; 6];
        one[0] = [1, 2, 3, 255];
        s.shift_from(id, &one, 1, 1);
        assert_eq!(s.layers[0].pixels[4], [1, 2, 3, 255]);
        assert_eq!(s.layers[0].pixels.iter().filter(|p| p[3] > 0).count(), 1);
        s.shift_from(id, &one, -1, 0);
        assert!(s.layers[0].is_empty(), "moved off the edge");

        // A 2x1 mask at (2, 0): the second pixel is clipped; 100 is below the hard threshold.
        let mut px = vec![CLEAR; 6];
        stamp(&mut px, 3, 2, 2, 0, 2, &[200, 255], WHITE, false);
        assert_eq!(px[2], [255, 255, 255, 255]);
        stamp(&mut px, 3, 2, 0, 1, 1, &[100], WHITE, false);
        assert_eq!(px[3], CLEAR);
        stamp(&mut px, 3, 2, 0, 1, 1, &[100], WHITE, true);
        assert_eq!(px[3], [255, 255, 255, 100]);
        assert_eq!(px.iter().filter(|p| p[3] > 0).count(), 2);
    }

    #[test]
    fn erasing_makes_a_layer_transparent_again_and_leaves_the_background() {
        let mut s = stack();
        let bg = own(&s);
        let id = s.add_layer(BACKGROUND, "l");
        s.paint(id, &[0, 1, 4], RED);
        assert_eq!(s.layers[0].bounds(3), Some((0, 0, 1, 1)));
        assert!(s.erase(id, &[1, 2]));
        assert_eq!(s.layers[0].pixels[1], CLEAR);
        assert_eq!(s.flatten()[1], bg[1], "the background shows through");
        assert_eq!(s.flatten()[0], RED);
        assert!(!s.erase(id, &[1, 2]), "nothing left to erase there");
        assert!(!s.erase(BACKGROUND, &[0]), "the background is opaque");
        assert_eq!(own(&s), bg);
        s.erase(id, &[0, 4]);
        assert_eq!(s.layers[0].bounds(3), None);
    }

    #[test]
    fn default_artwork_becomes_transparent_layers_that_flatten_back_exactly() {
        let art = Artwork::default_artwork();
        let doc = Document::from_artwork(&art);
        assert!(doc.stacks[idx::BACKGROUND].background.is_some());
        assert!(doc.stacks[idx::BACKGROUND].layers.is_empty());
        for (i, stack) in doc.stacks.iter().enumerate().skip(1) {
            assert!(
                stack.background.is_none(),
                "image {i} is transparent at the bottom"
            );
            assert_eq!(stack.layers.len(), 1);
            assert_eq!(stack.name(1), ARTWORK_LAYER);
        }
        let flat = doc.flatten_all();
        for (i, img) in art.images.iter().enumerate() {
            assert_eq!(flat[i], img.pixels, "image {i} ({})", LAYOUT[i].name);
        }
        // The blank connection icon was nothing but background; a digit has ink and clear.
        assert!(doc.stacks[idx::CONNECTION + 5].layers[0].is_empty());
        let digit = &doc.stacks[idx::TIME_DIGIT + 8].layers[0];
        let clear = digit.pixels.iter().filter(|p| p[3] == 0).count();
        assert!(clear > 100 && clear < digit.pixels.len() - 100);
    }

    #[test]
    fn the_background_image_shows_through_the_other_images() {
        let art = Artwork::default_artwork();
        let mut doc = Document::from_artwork(&art);
        let before = doc.flatten_all();
        // Recolour the whole Background image.
        let all: Vec<usize> = (0..SCREEN_W * SCREEN_H).collect();
        doc.stacks[idx::BACKGROUND].paint(BACKGROUND, &all, 0xF800);
        let after = doc.flatten_all();
        assert!(after[idx::BACKGROUND].iter().all(|&p| p == 0xF800));

        let i = idx::TIME_DIGIT + 8;
        let layer = &doc.stacks[i].layers[0];
        for (n, p) in layer.pixels.iter().enumerate() {
            if p[3] == 0 {
                assert_eq!(after[i][n], 0xF800, "clear pixels show the new background");
            } else {
                assert_eq!(
                    after[i][n], before[i][n],
                    "the digit's own pixels are unchanged"
                );
            }
        }
        assert!(
            after[idx::CONNECTION + 5].iter().all(|&p| p == 0xF800),
            "the blank icon is all background"
        );

        // Each image takes the piece of the screen where its header puts it.
        doc.stacks[idx::BACKGROUND].paint(BACKGROUND, &[48 * SCREEN_W + 80], 0x07E0);
        let screen = doc.screen();
        assert_eq!(
            doc.backdrop(idx::COLON, &screen)[0],
            0x07E0,
            "the colon is at (80, 48)"
        );
        assert_eq!(
            doc.backdrop(idx::TIME_DIGIT, &screen)
                .iter()
                .filter(|&&p| p == 0x07E0)
                .count(),
            0
        );
        // The W indicators store a row more than their header says; nothing runs off the screen.
        assert_eq!(doc.backdrop(idx::IND_W_ON, &screen).len(), 24 * 32);
    }

    #[test]
    fn keying_and_rgba_replacement() {
        assert_eq!(
            key_out(&[1, 2, 3], &[1, 9, 3]),
            vec![CLEAR, opaque(2), CLEAR]
        );
        let mut s = Stack::transparent(2, 1);
        assert_eq!(s.flatten_over(&[5, 6]), vec![5, 6]);
        let id = s.add_layer(BACKGROUND, "l");
        s.replace_rgba(id, vec![[255, 0, 0, 255], CLEAR]);
        assert_eq!(s.flatten_over(&[5, 6]), vec![0xF800, 6]);
        // With no background of its own there is nothing at id 0 to paint, fill or replace.
        s.paint(BACKGROUND, &[0], 7);
        assert!(!s.fill(BACKGROUND, 0, 0, 7));
        s.replace(BACKGROUND, vec![7, 7]);
        assert!(s.background.is_none());
    }
}
