//! Layer marker add (#2354): `addLayerMarker` of `src/js/markers.js` (origin/main) as one sealed lifecycle edit over the
//! layer's own stored range record (`range.markers`, the baseline `ld.markers`), the write behind the script row
//! `Layer.addMarker(frame, name)` (`src/js/nemo-script.js`).
//!
//! Baseline: the frame is clamped into the timeline (`Math.max(0, Math.min(totalFrames - 1, frame))`); a marker already on
//! that frame wins and nothing changes (one marker per frame, like AE); otherwise `{frame, name: name || '', color:
//! ld.color || DEFAULT_COLOR}` is pushed and the list is stably sorted by frame. Markers are a label edit: the baseline never
//! checked a lock or a parent. The kernel owns no history or id state; storage admission (marker count, text bytes) is the
//! codec's, run by the seal.
use crate::commands::object_fill_owner::layer_lifecycle::{
    parse, LayerLifecycleKind, PreparedLayerLifecycle,
};
use crate::commands::ObjectFillOwner;
use crate::object_document::object_group_kernels::object_layer_lifecycle_plan::{
    index_of, LifecycleError, LifecyclePlan,
};
use crate::object_document::{
    object_deserialize, LayerRange, MarkerRecord, ObjectDocument, Presence,
};
use crate::request_receipts::DispatchErrorCode;
use serde::Deserialize;

const COMMAND: &str = "object.layer.marker.add";
/// `DEFAULT_COLOR` of `src/js/markers.js`: the colour of a marker on a layer without a colour label.
pub(crate) const DEFAULT_MARKER_COLOR: &str = "#e8b64c";

#[derive(Debug)]
struct MarkerPayload {
    command: String,
    layer_uid: String,
    frame: u32,
    name: Option<String>,
}
object_deserialize!(MarkerPayload {
    command: String,
    layer_uid: String,
    frame: u32,
    name: Option<String>
});

/// The candidate document with one marker added to `layer_uid` at `frame` (clamped into the timeline), or the unchanged plan
/// when a marker already sits on that frame.
pub(crate) fn plan_marker_add(
    document: &ObjectDocument,
    layer_uid: &str,
    frame: u32,
    name: &str,
) -> Result<LifecyclePlan, LifecycleError> {
    let at = index_of(document, layer_uid)?;
    let frame = i64::from(frame.min(document.total_frames().saturating_sub(1)));
    let layer = &document.layers[at];
    let stored = layer
        .range
        .value()
        .and_then(|range| range.markers.value())
        .cloned()
        .unwrap_or_default();
    if stored.iter().any(|marker| marker.frame == frame) {
        return Ok(LifecyclePlan::unchanged(document, None));
    }
    let color = layer
        .color
        .value()
        .filter(|label| !label.is_empty())
        .map_or(DEFAULT_MARKER_COLOR, String::as_str);
    let mut markers = stored;
    markers.push(MarkerRecord {
        frame,
        name: Presence::Present(name.to_owned()),
        color: Presence::Present(color.to_owned()),
    });
    // The baseline's `list.sort((a, b) => a.frame - b.frame)`: stable, equal frames keep their order.
    markers.sort_by_key(|marker| marker.frame);
    let mut candidate = document.clone();
    let range = candidate.layers[at]
        .range
        .value()
        .cloned()
        .unwrap_or_else(LayerRange::default);
    candidate.layers[at].range = Presence::Present(LayerRange {
        markers: Presence::Present(markers),
        ..range
    });
    Ok(LifecyclePlan {
        document: candidate,
        changed: true,
        selection: None,
        removed: Vec::new(),
        touched: vec![layer_uid.to_owned()],
        spared: None,
        created: None,
    })
}

impl ObjectFillOwner {
    pub(crate) fn prepare_layer_marker_add_json(
        &self,
        bytes: &[u8],
    ) -> Result<PreparedLayerLifecycle, DispatchErrorCode> {
        let payload: MarkerPayload = parse(bytes)?;
        if payload.command != COMMAND || payload.layer_uid.is_empty() {
            return Err(DispatchErrorCode::InvalidRequest);
        }
        let origin = self.current_snapshot();
        let plan = plan_marker_add(
            origin.document(),
            &payload.layer_uid,
            payload.frame,
            payload.name.as_deref().unwrap_or(""),
        );
        PreparedLayerLifecycle::seal(origin, LayerLifecycleKind::Marker, plan)
    }
}
