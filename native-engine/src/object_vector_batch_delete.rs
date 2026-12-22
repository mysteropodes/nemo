//! #2372 Select Delete (baseline `SM.deleteSelStrokes`): what a `delete` step of `object.vector.batch` brings with it.
//! - A texture anchor takes its STORED dabs in the same revision (they follow their anchor and are never deleted alone). A dab the request
//!   names while its anchor is also named is not deleted twice: its step becomes a no-op that keeps the receipt's one id per requested step.
//! - A bitmap brush anchor takes its baked companion image and that image's catalog entry (`rebake::Rebake::Drop`).
use crate::commands::object_fill_owner::vector_edit::batch_ops::rebake::Rebake;
use crate::commands::object_fill_owner::vector_edit::batch_ops::style::dabs::{copies, step, Cells};
use crate::commands::object_fill_owner::vector_edit::batch_ops::{named_by, BatchOp};
use crate::commands::object_fill_owner::vector_edit::order::remove_elements;
use crate::commands::object_fill_owner::vector_edit::{
    check_drawing_layer, check_target, is_vector_record, order_code,
};
use crate::object_document::object_group_kernels::object_group_plan::{plan_group_edit, GroupEdit};
use crate::object_document::{FrameScopeKind, ObjectDocument, ObjectTarget, Presence};
use crate::request_receipts::DispatchErrorCode;
use std::collections::{HashMap, HashSet};

/// Where the records a batch edits stand in its document, so a step does not search it. A create or a delete shifts them: an entry counts only
/// while the record is still there, and a record that is not where it was is searched for.
#[derive(Default)]
pub(in crate::commands::object_fill_owner::vector_edit) struct Places(HashMap<ObjectTarget, usize>);
impl Places {
    pub(in crate::commands::object_fill_owner::vector_edit::batch_ops) fn of(document: &ObjectDocument, ops: &[BatchOp]) -> Self {
        let wanted: HashSet<ObjectTarget> = ops.iter().filter_map(named_by).cloned().collect();
        let places = document.objects.iter().enumerate().filter(|(_, r)| wanted.contains(&r.target));
        Self(places.map(|(at, r)| (r.target.clone(), at)).collect())
    }
    pub(in crate::commands::object_fill_owner::vector_edit::batch_ops) fn find(&self, document: &ObjectDocument, target: &ObjectTarget) -> Option<usize> {
        let known = self.0.get(target).copied();
        known
            .filter(|&at| document.objects.get(at).is_some_and(|r| &r.target == target))
            .or_else(|| document.objects.iter().position(|r| &r.target == target))
    }
}

/// The stored dabs of the texture anchors the requested deletes name.
pub(in crate::commands::object_fill_owner::vector_edit::batch_ops) fn dabs_taken(
    cells: &Cells<'_>,
    ops: &[BatchOp],
) -> HashSet<ObjectTarget> {
    ops.iter()
        .filter(|op| op.op == "delete")
        .filter_map(|op| op.stable_target.value())
        .filter_map(|target| cells.get(target))
        .flat_map(|anchor| copies(cells, anchor))
        .collect()
}

/// The expanded steps of the plain delete `op` (the step itself, then one companion delete per stored dab of an anchor), or the op back when it
/// is not a plain delete.
pub(in crate::commands::object_fill_owner::vector_edit::batch_ops) fn expand(
    cells: &Cells<'_>,
    taken: &HashSet<ObjectTarget>,
    op: BatchOp,
) -> Result<Vec<BatchOp>, BatchOp> {
    let Presence::Present(target) = &op.stable_target else {
        return Err(op);
    };
    if op.op != "delete" || !op.matrix.missing() {
        return Err(op);
    }
    if taken.contains(target) {
        return Ok(vec![step(
            "noop",
            Presence::Missing,
            Presence::Present(target.clone()),
        )]);
    }
    let stored = cells
        .get(target)
        .map(|anchor| copies(cells, anchor))
        .unwrap_or_default();
    let mut steps = vec![op];
    steps.extend(
        stored
            .into_iter()
            .map(|gone| step("delete", Presence::Missing, Presence::Present(gone))),
    );
    Ok(steps)
}

