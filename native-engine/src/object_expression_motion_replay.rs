//! Pure frame reconstruction and original owner-control read collection.
use crate::evaluation::object_component_kernels::object_context_admission::admit_frame_context;
use crate::history::NativeObjectHistory;
use crate::commands::ObjectFillOwner;
use crate::object_document::{ExpressionHolder, FrameScopeKind};
use crate::object_expression_runtime::motion_frame::commit::{
    add_disable, batch_limit, disable_targets, same_source, selector_matches, ObjectMotionFrameControl, RecordedFrame,
};
use crate::object_expression_runtime::motion_frame::{motion_limits, verify, EvaluatedMotion};
use crate::object_frame_packet::{ObjectFrameError, ObjectFramePacket, ObjectFrameSelector};
use crate::revision::ObjectSnapshot;

pub(super) fn replay(
    owner: &NativeObjectHistory,
    snapshot: &ObjectSnapshot,
    selector: &ObjectFrameSelector<'_>,
    record: &RecordedFrame,
) -> Result<ObjectFramePacket, String> {
    verify(owner, snapshot).map_err(|error| format!("Motion replay owner: {error:?}"))?;
    if !selector_matches(snapshot, selector)
        || !record.matches(snapshot, selector)
        || !record.candidate
    {
        return Err(format!(
            "Motion replay source/frame unavailable: {}",
            record.reason
        ));
    }
    let mut motion = EvaluatedMotion::new(
        owner,
        snapshot,
        selector.context_id,
        f64::from(selector.frame),
        motion_limits()?,
    );
    motion.replay = Some(&record.effects);
    let packet =
        crate::object_frame_packet::duplicators::prepare_with_motion(snapshot, selector, &motion)
            .map_err(|error| format!("Motion replay frame: {error:?}"))?;
    if motion.replay_cursor.get() != record.effects.len() {
        return Err("Motion replay did not consume the exact retained numeric sequence".into());
    }
    verify(owner, snapshot).map_err(|error| format!("Motion replay retirement: {error:?}"))?;
    Ok(packet)
}

/// Pure existing-source fallback, for the host's already-admitted pending-proof
/// preview only. No guest, revision, diagnostic publication or receipt draining.
pub fn prepare_object_motion_fallback_frame_for_control(
    owner: &NativeObjectHistory,
    snapshot: &ObjectSnapshot,
    selector: &ObjectFrameSelector<'_>,
    control: &ObjectMotionFrameControl,
) -> Result<ObjectFramePacket, String> {
    let record = control
        .pending
        .iter()
        .chain(&control.ready)
        .find(|record| record.matches(snapshot, selector))
        .ok_or("Motion fallback frame was not visited by this retained read")?;
    replay(owner, snapshot, selector, record)
}

/// One frame's evaluation. It is values only: the effects it captured reach a control only when that control admits the
/// same source and frame.
#[derive(Debug)]
pub(super) struct FrameAhead {
    record: RecordedFrame,
    prepared: Result<ObjectFramePacket, ObjectFrameError>,
    /// The frame of a held edit: its document is never committed, so its effects have nothing to be finalized on.
    held: bool,
}

/// The expressions that ran out of time in the held pictures of one committed revision. The committed frame would disable them
/// (`finalize_object_motion_frame_effects_for_owner`); a drag does that in its transient documents only, and once found there
/// they are not run to their limit again for each picture.
#[derive(Debug, Default)]
pub(super) struct HeldTimeouts {
    over: String,
    targets: Vec<(ExpressionHolder, String)>,
}

