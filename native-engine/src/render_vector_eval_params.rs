//! Parametric side of the vector evaluation join (G22, #2107, leaf L01-H): the stored `paramShape` record read as the
//! L01-B kernel's `ParamShape`, the animated parameters of the stroke's element holder sampled with the D11 raw sampler,
//! and the predicate that says a holder table is fully consumed by this join.
//!
//! A parameter is animated exactly when its holder property has a non-empty track (`isAnimated` = `hasKeys`); a track with
//! zero keys, a static value or the catalog default never counts, and an unkeyed parameter falls back to the STORED
//! `paramShape` member (`cv(key, fallback)`). Only the keys of the shape's own kind are read (`hasParamShapeMotionFor`).
use crate::evaluation::object_vector_kernels::object_parametric_geometry::boxed::{
    AnimatedParams, ParamShape, ParamShapeKind,
};
use crate::evaluation::object_vector_kernels::render_vector_eval::{
    finite, record_layer_has_active_path_fx, EvalSegment, EvaluatedVector, VectorEvalError,
};
use crate::object_document::{
    FrameScopeKind, ObjectDocument, ObjectRecord, ParamShape as ParamShapeRecord, Presence,
    PropertyHolder, PropertyHolderTarget, VECTOR_FAMILY,
};
use crate::object_frame_packet::{sample_property_raw, PropertySampleError};
use crate::object_frame_packet::SnapshotIndex;
use crate::revision::ObjectSnapshot;
use serde_json::Number;

const RECT_KEYS: [&str; 4] = ["cornerTL", "cornerTR", "cornerBR", "cornerBL"];
const ELLIPSE_KEYS: [&str; 3] = ["arcStart", "arcSweep", "arcInner"];
const STAR_KEYS: [&str; 2] = ["starInner", "starCorner"];

/// The Motion properties the rebuild of a shape of this kind reads.
pub(crate) fn keys_of(kind: ParamShapeKind) -> &'static [&'static str] {
    match kind {
        ParamShapeKind::Rect => &RECT_KEYS,
        ParamShapeKind::Ellipse => &ELLIPSE_KEYS,
        ParamShapeKind::Star => &STAR_KEYS,
    }
}

fn member(slot: &Presence<Number>) -> Result<Option<f64>, VectorEvalError> {
    slot.value().map(finite).transpose()
}

/// The stored declared intent of a record as the kernel reads it; `None` for a record without a `paramShape`.
pub(crate) fn shape_of(record: &ObjectRecord) -> Result<Option<ParamShape>, VectorEvalError> {
    let Some(stored) = record
        .vector_ext
        .value()
        .and_then(|ext| ext.param_shape.value())
    else {
        return Ok(None);
    };
    kernel_shape(stored).map(Some)
}

fn kernel_shape(stored: &ParamShapeRecord) -> Result<ParamShape, VectorEvalError> {
    match stored.kind.as_str() {
        "rect" => Ok(ParamShape::Rect {
            tl: member(&stored.tl)?,
            tr: member(&stored.tr)?,
            br: member(&stored.br)?,
            bl: member(&stored.bl)?,
        }),
        "ellipse" => Ok(ParamShape::Ellipse {
            start_angle: member(&stored.start_angle)?,
            sweep: member(&stored.sweep)?,
            inner_radius: member(&stored.inner_radius)?,
        }),
        "star" => Ok(ParamShape::Star {
            point_count: member(&stored.point_count)?,
            inner_ratio: member(&stored.inner_ratio)?,
            corner_radius: member(&stored.corner_radius)?,
        }),
        _ => Err(VectorEvalError::UnknownShapeKind),
    }
}

/// The animated tracks of the record's element holder sampled at `frame`; `None` for an unkeyed parameter.
pub(crate) fn animated_params(
    snapshot: &ObjectSnapshot,
    record: &ObjectRecord,
    kind: ParamShapeKind,
    frame: f64,
) -> Result<AnimatedParams, VectorEvalError> {
    let target = PropertyHolderTarget {
        context_id: record.target.context_id.clone(),
        layer_uid: record.target.layer_uid.clone(),
        stroke_id: Presence::Present(record.target.stroke_id.clone()),
    };
    let index = crate::object_frame_packet::SnapshotIndex::of(snapshot);
    let holder = index.first_holder(snapshot.document(), &target);
    let sample = |property: &'static str| track_value(snapshot, &target, holder, property, frame);
    let mut animated = AnimatedParams::default();
    match kind {
        ParamShapeKind::Rect => {
            animated.corner_tl = sample("cornerTL")?;
            animated.corner_tr = sample("cornerTR")?;
            animated.corner_br = sample("cornerBR")?;
            animated.corner_bl = sample("cornerBL")?;
        }
        ParamShapeKind::Ellipse => {
            animated.arc_start = sample("arcStart")?;
            animated.arc_sweep = sample("arcSweep")?;
            animated.arc_inner = sample("arcInner")?;
        }
        ParamShapeKind::Star => {
            animated.star_inner = sample("starInner")?;
            animated.star_corner = sample("starCorner")?;
        }
    }
    Ok(animated)
}

