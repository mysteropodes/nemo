//! One Rive animation for a frame range of ONE pinned snapshot, built in a running Rive Editor
//! (#2357 G44 job join). The baseline `exportRive` writes no file: it drives the editor over its MCP
//! tools. This job reads the frames exactly as the Lottie job does (admission on the original current
//! owner, every frame scheduled against the one snapshot and read under a live permit, bounded
//! batches with a carried accumulator), plans the range, then holds the editor conversation through
//! the caller's [`RiveEditorPort`]. The job opens no connection itself.
//!
//! The editor is the only external effect and it has no rollback: once one call went out, a refusal,
//! an over-budget call or a cancellation leaves whatever the editor already built (a partial artboard),
//! so such a job ends with the disposition `Indeterminate`. Nothing is staged, so cleanup is never
//! required. The byte budget bounds the total bytes sent to the editor (tool name and JSON arguments),
//! checked before each call; cancellation is asked before each frame and before each editor call.
use crate::export_job::native_media_export::native_media_export_job::declared_resources;
use crate::export_job::native_vector_export::native_vector_export_rive_conversation::{
    ended, ObjectRiveExportStep, ObjectRiveExportStep::Conversation, ObjectRiveExportStep::Settled,
    RiveConversation,
};
use crate::export_job::native_vector_export::native_vector_export_rive::frames::RiveFrames;
use crate::export_job::native_vector_export::native_vector_export_rive::{
    RiveExportError, RiveSpec,
};
use crate::export_job::{
    CleanupReceipt, CleanupStatus, ExportJobError, ExportJobErrorKind,
    ExportReleaseReconciliation, ExternalEffectDisposition, JobReceipt, JobStatus,
    ObjectExportBegin, ObjectHostExportOutcome, ObjectHostExportRequest,
};
use crate::export_job_lifecycle::{invoke, validate_object_begin};
use crate::history::NativeObjectHistory;
use crate::object_render_scene::{
    prepare_scheduled_object_composition_from_witness as prepare, ObjectCompositionWitness,
};
use crate::scheduler::{
    EvaluationKey, FrameFailure, FrameFailureKind, FrameScheduler, ScheduledFrame,
};
use serde_json::{Number, Value};

/// The same bound as the Lottie job: the planner holds every frame's strokes until the range ends.
pub const MAX_OBJECT_RIVE_FRAMES: usize = 1200;

/// One Rive Editor MCP tool call (`riveCall`): the parsed JSON the tool answers, or its refusal.
pub trait RiveEditorPort {
    fn call(&mut self, tool: &str, args: Value) -> Result<Value, String>;
}

/// `host.pins.frame` is the first frame of the range, `host.target` the output handle naming the
/// editor and `host.output` the artboard size; the rest are the document facts the baseline reads.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectRiveExportRequest {
    pub host: ObjectHostExportRequest,
    /// Last frame of the range, inclusive.
    pub end: u32,
    /// Last frame this call reads; `end` unless the host reads the range in bounded batches.
    pub through: u32,
    pub fps: Number,
    pub background: String,
    /// The baseline's `Nemo Export <clock>`; the host reads the clock.
    pub artboard_name: String,
}

/// The job outcome, and the editor's own receipt (`artboardId`, `animationId`, counts) on success.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectRiveExportOutcome {
    pub host: ObjectHostExportOutcome,
    pub editor_reply: Option<Value>,
}

/// The frames earlier batches of one range have read; memory only.
#[derive(Default)]
pub struct RiveCarry(Option<RiveFrames>);
impl From<ObjectRiveExportOutcome> for ObjectRiveExportStep {
    fn from(outcome: ObjectRiveExportOutcome) -> Self {
        Settled(outcome)
    }
}

impl RiveCarry {
    /// How many frames of the range are read: the next batch starts right after them.
    pub fn read(&self) -> usize {
        self.0.as_ref().map_or(0, RiveFrames::read)
    }
}

/// `error.details.reason` of a refused plan.
const PLAN_REFUSED: &str = "rive_plan_refused";

fn refused(error: ExportJobError) -> ObjectRiveExportOutcome {
    ObjectRiveExportOutcome {
        host: ObjectHostExportOutcome {
            receipt: Err(error),
            release: ExportReleaseReconciliation {
                receipts: Vec::new(),
                cleanup_complete: true,
            },
        },
        editor_reply: None,
    }
}
fn invalid(message: impl Into<String>) -> ExportJobError {
    ExportJobError::new(ExportJobErrorKind::InvalidRequest, message)
}