/// A frame may be evaluated ahead of the owner turn that presents it, on a worker thread, so that the thread that owns the
/// surface does not spend that time. The evaluation travels in a control of its own until the owner's control adopts it.
impl ObjectMotionFrameControl {
    /// Evaluate one frame against an exact live owner snapshot without changing anything. A frame it refuses is kept with its
    /// effects, so that no expression runs a second time only to be refused again: the evaluation reads that snapshot alone.
    /// `None` leaves the frame to the presenting turn; so does one this control already holds, which that turn only replays.
    pub fn evaluate_ahead(
        &self,
        owner: &NativeObjectHistory,
        snapshot: &ObjectSnapshot,
        selector: &ObjectFrameSelector<'_>,
    ) -> Option<Self> {
        verify(owner, snapshot).ok()?;
        let held = self.pending.iter().chain(&self.ready);
        if !selector_matches(snapshot, selector)
            || held
                .into_iter()
                .any(|record| record.matches(snapshot, selector))
        {
            return None;
        }
        Some(Self {
            ahead: Some(evaluate(owner, snapshot, selector).ok()?),
            ..Self::default()
        })
    }
    /// Evaluate one frame of `held`, the transient owner of an edit held over the revision `over`, as the release will show it once
    /// its Motion effects are finalized: an expression that fails gives its fallback value, one that runs out of time is disabled in
    /// `held`. The edit may leave `held` at a newer snapshot, which is the one evaluated. This control only remembers the timeouts.
    pub fn evaluate_held(
        &mut self,
        over: &ObjectSnapshot,
        held: &mut NativeObjectHistory,
        context_id: &str,
        scope_kind: FrameScopeKind,
        frame: u32,
    ) -> Result<Self, String> {
        let known = &mut self.held_timeouts;
        if known.over != over.snapshot_id() {
            *known = HeldTimeouts {
                over: over.snapshot_id().to_owned(),
                targets: Vec::new(),
            };
        }
        disable(held, &known.targets)?;
        let mut ahead = evaluate_current(held, context_id, scope_kind.clone(), frame)?;
        let found = disable_targets(std::slice::from_ref(&ahead.record))?;
        if !found.is_empty() {
            disable(held, &found)?;
            for (target, property) in &found {
                add_disable(&mut known.targets, target, property);
            }
            ahead = evaluate_current(held, context_id, scope_kind, frame)?;
        }
        ahead.held = true;
        Ok(Self {
            ahead: Some(ahead),
            ..Self::default()
        })
    }
    /// The frame evaluated ahead, for work derived from it that is equally pure; `None` when that frame was refused.
    pub fn ahead_packet(&self) -> Option<&ObjectFramePacket> {
        self.ahead.as_ref()?.prepared.as_ref().ok()
    }
    /// Offer another control's evaluation to this one's next preparation, which takes it only for its exact source and frame.
    pub fn adopt_ahead(&mut self, other: Self) {
        self.ahead = other.ahead;
    }
    /// Drop an evaluation nothing took; true when there was one.
    pub fn retire_ahead(&mut self) -> bool {
        self.ahead.take().is_some()
    }
}

fn disable(
    held: &mut NativeObjectHistory,
    targets: &[(ExpressionHolder, String)],
) -> Result<(), String> {
    if targets.is_empty() {
        return Ok(());
    }
    let current = held
        .acquire_snapshot(held.content_revision())
        .ok_or("held Motion snapshot is unavailable")?;
    let (candidate, _) = ObjectFillOwner::prepare_holder_expression_disables(current, targets)
        .map_err(|error| format!("held Motion disable: {error:?}"))?;
    held.commit_property_edit(candidate)
        .map(|_| ())
        .map_err(|error| format!("held Motion disable: {error:?}"))
}

fn evaluate_current(
    held: &NativeObjectHistory,
    context_id: &str,
    scope_kind: FrameScopeKind,
    frame: u32,
) -> Result<FrameAhead, String> {
    let snapshot = held
        .acquire_snapshot(held.content_revision())
        .ok_or("held Motion snapshot is unavailable")?;
    let selector = ObjectFrameSelector {
        instance_id: snapshot.instance_id(),
        document_id: snapshot.document_id(),
        content_revision: snapshot.content_revision(),
        document_snapshot_id: snapshot.snapshot_id(),
        context_id,
        scope_kind,
        frame,
    };
    evaluate(held, &snapshot, &selector)
}

