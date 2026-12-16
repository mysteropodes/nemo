//! Read-queries facade for the evaluated parent pivot bases (#2372, Parent A keeping the world pose); no state, no
//! publication authority.
//!
//! The command layer may not depend on the evaluation layer (`commands` allows `read-queries`, `read-queries` allows
//! `evaluation`), so the Parent A planner reaches the evaluated pivot of a layer through the single function below,
//! exactly like the rig pose facade reaches its kernel. The pivot BASE of a layer is the point its Motion pivots
//! around before the anchor is added: the Null's own rest point, or the centre of the tight cubic bounds of every
//! stroke the layer holds at its held source frame, evaluated by the same rest kernels the renderer's parent chain
//! uses (`object_scene_vector_parent.rs`). The answer is plain numbers; a layer the renderer's common batch would
//! not consume as ordinary content (text, raster, mask, effect, 3D, rig, legacy contour, a document with an enabled
//! expression) is a typed refusal, never a guessed pivot. Without the `evaluation` feature there is no kernel and
//! every call reports that the evaluation is not part of the build.
use crate::revision::ObjectSnapshot;

/// The pivot base of each layer of `layer_uids` (same order) at `frame` of the root context.
#[cfg_attr(not(feature = "evaluation"), allow(unused_variables))]
pub(crate) fn layer_pivot_bases(
    snapshot: &ObjectSnapshot,
    context_id: &str,
    layer_uids: &[&str],
    frame: u32,
) -> Result<Vec<[f64; 2]>, &'static str> {
    #[cfg(feature = "evaluation")]
    {
        bases(snapshot, context_id, layer_uids, frame, true).map(|all| all.iter().map(|e| e.0).collect())
    }
    #[cfg(not(feature = "evaluation"))]
    {
        Err("the evaluated parent pivot needs the evaluation layer")
    }
}

/// The tight cubic bounds `[x0, y0, x1, y1]` of each layer (a Null is its rest point), at `frame` of the root context:
/// the rectangle whose centre `layer_pivot_bases` answers. These are the layer's own bounds before its Motion.
#[cfg_attr(not(feature = "evaluation"), allow(unused_variables))]
pub(crate) fn layer_pivot_extents(
    snapshot: &ObjectSnapshot,
    context_id: &str,
    layer_uids: &[&str],
    frame: u32,
) -> Result<Vec<[f64; 4]>, &'static str> {
    #[cfg(feature = "evaluation")]
    {
        bases(snapshot, context_id, layer_uids, frame, true).map(|all| all.iter().map(|e| e.1).collect())
    }
    #[cfg(not(feature = "evaluation"))]
    {
        Err("the evaluated parent pivot needs the evaluation layer")
    }
}

/// `layerWorldBoundsUnion` (`src/js/motion.js`, 1065e9d8): the union `[x0, y0, x1, y1]` of the POSED world bounds of
/// `layer_uids` at `frame`. Each layer contributes the four corners of its own rest bounds, moved by its own Motion about
/// the bounds centre plus the anchor and then by every ancestor's Motion about that ancestor's pivot, nearest first. A
/// layer with no evaluated bounds (empty, text, mask, expression-driven) adds nothing, as an empty layer does in the
/// baseline; `None` when no layer contributes.
#[cfg_attr(not(feature = "evaluation"), allow(unused_variables))]
pub(crate) fn layers_world_union(
    snapshot: &ObjectSnapshot,
    context_id: &str,
    layer_uids: &[&str],
    frame: u32,
) -> Option<[f64; 4]> {
    #[cfg(feature = "evaluation")]
    {
        world_union(snapshot, context_id, layer_uids, frame)
    }
    #[cfg(not(feature = "evaluation"))]
    {
        None
    }
}

