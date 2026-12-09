//! Lottie branch of the pinned object export (#2357): the same owner guards, Solo view, Motion
//! exposure and session bookkeeping as the SVG branch in `native_object_export.rs`, with one
//! difference in shape: the frames are one contiguous range and the engine job publishes a single
//! `animation.json`. Frame rate and background are read by the engine from the pinned snapshot.
//! No media preflight: the Lottie writer drops video frames, as the baseline writer does.
use crate::native_dispatch::NativeObjectHost;
use native_engine::{
    application::prepare_object_motion_exposure_frame_for_control,
    export_job::{
        export_pinned_object_lottie, ObjectHostExportOutcome, ObjectHostExportRequest,
        StagedArtifactPort,
    },
    object_frame_packet::ObjectFrameSelector,
    object_render_scene::{
        prepare_object_composition, prepare_object_paint_plan, prepare_object_render_scene,
    },
    scheduler::{ObjectSchedulePins, ObjectScheduleScope, OutputSpec},
};

impl NativeObjectHost {
    pub(crate) fn export_pinned_object_lottie<P: StagedArtifactPort>(
        &mut self,
        expected: &ObjectFrameSelector<'_>,
        frames: &[u32],
        request_id: String,
        target: String,
        output: OutputSpec,
        maximum_encoded_bytes: usize,
        include_shadow_guides: bool,
        port: &mut P,
    ) -> Result<ObjectHostExportOutcome, String> {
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
        // Bound the exact original request before any guest or artifact work.
        if frames.is_empty()
            || frames.len() > native_engine::export_job::MAX_OBJECT_EXPORT_FRAMES
            || frames.first() != Some(&expected.frame)
            || frames
                .windows(2)
                .any(|pair| pair[0].checked_add(1) != Some(pair[1]))
        {
            return Err("native Lottie export frames must be one bounded contiguous range".into());
        }
        let end = frames[frames.len() - 1];
        let _solo_view = native_engine::object_frame_packet::solo_view::enter(
            expected.context_id,
            &self.preview.export_solo,
        );
        let session_request_id = request_id.clone();
        let solo = self.preview.export_solo.clone();
        let request = ObjectHostExportRequest {
            request_id,
            target,
            pins: ObjectSchedulePins {
                instance_id: expected.instance_id.into(),
                document_id: expected.document_id.into(),
                content_revision: expected.content_revision,
                document_snapshot_id: expected.document_snapshot_id.into(),
                context_id: expected.context_id.into(),
                frame: expected.frame,
                scope: ObjectScheduleScope::Authored,
            },
            output,
            maximum_encoded_bytes,
        };
        let (scheduler, motion_control) = self.preview.export_frame_ports()?;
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
        // Visit every requested Motion frame once before staging, as the SVG branch does.
        let mut prepared = std::collections::BTreeMap::new();
        let mut refusal = None;
        for &frame in frames {
            match witness_for(frame) {
                Ok(witness) => {
                    prepared.insert(frame, witness);
                }
                Err(error) => {
                    if refusal.is_none() {
                        refusal = Some(error);
                    }
                }
            }
        }
        if let Some(error) = refusal {
            return Err(error);
        }
        let witnesses = |frame| {
            prepared
                .remove(&frame)
                .ok_or_else(|| "object export witness already consumed".into())
        };
        let outcome = export_pinned_object_lottie(
            &self.history,
            scheduler,
            port,
            request,
            end,
            include_shadow_guides,
            witnesses,
            || false,
        );
        if !outcome.release.receipts.is_empty() || !outcome.release.cleanup_complete {
            self.object_export = Some(super::ObjectExportSession {
                request_id: session_request_id,
                reconciliation: outcome.release.clone(),
                media: None,
            });
        }
        Ok(outcome)
    }
}

#[cfg(test)]
#[path = "native_object_lottie_export_tests.rs"]
mod tests;
