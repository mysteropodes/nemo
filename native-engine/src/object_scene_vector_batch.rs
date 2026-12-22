//! Actual selected ordinary-vector batch before the existing contour/style compiler.
//! Retained owner numeric values feed the actual whole-layer geometry and parent stages.
use crate::evaluation::object_image_mesh_kernels::rig_pose_eval::{PosedStroke, RigPoseEvaluation};
use crate::evaluation::object_vector_kernels::render_vector_eval::{
    common_layer_motion_target_at, evaluate_record_rest_with_pose, is_vector_record,
    parent_blend_holder, EvaluatedVector,
};
use crate::evaluation::object_vector_kernels::render_vector_eval::params::legacy_record_rest;
use crate::evaluation::object_scene_style_kernels::object_scene_paint_pose::PaintPose;
use crate::object_frame_packet::projection::{
    apply_layer_entry, layer_chain_entry, project_layer_3d_bounded,
};
use crate::evaluation::object_vector_kernels::render_vector_eval::copies::copies_rest;
use crate::object_render_scene::duplicator_scene::host_pose::HostPose;
use crate::object_render_scene::text_scene::parent_chain::SceneParentChains;
use crate::object_frame_packet::SnapshotIndex;
use crate::object_frame_packet::{MotionValues, ObjectFramePacket, ObjectFrameRecord};
use crate::object_frame_packet::{Presence, PropertyHolderTarget};
use std::collections::BTreeMap;

#[path = "object_scene_vector_parent.rs"]
pub(crate) mod parent;

pub(super) struct PreparedVector {
    pub(super) geometry: EvaluatedVector,
    pub(super) layer_opacity: f64,
    pub(super) paint: PaintPose,
    refusal: Option<&'static str>,
}
#[derive(Default)]
pub(super) struct VectorBatches {
    vectors: BTreeMap<usize, PreparedVector>,
    errors: BTreeMap<usize, &'static str>,
    /// Parented layers of an entered component: `parent::entered_opacity`.
    entered: BTreeMap<usize, f64>,
}
impl VectorBatches {
    /// The layer opacity of a record this batch did not prepare.
    pub(super) fn layer_opacity(&self, packet: &ObjectFramePacket, layer: usize) -> Result<f64, &'static str> {
        match self.entered.get(&layer) {
            Some(opacity) => Ok(*opacity),
            None => packet.layer_opacity(layer).map_err(|_| "raw layer opacity is unavailable"),
        }
    }
    pub(super) fn check(&self, layer: usize) -> Result<(), &'static str> {
        match self.errors.get(&layer) {
            Some(reason) => Err(*reason),
            None => Ok(()),
        }
    }
    pub(super) fn get(
        &self,
        source: ObjectFrameRecord<'_>,
    ) -> Result<Option<&PreparedVector>, &'static str> {
        self.check(source.source_layer_index())?;
        let prepared = self.vectors.get(&source.source_object_index());
        match prepared.and_then(|p| p.refusal) {
            Some(reason) => Err(reason),
            None => Ok(prepared),
        }
    }
}

pub(crate) fn geometry_active(m: &MotionValues) -> bool {
    m.position != [0., 0.] || m.anchor != [0., 0.] || m.rotation != 0. || m.scale != [100., 100.]
}

pub(super) fn prepare(
    packet: &ObjectFramePacket,
    poses: &BTreeMap<usize, Result<RigPoseEvaluation, &'static str>>,
    chains: Option<&SceneParentChains>,
) -> VectorBatches {
    let mut layers: BTreeMap<usize, Vec<_>> = BTreeMap::new();
    for source in packet.records() {
        layers
            .entry(source.source_layer_index())
            .or_default()
            .push(source);
    }
    let mut result = VectorBatches::default();
    let ancestors = parent::Ancestors::default();
    for (index, sources) in layers {
        if packet.context_id() != "scene-root" {
            match parent::entered_opacity(packet, index) {
                Ok(opacity) => result.entered.extend(opacity.map(|opacity| (index, opacity))),
                Err(reason) => {
                    result.errors.insert(index, reason);
                }
            }
            continue;
        }
        match prepare_layer(packet, index, &sources, poses, chains, &ancestors) {
            Ok(Some(vectors)) => {
                for vector in vectors {
                    result
                        .vectors
                        .insert(vector.geometry.source_object_index, vector);
                }
            }
            // Nothing here to pose as one: each record keeps its own route, which moves it at most, with its own checks.
            Ok(None) => {}
            Err(reason) => {
                result.errors.insert(index, reason);
            }
        }
    }
    result
}

