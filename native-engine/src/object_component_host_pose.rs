//! Where a placed component stands: the bounds it pivots about and the chain its host layer applies to everything it places.
//! `userLayers[i].bounds` of the baseline, for an instance layer, is the union of its placed items (camera then symMatrix, before
//! the host's own Motion). The host's Motion turns about that centre, and so does the Motion a layer parented to it inherits; the
//! host's own ancestors then apply nearest first (`buildSceneJson`: `motionMat`, then `parentChain`).
use crate::evaluation::motion_parent_chain::{
    apply_chain_to_image_rect, apply_chain_to_segments, motion_mat_from_values, ChainEntry, ImageRect, MotionMat, Segment,
};
use crate::evaluation::object_component_kernels::object_component_extent as extent;
use crate::evaluation::object_component_kernels::object_component_extent::InnerFrame;
use crate::evaluation::object_scene_style_kernels::object_scene_paint_pose::PaintPose;
use crate::evaluation::object_scene_style_kernels::object_scene_producer_component_scene::{
    ComponentLayerEntry, ComponentOutcome, ComponentScene, PlacedComponent,
};
use crate::object_frame_packet::{ObjectFramePacket, Presence, PropertyHolderTarget};
use crate::object_render_scene::component_scene::{image, unavailable};
use crate::object_render_scene::object_scene_producer_contour::batch::parent;
use crate::object_render_scene::rig_packet_pose::packet_poses;
use crate::object_render_scene::text_scene::parent_chain::SceneParentChains;
use crate::object_render_scene::ObjectSceneError;
use vello::kurbo::Rect;

/// Every instance of the packet's scene, evaluated once; `None` for a packet that places no component.
pub(crate) fn evaluate(packet: &ObjectFramePacket) -> Result<Option<ComponentScene>, ObjectSceneError> {
    extent::evaluate(packet).map_err(|(host, reason)| unavailable(host, reason))
}

/// `extent::inner_frame`: what the instance holds at its resolved frame, `None` when it resolves to none.
pub(super) fn inner_frame<'a>(
    packet: &'a ObjectFramePacket,
    entry: &ComponentLayerEntry,
    placed: &PlacedComponent,
) -> Result<Option<InnerFrame<'a>>, ObjectSceneError> {
    extent::inner_frame(packet, entry, placed).map_err(|reason| unavailable(entry.source_layer_index, reason))
}

/// The union of everything the instance places (`extent::drawn_bounds`, and text by its glyph contours) before the host's own
/// Motion; `None` when nothing is placed.
fn placed_bounds(
    packet: &ObjectFramePacket,
    entry: &ComponentLayerEntry,
    placed: &PlacedComponent,
    inner: &InnerFrame<'_>,
) -> Result<Option<Rect>, ObjectSceneError> {
    let host = entry.source_layer_index;
    let mut bounds = extent::drawn_bounds(packet, placed, inner).map_err(|reason| unavailable(host, reason))?;
    let table = packet.snapshot().document().component_set();
    let component = table.and_then(|table| table.component(&entry.symbol_id));
    if let (Some(component), Some(placement)) = (component, placed.placement.as_ref()) {
        for &(at, item, _) in inner.items.values().filter(|(_, _, is_text)| *is_text) {
            let text = image::text_bounds(packet, &component.layers()[at], placement, item, host)?;
            bounds = bounds.into_iter().chain(text).reduce(|a, b| a.union(b));
        }
    }
    Ok(bounds)
}

/// The bounds of the instance on layer `host` of an evaluated scene; `None` when it places nothing at this frame (a blank frame,
/// or a hidden instance), whose baseline pivot is the origin of the empty Paper bounds.
pub(crate) fn host_bounds(packet: &ObjectFramePacket, scene: &ComponentScene, host: usize) -> Result<Option<Rect>, ObjectSceneError> {
    let Some(slot) = scene.slots().iter().find(|slot| slot.entry().source_layer_index == host) else {
        return Ok(None);
    };
    match &slot.entry().outcome {
        ComponentOutcome::Blank => Ok(None),
        ComponentOutcome::Unavailable(reason) => Err(unavailable(host, extent::provider_reason(reason))),
        ComponentOutcome::Shapes(placed) => match inner_frame(packet, slot.entry(), placed)? {
            Some(inner) => placed_bounds(packet, slot.entry(), placed, &inner),
            None => Ok(None),
        },
    }
}

