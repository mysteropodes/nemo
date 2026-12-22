//! A duplicated layer's copies as the vector evaluation draws them, before the host layer's own pose.
//! The baseline expands the copies first (`getEffectiveStrokesRendered`), so its layer bounds (`userLayers[i].bounds`) are the
//! union of all of them: the layer's own Motion turns about that centre, and so does the Motion of a layer parented to it.
use crate::evaluation::object_vector_kernels::object_path_effects_kernel::{has_any, PathFxStroke};
use crate::evaluation::object_vector_kernels::render_vector_eval::vertex::vertex_then_param;
use crate::evaluation::object_vector_kernels::render_vector_eval::{
    is_vector_record, motion, run_path_fx, stack_of, stored_from_record, stored_segment, EvalSegment, EvaluatedVector, VectorEvalError,
};
use crate::object_document::{ObjectLayer, ObjectPoint, ObjectRecord, ObjectSegment};
use crate::object_frame_packet::ObjectFramePacket;
use serde_json::Number;

/// Current-host path FX precede duplicator placement; shifted/pool source
/// drawings intentionally do not pass through this rendered-base stage.
pub(crate) fn duplicator_base(
    record: &ObjectRecord,
    layer: &ObjectLayer,
    frame: u32,
) -> Result<ObjectRecord, VectorEvalError> {
    let stack = stack_of(layer);
    if !has_any(stack.as_deref()) {
        return Ok(record.clone());
    }
    let input = PathFxStroke {
        is_raster: false,
        closed: record.geometry.closed,
        segments: Some(
            record
                .geometry
                .segments
                .iter()
                .map(stored_segment)
                .collect::<Result<Vec<_>, _>>()?,
        ),
        rest: (),
    };
    let after = run_path_fx(stack.as_deref(), &input, frame)?;
    let pair = |p: [f64; 2]| -> Result<ObjectPoint, VectorEvalError> {
        Ok(ObjectPoint {
            x: Number::from_f64(p[0]).ok_or(VectorEvalError::NonFiniteInput)?,
            y: Number::from_f64(p[1]).ok_or(VectorEvalError::NonFiniteInput)?,
        })
    };
    let mut output = record.clone();
    output.geometry.closed = after.closed;
    output.geometry.segments = after
        .segments
        .unwrap_or_default()
        .into_iter()
        .map(|segment| {
            Ok(ObjectSegment {
                point: pair(segment.point)?,
                handle_in: pair(segment.handle_in.unwrap_or([0., 0.]))?,
                handle_out: pair(segment.handle_out.unwrap_or([0., 0.]))?,
            })
        })
        .collect::<Result<Vec<_>, VectorEvalError>>()?;
    Ok(output)
}

/// Post-placement half of the ORIGINAL pathFX -> duplicator -> vertex -> parametric ->
/// element Motion order, before the host's own pose. `record` is a detached copy whose
/// local render target names its host, never a rewritten document record.
pub(crate) fn duplicator_geometry(
    packet: &ObjectFramePacket,
    record: &ObjectRecord,
    layer_index: usize,
) -> Result<(Vec<EvalSegment>, bool), VectorEvalError> {
    let layer = packet
        .source_layers()
        .get(layer_index)
        .ok_or(VectorEvalError::MissingRecord)?;
    if record.target.context_id != packet.context_id()
        || record.target.layer_uid != layer.layer_uid()
    {
        return Err(VectorEvalError::MissingRecord);
    }
    let stored = stored_from_record(record, Some(layer))?;
    let anchors = stored.stroke.segments.as_deref().unwrap_or(&[]);
    let mut segments = vertex_then_param(packet.snapshot(), record, anchors, packet.frame())?;
    let element = crate::object_document::PropertyHolderTarget {
        context_id: record.target.context_id.clone(),
        layer_uid: record.target.layer_uid.clone(),
        stroke_id: crate::object_document::Presence::Present(record.target.stroke_id.clone()),
    };
    let authored = crate::object_frame_packet::SnapshotIndex::of(packet.snapshot())
        .first_holder(packet.snapshot().document(), &element)
        .is_some();
    if authored {
        segments =
            motion::apply_element_pose(packet.snapshot(), record, packet.frame(), segments)?;
    }
    let closed=record.geometry.closed && !segments.is_empty();
    Ok((segments, closed))
}

/// One copy as it stands in its layer: a vector copy through the geometry evaluator, any other as stored. `record` names the host.
pub(crate) fn copy_rest(
    packet: &ObjectFramePacket,
    record: &ObjectRecord,
    layer_index: usize,
    source_object_index: usize,
) -> Result<EvaluatedVector, &'static str> {
    if !is_vector_record(record) {
        // A closed solid-fill record keeps its stored points: its effects, if any, already ran before the copies were placed.
        let segments = record
            .geometry
            .segments
            .iter()
            .map(|s| {
                let s = stored_segment(s)?;
                Ok(EvalSegment { point: s.point, handle_in: s.handle_in.unwrap_or([0., 0.]), handle_out: s.handle_out.unwrap_or([0., 0.]) })
            })
            .collect::<Result<Vec<_>, VectorEvalError>>()
            .map_err(|_| "nonfinite duplicator point")?;
        return Ok(EvaluatedVector { source_object_index, closed: record.geometry.closed, segments });
    }
    let (segments, closed) = duplicator_geometry(packet, record, layer_index).map_err(|e| e.message())?;
    Ok(EvaluatedVector { source_object_index, closed, segments })
}

/// Everything a duplicated layer shows, copy by copy, before its own Motion; `None` for a layer its duplicator leaves as drawn.
pub(crate) fn copies_rest(packet: &ObjectFramePacket, layer_index: usize) -> Result<Option<Vec<EvaluatedVector>>, &'static str> {
    let Some(copies) = packet.layer_copies(layer_index)? else {
        return Ok(None);
    };
    let host = packet.source_layers()[layer_index].layer_uid();
    copies
        .records(host)
        .map(|(record, source)| copy_rest(packet, &record, layer_index, source))
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}
