//! Pure raw Motion sampling from one retained native snapshot. No expression execution.
use crate::animation_curve::{evaluate_curve, CurveSample};
use crate::object_document::{
    OrderKey, Presence, PropertyHolder, PropertyHolderTarget, PropertyRecord,
};
use crate::revision::ObjectSnapshot;
use serde_json::Number;

#[path = "object_frame_camera.rs"]
mod camera;
#[path = "object_frame_motion_values.rs"]
pub(crate) mod frame_motion;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertySampleError {
    InvalidFrame,
    MissingTarget,
    UnsupportedProperty,
    Unavailable,
}
fn numbers(values: &[Number]) -> Result<Vec<f64>, PropertySampleError> {
    values
        .iter()
        .map(|value| {
            value
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or(PropertySampleError::Unavailable)
        })
        .collect()
}
fn frame(key: &OrderKey) -> f64 {
    key.frame.as_f64().expect("admitted key frame")
}
fn handle(value: &Presence<Vec<Number>>) -> [f64; 2] {
    value
        .value()
        .map(|v| [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()])
        .unwrap_or([0., 0.])
}
pub(crate) fn target_exists(snapshot: &ObjectSnapshot, target: &PropertyHolderTarget) -> bool {
    let document = snapshot.document();
    if let Some(component) = document.component_set().and_then(|set| {
        set.components
            .iter()
            .find(|component| component.symbol_id() == target.context_id())
    }) {
        return component
            .layers()
            .iter()
            .any(|layer| layer.layer_uid() == target.layer_uid())
            && target.stroke_id().is_none_or(|stroke| {
                PropertyHolder::item_target_exists(document, target)
                    || component.objects().iter().any(|record| {
                        let item = record.target();
                        item.context_id() == target.context_id()
                            && item.layer_uid() == target.layer_uid()
                            && item.stroke_id() == stroke
                            && item.scope_kind()
                                == &crate::object_document::FrameScopeKind::Authored
                    })
            });
    }
    let context_exists =
        document
            .composition_order
            .value()
            .map_or(target.context_id() == "scene-root", |plan| {
                plan.contexts
                    .iter()
                    .any(|context| context.context_id == target.context_id())
            });
    let index = index::SnapshotIndex::of(snapshot);
    // Both operands are pure; the layer-local record check runs first because it is the cheap one.
    context_exists
        && index.layer(target.layer_uid()).is_some()
        && target.stroke_id().is_none_or(|stroke| {
            index.authored_record(target.context_id(), target.layer_uid(), stroke)
                || PropertyHolder::item_target_exists(document, target)
        })
}
pub(crate) fn default_curve() -> Vec<CurveSample> {
    [(0., 0.), (0.25, 0.156), (0.5, 0.5), (0.75, 0.844), (1., 1.)]
        .into_iter()
        .map(|(x, y)| CurveSample {
            x,
            y,
            tx: None,
            ty: None,
        })
        .collect()
}
fn curve(key: &OrderKey) -> Vec<CurveSample> {
    match key.curve_points.value().and_then(Option::as_ref) {
        None => default_curve(),
        Some(points) => points
            .iter()
            .map(|point| CurveSample {
                x: point.x.as_f64().unwrap(),
                y: point.y.as_f64().unwrap(),
                tx: point.tx.value().and_then(Number::as_f64),
                ty: point.ty.value().and_then(Number::as_f64),
            })
            .collect(),
    }
}
/// RAW sampling deliberately ignores active expressions, including self.at recursion.
/// An inherited paint value without its bound native source is explicitly unavailable.
/// The caller retains and, before publication, revalidates the supplied snapshot.
pub fn sample_property_raw(
    snapshot: &ObjectSnapshot,
    target: &PropertyHolderTarget,
    property: &str,
    at: f64,
) -> Result<Vec<f64>, PropertySampleError> {
    if !at.is_finite() {
        return Err(PropertySampleError::InvalidFrame);
    }
    let document = snapshot.document();
    let index = index::SnapshotIndex::of(snapshot);
    let retained = index.retains_mesh_source(target);
    if retained && PropertyHolder::mesh_is_unbound(document, target) {
        return Err(PropertySampleError::Unavailable);
    }
    if !target_exists(snapshot, target) {
        return Err(PropertySampleError::MissingTarget);
    }
    if property == "order" {
        let order = document
            .property_order(target)
            .ok_or(PropertySampleError::Unavailable)?;
        return crate::object_frame_packet::order::numeric_at(order, at)
            .map(|v| vec![v])
            .map_err(|_| PropertySampleError::Unavailable);
    }
    if property == "timeRemap" {
        return Err(PropertySampleError::UnsupportedProperty);
    }
    let empty = PropertyHolder {
        mesh_source: Presence::Missing,
        target: target.clone(),
        controls: Presence::Missing,
        properties: vec![],
    };
    let holder = index.first_holder(document, target).unwrap_or(&empty);
    let metadata = holder
        .metadata_with_retained(document, property, Some(retained))
        .ok_or(PropertySampleError::UnsupportedProperty)?;
    let record = holder
        .properties()
        .iter()
        .find(|record| record.property() == property);
    let keys = record
        .and_then(|record| record.track.value())
        .map(|track| track.keys.as_slice())
        .unwrap_or(&[]);
    if keys.is_empty() {
        return record
            .and_then(|record| record.static_value.value())
            .map(Vec::as_slice)
            .or(metadata.default_value())
            .ok_or(PropertySampleError::Unavailable)
            .and_then(numbers);
    }
    sample_keys(property, keys, at)
}
/// Raw sampling shared by stored text-selector holders; no target or guest evaluation.
impl PropertyRecord {
    pub(crate) fn sample_scalar_raw(
        &self,
        fallback: f64,
        at: f64,
    ) -> Result<f64, PropertySampleError> {
        if !at.is_finite() {
            return Err(PropertySampleError::InvalidFrame);
        }
        let keys = self.track.value().map(|t| t.keys.as_slice()).unwrap_or(&[]);
        if keys.is_empty() {
            return self
                .static_value
                .value()
                .map(|v| numbers(v).map(|v| v[0]))
                .unwrap_or(Ok(fallback));
        }
        sample_keys(&self.property, keys, at).map(|v| v[0])
    }
}
/// Raw value of one scalar key track that is not a property record (the Time Remap an instance carries): no expression, no target.
/// `None` for a track without keys (baseline `timeRemapValue` answers null) or a value that cannot be sampled.
pub(crate) fn sample_scalar_keys_raw(keys: &[OrderKey], at: f64) -> Option<f64> {
    if keys.is_empty() || !at.is_finite() {
        return None;
    }
    sample_keys("timeRemap", keys, at)
        .ok()
        .and_then(|v| v.first().copied())
}
fn sample_keys(
    property: &str,
    keys: &[OrderKey],
    at: f64,
) -> Result<Vec<f64>, PropertySampleError> {
    let first = &keys[0];
    let last = &keys[keys.len() - 1];
    if at <= frame(first) {
        return numbers(&first.v);
    }
    if at >= frame(last) {
        return numbers(&last.v);
    }
    let right = keys.partition_point(|key| frame(key) <= at);
    let a = &keys[right - 1];
    let b = &keys[right];
    if a.hold.value().copied().unwrap_or(false) {
        return numbers(&a.v);
    }
    let eased = evaluate_curve(&curve(a), (at - frame(a)) / (frame(b) - frame(a)));
    let av = numbers(&a.v)?;
    let bv = numbers(&b.v)?;
    let outgoing = handle(&a.h_out);
    let incoming = handle(&b.h_in);
    let result = if property == "position" && (outgoing != [0., 0.] || incoming != [0., 0.]) {
        let inv = 1. - eased;
        (0..2)
            .map(|i| {
                inv * inv * inv * av[i]
                    + 3. * inv * inv * eased * (av[i] + outgoing[i])
                    + 3. * inv * eased * eased * (bv[i] + incoming[i])
                    + eased * eased * eased * bv[i]
            })
            .collect::<Vec<_>>()
    } else {
        av.iter()
            .zip(bv)
            .map(|(a, b)| a + (b - a) * eased)
            .collect::<Vec<_>>()
    };
    if result.iter().any(|value| !value.is_finite()) {
        return Err(PropertySampleError::Unavailable);
    }
    Ok(result)
}

