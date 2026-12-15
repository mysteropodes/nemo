//! Path values, keyed properties and paint helpers of the native Lottie writer (#2357): `lottieShapeValue`,
//! `lottieCamPoint`/`lottieCamVector`, `lottieHexToRGBA`, `lottieBmCode` and the dab outline
//! (`src/js/export.js` @1065e9d8).
use crate::export_job::native_vector_export::native_vector_export_lottie::{LottieExportError, Shown};
use crate::render_geometry::ClosedCubicPath;
use kurbo::{BezPath, PathEl, Point};
use serde_json::{json, Number, Value};

pub(crate) fn number(value: f64) -> Result<Value, LottieExportError> {
    Number::from_f64(value)
        .map(Value::Number)
        .ok_or(LottieExportError::NonFinite)
}
pub(crate) fn pair(value: [f64; 2]) -> Result<Value, LottieExportError> {
    Ok(Value::Array(vec![number(value[0])?, number(value[1])?]))
}
pub(crate) fn float(value: &Number) -> Result<f64, LottieExportError> {
    value
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or(LottieExportError::NonFinite)
}

/// One subpath as the baseline stores a stroke: anchors, relative handles in and out, and closure.
pub(crate) type Subpath = (Vec<[f64; 2]>, Vec<[f64; 2]>, Vec<[f64; 2]>, bool);

/// The drawn path as stored subpaths (`build_path` writes one cubic subpath; a closed one's closing curve ends on its
/// first point, so that anchor is folded back). Every subpath is kept, as many as the path holds, and a straight or
/// quadratic piece becomes its exact cubic: the baseline keys whatever segments a stroke has and never refuses one.
pub(crate) fn subpaths(path: &BezPath) -> Vec<Subpath> {
    let mut out: Vec<Subpath> = Vec::new();
    let start = |out: &mut Vec<Subpath>, p: Point| out.push((vec![[p.x, p.y]], vec![[0.0; 2]], vec![[0.0; 2]], false));
    let mut open = false;
    for element in path.elements() {
        match *element {
            PathEl::MoveTo(p) => start(&mut out, p),
            // A piece with no current subpath starts one at its own end.
            PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) if !open => start(&mut out, p),
            PathEl::ClosePath => {
                if let Some((v, i, o, closed)) = out.last_mut().filter(|_| open) {
                    // The closing curve's end repeats the first anchor: its handle-in belongs to anchor 0.
                    if v.len() > 1 && v[v.len() - 1] == v[0] {
                        v.pop();
                        o.pop();
                        i[0] = i.pop().unwrap_or([0.0, 0.0]);
                    }
                    *closed = true;
                }
                open = false;
                continue;
            }
            piece => {
                let Some((v, i, o, _)) = out.last_mut() else { continue };
                let last = v.len() - 1;
                let from = Point::new(v[last][0], v[last][1]);
                let (c1, c2, p) = match piece {
                    PathEl::QuadTo(q, p) => (from + (q - from) * (2.0 / 3.0), p + (q - p) * (2.0 / 3.0), p),
                    PathEl::CurveTo(c1, c2, p) => (c1, c2, p),
                    PathEl::LineTo(p) => (from, p, p),
                    _ => continue,
                };
                o[last] = [c1.x - from.x, c1.y - from.y];
                v.push([p.x, p.y]);
                i.push([c2.x - p.x, c2.y - p.y]);
                o.push([0.0, 0.0]);
                continue;
            }
        }
        open = true;
    }
    out
}

/// `lottieShapeValue` for every subpath of the drawn path, through the frame's camera matrix `[a, b, c, d, e, f]` when
/// one is stored (`lottieCamPoint`/`lottieCamVector`). A one-subpath stroke is one value, as before.
pub(crate) fn shape_value(path: &BezPath, camera: Option<[f64; 6]>) -> Result<Vec<Value>, LottieExportError> {
    subpaths(path)
        .into_iter()
        .map(|(v, i, o, closed)| keyed(v, i, o, closed, camera))
        .collect()
}
/// `_r3` (app.js): the baseline stores outline coordinates rounded to three decimals, halves toward +∞.
pub(crate) fn r3(value: f64) -> f64 {
    (value * 1000.0 + 0.5).floor() / 1000.0
}
/// A produced dab as the baseline stores it (`serP`): its own anchors and relative handles through `_r3`. A dab no
/// single closed contour admits (too few or too many anchors) is still the stored dict: its drawn segments, rounded.
pub(crate) fn dab_shape(
    contour: Option<&ClosedCubicPath>,
    path: &BezPath,
    closed: bool,
    camera: Option<[f64; 6]>,
) -> Result<Vec<Value>, LottieExportError> {
    let rounded = |p: [f64; 2]| [r3(p[0]), r3(p[1])];
    let Some(contour) = contour else {
        let round = |list: Vec<[f64; 2]>| list.into_iter().map(rounded).collect::<Vec<_>>();
        return subpaths(path)
            .into_iter()
            .map(|(v, i, o, c)| keyed(round(v), round(i), round(o), c, camera))
            .collect();
    };
    let segments = contour.segments();
    Ok(vec![keyed(
        segments.iter().map(|s| rounded(s.point)).collect(),
        segments.iter().map(|s| rounded(s.handle_in)).collect(),
        segments.iter().map(|s| rounded(s.handle_out)).collect(),
        closed,
        camera,
    )?])
}
/// The keyed shape value through the frame's camera matrix (`lottieCamPoint`/`lottieCamVector`).
pub(crate) fn keyed(
    mut v: Vec<[f64; 2]>,
    mut i: Vec<[f64; 2]>,
    mut o: Vec<[f64; 2]>,
    closed: bool,
    camera: Option<[f64; 6]>,
) -> Result<Value, LottieExportError> {
    if let Some([a, b, c, d, e, f]) = camera {
        let linear = |p: [f64; 2]| [a * p[0] + c * p[1], b * p[0] + d * p[1]];
        v.iter_mut().for_each(|p| {
            *p = {
                let l = linear(*p);
                [l[0] + e, l[1] + f]
            }
        });
        i.iter_mut()
            .chain(o.iter_mut())
            .for_each(|h| *h = linear(*h));
    }
    let list = |values: &[[f64; 2]]| {
        values
            .iter()
            .map(|value| pair(*value))
            .collect::<Result<Vec<_>, _>>()
    };
    Ok(json!({"i": list(&i)?, "o": list(&o)?, "v": list(&v)?, "c": closed}))
}

