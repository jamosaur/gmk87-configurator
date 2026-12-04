//! Where the keyboard's lights are.
//!
//! The 85 key lights are one chain, left to right along each row and top row first (the
//! firmware's own tables say so: its spiral table at 0x20020430 only makes a spiral that way).
//! Sizes and positions are in key units, 1 = the pitch of a letter key.

/// One key and the light under it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Key {
    /// The light's place in the chain, 0-84.
    pub led: u8,
    pub label: &'static str,
    /// The row it is in, 0 (function keys) to 5 (space bar).
    pub row: u8,
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

/// How many keys each row has.
pub const ROW_KEYS: [usize; 6] = [14, 17, 17, 13, 13, 11];
pub const KEY_COUNT: usize = 85;
/// The width and height of the block of keys.
pub const BOARD_W: f32 = 18.25;
pub const BOARD_H: f32 = 6.25;
/// The screen, in the top row to the right of F13: its left edge and its width.
pub const SCREEN_X: f32 = 15.25;
pub const SCREEN_W: f32 = 1.5;
/// The indicator light: three lights in a line behind a thin perspex bar that blends them,
/// just under PgDn. They are the last three of the chain. Its left edge, top, width and height.
pub const INDICATOR_X: f32 = 17.3;
pub const INDICATOR_Y: f32 = 3.37;
pub const INDICATOR_W: f32 = 1.0;
pub const INDICATOR_H: f32 = 0.24;
pub const INDICATOR_LEDS: [usize; 3] = [85, 86, 87];

/// A row's keys as (label, width); a label that is empty is a gap of that width.
type RowSpec = &'static [(&'static str, f32)];

const ROWS: [RowSpec; 6] = [
    // Fourteen keys in the width of the fifteen below them: F13 ends where Backspace does, and
    // the screen and the knob take the corner over the navigation keys.
    &[
        ("Esc", 1.0),
        ("", 0.25),
        ("F1", 1.0),
        ("F2", 1.0),
        ("F3", 1.0),
        ("F4", 1.0),
        ("", 0.25),
        ("F5", 1.0),
        ("F6", 1.0),
        ("F7", 1.0),
        ("F8", 1.0),
        ("", 0.25),
        ("F9", 1.0),
        ("F10", 1.0),
        ("F11", 1.0),
        ("F12", 1.0),
        ("", 0.25),
        ("F13", 1.0),
    ],
    &[
        ("`", 1.0),
        ("1", 1.0),
        ("2", 1.0),
        ("3", 1.0),
        ("4", 1.0),
        ("5", 1.0),
        ("6", 1.0),
        ("7", 1.0),
        ("8", 1.0),
        ("9", 1.0),
        ("0", 1.0),
        ("-", 1.0),
        ("=", 1.0),
        ("Bksp", 2.0),
        ("", 0.25),
        ("Ins", 1.0),
        ("Home", 1.0),
        ("PgUp", 1.0),
    ],
    &[
        ("Tab", 1.5),
        ("Q", 1.0),
        ("W", 1.0),
        ("E", 1.0),
        ("R", 1.0),
        ("T", 1.0),
        ("Y", 1.0),
        ("U", 1.0),
        ("I", 1.0),
        ("O", 1.0),
        ("P", 1.0),
        ("[", 1.0),
        ("]", 1.0),
        ("\\", 1.5),
        ("", 0.25),
        ("Del", 1.0),
        ("End", 1.0),
        ("PgDn", 1.0),
    ],
    &[
        ("Caps", 1.75),
        ("A", 1.0),
        ("S", 1.0),
        ("D", 1.0),
        ("F", 1.0),
        ("G", 1.0),
        ("H", 1.0),
        ("J", 1.0),
        ("K", 1.0),
        ("L", 1.0),
        (";", 1.0),
        ("'", 1.0),
        ("Enter", 2.25),
    ],
    &[
        ("Shift", 2.25),
        ("Z", 1.0),
        ("X", 1.0),
        ("C", 1.0),
        ("V", 1.0),
        ("B", 1.0),
        ("N", 1.0),
        ("M", 1.0),
        (",", 1.0),
        (".", 1.0),
        ("/", 1.0),
        ("Shift", 2.75),
        ("", 1.25),
        ("↑", 1.0),
    ],
    &[
        ("Ctrl", 1.25),
        ("Win", 1.25),
        ("Alt", 1.25),
        ("", 6.25),
        ("Alt", 1.25),
        ("Fn", 1.25),
        ("Menu", 1.25),
        ("Ctrl", 1.25),
        ("", 0.25),
        ("←", 1.0),
        ("↓", 1.0),
        ("→", 1.0),
    ],
];

