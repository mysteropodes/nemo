//! Shape geometry and paint of the native Rive exporter (#2357 G44): `lottieShapeValue`, `riveColorHex`,
//! `riveBuildPaints`, the placeholder, straight and cubic vertex commands and `riveDetectTranslation`
//! (`src/js/rive-export.js` and `src/js/export.js` @1065e9d8), bit for bit.
use crate::export_job::native_vector_export::native_vector_export_rive::{RiveExportError, Stroke};
use crate::export_job::native_vector_export::native_vector_export_lottie::shapes::{glyph_opacity, subpaths};
use kurbo::BezPath;
use serde_json::{json, Number, Value};

/// A filled shape with no stroke: a v1 fill record, or an island of a combined group.
pub(crate) fn filled(id: &str, (v, i, o, closed): Geometry, fill: [f64; 4], opacity: f64) -> Stroke {
    Stroke {
        id: id.to_string(),
        v,
        i,
        o,
        closed,
        fill: Some(fill),
        stroke: None,
        width: 1.0,
        real: false,
        opacity,
        texture: None,
        pre_texture_opacity: None,
    }
}
pub(crate) type Geometry = (Vec<[f64; 2]>, Vec<[f64; 2]>, Vec<[f64; 2]>, bool);

pub(crate) fn float(n: &Number) -> Result<f64, RiveExportError> {
    n.as_f64()
        .filter(|v| v.is_finite())
        .ok_or(RiveExportError::NonFinite)
}
pub(crate) fn num(v: f64) -> Value {
    Number::from_f64(v).map_or(Value::Null, Value::Number)
}
pub(crate) fn rgba(
    r: &Number,
    g: &Number,
    b: &Number,
    a: &Number,
) -> Result<[f64; 4], RiveExportError> {
    Ok([float(r)?, float(g)?, float(b)?, float(a)?])
}

/// `lottieShapeValue(sd, null)` over the drawn path: anchors with relative handles (an open path's outer handles,
/// which the drawn path does not carry, are zero), one per subpath (the Lottie writer's decoder). A path the baseline
/// would never store as one dict (several subpaths) is several; an empty subpath has nothing to place and is left out.
pub(crate) fn geometry(path: &BezPath) -> Result<Vec<Geometry>, RiveExportError> {
    let parts: Vec<Geometry> = subpaths(path).into_iter().filter(|(v, ..)| !v.is_empty()).collect();
    let finite = |(v, i, o, _): &Geometry| v.iter().chain(i).chain(o).flatten().all(|c| c.is_finite());
    if !parts.iter().all(finite) {
        return Err(RiveExportError::NonFinite);
    }
    Ok(parts)
}

/// One lane per subpath: the first keeps the stroke's id, the next ones take `#path<k>`, each with the same paint.
pub(crate) fn per_subpath(id: &str, parts: Vec<Geometry>, make: impl Fn(String, Geometry) -> Stroke) -> Vec<Stroke> {
    parts
        .into_iter()
        .enumerate()
        .map(|(k, part)| make(if k == 0 { id.to_string() } else { format!("{id}#path{k}") }, part))
        .collect()
}

/// `riveColorHex(hex, opacity)` over the hex the baseline stores: `#AARRGGBB`, the alpha the colour's own when it is
/// translucent (an eight-digit hex), else `Math.round(opacity * 255)` unclamped.
pub(crate) fn color_hex(paint: Option<[f64; 4]>, opacity: f64) -> String {
    let Some([r, g, b, a]) = paint else {
        return "#00000000".to_string();
    };
    let byte = |c: f64| format!("{:02x}", (c.clamp(0.0, 1.0) * 255.0).round() as u32);
    let alpha = if a < 1.0 {
        byte(a)
    } else {
        let n = opacity * 255.0;
        let n = if n < 0.0 {
            (n + 0.5).floor()
        } else {
            n.round()
        };
        let text = if n < 0.0 {
            format!("-{:x}", (-n) as u64)
        } else {
            format!("{:x}", n as u64)
        };
        format!("{text:0>2}")
    };
    format!("#{alpha}{}{}{}", byte(r), byte(g), byte(b)).to_uppercase()
}