fn prepare_layer<'a>(
    packet: &'a ObjectFramePacket,
    index: usize,
    sources: &[ObjectFrameRecord<'_>],
    poses: &BTreeMap<usize, Result<RigPoseEvaluation, &'static str>>,
    chains: Option<&SceneParentChains>,
    ancestors: &parent::Ancestors<'a>,
) -> Result<Option<Vec<PreparedVector>>, &'static str> {
    let layer = packet
        .source_layers()
        .get(index)
        .ok_or("selected vector layer is unavailable")?;
    let target = PropertyHolderTarget {
        context_id: packet.context_id().to_owned(),
        layer_uid: layer.layer_uid().to_owned(),
        stroke_id: Presence::Missing,
    };
    let lookup = SnapshotIndex::of(packet.snapshot());
    let document = packet.snapshot().document();
    if lookup.holders(document, &target).any(parent_blend_holder) {
        return Err("multiple-parent blend awaits its actual layer contribution consumer");
    }
    let three_d = layer.three_d.value() == Some(&true);
    // Geometry needs only retained Pose3D here. Frame capture owns the original preceding2D
    // Motion evaluation/effects, including opacity, before3D suppresses its paint factor.
    let motion = if three_d {
        None
    } else {
        Some(
            packet
                .sampled_motion_values(&target)
                .map_err(|_| "pinned ordinary vector Motion values are unavailable")?,
        )
    };
    if packet
        .duplicator_outputs()
        .iter()
        .any(|copies| copies.layer_index == index)
    {
        return duplicated(packet, index, sources, chains, ancestors).map(Some);
    }
    let active = three_d || motion.as_ref().is_some_and(geometry_active);
    // Vectors that share a layer with Text or raster items take the pose of that union: the same chain those items use.
    let item_consumers = packet.raster_records().any(|s| s.layer_index() == index)
        || packet.text_records().any(|s| s.layer_index() == index);
    // A mask contour is a child of its layer in the baseline: it takes the same pose (or 3D projector) as the drawn paths and
    // counts in the bounds they turn about. Only its shape clips, so no paint refusal below applies to it.
    let record_mixed = sources.iter().any(|s| {
        (!is_vector_record(s.record()) && s.record().family != "closed-solid-fill-cubic-path")
            || (s.record().is_mask() && !is_vector_record(s.record()))
    });
    let item_chain = match chains {
        Some(chains) if item_consumers && !record_mixed && !three_d => Some(
            chains
                .chain(index)
                .map_err(|failure| failure.reason())?,
        ),
        _ => None,
    };
    let own_in_chain = motion.as_ref().is_some_and(geometry_active);
    let parents = match &item_chain {
        Some(chain) => chain[usize::from(own_in_chain).min(chain.len())..].to_vec(),
        None if three_d => Vec::new(),
        None => parent::chain(packet, index, poses, chains, ancestors)?,
    };
    // Keep the original no-geometry-Motion route and its per-record refusal/order behavior.
    // New expanded/defaulted holder shapes still need their actual receipt-backed consumer.
    let expanded = lookup.holders(document, &target).any(|h| {
        h.properties().iter().any(|p| {
            matches!(p.property(), "anchor" | "rotation" | "scale")
                || (matches!(p.property(), "position" | "opacity")
                    && p.expression.value().is_some_and(|e| e.enabled))
        })
    });
    // Identity Position still belongs to the admitted common consumer. Falling
    // back would ask the older vector-only path to validate unrelated authored
    // keys (including a legacy fill on a later frame of the same split piece).
    let common_position = (item_chain.is_some()
        || common_layer_motion_target_at(packet.snapshot(), &target))
        && lookup
            .holders(document, &target)
            .any(|h| h.properties().iter().any(|p| p.property() == "position"));
    if !active && !expanded && parents.is_empty() && !common_position {
        return Ok(None);
    }
    // A 3D layer that also holds still images or Text pivots around the union of its drawn geometry and its items (baseline
    // `userLayers[i].bounds`).
    let union_bounds = if three_d && item_consumers && !record_mixed {
        chains.and_then(|c| c.layer_bounds(index))
    } else {
        None
    };
    let mixed = (record_mixed || item_consumers) && item_chain.is_none() && union_bounds.is_none();
    // The original per-record producers already consume raw Position, including
    // mask curves. A union-bounds transform is unnecessary for translation; keep
    // that admitted route unless an expanded holder or parent needs this batch.
    if mixed && !three_d && !expanded && parents.is_empty() {
        return Ok(None);
    }
    if (active || !parents.is_empty()) && mixed {
        return Err(
            "layer Motion on mixed Text or raster geometry awaits one complete batch",
        );
    }
    let mut vectors = Vec::new();
    let mut refusals = Vec::new();
    let mut riding = Vec::new();
    for source in sources.iter().copied() {
        let record = source.record();
        // The paint style carries the layer pose (`PaintPose`): stroke width and gradient endpoints follow the same chain
        // as the path, and so do the dashes of a path the baseline strokes through its affine (`dashes_ride`). What stays
        // unjoined is a gradient whose Position is an expression (the raw translation port ignores it).
        // A gradient under 3D keeps its raw endpoints: the baseline projects the geometry only and leaves the paint alone.
        let refusal = if record.fill_gradient().is_some()
            && !three_d
            && !record.is_mask()
            && packet
                .snapshot()
                .document()
                .property_holders()
                .is_some_and(|holders| {
                    holders.iter().any(|h| {
                        h.target() == &target
                            && h.properties().iter().any(|p| {
                                p.property() == "position"
                                    && p.expression.value().is_some_and(|e| e.enabled)
                            })
                    })
                }) {
            Some("transformed vector gradient awaits the same evaluated paint consumer")
        } else {
            None
        };
        riding.push(!three_d && dashes_ride(record, packet, &lookup));
        refusals.push(refusal);
        let pose = match poses.get(&index) {
            Some(Ok(pose)) => pose
                .strokes
                .iter()
                .find(|s| s.stroke_id == record.target.stroke_id),
            Some(Err(reason)) => return Err(*reason),
            None => None,
        };
        vectors.push(if is_vector_record(record) {
            evaluate_record_rest_with_pose(packet, source, pose).map_err(|e| e.message())?
        } else {
            legacy_rest(packet, source, pose)?
        });
    }
    if vectors.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let (vectors, layer_opacity, paint) = if three_d {
        let pose = packet
            .sampled_pose_3d(&target)
            .map_err(|_| "pinned ordinary vector 3D values are unavailable")?
            .ok_or("stored threeD layer has no captured 3D pose")?;
        let (width, height) = packet
            .snapshot()
            .project()
            .ok_or("3D canvas metadata is unavailable")?
            .project()
            .canvas_dimensions();
        let extras = vec![None; vectors.len()];
        let vectors = project_layer_3d_bounded(
            &vectors,
            &pose,
            [f64::from(width), f64::from(height)],
            &extras,
            union_bounds.map(|r| crate::evaluation::property_projection_3d::Bounds {
                x: r.x0,
                y: r.y0,
                width: r.width(),
                height: r.height(),
            }),
        )
        .map_err(|_| "ordinary vector 3D batch projection refused its numeric inputs")?;
        // Original3D suppresses layer2D Motion, parent opacity and strokeScale.
        (vectors, 1., PaintPose::pinned())
    } else {
        let motion = motion
            .as_ref()
            .ok_or("ordinary vector Motion receipt is unavailable")?;
        let (entry, vectors) = match &item_chain {
            Some(chain) => {
                // The union pivot is already inside the shared chain; its first entry is this layer's own.
                let own = own_in_chain.then(|| chain[0]);
                (own, parent::apply(&vectors, chain)?)
            }
            None => {
                let entry = layer_chain_entry(&vectors, motion)
                    .map_err(|_| "ordinary vector Motion batch refused its numeric inputs")?;
                let vectors = apply_layer_entry(&vectors, entry)
                    .map_err(|_| "ordinary vector Motion batch refused its numeric inputs")?;
                (entry, parent::apply(&vectors, &parents)?)
            }
        };
        let opacity = parents
            .iter()
            .fold((motion.opacity / 100.).max(0.), |op, p| op * p.mat.op);
        if !opacity.is_finite() {
            return Err("parent opacity product is not finite");
        }
        (vectors, opacity, PaintPose::from_chain(entry, &parents))
    };
    Ok(Some(
        vectors
            .into_iter()
            .zip(refusals)
            .zip(riding)
            .map(|((geometry, refusal), riding)| PreparedVector {
                geometry,
                layer_opacity,
                paint: if riding { paint.clone().riding_dashes() } else { paint.clone() },
                refusal,
            })
            .collect(),
    ))
}