/// `lottieHexToRGBA(hex, 1)`: the colour's channels with alpha one.
pub(crate) fn rgb(r: &Number, g: &Number, b: &Number) -> Result<Value, LottieExportError> {
    Ok(Value::Array(vec![
        number(float(r)?)?,
        number(float(g)?)?,
        number(float(b)?)?,
        json!(1),
    ]))
}

/// `lottieBmCode`: the blend-mode order lottie-web expects; anything else is Normal.
pub(crate) fn blend_code(mode: Option<&str>) -> u32 {
    const MODES: [&str; 15] = [
        "multiply",
        "screen",
        "overlay",
        "darken",
        "lighten",
        "colorDodge",
        "colorBurn",
        "hardLight",
        "softLight",
        "difference",
        "exclusion",
        "hue",
        "saturation",
        "color",
        "luminosity",
    ];
    mode.and_then(|mode| MODES.iter().position(|known| *known == mode))
        .map_or(0, |at| at as u32 + 1)
}

pub(crate) fn identity_ks() -> Value {
    json!({"o":{"a":0,"k":100},"r":{"a":0,"k":0},"p":{"a":0,"k":[0,0,0]},"a":{"a":0,"k":[0,0,0]},"s":{"a":0,"k":[100,100,100]}})
}

/// One `sh` per subpath of the run's strokes, each keyed on every frame of the run (`lottiePathLayer`); a frame
/// with fewer subpaths than the run's most keys an empty path in that slot. A one-subpath run is one `sh`, as the
/// baseline's.
pub(crate) fn path_items(run: &[&Vec<Value>], start: u32) -> Vec<Value> {
    let count = run.iter().map(|shapes| shapes.len()).max().unwrap_or(0).max(1);
    let empty = json!({"i": [], "o": [], "v": [], "c": false});
    (0..count)
        .map(|k| {
            let keys = run
                .iter()
                .enumerate()
                .map(|(n, shapes)| json!({"t": start + n as u32, "s": [shapes.get(k).unwrap_or(&empty).clone()],
                    "i": {"x":[1],"y":[1]}, "o": {"x":[0],"y":[0]}}))
                .collect::<Vec<_>>();
            json!({"ty":"sh","ks":{"a":1,"k":keys}})
        })
        .collect()
}

/// The dict `applyCombinesToStrokes` writes for one island, from its style source's dict: filled with the source's
/// fill, else with its real stroke's colour; stroked only when the source has both, at the source's width and with
/// no cap or join of its own (butt and miter, `lottiePathLayer`'s defaults), at the source's opacity.
pub(crate) fn combine_result(source: Shown, shape: Vec<Value>, opacity: f64) -> Shown {
    let stroke = match (&source.fill, &source.stroke) {
        (Some(_), Some((colour, width, _, _))) => Some((colour.clone(), *width, 1, 1)),
        _ => None,
    };
    let fill = source.fill.or_else(|| source.stroke.map(|(colour, ..)| colour));
    // An island dict carries no stroke gradient along its path (`applyCombinesToStrokes` builds it member by member).
    Shown {
        shape,
        stroke,
        fill,
        opacity,
        along: None,
    }
}

/// The opacity a vector-text glyph dict holds (`buildGlyphPaths`), which never carries its layer's: the scene
/// contour's opacity with the layer factor (`text_layer_factor`) divided out. On a fully transparent (or unreadable)
/// layer nothing can be divided, so the contour's stage factors alone are written (an inner layer factor of a placed
/// block is not recovered).
pub(crate) fn glyph_opacity(opacity: f64, stage_opacity: f64, host: Option<f64>) -> f64 {
    match host.filter(|host| *host != 0.0 && host.is_finite()) {
        Some(host) => opacity / host,
        None => stage_opacity,
    }
}
