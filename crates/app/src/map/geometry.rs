//! Map coordinates on the wrapping overworld: world squares to map positions, the smallest box on the torus, and the
//! viewport (corner and squares per pixel) the map is drawn through.

use egui::{pos2, Pos2, Rect};

/// A rectangle of map positions: its corner and size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl MapBox {
    pub fn centre(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// The box grown to at least `min` squares on each side, about its centre.
    pub fn padded(&self, min: f64) -> MapBox {
        let w = self.w.max(min);
        let h = self.h.max(min);
        MapBox { x: self.x - (w - self.w) / 2.0, y: self.y - (h - self.h) / 2.0, w, h }
    }

}

pub fn modulo(a: f64, n: f64) -> f64 {
    ((a % n) + n) % n
}

/// The offset `delta` on a circle of length `size`, taken the short way round: in (-size/2, size/2].
pub fn wrap_delta(delta: f64, size: f64) -> f64 {
    let d = modulo(delta, size);
    if d > size / 2.0 {
        d - size
    } else {
        d
    }
}

/// The map's geometry: its corner in world squares and its size.
#[derive(Debug, Clone, Copy)]
pub struct MapGeometry {
    pub corner: [f64; 2],
    pub size: [f64; 2],
}

impl MapGeometry {
    /// Map position of a world square's centre (not wrapped: rectangles may reach past the edge).
    pub fn raw_xy(&self, x: f64, y: f64) -> (f64, f64) {
        (x - self.corner[0] + 0.5, self.size[1] - (y - self.corner[1]) - 0.5)
    }

    /// Map position of a world square, inside the first copy of the map.
    pub fn map_xy(&self, x: f64, y: f64) -> (f64, f64) {
        let (mx, my) = self.raw_xy(x, y);
        (modulo(mx, self.size[0]), modulo(my, self.size[1]))
    }

    /// A world rectangle [x, y, w, h] of squares as a map rectangle (not wrapped).
    pub fn world_rect(&self, rect: [f64; 4]) -> MapBox {
        let [x, y, w, h] = rect;
        MapBox { x: x - self.corner[0], y: self.size[1] - (y - self.corner[1]) - h, w, h }
    }

    /// The copies (in whole map sizes) of a rectangle that overlap the first copy of the map.
    pub fn wrap_rect(&self, b: MapBox) -> Vec<MapBox> {
        let [w, h] = self.size;
        let mut out = Vec::new();
        for ky in -1..=1 {
            for kx in -1..=1 {
                let left = b.x + kx as f64 * w;
                let top = b.y + ky as f64 * h;
                if left < w && left + b.w > 0.0 && top < h && top + b.h > 0.0 {
                    out.push(MapBox { x: left, y: top, w: b.w, h: b.h });
                }
            }
        }
        out
    }

    /// The smallest box on the torus holding the rectangles, positioned in the first copy.
    pub fn torus_box(&self, rects: &[MapBox]) -> MapBox {
        let (x, w) = arc(rects.iter().map(|r| (r.x, r.x + r.w)).collect(), self.size[0]);
        let (y, h) = arc(rects.iter().map(|r| (r.y, r.y + r.h)).collect(), self.size[1]);
        MapBox { x, y, w, h }
    }

    pub fn box_of_points(&self, points: &[(f64, f64)]) -> MapBox {
        let rects: Vec<MapBox> = points.iter().map(|&(x, y)| MapBox { x, y, w: 0.0, h: 0.0 }).collect();
        self.torus_box(&rects)
    }
}

// the shortest span on a circle of length `circumference` that holds the intervals: (start in [0, c), length)
fn arc(intervals: Vec<(f64, f64)>, circumference: f64) -> (f64, f64) {
    if intervals.is_empty() {
        return (0.0, circumference);
    }
    let mut spans: Vec<(f64, f64)> = intervals.iter().map(|&(s, e)| (modulo(s, circumference), (e - s).min(circumference))).collect();
    spans.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let first = spans[0];
    let mut reach = first.0 + first.1;
    let mut gap = 0.0;
    let mut from = 0.0;
    for &(start, length) in &spans[1..] {
        if start - reach > gap {
            gap = start - reach;
            from = start;
        }
        reach = reach.max(start + length);
    }
    // on a tie the box starts at the first interval
    if first.0 + circumference - reach >= gap {
        gap = first.0 + circumference - reach;
        from = first.0;
    }
    if gap > 0.0 {
        (from, circumference - gap)
    } else {
        (0.0, circumference)
    }
}

/// The view: the map position at the screen rect's top-left corner, and the squares per pixel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub x0: f64,
    pub y0: f64,
    pub scale: f64,
}

impl View {
    pub fn to_screen(&self, rect: Rect, mx: f64, my: f64) -> Pos2 {
        pos2(rect.min.x + ((mx - self.x0) / self.scale) as f32, rect.min.y + ((my - self.y0) / self.scale) as f32)
    }

    pub fn to_map(&self, rect: Rect, p: Pos2) -> (f64, f64) {
        (self.x0 + (p.x - rect.min.x) as f64 * self.scale, self.y0 + (p.y - rect.min.y) as f64 * self.scale)
    }

    pub fn width(&self, rect: Rect) -> f64 {
        rect.width() as f64 * self.scale
    }

    pub fn height(&self, rect: Rect) -> f64 {
        rect.height() as f64 * self.scale
    }

    /// The view centred on a point at a scale.
    pub fn centred(rect: Rect, cx: f64, cy: f64, scale: f64) -> View {
        View { x0: cx - rect.width() as f64 * scale / 2.0, y0: cy - rect.height() as f64 * scale / 2.0, scale }
    }

    /// The view showing a box, fitted on both axes and centred, with `margin` pixels free around it.
    pub fn fitting(rect: Rect, b: MapBox, margin: f32) -> View {
        let w = (rect.width() - 2.0 * margin).max(1.0) as f64;
        let h = (rect.height() - 2.0 * margin).max(1.0) as f64;
        let scale = (b.w / w).max(b.h / h).max(1e-6);
        let (cx, cy) = b.centre();
        View::centred(rect, cx, cy, scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry() -> MapGeometry {
        MapGeometry { corner: [-24.0, -2.0], size: [190.0, 156.0] }
    }

    #[test]
    fn map_xy_wraps_into_the_first_copy() {
        let g = geometry();
        assert_eq!(g.map_xy(-24.0, -2.0), (0.5, 155.5));
        assert_eq!(g.map_xy(-25.0, -3.0), (189.5, 0.5));
        assert_eq!(g.map_xy(166.0, 154.0), (0.5, 155.5));
    }

    #[test]
    fn wrap_delta_takes_the_short_way() {
        assert_eq!(wrap_delta(100.0, 190.0), -90.0);
        assert_eq!(wrap_delta(-100.0, 190.0), 90.0);
        assert_eq!(wrap_delta(10.0, 190.0), 10.0);
    }

    #[test]
    fn torus_box_crosses_the_seam() {
        let g = geometry();
        let b = g.box_of_points(&[(185.0, 10.0), (5.0, 12.0)]);
        assert_eq!((b.x, b.w), (185.0, 10.0));
        assert_eq!((b.y, b.h), (10.0, 2.0));
        let whole = g.box_of_points(&[(0.0, 0.0), (95.0, 78.0)]);
        assert_eq!((whole.x, whole.w), (0.0, 95.0));
    }

    #[test]
    fn wrap_rect_lists_the_copies_that_overlap() {
        let g = geometry();
        let copies = g.wrap_rect(MapBox { x: 185.0, y: -3.0, w: 10.0, h: 6.0 });
        assert_eq!(copies.len(), 4);
    }
}
