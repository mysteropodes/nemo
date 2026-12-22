//! The geometry an eraser bite subtracts from (`eraseAtPoint` of `src/js/tools.js` @1065e9d8, B-eraser-tool): the
//! flattened ring of a curved closed record and the stroked outline of an open one. Boolean Unite/Subtract/Exclude
//! keep refusing curved and stroke-only operands; the eraser alone needs them, because a drawn pressure ribbon is a
//! smoothed outline (non-zero handles) and a Line / Pen stroke is open.
//!
//! The baseline flattened a Paper.js curve (WASM `bezpath_to_polygon_in`: flatten tolerance 0.25) and expanded an open
//! stroke with `eraseExpandStrokeToFill` (WASM: `kurbo::stroke`, tolerance 0.1). The same kurbo calls are made here, so
//! the bitten silhouette is the polygon the baseline subtracted from. An open path with a fill is the union of its fill
//! (closed by the straight implicit segment) and its stroke, as `fillGeom.unite(strokeGeom)` was. A path that crosses
//! itself keeps its ink where it does, as it is drawn: the baseline provider emptied those places at the first bite, or
//! fell back on Paper.js, which kept them.
use crate::object_document::object_group_kernels::object_boolean_ops::plan::number_of;
use crate::object_document::object_group_kernels::object_boolean_ops::stack::OutlineSpec;
use crate::object_document::object_group_kernels::object_boolean_ops::{
    fold_multi, multi_area, painted_area, BoolOp, MultiPolygon, OpsError, Point,
};
use crate::object_document::object_group_kernels::object_boolean_topology::Polygon;
use crate::object_document::ObjectRecord;
use kurbo::{flatten, stroke, BezPath, Cap, Join, PathEl, Point as KPoint, Stroke, StrokeOpts};

/// `flatten` tolerance of the baseline's polygon conversion.
const FLATTEN_TOLERANCE: f64 = 0.25;
/// `stroke` tolerance of the baseline's stroke expansion.
const STROKE_TOLERANCE: f64 = 0.1;
/// Mean width under which a piece is a rounding leftover: half the thinnest line a stroke expands to.
const SLIVER_WIDTH: f64 = 0.05;
/// Squared distance under which two consecutive vertices are one (the baseline's `DEDUP_EPS_SQ`).
const DEDUP_EPS_SQ: f64 = 1e-6;

/// Left, top, right, bottom.
pub(super) fn extent(points: &[Point]) -> [f64; 4] {
    let mut out = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for p in points {
        out[0] = out[0].min(p[0]);
        out[1] = out[1].min(p[1]);
        out[2] = out[2].max(p[0]);
        out[3] = out[3].max(p[1]);
    }
    out
}

/// The two boxes share no point (touching boxes are not apart).
fn boxes_apart(a: &[Point], b: &[Point]) -> bool {
    let (a, b) = (extent(a), extent(b));
    a[2] < b[0] || b[2] < a[0] || a[3] < b[1] || b[3] < a[1]
}

/// The closed ring's edges, the closing one included.
fn edges(ring: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]))
}

/// Twice the signed area of a, b, c: which side of a-b the point c is on.
fn side(a: Point, b: Point, c: Point) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Non-zero winding, the fill rule of a drawn path.
fn inside(ring: &[Point], p: Point) -> bool {
    let winding: i32 = edges(ring)
        .map(|(a, b)| match (a[1] <= p[1], b[1] <= p[1]) {
            (true, false) if side(a, b, p) > 0.0 => 1,
            (false, true) if side(a, b, p) < 0.0 => -1,
            _ => 0,
        })
        .sum();
    winding != 0
}

/// The segments share a point, ends included.
fn cross((a, b): (Point, Point), (c, d): (Point, Point)) -> bool {
    !boxes_apart(&[a, b], &[c, d])
        && side(a, b, c) * side(a, b, d) <= 0.0
        && side(c, d, a) * side(c, d, b) <= 0.0
}

/// The footprint meets the ring, a line folded back on itself included: one holds the other, or their outlines cross.
pub(super) fn meets(ring: &[Point], footprint: &[Point]) -> bool {
    let (Some(&first), Some(&corner)) = (ring.first(), footprint.first()) else {
        return false;
    };
    !boxes_apart(ring, footprint)
        && (inside(footprint, first)
            || inside(ring, corner)
            || edges(ring).any(|edge| edges(footprint).any(|other| cross(edge, other))))
}

fn anchors(record: &ObjectRecord) -> Vec<([f64; 2], [f64; 2], [f64; 2])> {
    record
        .geometry
        .segments
        .iter()
        .map(|s| {
            (
                [number_of(&s.point.x), number_of(&s.point.y)],
                [number_of(&s.handle_in.x), number_of(&s.handle_in.y)],
                [number_of(&s.handle_out.x), number_of(&s.handle_out.y)],
            )
        })
        .collect()
}

