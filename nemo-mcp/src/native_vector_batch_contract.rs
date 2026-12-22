//! `object.vector.batch` (#2361, #2362): ordered create, replace and delete steps on the layers of ONE context (the scene root, or since #2256 a declared component) (one or, since #2372, several: a
//! Select spanning layers is one batch; only a `trimEnds` batch is one layer), applied by the
//! native owner as one revision and one undo entry. Shapes are the single commands' own; the receipt lists one stroke id
//! per step, in order: an owner-allocated id for a create, the step's named target for a replace or delete. A `copy` step
//! (multiframe stamps) is an earlier create's record again on another frame: a create in every respect but its size. A
//! `reshape` (new geometry for a named stroke) or `clone` (a new stroke from a named one, on `frame`) keeps the native
//! style, so a client that reads presented geometry only (the Labs knife) can cut. A `reshape` with a `center` instead of
//! geometry rebuilds a pressure ribbon on that centreline (sculpt). A `reshape` with a `matrix` (six numbers, the record's
//! own space, #2372 Select) maps the record by that affine and brings what belongs to it: a ribbon's rebuilt outline and
//! linked fill, a texture anchor's copies, a gradient's end points and a dynamic shape's box; its receipt id is still the
//! one named record. The named target may also be a stored raster image or text block (its own frame: an image's centre, size and
//! rotation, a text block's anchor and size), so one gesture over a mixed selection is one batch. A `restyle` (#2372, `style` of
//! optional `fill` and `stroke` hex colours, a positive `width` and an `opacity` in 0..1, at least one) restyles a named record
//! or item; its receipt id is the named target. An `order` (#2372, `placement` `front` or `back`, optional `frame`) moves a named record or item to
//! that end of its layer's stack with its linked fill or texture dabs; its receipt id is the named target too. A batch is atomic: any step the engine refuses refuses it whole. Only a request that
//! sets the boolean `skipUnavailable` restyles what it can; the receipt then adds `skippedSteps` (1 to one less than the steps) and
//! still lists one id per step.
use super::shapes::{anchor, geometry, gradient, record_shape};
use super::{target, trim_clip};
use crate::native_contract::exact;
use serde_json::Value;

use crate::wire::native_clipboard_transport::MAX_SELECTION as MAX_OPS;
/// The most layers one palette recolour names.
const MAX_LAYERS: usize = 64;

/// One step's addressed target, when the step is one of the three admitted shapes.
fn step(op: &Value) -> Option<&Value> {
    match op["op"].as_str()? {
        "create" => (exact(op, &["op", "record"], &["placement", "keyframe"]).is_some()
            && record_shape(&op["record"], true)
            && op.get("placement").is_none_or(|p| p == "front" || p == "behind")
            && op.get("keyframe").is_none_or(|k| k == "copy"))
        .then(|| &op["record"]["target"]),
        "replace" => (exact(op, &["op", "record"], &[]).is_some()
            && record_shape(&op["record"], false)
            && op["record"]["target"]["frameScope"]["kind"] == "authored")
        .then(|| &op["record"]["target"]),
        "delete" => (exact(op, &["op", "stableTarget"], &[]).is_some() && target(&op["stableTarget"], false))
            .then(|| &op["stableTarget"]),
        "reshape" => (exact(op, &["op", "stableTarget"], &["geometry", "center", "matrix", "frame"]).is_some()
            && target(&op["stableTarget"], false)
            && [op.get("geometry"), op.get("center"), op.get("matrix")].iter().filter(|m| m.is_some()).count() == 1
            && op.get("matrix").is_none_or(|m| m.as_array().is_some_and(|a| a.len() == 6 && a.iter().all(|v| v.as_f64().is_some_and(f64::is_finite))))
            && op.get("geometry").is_none_or(geometry)
            && op.get("center").is_none_or(|c| c.as_array().is_some_and(|a| (2..=256).contains(&a.len()) && a.iter().all(anchor)))
            && op.get("frame").is_none_or(|f| f.as_u64().is_some_and(|f| u32::try_from(f).is_ok())))
        .then(|| &op["stableTarget"]),
        "restyle" => (exact(op, &["op", "stableTarget", "style"], &["frame"]).is_some()
            && target(&op["stableTarget"], false)
            && style(&op["style"])
            && op.get("frame").is_none_or(|f| f.as_u64().is_some_and(|f| u32::try_from(f).is_ok())))
        .then(|| &op["stableTarget"]),
        // An order (#2372 Bring to front / Send to back) puts one record or item at the `front` or the `back` of its layer's stack in the cell
        // `frame` names (default: its own); a ribbon takes its linked fill and a texture anchor its dabs.
        "order" => (exact(op, &["op", "stableTarget", "placement"], &["frame"]).is_some()
            && target(&op["stableTarget"], false)
            && (op["placement"] == "front" || op["placement"] == "back")
            && op.get("frame").is_none_or(|f| f.as_u64().is_some_and(|f| u32::try_from(f).is_ok())))
        .then(|| &op["stableTarget"]),
        // A clone takes new geometry (the knife's plain pieces) or, without it, copies any stroke shifted by `offset`
        // (a pose stamp), never both.
        "clone" => (exact(op, &["op", "stableTarget", "frame"], &["geometry", "offset", "placement", "keyframe"]).is_some()
            && target(&op["stableTarget"], false)
            && !(op.get("geometry").is_some() && op.get("offset").is_some())
            && op.get("geometry").is_none_or(geometry)
            && op.get("offset").is_none_or(|o| {
                o.as_array().is_some_and(|a| a.len() == 2 && a.iter().all(|v| v.as_f64().is_some_and(f64::is_finite)))
            })
            && op["frame"].as_u64().is_some_and(|f| u32::try_from(f).is_ok())
            && op.get("placement").is_none_or(|p| p == "front" || p == "behind")
            && op.get("keyframe").is_none_or(|k| k == "copy"))
        .then(|| &op["stableTarget"]),
        _ => None,
    }
}

