//! `object.vector.batch` (#2361, #2362): an ordered list of creates, replaces and deletes on the scene-root layers (one or, since #2372, several: a
//! Select spanning layers is one step; every step is guarded by ITS layer's lock and path effects, a refusal refuses all), applied
//! through the single-command kernels to the document as it grows, as one candidate, one revision and one undo entry. It
//! carries the Labs edits that the baseline makes inside one undo step: the knife's cut pieces, sculpt's rewritten
//! strokes, pose stamps and multiframe copies. Ids are allocated from the origin revision, as single creates are, and
//! fill traces regenerate after each step exactly as after the single command. A refused step refuses the batch. A `copy`
//! step creates an earlier create's record again on another frame, so a multiframe stamp does not resend the stroke. A
//! `reshape` gives an existing plain stroke new geometry and a `clone` creates a new stroke from one with new geometry:
//! style stays with the native record, so a client that only reads presented geometry (the Labs knife) can cut. A
//! `reshape` with a `center` instead rebuilds a pressure ribbon on a new centreline (sculpt) and re-syncs its linked fill. A `restyle`
//! (#2372) names a record or stored item and only the style members to change (fill, stroke, width, opacity), so one panel edit over a
//! mixed selection is one entry.
use crate::commands::object_fill_owner::vector_edit::create_ops::{copy_key as keyframe_copy, create_in, trim_records, Placement, Trim};
use crate::commands::object_fill_owner::vector_edit::{replace_at, Edit, VectorEditKind};
use crate::commands::object_fill_owner::object_frame_edit_document::DocumentEdit;
use crate::commands::object_fill_owner::vector_edit::cells;
use crate::commands::ObjectFillOwner;
use crate::object_document::object_group_kernels::object_boolean_ops::stack::Scope;
use crate::object_document::object_group_kernels::object_fill_trace_ops::regenerate::regenerate;
use crate::object_document::{object_deserialize, CenterSegment, ObjectDocument, ObjectGeometry, ObjectRecord, ObjectTarget, Presence};
use crate::object_snapshot::ObjectSnapshot;
pub(super) use style::dabs::Cells;
use ribbon::{shifted_copy, with_geometry};
use style::dabs::step;
use crate::request_receipts::frame_clipboard_transport::MAX_SELECTION;
use crate::request_receipts::DispatchErrorCode;
use serde::Deserialize;
use std::collections::HashSet;
#[path = "object_vector_batch_ribbon.rs"]
mod ribbon;
#[path = "object_vector_batch_items.rs"]
mod items;
#[path = "object_vector_batch_transform.rs"]
mod transform;
pub(crate) use transform::HeldBatch;
#[path = "object_vector_batch_style.rs"]
mod style;
#[path = "object_vector_batch_style_detail.rs"]
mod detail;
#[path = "object_vector_batch_style_gradient.rs"]
mod gradient;
#[path = "object_vector_batch_order.rs"]
mod order_step;
#[path = "object_vector_batch_rebake.rs"]
pub(super) mod rebake;
#[path = "object_vector_batch_delete.rs"]
pub(super) mod delete;
pub(super) use delete::Places;

/// The records a batch may rewrite after its transforms bring their companions (a texture anchor's copies).
const MAX_EXPANDED_OPS: usize = 65_536;

#[derive(Debug, Clone)]
pub(super) struct BatchOp {
    op: String,
    record: Presence<ObjectRecord>,
    stable_target: Presence<ObjectTarget>,
    placement: Presence<String>,
    keyframe: Presence<String>,
    from_step: Presence<serde_json::Number>,
    frame: Presence<serde_json::Number>,
    geometry: Presence<ObjectGeometry>,
    offset: Presence<[f64; 2]>,
    center: Presence<Vec<CenterSegment>>,
    matrix: Presence<[f64; 6]>,
    style: Presence<style::Style>,
}
object_deserialize!(BatchOp {
    op: String,
    #[serde(default)] record: Presence<ObjectRecord>,
    #[serde(default)] stable_target: Presence<ObjectTarget>,
    #[serde(default)] placement: Presence<String>,
    #[serde(default)] keyframe: Presence<String>,
    #[serde(default)] from_step: Presence<serde_json::Number>,
    #[serde(default)] frame: Presence<serde_json::Number>,
    #[serde(default)] geometry: Presence<ObjectGeometry>,
    #[serde(default)] offset: Presence<[f64; 2]>,
    #[serde(default)] center: Presence<Vec<CenterSegment>>,
    #[serde(default)] matrix: Presence<[f64; 6]>,
    #[serde(default)] style: Presence<style::Style>
});

