//! The raw layer Position consumer of the immutable vector evaluation join.
//!
//! Shape effects/rebuild run first, then the existing Motion segment transform.
//! This admits only root, ordinary vector-only layers. Other families, parents,
//! expressions and controls stay unavailable until their own producer consumes
//! them. Opacity remains the packet's existing paint-factor responsibility.
use crate::evaluation::motion_parent_chain::{motion_mat_from_values, transform_segments, Segment};
use crate::evaluation::object_vector_kernels::render_vector_eval::{EvalSegment, VectorEvalError};
use crate::object_document::object_group_kernels::object_boolean_ops::RingSeg;
use crate::object_document::object_group_kernels::object_fill_trace_ops::native::path;
use crate::object_document::{
    FrameScopeKind, ObjectDocument, ObjectRecord, Presence, PropertyHolder, PropertyHolderTarget,
    VECTOR_FAMILY,
};
use crate::object_frame_packet::{sample_property_raw, PropertySampleError};
use crate::revision::ObjectSnapshot;
use kurbo::Shape;

/// Element Motion is nested inside layer Motion, after the original path-FX
/// and parametric stages. Its pivot is the actual native cubic bounds centre.
pub(crate) fn apply_element_motion(
    snapshot: &ObjectSnapshot,
    record: &ObjectRecord,
    frame: u32,
    segments: Vec<EvalSegment>,
) -> Result<Vec<EvalSegment>, VectorEvalError> {
    let anchors: Vec<_> = segments.iter().map(|s| crate::evaluation::object_vector_kernels::object_path_effects_kernel::PathSegment {
        point: s.point, handle_in: Some(s.handle_in), handle_out: Some(s.handle_out),
    }).collect();
    let segments = crate::evaluation::object_vector_kernels::render_vector_eval::vertex::vertex_then_param(snapshot, record, &anchors, frame)?;
    apply_element_pose(snapshot, record, frame, segments)
}

pub(crate) fn apply_element_pose(
    snapshot: &ObjectSnapshot,
    record: &ObjectRecord,
    frame: u32,
    segments: Vec<EvalSegment>,
) -> Result<Vec<EvalSegment>, VectorEvalError> {
    let target = PropertyHolderTarget {
        context_id: record.target.context_id.clone(),
        layer_uid: record.target.layer_uid.clone(),
        stroke_id: Presence::Present(record.target.stroke_id.clone()),
    };
    let mat = snapshot
        .sampled_motion_2d(&target, f64::from(frame))
        .map_err(|error| VectorEvalError::Sample {
            property: "position",
            error,
        })?;
    let Some(mat) = mat else { return Ok(segments) };
    if segments.is_empty() {
        return Ok(segments);
    }
    let ring: Vec<_> = segments
        .iter()
        .map(|s| RingSeg {
            point: s.point,
            handle_in: s.handle_in,
            handle_out: s.handle_out,
        })
        .collect();
    let centre = path(&ring, record.geometry.closed).bounding_box().center();
    let input: Vec<_> = segments
        .iter()
        .map(|s| Segment {
            point: s.point,
            handle_in: Some(s.handle_in),
            handle_out: Some(s.handle_out),
        })
        .collect();
    transform_segments(&input, [centre.x + mat.ax, centre.y + mat.ay], &mat)
        .into_iter()
        .map(|s| {
            let output = EvalSegment {
                point: s.point,
                handle_in: s.handle_in.unwrap_or([0., 0.]),
                handle_out: s.handle_out.unwrap_or([0., 0.]),
            };
            if output
                .point
                .iter()
                .chain(&output.handle_in)
                .chain(&output.handle_out)
                .all(|v| v.is_finite())
            {
                Ok(output)
            } else {
                Err(VectorEvalError::NonFiniteInput)
            }
        })
        .collect()
}

pub(super) fn ordinary_root_layer(document: &ObjectDocument, target: &PropertyHolderTarget) -> bool {
    target.context_id() == "scene-root"
        && target.stroke_id().is_none()
        && document.layers().iter().any(|layer| {
            layer.layer_uid() == target.layer_uid()
                && !layer.is_effect_layer()
                && !layer.is_folder_layer()
                && layer.widget.value().is_none()
                && layer
                    .parent_layer_uid
                    .value()
                    .is_none_or(|parent| parent.is_none())
        })
}

fn vector_only_layer(document: &ObjectDocument, target: &PropertyHolderTarget) -> bool {
    let belongs = |record: &ObjectRecord| {
        record.target.context_id == target.context_id()
            && record.target.layer_uid == target.layer_uid()
    };
    let mut found = false;
    for record in document.objects().iter().filter(|record| belongs(record)) {
        found = true;
        if record.family != VECTOR_FAMILY
            || record.target.frame_scope.kind != FrameScopeKind::Authored
        {
            return false;
        }
    }
    // Position is not consumed by a raster/text producer merely because a
    // vector elsewhere in the same layer went through this evaluator.
    found
        && document.item_records().is_none_or(|items| {
            !items.targets().any(|item| {
                item.context_id() == target.context_id() && item.layer_uid() == target.layer_uid()
            })
        })
}

