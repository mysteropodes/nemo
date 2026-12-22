//! Private synchronous application route; no transport or capability activation.
use crate::application_mcp::ApplicationMcp;
use crate::native_dispatch::{NativeObjectHost, ObjectPreviewAhead};
use native_engine::{
    compositor::Compositor,
    desktop_viewport::{DesktopViewportHost, PresentationReceipt, SurfacePort},
    history::{HeldSteps, NativeObjectHistory},
    object_frame_packet::ObjectFrameSelector,
    scheduler::OutputSpec,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{atomic::Ordering, Arc, Mutex, PoisonError};

/// The command the release of a drag will send, unsent. A drag over a selection sends its steps once, under a `selection` key,
/// each with `matrix: [n]` in place of its matrix; every later move sends the key and the matrices alone.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HeldEdit {
    pub(crate) operation: String,
    #[serde(default)]
    payload: Value,
    #[serde(default)]
    selection: Option<HeldSelection>,
    /// The steps `HeldSelections::complete` found for the selection.
    #[serde(skip)]
    steps: Option<Arc<SelectionSteps>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HeldSelection {
    key: String,
    matrices: Vec<[f64; 6]>,
}
/// The steps of one drag over a selection, and which of them takes which matrix of a move.
struct SelectionSteps {
    key: String,
    payload: Value,
    named: Vec<(usize, usize)>,
    /// As the document's owner read them for the first picture it drew: the later ones start there.
    read: Mutex<Option<HeldSteps>>,
}
impl HeldEdit {
    /// What a request may add for its held edit: as many bytes as the command itself may have, a selection's being the largest.
    pub(crate) const MAX_BYTES: usize = 5_246_976;
    const MAX_COMMAND_BYTES: usize = 65_536;

    pub(crate) fn allowance(held: Option<&Value>) -> usize {
        match held {
            Some(held) if held.get("selection").is_some_and(Value::is_object) => Self::MAX_BYTES,
            Some(held) if held.is_object() => Self::MAX_COMMAND_BYTES,
            _ => 0,
        }
    }
    pub(crate) fn is_admitted(&self, bounded_id: impl Fn(&str) -> bool) -> bool {
        let selection = self.selection.as_ref();
        bounded_id(&self.operation)
            && selection.is_none_or(|selection| bounded_id(&selection.key))
            && (self.payload.is_object() || (selection.is_some() && self.payload.is_null()))
    }
    /// The payload the release sends for this move.
    pub(crate) fn payload(&self) -> Value {
        match (&self.steps, &self.selection) {
            (Some(steps), Some(selection)) => steps.with(&selection.matrices),
            _ => self.payload.clone(),
        }
    }
    /// What this command would leave of the current revision, in a transient owner.
    pub(crate) fn over(&self, history: &NativeObjectHistory) -> Result<NativeObjectHistory, String> {
        let (Some(steps), Some(selection)) = (&self.steps, &self.selection) else {
            return history.held_edit(&self.operation, self.payload());
        };
        let mut read = steps.read.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(read) = read.as_ref().filter(|read| history.held_steps_stand(read)) {
            return history.held_steps_edit(read, &selection.matrices);
        }
        // The first picture runs the command in full, as its release does.
        let payload = self.payload();
        let next = history.held_steps(&payload, &steps.named);
        let held = history.held_edit(&self.operation, payload)?;
        *read = next;
        Ok(held)
    }
}
impl SelectionSteps {
    /// `None` when a step has a matrix that does not name one of the move.
    fn read(key: &str, payload: Value) -> Option<Self> {
        let mut named = Vec::new();
        let steps = payload.get("ops").and_then(Value::as_array);
        for (at, step) in steps.into_iter().flatten().enumerate() {
            if let Some(matrix) = step.get("matrix") {
                let [matrix] = matrix.as_array()?.as_slice() else {
                    return None;
                };
                named.push((at, usize::try_from(matrix.as_u64()?).ok()?));
            }
        }
        Some(Self {
            key: key.to_owned(),
            payload,
            named,
            read: Mutex::default(),
        })
    }
    fn with(&self, matrices: &[[f64; 6]]) -> Value {
        let mut payload = self.payload.clone();
        for (at, matrix) in &self.named {
            payload["ops"][*at]["matrix"] = json!(matrices[*matrix]);
        }
        payload
    }
}

/// The steps of the selection a drag holds. One window drags one selection at a time, and an ordinary preview ends its drag.
#[derive(Default)]
pub(crate) struct HeldSelections(Mutex<Option<Arc<SelectionSteps>>>);
impl HeldSelections {
    /// Give a held edit over a selection the steps its drag sent, or say why not as an error code. Steps are kept whatever becomes
    /// of the picture they came for.
    pub(crate) fn complete(&self, held: Option<&mut HeldEdit>) -> Result<(), &'static str> {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(held) = held else {
            *kept = None;
            return Ok(());
        };
        let Some(selection) = &held.selection else {
            return Ok(());
        };
        if held.payload.is_object() {
            *kept = None;
            let steps = SelectionSteps::read(&selection.key, held.payload.take());
            *kept = Some(Arc::new(steps.ok_or("invalid_request")?));
        }
        let steps = kept
            .as_ref()
            .filter(|steps| steps.key == selection.key)
            .ok_or("held_selection_missing")?;
        if steps.named.iter().any(|(_, matrix)| *matrix >= selection.matrices.len()) {
            return Err("invalid_request");
        }
        held.steps = Some(Arc::clone(steps));
        Ok(())
    }
}

