//! Pixel-editing helpers and undo/redo history, independent of the GUI.

/// 4-connected flood fill replacing the exact colour at (x, y) with `color`.
/// Returns true if anything changed.
pub fn flood_fill<T: Copy + PartialEq>(
    pixels: &mut [T],
    w: usize,
    h: usize,
    x: usize,
    y: usize,
    color: T,
) -> bool {
    if x >= w || y >= h {
        return false;
    }
    let target = pixels[y * w + x];
    if target == color {
        return false;
    }
    let mut stack = vec![(x, y)];
    while let Some((cx, cy)) = stack.pop() {
        let i = cy * w + cx;
        if pixels[i] != target {
            continue;
        }
        pixels[i] = color;
        if cx > 0 {
            stack.push((cx - 1, cy));
        }
        if cx + 1 < w {
            stack.push((cx + 1, cy));
        }
        if cy > 0 {
            stack.push((cx, cy - 1));
        }
        if cy + 1 < h {
            stack.push((cx, cy + 1));
        }
    }
    true
}

/// Pixel offsets of a round brush `size` pixels across, relative to the pixel under the
/// pointer. An even-sized brush extends one pixel further right and down than left and up.
pub fn brush(size: u32) -> Vec<(i32, i32)> {
    let n = size.max(1) as i32;
    let c = (n - 1) as f32 / 2.0;
    let r2 = (n as f32 / 2.0).powi(2) + 1e-3;
    let mut out = Vec::new();
    for oy in 0..n {
        for ox in 0..n {
            if (ox as f32 - c).powi(2) + (oy as f32 - c).powi(2) <= r2 {
                out.push((ox - (n - 1) / 2, oy - (n - 1) / 2));
            }
        }
    }
    out
}

/// Pixels on the segment from a to b (Bresenham), so fast strokes have no gaps.
pub fn line(a: (i32, i32), b: (i32, i32)) -> Vec<(i32, i32)> {
    let (mut x0, mut y0, x1, y1) = (a.0 as i64, a.1 as i64, b.0 as i64, b.1 as i64);
    let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
    let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
    let mut err = dx + dy;
    let mut out = Vec::new();
    loop {
        out.push((x0 as i32, y0 as i32));
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
    out
}

/// Row-major indices, in a `w` x `h` image, of the pixels a `size`-wide stroke through
/// `points` covers. Points may lie outside the image; the stroke is clipped. `closed` joins the
/// last point back to the first. Each index appears once, in ascending order.
pub fn polyline(points: &[(i32, i32)], closed: bool, size: u32, w: usize, h: usize) -> Vec<usize> {
    let mut hit = vec![false; w * h];
    let tip = brush(size);
    let mut segment = |a: (i32, i32), b: (i32, i32)| {
        for (x, y) in line(a, b) {
            for &(ox, oy) in &tip {
                let (px, py) = (x + ox, y + oy);
                if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                    hit[py as usize * w + px as usize] = true;
                }
            }
        }
    };
    match points {
        [] => {}
        [only] => segment(*only, *only),
        _ => {
            for pair in points.windows(2) {
                segment(pair[0], pair[1]);
            }
            if closed {
                segment(points[points.len() - 1], points[0]);
            }
        }
    }
    (0..w * h).filter(|&i| hit[i]).collect()
}

/// Row-major indices of the pixels of a polygon with corners `points`: its outline, drawn
/// `size` wide and always closed, and with `fill` its inside too (even-odd rule, so a
/// self-crossing shape has holes). Clipped; each index once, in ascending order.
pub fn polygon(points: &[(i32, i32)], size: u32, fill: bool, w: usize, h: usize) -> Vec<usize> {
    let outline = polyline(points, true, size, w, h);
    if !fill || points.len() < 3 {
        return outline;
    }
    let mut hit = vec![false; w * h];
    for i in outline {
        hit[i] = true;
    }
    let mut xs: Vec<f64> = Vec::new();
    for y in 0..h {
        // Where the edges cross this row of pixel centres.
        let fy = y as f64;
        xs.clear();
        for (n, &(x0, y0)) in points.iter().enumerate() {
            let (x1, y1) = points[(n + 1) % points.len()];
            let (y0, y1) = (y0 as f64, y1 as f64);
            if (y0 <= fy) != (y1 <= fy) {
                xs.push(x0 as f64 + (fy - y0) * (x1 - x0) as f64 / (y1 - y0));
            }
        }
        xs.sort_by(f64::total_cmp);
        for span in xs.as_chunks::<2>().0 {
            let from = span[0].ceil().max(0.0) as usize;
            let to = span[1].floor().min(w as f64 - 1.0);
            if to < 0.0 {
                continue;
            }
            for x in from..=to as usize {
                hit[y * w + x] = true;
            }
        }
    }
    (0..w * h).filter(|&i| hit[i]).collect()
}

