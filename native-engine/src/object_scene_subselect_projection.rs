//! Canonical-to-rendered affine from the same native rest bounds and parent chain as paint.
use crate::evaluation::motion_parent_chain::ChainEntry;
use crate::evaluation::object_vector_kernels::render_vector_eval::{
    evaluate_record_rest_with_pose, is_vector_record, record_layer_has_active_path_fx, EvalSegment,
    EvaluatedVector,
};
use crate::object_frame_packet::projection::layer_chain_entry;
use crate::object_frame_packet::projection::transform_layer_2d;
use crate::object_frame_packet::subselect_record as record;
use crate::object_frame_packet::{ObjectFramePacket, ObjectRecord, Presence, PropertyHolderTarget};
use crate::object_render_scene::text_scene::parent_chain::SceneParentChains;
use crate::object_render_scene::object_scene_producer_contour::batch::{
    legacy_rest, parent, prepare_layer,
};
use std::collections::BTreeMap;
use vello::kurbo::{Affine, BezPath, Shape};

fn affine(entry: &ChainEntry) -> Affine {
    let p = entry.pivot;
    let m = entry.mat;
    Affine::translate((p[0] + m.dx, p[1] + m.dy))
        * Affine::rotate(m.rot.to_radians())
        * Affine::scale_non_uniform(m.sx, m.sy)
        * Affine::translate((-p[0], -p[1]))
}
/// The pose a drag on the canvas is pulled back through: an axis scaled to 0 counts as unscaled, the rule of the baseline's inverse
/// (`m.sx || 1`, `invertMotionPoint` in motion.js).
fn drag_affine(entry: &ChainEntry) -> Affine {
    let unscaled = |s: f64| if s == 0. { 1. } else { s };
    let mut entry = *entry;
    (entry.mat.sx, entry.mat.sy) = (unscaled(entry.mat.sx), unscaled(entry.mat.sy));
    affine(&entry)
}
/// The affine the layer's parent chain applies to everything it holds (what a Text block or raster's stored space is posed by).
pub(crate) fn layer_chain(
    chains: &SceneParentChains,
    index: usize,
) -> Result<[f64; 6], &'static str> {
    let chain = chains.chain(index).map_err(|failure| failure.reason())?;
    Ok(chain.iter().fold(Affine::IDENTITY, |outer, entry| affine(entry) * outer).as_coeffs())
}
/// True when the record's layer has an active path-effect stack (what the editable read refuses, the hit-test listing leaves out).
pub(crate) fn has_path_fx(packet: &ObjectFramePacket, record: &ObjectRecord) -> bool {
    record_layer_has_active_path_fx(packet, record)
}
pub(crate) fn matrices(
    packet: &ObjectFramePacket,
    index: usize,
) -> Result<BTreeMap<usize, [f64; 6]>, &'static str> {
    layer_matrices(packet, index, None, false, None)
}
/// `chains`, the scene's chain owner, answers the pivot of an ancestor that holds Text or a component.
pub(crate) fn matrices_with_preview(
    packet: &ObjectFramePacket,
    index: usize,
    preview: Option<&ObjectRecord>,
    chains: Option<&SceneParentChains>,
) -> Result<BTreeMap<usize, [f64; 6]>, &'static str> {
    layer_matrices(packet, index, preview, false, chains)
}
/// #2372 hit-test listing of a layer that holds masks or path effects: they are no reason to refuse the layer (the editable read
/// still does), the listing names each mask and leaves a path-effect record out item by item.
pub(crate) fn matrices_hit(
    packet: &ObjectFramePacket,
    index: usize,
) -> Result<BTreeMap<usize, [f64; 6]>, &'static str> {
    layer_posed(packet, index, None, true, None).map(|(map, _)| map)
}
/// [`matrices_hit`] with the affine the layer's own Motion and parent chain apply to everything it holds (identity for a layer with no
/// Motion, no content bounds to pivot on, or no parent): what a pointer on the canvas is mapped through to reach a record's own space.
pub(crate) fn matrices_hit_posed(
    packet: &ObjectFramePacket,
    index: usize,
    chains: Option<&SceneParentChains>,
) -> Result<(BTreeMap<usize, [f64; 6]>, [f64; 6]), &'static str> {
    layer_posed(packet, index, None, true, chains)
}
fn layer_matrices(
    packet: &ObjectFramePacket,
    index: usize,
    preview: Option<&ObjectRecord>,
    hit: bool,
    chains: Option<&SceneParentChains>,
) -> Result<BTreeMap<usize, [f64; 6]>, &'static str> {
    layer_posed(packet, index, preview, hit, chains).map(|(map, _)| map)
}
fn layer_posed(
    packet: &ObjectFramePacket,
    index: usize,
    preview: Option<&ObjectRecord>,
    hit: bool,
    chains: Option<&SceneParentChains>,
) -> Result<(BTreeMap<usize, [f64; 6]>, [f64; 6]), &'static str> {
    let layer = &packet.source_layers()[index];
    // #2256: an entered component is listed like the scene, for Select (hit test) and for Direct Select (editable vertices) alike.
    if layer.three_d.value() == Some(&true)
        || layer.rig().is_some()
        || packet
            .duplicator_outputs()
            .iter()
            .any(|d| d.layer_index == index)
    {
        return Err("Subselect requires an ordinary undeformed 2D Drawing layer");
    }
    let sources: Vec<_> = packet
        .records()
        .filter(|s| s.source_layer_index() == index)
        .collect();
    let (poses, ancestors) = (BTreeMap::new(), parent::Ancestors::default());
    // Reuse the paint consumer's admission, including mixed geometry, parent blends and style limitations.
    if let Some(prepared) = prepare_layer(packet, index, &sources, &poses, chains, &ancestors)? {
        if prepared.iter().any(|v| v.refusal.is_some()) {
            return Err("Subselect layer paint consumer is unavailable");
        }
    }
    if packet.raster_records().any(|s| s.layer_index() == index)
        || packet.text_records().any(|s| s.layer_index() == index)
    {
        return Err("Subselect requires a complete native vector layer");
    }
    let mut rest = Vec::new();
    for source in &sources {
        record::admit_layer_for(packet.snapshot().document(), source.record(), layer, hit)
            .map_err(|_| "Subselect geometry consumer is unavailable")?;
        if !hit && (source.record().is_mask() || record_layer_has_active_path_fx(packet, source.record())) {
            return Err("Subselect mask or path effect is unavailable");
        }
        rest.push(if let Some(edited) = preview.filter(|r| r.target == source.record().target) {
            let points=record::paint_anchors(edited).map_err(|_| "Subselect preview geometry is unavailable")?;
            let segments=points.into_iter().map(|a| EvalSegment {point:a.point,handle_in:a.handle_in,handle_out:a.handle_out}).collect();
            let segments=crate::evaluation::object_vector_kernels::render_vector_eval::motion::apply_element_motion(packet.snapshot(),edited,packet.frame(),segments).map_err(|e|e.message())?;
            EvaluatedVector {source_object_index:source.source_object_index(),closed:edited.geometry.closed,segments}
        } else if is_vector_record(source.record()) {
            evaluate_record_rest_with_pose(packet, *source, None).map_err(|e| e.message())?
        } else {
            legacy_rest(packet, *source, None)?
        });
    }
    let target = PropertyHolderTarget {
        context_id: packet.context_id().into(),
        layer_uid: layer.layer_uid().into(),
        stroke_id: Presence::Missing,
    };
    let motion = packet
        .sampled_motion_values(&target)
        .map_err(|_| "Subselect Motion receipt is unavailable")?;
    let (mut outer, mut pose) = (Affine::IDENTITY, Affine::IDENTITY);
    if let Some(entry) =
        layer_chain_entry(&rest, &motion).map_err(|_| "Subselect layer bounds are unavailable")?
    {
        (outer, pose) = (affine(&entry), drag_affine(&entry));
    }
    let parents = parent::chain(packet, index, &poses, chains, &ancestors)?;
    // Admit the complete candidate through paint's own finite-coordinate checks,
    // not merely its affine coefficients (finite products can still overflow).
    let projected = transform_layer_2d(&rest, &motion)
        .map_err(|_| "Subselect preview layer projection is unavailable")?;
    parent::apply(&projected, &parents)?;
    for entry in parents {
        outer = affine(&entry) * outer;
        pose = drag_affine(&entry) * pose;
    }
    element_matrices(packet, sources, preview, outer).map(|map| (map, pose.as_coeffs()))
}