/// The layer's own bounds `[x0, y0, x1, y1]` before its Motion, for ANY layer that shows geometry at `frame`: the strict
/// vector extents of `layer_pivot_extents`, else the extents of a mask, a duplicated source or a legacy contour, joined with
/// the display rectangles of its image and raster records (a layer holding both is boxed on their union, as Paper bounds are). The baseline gizmo boxes every one of these (`motionBoxGeom`), and a 3D layer's own gizmo
/// pivots about the same bounds. A rigged layer is boxed on its POSED strokes, an effect layer at the zero bounds of an empty layer, and an expression-driven
/// document on its rest geometry; text and widget layers stay refused with a reason the caller shows.
#[cfg_attr(not(feature = "evaluation"), allow(unused_variables))]
pub(crate) fn layer_gizmo_bounds(
    snapshot: &ObjectSnapshot,
    context_id: &str,
    uid: &str,
    frame: u32,
) -> Result<[f64; 4], &'static str> {
    #[cfg(feature = "evaluation")]
    {
        any_rect(snapshot, context_id, uid, frame)
    }
    #[cfg(not(feature = "evaluation"))]
    {
        Err("the evaluated parent pivot needs the evaluation layer")
    }
}

/// The affine `[a, b, c, d, e, f]` (`x' = a x + c y + e`, `y' = b x + d y + f`) that every ancestor of `uid` applies, nearest
/// first, to a point already moved by the layer's own Motion: the outer parent map of the baseline `outerWorldPoint`
/// (`legacyParentChainMats`, each ancestor turning about its own bounds centre plus anchor, a Null about its `nullPos`, a
/// drawing layer with nothing held at the frame about the origin of its empty bounds). The chain is read in the table of
/// `context_id` (the scene's, or an entered component's own). Any other ancestor without bounds contributes nothing; no
/// parent answers the identity.
#[cfg_attr(not(feature = "evaluation"), allow(unused_variables))]
pub(crate) fn layer_ancestor_affine(
    snapshot: &ObjectSnapshot,
    context_id: &str,
    uid: &str,
    frame: u32,
) -> Result<[f64; 6], &'static str> {
    #[cfg(feature = "evaluation")]
    {
        ancestor_affine(snapshot, context_id, uid, frame)
    }
    #[cfg(not(feature = "evaluation"))]
    {
        Err("the evaluated parent pivot needs the evaluation layer")
    }
}

#[cfg(feature = "evaluation")]
fn any_rect(snapshot: &ObjectSnapshot, context_id: &str, uid: &str, frame: u32) -> Result<[f64; 4], &'static str> {
    let finite = |r: &[f64; 4]| r.iter().all(|v| v.is_finite());
    let strict = layer_pivot_extents(snapshot, context_id, &[uid], frame);
    if let Some(r) = strict.as_ref().ok().and_then(|all| all.first()).filter(|r| finite(r)) {
        if raster_rect(snapshot, context_id, uid, frame).is_none() {
            return Ok(*r);
        }
    }
    // The loose read adds what the renderer's parent chains box beyond the strict pivot: legacy contours, masks, duplicated
    // sources, rigs; and a layer holding both drawn paths and images is boxed on their union (`include_vectors` / `include_rasters`).
    let loose = bases(snapshot, context_id, &[uid], frame, false);
    let paths = loose.as_ref().ok().and_then(|all| all.first()).map(|e| e.1).filter(|r| finite(r));
    match (paths, raster_rect(snapshot, context_id, uid, frame)) {
        (Some(a), Some(b)) => Ok([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]),
        (Some(r), None) | (None, Some(r)) => Ok(r),
        (None, None) => Err(loose.err().unwrap_or("the layer has no geometry the canvas box can follow (text or an empty layer)")),
    }
}

#[cfg(feature = "evaluation")]
pub(crate) fn ancestor_affine(snapshot: &ObjectSnapshot, context_id: &str, uid: &str, frame: u32) -> Result<[f64; 6], &'static str> {
    let layers = context_layers(snapshot, context_id).ok_or("the context is not a declared component")?;
    let parent_of = |at: &str| {
        layers.iter().find(|l| l.layer_uid() == at).and_then(|l| {
            l.parent_layer_uid.value().and_then(Option::as_deref).filter(|p| !p.is_empty()).map(str::to_owned)
        })
    };
    let mut points = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
    let mut seen = vec![uid.to_owned()];
    let mut current = parent_of(uid);
    while let Some(at) = current {
        if seen.len() > crate::evaluation::motion_parent_chain::CHAIN_NODE_LIMIT || seen.contains(&at) {
            break;
        }
        seen.push(at.clone());
        let layer = layers.iter().find(|l| l.layer_uid() == at).ok_or("an ancestor layer is missing")?;
        if let Some(base) = ancestor_base(snapshot, context_id, layer, frame)? {
            for point in &mut points {
                *point = pose_point(snapshot, context_id, &at, frame, base, *point).ok_or("an ancestor pose is not finite")?;
            }
        }
        current = parent_of(&at);
    }
    let [o, x, y] = points;
    Ok([x[0] - o[0], x[1] - o[1], y[0] - o[0], y[1] - o[1], o[0], o[1]])
}

