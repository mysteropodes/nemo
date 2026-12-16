//! Same-query, snapshot-pinned range projection for the actual native layer-bar consumer.
//! Does not require drawing LayerTiming or invent an exposure for no-timing layers.
use crate::object_codec::object_deserialize;
use crate::evaluation::object_component_kernels::object_context_resolver::ContextSource;
use crate::object_codec::object_frame_edit_range_codec::{RangeError, RangeEvaluator};
use crate::object_snapshot::MAX_MESSAGE_BYTES;
use crate::request_receipts::DispatchErrorCode;
use crate::revision::ObjectSnapshot;
use serde::Deserialize;
use serde_json::{json, Value};
#[derive(Debug)]
struct RangeSelector {
    at_revision: u64,
    document_snapshot_id: String,
    context_id: String,
    layer_uid: String,
    frame: u32,
    view: String,
}
object_deserialize!(RangeSelector {
    at_revision: u64,
    document_snapshot_id: String,
    context_id: String,
    layer_uid: String,
    frame: u32,
    view: String
});
fn range_error(error: RangeError) -> DispatchErrorCode {
    match error {
        RangeError::LayerMissing => DispatchErrorCode::NotFound,
        RangeError::FrameOutOfRange => DispatchErrorCode::InvalidRequest,
        _ => DispatchErrorCode::Unavailable,
    }
}
/// Bytes each of the three optional snap lists may take of the 4 KiB read; a longer list is cut at the last entry that fits.
const SNAP_LIST_BYTES: usize = 1024;
const MAX_MARKER_NAME: usize = 32;
/// The most markers one read prints (the `maxItems` of its schema).
const MAX_MARKERS: usize = 64;
/// The colour layer.marker.add stores on a layer without a label (object_layer_marker_add.rs, the baseline DEFAULT_COLOR).
const DEFAULT_MARKER_COLOR: &str = "#e8b64c";
/// The entries of `list` that still fit `SNAP_LIST_BYTES`, in order; the first entry that does not fit ends the list.
fn within_budget<T>(list: Vec<T>, size: impl Fn(&T) -> usize) -> Vec<T> {
    let mut bytes = 0;
    list.into_iter()
        .take_while(|entry| {
            bytes += size(entry) + 1;
            bytes <= SNAP_LIST_BYTES
        })
        .collect()
}
/// `#rgb`, `#rrggbb` or `#rrggbbaa`: the marker colours the baseline stored (`ld.color` or its default), and nothing else is printed.
fn marker_color(color: &str) -> bool {
    let hex = color.strip_prefix('#').unwrap_or_default();
    matches!(hex.len(), 3 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}
impl ObjectSnapshot {
    pub(crate) fn query_layer_range_json(&self, bytes: &[u8]) -> Result<Value, DispatchErrorCode> {
        use DispatchErrorCode::{InvalidRequest, StaleRevision, Unavailable};
        if bytes.len() > MAX_MESSAGE_BYTES {
            return Err(InvalidRequest);
        }
        let selector: RangeSelector = serde_json::from_slice(bytes).map_err(|_| InvalidRequest)?;
        if selector.view != "range"
            || selector.at_revision > 9_007_199_254_740_991
            || selector.document_snapshot_id.is_empty()
            || selector.context_id.is_empty()
            || selector.layer_uid.is_empty()
        {
            return Err(InvalidRequest);
        }
        if selector.at_revision != self.content_revision()
            || selector.document_snapshot_id != self.snapshot_id()
        {
            return Err(StaleRevision);
        }
        // The scene root or a declared component (#2256): the evaluator reads that context's own layers and records.
        let document = self.document();
        let context = ContextSource::of_document(document)
            .context(&selector.context_id)
            .map_err(|_| Unavailable)?;
        let evaluator =
            RangeEvaluator::for_document(document, &selector.context_id, selector.frame)
                .map_err(range_error)?;
        let raw = evaluator
            .resolve(&selector.layer_uid, false)
            .map_err(range_error)?;
        let bounded = evaluator
            .resolve(&selector.layer_uid, true)
            .map_err(range_error)?;
        if [
            raw.in_point,
            raw.out_point,
            bounded.in_point,
            bounded.out_point,
        ]
        .iter()
        .any(|v| !v.is_finite())
        {
            return Err(Unavailable);
        }
        let layer = context
            .layers()
            .iter()
            .find(|l| l.layer_uid == selector.layer_uid)
            .ok_or(DispatchErrorCode::NotFound)?;
        let range = layer.range.value();
        // Same baseline customization test: explicit zero matters; a naturally shortened out edge also tints.
        let custom = range.is_some_and(|r| {
            r.in_point.value().is_some_and(Option::is_some)
                || r.out_point.value().is_some_and(Option::is_some)
        }) || raw.out_point < f64::from(context.total_frames() - 1);
        let linked = range
            .and_then(|r| r.time_link.value())
            .is_some_and(Option::is_some);
        let mut value = json!({"kind":"layerRange","instanceId":self.instance_id(),"documentId":self.document_id(),
            "atRevision":self.content_revision(),"documentSnapshotId":self.snapshot_id(),
            "contextId":selector.context_id,"layerUid":selector.layer_uid,"frame":selector.frame,
            "range":{"rawInPoint":raw.in_point,"rawOutPoint":raw.out_point,"inPoint":bounded.in_point,
                "outPoint":bounded.out_point,"hasCustomRange":custom,"hasTimeLink":linked}});
        // The snap targets of the baseline `snapMotionFrame`, only when the layer has any (a plain layer keeps the six-field range):
        // the layer's own markers ("Repère calque", frame order) and every frame carrying a key of its effect stack.
        let total = i64::from(context.total_frames());
        // Each marker's stored colour (the baseline `m.color`, the marker's tint) only where a reader could not infer it: the
        // layer.marker.add colour (the layer's label, or DEFAULT_MARKER_COLOR) is left out, since the reader holds the label at this
        // snapshot; another hex colour (a relabel since, an imported colour) is printed; none, or a value that is not a hex colour,
        // prints `null` (the baseline `m.color || DEFAULT_COLOR` draws the default and a script reads null).
        let label = layer
            .color
            .value()
            .filter(|label| !label.is_empty())
            .map_or(DEFAULT_MARKER_COLOR, String::as_str);
        let mut markers: Vec<(i64, Value)> = range
            .and_then(|r| r.markers.value())
            .map(|list| {
                list.iter()
                    .filter(|m| m.frame >= 0 && m.frame < total)
                    .map(|m| {
                        let mut entry = json!({"frame":m.frame});
                        if let Some(name) = m.name.value().filter(|n| !n.is_empty()) {
                            entry["name"] =
                                json!(name.chars().take(MAX_MARKER_NAME).collect::<String>());
                        }
                        match m.color.value().filter(|c| marker_color(c)) {
                            Some(color) if color == label => {}
                            Some(color) => entry["color"] = json!(color),
                            None => entry["color"] = Value::Null,
                        }
                        (m.frame, entry)
                    })
                    .collect()
            })
            .unwrap_or_default();
        markers.sort_by_key(|(frame, _)| *frame);
        let markers = within_budget(
            markers
                .into_iter()
                .take(MAX_MARKERS)
                .map(|(_, entry)| entry)
                .collect(),
            |entry| entry.to_string().len(),
        );
        if !markers.is_empty() {
            value["range"]["markers"] = Value::Array(markers);
        }
        let mut effect_keys: Vec<i64> = layer
            .effects
            .value()
            .into_iter()
            .flatten()
            .filter_map(|effect| effect.keys.value().and_then(Option::as_ref))
            .flat_map(|tracks| {
                tracks
                    .entries()
                    .iter()
                    .filter_map(|(_, track)| track.as_ref())
            })
            .flat_map(|track| track.keys.iter())
            .filter_map(|key| key.frame.as_f64().filter(|f| f.fract() == 0.0))
            .map(|f| f as i64)
            .filter(|f| *f >= 0 && *f < total)
            .collect();
        effect_keys.sort_unstable();
        effect_keys.dedup();
        let effect_keys = within_budget(effect_keys, |frame| frame.to_string().len());
        if !effect_keys.is_empty() {
            value["range"]["effectKeys"] = json!(effect_keys);
        }
        // Every key of the layer's own property holders (the layer and its elements), one entry per key so the caller can leave out the keys it
        // is dragging: the baseline `collectMotionSnapCandidates` over `holder.motion` and `ld.elementMotion`.
        let mut key_frames: Vec<i64> = document
            .property_holders()
            .into_iter()
            .flatten()
            .filter(|h| {
                h.target().context_id() == selector.context_id
                    && h.target().layer_uid() == selector.layer_uid
            })
            .flat_map(|h| h.properties().iter())
            .filter_map(|record| record.track.value())
            .flat_map(|track| track.keys.iter())
            .filter_map(|key| key.frame.as_f64().filter(|f| f.fract() == 0.0))
            .map(|f| f as i64)
            .filter(|f| *f >= 0 && *f < total)
            .collect();
        key_frames.sort_unstable();
        let key_frames = within_budget(key_frames, |frame| frame.to_string().len());
        if !key_frames.is_empty() {
            value["range"]["keyFrames"] = json!(key_frames);
        }
        if serde_json::to_vec(&value).map_err(|_| Unavailable)?.len() > MAX_MESSAGE_BYTES {
            return Err(Unavailable);
        }
        Ok(value)
    }
}
#[cfg(test)]
#[path = "../tests/object_layer_range_snapshot.rs"]
mod tests;
