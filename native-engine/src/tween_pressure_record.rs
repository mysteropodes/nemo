//! Pressure records use the same native centreline fields as editing and rendering.
use crate::object_document::{ObjectRecord, Presence, PressureFields, VectorExt};
use crate::tween_kernels::*;
use crate::request_receipts::DispatchErrorCode;

pub(super) fn set_pressure(record: &mut ObjectRecord, center: &[SegOut], widths: &[f64]) -> R<()> {
    let segments = native_segments(center)?;
    let center_segments = segments
        .into_iter()
        .zip(widths)
        .map(|(s, &w)| {
            Ok(crate::object_document::CenterSegment {
                point: s.point,
                handle_in: s.handle_in,
                handle_out: s.handle_out,
                width: number(w)?,
            })
        })
        .collect::<R<Vec<_>>>()?;
    let mut ext = record
        .vector_ext
        .value()
        .cloned()
        .unwrap_or_else(VectorExt::default);
    ext.pressure = Presence::Present(PressureFields {
        center_segments: Presence::Present(center_segments),
        width_profile: Presence::Missing,
        stroke_profile: Presence::Missing,
        profile_base: Presence::Missing,
    });
    record.vector_ext = Presence::Present(ext);
    let outline = pressure_outline(center, widths).map_err(|error| match error {
        crate::object_document::pressure_geometry::Error::InvalidRequest => {
            DispatchErrorCode::InvalidRequest
        }
        crate::object_document::pressure_geometry::Error::Unavailable => {
            DispatchErrorCode::Unavailable
        }
    })?;
    let outline = fit_record(outline)?;
    record.geometry.segments = native_segments(&outline)?;
    record.geometry.closed = true;
    Ok(())
}

/// A native record holds 2..256 anchors; the baseline ribbon outline has no cap (tweens.js outlineFromCenterSegs), and a pressure
/// stroke longer than about 800 document units samples past it. The outline is refitted exactly as the drawing tool refits its own
/// (native-object-draw-paint.js fitRecord): Paper's simplify of the closed outline from a quarter unit, doubled until it fits, up to 64.
fn fit_record(outline: Vec<SegOut>) -> R<Vec<SegOut>> {
    use crate::object_document::object_group_kernels::object_boolean_ops::{
        simplify_closed, stack::MAX_SEGMENTS,
    };
    if outline.len() <= MAX_SEGMENTS {
        return Ok(outline);
    }
    let points: Vec<[f64; 2]> = outline.iter().map(|s| s.point).collect();
    let mut tolerance = 0.25;
    while tolerance <= 64. {
        if let Some(fit) =
            simplify_closed(&points, tolerance).filter(|f| (2..=MAX_SEGMENTS).contains(&f.len()))
        {
            return Ok(fit
                .into_iter()
                .map(|s| SegOut {
                    point: s.point,
                    handle_in: s.handle_in,
                    handle_out: s.handle_out,
                })
                .collect());
        }
        tolerance *= 2.;
    }
    Err(DispatchErrorCode::Unavailable)
}

pub(super) fn interpolate_pressure(
    record: &mut ObjectRecord,
    center: &[SegOut],
    a: &[f64],
    b: &[f64],
    t: f64,
) -> R<()> {
    let width = |w: f64| if w == 0. { 1. } else { w };
    let widths: Vec<_> = a
        .iter()
        .zip(b)
        .map(|(&a, &b)| width(a) + (width(b) - width(a)) * t)
        .collect();
    set_pressure(record, center, &widths)?;
    if let Presence::Present(v) = &mut record.vector {
        v.stroke = Presence::Present(None);
        v.stroke_width = 3.into();
        v.stroke_cap = "round".into();
        v.stroke_join = "round".into();
    }
    Ok(())
}
