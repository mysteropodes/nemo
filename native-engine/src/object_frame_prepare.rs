//! Shared immutable frame construction; caller supplies only its proven Motion port.
use crate::object_frame_packet::{
    solo_view, duplicators, holders_fully_consumed, sources, text, video, FrameContext, NumericOrderPlan,
    ObjectFrameError, ObjectFrameIndices, ObjectFramePacket, ObjectFrameRasterIndex,
    ObjectFrameSelector,
};
use crate::revision::ObjectSnapshot;
use std::collections::HashMap;

pub(super) fn prepare_frame_with_order<E, F>(
    snapshot: &ObjectSnapshot,
    selector: &ObjectFrameSelector<'_>,
    exposure: bool,
    prepare_order: F,
    motion: Option<
        &dyn crate::evaluation::object_component_kernels::object_effector_layers::MotionPort,
    >,
) -> Result<ObjectFramePacket, E>
where
    E: From<ObjectFrameError>,
    F: FnOnce(&ObjectSnapshot, &str, u32, &[Option<u32>], bool) -> Result<NumericOrderPlan, E>,
{
    prepare_frame_admitting(snapshot, selector, exposure, prepare_order, motion, true)
}

/// The same construction; `require_consumed == false` skips the document-wide gate that every property holder is one a join consumes
/// (and the unjoined-3D gate). Only a read of REST geometry may skip it (the Motion canvas boxes, #2520/#2525): such a read never
/// evaluates a holder, so an expression, a control or an unconsumed property on some layer cannot change what it answers.
pub(super) fn prepare_frame_admitting<E, F>(
    snapshot: &ObjectSnapshot,
    selector: &ObjectFrameSelector<'_>,
    exposure: bool,
    prepare_order: F,
    motion: Option<
        &dyn crate::evaluation::object_component_kernels::object_effector_layers::MotionPort,
    >,
    require_consumed: bool,
) -> Result<ObjectFramePacket, E>
where
    E: From<ObjectFrameError>,
    F: FnOnce(&ObjectSnapshot, &str, u32, &[Option<u32>], bool) -> Result<NumericOrderPlan, E>,
{
    let context = FrameContext::admit(snapshot, selector, exposure)?;
    let document = snapshot.document();
    let context_layers = context.layers(document);
    let exposure = exposure || context.is_component();
    let context_objects = context.objects(document);
    let v2 = document.format_version() == 2;
    // Admit evaluated keys only with the actual owner-bound Motion producer.
    // Both answers depend on the revision alone, so each is computed once per revision, not once per frame.
    let index = crate::object_frame_packet::SnapshotIndex::of(snapshot);
    let consumed = if motion.is_some() {
        index.flag("holders-consumed-with-motion", || {
            crate::evaluation::object_vector_kernels::render_vector_eval::params::holders_fully_consumed_with_motion(document)
        })
    } else {
        index.flag("holders-consumed", || holders_fully_consumed(document))
    };
    let unjoined_3d = || index.flag("unjoined-3d", || snapshot.frame_has_unjoined_3d());
    if require_consumed && !consumed && selector.context_id == "scene-root" {
        // A parent link no join can draw costs that link, not the page.
        if let Some(cut) = crate::evaluation::object_vector_kernels::render_vector_eval::links::drawable_revision(snapshot) {
            return prepare_frame_admitting(&cut, selector, exposure, prepare_order, motion, require_consumed);
        }
    }
    if require_consumed && (unjoined_3d() || !consumed) {
        return Err(ObjectFrameError::Unavailable.into());
    }
    let source_frames = sources::select(
        snapshot,
        selector,
        context_layers,
        exposure,
        context.is_component(),
    )?;
    let numeric_order = if v2 {
        Some(prepare_order(
            snapshot,
            selector.context_id,
            selector.frame,
            &source_frames,
            exposure,
        )?)
    } else {
        None
    };
    let layers: HashMap<_, _> = context_layers
        .iter()
        .enumerate()
        .map(|(index, layer)| (layer.layer_uid(), index))
        .collect();
    // #2371: the Solo view decides which layers count as visible (baseline `layerIsEffectivelyVisible`), eye or not.
    let layer_visible = solo_view::layer_visibility(selector.context_id, context_layers);
    let mut records = Vec::new();
    for (source_object_index, record) in context_objects.iter().enumerate() {
        let target = record.target();
        if target.context_id() == selector.context_id && target.scope_kind() == &selector.scope_kind
        {
            let source_layer_index = *layers
                .get(target.layer_uid())
                .ok_or(ObjectFrameError::InvalidSource)?;
            if source_frames[source_layer_index] != Some(target.frame())
                || !layer_visible[source_layer_index]
            {
                continue;
            }
            records.push(ObjectFrameIndices {
                source_layer_index,
                source_object_index,
            });
        }
    }
    let mut raster_records = Vec::new();
    if let Some(items) = document.item_records() {
        for (entry, record) in items.raster_entries().iter().enumerate() {
            let target = &record.target;
            if target.context_id() == selector.context_id
                && target.scope_kind() == &selector.scope_kind
            {
                let layer = *layers
                    .get(target.layer_uid())
                    .ok_or(ObjectFrameError::InvalidSource)?;
                if source_frames[layer] == Some(target.frame()) && layer_visible[layer] {
                    raster_records.push(ObjectFrameRasterIndex { layer, entry });
                }
            }
        }
    }
    let text_records = text::select(snapshot, selector, context_layers, &source_frames)?;
    let mut packet = ObjectFramePacket {
        duplicators: Default::default(),
        motion_receipts: Vec::new(),
        matte_on_receipts: Vec::new(),
        selector_receipts: Vec::new(),
        text_records,
        video_records: video::select(snapshot, selector, context_layers, &source_frames)?,
        raster_records,
        snapshot: snapshot.clone(),
        context_id: selector.context_id.to_owned(),
        context,
        scope_kind: selector.scope_kind.clone(),
        frame: selector.frame,
        records,
        source_frames,
        numeric_order,
    };
    if let Some(motion) = motion {
        packet.motion_receipts =
            crate::object_frame_packet::motion_receipts::capture(&packet, motion)?;
        packet.selector_receipts =
            crate::object_frame_packet::text_selectors::capture(&packet, motion)?;
        packet.matte_on_receipts =
            crate::object_frame_packet::motion_receipts::capture_matte_on(&packet, motion);
    }
    packet.duplicators = duplicators::prepare(&packet, exposure, motion)?;
    Ok(packet)
}
