//! #2372 Bring to front / Send to back of the Select selection as a step of `object.vector.batch`. An `order` step names one record
//! or stored item and the end of its layer's stack in the cell it lives in (`placement`: `front` or `back`). It moves that element
//! and what belongs to it together, in their current relative order: a pressure ribbon takes its linked fill, a texture anchor its
//! stamped copies (baseline select-bridge `onContext`: Paper `bringToFront` / `sendToBack`, which the Select menu runs over the
//! selection in selection order for the front and in reverse order for the back, so the selected items keep their order). The
//! stack is the composition order plan's natural positions when the context has one (every element of the layer in that frame
//! scope, vector or item), otherwise the record order of the cell (a component without a plan paints its records in that order and
//! its items above them, so an item has no place to move to there). Nothing else changes: not a style, not a geometry, not the
//! frame count. A layer that is locked or deformed by an active path effect is refused, as every drawing edit is.
use crate::commands::object_fill_owner::item_commands::check_layer as check_item_layer;
use crate::commands::object_fill_owner::vector_edit::batch_ops::style::dabs::Cells;
use crate::commands::object_fill_owner::vector_edit::order::OrderEditError;
use crate::commands::object_fill_owner::vector_edit::{
    check_drawing_layer, check_target, is_vector_record, order_code,
};
use crate::object_document::{FrameScope, ObjectDocument, ObjectRecord, ObjectTarget, Presence};
use crate::request_receipts::DispatchErrorCode;
use std::collections::HashMap;

/// Which end of the layer's stack the element goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Front,
    Back,
}
impl Mode {
    /// The step's `placement`: `front` or `back` (a create's `behind` is not an order).
    pub(super) fn parse(value: &Presence<String>) -> Result<Self, DispatchErrorCode> {
        match value.value().map(String::as_str) {
            Some("front") => Ok(Self::Front),
            Some("back") => Ok(Self::Back),
            _ => Err(DispatchErrorCode::InvalidRequest),
        }
    }
}

/// The stroke ids that travel with `existing`, itself first: the linked fill of a ribbon and the copies of a texture group, exactly
/// the companions a transform of the same record brings. A texture copy is never named on its own.
fn travelling(
    cells: &Cells<'_>,
    existing: &ObjectRecord,
) -> Result<Vec<String>, DispatchErrorCode> {
    let ext = existing.vector_ext.value();
    let texture = ext.and_then(|e| e.brush_texture.value());
    if texture.is_some_and(|t| t.is_brush_texture_copy.value() == Some(&true)) {
        return Err(DispatchErrorCode::InvalidRequest);
    }
    let link = ext.and_then(|e| e.linked_fill_id.value());
    let group = texture.and_then(|t| t.brush_group_id.value());
    let mut ids = vec![existing.target.stroke_id.clone()];
    for record in cells.kin(existing).into_iter().filter(|r| is_vector_record(r)) {
        let other = record.vector_ext.value();
        let fill = link.is_some()
            && other.is_some_and(|e| {
                e.is_linked_fill_companion.value() == Some(&true)
                    && e.linked_fill_id.value() == link
            });
        let copy = group.is_some()
            && other
                .and_then(|e| e.brush_texture.value())
                .is_some_and(|t| {
                    t.is_brush_texture_copy.value() == Some(&true)
                        && t.brush_group_id.value() == group
                });
        if fill || copy {
            ids.push(record.target.stroke_id.clone());
        }
    }
    Ok(ids)
}

/// One layer's stack in one cell while the steps move its elements: the slot each stroke id holds (an index into the plan's scope, or into
/// the records of a context without a plan) and a rank per slot, bottom to top. A step gives its elements new ranks past the end it names,
/// so moving one costs what it moves, never the whole stack.
struct Stack {
    slots: HashMap<String, usize>,
    ranks: HashMap<usize, i64>,
    ends: (i64, i64),
}
impl Stack {
    fn of(slots: Vec<(String, usize, i64)>) -> Self {
        let ends = slots.iter().fold((0, 0), |(low, high), (_, _, rank)| (low.min(*rank), high.max(*rank)));
        let ranks = slots.iter().map(|(_, slot, rank)| (*slot, *rank)).collect();
        Self { slots: slots.into_iter().map(|(id, slot, _)| (id, slot)).collect(), ranks, ends }
    }
    /// The elements `ids` name go to the `mode` end in their current relative order; `None` when one of them is not in the stack. The
    /// answer says whether they were elsewhere, which `ask` false leaves out (the batch already changed).
    fn shift(&mut self, ids: &[String], mode: Mode, ask: bool) -> Option<bool> {
        let mut carried: Vec<(i64, usize)> = ids
            .iter()
            .map(|id| self.slots.get(id).map(|slot| (self.ranks[slot], *slot)))
            .collect::<Option<_>>()?;
        carried.sort_unstable();
        let (first, last) = (carried.first()?.0, carried.last()?.0);
        let moves = ask
            && carried.len() != self.ranks.values().filter(|rank| if mode == Mode::Front { **rank >= first } else { **rank <= last }).count();
        let count = i64::try_from(carried.len()).ok()?;
        let start = if mode == Mode::Front { self.ends.1 + 1 } else { self.ends.0 - count };
        for ((_, slot), rank) in carried.into_iter().zip(start..) {
            self.ranks.insert(slot, rank);
        }
        self.ends = (self.ends.0.min(start), self.ends.1.max(start + count - 1));
        Some(moves)
    }
    /// The slots, bottom to top.
    fn order(self) -> Vec<usize> {
        let mut order: Vec<(i64, usize)> = self.ranks.into_iter().map(|(slot, rank)| (rank, slot)).collect();
        order.sort_unstable();
        order.into_iter().map(|(_, slot)| slot).collect()
    }
}

