//! Drawn geometry of the editable vector family: open or closed cubic paths (G14, #2107, leaf L01-I).
//!
//! `ClosedCubicPath` (render_geometry.rs) admits only closed contours with a positive-area hull, which an open line, a
//! stroke-only line or an unfilled polyline never has, and it is not weakened here. A vector record is instead drawn from a
//! `BezPath` built exactly as the baseline engine builds it (geometry-wasm engine.rs `build_bezpath_from_segments`: a
//! `move_to` the first anchor, one cubic per consecutive pair, the closing cubic and `close_path` only when `closed`), so
//! the same evaluated anchors give the same fill and stroke in the scene, the viewport preview and the export.
//!
//! The scene entry still carries a `ClosedCubicPath` (`ObjectRenderEntry::contour`) and a conservative `envelope`, so every
//! existing reader keeps working:
//! * a CLOSED path whose contour `ClosedCubicPath` admits keeps that real contour (byte-identical to what the closed
//!   fill-only vector of L01-H already drew); its envelope is the contour envelope without a stroke, and the bounds
//!   padded by the stroke reach with one;
//! * every other vector path (open, or closed but hull-less such as a straight stroked line) carries the rectangle of its
//!   control bounds padded by the stroke reach (or the anti-aliasing margin) as its clipping contour. That rectangle is
//!   clipping metadata, never the painted shape: the painted shape is always `VectorShape::path`.
//!
//! Typed refusals, never defaults: an anchor count outside 2..=256 (the codec's and `ClosedCubicPath`'s bound, unchanged),
//! a non-finite coordinate, a path with no extent at all (every anchor and handle at one point), and an envelope the
//! GPU encoding cannot hold (the same checks `ClosedCubicPath` applies, reached through the padded rectangle).
use crate::evaluation::object_vector_kernels::render_vector_stroke::ENVELOPE_MARGIN;
use crate::render_geometry::{ClosedCubicPath, CubicSegment};
use std::collections::HashMap;
use vello::kurbo::{BezPath, PathEl, Point};

/// Scene bound on anchors of one vector path (equal to the codec bound and to `ClosedCubicPath`).
pub(crate) const MAX_ANCHORS: usize = 256;
const IDENTITY: [f64; 6] = [1., 0., 0., 1., 0., 0.];

/// One vector path ready for the scene: what is drawn, and the metadata every scene entry carries.
#[derive(Debug)]
pub(crate) struct VectorShape {
    pub(crate) contour: ClosedCubicPath,
    pub(crate) envelope: [f64; 4],
    pub(crate) path: BezPath,
}

/// geometry-wasm engine.rs `build_bezpath_from_segments`, handles relative to their anchors.
pub(crate) fn build_path(segments: &[CubicSegment], closed: bool) -> BezPath {
    let mut path = BezPath::new();
    let Some(first) = segments.first() else {
        return path;
    };
    path.move_to((first.point[0], first.point[1]));
    let count = segments.len();
    let curves = if closed { count } else { count - 1 };
    for index in 0..curves {
        let from = &segments[index];
        let to = &segments[(index + 1) % count];
        let c1 = (
            from.point[0] + from.handle_out[0],
            from.point[1] + from.handle_out[1],
        );
        let c2 = (to.point[0] + to.handle_in[0], to.point[1] + to.handle_in[1]);
        path.curve_to(c1, c2, (to.point[0], to.point[1]));
    }
    if closed {
        path.close_path();
        return without_slits(path);
    }
    path
}

/// One drawn piece: start, the two controls, end.
type Piece = [Point; 4];

/// Better than base, Cyrill 2026-12-15 ("Je veux que ça fasse mieux"): a closed contour that carries a hole as a
/// zero-width slit (the eraser and boolean results, `merge_hole_into_exterior`) is drawn as its separate loops, so its
/// outline follows the outer edge and every hole edge but is never stroked along the slit. The baseline stroked the
/// slit, a straight line from the outer contour to the hole.
///
/// A slit is two pieces traversed in opposite directions: one piece's start, controls and end are EXACTLY the other's
/// end, controls and start (bitwise `f64` equality, tolerance zero: both traversals are built from the very same stored
/// anchors, which every deterministic transform maps to identical values, while hand-placed anchors never coincide to the
/// last bit). Such a pair cancels in every winding number, so the NonZero fill of the result is the fill of the input.
/// The pairs are removed only when what is left is at least two loops that each end where they start: a slit is a
/// bridge between loops. Open paths are never passed here; a closed back-and-forth spike (one loop left), a closed
/// two-anchor line and any other shape keep the input path unchanged.
pub(crate) fn without_slits(path: BezPath) -> BezPath {
    let Some(pieces) = closed_pieces(&path) else {
        return path;
    };
    let n = pieces.len();
    if n < 4 || !repeats_an_anchor(&pieces) {
        return path;
    }
    let key = |a: Point, b: Point| [a.x.to_bits(), a.y.to_bits(), b.x.to_bits(), b.y.to_bits()];
    let mut open: HashMap<[u64; 4], Vec<usize>> = HashMap::new();
    let mut slit = vec![false; n];
    for (at, piece) in pieces.iter().enumerate() {
        let [p0, c1, c2, p3] = *piece;
        let partner = (p0 != p3)
            .then(|| open.get_mut(&key(p3, p0)))
            .flatten()
            .and_then(|list| {
                let found = list.iter().position(|&i| pieces[i][1] == c2 && pieces[i][2] == c1)?;
                Some(list.swap_remove(found))
            });
        match partner {
            Some(i) => {
                slit[i] = true;
                slit[at] = true;
            }
            None => open.entry(key(p0, p3)).or_default().push(at),
        }
    }
    let Some(first) = (0..n).find(|&i| slit[i] && !slit[(i + 1) % n]) else {
        return path;
    };
    let mut loops: Vec<Vec<Piece>> = Vec::new();
    for step in 1..=n {
        let piece = pieces[(first + step) % n];
        if slit[(first + step) % n] {
            continue;
        }
        match loops.last_mut() {
            Some(chain) if chain.last().map(|last| last[3]) == Some(piece[0]) => chain.push(piece),
            _ => loops.push(vec![piece]),
        }
    }
    if loops.len() < 2 || loops.iter().any(|chain| chain[0][0] != chain[chain.len() - 1][3]) {
        return path;
    }
    let mut out = BezPath::new();
    for chain in &loops {
        out.move_to(chain[0][0]);
        for [_, c1, c2, p3] in chain {
            out.curve_to(*c1, *c2, *p3);
        }
        out.close_path();
    }
    out
}