impl ApplicationMcp {
    /// How many commands any client has asked for. A held picture that meets a new one on its way is not drawn: the command would wait
    /// for it, and it shows a value that the command, the release of its drag most often, replaces.
    pub(crate) fn commands_asked(&self) -> u64 {
        self.revisions.2.load(Ordering::Relaxed)
    }
    /// The later desktop adapter must supply its original GPU and viewport on
    /// the main thread. The native owner and revision barrier remain locked for
    /// the full borrowed presentation; no owner reference or raw pixels escape.
    pub(crate) fn present_object_preview<P: SurfacePort>(
        &self,
        lifecycle_generation: u64,
        expected: &ObjectFrameSelector<'_>,
        output: OutputSpec,
        compositor: &mut Compositor,
        viewport: &mut DesktopViewportHost<P>,
    ) -> Result<PresentationReceipt, String> {
        self.with_object_preview_owner(lifecycle_generation, expected, |owner| {
            owner.present_object_preview(expected, output, compositor, viewport)
        })
    }

    /// Admission and the callback share the original native/revision guards.
    /// A main-thread adapter may obtain its original target only inside here.
    pub(crate) fn with_object_preview_owner<T>(
        &self,
        lifecycle_generation: u64,
        expected: &ObjectFrameSelector<'_>,
        operation: impl FnOnce(&mut NativeObjectHost) -> Result<T, String>,
    ) -> Result<T, String> {
        self.with_object_preview_owner_for_preview(lifecycle_generation, expected, None, operation)
    }

