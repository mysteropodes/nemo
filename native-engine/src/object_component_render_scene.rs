//! Placed-component paints from the same immutable packet used by viewport/export.
//! Geometry is already camera -> symMatrix evaluated. Source style remains the
//! post-override record: gradients and stroke widths are not transformed again.
//! A placed component's images join the scene's raster sources and paint at the
//! host slot in the inner stack order (`sequence`).
use crate::evaluation::object_component_kernels::object_component_evaluate::evaluate_packet;
use crate::evaluation::object_component_kernels::object_component_camera_ports::RecordPorts;
use crate::evaluation::object_component_kernels::object_component_override_port::{
    absent_source_allowed, PacketOverrides,
};
use crate::evaluation::object_scene_style_kernels::object_scene_producer_component_scene::{
    ComponentOutcome, ComponentScene,
};
use crate::evaluation::object_scene_style_kernels::object_scene_producer_component_select::{
    component_holder_consumed, ComponentUnavailable,
};
use crate::evaluation::object_scene_style_kernels::object_scene_producer_pin::ScenePin;
use crate::evaluation::object_scene_style_kernels::object_scene_style_item::SceneItemStyle;
use crate::object_frame_packet::{
    prepare_scoped_order_from_sources, ObjectFramePacket, ObjectFrameSelector,
};
use crate::object_frame_packet::{FrameScopeKind, ObjectTarget};
use crate::object_render_scene::component_scene::contour::{compile, layer_supported};
use crate::object_render_scene::object_scene_style_emit::PreparedItem;
use crate::object_render_scene::raster_scene::RasterSource;
use crate::object_render_scene::text_scene::TextSources;
use crate::object_render_scene::{validate_pins, ObjectSceneError, PaintIndex};
use crate::render_geometry::ClosedCubicPath;
use std::collections::{HashMap, HashSet};
use crate::evaluation::object_scene_style_kernels::object_scene_producer_component_shape::ShapeData;
use crate::evaluation::motion_parent_chain::{
    motion_mat_from_values, transform_image_rect, ChainEntry, ImageRect, MotionMat,
};
use vello::kurbo::{BezPath, Rect, Shape};

#[path = "object_component_render_contour.rs"]
mod contour;
#[path = "object_component_render_image.rs"]
mod image;

#[derive(Debug, Clone)]
pub(crate) struct ComponentSources {
    pub(crate) scene: Option<ComponentScene>,
    pub(crate) paints: Vec<ComponentPaint>,
    /// Every placed paint in the inner stack order: its host layer and `Component` (a paint above)
    /// or `Raster` (an image appended to the scene's raster sources).
    pub(crate) sequence: Vec<(usize, PaintIndex)>,
}

#[derive(Debug, Clone)]
pub(crate) struct ComponentPaint {
    pub(crate) host_layer_index: usize,
    pub(crate) target: ObjectTarget,
    /// Only a genuine admitted closed contour, never an open path's clip rectangle.
    pub(crate) contour: Option<ClosedCubicPath>,
    pub(crate) path: BezPath,
    pub(crate) style: SceneItemStyle,
    pub(crate) prepared: PreparedItem,
    /// SVG's currently admitted legacy closed-solid subset, straight and unquantized.
    pub(crate) svg_rgba: Option<[f64; 4]>,
    /// The post-override inner record as the baseline's dict holds it (untransformed geometry).
    pub(crate) record: crate::object_frame_packet::ObjectRecord,
    /// The opacity a texture dab of this paint is painted with: the host's factor times the inner layer's raw opacity (the element's own
    /// opacity belongs to its anchor, not to the dabs stamped from it).
    pub(crate) dab_opacity: f64,
}

pub(crate) fn unavailable(index: usize, reason: &'static str) -> ObjectSceneError {
    ObjectSceneError::UnsupportedComponent {
        source_layer_index: index,
        reason,
    }
}

