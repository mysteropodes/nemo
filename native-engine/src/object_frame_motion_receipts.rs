//! Owned numeric Motion values from the exact frame producer; no evaluator escapes.
use crate::evaluation::object_component_kernels::duplicator_placement_modes::JsNumber;
use crate::evaluation::object_component_kernels::object_effector_layers::MotionPort;
use crate::evaluation::property_projection_3d::Pose3D;
use crate::object_document::{ObjectDocument, PropertyHolder};
use crate::object_frame_packet::{
    MotionValues, ObjectFrameError, ObjectFramePacket, Presence, PropertyHolderTarget,
};

pub(crate) const KEYS: [&str; 5] = ["position", "anchor", "rotation", "scale", "opacity"];
#[derive(Debug, Clone)]
pub(super) struct MotionReceipt {
    target: PropertyHolderTarget,
    values: MotionValues,
    pose: Option<Pose3D>,
}

/// The evaluated `matteOn` of every layer whose switch carries an ENABLED expression, as the owner's expression port
/// returned it at the packet's frame (baseline `matteOnAt` reads `valueAtFrame`, which runs the expression). A layer
/// whose value the port could not produce has no receipt: the layer-composition join then refuses it typed.
pub(super) fn capture_matte_on(
    packet: &ObjectFramePacket,
    motion: &dyn MotionPort,
) -> Vec<(String, f64)> {
    let document = packet.snapshot().document();
    let index = crate::object_frame_packet::SnapshotIndex::of(packet.snapshot());
    let mut out = Vec::new();
    for layer in packet.source_layers() {
        let target = PropertyHolderTarget {
            context_id: packet.context_id().to_owned(),
            layer_uid: layer.layer_uid().to_owned(),
            stroke_id: Presence::Missing,
        };
        let expressed = index.holders(document, &target).any(|holder| {
            holder.properties().iter().any(|property| {
                property.property() == "matteOn"
                    && property.expression.value().is_some_and(|code| code.enabled)
            })
        });
        if !expressed {
            continue;
        }
        let Ok(Some(values)) = motion.value(layer.layer_uid(), "matteOn") else {
            continue;
        };
        match values.first() {
            // An empty result reads as matted (`!v || v[0] == null`).
            None => out.push((layer.layer_uid().to_owned(), 100.)),
            Some(JsNumber::Value(value)) if value.is_finite() => {
                out.push((layer.layer_uid().to_owned(), *value));
            }
            Some(_) => {}
        }
    }
    out
}

/// The shown instance layers that follow a parent: their own chain takes the owner's values, like a drawing's.
fn parented_components(packet: &ObjectFramePacket) -> Vec<usize> {
    let Some(set) = packet.snapshot().document().component_set().filter(|_| packet.context_id() == "scene-root") else {
        return Vec::new();
    };
    let layers = packet.source_layers();
    let parented = |layer: &crate::object_document::ObjectLayer| {
        layer.parent_layer_uid.value().is_some_and(Option::is_some)
            && crate::object_frame_packet::solo_view::layer_visible(packet.context_id(), layers, layer)
            && set.instance(packet.context_id(), layer.layer_uid()).is_some()
    };
    layers.iter().enumerate().filter(|(_, layer)| parented(layer)).map(|(index, _)| index).collect()
}

/// The shown duplicated layers without a drawing of their own: what they copy is placed by their own Motion all the same.
fn empty_duplicated(packet: &ObjectFramePacket) -> Vec<usize> {
    let document = packet.snapshot().document();
    let Some(set) = document.duplicator_set().filter(|_| packet.context_id() == "scene-root") else {
        return Vec::new();
    };
    let layers = packet.source_layers();
    let posed = |layer: &crate::object_document::ObjectLayer| {
        let target = PropertyHolderTarget {
            context_id: packet.context_id().to_owned(),
            layer_uid: layer.layer_uid().to_owned(),
            stroke_id: Presence::Missing,
        };
        set.duplicator(packet.context_id(), layer.layer_uid()).is_some()
            && crate::object_frame_packet::solo_view::layer_visible(packet.context_id(), layers, layer)
            && crate::evaluation::object_vector_kernels::render_vector_eval::params::empty_layer_motion_target(document, &target)
    };
    layers.iter().enumerate().filter(|(_, layer)| posed(layer)).map(|(index, _)| index).collect()
}

