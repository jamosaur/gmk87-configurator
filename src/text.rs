//! Fonts and text rasterising for the text tool: the system's installed fonts plus any font
//! files loaded by hand, drawn to a coverage mask that `Stack::stamp` colours in.

use crate::layers::{CLEAR, Rgba, TextSpec, stamp};
use fontdb::{Database, Family, Query, Weight};
use fontdue::{Font, FontSettings};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One line of rasterised text: `width * height` coverage values (0..=255), row-major. The top
/// row is the line's top (the font's ascent above the baseline).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coverage {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
    /// Where the next character would start: the caret's x.
    pub advance: usize,
}

pub struct Fonts {
    db: Database,
    families: Vec<String>,
    /// Parsed fonts by family and whether its bold face was asked for; `None` for a family
    /// whose file couldn't be parsed.
    parsed: HashMap<(String, bool), Option<Arc<Font>>>,
    /// Families that came from a file loaded by hand, and that file.
    files: HashMap<String, PathBuf>,
}

impl Default for Fonts {
    fn default() -> Self {
        Fonts::empty()
    }
}

impl Fonts {
    /// No fonts at all; add some with [`Fonts::load_file`].
    pub fn empty() -> Fonts {
        Fonts {
            db: Database::new(),
            families: Vec::new(),
            parsed: HashMap::new(),
            files: HashMap::new(),
        }
    }

    /// The fonts installed on this system. Scans the font directories, so call it once.
    pub fn system() -> Fonts {
        let mut fonts = Fonts::empty();
        fonts.db.load_system_fonts();
        fonts.index();
        fonts
    }

    fn index(&mut self) {
        let mut names: Vec<String> = self
            .db
            .faces()
            .filter_map(|f| f.families.first().map(|(name, _)| name.clone()))
            .filter(|name| !name.is_empty() && !name.starts_with('.'))
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup();
        self.families = names;
    }

    /// Family names, sorted, each once.
    pub fn families(&self) -> &[String] {
        &self.families
    }

    /// The system's sans-serif family if it is installed, else the first family.
    pub fn default_family(&self) -> Option<String> {
        let query = Query {
            families: &[Family::SansSerif],
            ..Query::default()
        };
        self.db
            .query(&query)
            .and_then(|id| self.db.face(id))
            .and_then(|f| f.families.first().map(|(name, _)| name.clone()))
            .filter(|name| self.families.contains(name))
            .or_else(|| self.families.first().cloned())
    }

    /// Adds a font file (TTF, OTF or a collection) and returns the family to select.
    pub fn load_file(&mut self, path: &Path) -> Result<String, String> {
        let before: Vec<fontdb::ID> = self.db.faces().map(|f| f.id).collect();
        self.db
            .load_font_file(path)
            .map_err(|e| format!("reading {}: {e}", path.display()))?;
        let family = self
            .db
            .faces()
            .filter(|f| !before.contains(&f.id))
            .find_map(|f| f.families.first().map(|(name, _)| name.clone()))
            .ok_or_else(|| format!("{} is not a font file this editor can read", path.display()))?;
        // A reloaded family replaces what was parsed before.
        self.parsed.retain(|(name, _), _| *name != family);
        self.files.insert(family.clone(), path.to_path_buf());
        self.index();
        Ok(family)
    }

    /// The file a family was loaded from, if it isn't an installed font.
    pub fn file_of(&self, family: &str) -> Option<&Path> {
        self.files.get(family).map(PathBuf::as_path)
    }

    /// Draws a text layer's pixels for a `w` x `h` image, and returns them with the text's
    /// advance (where a caret after it goes, relative to `spec.at`). A font that isn't known is
    /// loaded from `spec.font_file` when that is set. `None` when the font can't be had.
    pub fn rasterise(&mut self, spec: &TextSpec, w: usize, h: usize) -> Option<(Vec<Rgba>, usize)> {
        if !self.families.contains(&spec.font)
            && let Some(file) = &spec.font_file
        {
            let _ = self.load_file(file);
        }
        let mask = self.render(&spec.font, spec.size as f32, &spec.text)?;
        let mut pixels = vec![CLEAR; w * h];
        stamp(
            &mut pixels,
            w,
            h,
            spec.at.0,
            spec.at.1,
            mask.width,
            &mask.data,
            spec.color,
            spec.smooth,
        );
        Some((pixels, mask.advance))
    }

    fn font(&mut self, family: &str) -> Option<Arc<Font>> {
        self.face(family, false)
    }

    /// The family's regular face, or the nearest it has to bold.
    fn face(&mut self, family: &str, bold: bool) -> Option<Arc<Font>> {
        let key = (family.to_string(), bold);
        if let Some(known) = self.parsed.get(&key) {
            return known.clone();
        }
        let query = Query {
            families: &[Family::Name(family)],
            weight: if bold { Weight::BOLD } else { Weight::NORMAL },
            ..Query::default()
        };
        let font = self.db.query(&query).and_then(|id| {
            self.db
                .with_face_data(id, |data, index| {
                    let settings = FontSettings {
                        collection_index: index,
                        ..FontSettings::default()
                    };
                    Font::from_bytes(data, settings).ok()
                })
                .flatten()
        });
        let font = font.map(Arc::new);
        self.parsed.insert(key, font.clone());
        font
    }

    /// Rasterises one line of `text` at `px` pixels per em. `None` when the family is unknown or
    /// its file can't be parsed. Empty text gives a zero-width mask of the line's height.
    pub fn render(&mut self, family: &str, px: f32, text: &str) -> Option<Coverage> {
        let font = self.font(family)?;
        Some(Self::draw(&font, px, text))
    }