/// The layer table of `context_id`: the scene's, or the declared component's own (#2256).
#[cfg(feature = "evaluation")]
fn context_layers<'a>(snapshot: &'a ObjectSnapshot, context_id: &str) -> Option<&'a [crate::object_frame_packet::ObjectLayer]> {
    if context_id == "scene-root" {
        return Some(snapshot.document().layers());
    }
    snapshot.document().component_set().and_then(|set| set.component(context_id)).map(|c| c.layers())
}

/// The point an ancestor's Motion turns about before its anchor (`legacyParentChainMats`): a Null's rest point, the centre of
/// its bounds, or the origin for an ordinary drawing layer with nothing held at `frame` (the baseline empty Paper bounds, the
/// pivot the renderer's parent chain uses since #2927). An effect layer, and any other layer without bounds here, contributes
/// nothing (`None`), except a layer holding Text: its glyph bounds come from the render-scene text join, which this read
/// cannot reach, and skipping it would draw the box away from what the renderer draws, so it is an error.
#[cfg(feature = "evaluation")]
fn ancestor_base(snapshot: &ObjectSnapshot, context_id: &str, layer: &crate::object_frame_packet::ObjectLayer, frame: u32) -> Result<Option<[f64; 2]>, &'static str> {
    use crate::object_frame_packet::{FrameScopeKind, ObjectFrameSelector};
    let canvas = snapshot.project().map(|p| p.project().canvas_dimensions());
    match layer.null_pivot_base(canvas) {
        Ok(Some(point)) => return Ok(Some(point)),
        _ if layer.is_effect_layer.value() == Some(&true) => return Ok(None),
        _ => {}
    }
    let uid = layer.layer_uid();
    if let Ok(r) = any_rect(snapshot, context_id, uid, frame) {
        return Ok(Some([(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0]));
    }
    let selector = ObjectFrameSelector {
        instance_id: snapshot.instance_id(),
        document_id: snapshot.document_id(),
        content_revision: snapshot.content_revision(),
        document_snapshot_id: snapshot.snapshot_id(),
        context_id,
        scope_kind: FrameScopeKind::Authored,
        frame,
    };
    let packet = crate::object_frame_packet::prepare_object_rest_geometry_frame(snapshot, &selector);
    let index = packet.as_ref().ok().and_then(|p| p.source_layers().iter().position(|l| l.layer_uid() == uid));
    match (packet.as_ref().ok(), index) {
        (Some(p), Some(i)) if crate::evaluation::object_vector_kernels::render_vector_eval::params::empty_drawing_at_frame(p, i) => {
            Ok(Some([0.0, 0.0]))
        }
        (Some(p), Some(i)) if p.text_records().any(|r| r.layer_index() == i) => {
            Err("an ancestor's pivot is not available to this read (its Text bounds come from the render scene)")
        }
        _ => Ok(None),
    }
}

#[cfg(feature = "evaluation")]
fn rest_rect(snapshot: &ObjectSnapshot, context_id: &str, uid: &str, frame: u32) -> Option<[f64; 4]> {
    // The same bounds the Motion gizmo boxes (#2520/#2525): vector, mask, duplicated source, image, raster, rigged (posed) and expression-driven
    // layers. A layer with none (text, an empty layer) adds nothing; an effect layer's zero bounds are skipped by the caller like a Null's.
    let effect = context_layers(snapshot, context_id)?
        .iter()
        .any(|l| l.layer_uid() == uid && l.is_effect_layer.value() == Some(&true));
    if effect {
        return None;
    }
    any_rect(snapshot, context_id, uid, frame).ok()
}