/// The pieces of a single closed subpath of cubics and lines (what `build_path` writes), or `None` for anything else.
fn closed_pieces(path: &BezPath) -> Option<Vec<Piece>> {
    let elements = path.elements();
    let (PathEl::MoveTo(start), Some(PathEl::ClosePath)) = (*elements.first()?, elements.last()) else {
        return None;
    };
    let mut at = start;
    let mut pieces = Vec::with_capacity(elements.len());
    for element in &elements[1..elements.len() - 1] {
        let piece = match *element {
            PathEl::CurveTo(c1, c2, p) => [at, c1, c2, p],
            PathEl::LineTo(p) => [at, at, p, p],
            _ => return None,
        };
        at = piece[3];
        pieces.push(piece);
    }
    if at != start {
        pieces.push([at, at, start, start]);
    }
    Some(pieces)
}

/// A slit visits each of its two anchors twice: without a repeated piece end there is nothing to remove.
fn repeats_an_anchor(pieces: &[Piece]) -> bool {
    let mut ends: Vec<[u64; 2]> = pieces.iter().map(|p| [p[3].x.to_bits(), p[3].y.to_bits()]).collect();
    ends.sort_unstable();
    ends.windows(2).any(|pair| pair[0] == pair[1])
}

/// Min/max over every anchor and absolute control point.
fn control_bounds(segments: &[CubicSegment]) -> Result<[f64; 4], &'static str> {
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for segment in segments {
        let controls = [
            segment.point,
            [
                segment.point[0] + segment.handle_in[0],
                segment.point[1] + segment.handle_in[1],
            ],
            [
                segment.point[0] + segment.handle_out[0],
                segment.point[1] + segment.handle_out[1],
            ],
        ];
        for point in controls {
            if !point.iter().all(|value| value.is_finite()) {
                return Err("vector anchors and handles must be finite");
            }
            bounds[0] = bounds[0].min(point[0]);
            bounds[1] = bounds[1].min(point[1]);
            bounds[2] = bounds[2].max(point[0]);
            bounds[3] = bounds[3].max(point[1]);
        }
    }
    if bounds[0] == bounds[2] && bounds[1] == bounds[3] {
        return Err("vector path has no extent");
    }
    Ok(bounds)
}

/// The padded control-bounds rectangle as a closed contour (four corners, no handles).
fn bounds_contour(bounds: [f64; 4], reach: f64) -> Result<ClosedCubicPath, &'static str> {
    let [x0, y0, x1, y1] = [
        bounds[0] - reach,
        bounds[1] - reach,
        bounds[2] + reach,
        bounds[3] + reach,
    ];
    let corner = |x: f64, y: f64| CubicSegment {
        point: [x, y],
        handle_in: [0., 0.],
        handle_out: [0., 0.],
    };
    ClosedCubicPath::new(vec![
        corner(x0, y0),
        corner(x1, y0),
        corner(x1, y1),
        corner(x0, y1),
    ])
}

impl VectorShape {
    /// Successfully evaluated empty paint (e.g. a collapsed pressure Trim).
    /// The conservative contour is provenance/culling metadata only; the
    /// explicit empty drawn path is the sole paint/export geometry.
    pub(crate) fn empty_draw() -> Result<Self, &'static str> {
        Ok(Self { contour: bounds_contour([0.,0.,0.,0.],1.)?, envelope:[-1.,-1.,1.,1.], path:BezPath::new() })
    }

    /// `reach` is the stroke reach (`stroke_reach`); `None` means the item has no stroke.
    pub(crate) fn new(
        segments: &[CubicSegment],
        closed: bool,
        reach: Option<f64>,
    ) -> Result<Self, &'static str> {
        if !(2..=MAX_ANCHORS).contains(&segments.len()) {
            return Err("vector path requires 2..=256 anchors in the scene");
        }
        let bounds = control_bounds(segments)?;
        let path = build_path(segments, closed);
        let real = if closed {
            ClosedCubicPath::new(segments.to_vec()).ok()
        } else {
            None
        };
        let (contour, envelope) = match (real, reach) {
            (Some(real), None) => {
                let envelope = real.transformed_envelope(IDENTITY)?;
                (real, envelope)
            }
            (real, reach) => {
                let rect = bounds_contour(bounds, reach.unwrap_or(ENVELOPE_MARGIN))?;
                let envelope = rect.transformed_envelope(IDENTITY)?;
                (real.unwrap_or(rect), envelope)
            }
        };
        Ok(Self {
            contour,
            envelope,
            path,
        })
    }
}

#[cfg(test)]
#[path = "../tests/render_vector_path.rs"]
mod tests;
