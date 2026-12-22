//! Placed-component paints from the same immutable packet used by viewport/export.
//! Geometry is already camera -> symMatrix evaluated. Source style remains the
//! post-override record: gradients and stroke widths are not transformed again.
//! A placed component's images join the scene's raster sources and paint at the
//! host slot in the inner stack order (`sequence`).
use crate::evaluation::object_component_kernels::object_component_extent::{provider_reason, InnerFrame};
use crate::evaluation::object_component_kernels::object_component_override_port::absent_source_allowed;
use crate::evaluation::object_scene_style_kernels::object_scene_producer_component_scene::{
    ComponentOutcome, ComponentScene,
};
use crate::evaluation::object_scene_style_kernels::object_scene_producer_component_select::component_holder_consumed;
use crate::evaluation::object_scene_style_kernels::object_scene_style_item::SceneItemStyle;
use crate::object_frame_packet::{
    prepare_scoped_order_from_sources, ObjectFramePacket, ObjectFrameSelector,
};
use crate::object_frame_packet::{FrameScopeKind, ObjectTarget};
use crate::object_render_scene::component_scene::contour::{compile, layer_supported};
use crate::object_render_scene::object_scene_producer_text::animator::apply_chain;
use crate::object_render_scene::object_scene_style_emit::PreparedItem;
use crate::object_render_scene::raster_scene::RasterSource;
use crate::object_render_scene::text_scene::TextSources;
use crate::object_render_scene::{validate_pins, ObjectSceneError, PaintIndex};
use crate::render_geometry::ClosedCubicPath;
use std::collections::{HashMap, HashSet};
use vello::kurbo::BezPath;

#[path = "object_component_render_contour.rs"]
mod contour;
#[path = "object_component_host_pose.rs"]
pub(crate) mod host_pose;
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
    // The chain owner already evaluated the scene when another layer pivots about one of these instances.
    let scene = match texts.parent_chains.components() {
        Some(scene) => scene.clone(),
        None => match host_pose::evaluate(packet)? {
            Some(scene) => scene,
            None => return Ok(empty()),
        },
    };
    let mut paints = Vec::new();
    let mut sequence = Vec::new();
    let ancestors = crate::object_render_scene::object_scene_producer_contour::batch::parent::Ancestors::default();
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
                let Some(inner_frame) = host_pose::inner_frame(packet, entry, placed)? else {
                    continue;
                };
                let InnerFrame { frame, layers, source_frames, items: images } = &inner_frame;
                let frame = *frame;
                let order = prepare_scoped_order_from_sources(
                    packet.snapshot(),
                    &entry.symbol_id,
                    frame,
                    source_frames,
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
                let pose = host_pose::host_pose(packet, entry, placed, &inner_frame, &texts.parent_chains, &ancestors)?;
                let paint_factor = host_factor * pose.parent_opacity();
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
                            let placement = placed.placement.as_ref().ok_or_else(|| {
                                unavailable(
                                    entry.source_layer_index,
                                    "component placement is unavailable",
                                )
                            })?;
                            let inner = &component.layers()[at];
                            if is_text {
                                let painted = image::text(
                                    packet,
                                    inner,
                                    placement,
                                    item,
                                    entry.source_layer_index,
                                    host_factor,
                                    frame,
                                    texts,
                                )?;
                                // The host's chain is the last stage of the glyph contours, after camera and symMatrix; its parents carry
                                // their own opacity there.
                                if !pose.chain().is_empty() {
                                    apply_chain(&mut texts.entries[painted].item, pose.chain()).map_err(|_| {
                                        unavailable(entry.source_layer_index, "component Text cannot follow its host")
                                    })?;
                                }
                                sequence.push((entry.source_layer_index, PaintIndex::Text(painted)));
                                continue;
                            }
                            let mut raster = image::raster(
                                packet,
                                inner,
                                placement,
                                item,
                                entry.source_layer_index,
                                paint_factor,
                                frame,
                            )?;
                            raster.source.rect = pose.image_rect(&raster.source.rect);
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
                            paint_factor,
                            f64::from(frame),
                            &entry.symbol_id,
                            &pose,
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