/// The union of the display rectangles (rotation included) of the image and raster records a layer shows at `frame`.
#[cfg(feature = "evaluation")]
pub(crate) fn raster_rect(snapshot: &ObjectSnapshot, context_id: &str, uid: &str, frame: u32) -> Option<[f64; 4]> {
    use crate::object_frame_packet::{FrameScopeKind, ObjectFrameSelector};
    let selector = ObjectFrameSelector {
        instance_id: snapshot.instance_id(),
        document_id: snapshot.document_id(),
        content_revision: snapshot.content_revision(),
        document_snapshot_id: snapshot.snapshot_id(),
        context_id,
        scope_kind: FrameScopeKind::Authored,
        frame,
    };
    let packet = crate::object_frame_packet::prepare_object_rest_geometry_frame(snapshot, &selector).ok()?;
    let index = packet.source_layers().iter().position(|l| l.layer_uid() == uid)?;
    let mut union: Option<[f64; 4]> = None;
    for record in packet.raster_records().filter(|r| r.layer_index() == index) {
        let r = record.entry().item.display_rect();
        let (s, c) = r.rotation.to_radians().sin_cos();
        let (hw, hh) = (r.width / 2.0, r.height / 2.0);
        let (ex, ey) = (c.abs() * hw + s.abs() * hh, s.abs() * hw + c.abs() * hh);
        let (cx, cy) = (r.x + hw, r.y + hh);
        let rect = [cx - ex, cy - ey, cx + ex, cy + ey];
        union = Some(union.map_or(rect, |u| {
            [u[0].min(rect[0]), u[1].min(rect[1]), u[2].max(rect[2]), u[3].max(rect[3])]
        }));
    }
    union.filter(|r| r.iter().all(|v| v.is_finite()))
}

/// `p -> pivot + R(rotation) S(scale) (p - pivot) + position`, the layer Motion of `motion_parent_chain.rs`.
#[cfg(feature = "evaluation")]
fn pose_point(
    snapshot: &ObjectSnapshot,
    context_id: &str,
    uid: &str,
    frame: u32,
    base: [f64; 2],
    p: [f64; 2],
) -> Option<[f64; 2]> {
    use crate::object_frame_packet::{Presence, PropertyHolderTarget};
    let target = PropertyHolderTarget {
        context_id: context_id.to_owned(),
        layer_uid: uid.to_owned(),
        stroke_id: Presence::Missing,
    };
    let at = f64::from(frame);
    let read = |key: &str| snapshot.sample_property_raw(&target, key, at).ok();
    let (position, anchor) = (read("position")?, read("anchor")?);
    let (rotation, scale) = (read("rotation")?, read("scale")?);
    let (&[px, py], &[ax, ay], &[rot], &[sx, sy]) =
        (position.as_slice(), anchor.as_slice(), rotation.as_slice(), scale.as_slice())
    else {
        return None;
    };
    let pivot = [base[0] + ax, base[1] + ay];
    let (s, c) = rot.to_radians().sin_cos();
    let (dx, dy) = ((p[0] - pivot[0]) * sx / 100.0, (p[1] - pivot[1]) * sy / 100.0);
    let out = [pivot[0] + c * dx - s * dy + px, pivot[1] + s * dx + c * dy + py];
    out.iter().all(|v| v.is_finite()).then_some(out)
}