    /// As `render`, in the family's bold face when `bold` is set and it has one.
    pub fn render_face(
        &mut self,
        family: &str,
        bold: bool,
        px: f32,
        text: &str,
    ) -> Option<Coverage> {
        let font = self.face(family, bold)?;
        Some(Self::draw(&font, px, text))
    }

    /// The face has a shape of its own for every character of `text`.
    pub fn has_glyphs(&mut self, family: &str, bold: bool, text: &str) -> bool {
        self.face(family, bold)
            .is_some_and(|font| text.chars().all(|ch| font.lookup_glyph_index(ch) != 0))
    }

    fn draw(font: &Font, px: f32, text: &str) -> Coverage {
        let px = px.max(1.0);
        let (ascent, descent) = match font.horizontal_line_metrics(px) {
            Some(m) => (m.ascent, m.descent),
            None => (px * 0.8, -px * 0.2),
        };
        let baseline = ascent.ceil() as i32;
        let mut height = (ascent - descent).ceil().max(1.0) as i32;

        struct Placed {
            x: i32,
            y: i32,
            w: usize,
            bitmap: Vec<u8>,
        }
        let mut glyphs = Vec::new();
        let mut pen = 0.0f32;
        let mut prev = None;
        for ch in text.chars().filter(|c| !c.is_control()) {
            if let Some(p) = prev {
                pen += font.horizontal_kern(p, ch, px).unwrap_or(0.0);
            }
            let (m, bitmap) = font.rasterize(ch, px);
            glyphs.push(Placed {
                x: pen.round() as i32 + m.xmin,
                y: baseline - m.ymin - m.height as i32,
                w: m.width,
                bitmap,
            });
            pen += m.advance_width;
            prev = Some(ch);
        }

        // Make room for glyphs that reach left of the origin or below the descent.
        let left = glyphs.iter().map(|g| g.x).min().unwrap_or(0).min(0);
        let mut width = pen.ceil().max(0.0) as i32 - left;
        for g in &glyphs {
            width = width.max(g.x - left + g.w as i32);
            if let Some(rows) = g.bitmap.len().checked_div(g.w) {
                height = height.max(g.y + rows as i32);
            }
        }
        let (width, height) = (width.max(0) as usize, height as usize);
        let mut data = vec![0u8; width * height];
        for g in &glyphs {
            if g.w == 0 {
                continue;
            }
            for (j, row) in g.bitmap.chunks(g.w).enumerate() {
                let y = g.y + j as i32;
                if y < 0 || y as usize >= height {
                    continue;
                }
                for (i, &cov) in row.iter().enumerate() {
                    let x = g.x - left + i as i32;
                    if x >= 0 && (x as usize) < width {
                        let at = &mut data[y as usize * width + x as usize];
                        *at = (*at).max(cov);
                    }
                }
            }
        }
        Coverage {
            width,
            height,
            data,
            advance: (pen.ceil().max(0.0) as i32 - left).max(0) as usize,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_library_renders_nothing() {
        let mut fonts = Fonts::empty();
        assert!(fonts.families().is_empty());
        assert!(fonts.default_family().is_none());
        assert!(fonts.render("Nope", 16.0, "hi").is_none());
        assert!(
            fonts
                .load_file(Path::new("/definitely/not/here.ttf"))
                .is_err()
        );
    }

    /// Uses whatever is installed, so it is skipped on a machine with no fonts.
    #[test]
    fn system_text_rasterises_and_longer_text_is_wider() {
        let mut fonts = Fonts::system();
        let Some(family) = fonts.default_family() else {
            eprintln!("no system fonts: skipped");
            return;
        };
        assert!(fonts.families().contains(&family));
        let empty = fonts
            .render(&family, 20.0, "")
            .expect("the default family parses");
        assert_eq!((empty.width, empty.advance), (0, 0));
        assert!(
            empty.height >= 16,
            "a 20 px line is about that tall: {}",
            empty.height
        );

        let one = fonts.render(&family, 20.0, "H").unwrap();
        let three = fonts.render(&family, 20.0, "HHH").unwrap();
        assert_eq!(one.data.len(), one.width * one.height);
        assert!(one.data.iter().any(|&c| c > 200), "the glyph has solid ink");
        assert!(three.width > one.width * 2 && three.advance > one.advance * 2);
        assert_eq!(one.height, three.height, "one line height per size");

        let big = fonts.render(&family, 40.0, "H").unwrap();
        assert!(big.height > one.height && big.width > one.width);

        // As a layer: drawn in the colour at its position, clipped to the image.
        let mut spec = TextSpec {
            text: "H".into(),
            font: family.clone(),
            font_file: None,
            size: 20,
            color: 0xF800,
            at: (2, 1),
            smooth: false,
        };
        let (pixels, advance) = fonts.rasterise(&spec, 40, 30).unwrap();
        assert_eq!(pixels.len(), 40 * 30);
        assert_eq!(advance, one.advance);
        let inked = pixels.iter().filter(|p| p[3] > 0).count();
        assert!(inked > 10 && pixels.iter().all(|p| p[3] == 0 || *p == [255, 0, 0, 255]));
        spec.at = (200, 200);
        assert!(
            fonts
                .rasterise(&spec, 40, 30)
                .unwrap()
                .0
                .iter()
                .all(|p| p[3] == 0)
        );
        spec.font = "No such family".into();
        assert!(fonts.rasterise(&spec, 40, 30).is_none());
    }
}
