//! Actual static ordinary content ancestors at this packet's held source and evaluation frame.
//! No UI bounds, guest evaluation, new cache authority or synthetic parent pivot.
use crate::evaluation::motion_parent_chain::{
    apply_chain_to_segments, motion_mat_from_values, ChainEntry, Segment, CHAIN_NODE_LIMIT,
};
use crate::evaluation::object_image_mesh_kernels::rig_pose_eval::RigPoseEvaluation;
use crate::evaluation::object_vector_kernels::render_vector_eval::{
    ancestor_motion_target_at, common_layer_motion_target_at, evaluate_record_rest_with_pose, evaluate_vector_rest,
    is_vector_record, EvalSegment, EvaluatedVector,
};
use crate::object_frame_packet::projection::layer_bounds;
use crate::object_frame_packet::{ObjectFramePacket, ObjectFrameRecord, SnapshotIndex};
use crate::object_frame_packet::{Presence, PropertyHolderTarget};
use crate::object_render_scene::object_scene_producer_contour::batch::geometry_active;
use crate::evaluation::object_vector_kernels::render_vector_eval::params::legacy_record_rest;
use crate::object_render_scene::text_scene::parent_chain::{turned_rect, SceneParentChains};
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use vello::kurbo::Rect;

/// What the parent chains of one packet share, each part computed on first use: a parent's rest base serves all its
/// children. Valid for a single packet and its `poses`.
#[derive(Default)]
pub(crate) struct Ancestors<'a> {
    /// The first selected record of each document object, as `records().find` returned it.
    selected: OnceCell<Vec<Option<ObjectFrameRecord<'a>>>>,
    bases: RefCell<BTreeMap<usize, Result<[f64; 2], &'static str>>>,
}

impl<'a> Ancestors<'a> {
    fn selected(&self, packet: &'a ObjectFramePacket, object_index: usize) -> Option<ObjectFrameRecord<'a>> {
        let selected = self.selected.get_or_init(|| {
            let mut slots = vec![None; packet.snapshot().document().objects().len()];
            for source in packet.records() {
                if let Some(slot) = slots.get_mut(source.source_object_index()) {
                    slot.get_or_insert(source);
                }
            }
            slots
        });
        selected.get(object_index).copied().flatten()
    }

    fn base(
        &self,
        layer_index: usize,
        compute: impl FnOnce() -> Result<[f64; 2], &'static str>,
    ) -> Result<[f64; 2], &'static str> {
        if let Some(known) = self.bases.borrow().get(&layer_index) {
            return *known;
        }
        let base = compute();
        self.bases.borrow_mut().insert(layer_index, base);
        base
    }
}

/// The position of `uid` among `packet`'s source layers. The index maps the document's own layers; a component context
/// keeps the scan of its layers.
pub(crate) fn source_layer_index(packet: &ObjectFramePacket, lookup: &SnapshotIndex, uid: &str) -> Option<usize> {
    if std::ptr::eq(packet.source_layers(), packet.snapshot().document().layers()) {
        lookup.layer(uid)
    } else {
        packet.source_layers().iter().position(|l| l.layer_uid() == uid)
    }
}

