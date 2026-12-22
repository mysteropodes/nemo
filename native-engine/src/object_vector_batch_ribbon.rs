//! #2362 vector sculpt on a pressure ribbon. The baseline sculpt moves the ribbon's centreline
//! (`data.centerSegments`, anchors it may densify under the brush) and `rebuildVectorBrushOutline`
//! regenerates the ribbon from it with the stroke's own width profile, then re-syncs its linked fill
//! backdrop to that same centreline (tools.js @1065e9d8). The outline comes from the shared pressure
//! producer, exactly as Subselect and Trim derive it. The other two records a batch derives from a named stroke are here too: the
//! copy a pose stamp shifts, and a plain stroke under new geometry.
use crate::object_document::object_group_kernels::object_boolean_ops::stack::MAX_SEGMENTS;
use crate::object_document::pressure_geometry::{pressure_outline, profiled_outline, SegOut};
use crate::commands::object_fill_owner::vector_edit::batch_ops::style::dabs::Cells;
use crate::commands::object_fill_owner::vector_edit::is_vector_record;
use crate::object_document::{
    CenterSegment, ObjectGeometry, ObjectPoint, ObjectRecord, ObjectSegment, ObjectTarget, Presence,
};
use crate::request_receipts::DispatchErrorCode;
use serde_json::Number;

fn xy(p: &ObjectPoint) -> Option<[f64; 2]> {
    Some([p.x.as_f64()?, p.y.as_f64()?])
}

fn point(p: [f64; 2]) -> Option<ObjectPoint> {
    Some(ObjectPoint {
        x: Number::from_f64(p[0])?,
        y: Number::from_f64(p[1])?,
    })
}

/// The ribbon at `target` rebuilt on `center`, and its linked fill in the same cell re-synced to it.
pub(super) fn reshape(
    cells: &Cells<'_>,
    target: &ObjectTarget,
    center: Vec<CenterSegment>,
) -> Result<(ObjectRecord, Option<ObjectRecord>), DispatchErrorCode> {
    use DispatchErrorCode::InvalidRequest;
    let existing = cells
        .get(target)
        .ok_or(DispatchErrorCode::NotFound)?;
    let ext = existing.vector_ext.value().ok_or(InvalidRequest)?;
    // A texture anchor, bitmap brush, fill or parametric shape derives its paint elsewhere.
    if existing.family != crate::object_document::VECTOR_FAMILY
        || !existing.geometry.closed
        || ext.is_linked_fill_companion.value() == Some(&true)
        || ext.is_fill_shape.value() == Some(&true)
        || !ext.param_shape.missing()
        || !ext.bitmap_brush.missing()
        || !ext.brush_texture.missing()
        || !(2..=256).contains(&center.len())
    {
        return Err(InvalidRequest);
    }
    rebuild(cells, existing, center)
}

/// A pressure ribbon rebuilt on `center` from its own width profile, and its linked fill re-synced to it. The caller has
/// decided that this record may be rebuilt (a sculpt refuses a texture anchor; a Select transform carries it).
pub(super) fn rebuild(
    cells: &Cells<'_>,
    existing: &ObjectRecord,
    center: Vec<CenterSegment>,
) -> Result<(ObjectRecord, Option<ObjectRecord>), DispatchErrorCode> {
    use DispatchErrorCode::InvalidRequest;
    let ext = existing.vector_ext.value().ok_or(InvalidRequest)?;
    let pressure = ext.pressure.value().ok_or(InvalidRequest)?;
    if pressure.center_segments.missing() || !(2..=256).contains(&center.len()) {
        return Err(InvalidRequest);
    }
    let segments: Vec<SegOut> = center
        .iter()
        .map(|c| {
            Some(SegOut {
                point: xy(&c.point)?,
                handle_in: xy(&c.handle_in)?,
                handle_out: xy(&c.handle_out)?,
            })
        })
        .collect::<Option<_>>()
        .ok_or(InvalidRequest)?;
    let widths: Vec<f64> = center
        .iter()
        .map(|c| c.width.as_f64().filter(|w| w.is_finite()))
        .collect::<Option<_>>()
        .ok_or(InvalidRequest)?;
    let profile = match pressure.width_profile.value() {
        Some(stops) => Some(
            stops
                .iter()
                .map(|s| Some((s.t.as_f64()?, s.width.as_f64()?)))
                .collect::<Option<Vec<_>>>()
                .ok_or(InvalidRequest)?,
        ),
        None => None,
    };
    // An absent or empty profile falls back to the anchor widths, as the baseline sampler does.
    let outline = match profile.as_deref().filter(|p| !p.is_empty()) {
        Some(profile) => profiled_outline(&segments, profile),
        None => pressure_outline(&segments, &widths),
    }
    .map_err(|_| DispatchErrorCode::Unavailable)?;
    if outline.len() > MAX_SEGMENTS {
        return Err(DispatchErrorCode::Unavailable);
    }
    let native = |s: &SegOut| {
        Some(ObjectSegment {
            point: point(s.point)?,
            handle_in: point(s.handle_in)?,
            handle_out: point(s.handle_out)?,
        })
    };
    let mut ribbon = existing.clone();
    ribbon.geometry.segments = outline
        .iter()
        .map(native)
        .collect::<Option<_>>()
        .ok_or(InvalidRequest)?;
    // The fill takes the centreline exactly as sent (tools.js: linkedFill.segments = sampled.centerSegments).
    let sides: Vec<ObjectSegment> = center
        .iter()
        .map(|c| ObjectSegment {
            point: c.point.clone(),
            handle_in: c.handle_in.clone(),
            handle_out: c.handle_out.clone(),
        })
        .collect();
    let mut fields = pressure.clone();
    fields.center_segments = Presence::Present(center);
    if let Presence::Present(ext) = &mut ribbon.vector_ext {
        ext.pressure = Presence::Present(fields);
    }
    // applyBrushKeyline: the pressure ribbon keeps its fill and clears its own stroke.
    if let Presence::Present(vector) = &mut ribbon.vector {
        if vector.stroke.value().is_some_and(Option::is_some) {
            vector.stroke = Presence::Present(None);
            vector.has_real_stroke = false;
        }
    }
    let fill = ext.linked_fill_id.value().and_then(|link| {
        cells.kin(existing).into_iter().find(|r| {
            r.vector_ext.value().is_some_and(|e| {
                e.is_linked_fill_companion.value() == Some(&true)
                    && e.linked_fill_id.value() == Some(link)
            })
        })
    });
    let fill = match fill {
        Some(found) => {
            let mut fill = found.clone();
            fill.geometry.segments = sides;
            fill.geometry.closed = true;
            Some(fill)
        }
        None => None,
    };
    Ok((ribbon, fill))
}