#[cfg(feature = "evaluation")]
fn world_union(
    snapshot: &ObjectSnapshot,
    context_id: &str,
    layer_uids: &[&str],
    frame: u32,
) -> Option<[f64; 4]> {
    let layers = context_layers(snapshot, context_id)?;
    let mut union: Option<[f64; 4]> = None;
    for uid in layer_uids {
        let Some(rect) = rest_rect(snapshot, context_id, uid, frame) else {
            continue;
        };
        if rect[2] - rect[0] == 0.0 && rect[3] - rect[1] == 0.0 {
            continue;
        }
        let mut corners = [
            [rect[0], rect[1]],
            [rect[2], rect[1]],
            [rect[2], rect[3]],
            [rect[0], rect[3]],
        ];
        let base = [(rect[0] + rect[2]) / 2.0, (rect[1] + rect[3]) / 2.0];
        let mut current = Some((*uid).to_owned());
        let mut steps = 0;
        while let Some(at) = current {
            steps += 1;
            if steps > crate::evaluation::motion_parent_chain::CHAIN_NODE_LIMIT {
                break;
            }
            // An ancestor without a pivot contributes nothing and the walk goes on, as `ancestor_affine` does.
            let pivot = if at == *uid {
                Some(base)
            } else {
                let layer = layers.iter().find(|l| l.layer_uid() == at)?;
                ancestor_base(snapshot, context_id, layer, frame).ok().flatten()
            };
            if let Some(base) = pivot {
                for corner in &mut corners {
                    *corner = pose_point(snapshot, context_id, &at, frame, base, *corner)?;
                }
            }
            current = layers
                .iter()
                .find(|l| l.layer_uid() == at)?
                .parent_layer_uid
                .value()
                .and_then(Option::as_deref)
                .filter(|p| !p.is_empty())
                .map(str::to_owned);
        }
        for corner in corners {
            union = Some(union.map_or([corner[0], corner[1], corner[0], corner[1]], |u| {
                [u[0].min(corner[0]), u[1].min(corner[1]), u[2].max(corner[0]), u[3].max(corner[1])]
            }));
        }
    }
    union
}

