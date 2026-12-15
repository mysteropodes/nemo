//! Detached tween command planner. No publication, history stack or UI mirror lives here.
use crate::object_document::{
    object_deserialize,
    tween::{TweenOptions, TweenSpan, TweenStore},
    ObjectDocument, Presence, TimingEdit,
};
use crate::request_receipts::DispatchErrorCode;
use crate::tween_kernels::*;
use serde::Deserialize;
#[derive(Debug)]
pub(crate) struct TweenRequest {
    pub(crate) command: String,
    pub(crate) layer_uid: String,
    pub(crate) options: Presence<TweenOptions>,
    pub(crate) starts: Presence<Vec<u32>>,
    pub(crate) selection: Presence<Vec<u32>>,
    pub(crate) span: Presence<TweenSpan>,
    pub(crate) frame: Presence<u32>,
    /// #2358 B-comp-edit-rest: the context whose layer is tweened (absent is the scene root, else a declared component).
    pub(crate) context_id: Presence<String>,
    /// #2358 motion arc: one handle of one pair's arc, written before the scope is regenerated (baseline select-bridge arc drag end).
    pub(crate) arc: Presence<TweenArcEdit>,
}
object_deserialize!(TweenRequest{command:String,layer_uid:String,#[serde(default)] options:Presence<TweenOptions>,
    #[serde(default)] starts:Presence<Vec<u32>>,#[serde(default)] selection:Presence<Vec<u32>>,
    #[serde(default)] span:Presence<TweenSpan>,#[serde(default)] frame:Presence<u32>,#[serde(default)] context_id:Presence<String>,
    #[serde(default)] arc:Presence<TweenArcEdit>});
/// Baseline setArcHandle(fA, fB, matchIdx, which, ...): `offset` is the handle minus its endpoint anchor; null drops that side.
#[derive(Debug)]
pub(crate) struct TweenArcEdit {
    pub(crate) from: u32,
    pub(crate) to: u32,
    pub(crate) match_index: i32,
    pub(crate) which: String,
    pub(crate) offset: Presence<Option<[f64; 2]>>,
}
object_deserialize!(TweenArcEdit{from:u32,to:u32,match_index:i32,which:String,#[serde(default)] offset:Presence<Option<[f64;2]>>});
impl TweenArcEdit {
    pub(crate) fn valid(&self) -> bool {
        self.from < self.to
            && (-4096..=4096).contains(&self.match_index)
            && (self.which == "out" || self.which == "in")
            && !self.offset.missing()
            && self
                .offset
                .value()
                .and_then(Option::as_ref)
                .is_none_or(|p| p.iter().all(|v| v.is_finite() && v.abs() <= 1e9))
    }
}
pub(crate) struct TweenPlan {
    pub(crate) document: ObjectDocument,
    pub(crate) bakes: Vec<BitmapTweenBake>,
}
pub(crate) fn plan_tween(
    document: &ObjectDocument,
    request: &TweenRequest,
    custom: Option<&crate::object_document::ProjectPresetCatalog>,
) -> R<Option<TweenPlan>> {
    let invalid = DispatchErrorCode::InvalidRequest;
    let operation = request.command.as_str();
    if ![
        "object.tween.generate",
        "object.tween.regenerate",
        "object.tween.split",
        "object.tween.reassign",
        "object.tween.arc",
    ]
    .contains(&operation)
        || request.layer_uid.is_empty()
        || request.layer_uid.len() > 255
        || request.options.value().is_some_and(|o| !o.valid())
        || request.span.value().is_some_and(|s| !s.valid())
        || request.starts.value().is_some_and(|s| s.len() > 4096)
        || request.selection.value().is_some_and(|s| s.len() > 4096)
        || (!request.starts.missing() && !request.selection.missing())
        || (operation == "object.tween.split") != !request.frame.missing()
        || (operation == "object.tween.reassign") != !request.span.missing()
        || (operation == "object.tween.arc") != !request.arc.missing()
        || request.arc.value().is_some_and(|a| !a.valid())
    {
        return Err(invalid);
    }
    let index = document
        .layers
        .iter()
        .position(|l| l.layer_uid == request.layer_uid)
        .ok_or(DispatchErrorCode::NotFound)?;
    if document.layer_is_locked(&request.layer_uid) {
        return Err(DispatchErrorCode::Unavailable);
    }
    let timing = document.layers[index]
        .timing
        .value()
        .ok_or(DispatchErrorCode::Unavailable)?;
    let drawn_keys = |doc: &ObjectDocument| -> Vec<u32> {
        doc.layers[index]
            .timing
            .value()
            .unwrap()
            .key_frames()
            .filter(|&f| doc.tween_frame_has_content(&request.layer_uid, f))
            .collect()
    };
    if drawn_keys(document).len() < 2 {
        return Ok(None);
    }
    let mut next = document.clone();
    if let Some(arc) = request.arc.value() {
        if !drawn_keys(document)
            .windows(2)
            .any(|p| p == [arc.from, arc.to])
        {
            return Err(invalid);
        }
        let offset = arc.offset.value().copied().flatten();
        next.set_motion_arc_handle(
            &request.layer_uid,
            arc.from,
            arc.to,
            arc.match_index,
            arc.which == "out",
            offset,
        )
        .map_err(|_| invalid)?;
    }
    let mut store = next.tweens.value().cloned().unwrap_or_default();
    let settings = store.layer_mut(&request.layer_uid);
    if let Some(options) = request.options.value() {
        settings.options = options.clone();
    }
    if let Some(span) = request.span.value() {
        let keys = drawn_keys(document);
        if !keys.windows(2).any(|p| p == [span.from, span.to]) {
            return Err(invalid);
        }
        if let Some(old) = settings
            .spans
            .iter_mut()
            .find(|s| s.from == span.from && s.to == span.to)
        {
            *old = span.clone();
        } else {
            settings.spans.push(span.clone());
        }
    }
    let mut starts = request.starts.value().cloned();
    if let Some(selection) = request.selection.value() {
        if selection.iter().any(|&f| f >= document.total_frames) {
            return Err(invalid);
        }
        if !selection.is_empty() {
            starts = Some(
                selection
                    .iter()
                    .filter_map(|&f| timing.key_frames().take_while(|&k| k <= f).last())
                    .collect(),
            );
        }
    }
    if let Some(span) = request.span.value() {
        starts = Some(vec![span.from]);
    }
    if let Some(&frame) = request.frame.value() {
        if frame >= document.total_frames || timing.exposure(frame).0 != "interpolated" {
            return Err(invalid);
        }
        let keys = drawn_keys(document);
        let Some(previous) = keys.iter().copied().take_while(|&k| k < frame).last() else {
            return Err(invalid);
        };
        let TimingEdit::Changed(promoted) = timing
            .promote_cell(frame, document.total_frames)
            .map_err(|_| invalid)?
        else {
            return Err(invalid);
        };
        next.layers[index].timing = Presence::Present(promoted);
        starts = Some(vec![previous, frame]);
    }
    if starts
        .as_ref()
        .is_some_and(|s| s.iter().any(|&f| f >= document.total_frames))
    {
        return Err(invalid);
    }
    let keys = drawn_keys(&next);
    let options = settings.options.clone();
    let spans = settings.spans.clone();
    limits::require(
        keys.windows(2)
            .filter(|p| starts.as_ref().is_none_or(|s| s.contains(&p[0])))
            .count(),
        limits::SPANS_PER_REQUEST,
    )?;
    let mut bakes = vec![];
    for endpoints in keys.windows(2) {
        let (from, to) = (endpoints[0], endpoints[1]);
        if starts.as_ref().is_some_and(|s| !s.contains(&from)) {
            continue;
        }
        generate_span(
            &mut next,
            &request.layer_uid,
            from,
            to,
            &options,
            spans.iter().find(|s| s.from == from && s.to == to),
            custom,
            &mut bakes,
        )?;
    }
    // Baseline harmonizeAfterEdit (#126): the corrected frame is re-tweened as a key, then stays a soft,
    // manually edited in-between (only when a drawn key still follows it).
    if let Some(&frame) = request.frame.value() {
        if keys.contains(&frame) && keys.iter().any(|&k| k > frame) {
            let soft = next.layers[index]
                .timing
                .value()
                .ok_or(invalid)?
                .soften_key(frame, next.total_frames)
                .map_err(|_| invalid)?;
            next.layers[index].timing = Presence::Present(soft);
        }
    }
    next.tweens = Presence::Present(store);
    crate::revision::ObjectSnapshot::validate_drawing(&next).map_err(|_| invalid)?;
    Ok(Some(TweenPlan {
        document: next,
        bakes,
    }))
}

/// One matched pair of the span around a frame whose arc the Select tool shows (baseline computeArcMatchState / renderArcs):
/// its arc key index, its endpoint stroke ids, both anchors and both handles as the generator reads them.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TweenArcPair {
    pub(crate) match_index: i32,
    pub(crate) a_stroke_id: String,
    pub(crate) b_stroke_id: String,
    pub(crate) a: [f64; 2],
    pub(crate) b: [f64; 2],
    pub(crate) out: [f64; 2],
    #[serde(rename = "in")]
    pub(crate) incoming: [f64; 2],
}
/// The span the baseline arcs follow at `frame` (the first pair of consecutive drawn keys holding it), and the pairs of that span
/// whose endpoint record is one of `selected`, in the order the matcher plans them. None when the frame is in no such span.
pub(crate) fn plan_arc_read(
    document: &ObjectDocument,
    layer_uid: &str,
    frame: u32,
    selected: &[String],
) -> R<Option<(u32, u32, Vec<TweenArcPair>)>> {
    let index = document
        .layers
        .iter()
        .position(|l| l.layer_uid == layer_uid)
        .ok_or(DispatchErrorCode::NotFound)?;
    let timing = document.layers[index]
        .timing
        .value()
        .ok_or(DispatchErrorCode::Unavailable)?;
    let keys: Vec<u32> = timing
        .key_frames()
        .filter(|&f| document.tween_frame_has_content(layer_uid, f))
        .collect();
    let Some((from, to)) = keys
        .windows(2)
        .find(|p| p[0] <= frame && frame <= p[1])
        .map(|p| (p[0], p[1]))
    else {
        return Ok(None);
    };
    let settings = document
        .tweens
        .value()
        .and_then(|t| t.layer(layer_uid))
        .and_then(|l| l.spans.iter().find(|s| s.from == from && s.to == to));
    let matched = span_match(document, layer_uid, from, to, settings)?;
    let mut pairs = vec![];
    for spec in &matched.specs {
        let (a_id, b_id) = (&spec.a_data.target.stroke_id, &spec.b_data.target.stroke_id);
        if !selected.iter().any(|id| id == a_id || id == b_id) {
            continue;
        }
        let (Some(a), Some(b)) = (arc_anchor(&spec.a_data), arc_anchor(&spec.b_data)) else {
            continue;
        };
        let handles = document
            .tween_motion_arc_handles(layer_uid, from, to, spec.mi, a, b)
            .map_err(|_| DispatchErrorCode::InvalidRequest)?;
        pairs.push(TweenArcPair {
            match_index: spec.mi,
            a_stroke_id: a_id.clone(),
            b_stroke_id: b_id.clone(),
            a,
            b,
            out: handles.out,
            incoming: handles.incoming,
        });
    }
    Ok(Some((from, to, pairs)))
}
