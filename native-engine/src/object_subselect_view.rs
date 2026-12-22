//! Bounded source-selection read. Only the retained paint plan can create its geometry mapping.
use crate::object_codec::subselect::record::{Outline, Preview};
use crate::object_codec::{object_deserialize, ObjectTarget, Presence};
use crate::object_snapshot::{ObjectSnapshot, ReadAdmission, MAX_MESSAGE_BYTES};
use crate::request_receipts::{
    DispatchErrorCode, OpacityRequest, ResponseEnvelope, APPLICATION_API_VERSION,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::{Arc, Mutex};
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SubselectReadItem {
    pub(crate) stable_target: ObjectTarget,
    pub(crate) closed: bool,
    pub(crate) count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) paint_count: Option<usize>,
    pub(crate) matrix: [f64; 6],
    /// Hit-test listing only (#2362): control-point bounds of the painted geometry, in record space.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) bounds: Option<[f64; 4]>,
    /// Hit-test listing only: plain | ribbon | fill (a ribbon's linked fill) | shape | brush.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) role: Option<&'static str>,
    /// Hit-test listing only: the record carries any fill paint (solid or gradient), so an interior click hits it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) filled: Option<bool>,
    /// Hit-test listing only (#2372): the authored stroke width in record space (0 for an unstroked record, absent for an image or
    /// text block); Select pads its reach and hit test with half of it scaled by the item matrix, as the baseline hit the real width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) stroke_width: Option<f64>,
    /// Hit-test listing only (#2372): the record's stored `boxAngle` in degrees (the rotation of the frame its selection box sits in,
    /// baseline `serP`); absent when it is 0 or the record has none. Select draws its oriented box from it after a frame change,
    /// an undo or a reload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) box_angle: Option<f64>,
    /// Hit-test listing only (#2372): the Select rotate/scale pivot stored on the record (baseline `serP` `xformAnchorKey` / `xformAnchorCustom`): one of the
    /// nine preset points of the selection box, or a custom world point `[x, y]` that wins over the preset. Absent when the artist never moved it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) xform_anchor_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) xform_anchor_custom: Option<[f64; 2]>,
    /// Hit-test listing only: a linked fill's ribbon (same cell, same linkedFillId); Select resolves a fill to it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) owner: Option<String>,
    /// Hit-test listing only (#2372): a texture brush's `anchor`, one of its stamped `copy` dabs, or a `bitmap` brush's
    /// anchor or companion image. Select moves an anchor with its copies, selects a copy as its anchor and refuses a bitmap.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) brush: Option<&'static str>,
    /// Hit-test listing only: the brush group an anchor, its copies and a bitmap brush's companion share.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) group: Option<String>,
    /// Hit-test listing only (#2372): the style a panel shows for the record (fill, stroke, width, opacity), each member absent when the
    /// record has none; an image lists its opacity and a text block its colour and the colour's alpha.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) style: Option<serde_json::Value>,
    /// Hit-test listing only (#2372): a dynamic rectangle, ellipse or star's declared intent (`kind` and the members its kind owns, never the
    /// generator `box`), the very body `object.parametric.set` takes back. Absent for a record without a `paramShape`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) param_shape: Option<serde_json::Value>,
    /// Hit-test listing only (#2376): the vector groups the record sits in, outermost first (innermost four at most): each `{id, name?}`,
    /// the name absent for a group never renamed. Absent for a loose record. The Elements panel builds its group tree from it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) group_path: Option<Vec<serde_json::Value>>,
    /// Hit-test listing only (#2372): the element's custom name (baseline `ld.shapeNames`), absent when it was never
    /// renamed. The Elements panel shows it in place of the automatic "Shape N" label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) shape_name: Option<String>,
    /// Legacy dense point offsets, only when source+offsets exactly represents
    /// the evaluated contour (same count, closure, handles). Frame-aware readers
    /// ignore these and consume the evaluated geometry page without a second offset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) vertex_offsets: Option<Vec<[f64; 2]>>,
    /// The points of the item, sent only by an `outlines` page: what the per-item geometry read answers. Absent for an image or a text block.
    #[serde(skip)]
    pub(crate) outline: Option<Arc<Outline>>,
}
impl SubselectReadItem {
    /// The item in an `outlines` page. One without points names itself alone, and the per-item read tells why.
    fn outlined(&self) -> serde_json::Value {
        let mut item = json!({"stableTarget": self.stable_target, "closed": self.closed});
        if let Some(outline) = &self.outline {
            item["outline"] = json!(outline.rows);
            if let Some(types) = &outline.point_types {
                item["pointTypes"] = json!(types);
            }
            if let Some(paint) = &outline.paint {
                item["paint"] = json!(paint);
            }
        }
        item
    }
}
#[derive(Debug, Clone)]
pub struct SubselectReadProjection {
    instance: String,
    document: String,
    revision: u64,
    snapshot: String,
    frame: u32,
    layer: String,
    work: String,
    generation: u64,
    /// Shared: every page of one listing slices the same items.
    items: Arc<Vec<SubselectReadItem>>,
    preview: Option<Preview>,
    hit_test: bool,
    /// Hit-test listing only: the affine the layer's Motion and parent chain apply to its records (`layerMatrix`).
    layer_pose: Option<[f64; 6]>,
}
impl SubselectReadProjection {
    pub(crate) fn new(
        snapshot: &ObjectSnapshot,
        frame: u32,
        layer: &str,
        items: Vec<SubselectReadItem>,
        preview: Option<Preview>,
    ) -> Self {
        Self {
            instance: snapshot.instance_id().into(),
            document: snapshot.document_id().into(),
            revision: snapshot.content_revision(),
            snapshot: snapshot.snapshot_id().into(),
            frame,
            layer: layer.into(),
            work: String::new(),
            generation: 0,
            items: Arc::new(items),
            preview,
            hit_test: false,
            layer_pose: None,
        }
    }
    /// The layer's own pose at the frame, listed beside a hit-test listing so a pointer can be mapped into record space.
    pub(crate) fn with_layer_pose(mut self, pose: Option<[f64; 6]>) -> Self {
        self.layer_pose = pose;
        self
    }
    /// Whether both read the very same built listing.
    #[cfg(test)]
    pub(crate) fn shares_items_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.items, &other.items)
    }
    /// A hit-test listing (every painted record, with bounds and role) instead of the editable selection.
    pub(crate) fn with_hit_test(mut self, hit_test: bool) -> Self {
        self.hit_test = hit_test;
        self
    }
    pub fn with_presentation(
        mut self,
        work: String,
        generation: u64,
    ) -> Result<Self, DispatchErrorCode> {
        if !crate::object_snapshot::envelope_identifier(&work)
            || !(1..=9_007_199_254_740_991).contains(&generation)
        {
            return Err(DispatchErrorCode::Unavailable);
        }
        self.work = work;
        self.generation = generation;
        Ok(self)
    }
}
/// A page of the first form: eight items at most, in the byte limit of every other read.
const SHORT_PAGE: usize = 8;
/// A listing read in bulk (more items asked for, or their outlines): a client reads a layer of thousands of strokes in a few pages.
const LONG_PAGE: usize = 512;
const LONG_PAGE_BYTES: usize = 524_288;