/// `chains`, the scene's chain owner, knows the bounds of an ancestor's Text and placed component items; it is the same for every
/// call that shares `ancestors`.
pub(crate) fn chain<'a>(
    packet: &'a ObjectFramePacket,
    start: usize,
    poses: &BTreeMap<usize, Result<RigPoseEvaluation, &'static str>>,
    chains: Option<&SceneParentChains>,
    ancestors: &Ancestors<'a>,
) -> Result<Vec<ChainEntry>, &'static str> {
    let layer = packet
        .source_layers()
        .get(start)
        .ok_or("parent source layer is unavailable")?;
    let mut next = layer.pose_parent();
    let mut seen = BTreeSet::from([start]);
    let mut chain = Vec::new();
    let lookup = SnapshotIndex::of(packet.snapshot());
    while let Some(uid) = next {
        if seen.len() > CHAIN_NODE_LIMIT {
            return Err("ordinary vector parent chain exceeds64 ancestors");
        }
        let index = source_layer_index(packet, &lookup, uid)
            .ok_or("ordinary vector parent target is unavailable")?;
        if !seen.insert(index) {
            return Err("ordinary vector parent chain is cyclic");
        }
        let target = PropertyHolderTarget {
            context_id: packet.context_id().to_owned(),
            layer_uid: uid.to_owned(),
            stroke_id: Presence::Missing,
        };
        let layer = &packet.source_layers()[index];
        // A 3D ancestor contributes its 2D Motion like any other (baseline `computeMotionMat`).
        // An empty drawing ancestor contributes only its Motion, as a Null does (render_vector_eval_params.rs).
        let document = packet.snapshot().document();
        if !common_layer_motion_target_at(packet.snapshot(), &target)
            && !crate::evaluation::object_vector_kernels::render_vector_eval::params::empty_layer_motion_target(document, &target)
            && !ancestor_motion_target_at(packet.snapshot(), &target)
        {
            return Err("ordinary vector parent has no complete native content consumer");
        }
        let values = packet
            .sampled_motion_values(&target)
            .map_err(|_| "pinned ordinary parent Motion values are unavailable")?;
        if values
            .position
            .iter()
            .chain(&values.anchor)
            .chain(&values.scale)
            .chain([&values.rotation, &values.opacity])
            .any(|v| !v.is_finite())
        {
            return Err("ordinary parent Motion must be finite");
        }
        let canvas = packet
            .snapshot()
            .project()
            .map(|p| p.project().canvas_dimensions());
        let null_base = layer
            .null_pivot_base(canvas)
            .map_err(|_| "Null parent needs nullPos or retained project canvas")?;
        if let Some(mat) = motion_mat_from_values(
            values.position,
            values.anchor,
            values.rotation,
            values.scale,
            values.opacity,
        ) {
            let base = match null_base {
                Some(base) => base,
                None => ancestors.base(index, || {
                    let vectors = rest(packet, index, poses, ancestors)?;
                    let drawn = if vectors.is_empty() {
                        None
                    } else {
                        Some(
                            layer_bounds(&vectors)
                                .map_err(|_| "ordinary parent cubic bounds are unavailable")?
                                .ok_or("ordinary parent has no retained geometry pivot")?,
                        )
                    };
                    // Baseline Paper bounds of the ancestor take its images, glyphs and placed component items as well as its paths
                    // (the item chain's union).
                    let media = SceneParentChains::media_bounds(chains, packet, index)?;
                    let items = images(packet, index).into_iter().chain(media).reduce(|a, b| a.union(b));
                    Ok(match (drawn, items) {
                        (Some(b), None) => [b.x + b.width / 2., b.y + b.height / 2.],
                        (drawn, Some(r)) => {
                            let r = drawn.map_or(r, |b| r.union(Rect::new(b.x, b.y, b.x + b.width, b.y + b.height)));
                            [r.center().x, r.center().y]
                        }
                        // Nothing drawn on the ancestor at this frame: the baseline pivots about its empty Paper bounds, the origin.
                        (None, None) => [0., 0.],
                    })
                })?,
            };
            let pivot = [base[0] + mat.ax, base[1] + mat.ay];
            if !pivot.iter().all(|v| v.is_finite()) {
                return Err("ordinary parent pivot must be finite");
            }
            chain.push(ChainEntry { mat, pivot });
        }
        next = layer.pose_parent();
    }
    Ok(chain)
}

/// The union of the still images the ancestor holds at its held frame (`ancestor_motion_target_at` admits plain ones only).
fn images(packet: &ObjectFramePacket, layer_index: usize) -> Option<Rect> {
    let layer = &packet.source_layers()[layer_index];
    let frame = packet.source_frame_for_layer(layer_index)?;
    packet
        .snapshot()
        .document()
        .item_records()?
        .raster_entries()
        .iter()
        .filter(|e| {
            e.target.context_id() == packet.context_id()
                && e.target.layer_uid() == layer.layer_uid()
                && e.target.scope_kind() == packet.scope_kind()
                && e.target.frame() == frame
        })
        .map(|e| {
            let r = e.item.display_rect();
            turned_rect(r.x, r.y, r.width, r.height, r.rotation)
        })
        .reduce(|a, b| a.union(b))
}