pub(super) fn capture(
    packet: &ObjectFramePacket,
    motion: &dyn MotionPort,
) -> Result<Vec<MotionReceipt>, ObjectFrameError> {
    // First position of each source layer uid, and whether any layer of that uid has its 3D switch on.
    let mut positions = std::collections::HashMap::new();
    let mut three_d = std::collections::HashMap::new();
    for (index, layer) in packet.source_layers().iter().enumerate() {
        positions.entry(layer.layer_uid()).or_insert(index);
        *three_d.entry(layer.layer_uid()).or_insert(false) |= layer.three_d.value() == Some(&true);
    }
    let mut needed = std::collections::BTreeSet::new();
    for layer in packet.records().filter(|r| {
        let target = PropertyHolderTarget {context_id: packet.context_id().to_owned(),
            layer_uid: packet.source_layers()[r.source_layer_index()].layer_uid().to_owned(), stroke_id: Presence::Missing};
        crate::evaluation::object_vector_kernels::render_vector_eval::common_layer_motion_target_at(packet.snapshot(), &target)
    }).map(|r| r.source_layer_index()).chain(packet
        .raster_records()
        .map(|r| r.layer_index()))
        .chain(packet.text_records().map(|r| r.layer_index()))
        .chain(parented_components(packet))
        .chain(empty_duplicated(packet))
    {
        let mut next = Some(layer);
        let mut walk = std::collections::BTreeSet::new();
        while let Some(index) = next {
            if !walk.insert(index)
                || walk.len() > crate::evaluation::motion_parent_chain::CHAIN_NODE_LIMIT + 1
            {
                return Err(ObjectFrameError::Unavailable);
            }
            needed.insert(index);
            let source = packet
                .source_layers()
                .get(index)
                .ok_or(ObjectFrameError::InvalidSource)?;
            next = source
                .parent_layer_uid
                .value()
                .and_then(Option::as_deref)
                .map(|uid| positions.get(uid).copied().ok_or(ObjectFrameError::InvalidSource))
                .transpose()?;
        }
    }
    let mut targets = needed
        .into_iter()
        .map(|layer| PropertyHolderTarget {
            context_id: packet.context_id().to_owned(),
            layer_uid: packet.source_layers()[layer].layer_uid().to_owned(),
            stroke_id: Presence::Missing,
        })
        .collect::<Vec<_>>();
    // Hidden ancestor Text used for a real pivot must use the same numeric source.
    if let Some(items) = packet.snapshot().document().item_records() {
        for entry in items.text_entries() {
            let target = &entry.target;
            let Some(layer) = packet
                .source_layers()
                .iter()
                .position(|l| l.layer_uid() == target.layer_uid())
            else {
                continue;
            };
            if target.context_id() == packet.context_id()
                && target.scope_kind() == packet.scope_kind()
                && packet.source_frame_for_layer(layer) == Some(target.frame())
                && targets.iter().any(|t| t.layer_uid() == target.layer_uid())
            {
                targets.push(PropertyHolderTarget {
                    context_id: packet.context_id().to_owned(),
                    layer_uid: target.layer_uid().to_owned(),
                    stroke_id: Presence::Present(target.stroke_id().to_owned()),
                });
            }
        }
    }
    let mut receipts = targets
        .into_iter()
        .map(|target| {
            let read = |key: &'static str| -> Result<Vec<f64>, ObjectFrameError> {
                let values = match target.stroke_id() {
                    Some(stroke) => motion.element_value(target.layer_uid(), stroke, key),
                    None => motion.value(target.layer_uid(), key),
                }
                .map_err(|_| ObjectFrameError::Unavailable)?
                .ok_or(ObjectFrameError::Unavailable)?;
                values
                    .into_iter()
                    .map(|v| match v {
                        JsNumber::Value(v) if v.is_finite() => Ok(v),
                        _ => Err(ObjectFrameError::Unavailable),
                    })
                    .collect()
            };
            let pair = |key| match read(key)?.as_slice() {
                [x, y] => Ok([*x, *y]),
                _ => Err(ObjectFrameError::Unavailable),
            };
            let scalar = |key| match read(key)?.as_slice() {
                [v] => Ok(*v),
                _ => Err(ObjectFrameError::Unavailable),
            };
            let values = MotionValues {
                position: pair("position")?,
                anchor: pair("anchor")?,
                rotation: scalar("rotation")?,
                scale: pair("scale")?,
                opacity: scalar("opacity")?,
            };
            // The original producer evaluates ordinary2D Motion first, even
            // when3D then suppresses its final affine/opacity paint. Reuse those
            // actual values; never run those guests a second time forPose3D.
            let pose = if target.stroke_id().is_none()
                && three_d.get(target.layer_uid()).copied().unwrap_or(false)
            {
                Some(Pose3D {
                    position: values.position,
                    anchor: values.anchor,
                    rotation: values.rotation,
                    scale: values.scale,
                    position_z: scalar("positionZ")?,
                    rotation_x: scalar("rotationX")?,
                    rotation_y: scalar("rotationY")?,
                })
            } else {
                None
            };
            Ok(MotionReceipt {
                target,
                values,
                pose,
            })
        })
        .collect::<Result<Vec<_>, ObjectFrameError>>()?;
    // A stable sort keeps the first receipt of a target first, so the binary search finds what `iter().find` found.
    receipts.sort_by(|a, b| receipt_key(&a.target).cmp(&receipt_key(&b.target)));
    Ok(receipts)
}