fn named_by(op: &BatchOp) -> Option<&ObjectTarget> {
    op.record.value().map(|r| &r.target).or_else(|| op.stable_target.value())
}
fn target_of(op: &BatchOp) -> Option<ObjectTarget> {
    named_by(op).cloned()
}

/// One expanded step: whether its cell is keyed with a copy, the linked fill it re-syncs, whether the receipt leaves it out, its item swap.
struct Step {
    op: BatchOp,
    copy: bool,
    fill: Option<ObjectRecord>,
    companion: bool,
    swap: Option<items::ItemSwap>,
}

/// The first target any step addresses: a `copy` addresses its source's, so it never names a context of its own.
pub(super) fn first_target(ops: &[BatchOp]) -> Option<ObjectTarget> {
    ops.iter().find_map(target_of)
}

/// The expanded steps with, per step, whether it is a companion of the one before and its item swap, and the skipped restyle count.
type Expanded = (Vec<BatchOp>, Vec<bool>, Vec<Option<items::ItemSwap>>, u32);

/// A `reshape` with a `matrix` (#2372 Select) becomes the replaces of the records it moves: the named record, its linked
/// fill and the copies of its texture group, each retargeted to the held cell's `frame` as a geometry reshape is.
fn expand_transforms(origin: &ObjectSnapshot, base: &Cells<'_>, ops: Vec<BatchOp>, skip_unavailable: bool) -> Result<Expanded, DispatchErrorCode> {
    use DispatchErrorCode::InvalidRequest;
    // The receipt lists one stroke id per REQUESTED step; the companions a transform brings are not steps of their own.
    let (mut out, mut companion) = (Vec::with_capacity(ops.len()), Vec::with_capacity(ops.len()));
    let mut swaps: Vec<Option<items::ItemSwap>> = Vec::with_capacity(ops.len());
    // Where each REQUESTED step starts in the expanded list: a transform becomes several replaces, so a `copy`'s
    // `fromStep` (an index into the requested steps) is resolved here, before the indices shift.
    let mut starts: Vec<usize> = Vec::with_capacity(ops.len());
    // The targets restyled so far: two steps on one record would each start from the origin and the second would drop the first.
    let mut restyled: HashSet<ObjectTarget> = HashSet::new();
    let mut landed: HashSet<ObjectTarget> = HashSet::new();
    // A batch is atomic: a restyle the engine cannot do refuses it whole. Only a request that sets `skipUnavailable` (the Select
    // panel: the baseline skipped a texture anchor the edit would unhide) restyles what it can; each skipped step stays in the receipt
    // as a no-op naming its target, and a batch where every step is skipped is still refused.
    let mut skipped = 0u32;
    let taken = delete::dabs_taken(base, &ops); // the stored dabs of the texture anchors this batch deletes go with their anchor
    for (requested, mut op) in ops.into_iter().enumerate() {
        starts.push(out.len());
        if op.op == "copy" {
            if let Some(from) = op.from_step.value().map(serde_json::Number::as_u64) {
                let from = from.and_then(|n| usize::try_from(n).ok()).filter(|&n| n < requested).ok_or(InvalidRequest)?;
                op.from_step = Presence::Present(serde_json::Number::from(starts[from]));
            }
        }
        // An `order` (#2372 Bring to front / Send to back) names one record or item, the end of the stack (`placement`) and the cell it edits
        // (`frame`, the held cell a copy key has just made); it lands on the same stroke id in that cell, like a replace.
        if op.op == "order" {
            let frame = op.frame.value().and_then(serde_json::Number::as_u64).and_then(|n| u32::try_from(n).ok());
            let Presence::Present(mut target) = std::mem::take(&mut op.stable_target) else {
                return Err(InvalidRequest);
            };
            if !op.record.missing() || !op.from_step.missing() || !op.keyframe.missing() || !op.geometry.missing() || !op.center.missing()
                || !op.offset.missing() || !op.matrix.missing() || !op.style.missing() || (!op.frame.missing() && frame.is_none())
            {
                return Err(InvalidRequest);
            }
            order_step::Mode::parse(&op.placement)?;
            target.frame_scope.frame = frame.unwrap_or(target.frame_scope.frame);
            (op.stable_target, op.frame) = (Presence::Present(target), Presence::Missing);
            out.push(op);
            companion.push(false);
            swaps.push(None);
            continue;
        }
        // A `restyle` (#2372) becomes the replaces of the records it restyles, or the swap of a stored item, in the cell `frame` names.
        if op.op == "restyle" || !op.style.missing() {
            let frame = op.frame.value().and_then(serde_json::Number::as_u64).and_then(|n| u32::try_from(n).ok());
            let (Presence::Present(target), Presence::Present(spec)) = (op.stable_target.clone(), std::mem::take(&mut op.style)) else {
                return Err(InvalidRequest);
            };
            if op.op != "restyle" || !op.record.missing() || !op.from_step.missing() || !op.placement.missing() || !op.keyframe.missing()
                || !op.geometry.missing() || !op.center.missing() || !op.offset.missing() || !op.matrix.missing() || (!op.frame.missing() && frame.is_none())
                || !restyled.insert(target.clone())
            {
                return Err(InvalidRequest);
            }
            let style = spec.checked()?;
            if let Some(swap) = items::restyle(base, &target, frame, &style)? {
                out.push(step("item", Presence::Missing, Presence::Present(swap.target().clone())));
                companion.push(false);
                landed.insert(swap.target().clone());
                swaps.push(Some(swap));
                continue;
            }
            let mut deleted: Vec<ObjectTarget> = Vec::new();
            let restyled_records = match style::restyle(base, &target, &style, origin.project().and_then(|p| p.project().custom_brush_presets()), &mut deleted) {
                Err(DispatchErrorCode::Unavailable) if skip_unavailable => {
                    skipped += 1;
                    out.push(step("noop", Presence::Missing, Presence::Present(target)));
                    companion.push(false);
                    swaps.push(None);
                    continue;
                }
                other => other?,
            };
            for (at, mut record) in restyled_records.into_iter().enumerate() {
                record.target.frame_scope.frame = frame.unwrap_or(target.frame_scope.frame);
                companion.push(at > 0);
                swaps.push(None);
                out.push(step("replace", Presence::Present(record), Presence::Missing));
            }
            // The stored dabs a re-stamped anchor replaces go in the same step (companions of it, not steps of their own).
            for mut gone in deleted {
                gone.frame_scope.frame = frame.unwrap_or(target.frame_scope.frame);
                companion.push(true);
                swaps.push(None);
                out.push(step("delete", Presence::Missing, Presence::Present(gone)));
            }
            if out.len() > MAX_EXPANDED_OPS {
                return Err(InvalidRequest);
            }
            continue;
        }
        match delete::expand(base, &taken, op) { // #2372 Select Delete: a texture anchor takes its stored dabs with it
            Ok(steps) => {
                (companion.extend((0..steps.len()).map(|at| at > 0)), swaps.extend(steps.iter().map(|_| None)), out.extend(steps));
                if out.len() > MAX_EXPANDED_OPS { return Err(InvalidRequest); } else { continue; }
            }
            Err(back) => op = back,
        }
        let Some(matrix) = op.matrix.value().copied() else {
            out.push(op);
            companion.push(false);
            swaps.push(None);
            continue;
        };
        let frame = op.frame.value().and_then(serde_json::Number::as_u64).and_then(|n| u32::try_from(n).ok());
        let Presence::Present(target) = op.stable_target.clone() else {
            return Err(InvalidRequest);
        };
        if op.op != "reshape" || !op.record.missing() || !op.from_step.missing() || !op.placement.missing() || !op.keyframe.missing()
            || !op.geometry.missing() || !op.center.missing() || !op.offset.missing() || (!op.frame.missing() && frame.is_none())
        {
            return Err(InvalidRequest);
        }
        // A stored raster image or text block is mapped like a vector record: retargeted to the held cell's `frame`, where the
        // copy key has made the same item (promotion copies a cell's images and text with its records).
        if let Some(swap) = items::transform(base, &target, frame, matrix)? {
            // Refused by where the swap LANDS: two steps writing one cell would silently overwrite each other, and a step that
            // retargets `frame` never lands on its source target.
            if !landed.insert(swap.target().clone()) {
                return Err(InvalidRequest);
            }
            // The step names the cell it lands in, so a copy key promotes a held frame for an item as it does for a vector.
            out.push(step("item", Presence::Missing, Presence::Present(swap.target().clone())));
            companion.push(false);
            swaps.push(Some(swap));
            continue;
        }
        for (at, mut record) in transform::transform(base, &target, matrix)?.into_iter().enumerate() {
            record.target.frame_scope.frame = frame.unwrap_or(target.frame_scope.frame);
            companion.push(at > 0);
            swaps.push(None);
            out.push(step("replace", Presence::Present(record), Presence::Missing));
        }
        if out.len() > MAX_EXPANDED_OPS {
            return Err(InvalidRequest);
        }
    }
    if skipped > 0 && out.iter().all(|op| op.op == "noop") {
        return Err(DispatchErrorCode::Unavailable);
    }
    Ok((out, companion, swaps, skipped))
}