/// The whole pose of one host: its own Motion about its placed bounds, then its ancestors.
#[derive(Default)]
pub(super) struct HostPose {
    own: Option<ChainEntry>,
    parents: Vec<ChainEntry>,
    chain: Vec<ChainEntry>,
}
impl HostPose {
    pub(super) fn chain(&self) -> &[ChainEntry] {
        &self.chain
    }
    /// The pose the paint style follows (stroke width, gradient endpoints); `None` for a host at rest.
    pub(super) fn paint(&self) -> Option<PaintPose> {
        (!self.chain.is_empty()).then(|| PaintPose::from_chain(self.own, &self.parents))
    }
    /// Every ancestor's opacity: the baseline multiplies `mat.op` of each parent into what the layer draws.
    pub(super) fn parent_opacity(&self) -> f64 {
        self.parents.iter().fold(1.0, |op, entry| op * entry.mat.op)
    }
    pub(super) fn segments(&self, segments: &[Segment]) -> Vec<Segment> {
        apply_chain_to_segments(segments, &self.chain)
    }
    /// `transformImageRect`: the centre orbits the pivot, the size scales, the turn accumulates.
    pub(super) fn image_rect(&self, rect: &ImageRect) -> ImageRect {
        apply_chain_to_image_rect(rect, &self.chain).0
    }
}

/// The host layer's own Motion at the outer frame (opacity is the host factor, applied apart). No holder or an identity: `None`.
fn host_motion(packet: &ObjectFramePacket, index: usize) -> Result<Option<MotionMat>, ObjectSceneError> {
    let target = PropertyHolderTarget {
        context_id: "scene-root".to_owned(),
        layer_uid: packet.source_layers()[index].layer_uid().to_owned(),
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
        .sampled_motion_values(&target)
        .map_err(|_| unavailable(index, "component host Motion sample is unavailable"))?;
    Ok(motion_mat_from_values(v.position, v.anchor, v.rotation, v.scale, 100.0))
}

pub(super) fn host_pose<'a>(
    packet: &'a ObjectFramePacket,
    entry: &ComponentLayerEntry,
    placed: &PlacedComponent,
    inner: &InnerFrame<'_>,
    chains: &SceneParentChains,
    ancestors: &parent::Ancestors<'a>,
) -> Result<HostPose, ObjectSceneError> {
    let index = entry.source_layer_index;
    let own = match host_motion(packet, index)? {
        None => None,
        Some(mat) => {
            let turned = mat.rot != 0.0 || mat.sx != 1.0 || mat.sy != 1.0;
            let bounds = if turned { placed_bounds(packet, entry, placed, inner)? } else { None };
            let centre = bounds.map_or([0.0, 0.0], |b| [b.center().x, b.center().y]);
            Some(ChainEntry { mat, pivot: [centre[0] + mat.ax, centre[1] + mat.ay] })
        }
    };
    let layer = &packet.source_layers()[index];
    let parented = layer.parent_layer_uid.value().is_some_and(Option::is_some);
    // A 3D layer ignores its parents (baseline `is3D`: `parentChain = []`).
    let parents = if parented && layer.three_d.value() != Some(&true) {
        parent::chain(packet, index, &packet_poses(packet), Some(chains), ancestors).map_err(|reason| unavailable(index, reason))?
    } else {
        Vec::new()
    };
    let chain = own.iter().chain(&parents).copied().collect();
    Ok(HostPose { own, parents, chain })
}

#[cfg(all(
    test,
    feature = "font_asset_admission",
    feature = "history",
    feature = "application",
    feature = "project_media_codec",
    feature = "object_expression_runtime"
))]
#[path = "../tests/object_parent_kinds.rs"]
mod parent_kinds_tests;
