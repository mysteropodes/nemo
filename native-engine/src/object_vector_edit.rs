//! L01-F (G14): sealed vector create / replace / delete through the one revision owner. Strict original-byte
//! payload, one detached candidate document sealed to the immutable origin snapshot, full storage admission
//! before anything can publish, and publication only through the existing `ObjectRevisionOwner` (history,
//! request replay and dispatch live in their existing owners). Nothing here is an authority of its own.
//!
//! Wire (operation `command.document.object.vector.edit`, payload member `command` selects the action):
//! - `object.vector.create`: `record` is a complete `editable-vector-path` record whose `target.strokeId` is
//!   the empty string; the owner allocates `native-stroke:{next revision}:{n}` and the caller cannot choose it.
//! - `object.vector.replace`: `record` replaces the record with the same full target, in place.
//! - `object.vector.delete`: `stableTarget` names the record to remove.
//! - `object.vector.mask.edit`: `stableTarget` and `maskEdit` change only original Path mask tags.
//! - `object.vector.createMany`: `records` (2..=32 create records on one layer and frame) land in ONE
//!   revision and one undo entry, ids allocated in order (G23: one symmetry stroke undo removes all copies).
//! - `object.vector.recolour` (#2372): `recolour` {contextId, layerUids, from, to} replaces a colour on every stored frame of the
//!   listed layers as one revision; the receipt names the first layer and counts the colours (`recoloured`).
use crate::commands::ObjectFillOwner;
use crate::object_document::{
    object_deserialize, FrameScopeKind, ObjectDocument, ObjectRecord, ObjectTarget, Presence,
    VECTOR_FAMILY,
};
use crate::object_snapshot::ObjectSnapshot;
use crate::request_receipts::DispatchErrorCode;
use serde::Deserialize;
use serde_json::{json, Value};

#[path = "object_mask_edit.rs"]
mod mask_edit;
#[path = "object_vector_edit_order.rs"]
pub(crate) mod order;
#[path = "object_vector_batch.rs"]
mod batch_ops;
#[path = "object_vector_create.rs"]
mod create_ops;
#[path = "object_vector_edit_context.rs"]
pub(crate) mod context;
#[path = "object_vector_edit_cells.rs"]
pub(crate) mod cells;
#[path = "object_vector_recolour.rs"]
mod recolour;
use create_ops::{create, create_many, Placement};
use crate::object_document::object_group_kernels::object_fill_trace_ops::regenerate::regenerate;
use order::OrderEditError;

/// Operation-specific bound on the FULL serialized request envelope of the vector edit operation only
/// (identifiers and metadata included). Every other object operation keeps its 4096-byte bound.
pub(crate) const MAX_VECTOR_REQUEST_BYTES: usize = 65_536;
pub(super) const MAX_SAFE_REVISION: u64 = 9_007_199_254_740_991;
/// Bound on one atomic multi-create (symmetry copies): enough for an 8-way radial with mirrors.
pub(crate) const MAX_CREATE_MANY: usize = 32;