fn vector_layer_holder_consumed(document: &ObjectDocument, holder: &PropertyHolder) -> bool {
    let target = holder.target();
    ordinary_root_layer(document, target)
        && !holder.properties().is_empty()
        && holder.properties().iter().all(|property| {
            !property.expression.value().is_some_and(|code| code.enabled)
                && match property.property() {
                    "opacity" | "timeLinkInOffset" | "timeLinkOutOffset" => true,
                    "position" => {
                        vector_only_layer(document, target)
                            || contentless_unreferenced_layer(document, target)
                    }
                    "anchor" | "rotation" | "scale" => {
                        contentless_unreferenced_layer(document, target)
                    }
                    // A layer with nothing to place (Folder, Effect, widget, Null, empty drawing) has nothing for the 3D
                    // keys to move; the baseline `toggleLayer3D` takes on any layer and the document keeps rendering.
                    "positionZ" | "rotationX" | "rotationY" => {
                        crate::evaluation::object_vector_kernels::render_vector_eval::plain_empty_layer(
                            document,
                            target.layer_uid(),
                        )
                    }
                    _ => false,
                }
        })
}

/// True when another layer reads this layer's pose or paint: a parent, a matte or effect source, or a follow-path
/// target. Such a layer's transform reaches the frame through its dependents, so it is not free to ignore.
pub(super) fn layer_is_referenced(document: &ObjectDocument, uid: &str) -> bool {
    document.layers().iter().any(|other| other.parent_layer_uid.value().and_then(Option::as_deref) == Some(uid))
        || layer_is_sourced(document, uid)
}

/// `layer_is_referenced` by anything but a child: a matte or effect source, or a follow-path target.
pub(super) fn layer_is_sourced(document: &ObjectDocument, uid: &str) -> bool {
    document.layers().iter().any(|other| {
        other.matte_source_layer_uid.value().map(String::as_str) == Some(uid)
            || other
                .mattes_more
                .value()
                .is_some_and(|mattes| mattes.iter().any(|matte| matte.uid == uid))
            || other.effects_from.value().map(String::as_str) == Some(uid)
            || other
                .follow_path
                .value()
                .and_then(Option::as_ref)
                .is_some_and(|follow| follow.target_layer_uid() == uid)
    })
}

/// An ordinary root layer that paints nothing (no record, text/raster item or component instance) and that no other
/// layer, duplicator or effector reads. Its transform
/// cannot change a single pixel, so a holder carrying only transform keys is consumed by simply not being applied.
/// The first content record or the first dependent makes the keys unavailable again until their producer consumes them.
fn contentless_unreferenced_layer(document: &ObjectDocument, target: &PropertyHolderTarget) -> bool {
    let uid = target.layer_uid();
    ordinary_root_layer(document, target)
        && !document
            .objects()
            .iter()
            .any(|record| record.target.layer_uid == uid)
        && document
            .item_records()
            .is_none_or(|items| !items.targets().any(|item| item.layer_uid() == uid))
        && !layer_is_referenced(document, uid)
        && !document
            .component_set()
            .is_some_and(|set| set.instance(target.context_id(), uid).is_some())
        && document.duplicator_set().is_none()
}

/// A widget layer is an on-canvas editor of its own controls and never paints. Its holder is consumed when it holds
/// only those controls' values (plus inert opacity/time-link keys); its transform keys are consumed only while no
/// dependent layer inherits the pose. Expressions elsewhere read the controls through the Motion port, not this gate.
pub(super) fn widget_holder_consumed(document: &ObjectDocument, holder: &PropertyHolder) -> bool {
    let target = holder.target();
    let widget = target.context_id() == "scene-root"
        && target.stroke_id().is_none()
        && document.layers().iter().any(|layer| {
            layer.layer_uid() == target.layer_uid()
                && layer.widget.value().is_some()
                && !layer.is_effect_layer()
                && !layer.is_folder_layer()
        });
    widget
        && holder.properties().iter().all(|property| {
            let key = property.property();
            !property.expression.value().is_some_and(|code| code.enabled)
                && (holder
                    .controls
                    .value()
                    .is_some_and(|controls| controls.iter().any(|control| control.key == key))
                    || matches!(key, "opacity" | "timeLinkInOffset" | "timeLinkOutOffset")
                    || matches!(key, "position" | "anchor" | "rotation" | "scale")
                        && !layer_is_referenced(document, target.layer_uid()))
        })
}