struct Run<'a> {
    scheduler: &'a mut FrameScheduler,
    receipt: JobReceipt,
    work: ScheduledFrame,
    work_active: bool,
}
impl Run<'_> {
    /// Settles the live frame and ends the job; `touched` says whether an editor call went out. Every
    /// code and reason is one the v2 wire admits for a Rive receipt.
    fn end(
        mut self,
        status: JobStatus,
        code: &'static str,
        error: String,
        reason: Option<&str>,
    ) -> ObjectRiveExportOutcome {
        if self.work_active {
            let settled = if status == JobStatus::Failed {
                let failure = FrameFailure::new(FrameFailureKind::Worker, error.clone());
                self.scheduler
                    .fail(self.work.work_id(), failure)
                    .map(|_| ())
            } else {
                self.scheduler.cancel(self.work.work_id()).map(|_| ())
            };
            self.work_active = settled.is_err();
        }
        // Before the conversation no editor call went out.
        let cleanup_complete = !self.work_active;
        ended(self.receipt, status, (code, error, reason), false, cleanup_complete)
    }
}

/// Export frames `request.host.pins.frame ..= request.end` of the pinned snapshot as one Rive
/// animation in the editor behind `editor`: [`plan_object_rive`], then on the call that ends the
/// range [`RiveConversation::drive`] in the same call.
pub fn export_object_rive(
    history: &NativeObjectHistory,
    scheduler: &mut FrameScheduler,
    editor: &mut dyn RiveEditorPort,
    request: ObjectRiveExportRequest,
    carry: &mut RiveCarry,
    witness_for: impl FnMut(u32) -> Result<ObjectCompositionWitness, String>,
    mut cancelled: impl FnMut() -> bool,
) -> ObjectRiveExportOutcome {
    let step = plan_object_rive(
        history,
        scheduler,
        request,
        carry,
        witness_for,
        &mut cancelled,
    );
    match step {
        Settled(outcome) => outcome,
        Conversation(conversation) => conversation.drive(editor, cancelled),
    }
}