#[derive(Debug)]
struct VectorPayload {
    command: String,
    record: Presence<ObjectRecord>,
    records: Presence<Vec<ObjectRecord>>,
    placement: Presence<String>,
    trim_ends: Presence<serde_json::Number>,
    trim_clip: Presence<create_ops::TrimClipWire>,
    keyframe: Presence<String>,
    skip_unavailable: Presence<bool>,
    ops: Presence<Vec<batch_ops::BatchOp>>,
    stable_target: Presence<ObjectTarget>,
    mask_edit: Presence<mask_edit::MaskEdit>,
    recolour: Presence<recolour::Recolour>,
    owner: Presence<crate::object_document::ReviewOwner>,
    owner_rule: Presence<String>,
}
object_deserialize!(VectorPayload {
    command: String,
    #[serde(default)] record: Presence<ObjectRecord>,
    #[serde(default)] records: Presence<Vec<ObjectRecord>>,
    #[serde(default)] placement: Presence<String>,
    #[serde(default)] trim_ends: Presence<serde_json::Number>,
    #[serde(default)] trim_clip: Presence<create_ops::TrimClipWire>,
    #[serde(default)] keyframe: Presence<String>,
    #[serde(default)] skip_unavailable: Presence<bool>,
    #[serde(default)] ops: Presence<Vec<batch_ops::BatchOp>>,
    #[serde(default)] stable_target: Presence<ObjectTarget>,
    #[serde(default)] mask_edit: Presence<mask_edit::MaskEdit>,
    #[serde(default)] recolour: Presence<recolour::Recolour>,
    #[serde(default)] owner: Presence<crate::object_document::ReviewOwner>,
    #[serde(default)] owner_rule: Presence<String>
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VectorEditKind {
    Create,
    CreateMany,
    Replace,
    Delete,
    Mask,
    Batch,
    Recolour,
}
impl VectorEditKind {
    fn label(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::CreateMany => "createMany",
            Self::Replace => "replace",
            Self::Delete => "delete",
            Self::Mask => "mask.edit",
            Self::Batch => "batch",
            Self::Recolour => "recolour",
        }
    }
}

/// Compact result retained by the request receipt and echoed in the response.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VectorEditResult {
    kind: VectorEditKind,
    stroke_id: String,
    stroke_ids: Vec<String>,
    applied: bool,
    skipped: u32,
    /// The colours a recolour replaced (its receipt's `recoloured`); `None` for every other edit.
    recoloured: Option<u32>,
}
impl VectorEditResult {
    pub(crate) fn result(&self) -> Value {
        let mut value = json!({
            "applied": self.applied,
            "historyEntriesAdded": u64::from(self.applied),
            "operation": self.kind.label(),
            "strokeId": self.stroke_id,
        });
        if matches!(self.kind, VectorEditKind::CreateMany | VectorEditKind::Batch) {
            value["strokeIds"] = json!(self.stroke_ids);
        }
        // Only an opted-in batch that actually skipped steps reports them; every other receipt keeps its exact shape.
        if self.skipped > 0 {
            value["skippedSteps"] = json!(self.skipped);
        }
        if let Some(count) = self.recoloured {
            value["recoloured"] = json!(count);
        }
        value
    }
}

/// Detached candidate sealed to the origin snapshot; its fields are private to this module, so a caller
/// cannot forge an origin, a document or a result. It is not an authoritative snapshot.
#[derive(Debug, Clone)]
pub(crate) struct PreparedVectorEdit {
    origin: ObjectSnapshot,
    document: ObjectDocument,
    result: VectorEditResult,
    /// The candidate project when the edit re-baked or dropped a bitmap brush companion (its image joins the asset catalog in the same revision).
    project: Option<crate::object_document::ProjectEnvelope>,
}
impl PreparedVectorEdit {
    /// The result the commit will report (`applied` is false for an exact no-op).
    pub(crate) fn result(&self) -> VectorEditResult {
        self.result.clone()
    }
}

pub(super) struct Edit {
    pub(super) document: ObjectDocument,
    pub(super) kind: VectorEditKind,
    pub(super) stroke_id: String,
    pub(super) stroke_ids: Vec<String>,
    pub(super) changed: bool,
    /// Restyle steps an opted-in batch (`skipUnavailable`) left untouched because the engine cannot restyle them (#2372).
    pub(super) skipped: u32,
}

pub(super) fn order_code(error: OrderEditError) -> DispatchErrorCode {
    match error {
        OrderEditError::ContextAbsent => DispatchErrorCode::NotFound,
        OrderEditError::ReferenceScope | OrderEditError::PositionOverflow => {
            DispatchErrorCode::Unavailable
        }
        OrderEditError::ElementAbsent => DispatchErrorCode::InvalidRequest,
    }
}

/// Vector drawing edits require an authored target; reference records remain readable storage.
pub(super) fn check_target(
    document: &ObjectDocument,
    target: &ObjectTarget,
) -> Result<(), DispatchErrorCode> {
    if !document.valid_target(target) || target.frame() >= document.total_frames() {
        return Err(DispatchErrorCode::InvalidRequest);
    }
    if target.frame_scope.kind == FrameScopeKind::Reference {
        return Err(DispatchErrorCode::Unavailable);
    }
    Ok(())
}