/// `riveBuildPaints(sd, hasRealStroke, opacityOverride)`: the stroke first, then the fill.
pub(crate) fn paints(sd: &Stroke, real: bool, opacity: Option<f64>) -> Value {
    let op = opacity.unwrap_or(sd.opacity);
    let mut out = vec![];
    if real {
        let width = if sd.width == 0.0 { 2.0 } else { sd.width };
        out.push(json!({"paintType":"stroke","color":color_hex(sd.stroke, op),"width":num(width)}));
    }
    if sd.fill.is_some() {
        out.push(json!({"paintType":"fill","color":color_hex(sd.fill, op)}));
    }
    Value::Array(out)
}
pub(crate) fn point_command(kind: &str, p: [f64; 2]) -> Value {
    json!({"commandType":kind,"x":num(p[0]),"y":num(p[1])})
}
/// `riveBuildStraightCommands(points, closed)`.
pub(crate) fn straight(points: &[[f64; 2]], closed: bool) -> Value {
    let mut out: Vec<Value> = points
        .iter()
        .enumerate()
        .map(|(k, &p)| point_command(if k == 0 { "moveTo" } else { "lineTo" }, p))
        .collect();
    if closed && !out.is_empty() {
        out.push(json!({"commandType":"close"}));
    }
    Value::Array(out)
}
/// `riveCubicVerticesFromShapeVal`: absolute handles, the closure carried by the path's own flag.
/// `anchors` are the stroke's own or its wobbled ones; the handles are always the stroke's own.
pub(crate) fn cubic_vertices(anchors: &[[f64; 2]], sd: &Stroke) -> Vec<Value> {
    (0..anchors.len())
        .map(|k| {
            let (v, i, o) = (anchors[k], sd.i[k], sd.o[k]);
            json!({"x":num(v[0]),"y":num(v[1]),"type":"cubic","inX":num(v[0] + i[0]),"inY":num(v[1] + i[1]),
                "outX":num(v[0] + o[0]),"outY":num(v[1] + o[1])})
        })
        .collect()
}
/// `riveDetectTranslation`: every anchor moves with anchor 0 within 0.05 on each frame of the run.
pub(crate) fn translation(points: &[&Vec<[f64; 2]>]) -> Option<Vec<[f64; 2]>> {
    let base = points[0];
    let mut deltas = vec![[0.0, 0.0]];
    for pts in &points[1..] {
        if pts.len() != base.len() {
            return None;
        }
        let (dx, dy) = (pts[0][0] - base[0][0], pts[0][1] - base[0][1]);
        if (1..base.len()).any(|k| {
            ((pts[k][0] - base[k][0]) - dx).abs() > 0.05
                || ((pts[k][1] - base[k][1]) - dy).abs() > 0.05
        }) {
            return None;
        }
        deltas.push([dx, dy]);
    }
    Some(deltas)
}

/// `riveNoise(t, seed)`: three summed sines.
fn noise(t: f64, seed: f64) -> f64 {
    let s = seed * 12.9898;
    (t * 1.00 + s).sin() * 0.55
        + (t * 2.13 + s * 1.7).sin() * 0.30
        + (t * 4.71 + s * 2.3).sin() * 0.15
}
/// `riveHashSeed(str)`: djb2 over UTF-16 units in int32, then `(h >>> 0) % 1000 / 37`.
pub(crate) fn hash_seed(text: &str) -> f64 {
    let h = text.encode_utf16().fold(5381i32, |h, c| {
        h.wrapping_shl(5).wrapping_add(h).wrapping_add(i32::from(c))
    });
    f64::from((h as u32) % 1000) / 37.0
}
/// `riveBrushWobbleParams(preset, strokeWidth)`: amplitude in pixels and cycles per stroke.
pub(crate) fn wobble_params(
    nib: Option<f64>,
    scatter: Option<f64>,
    spacing: Option<f64>,
    width: f64,
) -> (f64, f64) {
    let truthy =
        |v: Option<f64>, fallback: f64| v.filter(|n| *n != 0.0 && !n.is_nan()).unwrap_or(fallback);
    let w = truthy(Some(width), 3.0);
    let nib = truthy(nib, 1.0);
    let amp = w * nib * truthy(scatter, 0.0) * 0.9;
    let spacing = truthy(spacing, 0.4).max(0.05);
    (amp, (100.0 / (w * nib * spacing * 2.0)).max(1.5).min(30.0))
}
/// `riveApplyWobble(v, ampPx, freqPer100, seed, closed)`: each anchor pushed along its neighbours' normal.
pub(crate) fn apply_wobble(
    v: &[[f64; 2]],
    amp: f64,
    freq: f64,
    seed: f64,
    closed: bool,
) -> Vec<[f64; 2]> {
    let n = v.len();
    if n < 2 || amp <= 0.0 {
        return v.to_vec();
    }
    (0..n)
        .map(|k| {
            let prev = v[if k > 0 {
                k - 1
            } else if closed {
                n - 1
            } else {
                k
            }];
            let next = v[if k < n - 1 {
                k + 1
            } else if closed {
                0
            } else {
                k
            }];
            let (dx, dy) = (next[0] - prev[0], next[1] - prev[1]);
            let len = (dx * dx + dy * dy).sqrt();
            let len = if len == 0.0 || len.is_nan() { 1.0 } else { len };
            let (nx, ny) = (-dy / len, dx / len);
            let phase = (k as f64 / ((n - 1).max(1)) as f64) * freq * 2.0 * std::f64::consts::PI;
            let w = noise(phase, seed) * amp;
            [v[k][0] + nx * w, v[k][1] + ny * w]
        })
        .collect()
}