/// `#rrggbb` or `#rrggbbaa`.
fn hex(v: &Value) -> bool {
    v.as_str().and_then(|s| s.strip_prefix('#')).is_some_and(|d| [6, 8].contains(&d.len()) && d.bytes().all(|b| b.is_ascii_hexdigit()))
}
/// A restyle's members: at least one of a hex `fill` / `stroke`, a `width` in (0, 10000], an `opacity` in [0, 1] (#2372) and the
/// SEL-STYLE2 members: the `fillEnabled` / `strokeEnabled` switches (turning one on names its colour), `cap`, `join`, a `miter` in
/// [1, 1000], a `dashOffset`, a `paintOrder`, a `strokeStyle`, a `brushPreset` key and a `maskFeather` in [0, 500]; a preset or a feather
/// stands alone. `maskMode` (add, subtract, intersect) and `unmask` (only `true`) are mask edits of their own and stand alone too, and so is
/// `fillGradient` (#2372): a stored two-stop gradient whose stop colours are `#rrggbb[aa]`, or `null` for the flat fill.
/// #2372: a stroke gradient along the path, `{from, to}`, each a `#rgb`, `#rrggbb` or `#rrggbbaa` colour (the baseline's `cssColorToRgba`);
/// a restyle member and a stored record extension alike.
pub(crate) fn along(value: &Value) -> bool {
    let colour = |c: &Value| {
        c.as_str()
            .and_then(|c| c.strip_prefix('#'))
            .is_some_and(|d| [3, 6, 8].contains(&d.len()) && d.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    exact(value, &["from", "to"], &[]).is_some() && colour(&value["from"]) && colour(&value["to"])
}

fn style(v: &Value) -> bool {
    let one_of = |k: &str, set: &[&str]| v.get(k).is_none_or(|s| s.as_str().is_some_and(|s| set.contains(&s)));
    let range = |k: &str, lo: f64, hi: f64| v.get(k).is_none_or(|n| n.as_f64().is_some_and(|n| (lo..=hi).contains(&n)));
    let flag = |k: &str| v.get(k).is_none_or(Value::is_boolean);
    // `strokeGradientAlongPath` (#2372): `{from, to}` or `null` to remove it, an edit of its own.
    let alone = ["brushPreset", "maskFeather", "maskMode", "unmask", "fillGradient", "strokeGradientAlongPath"]
        .iter()
        .filter(|k| v.get(**k).is_some())
        .count();
    // The Select pivot (#2372): `xformAnchorKey` and/or `xformAnchorCustom` (null clears), an edit of its own that combines with no other member.
    let pivot = ["xformAnchorKey", "xformAnchorCustom"].iter().filter(|k| v.get(**k).is_some()).count();
    exact(v, &[], &["fill", "stroke", "width", "opacity", "fillEnabled", "strokeEnabled", "cap", "join", "miter", "dashOffset", "paintOrder", "strokeStyle", "brushPreset", "maskFeather", "maskMode", "unmask", "fillGradient", "xformAnchorKey", "xformAnchorCustom",
        "strokeGradientAlongPath"]).is_some_and(|o| !o.is_empty() && (alone == 0 || o.len() == 1) && (pivot == 0 || pivot == o.len()))
        && v.get("fill").is_none_or(hex)
        && v.get("stroke").is_none_or(hex)
        && v.get("width").is_none_or(|w| w.as_f64().is_some_and(|w| w > 0.0 && w <= 10_000.0))
        && v.get("opacity").is_none_or(|o| o.as_f64().is_some_and(|o| (0.0..=1.0).contains(&o)))
        && flag("fillEnabled")
        && flag("strokeEnabled")
        && (v["fillEnabled"] != true || v.get("fill").is_some())
        && (v["strokeEnabled"] != true || v.get("stroke").is_some())
        && one_of("cap", &["butt", "round", "square"])
        && one_of("join", &["miter", "round", "bevel"])
        && range("miter", 1.0, 1000.0)
        && range("dashOffset", -1.0e6, 1.0e6)
        && one_of("paintOrder", &["fillFirst", "strokeFirst"])
        && one_of("strokeStyle", &["solid", "dashed", "dotted"])
        && v.get("brushPreset").is_none_or(|k| k.as_str().is_some_and(|k| !k.is_empty() && k.len() <= 96 && !k.chars().any(char::is_control)))
        && range("maskFeather", 0.0, 500.0)
        && one_of("maskMode", &["add", "subtract", "intersect"])
        && v.get("unmask").is_none_or(|u| u == true)
        && v.get("xformAnchorKey").is_none_or(|k| k.is_null() || k.as_str().is_some_and(|k| ["tl", "tc", "tr", "ml", "mc", "mr", "bl", "bc", "br"].contains(&k)))
        && v.get("xformAnchorCustom").is_none_or(|p| p.is_null() || p.as_array().is_some_and(|p| p.len() == 2 && p.iter().all(|n| n.as_f64().is_some_and(|n| n.is_finite() && n.abs() <= 1.0e7))))
        && v.get("strokeGradientAlongPath").is_none_or(|a| a.is_null() || along(a))
        && v.get("fillGradient").is_none_or(|g| g.is_null() || (gradient(g) && g["stops"].as_array().is_some_and(|s| s.iter().all(|s| s["color"].as_str().is_some_and(|c| [7, 9].contains(&c.len()))))))
}

/// Every step's addressed target; a copy addresses its source's layer and must name an earlier create or copy.
fn targets(ops: &[Value]) -> Option<Vec<&Value>> {
    let mut out: Vec<&Value> = Vec::with_capacity(ops.len());
    for (at, op) in ops.iter().enumerate() {
        if op["op"] != "copy" {
            out.push(step(op)?);
            continue;
        }
        let from = op["fromStep"].as_u64().and_then(|n| usize::try_from(n).ok()).filter(|&n| n < at)?;
        let creates = |o: &Value| o["op"] == "create" || o["op"] == "copy";
        (exact(op, &["op", "fromStep", "frame"], &["placement", "keyframe"]).is_some()
            && creates(&ops[from])
            && op["frame"].as_u64().is_some_and(|f| u32::try_from(f).is_ok())
            && op.get("placement").is_none_or(|p| p == "front" || p == "behind")
            && op.get("keyframe").is_none_or(|k| k == "copy"))
        .then_some(())?;
        out.push(out[from]);
    }
    Some(out)
}

pub(super) fn request(payload: &Value) -> bool {
    exact(payload, &["command", "ops"], &["keyframe", "trimEnds", "trimClip", "skipUnavailable", "owner", "ownerRule"]).is_some()
        && trim_clip(payload)
        // #2371 slice 2: the current profile and how the written records take it ('stamp' or 'reclaim'), both or neither.
        && payload.get("owner").is_some() == payload.get("ownerRule").is_some()
        && payload.get("owner").is_none_or(super::review_owner)
        && payload.get("ownerRule").is_none_or(|r| r == "stamp" || r == "reclaim")
        && payload.get("keyframe").is_none_or(|k| k == "copy")
        && payload.get("skipUnavailable").is_none_or(Value::is_boolean)
        // A batch trims only when every step creates: the drawn stroke, its copies and its multi-frame stamps.
        && payload.get("trimEnds").is_none_or(|t| {
            t.as_f64().is_some_and(|v| v.is_finite() && v > 0.)
                && payload["ops"].as_array().is_some_and(|ops| ops.iter().all(|op| op["op"] == "create" || op["op"] == "copy"))
        })
        && payload["ops"].as_array().is_some_and(|ops| {
            let targets = targets(ops);
            (1..=MAX_OPS).contains(&ops.len())
                && targets.is_some_and(|targets| {
                    targets.iter().all(|t| t["contextId"] == targets[0]["contextId"])
                        && (payload.get("trimEnds").is_none() || targets.iter().all(|t| t["layerUid"] == targets[0]["layerUid"]))
                })
        })
}

pub(super) fn result(payload: &Value, value: &Value) -> bool {
    let (Some(ops), Some(ids)) = (payload["ops"].as_array(), value["strokeIds"].as_array()) else {
        return false;
    };
    exact(value, &["applied", "historyEntriesAdded", "operation", "strokeId", "strokeIds"], &["skippedSteps"]).is_some()
        // Skipped steps are reported only to a request that opted in, and never all of them (an all-skipped batch is refused).
        && value.get("skippedSteps").is_none_or(|n| {
            payload["skipUnavailable"] == true && n.as_u64().is_some_and(|n| n >= 1 && usize::try_from(n).is_ok_and(|n| n < ops.len()))
        })
        && value["applied"].is_boolean()
        && value["historyEntriesAdded"].as_u64() == Some(u64::from(value["applied"] == true))
        && value["operation"] == "batch"
        && ids.len() == ops.len()
        && ids.first() == Some(&value["strokeId"])
        && ops.iter().zip(ids).all(|(op, id)| match op["op"].as_str() {
            Some("create" | "copy" | "clone") => id.as_str().is_some_and(|s| s.starts_with("native-stroke:")),
            Some("replace") => *id == op["record"]["target"]["strokeId"],
            Some("reshape" | "restyle" | "order") => *id == op["stableTarget"]["strokeId"],
            Some("delete") => *id == op["stableTarget"]["strokeId"],
            _ => false,
        })
}

/// `object.vector.recolour` (#2372 PAL-REPLACE across frames): `recolour` {contextId, layerUids (1..64 distinct), from, to} replaces
/// one `#rrggbb[aa]` colour on every stored frame of the listed layers of one context as one revision and one undo entry.
pub(super) fn recolour_request(payload: &Value) -> bool {
    let body = &payload["recolour"];
    exact(payload, &["command", "recolour"], &[]).is_some()
        && exact(body, &["contextId", "layerUids", "from", "to"], &[]).is_some()
        && body["contextId"].as_str().is_some_and(|c| !c.is_empty())
        && hex(&body["from"])
        && hex(&body["to"])
        && body["layerUids"].as_array().is_some_and(|uids| {
            (1..=MAX_LAYERS).contains(&uids.len())
                && uids.iter().enumerate().all(|(at, uid)| uid.as_str().is_some_and(|u| !u.is_empty()) && !uids[..at].contains(uid))
        })
}

/// Its receipt names the first listed layer and counts the colours it replaced (`recoloured`); nothing replaced is no revision.
pub(super) fn recolour_result(payload: &Value, value: &Value) -> bool {
    exact(value, &["applied", "historyEntriesAdded", "operation", "strokeId", "recoloured"], &[]).is_some()
        && value["applied"].is_boolean()
        && value["historyEntriesAdded"].as_u64() == Some(u64::from(value["applied"] == true))
        && value["operation"] == "recolour"
        && value["strokeId"] == payload["recolour"]["layerUids"][0]
        && value["recoloured"].as_u64().is_some_and(|n| (n > 0) == (value["applied"] == true))
}

#[cfg(test)]
#[path = "native_vector_batch_contract_tests.rs"]
mod tests;