fn receipt_key(target: &PropertyHolderTarget) -> (&str, &str, Option<&str>) {
    (target.context_id(), target.layer_uid(), target.stroke_id())
}

impl ObjectFramePacket {
    /// The receipt of `target`, from receipts `capture` left sorted by target.
    fn motion_receipt(&self, target: &PropertyHolderTarget) -> Option<&MotionReceipt> {
        let key = receipt_key(target);
        let at = self.motion_receipts.partition_point(|r| receipt_key(&r.target) < key);
        self.motion_receipts.get(at).filter(|r| &r.target == target)
    }
    /// The evaluated `matteOn` of a layer whose switch is expressed, when the owner's expression port produced it.
    pub(crate) fn evaluated_matte_on(&self, layer_uid: &str) -> Option<f64> {
        self.matte_on_receipts
            .iter()
            .find(|(uid, _)| uid == layer_uid)
            .map(|(_, value)| *value)
    }
    pub(crate) fn sampled_pose_3d(
        &self,
        target: &PropertyHolderTarget,
    ) -> Result<Option<Pose3D>, ObjectFrameError> {
        if target.context_id() != self.context_id()
            || target.context_id() != "scene-root"
            || target.stroke_id().is_some()
        {
            return Err(ObjectFrameError::InvalidContext);
        }
        let layer = self
            .source_layers()
            .iter()
            .find(|l| l.layer_uid() == target.layer_uid())
            .ok_or(ObjectFrameError::InvalidSource)?;
        if layer.three_d.value() != Some(&true) {
            return Ok(None);
        }
        match self.motion_receipt(target) {
            Some(receipt) => receipt.pose.map(Some).ok_or(ObjectFrameError::Unavailable),
            None => self
                .snapshot()
                .sampled_pose_3d(target, f64::from(self.frame()))
                .map_err(|_| ObjectFrameError::Unavailable),
        }
    }
    /// The receipt is private and inseparable from this packet's snapshot/frame.
    /// Strict raw packets continue to refuse enabled expressions.
    pub(crate) fn sampled_motion_values(
        &self,
        target: &PropertyHolderTarget,
    ) -> Result<MotionValues, ObjectFrameError> {
        if target.context_id() != self.context_id() {
            return Err(ObjectFrameError::InvalidContext);
        }
        self.motion_receipt(target)
            .map(|r| Ok(r.values))
            .unwrap_or_else(|| {
                self.snapshot()
                    .sampled_motion_values(target, f64::from(self.frame()))
                    .map_err(|_| ObjectFrameError::Unavailable)
            })
    }
}

