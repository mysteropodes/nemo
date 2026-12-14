//! #2372 "Rendre dynamique" (`object.parametric.convert`): the baseline `convertToDynamicEllipse(path)` of
//! tools.js on one stored record, a private child of the sealed parameter edit (object_parametric_edit.rs), which
//! owns the payload, the target and lock guards, storage admission and publication.
//!
//! The baseline sets `data.paramShape = {kind: 'ellipse', startAngle: 0, sweep: 359.9, innerRadius: 0}` and calls
//! `applyParamShapeEllipse`, which stamps the missing box from the CURRENT `path.bounds` (`paramShapeBoxOf`) and
//! rebuilds the anchors with `buildArcEllipsePath`; the path stays the same item, so the strokeId is kept. The
//! button is offered only for `looksLikePlainEllipse` (timeline.js): a closed Path of 4 to 8 segments without a
//! `paramShape`. Anything else is refused here instead of being guessed: a record that already holds a shape, an
//! open path, another anchor count, and every record whose outline is derived elsewhere (a pressure ribbon, a
//! linked fill companion, a fill shape, a bitmap or texture brush), as `object.vector.batch` reshape refuses them.
use crate::commands::object_fill_owner::parametric_edit::{
    anchors_of, member, segments_of, with_frame,
};
use crate::object_document::{ObjectRecord, ParamShape, Presence, VectorExt};
use crate::object_snapshot::object_parametric_edit_read::{self as shape_kernels, Intent};
use crate::request_receipts::DispatchErrorCode;
use serde_json::Number;

pub(super) const COMMAND: &str = "object.parametric.convert";

/// The intent `convertToDynamicEllipse` writes, without its box.
fn ellipse_intent() -> Result<ParamShape, DispatchErrorCode> {
    let sweep = Number::from_f64(359.9).ok_or(DispatchErrorCode::InvalidRequest)?;
    Ok(ParamShape {
        kind: "ellipse".to_owned(),
        tl: Presence::Missing,
        tr: Presence::Missing,
        br: Presence::Missing,
        bl: Presence::Missing,
        start_angle: Presence::Present(Number::from(0)),
        sweep: Presence::Present(sweep),
        inner_radius: Presence::Present(Number::from(0)),
        point_count: Presence::Missing,
        inner_ratio: Presence::Missing,
        corner_radius: Presence::Missing,
        frame: Presence::Missing,
    })
}

/// True for a record `looksLikePlainEllipse` would offer and whose outline is its own geometry.
fn eligible(record: &ObjectRecord) -> bool {
    let count = record.geometry.segments.len();
    let derived = record.vector_ext.value().is_some_and(|ext| {
        !ext.param_shape.missing()
            || !ext.pressure.missing()
            || !ext.is_linked_fill_companion.missing()
            || ext.is_fill_shape.value() == Some(&true)
            || !ext.bitmap_brush.missing()
            || !ext.brush_texture.missing()
    });
    record.geometry.closed && (4..=8).contains(&count) && !derived
}

/// The record `convertToDynamicEllipse` leaves: same target and style, the rebuilt closed anchors, the ellipse
/// intent with its stamped box. An authored point-type hint no longer describes the rebuilt vertices and is dropped.
pub(super) fn converted(record: &ObjectRecord) -> Result<ObjectRecord, DispatchErrorCode> {
    if !eligible(record) {
        return Err(DispatchErrorCode::Unavailable);
    }
    let refuse = |why: shape_kernels::ShapeRefusal| why.code();
    let anchors = anchors_of(record)?;
    let frame = shape_kernels::stamped_frame(&anchors, record.geometry.closed).map_err(refuse)?;
    let intent = ellipse_intent()?;
    let wanted = Intent::Ellipse {
        start_angle: member(&intent.start_angle)?,
        sweep: member(&intent.sweep)?,
        inner_radius: member(&intent.inner_radius)?,
    };
    // The ellipse builder ignores `boxAngle` (applyParamShapeEllipse never reads it), so 0 is passed.
    let rebuilt = shape_kernels::rebuild(&wanted, Some(frame), &anchors, 0.0).map_err(refuse)?;
    let mut next = record.clone();
    next.geometry.segments = segments_of(&rebuilt.anchors)?;
    next.geometry.closed = true;
    let mut ext = match next.vector_ext {
        Presence::Present(ext) => ext,
        Presence::Missing => VectorExt::default(),
    };
    ext.point_types = Presence::Missing;
    ext.param_shape = Presence::Present(with_frame(intent, rebuilt.frame)?);
    next.vector_ext = Presence::Present(ext);
    Ok(next)
}