/// Reads the frames of `request.host.pins.frame ..= request.end` after those `carry` holds, up to
/// `request.through`; `witness_for` produces the export witness of a frame and `cancelled` is asked
/// before each frame.
///
/// A call that stops before `request.end` only reads and settles `Running`. The call that ends the
/// range plans it, settles its last frame and returns the [`RiveConversation`] to drive, the editor
/// still untouched. A refusal leaves `carry` as it was given; a failed job empties it, abandoning
/// the range.
pub fn plan_object_rive(
    history: &NativeObjectHistory,
    scheduler: &mut FrameScheduler,
    request: ObjectRiveExportRequest,
    carry: &mut RiveCarry,
    mut witness_for: impl FnMut(u32) -> Result<ObjectCompositionWitness, String>,
    mut cancelled: impl FnMut() -> bool,
) -> ObjectRiveExportStep {
    let ObjectRiveExportRequest {
        host,
        end,
        through,
        fps,
        background,
        artboard_name,
    } = request;
    let begin = ObjectExportBegin {
        request_id: host.request_id,
        target: host.target,
        pins: host.pins,
        output: host.output,
        maximum_encoded_bytes: host.maximum_encoded_bytes,
    };
    let snapshot = match validate_object_begin(history, &begin, scheduler) {
        Ok(snapshot) => snapshot,
        Err(error) => return refused(error).into(),
    };
    let start = begin.pins.frame;
    let count = u64::from(end).saturating_sub(u64::from(start)) + 1;
    if end < start || count > MAX_OBJECT_RIVE_FRAMES as u64 {
        return refused(invalid("bounded ascending Rive frame range required")).into();
    }
    if end >= snapshot.document().total_frames() {
        return refused(invalid("source frame is outside the pinned document")).into();
    }
    let output = &begin.output;
    if output.kind() != "frame"
        || output.format() != "rgba8"
        || output.color_interpretation() != "srgb"
        || output.alpha_mode() != "straight"
    {
        return refused(invalid("native object export output is unavailable")).into();
    }
    let bounded = |text: &str| !text.is_empty() && !text.chars().any(char::is_control);
    if !fps.as_f64().is_some_and(|fps| fps.is_finite() && fps > 0.0)
        || !bounded(&background)
        || !bounded(&artboard_name)
    {
        return refused(invalid(
            "positive frame rate, background colour and artboard name required",
        )).into();
    }
    let (width, height) = output.dimensions();
    let spec = RiveSpec {
        start,
        end,
        fps,
        width,
        height,
        background,
        artboard_name,
    };
    let schedule = |scheduler: &mut FrameScheduler,
                    frame: u32,
                    witness: &ObjectCompositionWitness|
     -> Result<ScheduledFrame, String> {
        if witness.is_viewport() {
            return Err("viewport content is not an artwork export source".into());
        }
        let mut pins = begin.pins.clone();
        pins.frame = frame;
        let key = EvaluationKey::new(
            &pins.document_snapshot_id,
            &pins.context_id,
            frame,
            "final",
            begin.output.clone(),
            declared_resources(witness),
        )
        .map_err(|error| error.to_string())?;
        scheduler
            .schedule_object(snapshot.clone(), pins, key)
            .map_err(|error| error.to_string())
    };
    let first = start.saturating_add(carry.read() as u32);
    if !(first..=end).contains(&through)
        || carry.0.as_ref().is_some_and(|read| read.spec() != &spec)
    {
        return refused(invalid("Rive batch does not continue the frames read")).into();
    }
    let first_witness = match invoke(|| witness_for(first)) {
        Ok(witness) => witness,
        Err(error) => return refused(invalid(error)).into(),
    };
    let work = match schedule(scheduler, first, &first_witness) {
        Ok(work) => work,
        Err(error) => return refused(invalid(error)).into(),
    };
    if let Err(error) = prepare(scheduler, &work, &first_witness) {
        return refused(match scheduler.cancel(work.work_id()) {
            Ok(_) => invalid(format!("object export permit refused: {error:?}")),
            Err(cancel) => invalid(cancel.to_string()),
        }).into();
    }
    let mut run = Run {
        receipt: JobReceipt {
            job_id: format!("native-object-rive-export-{}", work.work_id().value()),
            status: JobStatus::Running,
            pinned_revision: begin.pins.content_revision,
            document_snapshot_id: begin.pins.document_snapshot_id.clone(),
            progress: 0.0,
            artifact: None,
            cleanup: CleanupReceipt {
                status: CleanupStatus::NotRequired,
                error: None,
            },
            external_effect_disposition: ExternalEffectDisposition::None,
            error: None,
        },
        scheduler,
        work,
        work_active: true,
    };
    let failed = JobStatus::Failed;
    let mut frames = Some(
        carry
            .0
            .take()
            .unwrap_or_else(|| RiveFrames::new(spec.clone())),
    );
    let mut read = u64::from(first - start);
    let mut witness = first_witness;
    for frame in first..=through {
        // A frame whose content the plan refuses carries the same stable reason as a refused range.
        let mut refused = false;
        match invoke(|| Ok(cancelled())) {
            Ok(false) => {}
            Ok(true) => {
                let error = "object export cancelled".into();
                return run.end(JobStatus::Cancelled, "cancelled", error, None).into();
            }
            Err(error) => return run.end(failed, "frame_failed", error, None).into(),
        }
        let step = (|| {
            if frame > first {
                witness = invoke(|| witness_for(frame))?;
                run.work = schedule(run.scheduler, frame, &witness)?;
                run.work_active = true; // Retained before the witness is validated.
            }
            let live = prepare(run.scheduler, &run.work, &witness).map_err(|e| format!("{e:?}"))?;
            frames
                .as_mut()
                .ok_or("Rive frames already consumed")?
                .push(live.prepared().composition().plan())
                .map_err(|error| {
                    refused = true;
                    format!("Rive plan refused: {error:?}")
                })?;
            read += 1;
            if frame < end {
                run.scheduler
                    .succeed(run.work.work_id())
                    .map_err(|error| error.to_string())?;
                run.work_active = false;
            }
            Ok::<(), String>(())
        })();
        if let Err(error) = step {
            return run.end(failed, "frame_failed", error, refused.then_some(PLAN_REFUSED)).into();
        }
        // The last tenth is the editor conversation.
        run.receipt.progress = 0.9 * read as f64 / count as f64;
    }
    if through < end {
        carry.0 = frames;
        return Settled(ObjectRiveExportOutcome {
            host: ObjectHostExportOutcome {
                receipt: Ok(run.receipt),
                release: ExportReleaseReconciliation {
                    receipts: Vec::new(),
                    cleanup_complete: true,
                },
            },
            editor_reply: None,
        });
    }
    let plan = match frames
        .take()
        .map_or(Err(RiveExportError::InvalidRange), RiveFrames::finish)
    {
        Ok(plan) => plan,
        Err(error) => {
            let error = format!("Rive plan refused: {error:?}");
            return run.end(failed, "frame_failed", error, Some(PLAN_REFUSED)).into();
        }
    };
    // The last frame's permit is checked again right before the first editor call.
    if let Err(error) = prepare(run.scheduler, &run.work, &witness) {
        return run.end(failed, "frame_failed", format!("{error:?}"), None).into();
    }
    // The last frame's work is settled before the conversation: the plan holds all the editor needs.
    if let Err(error) = run.scheduler.succeed(run.work.work_id()) {
        return run.end(failed, "frame_failed", error.to_string(), None).into();
    }
    Conversation(RiveConversation {
        plan,
        spec,
        target: begin.target,
        budget: begin.maximum_encoded_bytes,
        receipt: run.receipt,
    })
}

#[cfg(all(test, feature = "application"))]
#[path = "../tests/native_vector_export_rive_job.rs"]
mod tests;