fn provider_reason(reason: &ComponentUnavailable) -> &'static str {
    match reason {
        ComponentUnavailable::TimeRemap(reason) | ComponentUnavailable::Camera(reason) => *reason,
        ComponentUnavailable::InnerFeature { feature, .. } => *feature,
        ComponentUnavailable::Geometry { reason, .. } => *reason,
        ComponentUnavailable::OverridesUnavailable | ComponentUnavailable::Overrides(_) => {
            "component exposed-property runtime is unavailable"
        }
        _ => "component evaluation requires an unavailable native provider",
    }
}

/// The host layer's own Motion at the outer frame: the instance keeps its layer Motion, and `buildSceneJson` moves the
/// placed shapes by its `motionMat` (opacity is the host factor, applied apart). No holder or an identity: `None`.
fn host_motion(
    packet: &ObjectFramePacket,
    host_uid: &str,
    index: usize,
) -> Result<Option<MotionMat>, ObjectSceneError> {
    use crate::object_frame_packet::{Presence, PropertyHolderTarget};
    let target = PropertyHolderTarget {
        context_id: "scene-root".to_owned(),
        layer_uid: host_uid.to_owned(),
        stroke_id: Presence::Missing,
    };
    let document = packet.snapshot().document();
    if !document
        .property_holders()
        .is_some_and(|holders| holders.iter().any(|holder| holder.target() == &target))
    {
        return Ok(None);
    }
    let v = packet
        .snapshot()
        .sampled_motion_values(&target, f64::from(packet.frame()))
        .map_err(|_| unavailable(index, "component host Motion sample is unavailable"))?;
    Ok(motion_mat_from_values(v.position, v.anchor, v.rotation, v.scale, 100.0))
}

/// A placed shape's drawn curve, for its bounds only.
fn shape_path(data: &ShapeData) -> Option<BezPath> {
    let ShapeData::Path { segments, rest } = data else { return None };
    let point = |p: [f64; 2]| vello::kurbo::Point::new(p[0], p[1]);
    let mut path = BezPath::new();
    let first = segments.first()?;
    path.move_to(point(first.point));
    let closed = rest.get("closed").and_then(serde_json::Value::as_bool) == Some(true);
    let count = if closed { segments.len() } else { segments.len() - 1 };
    for i in 0..count {
        let (a, b) = (&segments[i], &segments[(i + 1) % segments.len()]);
        let c1 = [a.point[0] + a.handle_out[0], a.point[1] + a.handle_out[1]];
        let c2 = [b.point[0] + b.handle_in[0], b.point[1] + b.handle_in[1]];
        path.curve_to(point(c1), point(c2), point(b.point));
    }
    Some(path)
}

/// `userLayers[i].bounds`: the union of the placed items' geometric bounds (curves tight, an image as its turned rect).
fn union_bounds(paths: &[BezPath], rects: &[ImageRect]) -> Option<Rect> {
    let mut boxes = paths.iter().filter(|p| !p.elements().is_empty()).map(Shape::bounding_box).collect::<Vec<_>>();
    for r in rects {
        let (c, s) = (r.rotation.to_radians().cos().abs(), r.rotation.to_radians().sin().abs());
        let (hw, hh) = (r.width.abs() / 2.0, r.height.abs() / 2.0);
        let (ex, ey) = if r.rotation.is_finite() { (hw * c + hh * s, hw * s + hh * c) } else { (hw, hh) };
        let (cx, cy) = (r.x + r.width / 2.0, r.y + r.height / 2.0);
        boxes.push(Rect::new(cx - ex, cy - ey, cx + ex, cy + ey));
    }
    boxes.into_iter().reduce(|a, b| a.union(b))
}