/// Reuse the persisted F06 flag for Drawing edits only. Shy and visibility do not lock content,
/// and this helper never participates in generic Motion property/track preparation. A layer whose
/// ordered path-effect stack has an active entry is refused too (baseline `editRefusalReason`): the
/// geometry on screen is the deformed one, so a drawing edit there would be written over the original.
pub(super) fn check_drawing_layer(
    document: &ObjectDocument,
    target: &ObjectTarget,
) -> Result<(), DispatchErrorCode> {
    let layer = document
        .layers
        .iter()
        .find(|layer| layer.layer_uid() == target.layer_uid())
        .ok_or(DispatchErrorCode::NotFound)?;
    if document.layer_is_locked(layer.layer_uid()) {
        return Err(DispatchErrorCode::Unavailable);
    }
    if crate::commands::object_fill_owner::path_effects_edit::layer_has_active_path_fx(layer) {
        return Err(DispatchErrorCode::Unavailable);
    }
    Ok(())
}

pub(super) fn is_vector_record(record: &ObjectRecord) -> bool {
    record.schema_version == 1 && record.family == VECTOR_FAMILY
}

#[path = "object_vector_edit_same.rs"]
mod same;
pub(super) use same::{same_record, same_value};

/// `replace` against a document being edited (an `object.vector.batch` step).
pub(super) fn replace_in(source: &ObjectDocument, record: ObjectRecord) -> Result<Edit, DispatchErrorCode> {
    if !is_vector_record(&record) {
        return Err(DispatchErrorCode::InvalidRequest);
    }
    check_target(source, &record.target)?;
    let index = source
        .objects
        .iter()
        .position(|existing| existing.target == record.target)
        .ok_or(DispatchErrorCode::NotFound)?;
    if !is_vector_record(&source.objects[index]) {
        return Err(DispatchErrorCode::Unavailable);
    }
    check_drawing_layer(source, &record.target)?;
    let stroke_id = record.target.stroke_id.clone();
    let mut document = source.clone();
    let changed = !same_record(&document.objects[index], &record);
    if changed {
        document.objects[index] = record;
    }
    Ok(Edit {
        document,
        kind: VectorEditKind::Replace,
        stroke_ids: vec![stroke_id.clone()],
        stroke_id,
        changed,
        skipped: 0,
    })
}

/// Property holders identify an element across frames (context, layer, strokeId). Removing the last drawing
/// of an element that a holder still animates would orphan the holder; that is refused, never silently
/// dropped (undo would restore it, but a refused edit loses nothing).
fn holder_depends(document: &ObjectDocument, target: &ObjectTarget) -> bool {
    document
        .property_holders()
        .into_iter()
        .flatten()
        .any(|holder| {
            holder.target.context_id == target.context_id
                && holder.target.layer_uid == target.layer_uid
                && holder.target.stroke_id.value() == Some(&target.stroke_id)
        })
}

/// `delete` against a document being edited (an `object.vector.batch` step).
pub(super) fn delete_in(source: &ObjectDocument, target: ObjectTarget) -> Result<Edit, DispatchErrorCode> {
    check_target(source, &target)?;
    let index = source
        .objects
        .iter()
        .position(|existing| existing.target == target)
        .ok_or(DispatchErrorCode::NotFound)?;
    if !is_vector_record(&source.objects[index]) {
        return Err(DispatchErrorCode::Unavailable);
    }
    check_drawing_layer(source, &target)?;
    let mut document = source.clone();
    document.objects.remove(index);
    let element_remains = document.objects.iter().any(|record| {
        record.target.frame_scope.kind == FrameScopeKind::Authored
            && record.target.context_id == target.context_id
            && record.target.layer_uid == target.layer_uid
            && record.target.stroke_id == target.stroke_id
    });
    if !element_remains && holder_depends(&document, &target) {
        return Err(DispatchErrorCode::Unavailable);
    }
    if let Presence::Present(plan) = &mut document.composition_order {
        order::remove_element(plan, &target).map_err(order_code)?;
    }
    Ok(Edit {
        document,
        kind: VectorEditKind::Delete,
        stroke_ids: vec![target.stroke_id.clone()],
        stroke_id: target.stroke_id,
        changed: true,
        skipped: 0,
    })
}

