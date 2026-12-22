//! What an instance places at a frame and how far it reaches: `userLayers[i].bounds` of the baseline for an instance layer is the
//! union of its placed items (camera then symMatrix), before the host's own Motion. The render scene paints from the same held
//! items and pivots the host and its children about this extent; the canvas box reads it without a scene.
use crate::evaluation::motion_parent_chain::ImageRect;
use crate::evaluation::object_component_kernels::object_component_camera_ports::RecordPorts;
use crate::evaluation::object_component_kernels::object_component_evaluate::evaluate_packet;
use crate::evaluation::object_component_kernels::object_component_override_port::PacketOverrides;
use crate::evaluation::object_scene_style_kernels::object_scene_producer_component::{
    evaluate_component_shapes, ResolvedComponentPlacement,
};
use crate::evaluation::object_scene_style_kernels::object_scene_producer_component_scene::{
    ComponentLayerEntry, ComponentOutcome, ComponentScene, PlacedComponent,
};
use crate::evaluation::object_scene_style_kernels::object_scene_producer_component_select::ComponentUnavailable;
use crate::evaluation::object_scene_style_kernels::object_scene_producer_component_shape::{RasterRect, ShapeData};
use crate::evaluation::object_scene_style_kernels::object_scene_producer_pin::ScenePin;
use crate::object_document::object_raster_asset_kernels::object_raster_asset_item::RasterItem;
use crate::object_document::{FrameScopeKind, ObjectTarget};
use crate::object_frame_packet::ObjectFramePacket;
use kurbo::{BezPath, Rect, Shape};
use std::collections::HashMap;

/// Every instance of the packet's scene, evaluated once; `None` for a packet that places no component. An error names the layer.
pub(crate) fn evaluate(packet: &ObjectFramePacket) -> Result<Option<ComponentScene>, (usize, &'static str)> {
    if packet.context_id() != "scene-root" {
        return Ok(None);
    }
    let Some(table) = packet.snapshot().document().component_set().filter(|table| !table.instances.is_empty()) else {
        return Ok(None);
    };
    let first = packet.source_layers().iter().position(|layer| layer.layer_uid() == table.instances[0].layer_uid());
    let first = first.ok_or((0, "component instance layer is missing"))?;
    // The component cameras are sampled against the project canvas; a snapshot without a project has no canvas, and then
    // an instance with camera keys is an unavailable slot instead of a guess.
    let canvas = packet.snapshot().project().map(|p| {
        let (w, h) = p.project().canvas_dimensions();
        (f64::from(w), f64::from(h))
    });
    let pin = ScenePin::of_packet(packet);
    evaluate_packet(packet, &pin, canvas, &mut RecordPorts::new(table), &mut PacketOverrides::new(packet))
        .map_err(|_| (first, "component production or pin join refused"))?
        .ok_or((first, "component producer omitted its instance table"))
        .map(Some)
}

pub(crate) fn provider_reason(reason: &ComponentUnavailable) -> &'static str {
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

/// What the inner layers of a placed component hold at its resolved frame.
pub(crate) struct InnerFrame<'a> {
    pub(crate) frame: u32,
    pub(crate) layers: HashMap<&'a str, usize>,
    pub(crate) source_frames: Vec<Option<u32>>,
    /// The images and text blocks held at this frame, keyed by their position in the component's order source space (its
    /// `local` objects, then the whole raster table, then the whole text table): `(inner layer, entry, is_text)`.
    pub(crate) items: HashMap<usize, (usize, usize, bool)>,
}

/// `None` when the instance resolves to no frame at all (it then places nothing).
pub(crate) fn inner_frame<'a>(
    packet: &'a ObjectFramePacket,
    entry: &ComponentLayerEntry,
    placed: &PlacedComponent,
) -> Result<Option<InnerFrame<'a>>, &'static str> {
    let table = packet.snapshot().document().component_set();
    let component = table.and_then(|table| table.component(&entry.symbol_id)).ok_or("component source table is missing")?;
    let Some(frame) = placed.inner_frame.index(component.total_frames() as usize) else {
        if !placed.shapes.is_empty() {
            return Err("unresolved component frame carries shapes");
        }
        return Ok(None);
    };
    let frame = frame as u32;
    let mut source_frames = Vec::with_capacity(component.layers().len());
    let mut layers = HashMap::new();
    for (index, layer) in component.layers().iter().enumerate() {
        layers.insert(layer.layer_uid(), index);
        source_frames.push(if layer.visible() {
            layer.timing.value().ok_or("component inner timing is unavailable")?.exposure(frame).1
        } else {
            None
        });
    }
    let mut held = HashMap::new();
    if let Some(items) = packet.snapshot().document().item_records() {
        let held_on = |target: &ObjectTarget| {
            if target.context_id() != entry.symbol_id || target.scope_kind() != &FrameScopeKind::Authored {
                return Ok(None);
            }
            let layer = *layers.get(target.layer_uid()).ok_or("component item names an unknown layer")?;
            Ok::<_, &'static str>(Some(layer).filter(|&at| source_frames[at] == Some(target.frame())))
        };
        let local = component.objects().len();
        for (at, raster) in items.raster_entries().iter().enumerate() {
            if let Some(layer) = held_on(&raster.target)? {
                held.insert(local + at, (layer, at, false));
            }
        }
        let texts = local + items.raster_entries().len();
        for (at, text) in items.text_entries().iter().enumerate() {
            if let Some(layer) = held_on(&text.target)? {
                held.insert(texts + at, (layer, at, true));
            }
        }
    }
    Ok(Some(InnerFrame { frame, layers, source_frames, items: held }))
}