/// `rasters` and `texts` are the scene's sources; each placed image and text block is appended.
pub(crate) fn prepare(
    packet: &ObjectFramePacket,
    expected: &ObjectFrameSelector<'_>,
    rasters: &mut Vec<RasterSource>,
    texts: &mut TextSources,
) -> Result<ComponentSources, ObjectSceneError> {
    validate_pins(packet, expected)?;
    let empty = || ComponentSources {
        scene: None,
        paints: Vec::new(),
        sequence: Vec::new(),
    };
    if packet.context_id() != "scene-root" {
        return Ok(empty());
    }
    let Some(table) = packet.snapshot().document().component_set() else {
        return Ok(empty());
    };
    if table.instances.is_empty() {
        return Ok(empty());
    }
    if packet.scope_kind() != &FrameScopeKind::Authored {
        return Err(ObjectSceneError::WrongScope);
    }
    let first_host = packet
        .source_layers()
        .iter()
        .position(|layer| layer.layer_uid() == table.instances[0].layer_uid())
        .ok_or(ObjectSceneError::InvalidContext)?;
    let pin = ScenePin {
        instance_id: expected.instance_id.to_owned(),
        document_id: expected.document_id.to_owned(),
        content_revision: expected.content_revision,
        document_snapshot_id: expected.document_snapshot_id.to_owned(),
        context_id: expected.context_id.to_owned(),
        scope_kind: expected.scope_kind.clone(),
        frame: expected.frame,
    };
    // The component cameras are sampled against the project canvas; a snapshot without a project has no canvas, and then
    // an instance with camera keys is an unavailable slot instead of a guess.
    let canvas = packet.snapshot().project().map(|p| {
        let (w, h) = p.project().canvas_dimensions();
        (f64::from(w), f64::from(h))
    });
    let scene = evaluate_packet(
        packet,
        &pin,
        canvas,
        &mut RecordPorts::new(table),
        &mut PacketOverrides::new(packet),
    )
    .map_err(|_| unavailable(first_host, "component production or pin join refused"))?
    .ok_or_else(|| unavailable(first_host, "component producer omitted its instance table"))?;
    let mut paints = Vec::new();
    let mut sequence = Vec::new();
    for slot in scene.slots() {
        let entry = slot.entry();
        if packet
            .selected_source_indices()
            .any(|(_, layer)| layer == entry.source_layer_index)
        {
            return Err(unavailable(
                entry.source_layer_index,
                "component host contains selected root content; replacement is unavailable",
            ));
        }
        match &entry.outcome {
            ComponentOutcome::Blank => {}
            ComponentOutcome::Unavailable(reason) => {
                return Err(unavailable(
                    entry.source_layer_index,
                    provider_reason(reason),
                ));
            }
            ComponentOutcome::Shapes(placed) => {
                let host = packet
                    .source_layers()
                    .get(entry.source_layer_index)
                    .ok_or_else(|| {
                        unavailable(entry.source_layer_index, "component host layer is missing")
                    })?;
                layer_supported(packet, "scene-root", host, entry.source_layer_index)?;
                if let Some(holders) = packet.snapshot().document().property_holders() {
                    for holder in holders
                        .iter()
                        .filter(|holder| holder.target().context_id() == entry.symbol_id.as_str())
                    {
                        if component_holder_consumed(packet.snapshot().document(), holder)
                            != Some(true)
                        {
                            return Err(unavailable(
                                entry.source_layer_index,
                                "component Motion holder is not consumed",
                            ));
                        }
                    }
                }
                let motion = host_motion(packet, host.layer_uid(), entry.source_layer_index)?;
                let host_factor = packet
                    .layer_opacity(entry.source_layer_index)
                    .map_err(|_| {
                        unavailable(
                            entry.source_layer_index,
                            "component host opacity is unavailable",
                        )
                    })?;
                let component = table.component(&entry.symbol_id).ok_or_else(|| {
                    unavailable(
                        entry.source_layer_index,
                        "component source table is missing",
                    )
                })?;
                let Some(frame) = placed.inner_frame.index(component.total_frames() as usize)
                else {
                    if !placed.shapes.is_empty() {
                        return Err(unavailable(
                            entry.source_layer_index,
                            "unresolved component frame carries shapes",
                        ));
                    }
                    continue;
                };
                let frame = frame as u32;
                let mut source_frames = Vec::with_capacity(component.layers().len());
                let mut layers = HashMap::new();
                for (index, layer) in component.layers().iter().enumerate() {
                    layers.insert(layer.layer_uid(), index);
                    source_frames.push(if layer.visible() {
                        layer
                            .timing
                            .value()
                            .ok_or_else(|| {
                                unavailable(
                                    entry.source_layer_index,
                                    "component inner timing is unavailable",
                                )
                            })?
                            .exposure(frame)
                            .1
                    } else {
                        None
                    });
                }
                let order = prepare_scoped_order_from_sources(
                    packet.snapshot(),
                    &entry.symbol_id,
                    frame,
                    &source_frames,
                )
                .map_err(|_| {
                    unavailable(
                        entry.source_layer_index,
                        "component scoped order provider refused",
                    )
                })?;
                let mut sources = HashMap::new();
                for (index, record) in component.objects().iter().enumerate() {
                    let target = record.target();
                    let layer = *layers.get(target.layer_uid()).ok_or_else(|| {
                        unavailable(
                            entry.source_layer_index,
                            "component source names an unknown layer",
                        )
                    })?;
                    if target.scope_kind() == &FrameScopeKind::Authored
                        && source_frames[layer] == Some(target.frame())
                    {
                        sources.insert(index, (layer, record));
                    }
                }
                let images = image::held(
                    packet,
                    component.objects().len(),
                    &entry.symbol_id,
                    &layers,
                    &source_frames,
                    entry.source_layer_index,
                )?;
                // The pivot of a turned or scaled host: the placed items' bounds centre plus Anchor (`motionPivot`).
                let host_entry = match motion {
                    None => None,
                    Some(mat) => {
                        let turned = mat.rot != 0.0 || mat.sx != 1.0 || mat.sy != 1.0;
                        let mut centre = [0.0, 0.0];
                        if turned {
                            let index = entry.source_layer_index;
                            if images.values().any(|&(_, _, is_text)| is_text) {
                                return Err(unavailable(index, "component host rotation or scale over text is unavailable"));
                            }
                            let paths: Vec<BezPath> = placed.shapes.iter().filter_map(|s| shape_path(s.shape.data())).collect();
                            let mut rects = Vec::new();
                            if let Some(placement) = placed.placement.as_ref() {
                                for &(at, item, _) in images.values() {
                                    let layer = &component.layers()[at];
                                    rects.push(image::raster(packet, layer, placement, item, index, host_factor, frame)?.source.rect);
                                }
                            }
                            if let Some(bounds) = union_bounds(&paths, &rects) {
                                centre = [bounds.center().x, bounds.center().y];
                            }
                        }
                        Some(ChainEntry { mat, pivot: [centre[0] + mat.ax, centre[1] + mat.ay] })
                    }
                };
                let key = |target: &ObjectTarget| {
                    (
                        target.layer_uid().to_owned(),
                        target.stroke_id().to_owned(),
                        target.frame(),
                    )
                };
                let mut shapes = HashMap::new();
                for (index, shape) in placed.shapes.iter().enumerate() {
                    if shapes.insert(key(&shape.target), index).is_some() {
                        return Err(unavailable(
                            entry.source_layer_index,
                            "component evaluated target is duplicated",
                        ));
                    }
                }
                let mut seen_sources = HashSet::new();
                let mut seen_shapes = HashSet::new();
                let mut seen_images = HashSet::new();
                for layer in order.layers() {
                    for element in layer.elements() {
                        let index = element.source_object_index();
                        if let Some(&(at, item, is_text)) = images.get(&index) {
                            if at != layer.source_layer_index() || !seen_images.insert(index) {
                                return Err(unavailable(
                                    entry.source_layer_index,
                                    "component order/source correlation is not unique",
                                ));
                            }
                            let mut placement = *placed.placement.as_ref().ok_or_else(|| {
                                unavailable(
                                    entry.source_layer_index,
                                    "component placement is unavailable",
                                )
                            })?;
                            let inner = &component.layers()[at];
                            if is_text {
                                if let Some(host) = host_entry {
                                    // Only a translation reaches text (a turned host over text is refused above):
                                    // the last affine of the glyph chain, after camera and symMatrix.
                                    let [a, b, c, d, e, f] =
                                        placement.sym_matrix.unwrap_or([1., 0., 0., 1., 0., 0.]);
                                    placement.sym_matrix =
                                        Some([a, b, c, d, e + host.mat.dx, f + host.mat.dy]);
                                }
                                let painted = image::text(
                                    packet,
                                    inner,
                                    &placement,
                                    item,
                                    entry.source_layer_index,
                                    host_factor,
                                    frame,
                                    texts,
                                )?;
                                sequence.push((entry.source_layer_index, PaintIndex::Text(painted)));
                                continue;
                            }
                            let mut raster = image::raster(
                                packet,
                                inner,
                                &placement,
                                item,
                                entry.source_layer_index,
                                host_factor,
                                frame,
                            )?;
                            if let Some(host) = host_entry {
                                // `transformImageRect`: the centre orbits the pivot, the size scales, the turn accumulates.
                                raster.source.rect = transform_image_rect(&raster.source.rect, host.pivot, &host.mat);
                            }
                            rasters.push(raster);
                            sequence.push((
                                entry.source_layer_index,
                                PaintIndex::Raster(rasters.len() - 1),
                            ));
                            continue;
                        }
                        let source = sources.get(&index).ok_or_else(|| {
                            unavailable(
                                entry.source_layer_index,
                                "component order names an unselected source",
                            )
                        })?;
                        let Some(&shape) = shapes.get(&key(source.1.target())) else {
                            // Only a source the override evaluator reported hidden may be absent.
                            absent_source_allowed(&placed.hidden, source.1.target())
                                .map_err(|reason| unavailable(entry.source_layer_index, reason))?;
                            if !seen_sources.insert(index) {
                                return Err(unavailable(
                                    entry.source_layer_index,
                                    "component order/source correlation is not unique",
                                ));
                            }
                            continue;
                        };
                        if source.0 != layer.source_layer_index()
                            || !seen_sources.insert(index)
                            || !seen_shapes.insert(shape)
                        {
                            return Err(unavailable(
                                entry.source_layer_index,
                                "component order/source correlation is not unique",
                            ));
                        }
                        paints.push(compile(
                            packet,
                            &placed.shapes[shape],
                            entry.source_layer_index,
                            host_factor,
                            f64::from(frame),
                            &entry.symbol_id,
                            host_entry,
                        )?);
                        sequence.push((
                            entry.source_layer_index,
                            PaintIndex::Component(paints.len() - 1),
                        ));
                    }
                }
                if seen_sources.len() != sources.len()
                    || seen_shapes.len() != placed.shapes.len()
                    || seen_images.len() != images.len()
                {
                    return Err(unavailable(
                        entry.source_layer_index,
                        "component order is not a complete source/shape bijection",
                    ));
                }
            }
        }
    }
    Ok(ComponentSources {
        scene: Some(scene),
        paints,
        sequence,
    })
}
#[cfg(all(test, feature = "history", feature = "application", feature = "project_media_codec"))]
#[path = "../tests/object_component_break_apart_render.rs"]
mod break_apart_render_tests;
#[cfg(all(test, feature = "history", feature = "application", feature = "project_media_codec"))]
#[path = "../tests/object_component_break_apart_images.rs"]
mod break_apart_images_tests;
