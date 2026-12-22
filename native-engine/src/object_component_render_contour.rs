//! One placed component contour: the evaluated camera -> symMatrix path with its post-override style,
//! after the inner layer, held source and raw opacity checks, and the layer gates the component's other
//! paints share.
use crate::evaluation::motion_parent_chain::Segment;
use crate::evaluation::object_scene_style_kernels::object_scene_producer_component_select::ComponentShape;
use crate::evaluation::object_scene_style_kernels::object_scene_producer_component_shape::ShapeData;
use crate::evaluation::object_scene_style_kernels::object_scene_style_item::{
    style_of_record_posed, style_of_record_with_opacity, LEGACY_FAMILY,
};
use crate::evaluation::object_scene_style_kernels::object_scene_style_paint::FillResolution;
use crate::evaluation::object_vector_kernels::render_vector_stroke::stroke_reach;
use crate::object_frame_packet::{sample_property_raw, ObjectFramePacket};
use crate::object_frame_packet::{
    FrameScopeKind, ObjectLayer, Presence, PropertyHolderTarget, VECTOR_FAMILY,
};
use crate::object_render_scene::component_scene::host_pose::HostPose;
use crate::object_render_scene::component_scene::{unavailable, ComponentPaint};
use crate::object_render_scene::object_scene_style_emit::prepare_item;
use crate::object_render_scene::render_vector_path::{flat, VectorShape};
use crate::object_render_scene::ObjectSceneError;
use crate::render_geometry::{ClosedCubicPath, CubicSegment};

pub(crate) fn layer_supported(
    packet: &ObjectFramePacket,
    context: &str,
    layer: &ObjectLayer,
    host: usize,
) -> Result<(), ObjectSceneError> {
    // #2257: blend, matte and effect properties of a layer in the packet's own context are composition inputs the
    // layered compositor joins (`SceneEffectPlan`); a layer inside a component's own stack has no such join.
    let joined = context == packet.context_id();
    if !joined
        && (layer.blend_mode().is_some_and(|mode| mode != "normal") || !layer.blend_keys().is_empty())
    {
        return Err(unavailable(
            host,
            "component layer blend mode requires a layered consumer",
        ));
    }
    // An inner parent link draws nothing here: the baseline gives each inner layer its own Motion only (`getEffectiveStrokes`).
    // A placed host follows its ancestors (`host_pose`).
    if layer.rig().is_some()
        || layer.is_folder_layer()
        || (!joined
            && (layer.is_effect_layer()
                || layer
                    .effects()
                    .is_some_and(|effects| effects.iter().any(|effect| effect.enabled))
                || layer.effects_from().is_some()
                || layer.matte_on()
                || !layer.mattes_more().is_empty()))
    {
        return Err(unavailable(
            host,
            "component layer needs an unjoined parent/rig/effect provider",
        ));
    }
    if layer.path_fx().is_some_and(|effects| {
        effects
            .iter()
            .any(|effect| effect.enabled_flag() != Some(false))
    }) {
        return Err(unavailable(
            host,
            "component layer path effects are unavailable",
        ));
    }
    if packet
        .snapshot()
        .document()
        .duplicator_set()
        .is_some_and(|set| set.duplicator(context, layer.layer_uid()).is_some())
    {
        return Err(unavailable(
            host,
            "component duplicator consumer is unavailable",
        ));
    }
    Ok(())
}

pub(crate) fn raw_opacity(
    packet: &ObjectFramePacket,
    target: &PropertyHolderTarget,
    frame: f64,
    host: usize,
) -> Result<f64, ObjectSceneError> {
    let values = sample_property_raw(packet.snapshot(), target, "opacity", frame)
        .map_err(|_| unavailable(host, "component raw opacity sampler refused"))?;
    match values.as_slice() {
        [value] if value.is_finite() => Ok((value / 100.0).max(0.0)),
        _ => Err(unavailable(
            host,
            "component raw opacity must be one finite number",
        )),
    }
}

