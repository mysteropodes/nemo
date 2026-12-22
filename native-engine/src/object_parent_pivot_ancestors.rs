//! The ancestors' part of the evaluated pivot read (`object_parent_pivot_read.rs`): the point each ancestor's Motion turns about,
//! the affine a whole parent chain applies, and the posed world union of layers that follow parents. Read only.
use crate::object_snapshot::object_parent_pivot_read::{any_rect, context_layers, holds_text};
use crate::evaluation::object_component_kernels::object_component_extent;
use crate::revision::ObjectSnapshot;

pub(crate) fn ancestor_affine(snapshot: &ObjectSnapshot, context_id: &str, uid: &str, frame: u32) -> Result<[f64; 6], &'static str> {
    let layers = context_layers(snapshot, context_id).ok_or("the context is not a declared component")?;
    let parent_of = |at: &str| {
        layers.iter().find(|l| l.layer_uid() == at).and_then(|l| {
            l.parent_layer_uid.value().and_then(Option::as_deref).filter(|p| !p.is_empty()).map(str::to_owned)
        })
    };
    if context_id == "scene-root" && crate::evaluation::object_vector_kernels::render_vector_eval::links::cut_above(snapshot, uid) {
        return Err("the frame is drawn without this parent link");
    }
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

/// The point an ancestor's Motion turns about before its anchor (`legacyParentChainMats`): a Null's rest point, the centre of
/// its bounds, or the origin for an ordinary drawing layer with nothing held at `frame` (the baseline empty Paper bounds, the
/// pivot the renderer's parent chain uses since #2927). A placed component turns about the paths and images it places; one holding
/// Text is an error like a Text layer. A guide, effect or widget layer draws nothing and a video has no Paper item in the
/// baseline: the origin too. Any other layer without bounds here contributes nothing (`None`), except a turned or scaled layer holding Text: its glyph bounds come from the render-scene text join, which
/// this read cannot reach, and skipping it would draw the box away from what the renderer draws, so it is an error.
fn ancestor_base(snapshot: &ObjectSnapshot, context_id: &str, layer: &crate::object_frame_packet::ObjectLayer, frame: u32) -> Result<Option<[f64; 2]>, &'static str> {
    use crate::object_frame_packet::{FrameScopeKind, ObjectFrameSelector};
    let canvas = snapshot.project().map(|p| p.project().canvas_dimensions());
    if let Ok(Some(point)) = layer.null_pivot_base(canvas) {
        return Ok(Some(point));
    }
    let uid = layer.layer_uid();
    // A Motion that only moves does so from any pivot, so the ancestor needs no bounds (its Text included).
    if !turns(snapshot, context_id, uid, frame).ok_or("an ancestor pose is not finite")? {
        return Ok(Some([0.0, 0.0]));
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
    if context_id == "scene-root" && component_host(snapshot, uid) {
        // A placed component turns about everything it places; one that places nothing about the origin, like an empty drawing.
        let (Ok(packet), Some(index)) = (packet.as_ref(), index) else {
            return Err("the frame of a component ancestor is unavailable");
        };
        return object_component_extent::placed_extent(packet, index).map(|r| Some(r.map_or([0.0; 2], centre)));
    }
    // The pivot of a layer that draws paths or images beside its Text is their union with the glyphs, so the paths alone never answer.
    if let (Ok(p), Some(i)) = (packet.as_ref(), index) {
        if holds_text(p, i) {
            return Err("an ancestor's pivot is not available to this read (its Text bounds come from the render scene)");
        }
    }
    if let Ok(r) = any_rect(snapshot, context_id, uid, frame) {
        return Ok(Some(centre(r)));
    }
    match (packet.as_ref().ok(), index) {
        (Some(p), Some(i)) if crate::evaluation::object_vector_kernels::render_vector_eval::params::empty_drawing_at_frame(p, i) => {
            Ok(Some([0.0, 0.0]))
        }
        _ => Ok(None),
    }
}

pub(super) fn centre(r: [f64; 4]) -> [f64; 2] {
    [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0]
}

/// Whether the scene layer places a component instance.
pub(super) fn component_host(snapshot: &ObjectSnapshot, uid: &str) -> bool {
    snapshot.document().component_set().is_some_and(|set| set.instance("scene-root", uid).is_some())
}

/// The layer's Position, Anchor, Rotation and Scale at `frame`.
fn values(snapshot: &ObjectSnapshot, context_id: &str, uid: &str, frame: u32) -> Option<([f64; 2], [f64; 2], f64, [f64; 2])> {
    use crate::object_frame_packet::{Presence, PropertyHolderTarget};
    let target = PropertyHolderTarget {
        context_id: context_id.to_owned(),
        layer_uid: uid.to_owned(),
        stroke_id: Presence::Missing,
    };
    let read = |key: &str| snapshot.sample_property_raw(&target, key, f64::from(frame)).ok();
    let (position, anchor) = (read("position")?, read("anchor")?);
    let (rotation, scale) = (read("rotation")?, read("scale")?);
    match (position.as_slice(), anchor.as_slice(), rotation.as_slice(), scale.as_slice()) {
        (&[px, py], &[ax, ay], &[rot], &[sx, sy]) => Some(([px, py], [ax, ay], rot, [sx, sy])),
        _ => None,
    }
}

/// Whether the layer's Motion turns or scales, so that its pivot matters.
fn turns(snapshot: &ObjectSnapshot, context_id: &str, uid: &str, frame: u32) -> Option<bool> {
    values(snapshot, context_id, uid, frame).map(|(_, _, rotation, scale)| rotation != 0.0 || scale != [100.0, 100.0])
}

/// `p -> pivot + R(rotation) S(scale) (p - pivot) + position`, the layer Motion of `motion_parent_chain.rs`.
fn pose_point(
    snapshot: &ObjectSnapshot,
    context_id: &str,
    uid: &str,
    frame: u32,
    base: [f64; 2],
    p: [f64; 2],
) -> Option<[f64; 2]> {
    let ([px, py], [ax, ay], rot, [sx, sy]) = values(snapshot, context_id, uid, frame)?;
    let pivot = [base[0] + ax, base[1] + ay];
    let (s, c) = rot.to_radians().sin_cos();
    let (dx, dy) = ((p[0] - pivot[0]) * sx / 100.0, (p[1] - pivot[1]) * sy / 100.0);
    let out = [pivot[0] + c * dx - s * dy + px, pivot[1] + s * dx + c * dy + py];
    out.iter().all(|v| v.is_finite()).then_some(out)
}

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

pub(super) fn world_union(
    snapshot: &ObjectSnapshot,
    context_id: &str,
    layer_uids: &[&str],
    frame: u32,
) -> Option<[f64; 4]> {
    // A link the frame leaves out moves nothing.
    let drawn = crate::evaluation::object_vector_kernels::render_vector_eval::links::drawn_revision(snapshot);
    let snapshot = drawn.as_ref().unwrap_or(snapshot);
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
