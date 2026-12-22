//! #2372 Select move / scale / rotate of the stored vector records a batch `reshape` cannot rebuild from geometry alone.
//! A `reshape` with a `matrix` (the world gesture conjugated into the record's own space by the client) maps ONE named
//! record by that affine and carries what belongs to it, as the baseline select-bridge did to the Paper item and its
//! companions: a pressure ribbon's centreline is mapped (its widths follow the mean axis scale) and the outline rebuilt
//! from it with the stored width profile, the ribbon's linked fill is re-synced to that centreline, a texture anchor
//! takes its stamped copies (dabs) with it, a gradient fill takes its end points, and a dynamic shape goes through the
//! translate / scale kernels so its box and rect radii stay consistent. A bitmap brush anchor takes the affine (its centreline and
//! its stored pressure profile) and the batch re-bakes its companion image from the mapped anchor in the same revision
//! (`object_vector_batch_rebake.rs`; baseline `SMBitmapBrush.regenerate` after a transform). A stored dab copy is mapped as a plain
//! record only when its anchor is gone (the baseline resolved a dab to its anchor, which moves them together).
//! The result is the list of records to replace, in the cell the target names.
use crate::commands::object_fill_owner::parametric_edit;
use crate::commands::object_fill_owner::vector_edit::batch_ops::style::dabs;
use crate::commands::object_fill_owner::vector_edit::batch_ops::ribbon;
use crate::commands::object_fill_owner::vector_edit::{is_vector_record, PreparedVectorEdit, VectorPayload};
use crate::commands::ObjectFillOwner;
use crate::object_document::{CenterSegment, ObjectGeometry, ObjectPoint, ObjectRecord, ObjectTarget, Presence};
use crate::request_receipts::DispatchErrorCode;
use serde::Deserialize;
use serde_json::{Number, Value};

/// One transform names its record and the copies of its texture group; both are bounded like any gesture.
pub(super) const MAX_COPIES: usize = 512;

fn num(v: f64) -> Result<Number, DispatchErrorCode> {
    Number::from_f64(v).ok_or(DispatchErrorCode::InvalidRequest)
}
fn xy(p: &ObjectPoint) -> Result<[f64; 2], DispatchErrorCode> {
    Ok([p.x.as_f64().ok_or(DispatchErrorCode::InvalidRequest)?, p.y.as_f64().ok_or(DispatchErrorCode::InvalidRequest)?])
}
fn point(p: [f64; 2]) -> Result<ObjectPoint, DispatchErrorCode> {
    Ok(ObjectPoint { x: num(p[0])?, y: num(p[1])? })
}
/// The affine of a point, or (`origin` false) of a relative handle.
fn apply(m: &[f64; 6], p: &ObjectPoint, origin: bool) -> Result<ObjectPoint, DispatchErrorCode> {
    let [x, y] = xy(p)?;
    let t = if origin { 1.0 } else { 0.0 };
    point([m[0] * x + m[2] * y + t * m[4], m[1] * x + m[3] * y + t * m[5]])
}
fn map_geometry(g: &mut ObjectGeometry, m: &[f64; 6]) -> Result<(), DispatchErrorCode> {
    if g.handle_space != "relative" {
        return Err(DispatchErrorCode::InvalidRequest);
    }
    for s in &mut g.segments {
        (s.point, s.handle_in, s.handle_out) = (apply(m, &s.point, true)?, apply(m, &s.handle_in, false)?, apply(m, &s.handle_out, false)?);
    }
    Ok(())
}
fn map_gradient(record: &mut ObjectRecord, m: &[f64; 6]) -> Result<(), DispatchErrorCode> {
    if let Some(gradient) = record.vector_ext.value_mut().and_then(|e| e.fill_gradient.value_mut()) {
        for end in [&mut gradient.from, &mut gradient.to] {
            let p = apply(m, &point([end[0].as_f64().ok_or(DispatchErrorCode::InvalidRequest)?, end[1].as_f64().ok_or(DispatchErrorCode::InvalidRequest)?])?, true)?;
            *end = [p.x, p.y];
        }
    }
    Ok(())
}
/// Every stored piece of one record that follows the affine when its outline is not rebuilt: the geometry and a gradient.
fn map_record(record: &mut ObjectRecord, m: &[f64; 6]) -> Result<(), DispatchErrorCode> {
    map_geometry(&mut record.geometry, m)?;
    map_gradient(record, m)
}
/// A turn adds to the record's stored `boxAngle` (baseline: every rotate gesture adds its step to `data.boxAngle` of each selected
/// stroke, and `serP` keeps it), so the oriented selection box survives a frame change, an undo and a reload. Only a pure turn does:
/// a move, a scale (along the box axes or not) and a mirror leave the orientation as it is. An angle that returns to 0 is dropped
/// as `serP` drops a falsy one, and an extension left empty is dropped with it.
fn turn_box(record: &mut ObjectRecord, m: &[f64; 6]) -> Result<(), DispatchErrorCode> {
    const EPS: f64 = 1e-9;
    let [a, b, c, d, ..] = *m;
    let turned = b.atan2(a).to_degrees();
    if !((a - d).abs() < EPS && (b + c).abs() < EPS && (a.hypot(b) - 1.0).abs() < 1e-6) || turned.abs() < EPS {
        return Ok(());
    }
    let before = record.vector_ext.value().and_then(|e| e.box_angle.value()).and_then(Number::as_f64).unwrap_or(0.0);
    let after = (before + turned) % 360.0;
    let mut ext = record.vector_ext.value().cloned().unwrap_or_default();
    ext.box_angle = if after.abs() < EPS { Presence::Missing } else { Presence::Present(num(after)?) };
    record.vector_ext = if ext.is_empty() { Presence::Missing } else { Presence::Present(ext) };
    Ok(())
}
/// A bitmap brush's stored pressure profile is a cloud of `[x, y, pressure]` samples looked up by position: it follows the anchor so a move
/// keeps the stroke's look (the baseline left it where it was, which re-baked a moved pressure stroke flat).
fn map_bitmap_profile(record: &mut ObjectRecord, m: &[f64; 6]) -> Result<(), DispatchErrorCode> {
    let Some(fields) = record.vector_ext.value_mut().and_then(|e| e.bitmap_brush.value_mut()) else {
        return Ok(());
    };
    if let Some(profile) = fields.bitmap_pressure_profile.value_mut() {
        for sample in profile {
            let [x, y] = [sample[0].as_f64().ok_or(DispatchErrorCode::InvalidRequest)?, sample[1].as_f64().ok_or(DispatchErrorCode::InvalidRequest)?];
            (sample[0], sample[1]) = (num(m[0] * x + m[2] * y + m[4])?, num(m[1] * x + m[3] * y + m[5])?);
        }
    }
    Ok(())
}

