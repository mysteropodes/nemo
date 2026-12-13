//! Immutable native document -> sampled D30 chains and evaluated native pivot geometry.
//! No Paper bounds, document writer, cached revision or test-only chain injection.
use crate::evaluation::motion_parent_chain::{
    motion_mat_from_values, ChainEntry, MotionMat, CHAIN_NODE_LIMIT,
};
use crate::object_frame_packet::text::{ObjectLayer, Presence, PropertyHolderTarget};
use crate::object_frame_packet::ObjectFramePacket;
use crate::object_render_scene::object_scene_producer_text::TextSceneItem;
use std::collections::{BTreeMap, BTreeSet};
use vello::kurbo::{Rect, Shape};

#[path = "object_scene_parent_curve.rs"]
pub(crate) mod curve;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChainUnavailable {
    Context,
    MissingLayer,
    MissingParent,
    Cycle,
    Depth,
    Sample,
    Expression,
    LayerContext,
    VectorGeometry,
    RasterGeometry,
    MissingGeometry,
    NullPivot,
}
impl ChainUnavailable {
    pub(crate) fn reason(self) -> &'static str {
        match self {
            Self::Context => "native parent chain context unavailable",
            Self::MissingLayer => "native parent chain layer unavailable",
            Self::MissingParent => "native parent chain target unavailable",
            Self::Cycle => "native parent chain is cyclic",
            Self::Depth => "native parent chain exceeds the D30 bound",
            Self::Sample => "native parent Motion sample unavailable",
            Self::Expression => "native parent Motion expression unavailable",
            Self::LayerContext => "native parent group, rig or effect context unavailable",
            Self::VectorGeometry => "native parent evaluated vector geometry unavailable",
            Self::RasterGeometry => "native parent raster geometry unavailable",
            Self::MissingGeometry => "native parent real geometry pivot unavailable",
            Self::NullPivot => "native Null pivot needs nullPos or retained project canvas",
        }
    }
}
#[derive(Debug, Clone, Copy)]
pub(crate) struct ChainFailure {
    pub(crate) source_index: usize,
    kind: ChainUnavailable,
}
impl ChainFailure {
    pub(crate) fn reason(self) -> &'static str {
        self.kind.reason()
    }
}
#[derive(Debug, Clone, Copy)]
struct PoseSample {
    position: [f64; 2],
    anchor: [f64; 2],
    rotation: f64,
    scale: [f64; 2],
    opacity: f64,
}
impl PoseSample {
    fn mat(self, own: bool) -> Option<MotionMat> {
        // Current Text/raster source paint has ALREADY consumed its own layer opacity.
        motion_mat_from_values(
            self.position,
            self.anchor,
            self.rotation,
            self.scale,
            if own { 100.0 } else { self.opacity },
        )
    }
}
/// #2257: blend, matte and effect properties of a layer are composition inputs the layered compositor applies to the
/// layer's painted result (`SceneEffectPlan`); they do not move a pixel of the layer's own geometry, so they no longer
/// make the layer's transform chain unavailable. A widget, a legacy group or a legacy folder id still do.
fn safe_layer(layer: &ObjectLayer) -> bool {
    layer.widget.value().is_none()
        && layer.groups.value().is_none()
        && !layer.folder_id.value().is_some_and(|v| v.is_some())
}
fn sample(packet: &ObjectFramePacket, layer: usize) -> Result<PoseSample, ChainUnavailable> {
    let source = packet
        .source_layers()
        .get(layer)
        .ok_or(ChainUnavailable::MissingLayer)?;
    if !safe_layer(source) || !crate::object_render_scene::rig_packet_pose::rig_leaves_pivot_alone(packet, layer, source) {
        return Err(ChainUnavailable::LayerContext);
    }
    let target = PropertyHolderTarget {
        context_id: packet.context_id().to_owned(),
        layer_uid: source.layer_uid().to_owned(),
        stroke_id: Presence::Missing,
    };
    if source.is_null_layer() {
        if !crate::evaluation::object_vector_kernels::render_vector_eval::params::null_layer_motion_target(packet.snapshot().document(), &target) {
            return Err(ChainUnavailable::LayerContext);
        }
        let canvas = packet
            .snapshot()
            .project()
            .map(|p| p.project().canvas_dimensions());
        source
            .null_pivot_base(canvas)
            .map_err(|_| ChainUnavailable::NullPivot)?;
    }
    // Raw packets remain strict. An owner-prepared packet supplies only its own
    // already-retired numeric receipts; the scene never invokes an evaluator.
    let values = packet.sampled_motion_values(&target).map_err(|_| {
        let keys = ["position", "anchor", "rotation", "scale", "opacity"];
        if packet
            .snapshot()
            .document()
            .property_holders()
            .unwrap_or(&[])
            .iter()
            .filter(|holder| holder.target() == &target)
            .flat_map(|holder| holder.properties())
            .any(|property| {
                keys.contains(&property.property())
                    && property.expression.value().is_some_and(|code| code.enabled)
            })
        {
            ChainUnavailable::Expression
        } else {
            ChainUnavailable::Sample
        }
    })?;
    Ok(PoseSample {
        position: values.position,
        anchor: values.anchor,
        rotation: values.rotation,
        scale: values.scale,
        opacity: values.opacity,
    })
}
/// Same retained snapshot/context/evaluation frame through construction and both consumers.
/// `bounds` is only construction-local native derived geometry, never authored state.
#[derive(Debug, Clone)]
pub(crate) struct SceneParentChains {
    packet: ObjectFramePacket,
    walks: BTreeMap<usize, Vec<usize>>,
    consumers: BTreeMap<usize, usize>,
    samples: BTreeMap<usize, PoseSample>,
    needed: BTreeSet<usize>,
    bounds: BTreeMap<usize, Rect>,
    // #2372 the Text/raster/video part of `bounds`, so a vector preview can re-join it with its edited geometry.
    media: BTreeMap<usize, Rect>,
}
impl SceneParentChains {
    pub(crate) fn new(packet: &ObjectFramePacket) -> Result<Self, ChainFailure> {
        let mut result = Self {
            packet: packet.clone(),
            walks: BTreeMap::new(),
            consumers: BTreeMap::new(),
            samples: BTreeMap::new(),
            needed: BTreeSet::new(),
            bounds: BTreeMap::new(),
            media: BTreeMap::new(),
        };
        for (layer, source) in packet
            .text_records()
            .map(|r| (r.layer_index(), r.source_index()))
            .chain(
                packet
                    .raster_records()
                    .map(|r| (r.layer_index(), r.source_index())),
            )
            // T12: a video layer has no source record; its layer index names it.
            .chain(
                packet
                    .video_records()
                    .map(|r| (r.layer_index(), r.layer_index())),
            )
        {
            result
                .consumers
                .entry(layer)
                .and_modify(|old| *old = (*old).min(source))
                .or_insert(source);
        }
        let consumers = result.consumers.clone();
        for (start, source_index) in consumers {
            let prepared = (|| -> Result<(), ChainUnavailable> {
                let mut walk = Vec::new();
                let mut seen = BTreeSet::new();
                let mut next = Some(start);
                while let Some(index) = next {
                    if !seen.insert(index) {
                        return Err(ChainUnavailable::Cycle);
                    }
                    // D30 admits at most64 ancestors, plus the consumer's own layer.
                    if walk.len() > CHAIN_NODE_LIMIT {
                        return Err(ChainUnavailable::Depth);
                    }
                    let layer = packet
                        .source_layers()
                        .get(index)
                        .ok_or(ChainUnavailable::MissingLayer)?;
                    let in_context = packet
                        .snapshot()
                        .document()
                        .composition_order
                        .value()
                        .and_then(|order| {
                            order
                                .contexts
                                .iter()
                                .find(|c| c.context_id == packet.context_id())
                        })
                        .is_some_and(|context| {
                            context
                                .layers
                                .iter()
                                .any(|l| l.layer_uid == layer.layer_uid())
                        });
                    let pose = sample(packet, index)?;
                    let parent_uid = layer.parent_layer_uid.value().and_then(Option::as_deref);
                    // Existing v1 item rendering predates compositionOrder. Its frame packet
                    // already pins the selected context/layer; identity unparented geometry
                    // needs no invented parent-order context. Every real parent/pose still
                    // requires the explicit context proof above.
                    let identity_v1 = index == start
                        && walk.is_empty()
                        && packet.snapshot().document().format_version() == 1
                        && packet
                            .snapshot()
                            .document()
                            .composition_order
                            .value()
                            .is_none()
                        && parent_uid.is_none()
                        && pose.mat(true).is_none();
                    if !in_context && !identity_v1 {
                        return Err(ChainUnavailable::Context);
                    }
                    // A 3D consumer layer is placed by its 3D projection around the union bounds of its content, and ignores
                    // its own parents (baseline `is3D`: `motionMat = null; parentChain = []`).
                    let three_d_start = index == start && layer.three_d.value() == Some(&true);
                    if pose.mat(index == start).is_some() || three_d_start {
                        result.needed.insert(index);
                    }
                    result.samples.insert(index, pose);
                    walk.push(index);
                    next = match parent_uid {
                        _ if three_d_start => None,
                        None => None,
                        Some(uid) => Some(
                            packet
                                .source_layers()
                                .iter()
                                .position(|p| p.layer_uid() == uid)
                                .ok_or(ChainUnavailable::MissingParent)?,
                        ),
                    };
                }
                result.walks.insert(start, walk);
                Ok(())
            })();
            prepared.map_err(|kind| ChainFailure { source_index, kind })?;
        }
        result
            .include_vectors()
            .map_err(|(layer, kind)| result.failure(layer, kind))?;
        result
            .include_rasters()
            .map_err(|(layer, kind)| result.failure(layer, kind))?;
        // T12: a contain-fit video is centred on the canvas: its pivot rect is the canvas.
        let canvas = packet
            .snapshot()
            .project()
            .map(|p| p.project().canvas_dimensions());
        for layer in packet.video_records().map(|r| r.layer_index()) {
            if result.needs_bounds(layer) {
                let (w, h) = canvas
                    .ok_or_else(|| result.failure(layer, ChainUnavailable::MissingGeometry))?;
                let rect = Rect::new(0.0, 0.0, f64::from(w), f64::from(h));
                result
                    .add_media(layer, rect)
                    .map_err(|kind| result.failure(layer, kind))?;
            }
        }
        Ok(result)
    }
    fn failure(&self, layer: usize, kind: ChainUnavailable) -> ChainFailure {
        let source_index = self
            .walks
            .iter()
            .filter(|(_, walk)| walk.contains(&layer))
            .filter_map(|(consumer, _)| self.consumers.get(consumer))
            .copied()
            .min()
            .unwrap_or(0);
        ChainFailure { source_index, kind }
    }
    pub(crate) fn needs_bounds(&self, layer: usize) -> bool {
        self.needed.contains(&layer) && !self.packet.source_layers()[layer].is_null_layer()
    }
    fn matches(
        &self,
        layer: usize,
        target: &crate::object_frame_packet::text::ObjectTarget,
    ) -> bool {
        target.context_id() == self.packet.context_id()
            && target.scope_kind() == self.packet.scope_kind()
            && self.packet.source_frame_for_layer(layer) == Some(target.frame())
    }
    /// An ordinary drawing layer (render_vector_eval_params.rs `empty_drawing_kind`: no component instance, duplicator, Null,
    /// folder, rig...) of which no record and no item is held at this packet's frame: its baseline pivot is the origin.
    fn empty_at_frame(&self, layer: usize) -> bool {
        let uid = self.packet.source_layers()[layer].layer_uid();
        let document = self.packet.snapshot().document();
        let target = PropertyHolderTarget {
            context_id: self.packet.context_id().to_owned(),
            layer_uid: uid.to_owned(),
            stroke_id: Presence::Missing,
        };
        crate::evaluation::object_vector_kernels::render_vector_eval::params::empty_drawing_kind(document, &target)
            && !document
            .objects()
            .iter()
            .any(|r| r.target().layer_uid() == uid && self.matches(layer, r.target()))
            && document.item_records().is_none_or(|items| {
                !items
                    .targets()
                    .any(|t| t.layer_uid() == uid && self.matches(layer, t))
            })
    }
    fn include_vectors(&mut self) -> Result<(), (usize, ChainUnavailable)> {
        // The real rest evaluator owns pathFX/paramShape ordering, before layer pose.
        // Legacy closed-cubic records use the existing strict contour admission.
        let records: Vec<_> = self
            .packet
            .snapshot()
            .document()
            .objects()
            .iter()
            .enumerate()
            .filter_map(|(source, record)| {
                self.packet
                    .source_layers()
                    .iter()
                    .position(|l| l.layer_uid() == record.target().layer_uid())
                    .filter(|layer| {
                        self.needs_bounds(*layer) && self.matches(*layer, record.target())
                    })
                    .map(|layer| (source, layer, record.clone()))
            })
            .collect();
        for (source, layer, record) in records {
            let admitted = (|| -> Result<(), ChainUnavailable> {
                let path = self.record_path(source, &record)?;
                if !path.elements().is_empty() { self.add(layer, path.bounding_box())?; }
                Ok(())
            })();
            admitted.map_err(|kind| (layer, kind))?;
        }
        Ok(())
    }
    fn include_rasters(&mut self) -> Result<(), (usize, ChainUnavailable)> {
        let records: Vec<_> = self
            .packet
            .snapshot()
            .document()
            .item_records()
            .into_iter()
            .flat_map(|items| items.raster_entries().iter())
            .filter_map(|entry| {
                self.packet
                    .source_layers()
                    .iter()
                    .position(|l| l.layer_uid() == entry.target.layer_uid())
                    .filter(|layer| {
                        self.needs_bounds(*layer) && self.matches(*layer, &entry.target)
                    })
                    .map(|layer| (layer, entry.item.clone()))
            })
            .collect();
        for (layer, item) in records {
            let admitted = (|| -> Result<(), ChainUnavailable> {
                // Mesh deformation maps through the final D30 rectangle, so its
                // layer pivot still comes from the retained raster display rect.
                if item.is_bitmap_brush() == Some(true)
                    || item.brush_group_id().is_some()
                    || item.is_brush_texture_copy() == Some(true)
                {
                    return Err(ChainUnavailable::RasterGeometry);
                }
                let r = item.display_rect();
                let cx = r.x + r.width / 2.0;
                let cy = r.y + r.height / 2.0;
                let (sin, cos) = r.rotation.to_radians().sin_cos();
                let mut points = Vec::new();
                for (x, y) in [
                    (r.x, r.y),
                    (r.x + r.width, r.y),
                    (r.x + r.width, r.y + r.height),
                    (r.x, r.y + r.height),
                ] {
                    points.push((
                        cx + (x - cx) * cos - (y - cy) * sin,
                        cy + (x - cx) * sin + (y - cy) * cos,
                    ));
                }
                let mut rect = Rect::new(points[0].0, points[0].1, points[0].0, points[0].1);
                for (x, y) in points {
                    rect = rect.union(Rect::new(x, y, x, y));
                }
                self.add_media(layer, rect)?;
                Ok(())
            })();
            admitted.map_err(|kind| (layer, kind))?;
        }
        Ok(())
    }
    /// The caller supplies actual retained-font native contours, including hidden
    /// parent Text at its held source. Keep its font resource in TextSources too.
    pub(crate) fn include_text(
        &mut self,
        layer: usize,
        item: &TextSceneItem,
    ) -> Result<(), ChainUnavailable> {
        if self.needs_bounds(layer) {
            for (path, _) in item.painted() {
                self.add_media(layer, path.contour.path().bounding_box())?;
            }
        }
        Ok(())
    }
    /// `own`, when given, replaces the consumer layer's own pivot geometry (a vector preview, #2372).
    pub(crate) fn chain_with(&self, layer: usize, own: Option<Rect>) -> Result<Vec<ChainEntry>, ChainUnavailable> {
        let mut chain = Vec::new();
        let walk = self.walks.get(&layer).ok_or(ChainUnavailable::MissingLayer)?;
        // A 3D consumer is placed by `place_image` / the 3D vector batch, never by a 2D chain.
        if self.packet.source_layers().get(layer).is_some_and(|l| l.three_d.value() == Some(&true)) {
            return Ok(chain);
        }
        for &index in walk
        {
            if let Some(mat) = self.samples[&index].mat(index == layer) {
                let canvas = self
                    .packet
                    .snapshot()
                    .project()
                    .map(|p| p.project().canvas_dimensions());
                let base = match self.packet.source_layers()[index]
                    .null_pivot_base(canvas)
                    .map_err(|_| ChainUnavailable::NullPivot)?
                {
                    Some(base) => base,
                    None => {
                        match own
                            .filter(|_| index == layer)
                            .or_else(|| self.bounds.get(&index).copied())
                        {
                            Some(rect) => [rect.center().x, rect.center().y],
                            // Nothing drawn on the ancestor at this frame: the baseline pivots about its empty Paper bounds, the origin.
                            None if index != layer && self.empty_at_frame(index) => [0.0, 0.0],
                            None => return Err(ChainUnavailable::MissingGeometry),
                        }
                    }
                };
                let pivot = [base[0] + mat.ax, base[1] + mat.ay];
                if !pivot.iter().all(|v| v.is_finite()) {
                    return Err(ChainUnavailable::MissingGeometry);
                }
                chain.push(ChainEntry { mat, pivot });
            }
        }
        Ok(chain)
    }
    pub(crate) fn finish(self) -> Result<Self, ChainFailure> {
        for &layer in self.walks.keys() {
            self.chain(layer).map_err(|kind| ChainFailure {
                source_index: self.consumers[&layer],
                kind,
            })?;
        }
        Ok(self)
    }
}