/// A text block as the baseline's vector-text glyph dicts (`buildGlyphPaths`): each painted contour a closed
/// path filled with the block colour, no stroke, at its own opacity, in painted order, on the lane of its glyph
/// key. `sd.opacity !== 0` drops a glyph an animator hides. The dict never holds its layer's opacity: `host` is divided
/// out, and a fully transparent host layer writes the glyph's stage opacity (the Lottie writer's `glyph_opacity`).
pub(crate) fn text_strokes(
    text: &crate::object_render_scene::text_scene::TextSource,
    host: Option<f64>,
) -> Result<Vec<Stroke>, RiveExportError> {
    let [r, g, b, a] = crate::object_render_scene::object_scene_producer_text::fill_rgba(text.item.color(), 1.0)
        .map_err(|_| RiveExportError::Unsupported {
            source_object_index: text.source_index,
            reason: "text colour has no Rive representation",
        })?;
    let fill = [r, g, b, a].map(|c| f64::from(c) / 255.0);
    let mut strokes = Vec::new();
    for (contour, _) in text.item.painted() {
        let opacity = glyph_opacity(contour.opacity, contour.stage_opacity, host);
        if opacity == 0.0 {
            continue;
        }
        let parts = geometry(contour.contour.path())?;
        strokes.extend(per_subpath(&contour.key, parts, |id, part| filled(&id, part, fill, opacity)));
    }
    Ok(strokes)
}

/// The dict `applyCombinesToStrokes` writes for one island from its style source's dict (as the Lottie writer reads
/// it): filled with the source's fill, else with its real stroke's colour; stroked only when the source has both.
pub(crate) fn combine_result(source: Stroke, id: String, (v, i, o, closed): Geometry, opacity: f64) -> Stroke {
    let stroke = source.fill.and(source.stroke).filter(|_| source.real);
    let fill = source.fill.or(source.stroke.filter(|_| source.real));
    Stroke {
        id,
        v,
        i,
        o,
        closed,
        fill,
        stroke,
        width: source.width,
        real: stroke.is_some(),
        opacity,
        texture: None,
        pre_texture_opacity: None,
    }
}

/// The anchor polygon's area (shoelace), the measure that tells the outer loop of a holed path from its holes.
fn area((v, ..): &Geometry) -> f64 {
    let n = v.len();
    (0..n).map(|k| v[k][0] * v[(k + 1) % n][1] - v[(k + 1) % n][0] * v[k][1]).sum::<f64>().abs() / 2.0
}

/// A drawn path that `without_slits` (render_vector_path.rs) split into closed loops, folded back into the one slit
/// ring it came from: every hole joins the largest loop at both loops' first anchors (the slit the stored contour has),
/// so a Rive fill, which has no notion of a hole across separate shapes, keeps the hole. One loop is returned as it is.
pub(crate) fn rejoin(mut parts: Vec<Geometry>) -> Vec<Geometry> {
    if parts.len() < 2 || !parts.iter().all(|part| part.3) {
        return parts;
    }
    let host = (0..parts.len()).max_by(|&a, &b| area(&parts[a]).total_cmp(&area(&parts[b]))).unwrap_or(0);
    let (hv, hi, ho, _) = parts.swap_remove(host);
    let zero = [0.0, 0.0];
    let (mut v, mut i, mut o) = (vec![hv[0]], vec![hi[0]], vec![zero]);
    let last = parts.len() - 1;
    for (k, (pv, pi, po, _)) in parts.into_iter().enumerate() {
        v.extend(pv.iter().copied().chain([pv[0], hv[0]]));
        i.push(zero);
        i.extend(pi[1..].iter().copied().chain([pi[0], zero]));
        o.extend(po.iter().copied().chain([zero, if k == last { ho[0] } else { zero }]));
    }
    v.extend_from_slice(&hv[1..]);
    i.extend_from_slice(&hi[1..]);
    o.extend_from_slice(&ho[1..]);
    vec![(v, i, o, true)]
}

/// Better than base, Cyrill 2026-12-15: the lanes of one holed stroke (several closed loops from `without_slits`) are
/// one fill lane over the rejoined slit ring, with no stroke, then one stroke-only lane per loop, so the outline follows
/// the outer edge and every hole without the slit. Lanes of a one-loop stroke are returned as they are.
pub(crate) fn holed(lanes: Vec<Stroke>) -> Vec<Stroke> {
    if lanes.len() < 2 || !lanes.iter().all(|lane| lane.closed) {
        return lanes;
    }
    let first = lanes[0].clone();
    let loops: Vec<Geometry> = lanes.into_iter().map(|l| (l.v, l.i, l.o, l.closed)).collect();
    let mut out = Vec::with_capacity(loops.len() + 1);
    let outlined = first.real && first.stroke.is_some();
    // A record with neither fill nor outline keeps the baseline's single (invisible) lane rather than none.
    if first.fill.is_some() || !outlined {
        let (v, i, o, closed) = rejoin(loops.clone()).swap_remove(0);
        let lane = Stroke { v, i, o, closed, ..first.clone() };
        out.push(if first.fill.is_some() { Stroke { stroke: None, real: false, ..lane } } else { lane });
    }
    if outlined {
        let offset = out.len();
        for (k, (v, i, o, closed)) in loops.into_iter().enumerate() {
            let id = if offset + k == 0 { first.id.clone() } else { format!("{}#path{}", first.id, offset + k) };
            out.push(Stroke { id, v, i, o, closed, fill: None, ..first.clone() });
        }
    }
    out
}