/// The top of each row. The function row stands a quarter key apart from the rest.
const ROW_Y: [f32; 6] = [0.0, 1.25, 2.25, 3.25, 4.25, 5.25];

/// Every key, in the order of the chain of lights.
pub fn keys() -> Vec<Key> {
    let mut out = Vec::with_capacity(KEY_COUNT);
    for (row, spec) in ROWS.iter().enumerate() {
        let mut x = 0.0;
        // The space bar is the one key without a legend; in its row an unnamed 6.25 is a key.
        for &(label, w) in spec.iter() {
            let space = row == 5 && w == 6.25;
            if !label.is_empty() || space {
                out.push(Key {
                    led: out.len() as u8,
                    label,
                    row: row as u8,
                    x,
                    y: ROW_Y[row],
                    w,
                });
            }
            x += w;
        }
    }
    out
}

/// The first light of a row.
pub fn row_start(row: usize) -> usize {
    ROW_KEYS[..row].iter().sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_follow_the_chain_row_by_row() {
        let keys = keys();
        assert_eq!(keys.len(), KEY_COUNT);
        for (row, &count) in ROW_KEYS.iter().enumerate() {
            assert_eq!(
                keys.iter().filter(|k| k.row as usize == row).count(),
                count,
                "row {row}"
            );
            assert_eq!(
                keys[row_start(row)].x,
                0.0,
                "row {row} starts at the left edge"
            );
        }
        assert!(keys.iter().enumerate().all(|(i, k)| k.led as usize == i));
        let named = |led: usize| keys[led].label;
        assert_eq!(
            (named(0), named(13), named(14), named(0x1E)),
            ("Esc", "F13", "`", "PgUp")
        );
        // F13 ends over the end of Backspace, and the screen starts over Insert.
        assert_eq!(keys[13].x + keys[13].w, keys[0x1B].x + keys[0x1B].w);
        assert_eq!(
            (keys[1].x, keys[5].x, keys[9].x, keys[13].x),
            (1.25, 5.5, 9.75, 14.0)
        );
        assert_eq!(SCREEN_X, keys[0x1C].x);
        // The indicator light is under PgDn, where no key is.
        let pgdn = keys[0x2F];
        assert!(
            INDICATOR_X >= pgdn.x && INDICATOR_X < pgdn.x + 0.25 && INDICATOR_Y >= pgdn.y + 1.0
        );
        assert!(
            INDICATOR_Y + INDICATOR_H < keys[0x49].y,
            "it is above the arrow keys' row"
        );
        assert!(INDICATOR_LEDS.iter().all(|&led| led >= KEY_COUNT));
        assert_eq!(
            (named(0x1F), named(0x2F), named(0x30), named(0x3C)),
            ("Tab", "PgDn", "Caps", "Enter")
        );
        assert_eq!(
            (named(0x3D), named(0x49), named(0x4A), named(0x54)),
            ("Shift", "↑", "Ctrl", "→")
        );
        assert_eq!(named(0x4D), "", "the space bar");
        // Nothing overlaps and nothing leaves the board.
        for k in &keys {
            assert!(k.x + k.w <= BOARD_W && k.y + 1.0 <= BOARD_H, "{k:?}");
        }
        for pair in keys.windows(2).filter(|p| p[0].row == p[1].row) {
            assert!(pair[0].x + pair[0].w <= pair[1].x, "{pair:?}");
        }
        // The navigation keys stand in three columns.
        for (led, x) in [
            (0x1C, 15.25),
            (0x1D, 16.25),
            (0x1E, 17.25),
            (0x49, 16.25),
            (0x52, 15.25),
            (0x54, 17.25),
        ] {
            assert_eq!(keys[led].x, x, "{}", keys[led].label);
        }
    }
}