/// Consecutive `delete` steps taken out of the document in one pass, each held to the single delete's rules (`delete_in`): the target is a
/// stored vector record of an unlocked layer, a stroke a property holder still animates keeps its last drawing, and the order plan loses the
/// same elements. A bitmap brush anchor asks for its companion image to be dropped (once per brush group).
pub(in crate::commands::object_fill_owner::vector_edit) fn run(
    document: &mut ObjectDocument,
    places: &Places,
    targets: &[ObjectTarget],
    rebakes: &mut Vec<Rebake>,
) -> Result<(), DispatchErrorCode> {
    let mut gone: HashSet<usize> = HashSet::with_capacity(targets.len());
    for target in targets {
        check_target(document, target)?;
        let index = places
            .find(document, target)
            .filter(|index| gone.insert(*index))
            .ok_or(DispatchErrorCode::NotFound)?;
        let record = &document.objects[index];
        if !is_vector_record(record) {
            return Err(DispatchErrorCode::Unavailable);
        }
        check_drawing_layer(document, target)?;
        let bitmap = record
            .vector_ext
            .value()
            .and_then(|e| e.bitmap_brush.value());
        if let Some(fields) = bitmap {
            let drop = Rebake::Drop(target.clone(), fields.brush_group_id.clone());
            if !rebakes.contains(&drop) {
                rebakes.push(drop);
            }
        }
    }
    leave_groups(document, targets, &gone)?;
    let mut index = 0;
    document.objects.retain(|_| {
        index += 1;
        !gone.contains(&(index - 1))
    });
    orphans(document, targets)?;
    if let Presence::Present(plan) = &mut document.composition_order {
        remove_elements(plan, targets).map_err(order_code)?;
    }
    Ok(())
}

/// A stroke no other frame draws leaves its group with its last drawing, as `object.selection.delete` does (a group below two entries
/// dissolves): a group table never names a stroke that is not there.
fn leave_groups(document: &mut ObjectDocument, targets: &[ObjectTarget], gone: &HashSet<usize>) -> Result<(), DispatchErrorCode> {
    let layers: HashSet<(&str, &str)> = targets.iter().map(|t| (t.context_id.as_str(), t.layer_uid.as_str())).collect();
    for (context, layer) in layers {
        let table = document.layers.iter().find(|l| l.layer_uid == layer).and_then(|l| l.groups.value());
        let Some(table) = table.filter(|table| table.context_id == context) else {
            continue;
        };
        let grouped: HashSet<&str> = table.entries.iter().flat_map(|e| e.order.iter().map(String::as_str)).collect();
        let still: HashSet<&str> = document
            .objects
            .iter()
            .enumerate()
            .filter(|(at, r)| !gone.contains(at) && r.target.layer_uid == layer && r.target.context_id == context)
            .map(|(_, r)| r.target.stroke_id.as_str())
            .collect();
        let strokes: Vec<String> = targets
            .iter()
            .filter(|t| t.layer_uid == layer && t.context_id == context)
            .filter(|t| grouped.contains(t.stroke_id.as_str()) && !still.contains(t.stroke_id.as_str()))
            .map(|t| t.stroke_id.clone())
            .collect();
        if !strokes.is_empty() {
            let plan = plan_group_edit(document, layer, context, &GroupEdit::Detach { strokes });
            *document = plan.map_err(|_| DispatchErrorCode::Unavailable)?.document;
        }
    }
    Ok(())
}

/// Refuses when a deleted element has no drawing left on any frame while a property holder still animates it.
fn orphans(document: &ObjectDocument, targets: &[ObjectTarget]) -> Result<(), DispatchErrorCode> {
    let Some(holders) = document.property_holders().filter(|h| !h.is_empty()) else {
        return Ok(());
    };
    fn element(t: &ObjectTarget) -> (&str, &str, &str) {
        (&t.context_id, &t.layer_uid, &t.stroke_id)
    }
    let mut lost: HashSet<(&str, &str, &str)> = targets.iter().map(element).collect();
    for record in &document.objects {
        if record.target.frame_scope.kind == FrameScopeKind::Authored {
            lost.remove(&element(&record.target));
        }
    }
    let animated = holders.iter().any(|holder| {
        holder.target.stroke_id.value().is_some_and(|stroke| {
            lost.contains(&(holder.target.context_id.as_str(), holder.target.layer_uid.as_str(), stroke.as_str()))
        })
    });
    if animated {
        return Err(DispatchErrorCode::Unavailable);
    }
    Ok(())
}