/// The records `target` and its companions become under `m` (`x' = m0 x + m2 y + m4`, `y' = m1 x + m3 y + m5`, record
/// space), the named record first.
pub(super) fn transform(cells: &dabs::Cells<'_>, target: &ObjectTarget, m: [f64; 6]) -> Result<Vec<ObjectRecord>, DispatchErrorCode> {
    use DispatchErrorCode::InvalidRequest;
    let det = m[0] * m[3] - m[1] * m[2];
    if !m.iter().all(|v| v.is_finite()) || !det.is_finite() || det.abs() < 1e-12 {
        return Err(InvalidRequest);
    }
    let existing = cells.get(target).ok_or(DispatchErrorCode::NotFound)?;
    if !is_vector_record(existing) {
        return Err(InvalidRequest);
    }
    let ext = existing.vector_ext.value();
    let texture = ext.and_then(|e| e.brush_texture.value());
    if texture.is_some_and(|t| t.is_brush_texture_copy.value() == Some(&true)) && dabs::has_anchor(cells, existing) {
        // The anchor moves its dabs; a dab named on its own would part from it.
        return Err(InvalidRequest);
    }
    let pressure = ext.and_then(|e| e.pressure.value()).filter(|p| !p.center_segments.missing());
    let derived = ext.is_some_and(|e| e.is_fill_shape.value() == Some(&true) || !e.param_shape.missing());
    let mut out = Vec::new();
    let mut fill_done = false;
    match (pressure, derived) {
        (Some(p), false) => {
            // The ribbon: centreline mapped, outline and linked fill rebuilt from it (baseline scaleCenterSegments + rebuildVectorBrushOutline).
            let k = (m[0].hypot(m[1]) + m[2].hypot(m[3])) / 2.0;
            let center = p.center_segments.value().ok_or(InvalidRequest)?;
            let moved = center
                .iter()
                .map(|c| Ok(CenterSegment { point: apply(&m, &c.point, true)?, handle_in: apply(&m, &c.handle_in, false)?,
                    handle_out: apply(&m, &c.handle_out, false)?, width: num(c.width.as_f64().ok_or(InvalidRequest)? * k)? }))
                .collect::<Result<Vec<_>, DispatchErrorCode>>()?;
            let (mut ribbon, fill) = ribbon::rebuild(cells, existing, moved)?;
            map_gradient(&mut ribbon, &m)?;
            turn_box(&mut ribbon, &m)?;
            out.push(ribbon);
            if let Some(mut fill) = fill {
                map_gradient(&mut fill, &m)?;
                out.push(fill);
                fill_done = true;
            }
        }
        (_, true) if ext.is_some_and(|e| !e.param_shape.missing()) => {
            let mut shape = parametric_edit::transformed(existing, m)?;
            map_gradient(&mut shape, &m)?;
            out.push(shape);
        }
        _ => {
            let mut moved = existing.clone();
            map_record(&mut moved, &m)?;
            if let Some(p) = moved.vector_ext.value_mut().and_then(|e| e.pressure.value_mut()) {
                if let Some(center) = p.center_segments.value_mut() {
                    for c in center {
                        (c.point, c.handle_in, c.handle_out) = (apply(&m, &c.point, true)?, apply(&m, &c.handle_in, false)?, apply(&m, &c.handle_out, false)?);
                    }
                }
            }
            map_bitmap_profile(&mut moved, &m)?;
            turn_box(&mut moved, &m)?;
            out.push(moved);
        }
    }
    // A fill that was not re-synced above (a ribbon without a rebuilt outline) and the stamped copies follow the same affine.
    let link = ext.and_then(|e| e.linked_fill_id.value());
    // Only an anchor brings the dabs of its group; a dab without its anchor moves alone.
    let group = texture.filter(|t| t.is_brush_texture_copy.value() != Some(&true)).and_then(|t| t.brush_group_id.value());
    for record in cells.kin(existing).into_iter().filter(|r| is_vector_record(r)) {
        let other = record.vector_ext.value();
        let fill = !fill_done && link.is_some() && other.is_some_and(|e| e.is_linked_fill_companion.value() == Some(&true) && e.linked_fill_id.value() == link);
        let copy = group.is_some() && other.and_then(|e| e.brush_texture.value()).is_some_and(|t| t.is_brush_texture_copy.value() == Some(&true) && t.brush_group_id.value() == group);
        if fill || copy {
            let mut moved = record.clone();
            map_record(&mut moved, &m)?;
            out.push(moved);
        }
    }
    if out.len() > MAX_COPIES {
        return Err(InvalidRequest);
    }
    Ok(out)
}