/// `isAnimated(holder, key) ? valueAtFrame(holder, key, frame)[0] : unkeyed`.
fn track_value(
    snapshot: &ObjectSnapshot,
    target: &PropertyHolderTarget,
    holder: Option<&PropertyHolder>,
    property: &'static str,
    frame: f64,
) -> Result<Option<f64>, VectorEvalError> {
    let record = holder.and_then(|holder| {
        holder
            .properties()
            .iter()
            .find(|record| record.property() == property)
    });
    let keyed = record.is_some_and(|record| {
        record
            .track
            .value()
            .is_some_and(|track| !track.keys.is_empty())
    });
    if !keyed {
        return Ok(None);
    }
    if record.is_some_and(|record| record.expression.value().is_some_and(|code| code.enabled)) {
        return Err(VectorEvalError::ExpressionUnavailable { property });
    }
    let values = sample_property_raw(snapshot, target, property, frame)
        .map_err(|error| VectorEvalError::Sample { property, error })?;
    values
        .first()
        .copied()
        .map(Some)
        .ok_or(VectorEvalError::Sample {
            property,
            error: PropertySampleError::Unavailable,
        })
}

/// Content-free static Nulls may supply an ancestor pose, never a paint item.
/// Match the existing parent consumer's unsupported-context checks.
pub(crate) fn null_layer_motion_target(
    document: &ObjectDocument,
    target: &PropertyHolderTarget,
) -> bool {
    motion_only_kind(document, target, true) && holds_nothing(document, target)
}

/// A drawing layer with nothing on it (no record, item or component instance in any frame) may supply an
/// ancestor pose like a Null: the baseline `legacyParentChainMats` composes its Motion around its empty Paper bounds, so a
/// layer parented to a freshly added layer keeps rendering. So does one parented to a layer that never draws (a guide, an effect
/// layer, a widget: `getEffectiveStrokes` answers an empty list for them). Never a paint item of its own: a duplicated layer without a
/// drawing shows copies of other layers (Object mode), which its copies' own evaluation places.
pub(crate) fn empty_layer_motion_target(
    document: &ObjectDocument,
    target: &PropertyHolderTarget,
) -> bool {
    empty_drawing_kind(document, target) && holds_nothing(document, target)
}

/// `empty_layer_motion_target` through the lookups of the document.
pub(crate) fn empty_layer_motion_target_at(document: &ObjectDocument, target: &PropertyHolderTarget, index: &SnapshotIndex) -> bool {
    index.layer_object_indices(target.context_id(), target.layer_uid()).is_empty()
        && !index.layer_has_items(target.context_id(), target.layer_uid())
        && index.layer(target.layer_uid()).is_some_and(|at| motion_only(document, target, &document.layers()[at], false))
}

/// A layer whose only content is its own records and items: not a Null or folder, no component instance or rig.
/// When nothing of it is held at a frame, its baseline pivot is the origin (empty Paper bounds); any other kind keeps its own
/// pivot rule.
pub(crate) fn empty_drawing_kind(document: &ObjectDocument, target: &PropertyHolderTarget) -> bool {
    motion_only_kind(document, target, false)
}

fn holds_nothing(document: &ObjectDocument, target: &PropertyHolderTarget) -> bool {
    !document.objects().iter().any(|r| {
        r.target.context_id == target.context_id() && r.target.layer_uid == target.layer_uid()
    }) && document.item_records().is_none_or(|items| {
        !items.targets().any(|t| {
            t.context_id() == target.context_id() && t.layer_uid() == target.layer_uid()
        })
    })
}

fn motion_only_kind(document: &ObjectDocument, target: &PropertyHolderTarget, null: bool) -> bool {
    document
        .layers()
        .iter()
        .find(|l| l.layer_uid() == target.layer_uid())
        .is_some_and(|layer| motion_only(document, target, layer, null))
}

