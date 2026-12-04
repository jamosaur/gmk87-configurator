//! Clock faces that come with the program: the keyboard's own, and forty-nine drawn for it.
//!
//! Each is a whole artwork blob, as the keyboard stores it (`artwork`). The drawn ones were
//! made by `tools/clock_presets.py` (the first twelve) and the modules in `tools/clock_faces/`;
//! `tools/regenerate_clock_presets.py` draws them all again and says which differ from the
//! blobs here. Every picture in them has its piece of the Background painted in, and the
//! Background is the same behind every place a digit is drawn.

use crate::artwork::{Artwork, DEFAULT_BLOB};
use std::sync::LazyLock;

pub struct Preset {
    /// Its name in files this program writes.
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    blob: &'static [u8],
}

pub static PRESETS: [Preset; 50] = [
    Preset {
        id: "stock",
        name: "Stock",
        about: "The artwork the keyboard came with.",
        blob: DEFAULT_BLOB,
    },
    Preset {
        id: "terminal",
        name: "Terminal",
        about: "Phosphor green on black, with scan lines and a prompt.",
        blob: include_bytes!("../assets/clock-presets/terminal.bin"),
    },
    Preset {
        id: "amber",
        name: "Amber segments",
        about: "A seven-segment display like a clock radio.",
        blob: include_bytes!("../assets/clock-presets/amber.bin"),
    },
    Preset {
        id: "paper",
        name: "Paper",
        about: "Black ink on off-white with one red accent.",
        blob: include_bytes!("../assets/clock-presets/paper.bin"),
    },
    Preset {
        id: "sunset",
        name: "Sunset",
        about: "A night sky over a pink horizon and a grid.",
        blob: include_bytes!("../assets/clock-presets/sunset.bin"),
    },
    Preset {
        id: "midnight",
        name: "Midnight",
        about: "Soft white numerals on dark slate.",
        blob: include_bytes!("../assets/clock-presets/midnight.bin"),
    },
    Preset {
        id: "flip",
        name: "Flip clock",
        about: "White numerals on black split flaps.",
        blob: include_bytes!("../assets/clock-presets/flip.bin"),
    },
    Preset {
        id: "blueprint",
        name: "Blueprint",
        about: "Outlined numerals on a drafting grid.",
        blob: include_bytes!("../assets/clock-presets/blueprint.bin"),
    },
    Preset {
        id: "lcd",
        name: "LCD",
        about: "Dark segments on grey-green glass.",
        blob: include_bytes!("../assets/clock-presets/lcd.bin"),
    },
    Preset {
        id: "dots",
        name: "Dot matrix",
        about: "Red lamps on a black board.",
        blob: include_bytes!("../assets/clock-presets/dots.bin"),
    },
    Preset {
        id: "neon",
        name: "Neon",
        about: "Blue tube numerals glowing in the dark.",
        blob: include_bytes!("../assets/clock-presets/neon.bin"),
    },
    Preset {
        id: "pop",
        name: "Pop",
        about: "Comic numerals on yellow halftone.",
        blob: include_bytes!("../assets/clock-presets/pop.bin"),
    },
    Preset {
        id: "gilt",
        name: "Gilt",
        about: "Gold serif numerals on bottle green.",
        blob: include_bytes!("../assets/clock-presets/gilt.bin"),
    },
    Preset {
        id: "nixie",
        name: "Nixie",
        about: "Orange numerals glowing in glass tubes.",
        blob: include_bytes!("../assets/clock-presets/nixie.bin"),
    },
    Preset {
        id: "vfd",
        name: "VFD",
        about: "Blue-green segments glowing behind a mesh.",
        blob: include_bytes!("../assets/clock-presets/vfd.bin"),
    },
    Preset {
        id: "handheld",
        name: "Handheld",
        about: "Four olive greens and chunky pixel numerals.",
        blob: include_bytes!("../assets/clock-presets/handheld.bin"),
    },
    Preset {
        id: "bevel",
        name: "Bevel",
        about: "Grey bevelled panels under a navy title bar.",
        blob: include_bytes!("../assets/clock-presets/bevel.bin"),
    },
    Preset {
        id: "eink",
        name: "E-ink",
        about: "Crisp black serif numerals on grey paper.",
        blob: include_bytes!("../assets/clock-presets/eink.bin"),
    },
    Preset {
        id: "scope",
        name: "Oscilloscope",
        about: "Numerals traced in green over a graticule.",
        blob: include_bytes!("../assets/clock-presets/scope.bin"),
    },
    Preset {
        id: "cassette",
        name: "Cassette",
        about: "Rounded type on a cream, striped tape label.",
        blob: include_bytes!("../assets/clock-presets/cassette.bin"),
    },
    Preset {
        id: "arcade",
        name: "Arcade",
        about: "Chunky 8-bit numerals over a starfield.",
        blob: include_bytes!("../assets/clock-presets/arcade.bin"),
    },
    Preset {
        id: "teletext",
        name: "Teletext",
        about: "Tall block characters in eight plain colours.",
        blob: include_bytes!("../assets/clock-presets/teletext.bin"),
    },
    Preset {
        id: "swiss",
        name: "Swiss",
        about: "Heavy white grotesque on a red poster grid.",
        blob: include_bytes!("../assets/clock-presets/swiss.bin"),
    },
    Preset {
        id: "bauhaus",
        name: "Bauhaus",
        about: "Circle, triangle and square on cream.",
        blob: include_bytes!("../assets/clock-presets/bauhaus.bin"),
    },
    Preset {
        id: "deco",
        name: "Art Deco",
        about: "Tall gold numerals over a sunburst fan.",
        blob: include_bytes!("../assets/clock-presets/deco.bin"),
    },
    Preset {
        id: "gazette",
        name: "Gazette",
        about: "Fat Didone numerals on halftone newsprint.",
        blob: include_bytes!("../assets/clock-presets/gazette.bin"),
    },
    Preset {
        id: "chalk",
        name: "Chalkboard",
        about: "Chalk numerals on dusty slate above a ledge.",
        blob: include_bytes!("../assets/clock-presets/chalk.bin"),
    },
    Preset {
        id: "typewriter",
        name: "Typewriter",
        about: "Unevenly typed numerals and a red ribbon.",
        blob: include_bytes!("../assets/clock-presets/typewriter.bin"),
    },
    Preset {
        id: "concrete",
        name: "Concrete",
        about: "Huge black numerals on raw cast concrete.",
        blob: include_bytes!("../assets/clock-presets/concrete.bin"),
    },
    Preset {
        id: "memphis",
        name: "Memphis",
        about: "Squiggles, dots and confetti in pastels.",
        blob: include_bytes!("../assets/clock-presets/memphis.bin"),
    },
    Preset {
        id: "ink",
        name: "Ink",
        about: "Brush numerals on rice paper, and a red seal.",
        blob: include_bytes!("../assets/clock-presets/ink.bin"),
    },
    Preset {
        id: "riso",
        name: "Riso",
        about: "Pink and blue ink overprinted off register.",
        blob: include_bytes!("../assets/clock-presets/riso.bin"),
    },
    Preset {
        id: "aurora",
        name: "Aurora",
        about: "Thin white numerals under the northern lights.",
        blob: include_bytes!("../assets/clock-presets/aurora.bin"),
    },
    Preset {
        id: "deep",
        name: "Deep",
        about: "Pale aqua numerals in sunlit deep water.",
        blob: include_bytes!("../assets/clock-presets/deep.bin"),
    },
    Preset {
        id: "pines",
        name: "Pines",
        about: "Warm white numerals among misty pine ridges.",
        blob: include_bytes!("../assets/clock-presets/pines.bin"),
    },
    Preset {
        id: "dunes",
        name: "Dunes",
        about: "Cream numerals over dunes at dusk.",
        blob: include_bytes!("../assets/clock-presets/dunes.bin"),
    },
    Preset {
        id: "sakura",
        name: "Sakura",
        about: "Plum numerals on pink by a blossom branch.",
        blob: include_bytes!("../assets/clock-presets/sakura.bin"),
    },
    Preset {
        id: "cosmos",
        name: "Cosmos",
        about: "White numerals in space, by a ringed planet.",
        blob: include_bytes!("../assets/clock-presets/cosmos.bin"),
    },
    Preset {
        id: "frost",
        name: "Frost",
        about: "Crisp navy numerals on a frosted pane.",
        blob: include_bytes!("../assets/clock-presets/frost.bin"),
    },
    Preset {
        id: "magma",
        name: "Magma",
        about: "Molten numerals on cracked black basalt.",
        blob: include_bytes!("../assets/clock-presets/magma.bin"),
    },
    Preset {
        id: "rain",
        name: "Rain",
        about: "Cool white numerals on a rainy night window.",
        blob: include_bytes!("../assets/clock-presets/rain.bin"),
    },
    Preset {
        id: "glass",
        name: "Glass",
        about: "White numerals on frosted glass over colour.",
        blob: include_bytes!("../assets/clock-presets/glass.bin"),
    },
    Preset {
        id: "hairline",
        name: "Hairline",
        about: "Thin black numerals on white, one blue colon.",
        blob: include_bytes!("../assets/clock-presets/hairline.bin"),
    },
    Preset {
        id: "carbon",
        name: "Carbon",
        about: "Slanted numerals on carbon weave, red trim.",
        blob: include_bytes!("../assets/clock-presets/carbon.bin"),
    },
    Preset {
        id: "candy",
        name: "Candy",
        about: "Glossy pink bubble numerals under icing.",
        blob: include_bytes!("../assets/clock-presets/candy.bin"),
    },
    Preset {
        id: "walnut",
        name: "Walnut",
        about: "Brass numerals inlaid in dark walnut.",
        blob: include_bytes!("../assets/clock-presets/walnut.bin"),
    },
    Preset {
        id: "hazard",
        name: "Hazard",
        about: "Yellow stencil numerals on riveted steel.",
        blob: include_bytes!("../assets/clock-presets/hazard.bin"),
    },
    Preset {
        id: "circuit",
        name: "Circuit",
        about: "White silk-screen numerals on a green board.",
        blob: include_bytes!("../assets/clock-presets/circuit.bin"),
    },
    Preset {
        id: "marquee",
        name: "Marquee",
        about: "Red numerals on a board ringed with bulbs.",
        blob: include_bytes!("../assets/clock-presets/marquee.bin"),
    },
    Preset {
        id: "hud",
        name: "HUD",
        about: "Thin cyan numerals in a head-up display.",
        blob: include_bytes!("../assets/clock-presets/hud.bin"),
    },
];

