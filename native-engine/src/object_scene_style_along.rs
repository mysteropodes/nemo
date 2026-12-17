//! #2372 stroke gradient along the path, painted (baseline 1065e9d8 engine-bridge.js buildSceneJson, "Stroke gradient along path").
//! The baseline engine painted one flat colour per stroked item, so a gradient along the stroke became separate straight pieces, each a
//! solid colour at its own arc-length position; this is that rule, drawn by the one paint body (`PreparedItem::draw`) every screen and
//! export path shares:
//! * the drawn path is flattened with 20 samples per segment (motion.js `buildTrimPolyline`, which the baseline reused);
//! * the piece count is `clamp(round(length / 40), 6, 48)`, the pieces are equal arc-length spans of the polyline;
//! * a piece is a two-point straight stroke with the item's width and cap (and its join, which a two-point line never shows; no dash, as
//!   the baseline's piece carried none), coloured from `from` to `to` at the middle of its span (`(i + 0.5) / count`), alpha included;
//! * only the pieces are painted: the baseline returned before pushing the combined item, so the item's own fill is not drawn either;
//! * a path of zero length draws as it would without the gradient (the baseline kept the combined item then).
use vello::kurbo::{Affine, BezPath, ParamCurve, Point, Stroke};
use vello::peniko::Color;
use vello::Scene;

/// `buildTrimPolyline`'s TRIM_SAMPLES_PER_SEG.
const SAMPLES_PER_SEGMENT: u32 = 20;

/// The drawn path as the baseline's polyline: its first point, then 20 samples of every segment.
pub(crate) fn polyline(path: &BezPath) -> Vec<Point> {
    let mut out = Vec::new();
    for segment in path.segments() {
        if out.is_empty() {
            out.push(segment.eval(0.0));
        }
        for step in 1..=SAMPLES_PER_SEGMENT {
            out.push(segment.eval(f64::from(step) / f64::from(SAMPLES_PER_SEGMENT)));
        }
    }
    out
}

/// The pieces of `path`: each span's two ends and the fraction (0..1) its colour is taken at. Empty when the path has no length.
pub(crate) fn pieces(path: &BezPath) -> Vec<(Point, Point, f64)> {
    let poly = polyline(path);
    let mut cumulative = vec![0.0];
    for pair in poly.windows(2) {
        let last = *cumulative.last().unwrap_or(&0.0);
        cumulative.push(last + pair[0].distance(pair[1]));
    }
    let total = *cumulative.last().unwrap_or(&0.0);
    if !(total > 0.0 && total.is_finite()) {
        return Vec::new();
    }
    let count = (total / 40.0).round().clamp(6.0, 48.0) as usize;
    let span = total / count as f64;
    let at = |length: f64| -> Point {
        for i in 1..cumulative.len() {
            if cumulative[i] >= length {
                let piece = cumulative[i] - cumulative[i - 1];
                let t = if piece > 0.0 { (length - cumulative[i - 1]) / piece } else { 0.0 };
                return poly[i - 1].lerp(poly[i], t);
            }
        }
        poly[poly.len() - 1]
    };
    (0..count)
        .map(|i| (at(i as f64 * span), at((i + 1) as f64 * span), (i as f64 + 0.5) / count as f64))
        .collect()
}

/// The straight mix of the two ends at `t`, every channel (alpha included).
pub(crate) fn mix(ends: &[Color; 2], t: f64) -> Color {
    let (a, b) = (ends[0].components, ends[1].components);
    let t = t as f32;
    Color::new([0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * t))
}

/// Paint the pieces of `path` with the item's `stroke`; false (nothing painted) when the path has no length.
pub(crate) fn paint(scene: &mut Scene, transform: Affine, path: &BezPath, stroke: &Stroke, ends: &[Color; 2]) -> bool {
    let pieces = pieces(path);
    if pieces.is_empty() {
        return false;
    }
    let mut plain = stroke.clone();
    plain.dash_pattern.clear();
    plain.dash_offset = 0.0;
    for (from, to, t) in pieces {
        let mut line = BezPath::new();
        line.move_to(from);
        line.line_to(to);
        scene.stroke(&plain, transform, mix(ends, t), None, &line);
    }
    true
}

#[cfg(test)]
#[path = "../tests/object_scene_style_along.rs"]
mod tests;
