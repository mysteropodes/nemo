//! Rive branch of the pinned object export (#2357): the Lottie branch's owner guards, Solo view,
//! Motion exposure and session bookkeeping (`native_object_lottie_export.rs`), with the Rive Editor
//! in place of a staged file. Frame rate and background are read by the engine from the pinned
//! snapshot; the caller names the artboard and lends the cancel signal.
//! The Motion control holds one 32-frame batch of unfinalized reads, so a longer range is read in
//! batches: the caller finalizes Motion between them and keeps the engine's carry of read frames.
//! The batch that ends the range returns the planned conversation, which holds nothing of the owner:
//! the caller drives it off the main thread. The owner keeps no Rive receipt after the editor (it
//! stages nothing); a job that ends before the editor is retained as the Lottie branch retains it.
use crate::native_dispatch::NativeObjectHost;
use native_engine::{
    application::prepare_object_motion_exposure_frame_for_control,
    export_job::{
        plan_pinned_object_rive, ObjectHostExportRequest, ObjectRiveExportStep, RiveCarry,
        MAX_OBJECT_EXPORT_FRAMES, MAX_OBJECT_RIVE_FRAMES,
    },
    object_frame_packet::ObjectFrameSelector,
    object_render_scene::{
        prepare_object_composition, prepare_object_paint_plan, prepare_object_render_scene,
    },
    scheduler::{ObjectSchedulePins, ObjectScheduleScope, OutputSpec},
};

impl NativeObjectHost {
    /// One Rive animation covers a whole work area up to the engine job's own frame cap.
    pub(crate) const MAX_RIVE_EXPORT_FRAMES: usize = MAX_OBJECT_RIVE_FRAMES;
    /// The total bytes sent to the editor (tool names and JSON arguments): the Lottie file budget,
    /// since the editor receives about the same shapes and keyframes the Lottie file holds.
    pub(crate) const MAX_RIVE_EXPORT_BYTES: usize = 64 * 1024 * 1024;

    /// Reads `frames`, the batch of `range` (first and last frame) right after the frames `carry`
    /// holds. The batch that ends the range returns the conversation to drive; an earlier one leaves
    /// a `Running` receipt. `cancelled` is asked before each frame.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn plan_pinned_object_rive(
        &mut self,
        expected: &ObjectFrameSelector<'_>,
        frames: &[u32],
        (start, end): (u32, u32),
        carry: &mut RiveCarry,
        request_id: String,
        target: String,
        output: OutputSpec,
        maximum_encoded_bytes: usize,
        artboard_name: String,
        cancelled: impl FnMut() -> bool,
    ) -> Result<ObjectRiveExportStep, String> {
        if self.released.is_some()
            || self
                .object_export
                .as_ref()
                .is_some_and(|session| !session.permits_next(&request_id))
        {
            return Err("native object export session is unavailable".into());
        }
        if expected.instance_id != self.history.instance_id()
            || expected.document_id != self.history.document_id()
            || expected.content_revision != self.history.content_revision()
        {
            return Err("native object export owner is stale".into());
        }
        let snapshot = self
            .history
            .acquire_snapshot(expected.content_revision)
            .ok_or("native object export snapshot is unavailable")?;
        // Bound the exact original request before any guest or editor work.
        if frames.is_empty()
            || frames.len() > MAX_OBJECT_EXPORT_FRAMES
            || frames.first() != Some(&expected.frame)
            || frames
                .windows(2)
                .any(|pair| pair[0].checked_add(1) != Some(pair[1]))
            || u64::from(expected.frame) != u64::from(start) + carry.read() as u64
            || frames[frames.len() - 1] > end
            || u64::from(end) - u64::from(start) >= Self::MAX_RIVE_EXPORT_FRAMES as u64
        {
            return Err("native Rive export frames must be one bounded contiguous range".into());
        }
        let through = frames[frames.len() - 1];
        let _solo_view = native_engine::object_frame_packet::solo_view::enter(
            expected.context_id,
            &self.preview.export_solo,
        );
        let session_request_id = request_id.clone();
        let solo = self.preview.export_solo.clone();
        let host = ObjectHostExportRequest {
            request_id,
            target,
            pins: ObjectSchedulePins {
                instance_id: expected.instance_id.into(),
                document_id: expected.document_id.into(),
                content_revision: expected.content_revision,
                document_snapshot_id: expected.document_snapshot_id.into(),
                context_id: expected.context_id.into(),
                frame: start,
                scope: ObjectScheduleScope::Authored,
            },
            output,
            maximum_encoded_bytes,
        };
        let (scheduler, motion_control) = self.preview.export_frame_ports()?;
        // As in the Lottie branch, every frame of the batch is visited before the job, so a frame
        // whose Motion effects await the owner's finalization refuses the whole batch here with
        // `carry` untouched, and the caller retries the batch once they are finalized.
        let mut witness_for = |frame| {
            let selector = ObjectFrameSelector {
                frame,
                ..expected.clone()
            };
            let packet = prepare_object_motion_exposure_frame_for_control(
                &self.history,
                &snapshot,
                &selector,
                motion_control,
            )
            .map_err(|error| format!("object export selector: {error}"))?;
            let scene = prepare_object_render_scene(&packet, &selector)
                .map_err(|error| format!("object export scene: {error:?}"))?;
            let plan = prepare_object_paint_plan(&scene, &selector)
                .map_err(|error| format!("object export paint: {error:?}"))?;
            prepare_object_composition(&plan, &selector)
                .map_err(|error| format!("object export witness: {error:?}"))?
                .with_export_solo(&solo)
                .map_err(|error| format!("object export solo layers: {error:?}"))
        };
        let mut prepared = std::collections::BTreeMap::new();
        let mut refusal = None;
        for &frame in frames {
            match witness_for(frame) {
                Ok(witness) => {
                    prepared.insert(frame, witness);
                }
                Err(error) => {
                    refusal.get_or_insert(error);
                }
            }
        }
        if let Some(error) = refusal {
            return Err(error);
        }
        let witness_for = |frame| {
            let consumed = || "object export witness already consumed".to_owned();
            prepared.remove(&frame).ok_or_else(consumed)
        };
        let step = plan_pinned_object_rive(
            &self.history,
            scheduler,
            host,
            (through, end),
            artboard_name,
            carry,
            witness_for,
            cancelled,
        );
        if let ObjectRiveExportStep::Settled(outcome) = &step {
            self.retain_vector_export(session_request_id, &outcome.host);
        }
        Ok(step)
    }
}

#[cfg(test)]
#[path = "native_object_rive_export_tests.rs"]
mod tests;