/// #2372 hit-test listing of a layer that also paints Text or raster items: its vectors take the pose of the union of all
/// of them, the chain those items use (the contour batch's `item_chain`), instead of a pose from the vectors alone.
pub(crate) fn hit_matrices(
    packet: &ObjectFramePacket,
    index: usize,
    chains: &SceneParentChains,
) -> Result<BTreeMap<usize, [f64; 6]>, &'static str> {
    shared_posed(packet, index, None, chains, true).map(|(map, _)| map)
}
/// [`hit_matrices`] with the layer's shared pose (see [`matrices_hit_posed`]).
pub(crate) fn hit_matrices_posed(
    packet: &ObjectFramePacket,
    index: usize,
    chains: &SceneParentChains,
) -> Result<(BTreeMap<usize, [f64; 6]>, [f64; 6]), &'static str> {
    shared_posed(packet, index, None, chains, true)
}
/// #2372 editable (Direct Select) listing of the VECTOR records of a layer that also paints Text or raster items. They take the
/// same shared chain as the hit-test listing, so the listing and the geometry agree; the image and text items are no vector
/// records, so they are never listed (nor editable), and every editable-scope refusal (component, 3D, rig, duplicator, mask,
/// path effects, paint-consumer limits) is kept.
pub(crate) fn mixed_matrices(
    packet: &ObjectFramePacket,
    index: usize,
    preview: Option<&ObjectRecord>,
    chains: &SceneParentChains,
) -> Result<BTreeMap<usize, [f64; 6]>, &'static str> {
    shared_posed(packet, index, preview, chains, false).map(|(map, _)| map)
}
fn shared_posed(
    packet: &ObjectFramePacket,
    index: usize,
    preview: Option<&ObjectRecord>,
    chains: &SceneParentChains,
    hit: bool,
) -> Result<(BTreeMap<usize, [f64; 6]>, [f64; 6]), &'static str> {
    let layer = &packet.source_layers()[index];
    if layer.three_d.value() == Some(&true)
        || layer.rig().is_some()
        || packet.duplicator_outputs().iter().any(|d| d.layer_index == index)
    {
        return Err("Subselect requires an ordinary undeformed 2D Drawing layer");
    }
    let sources: Vec<_> = packet.records().filter(|s| s.source_layer_index() == index).collect();
    // A mask is listed as a mask (#2372); a record that is neither a vector nor a solid fill still has no shared pose.
    if sources.iter().any(|s| !is_vector_record(s.record()) && s.record().family != "closed-solid-fill-cubic-path") {
        return Err("Subselect mask or path effect is unavailable");
    }
    if !hit {
        // A layer that paints only images or Text has no vertices to edit: it keeps the vector-layer refusal (#2372).
        if sources.is_empty() {
            return Err("Subselect requires a complete native vector layer");
        }
        // The editable read admits the vector records exactly as their paint does: with the shared item chain, so layer Motion
        // on a layer that also paints Text or images is admitted like the paint admits it.
        let poses = BTreeMap::new();
        if let Some(prepared) = prepare_layer(packet, index, &sources, &poses, Some(chains), &parent::Ancestors::default())? {
            if prepared.iter().any(|v| v.refusal.is_some()) {
                return Err("Subselect layer paint consumer is unavailable");
            }
        }
        for source in &sources {
            record::admit_layer(packet.snapshot().document(), source.record(), layer)
                .map_err(|_| "Subselect geometry consumer is unavailable")?;
            if source.record().is_mask() || record_layer_has_active_path_fx(packet, source.record()) {
                return Err("Subselect mask or path effect is unavailable");
            }
        }
    }
    // A vertex preview re-derives the layer's own pivot from its edited geometry, as the committed edit will (#2372).
    let chain = match preview {
        Some(edited) => chains.chain_with_preview(index, edited),
        None => chains.chain(index),
    }
    .map_err(|failure| failure.reason())?;
    let outer = chain.iter().fold(Affine::IDENTITY, |outer, entry| affine(entry) * outer);
    let pose = chain.iter().fold(Affine::IDENTITY, |pose, entry| drag_affine(entry) * pose);
    element_matrices(packet, sources, preview, outer).map(|map| (map, pose.as_coeffs()))
}