impl ObjectFillOwner {
    /// Strict payload preparation directly from the original bytes (a `Value` would erase duplicate members).
    /// The returned candidate is sealed to this owner's current immutable snapshot and already passed the
    /// complete storage admission of the edited document; nothing is published.
    pub(crate) fn prepare_vector_edit_json(
        &self,
        bytes: &[u8],
    ) -> Result<PreparedVectorEdit, DispatchErrorCode> {
        if bytes.len() > MAX_VECTOR_REQUEST_BYTES {
            return Err(DispatchErrorCode::InvalidRequest);
        }
        let payload: VectorPayload =
            serde_json::from_slice(bytes).map_err(|_| DispatchErrorCode::InvalidRequest)?;
        let origin = self.current_snapshot();
        // A component target edits that component's own layers and records through a view of the document (#2256).
        let context = context::context_of(
            payload
                .record
                .value()
                .map(|r| &r.target)
                .into_iter()
                .chain(payload.records.value().and_then(|r| r.first()).map(|r| &r.target))
                .chain(payload.stable_target.value())
                .chain(payload.ops.value().and_then(|ops| batch_ops::first_target(ops)).as_ref())
                .chain(payload.recolour.value().map(recolour::Recolour::anchor).as_ref()),
        );
        let view = context::view(origin.document(), &context)?;
        let base: &ObjectDocument = view.as_ref().unwrap_or_else(|| origin.document());
        let revision = origin.content_revision();
        let target = payload
            .record
            .value()
            .map(|r| r.target.clone())
            .or_else(|| payload.records.value().and_then(|r| r.first()).map(|r| r.target.clone()))
            .or_else(|| payload.stable_target.value().cloned());
        let many = payload.command == "object.vector.createMany";
        if many != payload.records.value().is_some()
            || (payload.command == "object.vector.batch") != payload.ops.value().is_some()
            || (payload.command == "object.vector.recolour") != payload.recolour.value().is_some()
        {
            return Err(DispatchErrorCode::InvalidRequest);
        }
        let placement = Placement::parse(&payload.command, &payload.placement)?;
        let trim = create_ops::trim_ends(&payload.command, &payload.trim_ends, &payload.trim_clip)?;
        let copy_key = create_ops::copy_key(&payload.command, &payload.keyframe)?;
        // `skipUnavailable` (#2372) is a batch member only; a batch is atomic unless it asks to skip the restyle steps the engine cannot do.
        if payload.command != "object.vector.batch" && !payload.skip_unavailable.missing() {
            return Err(DispatchErrorCode::InvalidRequest);
        }
        let skip_unavailable = payload.skip_unavailable.value() == Some(&true);
        // #2371 slice 2: a batch may name the current profile (`owner`) and how its records take it (`ownerRule`), both or neither.
        let review = match (payload.owner, payload.owner_rule) {
            (Presence::Missing, Presence::Missing) => None,
            (Presence::Present(owner), Presence::Present(rule)) if payload.command == "object.vector.batch" && owner.valid() => {
                Some((owner, crate::object_document::OwnerRule::parse(&rule).ok_or(DispatchErrorCode::InvalidRequest)?))
            }
            _ => return Err(DispatchErrorCode::InvalidRequest),
        };
        let mut rebakes: Vec<batch_ops::rebake::Rebake> = Vec::new();
        let mut recoloured = None;
        let mut edit = match (
            payload.command.as_str(),
            payload.record,
            payload.stable_target,
            payload.mask_edit,
        ) {
            ("object.vector.createMany", Presence::Missing, Presence::Missing, Presence::Missing) => {
                let Presence::Present(records) = payload.records else {
                    return Err(DispatchErrorCode::InvalidRequest);
                };
                create_many(base, revision, records, placement, trim, copy_key)?
            }
            (
                "object.vector.create",
                Presence::Present(record),
                Presence::Missing,
                Presence::Missing,
            ) => create(base, revision, record, placement, trim, copy_key)?,
            (
                "object.vector.replace",
                Presence::Present(record),
                Presence::Missing,
                Presence::Missing,
            ) => replace_in(base, record)?,
            (
                "object.vector.delete",
                Presence::Missing,
                Presence::Present(target),
                Presence::Missing,
            ) => delete_in(base, target)?,
            (
                "object.vector.mask.edit",
                Presence::Missing,
                Presence::Present(target),
                Presence::Present(intent),
            ) => mask_edit::apply(base, target, intent)?,
            ("object.vector.batch", Presence::Missing, Presence::Missing, Presence::Missing) => {
                let Presence::Present(ops) = payload.ops else {
                    return Err(DispatchErrorCode::InvalidRequest);
                };
                let (mut edit, steps) = batch_ops::batch(&origin, base, &context, ops, copy_key, trim, skip_unavailable)?;
                rebakes = steps;
                if let Some((owner, rule)) = &review {
                    // The records the steps wrote: a step's own stroke (never a linked fill, a dab or a regenerated fill,
                    // which the receipt does not name) that is new or differs from the origin.
                    let picked: Vec<ObjectTarget> = edit.document.objects.iter()
                        .filter(|r| edit.stroke_ids.contains(&r.target.stroke_id)
                            && base.objects.iter().find(|b| b.target == r.target).is_none_or(|b| !same_record(b, r)))
                        .map(|r| r.target.clone())
                        .collect();
                    edit.changed |= crate::object_document::apply_review_owner_where(&mut edit.document, owner, *rule, |r| picked.contains(&r.target));
                }
                edit
            }
            ("object.vector.recolour", Presence::Missing, Presence::Missing, Presence::Missing) => {
                let request = payload.recolour.value().ok_or(DispatchErrorCode::InvalidRequest)?;
                let (document, count) = recolour::apply(base, request)?;
                recoloured = Some(count);
                let layer = request.anchor().layer_uid;
                Edit { changed: count > 0, document, kind: VectorEditKind::Recolour, stroke_ids: vec![layer.clone()], stroke_id: layer, skipped: 0 }
            }
            _ => return Err(DispatchErrorCode::InvalidRequest),
        };
        // Mask tags do not move source geometry or invalidate fill provenance; a batch regenerated after each step.
        if edit.changed && !matches!(edit.kind, VectorEditKind::Mask | VectorEditKind::Batch | VectorEditKind::Recolour) {
            let target = target.ok_or(DispatchErrorCode::InvalidRequest)?;
            let scope =
                crate::object_document::object_group_kernels::object_boolean_ops::stack::Scope {
                    context_id: target.context_id,
                    layer_uid: target.layer_uid,
                    frame: target.frame_scope.frame,
                };
            for stroke_id in &edit.stroke_ids {
                edit.document = regenerate(edit.document, &scope, stroke_id, origin.content_revision())
                    .map_err(|error| Self::fill_plan_error(&error))?;
            }
        }
        // The companions are document items, not part of a component's view: they are re-baked against the restored full document,
        // where the anchor and its companion are addressed by their full target (context id included).
        if view.is_some() {
            edit.document = context::restore(edit.document, origin.document(), &context)?;
        }
        ObjectSnapshot::validate_drawing(&edit.document)
            .map_err(|_| DispatchErrorCode::InvalidRequest)?;
        let project = if rebakes.is_empty() || !edit.changed {
            None
        } else {
            Some(batch_ops::rebake::apply(&origin, edit.document.clone(), &rebakes)?)
        };
        Ok(PreparedVectorEdit {
            origin,
            project,
            document: edit.document,
            result: VectorEditResult {
                kind: edit.kind,
                stroke_id: edit.stroke_id,
                stroke_ids: edit.stroke_ids,
                applied: edit.changed,
                skipped: edit.skipped,
                recoloured,
            },
        })
    }