/// One undoable change: an image's state before and after.
#[derive(Clone, Debug)]
pub struct Change<T> {
    pub image: usize,
    pub before: T,
    pub after: T,
}

pub struct History<T> {
    undo: Vec<Change<T>>,
    redo: Vec<Change<T>>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        History {
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
}

const MAX_UNDO: usize = 500;

impl<T: Clone + PartialEq> History<T> {
    pub fn push(&mut self, c: Change<T>) {
        if c.before == c.after {
            return;
        }
        self.undo.push(c);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    /// Returns (image index, state to restore).
    pub fn undo(&mut self) -> Option<(usize, T)> {
        let c = self.undo.pop()?;
        let r = (c.image, c.before.clone());
        self.redo.push(c);
        Some(r)
    }
    pub fn redo(&mut self) -> Option<(usize, T)> {
        let c = self.redo.pop()?;
        let r = (c.image, c.after.clone());
        self.undo.push(c);
        Some(r)
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flood_fill_stays_in_region() {
        // 4x3, a wall of 1s in column 1.
        let mut p = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0];
        assert!(flood_fill(&mut p, 4, 3, 3, 0, 7));
        assert_eq!(p, vec![0, 1, 7, 7, 0, 1, 7, 7, 0, 1, 7, 7]);
        assert!(!flood_fill(&mut p, 4, 3, 3, 0, 7));
    }

    #[test]
    fn undo_redo() {
        let mut h = History::default();
        h.push(Change {
            image: 2,
            before: vec![1],
            after: vec![2],
        });
        h.push(Change {
            image: 3,
            before: vec![5],
            after: vec![5],
        }); // no-op ignored
        assert_eq!(h.undo(), Some((2, vec![1])));
        assert!(h.undo().is_none());
        assert_eq!(h.redo(), Some((2, vec![2])));
        assert!(!h.can_redo());
        h.undo();
        h.push(Change {
            image: 4,
            before: vec![0],
            after: vec![9],
        });
        assert!(!h.can_redo());
    }

    #[test]
    fn brushes_are_round_and_the_right_size() {
        assert_eq!(brush(1), vec![(0, 0)]);
        assert_eq!(brush(2).len(), 4);
        assert_eq!(brush(3).len(), 9);
        // From 4 up the corners are cut.
        assert_eq!(brush(4).len(), 12);
        let five = brush(5);
        assert!(five.contains(&(-2, 0)) && five.contains(&(2, 1)) && !five.contains(&(2, 2)));
    }

    #[test]
    fn polyline_is_clipped_gap_free_and_closes() {
        // A one-pixel diagonal that starts outside a 4x4 image.
        assert_eq!(
            polyline(&[(-2, -2), (3, 3)], false, 1, 4, 4),
            vec![0, 5, 10, 15]
        );
        // A closed triangle outline touches all three corners and each edge.
        let tri = polyline(&[(0, 0), (4, 0), (0, 4)], true, 1, 5, 5);
        for i in [0, 2, 4, 10, 20, 12] {
            assert!(tri.contains(&i), "{i} in {tri:?}");
        }
        assert!(!tri.contains(&24) && !tri.contains(&6));
        // Thickness widens the stroke; a single point is one brush stamp.
        assert_eq!(polyline(&[(2, 2)], false, 3, 5, 5).len(), 9);
        assert!(polyline(&[], false, 3, 5, 5).is_empty());
    }

    #[test]
    fn a_filled_polygon_covers_its_inside_and_nothing_else() {
        let square = [(1, 1), (5, 1), (5, 5), (1, 5)];
        let outline = polygon(&square, 1, false, 8, 8);
        assert_eq!(outline.len(), 16);
        assert!(!outline.contains(&(3 * 8 + 3)));
        let filled = polygon(&square, 1, true, 8, 8);
        assert_eq!(filled.len(), 25, "the whole 5x5 square");
        assert!(
            filled.contains(&(3 * 8 + 3)) && !filled.contains(&(3 * 8 + 6)) && !filled.contains(&0)
        );

        // A triangle that runs off the left edge is clipped, not wrapped.
        let tri = polygon(&[(-4, 0), (3, 3), (-4, 6)], 1, true, 8, 8);
        assert!(tri.contains(&(3 * 8)) && tri.contains(&(3 * 8 + 3)));
        assert!(tri.iter().all(|i| i % 8 <= 3));

        // Two corners are only a line, filled or not.
        assert_eq!(polygon(&[(0, 0), (3, 0)], 1, true, 8, 8), vec![0, 1, 2, 3]);
    }
}