static ARTWORKS: LazyLock<Vec<Artwork>> = LazyLock::new(|| {
    PRESETS
        .iter()
        .map(|p| Artwork::parse(p.blob).unwrap_or_else(|e| panic!("preset {}: {e}", p.id)))
        .collect()
});

/// Every preset's artwork, in the order of `PRESETS`.
pub fn artworks() -> &'static [Artwork] {
    &ARTWORKS
}

/// The place of the preset with this id.
pub fn find(id: &str) -> Option<usize> {
    PRESETS.iter().position(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artwork::{LAYOUT, SCREEN_W, idx};
    use crate::compose::{DATE_DIGIT_X, TIME_DIGIT_X};
    use crate::layers::Document;

    #[test]
    fn every_preset_is_whole_artwork_that_goes_back_to_the_same_bytes() {
        let arts = artworks();
        assert_eq!(arts.len(), PRESETS.len());
        for (preset, art) in PRESETS.iter().zip(arts) {
            assert!(art.to_blob().unwrap() == preset.blob, "{}", preset.id);
            // The editor takes it apart into layers and puts it together again unchanged.
            let flat = Document::from_artwork(art).flatten_all();
            assert!(
                flat.iter()
                    .zip(&art.images)
                    .all(|(flat, image)| *flat == image.pixels),
                "{}",
                preset.id
            );
        }
        assert_eq!(
            arts[0],
            Artwork::default_artwork(),
            "the first is the keyboard's own"
        );
    }

    #[test]
    fn the_presets_differ_and_have_ids_of_their_own() {
        for (i, a) in PRESETS.iter().enumerate() {
            assert_eq!(find(a.id), Some(i));
            for (j, b) in PRESETS.iter().enumerate().skip(i + 1) {
                assert!(
                    a.id != b.id && a.name != b.name && artworks()[i] != artworks()[j],
                    "{} and {}",
                    a.id,
                    b.id
                );
            }
        }
        assert_eq!(find("nothing"), None);
    }

    #[test]
    fn every_preset_has_an_id_a_name_and_a_description() {
        for preset in &PRESETS {
            assert!(
                !preset.id.is_empty()
                    && preset
                        .id
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()),
                "{:?}",
                preset.id
            );
            for words in [preset.name, preset.about] {
                assert!(
                    !words.is_empty() && words == words.trim(),
                    "{}: {words:?}",
                    preset.id
                );
            }
        }
    }

    /// A digit is one picture drawn in several places, with its piece of the Background painted
    /// in: the drawn presets keep the Background the same behind all of them.
    #[test]
    fn the_background_is_the_same_behind_every_place_of_a_digit() {
        for (preset, art) in PRESETS.iter().zip(artworks()).skip(1) {
            let screen = &art.images[idx::BACKGROUND].pixels;
            for (first, places) in [
                (idx::TIME_DIGIT, &TIME_DIGIT_X[..]),
                (idx::DATE_DIGIT, &DATE_DIGIT_X[..]),
            ] {
                let slot = &LAYOUT[first];
                let (y, w, h) = (
                    slot.header[1] as usize,
                    slot.width() as usize,
                    slot.stored_height as usize,
                );
                let piece = |x: u16| {
                    (0..h)
                        .flat_map(|row| screen[(y + row) * SCREEN_W + x as usize..][..w].to_vec())
                        .collect::<Vec<_>>()
                };
                for &x in &places[1..] {
                    assert!(
                        piece(x) == piece(places[0]),
                        "{}: behind the digit at x={x}",
                        preset.id
                    );
                }
            }
        }
    }
}