/// The batch a drag over a selection holds, read once: each of its pictures takes other matrices and nothing else.
#[derive(Debug)]
pub(crate) struct HeldBatch {
    payload: VectorPayload,
    /// The step and the matrix it takes, by their places.
    named: Vec<(usize, usize)>,
}
impl HeldBatch {
    /// `None` for a command that is not a plain batch of steps: it is read again for each picture.
    pub(crate) fn read(payload: &Value, named: &[(usize, usize)]) -> Option<Self> {
        let mut payload = VectorPayload::deserialize(payload).ok()?;
        let ops = payload.ops.value_mut()?;
        named.iter().all(|(op, _)| ops.get(*op).is_some_and(|op| !op.matrix.missing())).then_some(())?;
        let plain = payload.record.missing() && payload.records.missing() && payload.placement.missing() && payload.trim_ends.missing()
            && payload.trim_clip.missing() && payload.stable_target.missing() && payload.mask_edit.missing() && payload.recolour.missing();
        plain.then(|| Self { payload, named: named.to_vec() })
    }
}
impl ObjectFillOwner {
    /// The batch with the matrices of one picture, prepared as its command prepares it.
    pub(crate) fn prepare_held_batch(&self, held: &HeldBatch, matrices: &[[f64; 6]]) -> Result<PreparedVectorEdit, DispatchErrorCode> {
        let from = &held.payload;
        let mut ops = from.ops.clone();
        let steps = ops.value_mut().ok_or(DispatchErrorCode::InvalidRequest)?;
        for (op, matrix) in &held.named {
            steps[*op].matrix = Presence::Present(*matrices.get(*matrix).ok_or(DispatchErrorCode::InvalidRequest)?);
        }
        self.prepare_vector_payload(VectorPayload {
            command: from.command.clone(),
            record: Presence::Missing,
            records: Presence::Missing,
            placement: Presence::Missing,
            trim_ends: Presence::Missing,
            trim_clip: Presence::Missing,
            keyframe: from.keyframe.clone(),
            skip_unavailable: from.skip_unavailable.clone(),
            ops,
            stable_target: Presence::Missing,
            mask_edit: Presence::Missing,
            recolour: Presence::Missing,
            owner: from.owner.clone(),
            owner_rule: from.owner_rule.clone(),
        })
    }
}