pub(super) fn motion_only(document: &ObjectDocument, target: &PropertyHolderTarget, layer: &crate::object_document::ObjectLayer, null: bool) -> bool {
    if document.format_version() != 2
        || target.context_id() != "scene-root"
        || target.stroke_id().is_some()
    {
        return false;
    }
    let kind = if null {
        layer.is_null_layer()
    } else {
        !layer.is_null_layer()
            && !layer.is_folder_layer()
            && document.component_set().is_none_or(|set| set.instance(target.context_id(), target.layer_uid()).is_none())
    };
    kind
        && (!null || (!layer.is_effect_layer() && layer.widget.value().is_none()))
        && layer.groups.value().is_none()
        && layer.rig.value().is_none()
        && !layer.folder_id.value().is_some_and(Option::is_some)
        && !layer.follow_path.value().is_some_and(Option::is_some)
        // #2257: a FOLDER (a Null kind) carries its own effect stack (`sceneEffectsOf`, the borrowed one included), which the
        // layered join applies to the flattened group; the baseline ignores a folder's blend and matte, so they are inert.
        // Nor does a layer with nothing to paint give them anything to apply to.
        && (!null || layer.is_folder_layer()
            || (!layer.blend_mode().is_some_and(|v| v != "normal")
                && layer.blend_keys.value().is_none()
                && !layer.matte_mode().is_some_and(|v| v != "none")
                && layer.matte_source_layer_uid.value().is_none()
                && !layer.mattes_more.value().is_some_and(|v| !v.is_empty())
                && !layer.effects.value().is_some_and(|v| !v.is_empty())
                && layer.effects_from.value().is_none()))
        && !layer
            .path_fx()
            .is_some_and(|fx| fx.iter().any(|f| f.enabled_flag() != Some(false)))
        && (!null || document.duplicator_set().is_none_or(|set| set.duplicator(target.context_id(), target.layer_uid()).is_none()))
        && !crate::evaluation::object_vector_kernels::render_vector_eval::has_unjoined_parent_blend(
            document, target,
        )
}

/// An ordinary drawing layer (`empty_drawing_kind`) of which no record, copy or item is held at the packet's frame: the parent
/// chains pivot it about the origin (the baseline empty Paper bounds). Shared by the scene parent chain and the Motion box read.
pub(crate) fn empty_drawing_at_frame(packet: &crate::object_frame_packet::ObjectFramePacket, layer: usize) -> bool {
    let Some(source) = packet.source_layers().get(layer) else {
        return false;
    };
    let (uid, document) = (source.layer_uid(), packet.snapshot().document());
    let target = PropertyHolderTarget {
        context_id: packet.context_id().to_owned(),
        layer_uid: uid.to_owned(),
        stroke_id: Presence::Missing,
    };
    let held = |t: &crate::object_document::ObjectTarget| {
        t.layer_uid() == uid
            && t.context_id() == packet.context_id()
            && t.scope_kind() == packet.scope_kind()
            && packet.source_frame_for_layer(layer) == Some(t.frame())
    };
    if let Ok(Some(copies)) = packet.layer_copies(layer) {
        return copies.output.copies.is_empty();
    }
    empty_drawing_kind(document, &target)
        && !document.objects().iter().any(|r| held(r.target()))
        && document.item_records().is_none_or(|items| !items.targets().any(held))
}