/// True only for a real Text/raster consumer or one of its actual same-context
/// ancestors. This admits sampled inputs; the scene provider still proves the
/// complete chain, real bounds, cycle/depth/expressions and exact frame.
pub(crate) fn scene_consumer_uses_layer(
    document: &ObjectDocument,
    target: &PropertyHolderTarget,
) -> bool {
    if document.format_version() != 2
        || target.context_id() != "scene-root"
        || target.stroke_id().is_some()
    {
        return false;
    }
    let Some(context) = document.composition_order.value().and_then(|plan| {
        plan.contexts
            .iter()
            .find(|c| c.context_id == target.context_id())
    }) else {
        return false;
    };
    let Some(items) = document.item_records() else {
        return false;
    };
    items
        .targets()
        .filter(|item| item.context_id() == target.context_id())
        .any(|item| {
            let mut next = Some(item.layer_uid());
            let mut seen = std::collections::BTreeSet::new();
            let mut used = false;
            while let Some(uid) = next {
                if seen.len() > crate::evaluation::motion_parent_chain::CHAIN_NODE_LIMIT
                    || !seen.insert(uid)
                {
                    return false;
                }
                let Some(layer) = document.layers().iter().find(|l| l.layer_uid() == uid) else {
                    return false;
                };
                if !context.layers.iter().any(|l| l.layer_uid == uid) {
                    return false;
                }
                used |= uid == target.layer_uid();
                next = layer.parent_layer_uid.value().and_then(Option::as_deref);
            }
            used
        })
}

pub(super) fn layer_holder_consumed(document: &ObjectDocument, holder: &PropertyHolder) -> bool {
    // The immutable packet range reader consumes these nonanimatable inputs on
    // every root layer, including structural folders, before selecting content.
    let target = holder.target();
    if target.context_id() == "scene-root"
        && target.stroke_id().is_none()
        && document
            .layers()
            .iter()
            .any(|layer| layer.layer_uid() == target.layer_uid())
        && !holder.properties().is_empty()
        && holder.properties().iter().all(|property| {
            matches!(
                property.property(),
                "timeLinkInOffset" | "timeLinkOutOffset"
            ) && property.track.value().is_none()
                && !property.expression.value().is_some_and(|code| code.enabled)
        })
    {
        return true;
    }
    if vector_layer_holder_consumed(document, holder) {
        return true;
    }
    let target = holder.target();
    // The 3D keys of a layer with nothing to place (Folder, Effect, widget, Null, empty drawing): nothing for them to move.
    if target.context_id() == "scene-root"
        && target.stroke_id().is_none()
        && !holder.properties().is_empty()
        && holder.properties().iter().all(|p| {
            matches!(p.property(), "positionZ" | "rotationX" | "rotationY") && !p.expression.value().is_some_and(|c| c.enabled)
        })
        && crate::evaluation::object_vector_kernels::render_vector_eval::plain_empty_layer(document, target.layer_uid())
    {
        return true;
    }
    if !scene_consumer_uses_layer(document, target) || holder.properties().is_empty() {
        return false;
    }
    // The new provider transforms only Text/raster paints. A visible vector on
    // the same layer must never silently ignore rotation/scale/anchor/Position.
    let visible_vector = !layer_vectors_batchable(document, target)
        && document.layers().iter().any(|layer| {
            layer.layer_uid() == target.layer_uid()
                && crate::object_frame_packet::solo_view::layer_visible("scene-root", document.layers(), layer)
                && document.objects().iter().any(|record| {
                    record.target.context_id == target.context_id()
                        && record.target.layer_uid == target.layer_uid()
                })
        });
    holder.properties().iter().all(|property| {
        !property.expression.value().is_some_and(|code| code.enabled)
            && match property.property() {
                "opacity" | "timeLinkInOffset" | "timeLinkOutOffset" => true,
                "position" | "anchor" | "rotation" | "scale" => !visible_vector,
                _ => false,
            }
    })
}

/// Every object record the layer paints is an authored, non-mask vector or closed legacy record. The common vector batch
/// then moves them with the pivot and chain the layer's Text and raster items already use, so a layer that mixes the
/// families consumes its pose in all of them. A mask or any other record family keeps the explicit refusal.
pub(crate) fn layer_vectors_batchable(document: &ObjectDocument, target: &PropertyHolderTarget) -> bool {
    document
        .objects()
        .iter()
        .filter(|record| {
            record.target.context_id == target.context_id()
                && record.target.layer_uid == target.layer_uid()
        })
        .all(|record| {
            record.target.frame_scope.kind == FrameScopeKind::Authored
                && !record.is_mask()
                && matches!(
                    record.family.as_str(),
                    VECTOR_FAMILY | "closed-solid-fill-cubic-path"
                )
        })
}