    /// Publish a sealed candidate if and only if the origin pins (instance, document, snapshot, content
    /// revision) still match the current head. An exact no-op returns the unchanged head revision.
    pub(crate) fn commit_vector_edit(
        &mut self,
        candidate: PreparedVectorEdit,
    ) -> Result<u64, DispatchErrorCode> {
        let current = self.current_snapshot();
        if candidate.origin.instance_id() != current.instance_id() {
            return Err(DispatchErrorCode::WrongInstance);
        }
        if candidate.origin.document_id() != current.document_id() {
            return Err(DispatchErrorCode::WrongDocument);
        }
        if candidate.origin.snapshot_id() != current.snapshot_id()
            || candidate.origin.content_revision() != current.content_revision()
        {
            return Err(DispatchErrorCode::StaleRevision);
        }
        if !candidate.result.applied {
            return Ok(self.content_revision());
        }
        // A re-baked companion publishes with its image: the one candidate project is the revision.
        match candidate.project {
            Some(project) => self.revisions.publish_tween_resources(project),
            None => self.revisions.publish(candidate.document),
        }
        .map_err(|_| DispatchErrorCode::Unavailable)
    }
}

#[cfg(all(test, feature = "application", feature = "project_media_codec"))]
#[path = "../tests/object_vector_edit.rs"]
mod tests;