/// `base` is the document the steps edit: the origin's own, or a component's view of it (`object_vector_edit_context`); `context` is its context id.
/// The edit and the bitmap companions it asks to re-bake or drop (`rebake`), which the caller applies to the project in the same revision.
pub(super) fn batch(origin: &ObjectSnapshot, base: &ObjectDocument, context: &str, ops: Vec<BatchOp>, copy_key: bool, trim: Option<Trim>, skip_unavailable: bool) -> Result<(Edit, Vec<rebake::Rebake>), DispatchErrorCode> {
    use DispatchErrorCode::InvalidRequest;
    if !(1..=MAX_SELECTION).contains(&ops.len()) {
        return Err(InvalidRequest);
    }
    let named: Vec<ObjectTarget> = ops.iter().filter_map(target_of).collect();
    let cells = Cells::of(base, named.iter());
    let (mut ops, companions, swaps, skipped) = expand_transforms(origin, &cells, ops, skip_unavailable)?;
    // `copy` {fromStep, frame}: the record of an EARLIER create (or copy) step, retargeted to `frame` and then a create in
    // every respect; a stroke and its companion stamped on n frames cost one record each, not n.
    let mut links: Vec<(String, String)> = Vec::new();
    // A ribbon reshape's linked fill, re-synced in the same step (a derived change, not a receipt entry).
    let mut fills: Vec<Option<ObjectRecord>> = vec![None; ops.len()];
    for at in 0..ops.len() {
        let op = &mut ops[at];
        let (reshape, clone) = (op.op == "reshape", op.op == "clone");
        let shifted = clone && op.geometry.missing();
        if (reshape && op.geometry.missing() == op.center.missing()) || (!(reshape || clone) && !op.geometry.missing())
            || (!shifted && !op.offset.missing()) || (!reshape && !op.center.missing()) || !op.matrix.missing()
        {
            return Err(InvalidRequest);
        }
        if shifted {
            let frame = op.frame.value().and_then(serde_json::Number::as_u64).and_then(|n| u32::try_from(n).ok());
            let (Presence::Present(target), Some(frame)) = (op.stable_target.clone(), frame) else {
                return Err(InvalidRequest);
            };
            if !op.record.missing() || !op.from_step.missing() {
                return Err(InvalidRequest);
            }
            let offset = op.offset.value().copied().unwrap_or([0.0, 0.0]);
            let mut record = shifted_copy(&cells, &target, offset, &mut links, origin.content_revision())?;
            (record.target.frame_scope.frame, record.target.stroke_id) = (frame, String::new());
            (op.op, op.record, op.stable_target, op.frame, op.offset) =
                ("create".into(), Presence::Present(record), Presence::Missing, Presence::Missing, Presence::Missing);
            continue;
        }
        if reshape || clone {
            let frame = op.frame.value().and_then(serde_json::Number::as_u64).and_then(|n| u32::try_from(n).ok());
            let Presence::Present(target) = op.stable_target.clone() else {
                return Err(InvalidRequest);
            };
            if !op.record.missing() || !op.from_step.missing() || (!op.frame.missing() && frame.is_none()) || (clone && frame.is_none())
                || (reshape && !(op.placement.missing() && op.keyframe.missing()))
            {
                return Err(InvalidRequest);
            }
            // A reshape's `frame` is the held cell it edits (its copy-keyed copy keeps the stroke id); a clone is new there.
            let (mut record, fill) = match (std::mem::take(&mut op.center), std::mem::take(&mut op.geometry)) {
                (Presence::Present(center), _) => ribbon::reshape(&cells, &target, center)?,
                (_, Presence::Present(geometry)) => (with_geometry(&cells, &target, geometry)?, None),
                _ => return Err(InvalidRequest),
            };
            record.target.frame_scope.frame = frame.unwrap_or(target.frame_scope.frame);
            if clone {
                record.target.stroke_id = String::new();
            }
            fills[at] = fill.map(|mut fill| {
                fill.target.frame_scope.frame = record.target.frame_scope.frame;
                fill
            });
            (op.op, op.record, op.stable_target, op.frame) =
                ((if clone { "create" } else { "replace" }).into(), Presence::Present(record), Presence::Missing, Presence::Missing);
            continue;
        }
        let copy = op.op == "copy";
        if copy != !op.from_step.missing() || copy != !op.frame.missing() {
            return Err(InvalidRequest);
        }
        if !copy {
            continue;
        }
        let from = ops[at].from_step.value().and_then(serde_json::Number::as_u64).and_then(|n| usize::try_from(n).ok());
        let frame = ops[at].frame.value().and_then(serde_json::Number::as_u64).and_then(|n| u32::try_from(n).ok());
        let (Some(from), Some(frame)) = (from.filter(|&n| n < at), frame) else {
            return Err(InvalidRequest);
        };
        if !ops[at].record.missing() || !ops[at].stable_target.missing() || ops[from].op != "create" {
            return Err(InvalidRequest);
        }
        let mut record = ops[from].record.value().cloned().ok_or(InvalidRequest)?;
        record.target.frame_scope.frame = frame;
        let op = &mut ops[at];
        (op.op, op.record, op.from_step, op.frame) = ("create".into(), Presence::Present(record), Presence::Missing, Presence::Missing);
    }
    let first = target_of(&ops[0]).ok_or(InvalidRequest)?;
    if first.context_id != context {
        return Err(InvalidRequest);
    }
    let revision = origin.content_revision();
    let mut document = base.clone();
    // `trimEnds` (all-create batches only): the first create is cut against its own cell before any step lands, and every
    // other create takes the same cut, as the baseline stamps and mirrors the already trimmed path.
    if let Some(plan) = &trim {
        // The cut is against ONE cell, so a trimmed batch stays on one layer.
        if ops.iter().any(|op| op.op != "create" || target_of(op).is_none_or(|t| t.layer_uid != first.layer_uid)) {
            return Err(InvalidRequest);
        }
        let mut records: Vec<ObjectRecord> = ops.iter().map(|op| op.record.value().cloned().ok_or(InvalidRequest)).collect::<Result<_, _>>()?;
        trim_records(&document, &mut records, plan)?;
        for (op, record) in ops.iter_mut().zip(records) {
            op.record = Presence::Present(record);
        }
    }
    // A create's own `keyframe: "copy"` keys its cell with a copy even when the batch's does not: multiframe draw keys
    // the drawn frame as Draw does (an empty key) and every stamped frame with what it showed.
    let mut keyed = Vec::with_capacity(ops.len());
    for op in &ops {
        let own = keyframe_copy("object.vector.batch", &op.keyframe)?;
        if own && op.op != "create" {
            return Err(InvalidRequest);
        }
        // A skipped restyle touches nothing, not even to key the cell it named.
        keyed.push((copy_key || own) && op.op != "noop");
    }
    // With the copy key, every held or unexposed cell a step targets is keyed first with what it showed before the
    // batch (the baseline freezes all its targets before stamping any): a later step never copies an earlier one, and a
    // replace or delete on a held cell edits that cell's copy (same stroke ids), never the key it held.
    if keyed.contains(&true) {
        // One promotion per layer a keyed step touches (#2372: a selection may span layers, each with its own timing).
        let mut layers: Vec<String> = Vec::new();
        for (op, _) in ops.iter().zip(&keyed).filter(|(_, keyed)| **keyed) {
            let layer = target_of(op).ok_or(InvalidRequest)?.layer_uid;
            if !layers.contains(&layer) {
                layers.push(layer);
            }
        }
        for layer in layers {
            let timing = document.layers.iter().find(|l| l.layer_uid == *layer).and_then(|l| l.timing.value());
            let mut plain: Vec<u32> = Vec::new();
            for op in ops.iter().zip(&keyed).filter(|(_, keyed)| **keyed).map(|(op, _)| op) {
                let at = target_of(op).ok_or(InvalidRequest)?;
                if at.layer_uid != *layer {
                    continue;
                }
                let shown = timing.is_some_and(|t| matches!(t.exposure(at.frame_scope.frame).0, "held" | "unexposed"));
                if shown && at.frame_scope.frame < document.total_frames && !plain.contains(&at.frame_scope.frame) {
                    plain.push(at.frame_scope.frame);
                }
            }
            if !plain.is_empty() {
                // The copy key promotes in the batch's own context: a component's held cell is copied like the scene's (#2256).
                if let DocumentEdit::Changed(next) = cells::promote(&document, context, &layer, &plain).map_err(|_| InvalidRequest)? {
                    document = next;
                }
            }
        }
    }
    let (mut stroke_ids, mut changed) = (Vec::new(), false);
    let mut rebakes: Vec<rebake::Rebake> = Vec::new();
    let places = Places::of(&document, &ops);
    // A linked fill follows its walls after every step (`regenerate`); a document that traces none has nothing to regenerate.
    let traces = |r: &ObjectRecord| r.vector_ext.value().is_some_and(|e| !e.fill_trace.missing());
    let traced = document.objects.iter().any(traces) || ops.iter().filter_map(|op| op.record.value()).any(traces);
    let regenerated = |document: ObjectDocument, target: &ObjectTarget, touched: &[String]| {
        let scope = Scope { context_id: target.context_id.clone(), layer_uid: target.layer_uid.clone(), frame: target.frame_scope.frame };
        touched.iter().filter(|_| traced).try_fold(document, |document, stroke_id| {
            regenerate(document, &scope, stroke_id, revision).map_err(|error| ObjectFillOwner::fill_plan_error(&error))
        })
    };
    if ops.iter().any(|op| named_by(op).is_none_or(|target| target.context_id != first.context_id)) {
        return Err(InvalidRequest);
    }
    let steps = ops.into_iter().zip(keyed).zip(fills).zip(companions).zip(swaps);
    let mut steps = steps.map(|((((op, copy), fill), companion), swap)| Step { op, copy, fill, companion, swap }).peekable();
    // Consecutive steps of one kind over a selection (items, orders, deletes) are applied in one pass, with the result of applying them in turn.
    while let Some(Step { op, copy, fill, companion, swap }) = steps.next() {
        let target = target_of(&op).ok_or(InvalidRequest)?;
        if let Some(swap) = swap {
            stroke_ids.push(target.stroke_id);
            let mut run = vec![swap];
            while let Some(swap) = steps.next_if(|s| s.swap.is_some()).and_then(|s| s.swap) {
                stroke_ids.push(swap.target().stroke_id.clone());
                run.push(swap);
            }
            changed |= items::apply(&mut document, run)?;
            continue;
        }
        if op.op == "noop" {
            stroke_ids.push(target.stroke_id);
            continue;
        }
        if op.op == "order" {
            // Stacking changes nothing a fill trace reads, so no step regenerates; the receipt names the one target.
            stroke_ids.push(target.stroke_id.clone());
            let mut run = vec![(target, order_step::Mode::parse(&op.placement)?)];
            while let Some(next) = steps.next_if(|s| s.op.op == "order") {
                let target = target_of(&next.op).ok_or(InvalidRequest)?;
                stroke_ids.push(target.stroke_id.clone());
                run.push((target, order_step::Mode::parse(&next.op.placement)?));
            }
            changed |= order_step::run(&mut document, &run)?;
            continue;
        }
        if op.op == "delete" {
            let mut run: Vec<ObjectTarget> = Vec::new();
            let mut next = Some((op, companion));
            while let Some((op, companion)) = next {
                let target = target_of(&op).ok_or(InvalidRequest)?;
                if !companion {
                    stroke_ids.push(target.stroke_id.clone());
                }
                if op.op == "delete" {
                    if !op.record.missing() || !op.placement.missing() {
                        return Err(InvalidRequest);
                    }
                    run.push(target);
                }
                next = steps.next_if(|s| s.op.op == "delete" || s.op.op == "noop").map(|s| (s.op, s.companion));
            }
            for part in run.chunks(if traced { 1 } else { run.len() }) {
                delete::run(&mut document, &places, part, &mut rebakes)?;
                document = regenerated(document, &part[0], &[part[0].stroke_id.clone()])?;
            }
            changed = true;
            continue;
        }
        let mut step_changed;
        let mut touched = match (op.op.as_str(), op.record, op.stable_target) {
            ("create", Presence::Present(record), Presence::Missing) => {
                let placement = Placement::parse("object.vector.create", &op.placement)?;
                let edit = create_in(document, revision, vec![record], placement, None, copy, VectorEditKind::Create)?;
                (document, step_changed) = (edit.document, edit.changed);
                edit.stroke_ids
            }
            ("replace", Presence::Present(record), Presence::Missing) if op.placement.missing() => {
                let at = places.find(&document, &record.target);
                // A bitmap anchor whose centreline or spec changed (or that stopped being one) leaves its baked companion stale.
                rebake::note(&mut rebakes, at.map(|at| &document.objects[at]), &record);
                step_changed = replace_at(&mut document, at, record)?;
                vec![target.stroke_id.clone()]
            }
            _ => return Err(InvalidRequest),
        };
        if !companion {
            stroke_ids.extend(touched.iter().cloned());
        }
        if let Some(fill) = fill {
            touched.push(fill.target.stroke_id.clone());
            let at = places.find(&document, &fill.target);
            step_changed |= replace_at(&mut document, at, fill)?;
        }
        if step_changed {
            document = regenerated(document, &target, &touched)?;
        }
        changed |= step_changed;
    }
    let edit = Edit { document, kind: VectorEditKind::Batch, stroke_id: stroke_ids.first().cloned().unwrap_or_default(), stroke_ids, changed, skipped };
    Ok((edit, rebakes))
}
