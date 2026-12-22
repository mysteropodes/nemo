//! The pose a duplicated layer gives its copies (`buildSceneJson`): its own Motion about the centre of ALL of them, then its
//! ancestors' nearest first, with every opacity multiplied in. Stroke width and gradient endpoints follow the same chain; dashes
//! never do, because the baseline keeps no registered path of a copy (`layerRetainable`).
use crate::evaluation::motion_parent_chain::ChainEntry;
use crate::evaluation::object_scene_style_kernels::object_scene_paint_pose::PaintPose;
use crate::evaluation::object_vector_kernels::render_vector_eval::EvaluatedVector;
use crate::object_frame_packet::projection::{apply_layer_entry, layer_chain_entry};
use crate::object_frame_packet::{ObjectFramePacket, Presence, PropertyHolderTarget};
use crate::object_render_scene::object_scene_producer_contour::batch::parent;
use crate::object_render_scene::rig_packet_pose::packet_poses;
use crate::object_render_scene::text_scene::parent_chain::SceneParentChains;

pub(crate) struct HostPose {
    own: Option<ChainEntry>,
    parents: Vec<ChainEntry>,
    pub(crate) opacity: f64,
    pub(crate) paint: PaintPose,
}

impl HostPose {
    /// `copies` is everything the layer shows before its own Motion (`copies_rest`).
    pub(crate) fn of<'a>(
        packet: &'a ObjectFramePacket,
        layer_index: usize,
        copies: &[EvaluatedVector],
        chains: Option<&SceneParentChains>,
        ancestors: &parent::Ancestors<'a>,
    ) -> Result<Self, &'static str> {
        let layer = &packet.source_layers()[layer_index];
        // A 3D layer drops its 2D Motion, opacity included, and its parents: the projector places each copy.
        if layer.three_d.value() == Some(&true) {
            return Ok(Self { own: None, parents: Vec::new(), opacity: 1., paint: PaintPose::pinned() });
        }
        let target = PropertyHolderTarget {
            context_id: packet.context_id().to_owned(),
            layer_uid: layer.layer_uid().to_owned(),
            stroke_id: Presence::Missing,
        };
        let motion = packet
            .sampled_motion_values(&target)
            .map_err(|_| "duplicated layer Motion values are unavailable")?;
        let own = layer_chain_entry(copies, &motion).map_err(|_| "duplicated layer Motion refused its numeric inputs")?;
        let parents = if layer.parent_layer_uid.value().is_some_and(Option::is_some) {
            parent::chain(packet, layer_index, &packet_poses(packet), chains, ancestors)?
        } else {
            Vec::new()
        };
        let opacity = parents.iter().fold((motion.opacity / 100.).max(0.), |opacity, entry| opacity * entry.mat.op);
        if !opacity.is_finite() {
            return Err("parent opacity product is not finite");
        }
        let paint = PaintPose::from_chain(own, &parents);
        Ok(Self { own, parents, opacity, paint })
    }

    pub(crate) fn place(&self, vectors: &[EvaluatedVector]) -> Result<Vec<EvaluatedVector>, &'static str> {
        let moved = apply_layer_entry(vectors, self.own).map_err(|_| "duplicated layer Motion refused its numeric inputs")?;
        parent::apply(&moved, &self.parents)
    }
}

#[cfg(all(test, feature = "history", feature = "application", feature = "project_media_codec", feature = "object_expression_runtime", feature = "font_asset_admission"))]
#[path = "../tests/object_duplicator_motion.rs"]
mod tests;
