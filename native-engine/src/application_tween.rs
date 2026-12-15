//! Retained tween ports and application error translation.
use crate::application::{DispatchErrorCode, ExportJobErrorKind, ResourceResolutionErrorKind};
#[path = "tween_ghost_query.rs"]
mod ghost;
pub use ghost::{
    TweenGhostFrame, TweenGhostKind, TweenGhostPath, TweenGhostRead, TweenGhostVisual,
};
// #2358 GHOST-UNDER: the retained ghost query as the viewport's onion underlay source.
#[path = "tween_ghost_underlay.rs"]
mod ghost_underlay;
pub use ghost_underlay::{prepare_ghost_underlay, release_ghost_caches};
#[cfg(test)]
pub(crate) use ghost_underlay::prepared_frames;

pub(super) fn resolution_code(kind: ResourceResolutionErrorKind) -> DispatchErrorCode {
    match kind {
        ResourceResolutionErrorKind::InvalidRequest => DispatchErrorCode::InvalidRequest,
        ResourceResolutionErrorKind::Unavailable => DispatchErrorCode::Unavailable,
        ResourceResolutionErrorKind::NotFound => DispatchErrorCode::NotFound,
        ResourceResolutionErrorKind::Internal => DispatchErrorCode::Internal,
    }
}

pub(super) fn export_error_code(kind: ExportJobErrorKind) -> DispatchErrorCode {
    match kind {
        ExportJobErrorKind::InvalidRequest | ExportJobErrorKind::ChangedRequestId => {
            DispatchErrorCode::InvalidRequest
        }
        ExportJobErrorKind::Busy => DispatchErrorCode::BusyConflict,
        ExportJobErrorKind::NotFound => DispatchErrorCode::NotFound,
        ExportJobErrorKind::WrongDocument => DispatchErrorCode::WrongDocument,
        ExportJobErrorKind::Released => DispatchErrorCode::Unavailable,
    }
}

/// #2358 motion arcs: `query.document.object.tween.arcs`, the matched pairs of the span around `frame` whose endpoint is one of
/// the selected `strokeIds` (baseline computeArcMatchState), with both anchors and handles, paged four pairs at a time.
/// The pairing is the generator's own (`plan_arc_read` over the tween kernels), never a second matcher.
pub const TWEEN_ARCS_READ: &str = "query.document.object.tween.arcs";
const ARC_PAGE: usize = 4;
impl crate::revision::ObjectSnapshot {
    pub fn dispatch_tween_arcs(
        &self,
        request: crate::request_receipts::OpacityRequest,
    ) -> Result<crate::request_receipts::ResponseEnvelope, DispatchErrorCode> {
        let document = self.document();
        let (at, snapshot) = (self.content_revision(), self.snapshot_id().to_owned());
        self.dispatch_pinned_read_with(request, &|view| {
            let invalid = DispatchErrorCode::InvalidRequest;
            let keys = ["contextId", "layerUid", "frame", "strokeIds", "cursor"];
            if view.len() != keys.len() || keys.iter().any(|k| !view.contains_key(*k)) {
                return Err(invalid);
            }
            if view["contextId"] != "scene-root" {
                return Err(DispatchErrorCode::Unavailable);
            }
            let layer = view["layerUid"].as_str().filter(|s| !s.is_empty() && s.len() <= 255).ok_or(invalid)?;
            let frame = view["frame"].as_u64().and_then(|f| u32::try_from(f).ok()).ok_or(invalid)?;
            let cursor = view["cursor"].as_u64().filter(|&c| c <= 4096).ok_or(invalid)? as usize;
            let ids = view["strokeIds"].as_array().filter(|a| a.len() <= 128).ok_or(invalid)?;
            let ids: Vec<String> = ids
                .iter()
                .map(|v| v.as_str().filter(|s| !s.is_empty() && s.len() <= 255).map(str::to_owned).ok_or(invalid))
                .collect::<Result<_, _>>()?;
            if frame >= document.total_frames {
                return Err(invalid);
            }
            let Some((from, to, pairs)) = crate::tween_kernels::plan_arc_read(document, layer, frame, &ids)? else {
                return Ok(serde_json::json!({"atRevision":at,"documentSnapshotId":snapshot,"from":null,"to":null,"total":0,"items":[],"nextCursor":null}));
            };
            if cursor > pairs.len() {
                return Err(invalid);
            }
            let end = (cursor + ARC_PAGE).min(pairs.len());
            Ok(serde_json::json!({"atRevision":at,"documentSnapshotId":snapshot,"from":from,"to":to,"total":pairs.len(),"items":&pairs[cursor..end],
                "nextCursor":if end < pairs.len() { serde_json::json!(end) } else { serde_json::Value::Null }}))
        })
    }
}
