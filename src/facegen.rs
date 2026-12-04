//! Draws a whole clock face from a colour theme and a font: all 53 pictures, each the size and
//! at the place the keyboard draws it (`artwork`), ready to send or to open in the editor.
//!
//! The layout is fixed: the connection, the two indicators and the battery along the top, and a
//! panel with the time, AM or PM, the day and the month. Each picture has its piece of the
//! Background painted in. The panel is one flat colour, so the Background is the same behind
//! every place a digit is drawn.

use crate::artwork::{Artwork, Group, ImageAsset, LAYOUT, SCREEN_H, SCREEN_W, idx};
use crate::rgb565;
use crate::text::Fonts;

type Rgb = [u8; 3];

const fn hex(v: u32) -> Rgb {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// A colour theme: where each of its colours goes on the face.
pub struct Palette {
    /// Its name in files this program writes.
    pub id: &'static str,
    pub name: &'static str,
    pub bg: Rgb,
    /// The panel behind the time.
    pub surface: Rgb,
    /// Outlines, and what is switched off.
    pub dim: Rgb,
    /// The time, the day and the labels.
    pub fg: Rgb,
    /// A battery that is low.
    pub warn: Rgb,
    /// The colours to choose the accent from: the colon, AM or PM, the month, what is on.
    pub accents: [(&'static str, Rgb); 6],
}

const fn palette(
    id: &'static str,
    name: &'static str,
    base: [u32; 5],
    accents: [(&'static str, u32); 6],
) -> Palette {
    let [a, b, c, d, e, f] = accents;
    Palette {
        id,
        name,
        bg: hex(base[0]),
        surface: hex(base[1]),
        dim: hex(base[2]),
        fg: hex(base[3]),
        warn: hex(base[4]),
        accents: [
            (a.0, hex(a.1)),
            (b.0, hex(b.1)),
            (c.0, hex(c.1)),
            (d.0, hex(d.1)),
            (e.0, hex(e.1)),
            (f.0, hex(f.1)),
        ],
    }
}

/// The base colours are: background, panel, dim, text, warning.
pub static PALETTES: [Palette; 16] = [
    palette(
        "catppuccin-mocha",
        "Catppuccin Mocha",
        [0x1E1E2E, 0x313244, 0x6C7086, 0xCDD6F4, 0xF38BA8],
        [
            ("Mauve", 0xCBA6F7),
            ("Blue", 0x89B4FA),
            ("Green", 0xA6E3A1),
            ("Peach", 0xFAB387),
            ("Pink", 0xF5C2E7),
            ("Yellow", 0xF9E2AF),
        ],
    ),
    palette(
        "catppuccin-macchiato",
        "Catppuccin Macchiato",
        [0x24273A, 0x363A4F, 0x6E738D, 0xCAD3F5, 0xED8796],
        [
            ("Mauve", 0xC6A0F6),
            ("Blue", 0x8AADF4),
            ("Green", 0xA6DA95),
            ("Peach", 0xF5A97F),
            ("Pink", 0xF5BDE6),
            ("Yellow", 0xEED49F),
        ],
    ),
    palette(
        "catppuccin-frappe",
        "Catppuccin Frappé",
        [0x303446, 0x414559, 0x737994, 0xC6D0F5, 0xE78284],
        [
            ("Mauve", 0xCA9EE6),
            ("Blue", 0x8CAAEE),
            ("Green", 0xA6D189),
            ("Peach", 0xEF9F76),
            ("Pink", 0xF4B8E4),
            ("Yellow", 0xE5C890),
        ],
    ),
    palette(
        "catppuccin-latte",
        "Catppuccin Latte",
        [0xEFF1F5, 0xDCE0E8, 0x9CA0B0, 0x4C4F69, 0xD20F39],
        [
            ("Mauve", 0x8839EF),
            ("Blue", 0x1E66F5),
            ("Green", 0x40A02B),
            ("Peach", 0xFE640B),
            ("Pink", 0xEA76CB),
            ("Yellow", 0xDF8E1D),
        ],
    ),
    palette(
        "nord",
        "Nord",
        [0x2E3440, 0x3B4252, 0x616E88, 0xD8DEE9, 0xBF616A],
        [
            ("Frost", 0x88C0D0),
            ("Blue", 0x81A1C1),
            ("Green", 0xA3BE8C),
            ("Orange", 0xD08770),
            ("Purple", 0xB48EAD),
            ("Yellow", 0xEBCB8B),
        ],
    ),
    palette(
        "dracula",
        "Dracula",
        [0x282A36, 0x44475A, 0x6272A4, 0xF8F8F2, 0xFF5555],
        [
            ("Purple", 0xBD93F9),
            ("Pink", 0xFF79C6),
            ("Green", 0x50FA7B),
            ("Cyan", 0x8BE9FD),
            ("Orange", 0xFFB86C),
            ("Yellow", 0xF1FA8C),
        ],
    ),
    palette(
        "gruvbox-dark",
        "Gruvbox Dark",
        [0x282828, 0x3C3836, 0x7C6F64, 0xEBDBB2, 0xFB4934],
        [
            ("Yellow", 0xFABD2F),
            ("Orange", 0xFE8019),
            ("Green", 0xB8BB26),
            ("Aqua", 0x8EC07C),
            ("Blue", 0x83A598),
            ("Purple", 0xD3869B),
        ],
    ),
    palette(
        "gruvbox-light",
        "Gruvbox Light",
        [0xFBF1C7, 0xEBDBB2, 0xA89984, 0x3C3836, 0xCC241D],
        [
            ("Yellow", 0xB57614),
            ("Orange", 0xAF3A03),
            ("Green", 0x79740E),
            ("Aqua", 0x427B58),
            ("Blue", 0x076678),
            ("Purple", 0x8F3F71),
        ],
    ),
    palette(
        "solarized-dark",
        "Solarized Dark",
        [0x002B36, 0x073642, 0x586E75, 0x93A1A1, 0xDC322F],
        [
            ("Blue", 0x268BD2),
            ("Cyan", 0x2AA198),
            ("Green", 0x859900),
            ("Yellow", 0xB58900),
            ("Orange", 0xCB4B16),
            ("Magenta", 0xD33682),
        ],
    ),
    palette(
        "solarized-light",
        "Solarized Light",
        [0xFDF6E3, 0xEEE8D5, 0x93A1A1, 0x586E75, 0xDC322F],
        [
            ("Blue", 0x268BD2),
            ("Cyan", 0x2AA198),
            ("Green", 0x859900),
            ("Yellow", 0xB58900),
            ("Orange", 0xCB4B16),
            ("Magenta", 0xD33682),
        ],
    ),
    palette(
        "tokyo-night",
        "Tokyo Night",
        [0x1A1B26, 0x292E42, 0x565F89, 0xC0CAF5, 0xF7768E],
        [
            ("Blue", 0x7AA2F7),
            ("Magenta", 0xBB9AF7),
            ("Cyan", 0x7DCFFF),
            ("Green", 0x9ECE6A),
            ("Orange", 0xFF9E64),
            ("Yellow", 0xE0AF68),
        ],
    ),
    palette(
        "one-dark",
        "One Dark",
        [0x282C34, 0x3E4451, 0x5C6370, 0xABB2BF, 0xE06C75],
        [
            ("Blue", 0x61AFEF),
            ("Purple", 0xC678DD),
            ("Green", 0x98C379),
            ("Cyan", 0x56B6C2),
            ("Orange", 0xD19A66),
            ("Yellow", 0xE5C07B),
        ],
    ),
    palette(
        "rose-pine",
        "Rosé Pine",
        [0x191724, 0x26233A, 0x6E6A86, 0xE0DEF4, 0xEB6F92],
        [
            ("Iris", 0xC4A7E7),
            ("Foam", 0x9CCFD8),
            ("Pine", 0x31748F),
            ("Rose", 0xEBBCBA),
            ("Gold", 0xF6C177),
            ("Love", 0xEB6F92),
        ],
    ),
    palette(
        "everforest",
        "Everforest",
        [0x2D353B, 0x3D484D, 0x7A8478, 0xD3C6AA, 0xE67E80],
        [
            ("Green", 0xA7C080),
            ("Aqua", 0x83C092),
            ("Blue", 0x7FBBB3),
            ("Yellow", 0xDBBC7F),
            ("Orange", 0xE69875),
            ("Purple", 0xD699B6),
        ],
    ),
    palette(
        "monokai",
        "Monokai",
        [0x272822, 0x3E3D32, 0x75715E, 0xF8F8F2, 0xF92672],
        [
            ("Green", 0xA6E22E),
            ("Blue", 0x66D9EF),
            ("Orange", 0xFD971F),
            ("Yellow", 0xE6DB74),
            ("Purple", 0xAE81FF),
            ("Pink", 0xF92672),
        ],
    ),
    palette(
        "kanagawa",
        "Kanagawa",
        [0x1F1F28, 0x2A2A37, 0x727169, 0xDCD7BA, 0xE82424],
        [
            ("Blue", 0x7E9CD8),
            ("Violet", 0x957FB8),
            ("Green", 0x98BB6C),
            ("Yellow", 0xE6C384),
            ("Orange", 0xFFA066),
            ("Aqua", 0x7AA89F),
        ],
    ),
];

/// The place of the palette with this id.
pub fn find(id: &str) -> Option<usize> {
    PALETTES.iter().position(|p| p.id == id)
}

/// What a face is drawn from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaceSpec {
    /// A place in `PALETTES`.
    pub palette: usize,
    /// A place in that palette's `accents`.
    pub accent: usize,
    /// A font family the `Fonts` it is drawn with knows.
    pub family: String,
    pub bold: bool,
}

// ------------------------------------------------------------------ drawing

/// How many times finer than a pixel a shape's edge is sampled, each way.
const FINE: usize = 4;

/// A picture being drawn: red, green and blue for each pixel.
struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[f32; 3]>,
}

impl Canvas {
    fn new(w: usize, h: usize, fill: Rgb) -> Canvas {
        Canvas {
            w,
            h,
            px: vec![fill.map(f32::from); w * h],
        }
    }

    /// A copy of the part at `x`, `y`. What lies past the edge repeats the last row.
    fn crop(&self, x: usize, y: usize, w: usize, h: usize) -> Canvas {
        let mut px = Vec::with_capacity(w * h);
        for row in 0..h {
            let from = (y + row).min(self.h - 1) * self.w + x;
            px.extend_from_slice(&self.px[from..from + w]);
        }
        Canvas { w, h, px }
    }

    fn blend(&mut self, x: i32, y: i32, cover: f32, colour: Rgb) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h || cover <= 0.0 {
            return;
        }
        let at = &mut self.px[y as usize * self.w + x as usize];
        for (channel, &to) in at.iter_mut().zip(&colour) {
            *channel += (f32::from(to) - *channel) * cover.min(1.0);
        }
    }

    /// Fills the points `inside` says are in the shape, with smooth edges.
    fn shape(&mut self, colour: Rgb, inside: impl Fn(f32, f32) -> bool) {
        let step = 1.0 / FINE as f32;
        for y in 0..self.h {
            for x in 0..self.w {
                let mut hits = 0;
                for j in 0..FINE {
                    for i in 0..FINE {
                        hits += usize::from(inside(
                            x as f32 + (i as f32 + 0.5) * step,
                            y as f32 + (j as f32 + 0.5) * step,
                        ));
                    }
                }
                if hits > 0 {
                    self.blend(
                        x as i32,
                        y as i32,
                        hits as f32 / (FINE * FINE) as f32,
                        colour,
                    );
                }
            }
        }
    }

    /// Stamps a mask of `w` columns with its top-left corner at `x`, `y`.
    fn stamp(&mut self, x: i32, y: i32, w: usize, mask: &[u8], colour: Rgb) {
        if w == 0 {
            return;
        }
        for (j, row) in mask.chunks(w).enumerate() {
            for (i, &cover) in row.iter().enumerate() {
                self.blend(x + i as i32, y + j as i32, f32::from(cover) / 255.0, colour);
            }
        }
    }

    /// The picture in the screen's colours.
    fn pixels(&self) -> Vec<u16> {
        self.px
            .iter()
            .map(|p| rgb565::from_rgb888(p.map(|c| c.round().clamp(0.0, 255.0) as u8)))
            .collect()
    }
}

/// A rectangle with rounded corners.
fn rounded(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> impl Fn(f32, f32) -> bool {
    let (cx, cy, hx, hy) = (
        (x0 + x1) / 2.0,
        (y0 + y1) / 2.0,
        (x1 - x0) / 2.0,
        (y1 - y0) / 2.0,
    );
    let r = r.max(0.0).min(hx).min(hy);
    move |x, y| {
        let (ax, ay) = ((x - cx).abs(), (y - cy).abs());
        let (dx, dy) = ((ax - (hx - r)).max(0.0), (ay - (hy - r)).max(0.0));
        ax <= hx && ay <= hy && dx * dx + dy * dy <= r * r
    }
}

/// The outline of a rounded rectangle, `width` thick, inside its edge.
fn outline(x0: f32, y0: f32, x1: f32, y1: f32, r: f32, width: f32) -> impl Fn(f32, f32) -> bool {
    let outer = rounded(x0, y0, x1, y1, r);
    let inner = rounded(x0 + width, y0 + width, x1 - width, y1 - width, r - width);
    move |x, y| outer(x, y) && !inner(x, y)
}

fn disc(cx: f32, cy: f32, r: f32) -> impl Fn(f32, f32) -> bool {
    move |x, y| (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

/// A line with round ends through `points`, `width` thick.
fn stroke(points: &[(f32, f32)], width: f32) -> impl Fn(f32, f32) -> bool + '_ {
    let reach = (width / 2.0).powi(2);
    move |x, y| {
        points.windows(2).any(|pair| {
            let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
            let (dx, dy) = (bx - ax, by - ay);
            let along =
                (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
            (x - ax - dx * along).powi(2) + (y - ay - dy * along).powi(2) <= reach
        })
    }
}

/// The inside of a polygon.
fn polygon(points: &[(f32, f32)]) -> impl Fn(f32, f32) -> bool + '_ {
    move |x, y| {
        let mut inside = false;
        let mut prev = points[points.len() - 1];
        for &(bx, by) in points {
            let (ax, ay) = prev;
            if (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax) {
                inside = !inside;
            }
            prev = (bx, by);
        }
        inside
    }
}

/// The upper right quarter of a ring round `cx`, `cy`: from `r - width` out to `r`.
fn quarter_ring(cx: f32, cy: f32, r: f32, width: f32) -> impl Fn(f32, f32) -> bool {
    move |x, y| {
        let d = (x - cx).powi(2) + (y - cy).powi(2);
        x >= cx && y <= cy && d <= r * r && d >= (r - width).powi(2)
    }
}

// --------------------------------------------------------------------- text

/// Coverage below this is the faint edge of a glyph, not counted as its ink when measuring.
const INK: u8 = 48;

/// One piece of text drawn at one size: its mask, cut to the columns that have ink.
struct Piece {
    width: usize,
    mask: Vec<u8>,
}

/// A set of texts that share a size, such as the ten digits: the size at which the widest and
/// the set's ink together fit a box, and the rows of the line that ink is on.
struct Set<'a> {
    family: &'a str,
    bold: bool,
    px: f32,
    /// The first row with ink in any of the texts, and the row after the last.
    top: usize,
    bottom: usize,
    /// How much narrower than the font has them the texts are drawn, to fit the width.
    squeeze: f32,
}

/// The columns and rows of a rendered line that have ink: left, right, top, bottom (the ends
/// are one past). `None` when it is blank.
fn ink_box(width: usize, data: &[u8]) -> Option<[usize; 4]> {
    let mut found: Option<[usize; 4]> = None;
    if width == 0 {
        return None;
    }
    for (row, line) in data.chunks(width).enumerate() {
        for (col, &cover) in line.iter().enumerate() {
            if cover >= INK {
                let b = found.get_or_insert([col, col + 1, row, row + 1]);
                *b = [
                    b[0].min(col),
                    b[1].max(col + 1),
                    b[2].min(row),
                    b[3].max(row + 1),
                ];
            }
        }
    }
    found
}

impl<'a> Set<'a> {
    /// The widest ink and the rows with ink, over all the texts at `px`.
    fn measure(
        fonts: &mut Fonts,
        family: &str,
        bold: bool,
        px: f32,
        texts: &[&str],
    ) -> Option<(usize, usize, usize)> {
        let (mut wide, mut top, mut bottom) = (0, usize::MAX, 0);
        for text in texts {
            let line = fonts.render_face(family, bold, px, text)?;
            let [left, right, first, last] = ink_box(line.width, &line.data)?;
            (wide, top, bottom) = (wide.max(right - left), top.min(first), bottom.max(last));
        }
        Some((wide, top, bottom))
    }

    /// The largest size at which the texts' ink is at most `max_h` rows high and, drawn no
    /// narrower than `tightest` times its width, at most `max_w` columns wide.
    fn fit(
        fonts: &mut Fonts,
        family: &'a str,
        bold: bool,
        texts: &[&str],
        max_w: f32,
        max_h: f32,
        tightest: f32,
    ) -> Option<Set<'a>> {
        let fits = |fonts: &mut Fonts, px: f32| {
            Set::measure(fonts, family, bold, px, texts).filter(|&(wide, top, bottom)| {
                (bottom - top) as f32 <= max_h && wide as f32 * tightest <= max_w
            })
        };
        let (mut low, mut high) = (4.0f32, 160.0f32);
        fits(fonts, low)?;
        for _ in 0..12 {
            let mid = (low + high) / 2.0;
            if fits(fonts, mid).is_some() {
                low = mid
            } else {
                high = mid
            }
        }
        let px = (low * 2.0).floor() / 2.0;
        let (wide, top, bottom) = fits(fonts, px).or_else(|| fits(fonts, 4.0))?;
        Some(Set {
            family,
            bold,
            px,
            top,
            bottom,
            squeeze: (max_w / wide as f32).min(1.0),
        })
    }

    fn height(&self) -> usize {
        self.bottom - self.top
    }

    /// One of the texts: the rows the set's ink is on, and the columns its own ink is on,
    /// drawn narrower by the set's squeeze.
    fn piece(&self, fonts: &mut Fonts, text: &str) -> Option<Piece> {
        let line = fonts.render_face(self.family, self.bold, self.px, text)?;
        let [left, right, ..] = ink_box(line.width, &line.data)?;
        let (wide, rows) = (right - left, self.height());
        let width = ((wide as f32 * self.squeeze).round() as usize).max(1);
        let mut mask = vec![0u8; width * rows];
        for row in 0..rows {
            let from = self.top + row;
            if from >= line.height {
                break;
            }
            let source = &line.data[from * line.width + left..from * line.width + right];
            // Each column takes the average of the stretch of the line it stands for.
            for (col, out) in mask[row * width..(row + 1) * width].iter_mut().enumerate() {
                let (a, b) = (
                    col as f32 * wide as f32 / width as f32,
                    (col + 1) as f32 * wide as f32 / width as f32,
                );
                let mut sum = 0.0;
                for (i, &cover) in source
                    .iter()
                    .enumerate()
                    .take(b.ceil() as usize)
                    .skip(a.floor() as usize)
                {
                    sum += f32::from(cover) * (b.min(i as f32 + 1.0) - a.max(i as f32)).max(0.0);
                }
                *out = (sum / (b - a)).round().min(255.0) as u8;
            }
        }
        Some(Piece { width, mask })
    }

    /// Draws one of the texts with its ink's top at row `at.1`: centred on column `at.0`, or
    /// starting there.
    fn draw(
        &self,
        fonts: &mut Fonts,
        canvas: &mut Canvas,
        text: &str,
        at: (f32, i32),
        centred: bool,
        colour: Rgb,
    ) {
        let (x, top) = at;
        if let Some(piece) = self.piece(fonts, text) {
            let left = if centred {
                (x - piece.width as f32 / 2.0).round()
            } else {
                x.round()
            };
            canvas.stamp(left as i32, top, piece.width, &piece.mask, colour);
        }
    }
}

// ----------------------------------------------------------------- the face

const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
/// What the connection pictures say. The last is blank.
const CONNECTIONS: [&str; 6] = ["2.4G", "BT1", "BT2", "BT3", "USB", ""];
/// Every character a face is drawn with: a font must have them all.
const NEEDED: &str = "0123456789.ABCDEFGJLMNOPRSTUVWY";
/// The panel behind the time: its box and its corners.
const PANEL: [f32; 5] = [8.0, 40.0, 232.0, 112.0, 8.0];
/// The row the time is centred on.
const MIDDLE: f32 = 76.0;

fn connection_icon(canvas: &mut Canvas, kind: usize, colour: Rgb) {
    let (x, y) = (16.0, 16.0);
    match kind {
        // 2.4G: three arcs and a dot.
        0 => {
            for r in [4.0, 8.0, 12.0] {
                canvas.shape(colour, quarter_ring(x + 2.0, y + 6.0, r, 2.0));
            }
            canvas.shape(colour, disc(x + 2.6, y + 5.4, 1.8));
        }
        // Bluetooth.
        1..=3 => {
            let cx = x + 7.0;
            let rune = [
                (cx - 4.0, y - 4.0),
                (cx + 4.0, y + 4.0),
                (cx, y + 8.0),
                (cx, y - 8.0),
                (cx + 4.0, y - 4.0),
                (cx - 4.0, y + 4.0),
            ];
            canvas.shape(colour, stroke(&rune, 1.7));
        }
        // Wired: a plug with its two pins and a stub of cable.
        4 => {
            canvas.shape(colour, rounded(x + 2.0, y - 4.0, x + 12.0, y + 4.0, 1.5));
            canvas.shape(colour, rounded(x + 12.0, y - 3.0, x + 15.0, y - 1.0, 0.0));
            canvas.shape(colour, rounded(x + 12.0, y + 1.0, x + 15.0, y + 3.0, 0.0));
            canvas.shape(colour, stroke(&[(x - 1.0, y), (x + 2.0, y)], 2.0));
        }
        _ => {}
    }
}

/// The battery in one of its seven states: charging, empty, low, one to three bars, full.
fn battery(canvas: &mut Canvas, state: usize, p: &Palette, accent: Rgb) {
    let (x0, y0, x1, y1) = (15.0, 8.0, 44.0, 24.0);
    canvas.shape(p.fg, outline(x0, y0, x1, y1, 3.0, 1.6));
    canvas.shape(p.fg, rounded(x1, 12.5, x1 + 2.6, 19.5, 1.0));
    let bars = [4, 0, 1, 1, 2, 3, 4][state.min(6)];
    let colour = if state == 2 { p.warn } else { accent };
    let (from, to) = (x0 + 3.2, x1 - 3.2);
    let step = (to - from + 1.2) / 4.0;
    for i in 0..bars {
        let x = from + i as f32 * step;
        canvas.shape(colour, rounded(x, y0 + 3.2, x + step - 1.2, y1 - 3.2, 1.0));
    }
    match state {
        0 => canvas.shape(
            p.bg,
            polygon(&[
                (31.0, 9.5),
                (25.0, 17.0),
                (29.0, 17.0),
                (27.5, 22.5),
                (34.0, 14.5),
                (30.0, 14.5),
            ]),
        ),
        1 => canvas.shape(
            p.warn,
            stroke(&[(x0 + 9.0, y0 + 4.5), (x1 - 9.0, y1 - 4.5)], 1.6),
        ),
        _ => {}
    }
}

/// Draws the face. Fails when the font is not known, or lacks a character the face needs.
pub fn generate(fonts: &mut Fonts, spec: &FaceSpec) -> Result<Artwork, String> {
    let p = PALETTES
        .get(spec.palette)
        .ok_or("there is no such colour theme")?;
    let accent = p.accents[spec.accent.min(p.accents.len() - 1)].1;
    let (family, bold) = (spec.family.as_str(), spec.bold);
    if fonts.render_face(family, bold, 16.0, "0").is_none() {
        return Err(format!("The font \"{family}\" could not be loaded."));
    }
    if !fonts.has_glyphs(family, bold, NEEDED) {
        return Err(format!(
            "The font \"{family}\" does not have all the digits and letters a clock needs."
        ));
    }
    let unfit = || format!("The font \"{family}\" could not be drawn small enough for the screen.");
    let months: Vec<&str> = (0..12).map(|i| LAYOUT[idx::MONTH + i].name).collect();

    // The time is as tall as its picture allows and centred on the panel. AM or PM and the day
    // start level with its top, and must end above row 72, where the month's picture begins;
    // the month stands on the time's bottom row.
    let time = Set::fit(fonts, family, bold, &DIGITS, 28.0, 46.0, 0.8).ok_or_else(unfit)?;
    let time_top = ((MIDDLE - time.height() as f32 / 2.0).round() as i32).clamp(49, 60);
    let time_bottom = (time_top + time.height() as i32).min(104);
    let room = (71 - time_top) as f32;
    let day =
        Set::fit(fonts, family, bold, &DIGITS, 14.0, room.min(16.0), 0.8).ok_or_else(unfit)?;
    let am_pm = Set::fit(
        fonts,
        family,
        bold,
        &["AM", "PM"],
        22.0,
        room.min(10.0),
        0.8,
    )
    .ok_or_else(unfit)?;
    let month = Set::fit(fonts, family, bold, &months, 30.0, 12.0, 0.75).ok_or_else(unfit)?;
    let label =
        Set::fit(fonts, family, bold, &CONNECTIONS[..5], 50.0, 9.0, 0.75).ok_or_else(unfit)?;
    let letter = Set::fit(fonts, family, bold, &["A", "W"], 14.0, 9.0, 0.8).ok_or_else(unfit)?;

    let mut screen = Canvas::new(SCREEN_W, SCREEN_H, p.bg);
    screen.shape(
        p.surface,
        rounded(PANEL[0], PANEL[1], PANEL[2], PANEL[3], PANEL[4]),
    );

    let mut images = Vec::with_capacity(LAYOUT.len());
    for (i, slot) in LAYOUT.iter().enumerate() {
        let (x, y) = (slot.header[0] as usize, slot.header[1] as usize);
        let mut c = screen.crop(x, y, slot.width() as usize, slot.stored_height as usize);
        // Where a row of the screen is in this picture.
        let down = |row: i32| row - y as i32;
        match slot.group {
            Group::Background => {}
            Group::Connection => {
                let kind = i - idx::CONNECTION;
                connection_icon(&mut c, kind, accent);
                let top = (16.0 - label.height() as f32 / 2.0).round() as i32;
                label.draw(fonts, &mut c, CONNECTIONS[kind], (35.0, top), false, p.fg);
            }
            Group::IndicatorA | Group::IndicatorW => {
                let on = i == idx::IND_A_ON || i == idx::IND_W_ON;
                let text = if slot.group == Group::IndicatorA {
                    "A"
                } else {
                    "W"
                };
                let top = (16.0 - letter.height() as f32 / 2.0).round() as i32;
                if on {
                    c.shape(accent, rounded(2.0, 7.0, 22.0, 25.0, 3.0));
                    letter.draw(fonts, &mut c, text, (12.0, top), true, p.bg);
                } else {
                    c.shape(p.dim, outline(2.0, 7.0, 22.0, 25.0, 3.0, 1.2));
                    letter.draw(fonts, &mut c, text, (12.0, top), true, p.dim);
                }
            }
            Group::Battery => battery(&mut c, i - idx::BATTERY, p, accent),
            Group::TimeDigit => time.draw(
                fonts,
                &mut c,
                DIGITS[i - idx::TIME_DIGIT],
                (16.0, down(time_top)),
                true,
                p.fg,
            ),
            Group::Colon => {
                let middle = (time_top + time_bottom) as f32 / 2.0 - y as f32;
                let apart = time.height() as f32 * 0.21;
                for at in [middle - apart, middle + apart] {
                    c.shape(accent, disc(8.0, at, 3.0));
                }
            }
            Group::AmPm => am_pm.draw(
                fonts,
                &mut c,
                if i == idx::AM { "AM" } else { "PM" },
                (1.0, down(time_top)),
                false,
                accent,
            ),
            Group::Month => {
                let top = (down(time_bottom) - month.height() as i32).max(1);
                month.draw(
                    fonts,
                    &mut c,
                    months[i - idx::MONTH],
                    (16.0, top),
                    true,
                    accent,
                );
            }
            Group::DateDigit => day.draw(
                fonts,
                &mut c,
                DIGITS[i - idx::DATE_DIGIT],
                (8.0, down(time_top)),
                true,
                p.fg,
            ),
        }
        images.push(ImageAsset {
            header: slot.header,
            stored_height: slot.stored_height,
            pixels: c.pixels(),
        });
    }
    let art = Artwork { images };
    art.validate()?;
    Ok(art)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::{DATE_DIGIT_X, PreviewState, TIME_DIGIT_X, compose};

    /// The system's fonts and its default family; `None` on a machine without fonts.
    fn fonts() -> Option<(Fonts, String)> {
        let fonts = Fonts::system();
        let family = fonts.default_family()?;
        Some((fonts, family))
    }

    #[test]
    fn shapes_have_smooth_edges_and_stay_in_their_bounds() {
        let mut c = Canvas::new(8, 8, [0, 0, 0]);
        c.shape([255, 255, 255], rounded(2.0, 2.0, 6.5, 6.0, 0.0));
        let at = |c: &Canvas, x: usize, y: usize| c.px[y * 8 + x][0].round() as u8;
        assert_eq!(
            (at(&c, 1, 3), at(&c, 2, 3), at(&c, 5, 3), at(&c, 7, 3)),
            (0, 255, 255, 0)
        );
        assert_eq!(at(&c, 6, 3), 128, "half a pixel is half covered");
        assert_eq!((at(&c, 3, 1), at(&c, 3, 6)), (0, 0));

        assert!(polygon(&[(0.0, 0.0), (4.0, 0.0), (0.0, 4.0)])(1.0, 1.0));
        assert!(!polygon(&[(0.0, 0.0), (4.0, 0.0), (0.0, 4.0)])(3.0, 3.0));
        assert!(
            stroke(&[(0.0, 0.0), (10.0, 0.0)], 2.0)(5.0, 0.9)
                && !stroke(&[(0.0, 0.0), (10.0, 0.0)], 2.0)(5.0, 1.1)
        );
        assert!(
            outline(0.0, 0.0, 10.0, 10.0, 2.0, 1.0)(0.5, 5.0)
                && !outline(0.0, 0.0, 10.0, 10.0, 2.0, 1.0)(5.0, 5.0)
        );
        assert!(
            quarter_ring(0.0, 10.0, 5.0, 1.0)(4.5, 10.0)
                && !quarter_ring(0.0, 10.0, 5.0, 1.0)(-4.5, 10.0)
        );
    }

    #[test]
    fn the_palettes_have_ids_of_their_own_and_colours_that_can_be_told_apart() {
        for (i, p) in PALETTES.iter().enumerate() {
            assert_eq!(find(p.id), Some(i));
            assert!(
                PALETTES
                    .iter()
                    .skip(i + 1)
                    .all(|other| other.id != p.id && other.name != p.name),
                "{}",
                p.id
            );
            assert!(
                p.bg != p.surface && p.bg != p.fg && p.surface != p.fg && p.dim != p.surface,
                "{}",
                p.id
            );
            for (j, (name, colour)) in p.accents.iter().enumerate() {
                assert!(*colour != p.bg && *colour != p.surface, "{} {name}", p.id);
                assert!(
                    p.accents.iter().skip(j + 1).all(|(other, _)| other != name),
                    "{} {name}",
                    p.id
                );
            }
        }
        assert_eq!(find("no such theme"), None);
    }

    #[test]
    fn a_font_that_is_not_there_is_refused() {
        let mut none = Fonts::empty();
        let spec = FaceSpec {
            palette: 0,
            accent: 0,
            family: "No such family".into(),
            bold: false,
        };
        assert!(
            generate(&mut none, &spec)
                .unwrap_err()
                .contains("could not be loaded")
        );
    }

    /// Uses whatever fonts are installed, so it is skipped on a machine with none.
    #[test]
    fn a_face_is_whole_artwork_in_the_themes_colours() {
        let Some((mut fonts, family)) = fonts() else {
            eprintln!("no system fonts: skipped");
            return;
        };
        let spec = FaceSpec {
            palette: find("nord").unwrap(),
            accent: 0,
            family,
            bold: true,
        };
        let art = generate(&mut fonts, &spec).unwrap();
        assert!(art.validate().is_ok() && art.to_blob().is_ok());
        let nord = &PALETTES[spec.palette];
        let colour = rgb565::from_rgb888;

        // The Background: the theme's background with the panel on it, and nothing else.
        let screen = &art.images[idx::BACKGROUND].pixels;
        assert_eq!(screen[0], colour(nord.bg));
        assert_eq!(screen[76 * SCREEN_W + 120], colour(nord.surface));

        // The Background is the same behind every place a digit is drawn.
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
            for &x in places {
                assert!((0..h).all(|row| {
                    screen[(y + row) * SCREEN_W + x as usize..][..w]
                        .iter()
                        .all(|&p| p == colour(nord.surface))
                }));
            }
        }

        // Every digit is drawn in the text colour, differs from the others, and leaves the
        // edge of its picture clear.
        for group in [idx::TIME_DIGIT, idx::DATE_DIGIT] {
            let w = LAYOUT[group].width() as usize;
            for d in 0..10 {
                let img = &art.images[group + d];
                assert!(
                    img.pixels.iter().filter(|&&p| p == colour(nord.fg)).count() > 8,
                    "digit {d} has ink"
                );
                assert!(
                    img.pixels
                        .chunks(w)
                        .all(|row| row[0] == colour(nord.surface)
                            && row[w - 1] == colour(nord.surface)),
                    "digit {d} fits"
                );
                assert!(
                    (0..d).all(|other| art.images[group + other] != *img),
                    "digit {d} is its own"
                );
            }
        }
        // AM or PM and the day stay above the month's picture; the month is under them.
        for i in [idx::AM, idx::PM, idx::DATE_DIGIT + 8] {
            let img = &art.images[i];
            let w = img.width();
            assert!(
                img.pixels[(img.height() - 1) * w..]
                    .iter()
                    .all(|&p| p == colour(nord.surface)),
                "image {i} ends above its last row"
            );
        }
        assert!(art.images[idx::AM] != art.images[idx::PM]);
        assert!((0..12).all(|m| {
            (0..m).all(|other| art.images[idx::MONTH + m] != art.images[idx::MONTH + other])
        }));
        // Small text in a thin font may have no pixel at full strength, so this looks at the
        // month's strongest pixel: it is nearer the accent than the text colour or the panel.
        let far = |p: u16, from: Rgb| {
            let p = rgb565::to_rgb888(p);
            (0..3)
                .map(|i| (i32::from(p[i]) - i32::from(from[i])).pow(2))
                .sum::<i32>()
        };
        let strongest = *art.images[idx::MONTH]
            .pixels
            .iter()
            .max_by_key(|&&p| far(p, nord.surface))
            .unwrap();
        let accent = nord.accents[0].1;
        assert!(
            far(strongest, accent) < far(strongest, nord.fg)
                && far(strongest, accent) < far(strongest, nord.surface),
            "the month is in the accent"
        );

        // What is switched on is in the accent, a low battery in the warning colour, and the
        // blank connection is blank.
        assert!(
            art.images[idx::IND_A_ON]
                .pixels
                .contains(&colour(nord.accents[0].1))
        );
        assert!(
            !art.images[idx::IND_A_OFF]
                .pixels
                .contains(&colour(nord.accents[0].1))
        );
        assert!(
            art.images[idx::BATTERY + 2]
                .pixels
                .contains(&colour(nord.warn))
        );
        assert!(
            art.images[idx::CONNECTION + 5]
                .pixels
                .iter()
                .all(|&p| p == colour(nord.bg))
        );
        assert!((0..5).all(|c| art.images[idx::CONNECTION + c] != art.images[idx::CONNECTION + 5]));

        // Another accent, another theme and another weight each give another face.
        let other = |change: &dyn Fn(&mut FaceSpec), fonts: &mut Fonts| {
            let mut changed = spec.clone();
            change(&mut changed);
            generate(fonts, &changed).unwrap()
        };
        assert!(other(&|s| s.accent = 3, &mut fonts) != art);
        assert!(other(&|s| s.palette = 0, &mut fonts) != art);
        assert_eq!(
            other(&|_| {}, &mut fonts),
            art,
            "and the same again gives the same"
        );

        // The whole screen composes without a picture reaching outside it.
        assert_eq!(
            compose(&art, &PreviewState::default()).len(),
            SCREEN_W * SCREEN_H
        );
    }

    /// Every theme draws with every one of its accents.
    #[test]
    fn every_theme_and_accent_draws() {
        let Some((mut fonts, family)) = fonts() else {
            return;
        };
        for (palette, theme) in PALETTES.iter().enumerate() {
            let spec = FaceSpec {
                palette,
                accent: palette % 6,
                family: family.clone(),
                bold: false,
            };
            assert!(generate(&mut fonts, &spec).is_ok(), "{}", theme.id);
        }
    }

    /// Writes a few faces as pictures to the folder named by FACEGEN_OUT, to look at:
    /// `FACEGEN_OUT=/tmp/faces FACEGEN_FONT="JetBrains Mono" cargo test --lib facegen -- --ignored`.
    #[test]
    #[ignore = "writes pictures to look at"]
    fn dump_faces() {
        let Ok(out) = std::env::var("FACEGEN_OUT") else {
            return;
        };
        let Some((mut fonts, default)) = fonts() else {
            return;
        };
        let family = std::env::var("FACEGEN_FONT").unwrap_or(default);
        for (n, palette) in PALETTES.iter().enumerate() {
            let spec = FaceSpec {
                palette: n,
                accent: n % 6,
                family: family.clone(),
                bold: std::env::var("FACEGEN_BOLD").is_ok(),
            };
            let art = match generate(&mut fonts, &spec) {
                Ok(art) => art,
                Err(e) => panic!("{}: {e}", palette.id),
            };
            let state = PreviewState {
                time: [1, 0, 4, 8],
                day: 27,
                ..PreviewState::default()
            };
            let mut ppm = format!("P6\n{SCREEN_W} {SCREEN_H}\n255\n").into_bytes();
            for p in compose(&art, &state) {
                ppm.extend_from_slice(&rgb565::to_rgb888(p));
            }
            std::fs::write(format!("{out}/{}.ppm", palette.id), ppm).unwrap();
        }
    }
}