/// A record's centre path as cubics (handles are relative to their anchor); `closed` adds the closing curve.
fn bez(record: &ObjectRecord, closed: bool) -> BezPath {
    let a = anchors(record);
    let mut path = BezPath::new();
    if a.is_empty() {
        return path;
    }
    path.move_to(KPoint::new(a[0].0[0], a[0].0[1]));
    let joint = |from: usize, to: usize, path: &mut BezPath| {
        let (p, _, out) = a[from];
        let (q, inn, _) = a[to];
        path.curve_to(
            KPoint::new(p[0] + out[0], p[1] + out[1]),
            KPoint::new(q[0] + inn[0], q[1] + inn[1]),
            KPoint::new(q[0], q[1]),
        );
    };
    for i in 1..a.len() {
        joint(i - 1, i, &mut path);
    }
    if closed && a.len() > 1 {
        joint(a.len() - 1, 0, &mut path);
        path.close_path();
    }
    path
}

fn straight(record: &ObjectRecord) -> bool {
    record.geometry.segments.iter().all(|s| {
        [&s.handle_in, &s.handle_out]
            .iter()
            .all(|h| h.x.as_f64() == Some(0.0) && h.y.as_f64() == Some(0.0))
    })
}

/// The pieces of a bite without the slivers that two nearly coinciding turns of one line leave between them: they paint
/// nothing, but would carry the target's outline. A target that is itself that thin keeps its pieces.
pub(super) fn without_slivers(pieces: MultiPolygon) -> MultiPolygon {
    let sliver = |piece: &Polygon| {
        let around: f64 = edges(&piece.exterior)
            .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]))
            .sum();
        2.0 * multi_area(std::slice::from_ref(piece)) < SLIVER_WIDTH * around
    };
    if pieces.iter().all(sliver) {
        return pieces;
    }
    pieces.into_iter().filter(|piece| !sliver(piece)).collect()
}

/// The flattened contours of a path (one per sub-path), consecutive duplicates and a closing repeat dropped.
fn contours(path: &BezPath) -> Vec<Vec<Point>> {
    let mut out: Vec<Vec<Point>> = Vec::new();
    flatten(path.elements().iter().copied(), FLATTEN_TOLERANCE, |el| match el {
        PathEl::MoveTo(p) => out.push(vec![[p.x, p.y]]),
        PathEl::LineTo(p) => {
            if let Some(ring) = out.last_mut() {
                let at = [p.x, p.y];
                let dup = ring.last().is_some_and(|last| {
                    let (dx, dy) = (last[0] - at[0], last[1] - at[1]);
                    dx * dx + dy * dy < DEDUP_EPS_SQ
                });
                if !dup {
                    ring.push(at);
                }
            }
        }
        _ => {}
    });
    for ring in &mut out {
        if ring.len() > 1 {
            let (a, b) = (ring[0], ring[ring.len() - 1]);
            if (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) < DEDUP_EPS_SQ {
                ring.pop();
            }
        }
    }
    out.retain(|ring| ring.len() >= 3);
    out
}

/// The ring of a closed record: its own points when straight (exactly what the record stores), the flattened curve
/// otherwise. Fewer than three points is a leftover with no area.
pub(super) fn closed_ring(record: &ObjectRecord) -> Vec<Point> {
    if straight(record) {
        anchors(record).iter().map(|a| a.0).collect()
    } else {
        contours(&bez(record, true))
            .into_iter()
            .next()
            .unwrap_or_else(|| anchors(record).iter().map(|a| a.0).collect())
    }
}

fn cap_of(name: &str) -> Cap {
    match name {
        "round" => Cap::Round,
        "square" => Cap::Square,
        _ => Cap::Butt,
    }
}

fn join_of(name: &str) -> Join {
    match name {
        "round" => Join::Round,
        "bevel" => Join::Bevel,
        _ => Join::Miter,
    }
}

/// The parts an open record paints, each as its contours: its fill, and its stroke expanded to a fill. None: nothing
/// paints (the bite leaves it alone).
pub(super) fn open_parts(
    record: &ObjectRecord,
    outline: Option<&OutlineSpec>,
    filled: bool,
) -> Vec<Vec<Vec<Point>>> {
    let mut parts = Vec::new();
    if filled {
        parts.push(contours(&bez(record, true)));
    }
    if let Some(spec) = outline {
        let style = Stroke::new(number_of(&spec.width).max(0.1))
            .with_caps(cap_of(&spec.cap))
            .with_join(join_of(&spec.join));
        let expanded = stroke(
            bez(record, false).elements().iter().copied(),
            &style,
            &StrokeOpts::default(),
            STROKE_TOLERANCE,
        );
        parts.push(contours(&expanded));
    }
    parts.retain(|part| !part.is_empty());
    parts
}

/// What the parts paint together, a place covered twice included once.
pub(super) fn painted(parts: &[Vec<Vec<Point>>]) -> Result<MultiPolygon, OpsError> {
    let mut areas = Vec::with_capacity(parts.len());
    for part in parts {
        areas.push(painted_area(part)?);
    }
    areas.retain(|area| !area.is_empty());
    match areas.len() {
        0 => Ok(Vec::new()),
        1 => Ok(areas.remove(0)),
        _ => fold_multi(BoolOp::Unite, &areas),
    }
}