/// Listings one paint plan keeps: the layers read last, in either form.
const KEPT_LISTINGS: usize = 4;

/// The finished selection listings of one paint plan, oldest first. A client pages a listing, so without
/// this each page would build the whole layer again. A plan describes one revision and one frame; a clone starts empty.
#[derive(Debug, Default)]
pub(crate) struct Listings(Mutex<Vec<Listing>>);
#[derive(Debug)]
pub(crate) struct Listing {
    pub(crate) layer_uid: String,
    pub(crate) preview: Option<serde_json::Value>,
    pub(crate) hit_test: bool,
    pub(crate) projection: SubselectReadProjection,
}
impl Clone for Listings {
    fn clone(&self) -> Self {
        Self::default()
    }
}
impl Listings {
    pub(crate) fn find(&self, layer_uid: &str, preview: Option<&serde_json::Value>, hit_test: bool) -> Option<SubselectReadProjection> {
        let kept = self.0.lock().ok()?;
        kept.iter()
            .find(|l| l.layer_uid == layer_uid && l.preview.as_ref() == preview && l.hit_test == hit_test)
            .map(|l| l.projection.clone())
    }
    pub(crate) fn keep(&self, listing: Listing) {
        let Ok(mut kept) = self.0.lock() else { return };
        // A vertex drag sends a new preview at every move: only the last one is worth keeping.
        if listing.preview.is_some() {
            kept.retain(|l| l.preview.is_none());
        }
        if kept.len() >= KEPT_LISTINGS {
            kept.remove(0);
        }
        kept.push(listing);
    }
}
struct Payload {
    at_revision: u64,
    document_snapshot_id: String,
    view: View,
}
object_deserialize!(Payload {
    at_revision: u64,
    document_snapshot_id: String,
    view: View
});
struct View {
    kind: String,
    context_id: String,
    layer_uid: String,
    frame: u32,
    work_id: String,
    view_generation: u64,
    cursor: usize,
    limit: usize,
    preview: Presence<Preview>,
    hit_test: Presence<bool>,
    outlines: Presence<bool>,
}
object_deserialize!(View {
    kind: String,
    context_id: String,
    layer_uid: String,
    frame: u32,
    work_id: String,
    view_generation: u64,
    cursor: usize,
    limit: usize,
    #[serde(default)] preview: Presence<Preview>,
    #[serde(default)] hit_test: Presence<bool>,
    #[serde(default)] outlines: Presence<bool>
});
/// #2256: the scene root or the id of a component context. Only the host knows which context is presented (it compares the id with the
/// presented witness's), so this bounds the shape: a context is an id and never text.
fn bounded_context(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id.chars().all(|c| c.is_ascii_alphanumeric() || "._:/-".contains(c))
}
impl ObjectSnapshot {
    pub fn dispatch_with_subselect_view(
        &self,
        request: OpacityRequest,
        projection: Result<&SubselectReadProjection, &str>,
    ) -> Result<ResponseEnvelope, DispatchErrorCode> {
        if let ReadAdmission::Refused(response) = self.read_admission(&request)? {
            return Ok(response);
        }
        let refused = |code, msg| Ok(self.read_failure(&request, code, msg));
        if request.operation != "query.document.object" {
            return refused(
                DispatchErrorCode::Unavailable,
                "Subselect read operation is unavailable",
            );
        }
        let Ok(p) = serde_json::from_value::<Payload>(request.payload.clone()) else {
            return refused(DispatchErrorCode::InvalidRequest, "Invalid subselect view");
        };
        let v = p.view;
        let hit_test = v.hit_test.value() == Some(&true);
        let outlines = v.outlines.value() == Some(&true);
        let long = outlines || v.limit > SHORT_PAGE;
        if v.kind != "subselect"
            || (!v.hit_test.missing() && (!hit_test || !v.preview.missing()))
            || (!v.outlines.missing() && !outlines)
            || (long && !v.preview.missing())
            || !bounded_context(&v.context_id)
            || v.limit == 0
            || v.limit > LONG_PAGE
            || v.cursor > 16384
        {
            return refused(
                DispatchErrorCode::InvalidRequest,
                "Invalid subselect view selector",
            );
        }
        if p.at_revision != self.content_revision() || p.document_snapshot_id != self.snapshot_id()
        {
            return refused(
                DispatchErrorCode::StaleRevision,
                "Subselect view origin changed",
            );
        }
        let projection = match projection {
            Ok(v) => v,
            Err(reason) => return refused(DispatchErrorCode::Unavailable, reason),
        };
        if projection.instance != self.instance_id()
            || projection.document != self.document_id()
            || projection.revision != p.at_revision
            || projection.snapshot != p.document_snapshot_id
            || projection.frame != v.frame
            || projection.layer != v.layer_uid
            || projection.work != v.work_id
            || projection.generation != v.view_generation
            || projection.work.is_empty()
            || projection.preview.as_ref() != v.preview.value()
            || projection.hit_test != hit_test
        {
            return refused(
                DispatchErrorCode::StaleRevision,
                "Subselect presentation changed",
            );
        }
        if v.cursor > projection.items.len() {
            return refused(
                DispatchErrorCode::InvalidRequest,
                "Subselect cursor is outside the selection",
            );
        }
        // A page holds at most `limit` items and, beyond that, as many as the byte limit allows: full-precision matrices, bounds and
        // long (UUID) ids shorten the page (the cursor then advances by the items actually sent) rather than making the whole
        // selection view unavailable.
        let limit = if long { LONG_PAGE_BYTES } else { MAX_MESSAGE_BYTES };
        let total = projection.items.len();
        let answer = |items: Vec<serde_json::Value>| {
            let end = v.cursor + items.len();
            let mut result = json!({"kind":"subselect","atRevision":p.at_revision,"documentSnapshotId":p.document_snapshot_id,"contextId":v.context_id,"layerUid":v.layer_uid,"frame":v.frame,"workId":v.work_id,"viewGeneration":v.view_generation,"cursor":v.cursor,"total":total,"nextCursor":(end<total).then_some(end),"preview":projection.preview.is_some(),"items":items});
            if hit_test {
                result["hitTest"] = json!(true);
                if let Some(pose) = projection.layer_pose {
                    result["layerMatrix"] = json!(pose);
                }
            }
            if outlines {
                result["outlines"] = json!(true);
            }
            ResponseEnvelope {
                api_version: APPLICATION_API_VERSION,
                request_id: request.request_id.clone(),
                instance_id: self.instance_id().into(),
                document_id: self.document_id().into(),
                content_revision: self.content_revision(),
                ok: true,
                error: None,
                result: Some(result),
            }
        };
        // The answer without items, its next cursor at its longest, and one comma per item: what is left is for the items.
        let mut size = serde_json::to_vec(&answer(Vec::new())).map_err(|_| DispatchErrorCode::Internal)?.len() + total.to_string().len();
        let mut items = Vec::new();
        for item in &projection.items[v.cursor..(v.cursor + v.limit).min(total)] {
            let value = if outlines { item.outlined() } else { json!(item) };
            size += serde_json::to_vec(&value).map_err(|_| DispatchErrorCode::Internal)?.len() + 1;
            if size > limit {
                break;
            }
            items.push(value);
        }
        if items.is_empty() && v.cursor < total {
            // One item alone is over the limit: nothing smaller can be sent, so this one stays unavailable.
            return refused(
                DispatchErrorCode::Unavailable,
                "Subselect view exceeds the response byte limit",
            );
        }
        Ok(answer(items))
    }
}