/// Consecutive `order` steps against the document being edited, in their order: each target (a vector record or a stored item of the cell it
/// names) goes to its end of its layer's stack with its companions. False when every one was already there.
pub(super) fn run(
    document: &mut ObjectDocument,
    steps: &[(ObjectTarget, Mode)],
) -> Result<bool, DispatchErrorCode> {
    let mut moves: Vec<Option<Vec<String>>> = Vec::with_capacity(steps.len());
    let context = |document: &ObjectDocument, id: &str| {
        document
            .composition_order
            .value()
            .and_then(|plan| plan.contexts.iter().position(|c| c.context_id == id))
    };
    {
        let cells = Cells::of(document, steps.iter().map(|(target, _)| target));
        for (target, _) in steps {
            check_target(document, target)?;
            let item = cells.raster(target).is_some() || cells.text(target).is_some();
            let moved = match cells.get(target) {
                Some(existing) if is_vector_record(existing) => travelling(&cells, existing)?,
                Some(_) => return Err(DispatchErrorCode::Unavailable),
                None if item => vec![target.stroke_id.clone()],
                None => return Err(DispatchErrorCode::NotFound),
            };
            check_drawing_layer(document, target)?;
            if item {
                check_item_layer(document, target)?;
            }
            // Without a plan an item paints above the records and has no place to move to.
            moves.push((!item || context(document, &target.context_id).is_some()).then_some(moved));
        }
    }
    let mut stacks: HashMap<(&str, &FrameScope, &str), Stack> = HashMap::new();
    let mut changed = false;
    for ((target, mode), moved) in steps.iter().zip(&moves) {
        let Some(moved) = moved else { continue };
        let planned = context(document, &target.context_id);
        let key = (target.context_id.as_str(), &target.frame_scope, target.layer_uid.as_str());
        if !stacks.contains_key(&key) {
            let stack = stack_of(document, planned, target)?;
            stacks.insert(key, stack);
        }
        let absent = if planned.is_some() { order_code(OrderEditError::ElementAbsent) } else { DispatchErrorCode::NotFound };
        let stack = stacks.get_mut(&key).ok_or(DispatchErrorCode::Internal)?;
        changed |= stack.shift(moved, *mode, !changed).ok_or(absent)?;
    }
    if !changed {
        return Ok(false);
    }
    for ((context_id, frame_scope, _), stack) in stacks {
        let order = stack.order();
        match (context(document, context_id), &mut document.composition_order) {
            (Some(at), Presence::Present(plan)) => {
                let scope = plan.contexts[at]
                    .scopes
                    .iter_mut()
                    .find(|s| &s.frame_scope == frame_scope)
                    .ok_or_else(|| order_code(OrderEditError::ElementAbsent))?;
                for (position, slot) in order.into_iter().enumerate() {
                    scope.elements[slot].natural_position = u32::try_from(position)
                        .map_err(|_| order_code(OrderEditError::PositionOverflow))?;
                }
            }
            _ => {
                let records: Vec<ObjectRecord> = order.iter().map(|&slot| document.objects[slot].clone()).collect();
                let mut slots = order;
                slots.sort_unstable();
                for (slot, record) in slots.into_iter().zip(records) {
                    document.objects[slot] = record;
                }
            }
        }
    }
    Ok(true)
}

/// The stack `target`'s layer has in its cell: the plan's natural positions, or without a plan the order of the cell's records.
fn stack_of(
    document: &ObjectDocument,
    planned: Option<usize>,
    target: &ObjectTarget,
) -> Result<Stack, DispatchErrorCode> {
    if let (Some(at), Some(plan)) = (planned, document.composition_order.value()) {
        let scope = plan.contexts[at]
            .scopes
            .iter()
            .find(|s| s.frame_scope == target.frame_scope)
            .ok_or_else(|| order_code(OrderEditError::ElementAbsent))?;
        let elements = scope.elements.iter().enumerate().filter(|(_, e)| e.layer_uid == target.layer_uid);
        return Ok(Stack::of(elements.map(|(slot, e)| (e.stroke_id.clone(), slot, i64::from(e.natural_position))).collect()));
    }
    let records = document.objects.iter().enumerate().filter(|(_, r)| {
        r.target.frame_scope == target.frame_scope && r.target.layer_uid == target.layer_uid && r.target.context_id == target.context_id
    });
    Ok(Stack::of(records.zip(0..).map(|((slot, r), rank)| (r.target.stroke_id.clone(), slot, rank)).collect()))
}