/// A geometry-less `clone` (#2362 pose stamp): any vector record copied as stored, its points shifted by `offset` (the
/// baseline stamp translated the item, never its stored centreline), its texture group dropped as path bake's copies
/// are, and its linked-fill identity renamed per batch so a stamped ribbon and its fill stay one pair beside the source.
pub(super) fn shifted_copy(cells: &Cells<'_>, target: &ObjectTarget, offset: [f64; 2], links: &mut Vec<(String, String)>, revision: u64)
    -> Result<ObjectRecord, DispatchErrorCode> {
    let existing = cells.get(target).ok_or(DispatchErrorCode::NotFound)?;
    if !is_vector_record(existing) || !offset.iter().all(|v| v.is_finite()) {
        return Err(DispatchErrorCode::InvalidRequest);
    }
    let mut record = existing.clone();
    if offset != [0.0, 0.0] {
        for segment in &mut record.geometry.segments {
            for (n, d) in [(&mut segment.point.x, offset[0]), (&mut segment.point.y, offset[1])] {
                *n = n.as_f64().and_then(|v| Number::from_f64(v + d)).ok_or(DispatchErrorCode::InvalidRequest)?;
            }
        }
    }
    if let Presence::Present(ext) = &mut record.vector_ext {
        if let Presence::Present(texture) = &mut ext.brush_texture {
            texture.brush_group_id = Presence::Missing;
        }
        if let Presence::Present(link) = &mut ext.linked_fill_id {
            let fresh = match links.iter().find(|(old, _)| old == link) {
                Some((_, fresh)) => fresh.clone(),
                None => {
                    let fresh = format!("native-fill:{revision}:{}", links.len());
                    links.push((link.clone(), fresh.clone()));
                    fresh
                }
            };
            *link = fresh;
        }
    }
    Ok(record)
}

/// The plain vector stroke at `target` with `geometry` in its own spaces; a stroke whose outline is derived (a pressure
/// ribbon from its centreline, a shape from its parameters, a texture from its anchor) is never reshaped here.
pub(super) fn with_geometry(cells: &Cells<'_>, target: &ObjectTarget, geometry: ObjectGeometry) -> Result<ObjectRecord, DispatchErrorCode> {
    let existing = cells.get(target).ok_or(DispatchErrorCode::NotFound)?;
    // Ribbons, linked fills, fill/parametric shapes and textured or bitmap strokes derive their outline elsewhere.
    let ribbon = existing.vector_ext.value().is_some_and(|ext| {
        !ext.pressure.missing() || !ext.is_linked_fill_companion.missing() || ext.is_fill_shape.value() == Some(&true)
            || !ext.param_shape.missing() || !ext.bitmap_brush.missing() || !ext.brush_texture.missing()
    });
    let old = &existing.geometry;
    if !is_vector_record(existing) || ribbon || geometry.segments.len() < 2
        || (old.kind.as_str(), old.coordinate_space.as_str(), old.handle_space.as_str())
            != (geometry.kind.as_str(), geometry.coordinate_space.as_str(), geometry.handle_space.as_str())
    {
        return Err(DispatchErrorCode::InvalidRequest);
    }
    let mut record = existing.clone();
    record.geometry = geometry;
    record.drop_stale_point_types();
    Ok(record)
}