/// The rest contour of an original closed SolidFill record (`closed-solid-fill-cubic-path`), or its rig pose: the geometry the
/// vector batch draws and the parent chains pivot about. Shared by the render scene and the Motion box read.
pub(crate) fn legacy_record_rest(
    packet: &crate::object_frame_packet::ObjectFramePacket,
    source_index: usize,
    record: &ObjectRecord,
    pose: Option<&crate::evaluation::object_image_mesh_kernels::rig_pose_eval::PosedStroke>,
) -> Result<EvaluatedVector, &'static str> {
    if record_layer_has_active_path_fx(packet, record) {
        return Err("layer path effects on a legacy record await the vector join");
    }
    // Field access is confined to the original record returned by the admitted
    // evaluation port. No document lookup or second source authority exists.
    let geometry = &record.geometry;
    if record.family != "closed-solid-fill-cubic-path"
        || geometry.kind != "cubic-path"
        || !geometry.closed
        || geometry.coordinate_space != "document-world"
        || geometry.handle_space != "relative"
    {
        return Err("packet geometry has no admitted contour representation");
    }
    let number = |value: &serde_json::Number| {
        value
            .as_f64()
            .filter(|n| n.is_finite())
            .ok_or("packet geometry coordinates must be finite f64 values")
    };
    let segments = geometry
        .segments
        .iter()
        .map(|segment| {
            Ok(EvalSegment {
                point: [number(&segment.point.x)?, number(&segment.point.y)?],
                handle_in: [number(&segment.handle_in.x)?, number(&segment.handle_in.y)?],
                handle_out: [
                    number(&segment.handle_out.x)?,
                    number(&segment.handle_out.y)?,
                ],
            })
        })
        .collect::<Result<Vec<_>, &'static str>>()?;
    if pose.is_some_and(|pose| {
        pose.stroke_id != record.target.stroke_id
            || pose.closed != geometry.closed
            || pose.segments.len() != geometry.segments.len()
    }) {
        return Err("rig pose topology differs from the selected stored path");
    }
    let segments = match pose {
        Some(pose) => pose
            .segments
            .iter()
            .map(|segment| EvalSegment {
                point: segment.point,
                handle_in: segment.handle_in,
                handle_out: segment.handle_out,
            })
            .collect(),
        None => segments,
    };
    Ok(EvaluatedVector {
        source_object_index: source_index,
        closed: true,
        segments,
    })
}

/// True when every property holder of the document is one this join consumes: an element holder of a stroke whose every
/// authored record is a vector record with a `paramShape`, holding only keys of that shape's kind, no enabled expression
/// and no expression controls. Ordinary root layer holders admit raw opacity; Position is additionally
/// consumed only where every content record is a vector reaching the Motion join (no raster/text siblings).
/// Text/raster layer poses and their actual ancestors use the scene parent consumer.
/// Visible vector parents, unsupported properties and expressions remain unavailable.
pub(crate) fn holders_fully_consumed(document: &ObjectDocument) -> bool {
    holders_consumed(document, false)
}

/// The owner frame route supplies the real evaluated duplicator/effector port.
/// All other holders, expression families and paint boundaries stay strict.
pub(crate) fn holders_fully_consumed_with_motion(document: &ObjectDocument) -> bool {
    holders_consumed(document, true)
}
fn holders_consumed(document: &ObjectDocument, evaluated: bool) -> bool {
    if !crate::evaluation::object_vector_kernels::render_vector_eval::links::visible_links_drawable(document) {
        return false;
    }
    document.property_holders().is_none_or(|holders| {
        let authored = AuthoredRecords::of(document);
        holders.iter().all(|holder| {
            let remaining = if evaluated {
                crate::object_frame_packet::duplicators::remaining_holder_with_motion(
                    document, holder, true,
                )
            } else {
                crate::object_frame_packet::duplicators::remaining_holder(document, holder)
            };
            let remaining = crate::object_frame_packet::motion_receipts::remaining_holder(
                document,
                remaining.as_ref().unwrap_or(holder),
                evaluated,
            )
            .or(remaining);
            match remaining {
                // A widget keeps its controls beside the pose its children just consumed; they never paint.
                Some(ref remaining) if remaining.properties().is_empty() => {
                    remaining.controls.value().is_none_or(|controls| controls.is_empty())
                        || crate::evaluation::object_vector_kernels::render_vector_eval::motion::widget_holder_consumed(document, remaining)
                }
                Some(ref remaining) => holder_consumed(document, &authored, remaining),
                None => holder_consumed(document, &authored, holder),
            }
        })
    })
}

/// The document's authored records grouped by stroke id, in document order: one pass instead of one scan of every
/// record per element holder.
pub(crate) struct AuthoredRecords<'a>(std::collections::HashMap<&'a str, Vec<&'a ObjectRecord>>);

impl<'a> AuthoredRecords<'a> {
    pub(crate) fn of(document: &'a ObjectDocument) -> Self {
        let mut map = std::collections::HashMap::<_, Vec<_>>::new();
        for record in document.objects() {
            if record.target.frame_scope.kind == FrameScopeKind::Authored {
                map.entry(record.target.stroke_id.as_str()).or_default().push(record);
            }
        }
        Self(map)
    }

    /// The authored records of `stroke` on `target`'s context and layer.
    pub(crate) fn of_stroke<'s>(
        &'s self,
        target: &'s PropertyHolderTarget,
        stroke: &str,
    ) -> impl Iterator<Item = &'a ObjectRecord> + 's {
        self.0.get(stroke).map_or(&[][..], Vec::as_slice).iter().copied().filter(|record| {
            record.target.context_id == target.context_id() && record.target.layer_uid == target.layer_uid()
        })
    }
}