pub(crate) fn text_element(document: &ObjectDocument, target: &PropertyHolderTarget) -> bool {
    target.stroke_id().is_some_and(|stroke| {
        document.item_records().is_some_and(|items| {
            items.text_entries().iter().any(|entry| {
                entry.target.context_id() == target.context_id()
                    && entry.target.layer_uid() == target.layer_uid()
                    && entry.target.stroke_id() == stroke
            })
        })
    })
}

/// Remove only values the actual owner port captures for real Scene consumers.
pub(crate) fn remaining_holder(
    document: &ObjectDocument,
    holder: &PropertyHolder,
    evaluated: bool,
) -> Option<PropertyHolder> {
    let target = holder.target();
    let layer = target.stroke_id().is_none()
        && crate::evaluation::object_vector_kernels::render_vector_eval::motion::scene_consumer_uses_layer(document, target);
    // An empty drawing layer's Motion is consumed like a Null's: it poses the layers parented to it and draws nothing.
    let common =
        crate::evaluation::object_vector_kernels::render_vector_eval::common_layer_motion_target(
            document, target,
        ) || crate::evaluation::object_vector_kernels::render_vector_eval::params::empty_layer_motion_target(document, target);
    let three_d_on = document
        .layers()
        .iter()
        .any(|l| l.layer_uid() == target.layer_uid() && l.three_d.value() == Some(&true));
    // The stored 3D keys of a layer whose switch is off are dormant whatever else the layer holds (mask, component, ...).
    let dormant_layer = evaluated
        && !three_d_on
        && target.stroke_id().is_none()
        && target.context_id() == "scene-root"
        && document.layers().iter().any(|l| l.layer_uid() == target.layer_uid());
    let base = layer || common || text_element(document, target);
    // #2257: a layer's `matteOn` track is consumed by the layer-composition join (`matteOnAt`, `>= 50` is matted).
    let matte_on = target.stroke_id().is_none()
        && target.context_id() == "scene-root"
        && document.layers().iter().any(|l| l.layer_uid() == target.layer_uid());
    if !(base || dormant_layer || matte_on) {
        return None;
    }
    // A mixed visible contour and Text/raster layer
    // may consume only its shared opacity here. Other pose fields must not be
    // admitted on the strength of a Text/raster sibling alone.
    let mixed = layer
        && !crate::evaluation::object_vector_kernels::render_vector_eval::motion::layer_vectors_batchable(document, target)
        && document.layers().iter().any(|l| {
            l.layer_uid() == target.layer_uid()
                && crate::object_frame_packet::solo_view::layer_visible("scene-root", document.layers(), l)
                && document.objects().iter().any(|record| {
                    record.target().context_id() == target.context_id()
                        && record.target().layer_uid() == target.layer_uid()
                })
        });
    let mut remaining = holder.clone();
    remaining.properties.retain(|p| {
        let key = p.property();
        // #2520/#2525: with the 3D switch off the three 3D keys are stored but dormant (the baseline `toggleLayer3D` keeps
        // them), so a common layer ignores them rather than refusing the frame; with it on the Pose3D consumer reads them.
        // A Text/raster layer with the switch off ignores them the same way on the owner's Motion route; the strict raw packet
        // keeps refusing any property it does not consume.
        let dormant_key = dormant_layer && ["positionZ", "rotationX", "rotationY"].contains(&key);
        let consumed = KEYS.contains(&key)
            || ((common || dormant_key) && ["positionZ", "rotationX", "rotationY"].contains(&key));
        let owned = (base && consumed && (common || !mixed || key == "opacity"))
            || dormant_key
            || (matte_on && key == "matteOn");
        !owned || (!evaluated && p.expression.value().is_some_and(|e| e.enabled))
    });
    if remaining.properties.len() == holder.properties().len() {
        return None;
    }
    if evaluated && remaining.properties.is_empty() {
        remaining.controls = Presence::Missing;
    }
    Some(remaining)
}
