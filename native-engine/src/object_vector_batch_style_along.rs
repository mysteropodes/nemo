//! #2372 stroke gradient along the path: the `strokeGradientAlongPath` member of a `restyle` step (baseline 1065e9d8 timeline.js
//! `applyStrokeGradAlongToSelection`: the "Gradient along path" checkbox and its From / To colours). `{from, to}` stores the gradient on the
//! named record (turning it on, or an edit of either end, which the panel sends with the other end the record already lists); `null` removes
//! it. The edit is its own: it combines with no other style member and changes nothing else about the record, so the flat stroke colour, the
//! fill and the stroke details stay as they were and come back when the gradient is removed. A pressure ribbon (inked by its fill), a mask, a
//! bitmap brush anchor and a stamped dab have no stroke this gradient could follow and take none (`Unavailable`).
use crate::commands::object_fill_owner::vector_edit::batch_ops::detail::is_mask;
use crate::commands::object_fill_owner::vector_edit::batch_ops::style::Style;
use crate::object_document::{ObjectRecord, Presence, StrokeAlong, VectorExt};
use crate::request_receipts::DispatchErrorCode;

/// The validated member: `Some(Some(a))` stores `a`, `Some(None)` removes the gradient, `None` is no such edit. A colour the stored
/// member would refuse is refused here.
pub(in crate::commands::object_fill_owner::vector_edit::batch_ops) fn checked(
    style: &Style,
) -> Result<Option<Option<StrokeAlong>>, DispatchErrorCode> {
    style
        .stroke_gradient_along_path
        .value()
        .map(|next| {
            next.as_ref()
                .map(|a| {
                    a.valid()
                        .then(|| a.clone())
                        .ok_or(DispatchErrorCode::InvalidRequest)
                })
                .transpose()
        })
        .transpose()
}

/// The named record with its stroke gradient set to `next` (or removed); an extension left empty is omitted.
pub(in crate::commands::object_fill_owner::vector_edit::batch_ops) fn apply(
    named: &ObjectRecord,
    next: Option<&StrokeAlong>,
) -> Result<Vec<ObjectRecord>, DispatchErrorCode> {
    let ext = named.vector_ext.value();
    if is_mask(named)
        || ext.is_some_and(|e| {
            !e.pressure.missing()
                || !e.bitmap_brush.missing()
                || e.brush_texture
                    .value()
                    .is_some_and(|t| t.is_brush_texture_copy.value() == Some(&true))
        })
    {
        return Err(DispatchErrorCode::Unavailable);
    }
    let mut record = named.clone();
    let mut ext: VectorExt = ext.cloned().unwrap_or_default();
    ext.stroke_gradient_along_path = next.cloned().map_or(Presence::Missing, Presence::Present);
    record.vector_ext = if ext.is_empty() {
        Presence::Missing
    } else {
        Presence::Present(ext)
    };
    Ok(vec![record])
}