fn evaluate(
    owner: &NativeObjectHistory,
    snapshot: &ObjectSnapshot,
    selector: &ObjectFrameSelector<'_>,
) -> Result<FrameAhead, String> {
    let mut motion = EvaluatedMotion::new(
        owner,
        snapshot,
        selector.context_id,
        f64::from(selector.frame),
        motion_limits()?,
    );
    motion.capture_all = true;
    let prepared =
        crate::object_frame_packet::duplicators::prepare_with_motion(snapshot, selector, &motion);
    let current = verify(owner, snapshot);
    let refusal = motion.refusal.into_inner();
    let effects = motion.effects.into_inner();
    let candidate = prepared.is_ok() && current.is_ok() && refusal.is_none();
    let reason = format!(
        "Motion effects await owner finalization: frame {}; refusal={refusal:?}; frame={:?}; owner={current:?}; effects={effects:?}",
        selector.frame, prepared.as_ref().err(),
    );
    if effects.is_empty() && !candidate {
        current.map_err(|error| format!("Motion control retirement: {error:?}"))?;
    }
    Ok(FrameAhead {
        record: RecordedFrame {
            origin: snapshot.clone(),
            source: snapshot.clone(),
            context: selector.context_id.to_owned(),
            scope: selector.scope_kind.clone(),
            frame: selector.frame,
            effects,
            candidate,
            reason,
        },
        prepared,
        held: false,
    })
}

/// The actual host prepares every original request frame before staging output.
/// Clean values can paint; non-clean candidates wait for the explicit callback.
pub fn prepare_object_motion_exposure_frame_for_control(
    owner: &NativeObjectHistory,
    snapshot: &ObjectSnapshot,
    selector: &ObjectFrameSelector<'_>,
    control: &mut ObjectMotionFrameControl,
) -> Result<ObjectFramePacket, String> {
    verify(owner, snapshot).map_err(|error| format!("Motion control owner: {error:?}"))?;
    if !selector_matches(snapshot, selector) {
        return Err("Motion control selector does not name the exact owner snapshot".into());
    }
    // Empty captures have no effects to finalize. Retire only their obsolete
    // source cache after exact live-owner admission; every real effect
    // (including successful diagnostic clears) remains pending even if stale.
    if control.committed_without_source.is_none() && admit_frame_context(snapshot, selector).is_ok()
    {
        control.pending.retain(|record| {
            !record.effects.is_empty()
                || record.source.instance_id() != snapshot.instance_id()
                || record.source.document_id() != snapshot.document_id()
                || record.context != selector.context_id
                || record.scope != selector.scope_kind
                || same_source(&record.source, snapshot)
        });
    }
    // Only finalized projections can retire here. Pending effects stay intact.
    control.retire_finalized_diagnostics(snapshot);
    if let Some(record) = control
        .pending
        .iter()
        .find(|record| record.matches(snapshot, selector))
    {
        return if record.non_clean() {
            Err(record.reason.clone())
        } else {
            replay(owner, snapshot, selector, record)
        };
    }
    if let Some(record) = control
        .ready
        .iter()
        .find(|record| record.matches(snapshot, selector))
    {
        return replay(owner, snapshot, selector, record);
    }
    if control.pending.iter().any(|record| {
        !same_source(&record.source, snapshot)
            || record.context != selector.context_id
            || record.scope != selector.scope_kind
    }) {
        return Err(
            "Motion control retains unresolved effects from a different source/context".into(),
        );
    }
    if control.pending.len() >= batch_limit() {
        return Err("Motion control exceeds the existing original frame-batch bound".into());
    }
    // These receipts already committed. Starting a different read may retire
    // their numeric cache; its transient diagnostic ledger remains at the owner.
    if control.pending.is_empty() {
        control.ready.clear();
    }
    // One evaluated ahead of this turn is spent only by its exact source and frame.
    let ahead = control
        .ahead
        .take_if(|ahead| ahead.record.matches(snapshot, selector));
    let FrameAhead {
        record,
        prepared,
        held,
    } = match ahead {
        Some(ahead) => ahead,
        None => evaluate(owner, snapshot, selector)?,
    };
    if record.effects.is_empty() && !record.candidate {
        return prepared.map_err(|error| format!("Motion control frame: {error:?}"));
    }
    if held && record.candidate {
        control.ready.push(record);
        return prepared.map_err(|error| format!("Motion control frame: {error:?}"));
    }
    let refused = !record.candidate || record.non_clean();
    let message = record.reason.clone();
    control.pending.push(record);
    if refused {
        Err(message)
    } else {
        prepared.map_err(|error| format!("Motion control frame: {error:?}"))
    }
}