#[path = "object_text_animator_evaluation.rs"]
mod text_animator;

/// Keyed lookups over one immutable revision, built once and shared by every frame evaluated from it. Playback samples
/// each holder target several times per frame; a linear scan of the holders, layers and records per sample made a frame
/// quadratic in the document size. Every lookup answers exactly what the scan it replaces answered, in document order.
pub(crate) mod index {
    use crate::object_document::{ObjectDocument, ObjectRecord, PropertyHolder, PropertyHolderTarget};
    use crate::revision::ObjectSnapshot;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, Weak};

    #[derive(Default)]
    struct LayerSlots {
        holders: Vec<usize>,
        stroke_holders: HashMap<String, Vec<usize>>,
        objects: Vec<usize>,
        /// Stroke ids of the layer's authored-scope records.
        authored: std::collections::HashSet<String>,
        rasters: Vec<usize>,
        /// Whether the layer holds an item of any family, in any scope.
        items: bool,
    }

    type Slots = HashMap<String, HashMap<String, LayerSlots>>;

    #[derive(Default)]
    pub(crate) struct SnapshotIndex {
        layers: HashMap<String, usize>,
        slots: Slots,
        retained_mesh: Vec<bool>,
        /// Layers of the first scene-root context of the composition order, when the document has one.
        scene_order: Option<std::collections::HashSet<String>>,
        motion_targets: Mutex<HashMap<(String, bool, bool), bool>>,
        flags: Mutex<HashMap<(&'static str, crate::object_frame_packet::solo_view::ViewKey), bool>>,
        /// Kept without pins: the entry outlives the content revision it was computed for (undo republishes the same value).
        #[cfg(feature = "evaluation")]
        cut_links: std::sync::OnceLock<Option<crate::revision::PresentedValue>>,
    }

    struct Memo {
        revision: Weak<dyn std::any::Any + Send + Sync>,
        index: Arc<SnapshotIndex>,
    }
    /// The revision handle is weak, so a retired revision is dropped here at the next lookup; holding it also keeps its
    /// allocation from being reused while the entry exists, so a pointer match always names the same immutable value.
    static MEMO: Mutex<Vec<Memo>> = Mutex::new(Vec::new());
    const MEMO_REVISIONS: usize = 4;

    impl SnapshotIndex {
        pub(crate) fn of(snapshot: &ObjectSnapshot) -> Arc<Self> {
            let revision = snapshot.revision_identity();
            if let Ok(mut memo) = MEMO.lock() {
                memo.retain(|m| m.revision.strong_count() > 0);
                if let Some(at) = memo.iter().position(|m| Weak::ptr_eq(&m.revision, &revision)) {
                    // Least recently used order: a hit moves to the front, so the eviction drops the coldest revision.
                    let hit = memo.remove(at);
                    let index = Arc::clone(&hit.index);
                    memo.insert(0, hit);
                    return index;
                }
            }
            let index = Arc::new(Self::build(snapshot.document()));
            if let Ok(mut memo) = MEMO.lock() {
                memo.insert(0, Memo { revision, index: Arc::clone(&index) });
                memo.truncate(MEMO_REVISIONS);
            }
            index
        }

        /// The lookups of a document that no revision holds yet.
        pub(crate) fn build(document: &ObjectDocument) -> Self {
            let mut index = Self::default();
            for (i, layer) in document.layers().iter().enumerate() {
                index.layers.entry(layer.layer_uid().to_owned()).or_insert(i);
            }
            fn slot<'a>(slots: &'a mut Slots, context: &str, layer: &str) -> &'a mut LayerSlots {
                slots.entry(context.to_owned()).or_default().entry(layer.to_owned()).or_default()
            }
            for (i, object) in document.objects().iter().enumerate() {
                let slot = slot(&mut index.slots, &object.target.context_id, &object.target.layer_uid);
                slot.objects.push(i);
                if object.target.frame_scope.kind == crate::object_document::FrameScopeKind::Authored {
                    slot.authored.insert(object.target.stroke_id.clone());
                }
            }
            let holders = document.property_holders().unwrap_or(&[]);
            for (i, holder) in holders.iter().enumerate() {
                let target = holder.target();
                let slot = slot(&mut index.slots, target.context_id(), target.layer_uid());
                match target.stroke_id() {
                    None => slot.holders.push(i),
                    Some(stroke) => slot.stroke_holders.entry(stroke.to_owned()).or_default().push(i),
                }
            }
            if let Some(items) = document.item_records() {
                for target in items.targets() {
                    slot(&mut index.slots, target.context_id(), target.layer_uid()).items = true;
                }
                for (i, entry) in items.raster_entries().iter().enumerate() {
                    slot(&mut index.slots, entry.target.context_id(), entry.target.layer_uid()).rasters.push(i);
                }
            }
            index.scene_order = document.composition_order.value().and_then(|order| {
                let context = order.contexts.iter().find(|c| c.context_id == "scene-root")?;
                Some(context.layers.iter().map(|l| l.layer_uid.clone()).collect())
            });
            index.retained_mesh = holders.iter().map(PropertyHolder::has_retained_mesh_source).collect();
            index
        }

        fn slot(&self, context: &str, layer: &str) -> Option<&LayerSlots> {
            self.slots.get(context)?.get(layer)
        }

        fn holder_indices(&self, target: &PropertyHolderTarget) -> &[usize] {
            let Some(slot) = self.slot(target.context_id(), target.layer_uid()) else {
                return &[];
            };
            match target.stroke_id() {
                None => &slot.holders,
                Some(stroke) => slot.stroke_holders.get(stroke).map_or(&[], Vec::as_slice),
            }
        }

        /// First index of `layer_uid` among the document's layers (`layers().iter().position`).
        pub(crate) fn layer(&self, layer_uid: &str) -> Option<usize> {
            self.layers.get(layer_uid).copied()
        }

        /// Whether the document holds an authored-scope record of `stroke` on that context and layer.
        pub(crate) fn authored_record(&self, context: &str, layer: &str, stroke: &str) -> bool {
            self.slot(context, layer).is_some_and(|slot| slot.authored.contains(stroke))
        }

        /// Whether the first scene-root order context lists `layer_uid` (false without one).
        pub(crate) fn ordered_in_scene(&self, layer_uid: &str) -> bool {
            self.scene_order.as_ref().is_some_and(|layers| layers.contains(layer_uid))
        }

        /// The first holder whose target equals `target` (`iter().find`).
        pub(crate) fn first_holder<'d>(
            &self,
            document: &'d ObjectDocument,
            target: &PropertyHolderTarget,
        ) -> Option<&'d PropertyHolder> {
            let holders = document.property_holders().unwrap_or(&[]);
            self.holder_indices(target).first().map(|&i| &holders[i])
        }

        /// Every holder whose target equals `target`, in document order.
        pub(crate) fn holders<'a>(
            &'a self,
            document: &'a ObjectDocument,
            target: &PropertyHolderTarget,
        ) -> impl Iterator<Item = &'a PropertyHolder> + 'a {
            let holders = document.property_holders().unwrap_or(&[]);
            self.holder_indices(target).iter().map(move |&i| &holders[i])
        }

        /// Whether a holder of `target` retains a mesh source (the scan `retained_mesh_source` starts with).
        pub(crate) fn retains_mesh_source(&self, target: &PropertyHolderTarget) -> bool {
            self.holder_indices(target).iter().any(|&i| self.retained_mesh[i])
        }

        /// Indices of the document's records on that context and layer, in document order.
        pub(crate) fn layer_object_indices(&self, context: &str, layer: &str) -> &[usize] {
            self.slot(context, layer).map_or(&[], |slot| &slot.objects)
        }

        /// The document's records on `target`'s context and layer, in document order.
        pub(crate) fn layer_objects<'a>(
            &'a self,
            document: &'a ObjectDocument,
            target: &PropertyHolderTarget,
        ) -> impl Iterator<Item = &'a ObjectRecord> + 'a {
            let objects = document.objects();
            self.slot(target.context_id(), target.layer_uid())
                .map_or(&[][..], |slot| &slot.objects[..])
                .iter()
                .map(move |&i| &objects[i])
        }

        /// A pure frame-independent answer of this revision, computed once for each Solo view: a Solo hides and shows layers.
        pub(crate) fn flag(&self, key: &'static str, compute: impl FnOnce() -> bool) -> bool {
            let key = (key, crate::object_frame_packet::solo_view::view_key());
            if let Some(known) = self.flags.lock().ok().and_then(|m| m.get(&key).copied()) {
                return known;
            }
            let value = compute();
            if let Ok(mut memo) = self.flags.lock() {
                memo.insert(key, value);
            }
            value
        }

        /// The revision without the parent links it cannot draw (render_vector_eval_links.rs), built at most once: `compute` must
        /// not read the Solo view.
        #[cfg(feature = "evaluation")]
        pub(crate) fn cut_links(
            &self,
            compute: impl FnOnce() -> Option<crate::revision::PresentedValue>,
        ) -> Option<&crate::revision::PresentedValue> {
            self.cut_links.get_or_init(compute).as_ref()
        }

        /// Indices of the document's image entries on that context and layer, in document order.
        pub(crate) fn layer_raster_indices(&self, context: &str, layer: &str) -> &[usize] {
            self.slot(context, layer).map_or(&[], |slot| &slot.rasters)
        }

        /// Whether the document holds an item (image, Text or any other family) on that context and layer.
        pub(crate) fn layer_has_items(&self, context: &str, layer: &str) -> bool {
            self.slot(context, layer).is_some_and(|slot| slot.items)
        }

        /// A pure per-layer answer of this revision, computed once (`ancestor`: the layer judged as a parent).
        pub(crate) fn motion_target(&self, layer_uid: &str, three_d: bool, ancestor: bool, compute: impl FnOnce() -> bool) -> bool {
            let key = (layer_uid.to_owned(), three_d, ancestor);
            if let Some(known) = self.motion_targets.lock().ok().and_then(|m| m.get(&key).copied()) {
                return known;
            }
            let value = compute();
            if let Ok(mut memo) = self.motion_targets.lock() {
                memo.insert(key, value);
            }
            value
        }
    }
}