#[cfg(feature = "evaluation")]
fn bases(
    snapshot: &ObjectSnapshot,
    context_id: &str,
    layer_uids: &[&str],
    frame: u32,
    strict: bool,
) -> Result<Vec<([f64; 2], [f64; 4])>, &'static str> {
    use crate::evaluation::object_vector_kernels::render_vector_eval::{
        common_layer_motion_target, evaluate_record_rest_with_pose, evaluate_vector_rest,
        is_vector_record,
    };
    use crate::object_frame_packet::projection::layer_bounds;
    use crate::object_frame_packet::{
        prepare_object_exposure_frame, FrameScopeKind, ObjectFrameSelector, Presence,
        PropertyHolderTarget,
    };
    let selector = ObjectFrameSelector {
        instance_id: snapshot.instance_id(),
        document_id: snapshot.document_id(),
        content_revision: snapshot.content_revision(),
        document_snapshot_id: snapshot.snapshot_id(),
        context_id,
        scope_kind: FrameScopeKind::Authored,
        frame,
    };
    // The strict pivot (reparenting keep-pose) stays strict: an enabled expression anywhere needs the expression owner, which this read cannot
    // be. The gizmo read (#2520/#2525) boxes REST geometry, which no expression, control or unconsumed property of the document moves, so it
    // prepares the same packet without the gate that every holder is consumed (see `prepare_object_rest_geometry_frame`).
    let packet = if strict {
        prepare_object_exposure_frame(snapshot, &selector)
    } else {
        crate::object_frame_packet::prepare_object_rest_geometry_frame(snapshot, &selector)
    }
    .map_err(|_| "the held frame cannot be evaluated here (an expression or an unconsumed holder)")?;
    let canvas = snapshot.project().map(|p| p.project().canvas_dimensions());
    let mut result = Vec::new();
    for uid in layer_uids {
        let index = packet
            .source_layers()
            .iter()
            .position(|l| l.layer_uid() == *uid)
            .ok_or("the parent chain layer is not in the edited context")?;
        let layer = &packet.source_layers()[index];
        let target = PropertyHolderTarget {
            context_id: context_id.to_owned(),
            layer_uid: (*uid).to_owned(),
            stroke_id: Presence::Missing,
        };
        // #2520/#2525: an effect layer holds no geometry; the baseline boxes it as an empty Paper layer, zero bounds at the origin
        // (the canvas draws that as the Null marker), and a Motion edit still moves it.
        if !strict && layer.is_effect_layer() {
            result.push(([0.0, 0.0], [0.0; 4]));
            continue;
        }
        // The gizmo read (`strict == false`) boxes any layer that holds geometry, so a mask or a duplicated source is boxed
        // too; a layer with no geometry of its own (effect, widget), a 3D layer and a rig stay without a complete pivot.
        let boxable = if strict {
            common_layer_motion_target(snapshot.document(), &target)
        } else {
            !layer.is_effect_layer() && layer.widget.value().is_none()
        };
        // The strict pivot (reparenting keep-pose) still refuses 3D; the gizmo read (#2520/#2525) answers a 3D layer's own
        // rest bounds, the centre the baseline `gizmo3DPose` pivots about.
        if !boxable || (strict && (layer.three_d.value() == Some(&true) || layer.rig().is_some())) {
            return Err("the layer has no complete native pivot (text, image, mask, effect, 3D or rig content)");
        }
        if let Some(base) = layer
            .null_pivot_base(canvas)
            .map_err(|_| "a Null layer needs nullPos or the retained project canvas")?
        {
            result.push((base, [base[0], base[1], base[0], base[1]]));
            continue;
        }
        let held = packet
            .source_frame_for_layer(index)
            .ok_or("the layer shows no drawing at the edit frame")?;
        let mut vectors = Vec::new();
        // #2520/#2525: a rigged layer is boxed on its POSED strokes (the baseline Paper bounds of the deformed layer), from the one rig pose
        // kernel the scene uses; a stroke no bind drives keeps its stored geometry. A pose that cannot be evaluated is a typed refusal.
        let pose = if layer.rig().is_some() {
            use crate::evaluation::object_image_mesh_kernels::rig_pose_eval::{evaluate_rig_pose, RigPosePin};
            let evaluation = evaluate_rig_pose(snapshot, &RigPosePin::of(snapshot), uid, packet.frame(), None)
                .map_err(|_| "the rig pose of the layer cannot be evaluated here")?;
            if evaluation.source_frame != held {
                return Err("the rig pose and the shown drawing differ");
            }
            Some(evaluation)
        } else {
            None
        };
        // #2256: a component's records live in its own table, indexed as its frame packet indexes them.
        let objects = if context_id == "scene-root" {
            snapshot.document().objects()
        } else {
            snapshot
                .document()
                .component_set()
                .and_then(|set| set.component(context_id))
                .map(|component| component.objects())
                .ok_or("the context is not a declared component")?
        };
        for (at, record) in objects
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.target.context_id == context_id
                    && r.target.layer_uid == *uid
                    && &r.target.frame_scope.kind == packet.scope_kind()
                    && r.target.frame_scope.frame == held
            })
        {
            let posed = pose
                .as_ref()
                .and_then(|p| p.strokes.iter().find(|stroke| stroke.stroke_id == record.target.stroke_id));
            if !is_vector_record(record) {
                // The strict pivot keeps refusing a legacy contour; the gizmo read boxes its rest contour, which the renderer's
                // parent chains pivot about (`legacy_record_rest`, shared with the vector batch).
                if strict {
                    return Err("a legacy contour record has no evaluated pivot here");
                }
                use crate::evaluation::object_vector_kernels::render_vector_eval::params::legacy_record_rest;
                vectors.push(legacy_record_rest(&packet, at, record, posed)?);
                continue;
            }
            let vector = match packet.records().find(|r| r.source_object_index() == at) {
                Some(source) => evaluate_record_rest_with_pose(&packet, source, posed),
                // The scene index fallback reads the scene table: a component record absent from its own packet has no evaluation here.
                None if context_id != "scene-root" => {
                    return Err("a component record is not in its frame packet");
                }
                None => evaluate_vector_rest(snapshot, at, packet.frame()),
            }
            .map_err(|e| e.message())?;
            vectors.push(vector);
        }
        let bounds = layer_bounds(&vectors)
            .map_err(|_| "the layer cubic bounds are not finite")?
            .ok_or("the layer holds no geometry at the edit frame")?;
        let base = [bounds.x + bounds.width / 2., bounds.y + bounds.height / 2.];
        if !base.iter().all(|v| v.is_finite()) {
            return Err("the layer pivot is not finite");
        }
        result.push((base, [bounds.x, bounds.y, bounds.x + bounds.width, bounds.y + bounds.height]));
    }
    Ok(result)
}