pub(crate) fn compile(
    packet: &ObjectFramePacket,
    shape: &ComponentShape,
    host: usize,
    host_factor: f64,
    inner_frame: f64,
    symbol: &str,
    host_pose: &HostPose,
) -> Result<ComponentPaint, ObjectSceneError> {
    let source = shape.source.as_ref();
    let target = source.target();
    if target != &shape.target
        || target.context_id() != symbol
        || target.scope_kind() != &FrameScopeKind::Authored
    {
        return Err(unavailable(
            host,
            "component source and evaluated target differ",
        ));
    }
    let component = packet
        .snapshot()
        .document()
        .component_set()
        .and_then(|set| set.component(symbol))
        .ok_or_else(|| unavailable(host, "component source table is unavailable"))?;
    let layer = component
        .layers()
        .iter()
        .find(|layer| layer.layer_uid() == target.layer_uid())
        .ok_or_else(|| unavailable(host, "component source layer is unavailable"))?;
    layer_supported(packet, symbol, layer, host)?;
    let source_frame = layer.timing.value().and_then(|timing| {
        component.total_frames().checked_sub(1).and_then(|last| {
            if inner_frame >= 0.0 && inner_frame.fract() == 0.0 && inner_frame <= f64::from(last) {
                timing.exposure(inner_frame as u32).1
            } else {
                None
            }
        })
    });
    if source_frame != Some(target.frame()) {
        return Err(unavailable(
            host,
            "component held source differs from resolved inner frame",
        ));
    }
    let layer_target = PropertyHolderTarget {
        context_id: symbol.to_owned(),
        layer_uid: target.layer_uid().to_owned(),
        stroke_id: Presence::Missing,
    };
    let element_target = PropertyHolderTarget {
        stroke_id: Presence::Present(target.stroke_id().to_owned()),
        ..layer_target.clone()
    };
    let layer_raw = raw_opacity(packet, &layer_target, inner_frame, host)?;
    let inner = layer_raw * raw_opacity(packet, &element_target, inner_frame, host)?;
    let factor = host_factor * inner;
    // The dict `getEffectiveStrokes` returns: inner layer and element Motion opacity folded in, the
    // host's own opacity not (it applies when the scene is drawn).
    let mut record = source.clone();
    if let Presence::Present(body) = &mut record.vector {
        body.opacity = body
            .opacity
            .as_f64()
            .and_then(|opacity| serde_json::Number::from_f64(opacity * inner))
            .ok_or_else(|| unavailable(host, "component opacity is not finite"))?;
    }
    // The host's `motionMat` and its parents' scale the stroke width and moves gradient endpoints with the path.
    let style = match host_pose.paint() {
        Some(paint) => style_of_record_posed(source, factor, packet, &paint),
        None => style_of_record_with_opacity(source, factor),
    }
    .map_err(|error| unavailable(host, error.message()))?;
    let prepared = prepare_item(&style).map_err(|error| unavailable(host, error.message()))?;
    let ShapeData::Path { segments, rest } = shape.shape.data() else {
        return Err(unavailable(host, "component has no admitted cubic path"));
    };
    if rest.get("closed").and_then(serde_json::Value::as_bool) != Some(source.geometry.closed)
        || source.geometry.kind != "cubic-path"
        || source.geometry.coordinate_space != "document-world"
        || source.geometry.handle_space != "relative"
        || !matches!(source.family.as_str(), LEGACY_FAMILY | VECTOR_FAMILY)
    {
        return Err(unavailable(
            host,
            "component source geometry is unsupported",
        ));
    }
    let posed: Vec<Segment> = segments
        .iter()
        .map(|s| Segment { point: s.point, handle_in: Some(s.handle_in), handle_out: Some(s.handle_out) })
        .collect();
    // `transformSegments(sd.segments, motionPivot, motionMat)`: scale in the pivot's frame, rotate, translate last.
    let posed = host_pose.segments(&posed);
    let segments: Vec<_> = posed
        .iter()
        .map(|segment| CubicSegment {
            point: segment.point,
            handle_in: segment.handle_in.unwrap_or([0.0, 0.0]),
            handle_out: segment.handle_out.unwrap_or([0.0, 0.0]),
        })
        .collect();
    // Reuse the existing vector admission for open/closed paths and GPU bounds.
    // Its clipping contour is validation metadata only and is never retained here.
    let validated = VectorShape::new(&segments, source.geometry.closed, stroke_reach(&style))
        .map_err(|reason| unavailable(host, reason))?;
    let contour = if source.geometry.closed {
        ClosedCubicPath::new(segments).ok()
    } else {
        None
    };
    // A legacy fill scaled to 0 has no area left: it draws nothing and exports nothing.
    if source.family == LEGACY_FAMILY && contour.is_none() && !flat(&validated.path) {
        return Err(unavailable(
            host,
            "legacy component fill requires a real closed contour",
        ));
    }
    let svg_rgba = if source.family == LEGACY_FAMILY {
        match &style.fill {
            FillResolution::Solid(solid) if style.stroke.is_none() => {
                let mut rgba = [0.0; 4];
                for (value, channel) in rgba.iter_mut().zip(solid.channels()) {
                    *value = channel
                        .as_f64()
                        .ok_or_else(|| unavailable(host, "component SVG paint is not finite"))?;
                }
                Some(rgba)
            }
            _ => {
                return Err(unavailable(
                    host,
                    "legacy component fill has no solid style",
                ))
            }
        }
    } else {
        None
    };
    Ok(ComponentPaint {
        record,
        host_layer_index: host,
        dab_opacity: host_factor * layer_raw,
        target: target.clone(),
        contour,
        path: validated.path,
        style,
        prepared,
        svg_rgba,
    })
}