/// Where the baseline's `symbolId` branch places an `isRaster` dict: camera, then symMatrix, each go through
/// `applyMatrixToStrokeData` (the centre is mapped, width and height take the matrix column scales, rotation is dropped). With
/// neither matrix the stored rect is kept.
pub(crate) fn placed_image_rect(item: &RasterItem, placement: &ResolvedComponentPlacement) -> Result<ImageRect, &'static str> {
    if placement.chain().is_empty() {
        let r = item.display_rect();
        return Ok(ImageRect { x: r.x, y: r.y, width: r.width, height: r.height, rotation: r.rotation });
    }
    let (x, y) = item.center();
    let (width, height) = item.size();
    let stored = ShapeData::Raster(RasterRect {
        flag: serde_json::Value::Bool(true),
        src: None,
        x,
        y,
        width,
        height,
        opacity: None,
        rest: serde_json::Map::new(),
    });
    let placed = evaluate_component_shapes(std::slice::from_ref(&stored), placement)
        .map_err(|_| "component image placement is not finite")?;
    let Some(ShapeData::Raster(moved)) = placed.shapes.first().map(|shape| shape.data()) else {
        return Err("component image placement is unavailable");
    };
    Ok(ImageRect {
        x: moved.x - moved.width / 2.0,
        y: moved.y - moved.height / 2.0,
        width: moved.width,
        height: moved.height,
        rotation: 0.0,
    })
}

/// A placed shape's drawn curve, for its bounds only.
fn shape_path(data: &ShapeData) -> Option<BezPath> {
    let ShapeData::Path { segments, rest } = data else { return None };
    let mut path = BezPath::new();
    path.move_to((segments.first()?.point[0], segments.first()?.point[1]));
    let closed = rest.get("closed").and_then(serde_json::Value::as_bool) == Some(true);
    let count = if closed { segments.len() } else { segments.len() - 1 };
    for i in 0..count {
        let (a, b) = (&segments[i], &segments[(i + 1) % segments.len()]);
        path.curve_to(
            (a.point[0] + a.handle_out[0], a.point[1] + a.handle_out[1]),
            (b.point[0] + b.handle_in[0], b.point[1] + b.handle_in[1]),
            (b.point[0], b.point[1]),
        );
    }
    Some(path).filter(|p| !p.elements().is_empty())
}

/// The bounds of an image rect turned about its centre.
fn turned(r: &ImageRect) -> Rect {
    let (sin, cos) = if r.rotation.is_finite() { r.rotation.to_radians().sin_cos() } else { (0.0, 1.0) };
    let (hw, hh) = (r.width.abs() / 2.0, r.height.abs() / 2.0);
    let (ex, ey) = (hw * cos.abs() + hh * sin.abs(), hw * sin.abs() + hh * cos.abs());
    let (cx, cy) = (r.x + r.width / 2.0, r.y + r.height / 2.0);
    Rect::new(cx - ex, cy - ey, cx + ex, cy + ey)
}

/// The bounds of every placed path (curves tight) and image. A held text block is not in it: its glyphs need the font provider.
pub(crate) fn drawn_bounds(packet: &ObjectFramePacket, placed: &PlacedComponent, inner: &InnerFrame<'_>) -> Result<Option<Rect>, &'static str> {
    let mut boxes: Vec<Rect> = placed.shapes.iter().filter_map(|s| shape_path(s.shape.data())).map(|p| p.bounding_box()).collect();
    if let Some(items) = packet.snapshot().document().item_records() {
        for &(_, at, _) in inner.items.values().filter(|(_, _, is_text)| !is_text) {
            let placement = placed.placement.as_ref().ok_or("component placement is unavailable")?;
            boxes.push(turned(&placed_image_rect(&items.raster_entries()[at].item, placement)?));
        }
    }
    Ok(boxes.into_iter().reduce(|a, b| a.union(b)))
}

/// The paths and images the instance on layer `host` places at the packet's frame, before the host's Motion. `Ok(None)`: it places
/// nothing (a blank frame, a hidden instance), and the baseline pivot is the origin of the empty Paper bounds. A held text block
/// is an error: its glyph bounds come from the render scene.
pub(crate) fn placed_extent(packet: &ObjectFramePacket, host: usize) -> Result<Option<[f64; 4]>, &'static str> {
    let scene = evaluate(packet).map_err(|(_, reason)| reason)?;
    let Some(slot) = scene.iter().flat_map(|s| s.slots()).find(|slot| slot.entry().source_layer_index == host) else {
        return Ok(None);
    };
    let placed = match &slot.entry().outcome {
        ComponentOutcome::Blank => return Ok(None),
        ComponentOutcome::Unavailable(reason) => return Err(provider_reason(reason)),
        ComponentOutcome::Shapes(placed) => placed,
    };
    let Some(inner) = inner_frame(packet, slot.entry(), placed)? else {
        return Ok(None);
    };
    if inner.items.values().any(|(_, _, is_text)| *is_text) {
        return Err("the bounds of Text inside a component come from the render scene");
    }
    Ok(drawn_bounds(packet, placed, &inner)?.map(|r| [r.x0, r.y0, r.x1, r.y1]))
}