/// The objects of a layer a click can be mapped back to, by source index; what a scale of 0 flattens is missing.
pub(crate) fn hittable(packet: &ObjectFramePacket, index: usize, chains: &SceneParentChains) -> Result<BTreeMap<usize, [f64; 6]>, &'static str> {
    let items = packet.raster_records().any(|r| r.layer_index() == index) || packet.text_records().any(|r| r.layer_index() == index);
    if items { hit_matrices_posed(packet, index, chains) } else { matrices_hit_posed(packet, index, Some(chains)) }.map(|(map, _)| map)
}

/// Each record's own element Motion (pivot at its canonical cubic bounds) on top of the layer's `outer` pose.
fn element_matrices(
    packet: &ObjectFramePacket,
    sources: Vec<crate::object_frame_packet::ObjectFrameRecord<'_>>,
    preview: Option<&ObjectRecord>,
    outer: Affine,
) -> Result<BTreeMap<usize, [f64; 6]>, &'static str> {
    let mut result = BTreeMap::new();
    for source in sources {
        let record = preview
            .filter(|r| r.target == source.record().target)
            .unwrap_or_else(|| source.record());
        let target = PropertyHolderTarget {
            context_id: record.target.context_id.clone(),
            layer_uid: record.target.layer_uid.clone(),
            stroke_id: Presence::Present(record.target.stroke_id.clone()),
        };
        // Same pre-element geometry as paint, with errors retained as refusal.
        let posed = crate::evaluation::object_vector_kernels::render_vector_eval::painted_record(
            packet.snapshot(), record, &packet.source_layers()[source.source_layer_index()], packet.frame(),
        ).map_err(|e| e.message())?;
        let record = &posed;
        let mut matrix = outer;
        if let Some(mat) = packet
            .snapshot()
            .sampled_motion_2d(&target, f64::from(packet.frame()))
            .map_err(|_| "Subselect element Motion is unavailable")?
        {
            // The canonical cubic bounds are the element consumer's pivot before its own Motion.
            let points = record::paint_anchors(record)
                .map_err(|_| "Subselect geometry consumer is unavailable")?;
            let mut path = BezPath::new();
            if let Some(first) = points.first() {
                path.move_to((first.point[0], first.point[1]));
            }
            for i in 1..points.len() + usize::from(record.geometry.closed) {
                let a = &points[i - 1];
                let b = &points[i % points.len()];
                path.curve_to(
                    (a.point[0] + a.handle_out[0], a.point[1] + a.handle_out[1]),
                    (b.point[0] + b.handle_in[0], b.point[1] + b.handle_in[1]),
                    (b.point[0], b.point[1]),
                );
            }
            let c = path.bounding_box().center();
            matrix = outer
                * affine(&ChainEntry {
                    mat,
                    pivot: [c.x + mat.ax, c.y + mat.ay],
                });
        }
        let values = matrix.as_coeffs();
        let det = values[0] * values[3] - values[1] * values[2];
        if values.iter().any(|v| !v.is_finite()) || !det.is_finite() {
            return Err("Subselect transform is singular");
        }
        // Scaled to 0 there is no way back from a click to the record: it has no matrix, and nothing on the canvas to hit.
        if det.abs() < 1e-12 {
            continue;
        }
        result.insert(source.source_object_index(), values);
    }
    Ok(result)
}