    /// Evaluate a preview's frame before its presenting turn, from any thread, on the document as the unsent command `held`
    /// would leave it when a drag holds one. It holds the native owner only while it evaluates, admits nothing and commits
    /// nothing: the presenting turn repeats every check and evaluates the frame itself whenever this returns `None` or the
    /// document moved in between.
    pub(crate) fn object_preview_ahead(
        &self,
        lifecycle_generation: u64,
        expected: &ObjectFrameSelector<'_>,
        held: Option<&HeldEdit>,
    ) -> Option<ObjectPreviewAhead> {
        let mut authority = self.native.lock().ok()?;
        let owner = authority
            .active_mut(lifecycle_generation)
            .ok()?
            .as_any_mut()
            .downcast_mut::<NativeObjectHost>()?;
        // An unwind here must not poison the shared application lock; the presenting turn meets it again and reports it.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            owner.evaluate_object_preview_ahead(expected, held)
        }))
        .ok()
        .flatten()
    }

    /// Only the private desktop preview route supplies this exact pending-event
    /// proof. All other owner consumers use the strict ordinary route above.
    pub(crate) fn with_object_preview_owner_for_preview<T>(
        &self,
        lifecycle_generation: u64,
        expected: &ObjectFrameSelector<'_>,
        revision_sync: Option<(&str, &serde_json::Value)>,
        operation: impl FnOnce(&mut NativeObjectHost) -> Result<T, String>,
    ) -> Result<T, String> {
        self.with_object_read_owner(
            lifecycle_generation,
            expected,
            &[expected.frame],
            revision_sync,
            operation,
        )
    }

    /// A bounded export can replay its first frame from the finalized cache
    /// while capturing later frames. Reserve the actual pending effects from
    /// its whole admitted frame set, not only the first-frame selector.
    pub(crate) fn with_object_export_owner<T>(
        &self,
        lifecycle_generation: u64,
        expected: &ObjectFrameSelector<'_>,
        frames: &[u32],
        operation: impl FnOnce(&mut NativeObjectHost) -> Result<T, String>,
    ) -> Result<T, String> {
        if frames.is_empty()
            || frames.len() > native_engine::export_job::MAX_OBJECT_EXPORT_FRAMES
            || frames.first() != Some(&expected.frame)
            || frames.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return Err("native object export owner frames are invalid".into());
        }
        self.with_object_read_owner(lifecycle_generation, expected, frames, None, operation)
    }

    fn with_object_read_owner<T>(
        &self,
        lifecycle_generation: u64,
        expected: &ObjectFrameSelector<'_>,
        requested_frames: &[u32],
        revision_sync: Option<(&str, &serde_json::Value)>,
        operation: impl FnOnce(&mut NativeObjectHost) -> Result<T, String>,
    ) -> Result<T, String> {
        if expected.instance_id != self.instance_id() {
            return Err("object preview application instance is stale".into());
        }
        // Match the existing dispatcher/control lock order. Neither guard may
        // be dropped between admission and the synchronous consumer call.
        let mut authority = self
            .native
            .lock()
            .map_err(|_| "native application lock unavailable")?;
        if authority.active_generation()? != lifecycle_generation {
            return Err("object preview lifecycle generation is stale".into());
        }
        let application = authority.active_mut(lifecycle_generation)?;
        if application.instance_id() != expected.instance_id
            || application.document_id() != expected.document_id
            || application.content_revision() != expected.content_revision
            || !application.object_client_available()
        {
            return Err("object preview requires the current original object owner".into());
        }
        let mut revisions = self
            .revisions
            .0
            .lock()
            .map_err(|_| "native revision lock unavailable")?;
        revisions.reconcile(lifecycle_generation, application.document_id());
        if let Some(pending) = revisions.pending.as_ref() {
            let exact_subscriber_preview = revision_sync.is_some_and(|(subscription_id, event)| {
                let exact_event = serde_json::to_value(&pending.event)
                    .ok()
                    .is_some_and(|pending_event| pending_event == *event);
                !pending.failed
                    && !pending.acknowledged
                    && pending.sender.is_some()
                    && revisions.subscriber.as_ref().is_some_and(|subscriber| {
                        subscriber.subscription_id == subscription_id
                            && subscriber.instance_id == expected.instance_id
                            && subscriber.document_id == expected.document_id
                            && subscriber.lifecycle_generation == lifecycle_generation
                    })
                    && exact_event
                    && pending.event.to_revision == expected.content_revision
            });
            if !exact_subscriber_preview {
                return Err("native revision synchronization is pending or indeterminate; preview was not dispatched".into());
            }
        } else if revision_sync.is_some() {
            return Err("native revision preview proof has no pending event".into());
        }
        revisions.admit_motion_read(lifecycle_generation, expected, revision_sync.is_some())?;
        let owner = application
            .as_any_mut()
            .downcast_mut::<NativeObjectHost>()
            .ok_or("object preview requires the original native object owner")?;
        // B2B checkpoints pending work before calling SurfacePort. Catch only
        // this consumer unwind so its debt remains releasable without poisoning
        // either shared application lock. No success receipt is synthesized.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| operation(owner)))
            .unwrap_or_else(|_| {
                Err("native object preview panicked; owner cleanup is required".into())
            });
        let frames = owner.pending_object_motion_frames();
        if frames.iter().any(|frame| requested_frames.contains(frame))
            && owner.matches_project_snapshot(expected.document_snapshot_id)
        {
            revisions.reserve_motion(
                lifecycle_generation,
                expected,
                frames,
                owner.object_motion_requires_revision(),
            )?;
        }
        let publish_diagnostics = result.is_ok() && !owner.object_motion_requires_revision();
        drop(revisions);
        drop(authority);
        // Successful proof reads must publish real clears/errors before their
        // R1 preview resolves. This seal cannot mutate history or revision.
        if publish_diagnostics {
            self.seal_object_motion_diagnostics()?;
        }
        result
    }
    #[cfg(test)]
    pub(crate) fn preview_locks_held_for_test(&self) -> bool {
        matches!(
            self.native.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        ) && matches!(
            self.revisions.0.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        )
    }
    #[cfg(test)]
    pub(crate) fn external_object_preview_for_test(
        &self,
        raw: &str,
    ) -> Result<
        (
            nemo_mcp::contract::NativeApplicationResponse,
            Option<(serde_json::Value, tokio::sync::oneshot::Receiver<()>)>,
        ),
        String,
    > {
        let delivery = self.revisions.dispatch_object(
            self.instance_id(),
            &self.native,
            crate::application_mcp::object_client::admit_raw(raw)?,
            true,
        )?;
        let notification = delivery.notification.map(|(event, receiver)| {
            (
                serde_json::to_value(event).expect("revision event is serializable"),
                receiver,
            )
        });
        Ok((delivery.response, notification))
    }
    #[cfg(test)]
    pub(crate) fn settle_object_preview_for_test(
        &self,
        event: serde_json::Value,
        acknowledged: bool,
    ) -> bool {
        let event = serde_json::from_value(event).expect("actual emitted revision event");
        self.revisions.settle(&self.native, &event, acknowledged)
    }
}

#[cfg(test)]
#[path = "native_object_preview_route_tests.rs"]
mod tests;