/// A root component instance keeps its own layer Motion (`convertLayerToComponent` leaves `ld.motion` on the instance and
/// `buildSceneJson` moves the placed shapes by the full `motionMat`). The placed-component paint applies its sampled
/// Position, Anchor, Rotation and Scale about the placed bounds, then the instance's ancestors, and a layer parented to it turns
/// about the same bounds (object_component_host_pose.rs). A 3D instance, 3D keys, expressions, an ancestor that cannot pose it or
/// a layer that uses the instance as a matte, effect or path source stay unavailable until their provider exists.
fn component_host_holder_consumed(document: &ObjectDocument, holder: &PropertyHolder) -> bool {
    use crate::evaluation::object_vector_kernels::render_vector_eval::{ancestor_layer_motion_target, motion::layer_is_sourced};
    let target = holder.target();
    if document
        .component_set()
        .and_then(|set| set.instance(target.context_id(), target.layer_uid()))
        .is_none()
    {
        return false;
    }
    // Base nulls `motionMat` for a 3D layer; a 3D instance has no projected placement here yet.
    let three_d = document
        .layers()
        .iter()
        .any(|layer| layer.layer_uid() == target.layer_uid() && layer.three_d.value() == Some(&true));
    !three_d
        && ancestor_layer_motion_target(document, target)
        && !layer_is_sourced(document, target.layer_uid())
        && holder.controls.value().is_none_or(|controls| controls.is_empty())
        && !holder.properties().is_empty()
        && holder.properties().iter().all(|property| {
            let drawn = matches!(
                property.property(),
                "position" | "anchor" | "rotation" | "scale" | "opacity" | "timeLinkInOffset" | "timeLinkOutOffset"
            );
            drawn && !property.expression.value().is_some_and(|code| code.enabled)
        })
}

fn holder_consumed(document: &ObjectDocument, authored: &AuthoredRecords, holder: &PropertyHolder) -> bool {
    if crate::object_document::bitmap_brush::trim_holder_consumed(document, holder) {
        return true;
    }
    // Exposed component keys on an instance layer are read by the component override port.
    if let Some(rest) = crate::object_document::without_exposed(document.component_set(), holder) {
        return rest
            .controls
            .value()
            .is_none_or(|controls| controls.is_empty())
            && (rest.properties().is_empty() || holder_consumed(document, authored, &rest));
    }
    if let Some(consumed) = crate::evaluation::object_scene_style_kernels::object_scene_producer_component_select::component_holder_consumed(document, holder) {
        return consumed;
    }
    if crate::evaluation::object_vector_kernels::render_vector_eval::motion::widget_holder_consumed(document, holder) {
        return true;
    }
    if component_host_holder_consumed(document, holder) {
        return true;
    }
    let target = holder.target();
    if holder
        .controls
        .value()
        .is_some_and(|controls| !controls.is_empty())
    {
        return false;
    }
    let Some(stroke_id) = target.stroke_id() else {
        return crate::evaluation::object_vector_kernels::render_vector_eval::motion::layer_holder_consumed(document, holder);
    };
    if crate::object_frame_packet::motion_receipts::text_element(document, target) {
        return holder.properties().iter().all(|p| {
            crate::object_frame_packet::motion_receipts::KEYS.contains(&p.property())
                && !p.expression.value().is_some_and(|e| e.enabled)
        });
    }
    let mut matched = false;
    for record in authored.of_stroke(target, stroke_id) {
        matched = true;
        if record.family != VECTOR_FAMILY {
            return false;
        }
        let keys = match shape_of(record) {
            Ok(Some(shape)) => keys_of(shape.kind()),
            Ok(None) => &[],
            Err(_) => return false,
        };
        let consumed = holder.properties().iter().all(|property| {
            (keys.iter().any(|key| *key == property.property())
                || matches!(
                    property.property(),
                    "position" | "anchor" | "rotation" | "scale"
                )
                || (record.vector_ext.value().and_then(|e|e.pressure.value()).and_then(|p|p.center_segments.value()).is_some_and(|c|c.len()>=2)
                    && matches!(property.property(),"brushSize"|"trimStart"|"trimEnd"|"trimOffset"))
                // `vtxN` offsets are added to the anchor points by the element Motion join.
                || PropertyHolder::vertex_index(property.property()).is_some())
                && !property.expression.value().is_some_and(|code| code.enabled)
        });
        if !consumed {
            return false;
        }
    }
    matched
}