/// Legacy unframed readers add this dense array to stored points. Publish it
/// only when that operation EXACTLY reproduces evaluated paint, including
/// topology/closure and unchanged handles. Frame-aware readers use paint once.
pub(crate) fn legacy_vertex_offsets(
    packet:&ObjectFramePacket, source:&ObjectRecord, painted:&ObjectRecord,
)->Result<Option<Vec<[f64;2]>>,&'static str> {
    if source.is_pressure_ribbon() || !is_vector_record(source)
        || source.geometry.closed!=painted.geometry.closed
        || source.geometry.segments.len()!=painted.geometry.segments.len() {return Ok(None)};
    let offsets=crate::evaluation::object_vector_kernels::render_vector_eval::vertex::vertex_offsets(packet.snapshot(),source,packet.frame()).map_err(|e|e.message())?;
    if !offsets.iter().any(|(i,p)|*i<source.geometry.segments.len()&&*p!=[0.,0.]) {return Ok(None)};
    let mut dense=vec![[0.,0.];source.geometry.segments.len()];
    for (i,offset) in offsets {if let Some(at)=dense.get_mut(i){*at=offset;}}
    for ((a,b),offset) in source.geometry.segments.iter().zip(&painted.geometry.segments).zip(&dense) {
        if a.point.x.as_f64().ok_or("Subselect source point is unavailable")?+offset[0]!=b.point.x.as_f64().ok_or("Subselect painted point is unavailable")? || a.point.y.as_f64().ok_or("Subselect source point is unavailable")?+offset[1]!=b.point.y.as_f64().ok_or("Subselect painted point is unavailable")?
            || [a.handle_in.x.as_f64(),a.handle_in.y.as_f64(),a.handle_out.x.as_f64(),a.handle_out.y.as_f64()]
                !=[b.handle_in.x.as_f64(),b.handle_in.y.as_f64(),b.handle_out.x.as_f64(),b.handle_out.y.as_f64()] {return Ok(None)};
    }
    Ok(Some(dense))
}

// Its support module (object_vector_edit_support.rs) drives the real history owner.
#[cfg(all(test, feature = "history"))]
#[path = "../tests/object_subselect_projection.rs"]
mod tests;
