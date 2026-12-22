//! What a drawing layer or a placed component needs from its ancestors' Text, videos and components.
//! The baseline pivots an ancestor about the Paper bounds of everything it draws (`legacyParentChainMats`). The vector parent
//! chain reads its paths and images itself; glyph contours and placed component items only exist in this scene, so the chain
//! owner lays them out once per frame and keeps their bounds for every layer that turns about them.
use crate::evaluation::motion_parent_chain::{motion_mat_from_values, CHAIN_NODE_LIMIT};
use crate::evaluation::object_scene_style_kernels::object_scene_producer_component_scene::ComponentScene;
use crate::object_frame_packet::text::{Presence, PropertyHolderTarget};
use crate::object_frame_packet::{ObjectFramePacket, SnapshotIndex};
use crate::object_render_scene::component_scene::host_pose;
use crate::object_render_scene::text_scene::parent_chain::{ChainUnavailable, SceneParentChains};
use std::collections::BTreeSet;
use vello::kurbo::Rect;

/// Whether the layer places a component instance.
pub(crate) fn places_component(packet: &ObjectFramePacket, layer: usize) -> bool {
    packet.source_layers().get(layer).is_some_and(|l| {
        let set = packet.snapshot().document().component_set();
        set.is_some_and(|set| set.instance(packet.context_id(), l.layer_uid()).is_some())
    })
}

/// The scene layers holding a Text block, in any frame.
fn text_layers(packet: &ObjectFramePacket) -> BTreeSet<&str> {
    let items = packet.snapshot().document().item_records();
    items
        .into_iter()
        .flat_map(|items| items.text_entries())
        .filter(|entry| entry.target.context_id() == packet.context_id())
        .map(|entry| entry.target.layer_uid())
        .collect()
}

/// The posed ancestors holding Text, a shown video or a component, of every drawing layer and placed component that follows a parent. A walk
/// that cannot be completed stops there: the consumer's own chain reports why.
pub(crate) fn media_ancestors(packet: &ObjectFramePacket) -> BTreeSet<usize> {
    let layers = packet.source_layers();
    let mut media = BTreeSet::new();
    if packet.context_id() != "scene-root" || !layers.iter().any(|l| l.parent_layer_uid.value().is_some_and(Option::is_some)) {
        return media;
    }
    let index = SnapshotIndex::of(packet.snapshot());
    let mut followers: BTreeSet<usize> = packet.records().map(|r| r.source_layer_index()).collect();
    let instances = packet.snapshot().document().component_set().map_or(&[][..], |set| &set.instances);
    let shown = |layer: &usize| crate::object_frame_packet::solo_view::layer_visible(packet.context_id(), layers, &layers[*layer]);
    followers.extend(instances.iter().filter_map(|i| index.layer(i.layer_uid())).filter(shown));
    let texts = text_layers(packet);
    let videos: BTreeSet<usize> = packet.video_records().map(|r| r.layer_index()).collect();
    if texts.is_empty() && instances.is_empty() && videos.is_empty() {
        return media;
    }
    let mut seen = BTreeSet::new();
    for start in followers {
        // A 3D layer ignores its parents.
        if layers[start].three_d.value() == Some(&true) {
            continue;
        }
        let mut next = layers[start].parent_layer_uid.value().and_then(Option::as_deref);
        let mut depth = 0;
        while let Some(at) = next.and_then(|uid| index.layer(uid)) {
            depth += 1;
            if depth > CHAIN_NODE_LIMIT || !seen.insert(at) {
                break;
            }
            let holds = texts.contains(layers[at].layer_uid()) || places_component(packet, at) || videos.contains(&at);
            if holds && posed(packet, at) {
                media.insert(at);
            }
            next = layers[at].parent_layer_uid.value().and_then(Option::as_deref);
        }
    }
    media
}

fn posed(packet: &ObjectFramePacket, layer: usize) -> bool {
    let target = PropertyHolderTarget {
        context_id: packet.context_id().to_owned(),
        layer_uid: packet.source_layers()[layer].layer_uid().to_owned(),
        stroke_id: Presence::Missing,
    };
    packet
        .sampled_motion_values(&target)
        .is_ok_and(|v| motion_mat_from_values(v.position, v.anchor, v.rotation, v.scale, v.opacity).is_some())
}

impl SceneParentChains {
    /// Text (or the video frame) of this layer has to be measured for a pivot, whether an item or a drawing turns about it.
    pub(crate) fn needs_text(&self, layer: usize) -> bool {
        self.needs_bounds(layer) || self.followed.contains(&layer)
    }
    /// The component scene this owner evaluated for a pivot, so the placed paint does not evaluate it again.
    pub(crate) fn components(&self) -> Option<&ComponentScene> {
        self.components.as_ref()
    }
    /// The bounds of the Text and placed component items an ancestor draws. An ancestor that holds either is known only here,
    /// so a chain read without this owner refuses instead of pivoting elsewhere.
    pub(crate) fn media_bounds(chains: Option<&Self>, packet: &ObjectFramePacket, layer: usize) -> Result<Option<Rect>, &'static str> {
        match chains {
            Some(chains) => Ok(chains.media.get(&layer).copied()),
            None if places_component(packet, layer) || text_layers(packet).contains(packet.source_layers()[layer].layer_uid()) => {
                Err("a Text or component parent needs the scene's own bounds")
            }
            None => Ok(None),
        }
    }
    pub(super) fn include_components(&mut self) -> Result<(), (usize, ChainUnavailable)> {
        let hosts: Vec<usize> = self
            .needed
            .union(&self.followed)
            .copied()
            .filter(|&layer| places_component(&self.packet, layer))
            .collect();
        let Some(&first) = hosts.first() else {
            return Ok(());
        };
        let Some(scene) = host_pose::evaluate(&self.packet).map_err(|_| (first, ChainUnavailable::ComponentGeometry))? else {
            return Ok(());
        };
        for host in hosts {
            let bounds = host_pose::host_bounds(&self.packet, &scene, host).map_err(|_| (host, ChainUnavailable::ComponentGeometry))?;
            if let Some(rect) = bounds {
                self.add_media(host, rect).map_err(|kind| (host, kind))?;
            }
        }
        self.components = Some(scene);
        Ok(())
    }
}