/// The drawings a shown duplicated layer copies. Its copies are painted in their place (`object_duplicator_scene.rs`); they keep
/// the pose of the layer, about the centre of the copies.
fn duplicated<'a>(
    packet: &'a ObjectFramePacket,
    index: usize,
    sources: &[ObjectFrameRecord<'_>],
    chains: Option<&SceneParentChains>,
    ancestors: &parent::Ancestors<'a>,
) -> Result<Vec<PreparedVector>, &'static str> {
    let copies = copies_rest(packet, index)?.unwrap_or_default();
    let pose = HostPose::of(packet, index, &copies, chains, ancestors)?;
    let rest = sources
        .iter()
        .map(|&source| {
            if is_vector_record(source.record()) {
                evaluate_record_rest_with_pose(packet, source, None).map_err(|e| e.message())
            } else {
                legacy_rest(packet, source, None)
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    let placed = pose.place(&rest)?;
    let prepared = |geometry| PreparedVector { geometry, layer_opacity: pose.opacity, paint: pose.paint.clone(), refusal: None };
    Ok(placed.into_iter().map(prepared).collect())
}

/// Whether the baseline strokes this path through its affine (`xformable`, engine-bridge.js): not one it rewrites point by point
/// each frame (vertex, trim, brush size and shape keys), nor one painted with a gradient, which it poses inline.
fn dashes_ride(record: &crate::object_frame_packet::ObjectRecord, packet: &ObjectFramePacket, lookup: &SnapshotIndex) -> bool {
    if !record.vector().and_then(|body| body.dash_array.value()).is_some_and(|dash| !dash.is_empty()) {
        return false; // No dash to scale.
    }
    let element = PropertyHolderTarget {
        context_id: record.target().context_id().to_owned(),
        layer_uid: record.target().layer_uid().to_owned(),
        stroke_id: Presence::Present(record.target().stroke_id().to_owned()),
    };
    let reshapes = |key: &str| ["vtx", "trim", "brushSize", "corner", "arc"].iter().any(|family| key.starts_with(family));
    record.fill_gradient().is_none()
        && !record.vector_ext.value().is_some_and(|ext| ext.stroke_gradient_along_path.value().is_some())
        && !lookup.holders(packet.snapshot().document(), &element).any(|h| h.properties().iter().any(|p| reshapes(p.property())))
}

/// Original closed SolidFill source and rig-topology admission before the common layer stage.
pub(super) fn legacy_rest(
    packet: &ObjectFramePacket,
    source: ObjectFrameRecord<'_>,
    pose: Option<&PosedStroke>,
) -> Result<EvaluatedVector, &'static str> {
    legacy_record_rest(packet, source.source_object_index(), source.record(), pose)
}

#[path = "object_scene_subselect_projection.rs"]
pub(crate) mod subselect;
