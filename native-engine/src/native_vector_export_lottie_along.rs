//! #2372 stroke gradient along the path in the Lottie writer: `lottieGradientAlongPathShapes` and the branch of
//! `lottiePathLayer` that takes it (src/js/export.js @1065e9d8). Lottie has no gradient that follows a stroke's own length,
//! so the baseline wrote the same pieces its live render drew (`along::pieces`: 20 samples per segment, `clamp(round(length /
//! 40), 6, 48)` equal arc-length spans), one shape group per piece, each a two-point open path stroked with the straight mix of
//! the two ends' red, green and blue at the middle of its span (alpha 1), the stroke opacity, `strokeWidth || 2`, the cap and a
//! round join (`lj` 2). It is the run's FIRST frame only, a static layer over the whole run (the baseline's stated v1 limit: an
//! animated path exports frozen at its start pose), with no fill, no camera and no trim, exactly as the baseline wrote it.
use crate::export_job::native_vector_export::native_vector_export_lottie::shapes::{identity_ks, number, pair};
use crate::export_job::native_vector_export::native_vector_export_lottie::LottieExportError;
use crate::object_render_scene::object_scene_style_emit::along::pieces;
use kurbo::BezPath;
use serde_json::{json, Value};

/// The piece groups of one drawn path, or `None` when the path has no length (the baseline then wrote the ordinary layer).
pub(crate) fn groups(
    path: &BezPath,
    ends: [[f64; 3]; 2],
    width: f64,
    cap: u32,
    opacity: f64,
) -> Result<Option<Vec<Value>>, LottieExportError> {
    let spans = pieces(path);
    if spans.is_empty() {
        return Ok(None);
    }
    let width = if width == 0.0 { json!(2) } else { number(width)? };
    let opacity = number(opacity * 100.0)?;
    let mut out = Vec::with_capacity(spans.len());
    for (a, b, t) in spans {
        let channel = |i: usize| number(ends[0][i] + (ends[1][i] - ends[0][i]) * t);
        let colour = json!([channel(0)?, channel(1)?, channel(2)?, 1]);
        let line = json!({"i":[[0,0],[0,0]],"o":[[0,0],[0,0]],"v":[pair([a.x, a.y])?, pair([b.x, b.y])?],"c":false});
        out.push(json!({"ty":"gr","it":[
            {"ty":"sh","ks":{"a":0,"k":line}},
            {"ty":"st","c":{"a":0,"k":colour},"o":{"a":0,"k":opacity},"w":{"a":0,"k":width},"lc":cap,"lj":2},
            {"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"k":100}}
        ]}));
    }
    Ok(Some(out))
}

/// The static layer `lottiePathLayer` returns for a run whose first stroke carries the gradient.
pub(crate) fn layer(name: String, groups: &[Value], start: u32, frames: u32, bm: u32) -> Value {
    json!({"ddd":0,"ty":4,"nm":name,"sr":1,"ks":identity_ks(),"ao":0,"shapes":groups,"ip":start,"op":start + frames,"st":0,"bm":bm})
}

#[cfg(test)]
#[path = "../tests/native_vector_export_lottie_along.rs"]
mod tests;
