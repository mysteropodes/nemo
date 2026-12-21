//! Layer marker add (#2354): `addLayerMarker` of `src/js/markers.js` (origin/main) as one sealed lifecycle edit over the
//! layer's own stored range record (`range.markers`, the baseline `ld.markers`), the write behind the script row
//! `Layer.addMarker(frame, name)` (`src/js/nemo-script.js`).
//!
//! Baseline: the frame is clamped into the timeline (`Math.max(0, Math.min(totalFrames - 1, frame))`); a marker already on
//! that frame wins and nothing changes (one marker per frame, like AE); otherwise `{frame, name: name || '', color:
//! ld.color || DEFAULT_COLOR}` is pushed and the list is stably sorted by frame. Markers are a label edit: the baseline never
//! checked a lock or a parent. The kernel owns no history or id state; storage admission (marker count, text bytes) is the
//! codec's, run by the seal.
//!
//! Layer marker edit: the baseline marker strip (`src/js/markers.js` buildEl, origin/main) renames a layer marker
//! (double-click or "Renommer le repère…": `m.name = v`, order kept), retimes it (drag: `m.frame = nf` clamped into the
//! timeline, any frame, then the list is stably sorted on release) and removes it ("Supprimer le repère": `list.splice`).
//! `object.layer.marker.edit` is one of those as one sealed lifecycle edit. The marker is addressed by its frame and its
//! `occurrence` among the stored markers on that frame (0 by default): the range read lists the stored markers stably sorted
//! by frame, so that pair names exactly one stored marker even where a drag stacked two on one frame.
//!
//! Both operations take an optional `contextId`: inside an entered component (the baseline `enterSymbol` swaps
//! `state.layers` for the component's layers) the same kernels run on the component's own layers through `plan_in`.
use crate::commands::object_fill_owner::layer_lifecycle::context_plan::plan_in;
use crate::commands::object_fill_owner::layer_lifecycle::{
    parse, LayerLifecycleKind, PreparedLayerLifecycle,
};
use crate::commands::object_fill_owner::object_context_projection::context_of;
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
const EDIT_COMMAND: &str = "object.layer.marker.edit";
/// `DEFAULT_COLOR` of `src/js/markers.js`: the colour of a marker on a layer without a colour label.
pub(crate) const DEFAULT_MARKER_COLOR: &str = "#e8b64c";

#[derive(Debug)]
struct MarkerPayload {
    command: String,
    layer_uid: String,
    frame: u32,
    name: Option<String>,
    /// The declared component the marker is added inside; absent is the scene root.
    context_id: Presence<String>,
}
object_deserialize!(MarkerPayload {
    command: String,
    layer_uid: String,
    frame: u32,
    name: Option<String>,
    #[serde(default)] context_id: Presence<String>
});

#[derive(Debug)]
struct MarkerEditPayload {
    command: String,
    layer_uid: String,
    frame: u32,
    occurrence: Option<u32>,
    /// `"update"` (with `newFrame` and/or `name`) or `"remove"` (with neither).
    edit: String,
    new_frame: Option<u32>,
    name: Option<String>,
    context_id: Presence<String>,
}
object_deserialize!(MarkerEditPayload {
    command: String,
    layer_uid: String,
    frame: u32,
    occurrence: Option<u32>,
    edit: String,
    new_frame: Option<u32>,
    name: Option<String>,
    #[serde(default)] context_id: Presence<String>
});

/// One layer marker edit: the baseline rename, drag (retime) or remove.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MarkerEdit {
    Update {
        new_frame: Option<u32>,
        name: Option<String>,
    },
    Remove,
}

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

/// The candidate document with one marker of `layer_uid` (the `occurrence`-th stored marker on `frame`) renamed, retimed or
/// removed. A retime is clamped into the timeline like the baseline drag and may land on a frame that already has a marker
/// (the baseline drag never checked); the list is then stably sorted. An update that changes nothing is the unchanged plan.
pub(crate) fn plan_marker_edit(
    document: &ObjectDocument,
    layer_uid: &str,
    frame: u32,
    occurrence: u32,
    edit: &MarkerEdit,
) -> Result<LifecyclePlan, LifecycleError> {
    let at = index_of(document, layer_uid)?;
    let layer = &document.layers[at];
    let mut markers = layer
        .range
        .value()
        .and_then(|range| range.markers.value())
        .cloned()
        .unwrap_or_default();
    let found = markers
        .iter()
        .enumerate()
        .filter(|(_, marker)| marker.frame == i64::from(frame))
        .nth(occurrence as usize)
        .map(|(index, _)| index)
        .ok_or_else(|| LifecycleError::UnknownMarker {
            layer_uid: layer_uid.to_owned(),
            frame,
        })?;
    match edit {
        MarkerEdit::Remove => {
            markers.remove(found);
        }
        MarkerEdit::Update { new_frame, name } => {
            let before = markers.clone();
            if let Some(name) = name {
                markers[found].name = Presence::Present(name.clone());
            }
            if let Some(to) = new_frame {
                let last = document.total_frames().saturating_sub(1);
                markers[found].frame = i64::from((*to).min(last));
                // The baseline drag's `sortMarkers` on release: stable, equal frames keep their order.
                markers.sort_by_key(|marker| marker.frame);
            }
            if markers == before {
                return Ok(LifecyclePlan::unchanged(document, None));
            }
        }
    }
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
        let context = context_of(&payload.context_id)?.to_owned();
        let origin = self.current_snapshot();
        let plan = plan_in(&origin, &context, |view| {
            plan_marker_add(
                view,
                &payload.layer_uid,
                payload.frame,
                payload.name.as_deref().unwrap_or(""),
            )
        })?;
        PreparedLayerLifecycle::seal(origin, LayerLifecycleKind::Marker, plan)
    }
    pub(crate) fn prepare_layer_marker_edit_json(
        &self,
        bytes: &[u8],
    ) -> Result<PreparedLayerLifecycle, DispatchErrorCode> {
        let payload: MarkerEditPayload = parse(bytes)?;
        if payload.command != EDIT_COMMAND || payload.layer_uid.is_empty() {
            return Err(DispatchErrorCode::InvalidRequest);
        }
        let edit = match (payload.edit.as_str(), payload.new_frame, payload.name) {
            ("remove", None, None) => MarkerEdit::Remove,
            ("update", new_frame, name) if new_frame.is_some() || name.is_some() => {
                MarkerEdit::Update { new_frame, name }
            }
            _ => return Err(DispatchErrorCode::InvalidRequest),
        };
        let context = context_of(&payload.context_id)?.to_owned();
        let origin = self.current_snapshot();
        let plan = plan_in(&origin, &context, |view| {
            plan_marker_edit(
                view,
                &payload.layer_uid,
                payload.frame,
                payload.occurrence.unwrap_or(0),
                &edit,
            )
        })?;
        PreparedLayerLifecycle::seal(origin, LayerLifecycleKind::Marker, plan)
    }
}