/// Static parenting is consumed only by the exact ordinary common-layer batch.
/// Other visible contour/vector parents still refuse without a Motion holder.
pub(super) fn visible_vector_parents_supported(document: &ObjectDocument) -> bool {
    !document.layers().iter().any(|layer| {
        crate::object_frame_packet::solo_view::layer_visible("scene-root", document.layers(), layer)
            && layer.parent_layer_uid.value().is_some_and(Option::is_some)
            && !crate::evaluation::object_vector_kernels::render_vector_eval::common_layer_motion_target(document, &PropertyHolderTarget {
                context_id: "scene-root".into(), layer_uid: layer.layer_uid().to_owned(), stroke_id: Presence::Missing,
            })
            && document
                .objects()
                .iter()
                .any(|record| record.target.layer_uid == layer.layer_uid())
    })
}

/// No holder/Position means no transform, preserving every old float bit.
pub(super) fn apply_layer_position(
    snapshot: &ObjectSnapshot,
    record: &ObjectRecord,
    frame: u32,
    segments: Vec<EvalSegment>,
) -> Result<Vec<EvalSegment>, VectorEvalError> {
    apply_layer_position_with_consumption(snapshot, record, frame, segments, false)
}

/// Packet-owned seed and post-placement callers already fence record identity,
/// context and host against this packet. Reuse only its exact host output's
/// evaluated-key admission; layer Position stays RAW with its original guard.
pub(super) fn apply_duplicator_layer_position(
    packet: &crate::object_frame_packet::ObjectFramePacket,
    record: &ObjectRecord,
    layer_index: usize,
    segments: Vec<EvalSegment>,
) -> Result<Vec<EvalSegment>, VectorEvalError> {
    apply_layer_position_with_consumption(
        packet.snapshot(),
        record,
        packet.frame(),
        segments,
        packet.has_evaluated_duplicator_motion(layer_index),
    )
}

fn apply_layer_position_with_consumption(
    snapshot: &ObjectSnapshot,
    record: &ObjectRecord,
    frame: u32,
    segments: Vec<EvalSegment>,
    evaluated_duplicator: bool,
) -> Result<Vec<EvalSegment>, VectorEvalError> {
    let target = PropertyHolderTarget {
        context_id: record.target.context_id.clone(),
        layer_uid: record.target.layer_uid.clone(),
        stroke_id: Presence::Missing,
    };
    let index = crate::object_frame_packet::SnapshotIndex::of(snapshot);
    let Some(holder) = index.first_holder(snapshot.document(), &target) else {
        return Ok(segments);
    };
    if !holder
        .properties()
        .iter()
        .any(|property| property.property() == "position")
    {
        return Ok(segments);
    }
    let remaining = if evaluated_duplicator {
        crate::object_frame_packet::duplicators::remaining_holder_with_motion(
            snapshot.document(),
            holder,
            true,
        )
    } else {
        crate::object_frame_packet::duplicators::remaining_holder(snapshot.document(), holder)
    };
    let consumed_holder = remaining.as_ref().unwrap_or(holder);
    if holder
        .controls
        .value()
        .is_some_and(|controls| !controls.is_empty())
        || !vector_layer_holder_consumed(snapshot.document(), consumed_holder)
    {
        return Err(VectorEvalError::LayerMotionUnavailable);
    }
    let sampled =
        sample_property_raw(snapshot, &target, "position", f64::from(frame)).map_err(|error| {
            VectorEvalError::Sample {
                property: "position",
                error,
            }
        })?;
    let [dx, dy] = sampled.as_slice() else {
        return Err(VectorEvalError::Sample {
            property: "position",
            error: PropertySampleError::Unavailable,
        });
    };
    // Translation has no pivot dependence. The existing native Motion math
    // preserves its exact scale/rotate/translate and relative-handle order.
    let Some(mat) = motion_mat_from_values([*dx, *dy], [0., 0.], 0., [100., 100.], 100.) else {
        return Ok(segments);
    };
    let source: Vec<_> = segments
        .iter()
        .map(|segment| Segment {
            point: segment.point,
            handle_in: Some(segment.handle_in),
            handle_out: Some(segment.handle_out),
        })
        .collect();
    transform_segments(&source, [0., 0.], &mat)
        .into_iter()
        .map(|segment| {
            let out = EvalSegment {
                point: segment.point,
                handle_in: segment.handle_in.unwrap_or([0., 0.]),
                handle_out: segment.handle_out.unwrap_or([0., 0.]),
            };
            if out
                .point
                .iter()
                .chain(&out.handle_in)
                .chain(&out.handle_out)
                .any(|n| !n.is_finite())
            {
                Err(VectorEvalError::NonFiniteInput)
            } else {
                Ok(out)
            }
        })
        .collect()
}