pub(crate) fn rest<'a>(
    packet: &'a ObjectFramePacket,
    layer_index: usize,
    poses: &BTreeMap<usize, Result<RigPoseEvaluation, &'static str>>,
    ancestors: &Ancestors<'a>,
) -> Result<Vec<EvaluatedVector>, &'static str> {
    let layer = &packet.source_layers()[layer_index];
    // A duplicated layer shows its copies: the baseline bounds are the union of all of them.
    if let Some(copies) = crate::evaluation::object_vector_kernels::render_vector_eval::copies::copies_rest(packet, layer_index)? {
        return Ok(copies);
    }
    // Before its first key the ancestor shows nothing: empty Paper bounds, as for a blank frame.
    let Some(frame) = packet.source_frame_for_layer(layer_index) else {
        return Ok(Vec::new());
    };
    let posed = match poses.get(&layer_index) {
        Some(Ok(pose)) => Some(pose),
        Some(Err(reason)) => return Err(*reason),
        None if layer.rig().is_some() => {
            return Err("hidden rig parent needs its actual stored pose consumer")
        }
        None => None,
    };
    let mut result = Vec::new();
    let document = packet.snapshot().document();
    let lookup = SnapshotIndex::of(packet.snapshot());
    for (index, record) in lookup
        .layer_object_indices(packet.context_id(), layer.layer_uid())
        .iter()
        .map(|&index| (index, &document.objects()[index]))
        .filter(|(_, r)| {
            &r.target.frame_scope.kind == packet.scope_kind() && r.target.frame_scope.frame == frame
        })
    {
        let pose = posed.and_then(|p| {
            p.strokes
                .iter()
                .find(|s| s.stroke_id == record.target.stroke_id)
        });
        let vector = if is_vector_record(record) {
            match ancestors.selected(packet, index) {
                Some(source) => evaluate_record_rest_with_pose(packet, source, pose),
                None => evaluate_vector_rest(packet.snapshot(), index, packet.frame()),
            }
            .map_err(|e| e.message())?
        } else {
            legacy_record_rest(packet, index, record, pose)?
        };
        result.push(vector);
    }
    Ok(result)
}

pub(crate) fn apply(
    vectors: &[EvaluatedVector],
    chain: &[ChainEntry],
) -> Result<Vec<EvaluatedVector>, &'static str> {
    if chain.is_empty() {
        return Ok(vectors.to_vec());
    }
    vectors
        .iter()
        .map(|vector| {
            let input = vector
                .segments
                .iter()
                .map(|s| Segment {
                    point: s.point,
                    handle_in: Some(s.handle_in),
                    handle_out: Some(s.handle_out),
                })
                .collect::<Vec<_>>();
            let result = EvaluatedVector {
                source_object_index: vector.source_object_index,
                closed: vector.closed,
                segments: apply_chain_to_segments(&input, chain)
                    .into_iter()
                    .map(|s| EvalSegment {
                        point: s.point,
                        handle_in: s.handle_in.unwrap_or([0., 0.]),
                        handle_out: s.handle_out.unwrap_or([0., 0.]),
                    })
                    .collect(),
            };
            // Reuse the same absolute-handle and finite cubic validation as the actual own-layer stage.
            layer_bounds(std::slice::from_ref(&result))
                .map_err(|_| "parent-transformed cubic coordinates are not finite")?;
            Ok(result)
        })
        .collect()
}

/// The opacity a parented layer of an ENTERED component draws with, its own times its ancestors'; `None` without a parent.
/// The baseline swaps the component's layers in for the scene's (`enterSymbol`), so `parentChainMats` applies there too. A
/// component stores layer opacity and no other Motion (`component_holder_consumed`), so an ancestor that would move the
/// drawing is refused. The placed instance reads no inner parent and does not come here.
pub(super) fn entered_opacity(packet: &ObjectFramePacket, index: usize) -> Result<Option<f64>, &'static str> {
    let layers = packet.source_layers();
    let lookup = SnapshotIndex::of(packet.snapshot());
    let mut next = layers.get(index).and_then(|l| l.pose_parent());
    if next.is_none() {
        return Ok(None);
    }
    let mut opacity = packet.layer_opacity(index).map_err(|_| "raw layer opacity is unavailable")?;
    let mut seen = BTreeSet::from([index]);
    while let Some(uid) = next {
        let at = source_layer_index(packet, &lookup, uid).ok_or("component parent target is unavailable")?;
        if !seen.insert(at) || seen.len() > CHAIN_NODE_LIMIT + 1 {
            return Err("component parent chain is cyclic or exceeds 64 ancestors");
        }
        let target = PropertyHolderTarget {
            context_id: packet.context_id().to_owned(),
            layer_uid: uid.to_owned(),
            stroke_id: Presence::Missing,
        };
        let values = packet
            .sampled_motion_values(&target)
            .map_err(|_| "pinned component parent Motion values are unavailable")?;
        if geometry_active(&values) {
            return Err("component parent geometry Motion awaits its entered-component consumer");
        }
        opacity *= (values.opacity / 100.).max(0.);
        next = layers[at].pose_parent();
    }
    if !opacity.is_finite() {
        return Err("parent opacity product is not finite");
    }
    Ok(Some(opacity))
}
