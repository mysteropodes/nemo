//! #2256: a layer-lifecycle kernel inside a declared component (delete, duplicate, reorder), and the receipt code of a kernel refusal.
use crate::commands::object_fill_owner::object_context_projection::{embed, project};
use crate::object_document::object_group_kernels::object_layer_lifecycle_plan::{
    LifecycleError, LifecyclePlan,
};
use crate::object_document::ObjectDocument;
use crate::object_snapshot::ObjectSnapshot;
use crate::request_receipts::DispatchErrorCode;

/// Run a lifecycle kernel inside `context`. A declared component is the scene of the unchanged kernel (`project`), and a changed
/// plan is written back into the real document (`embed`); the selection slots, the removed and created uids are the kernel's own.
pub(super) fn plan_in(
    origin: &ObjectSnapshot,
    context: &str,
    kernel: impl FnOnce(&ObjectDocument) -> Result<LifecyclePlan, LifecycleError>,
) -> Result<Result<LifecyclePlan, LifecycleError>, DispatchErrorCode> {
    let view = project(origin.document(), context)?;
    let mut plan = match kernel(&view) {
        Ok(plan) => plan,
        Err(error) => return Ok(Err(error)),
    };
    plan.document = if plan.changed {
        embed(origin.document(), context, &view, plan.document)?
    } else {
        origin.document().clone()
    };
    Ok(Ok(plan))
}

/// How a typed kernel refusal reaches the request-receipt vocabulary.
pub(super) fn refusal_code(error: &LifecycleError) -> DispatchErrorCode {
    match error {
        LifecycleError::UnknownLayer(_) => DispatchErrorCode::NotFound,
        LifecycleError::UnknownMarker { .. } => DispatchErrorCode::NotFound,
        LifecycleError::LastLayer
        | LifecycleError::ParentSelf(_)
        | LifecycleError::ParentCycle { .. }
        | LifecycleError::ParentRefused(_)
        | LifecycleError::LinkSelf(_)
        | LifecycleError::LinkCycle { .. }
        | LifecycleError::LinkRefused(_)
        | LifecycleError::NonFiniteGap
        | LifecycleError::InvalidColor(_)
        | LifecycleError::SourceUnnamed(_) => DispatchErrorCode::InvalidRequest,
        // Admission guarantees every context lists every layer.
        LifecycleError::OrderPlanIncomplete { .. } => DispatchErrorCode::Internal,
        LifecycleError::PoseUnavailable(_)
        | LifecycleError::LinkUnavailable(_)
        | LifecycleError::RevisionOutOfRange
        | LifecycleError::IdUnavailable
        | LifecycleError::TooManyLayers
        | LifecycleError::Policy { .. } => DispatchErrorCode::Unavailable,
    }
}
