//! Draws the built-in clock faces for the website: `cargo run --example site_faces`.
//!
//! Writes one picture per face to `docs/img/faces/<id>.png` (the keyboard's 240 × 135 screen at
//! twice its size) and their names to `docs/_data/faces.yml`. It opens no keyboard.

use gmk87_assets::artwork::{ImageAsset, SCREEN_H, SCREEN_W};
use gmk87_assets::compose::{PreviewState, compose};
use gmk87_assets::pngio::export_png;
use gmk87_assets::presets::{PRESETS, artworks};
use std::fmt::Write as _;
use std::path::Path;

const SCALE: usize = 2;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
    let pictures = docs.join("img/faces");
    std::fs::create_dir_all(&pictures)?;
    std::fs::create_dir_all(docs.join("_data"))?;
    let mut list = String::from("# Written by `cargo run --example site_faces`.\n");
    for (preset, art) in PRESETS.iter().zip(artworks()) {
        let screen = compose(art, &PreviewState::default());
        let mut pixels = Vec::with_capacity(screen.len() * SCALE * SCALE);
        for row in screen.chunks(SCREEN_W) {
            for _ in 0..SCALE {
                pixels.extend(row.iter().flat_map(|&p| [p; SCALE]));
            }
        }
        let picture = ImageAsset {
            header: [0, 0, (SCREEN_W * SCALE) as u16, (SCREEN_H * SCALE) as u16],
            stored_height: (SCREEN_H * SCALE) as u16,
            pixels,
        };
        std::fs::write(
            pictures.join(format!("{}.png", preset.id)),
            export_png(&picture)?,
        )?;
        writeln!(
            list,
            "- id: {}\n  name: {:?}\n  about: {:?}",
            preset.id, preset.name, preset.about
        )?;
    }
    std::fs::write(docs.join("_data/faces.yml"), list)?;
    println!("{} faces", PRESETS.len());
    Ok(())
}
