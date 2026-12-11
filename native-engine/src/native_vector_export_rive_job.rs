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
use crate::export_job::native_vector_export::native_vector_export_rive::driver::{
    drive, RiveEditor,
};
use crate::export_job::native_vector_export::native_vector_export_rive::frames::RiveFrames;
use crate::export_job::native_vector_export::native_vector_export_rive::{
    RiveExportError, RiveSpec,
};
use crate::export_job::{
    CleanupReceipt, CleanupStatus, ExportArtifact, ExportJobError, ExportJobErrorKind,
    ExportReleaseReconciliation, ExternalEffectDisposition, JobError, JobReceipt, JobStatus,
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
use serde_json::{json, Number, Value};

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
impl RiveCarry {
    /// How many frames of the range are read: the next batch starts right after them.
    pub fn read(&self) -> usize {
        self.0.as_ref().map_or(0, RiveFrames::read)
    }
}

/// `error.details.reason` values.
const OVER_BUDGET: &str = "encoded_budget_exceeded";
const EDITOR_FAILED: &str = "rive_editor_failed";
const PLAN_REFUSED: &str = "rive_plan_refused";

enum Stop {
    Cancelled,
    /// The cancellation callback itself failed (panicked), reported as the Lottie job reports it.
    Callback(String),
    OverBudget,
    Failed(String),
}

/// The caller's port behind the budget and the cancellation, as the driver's editor.
struct Guarded<'a, C: FnMut() -> bool> {
    port: &'a mut dyn RiveEditorPort,
    cancelled: &'a mut C,
    budget: usize,
    sent: usize,
    calls: usize,
    stop: Option<Stop>,
}
impl<C: FnMut() -> bool> RiveEditor for Guarded<'_, C> {
    fn call(&mut self, tool: &str, args: Value) -> Result<Value, RiveExportError> {
        let refused = RiveExportError::Editor {
            reason: "the editor call was not made",
        };
        let cancelled = &mut *self.cancelled;
        match invoke(|| Ok(cancelled())) {
            Ok(false) => {}
            Ok(true) => return Err(self.halt(Stop::Cancelled, refused)),
            Err(error) => return Err(self.halt(Stop::Callback(error), refused)),
        }
        let bytes = tool.len() + serde_json::to_vec(&args).map_or(usize::MAX, |b| b.len());
        if bytes > self.budget.saturating_sub(self.sent) {
            return Err(self.halt(Stop::OverBudget, refused));
        }
        self.sent += bytes;
        self.calls += 1;
        let port = &mut *self.port;
        invoke(|| port.call(tool, args)).map_err(|error| {
            self.halt(
                Stop::Failed(error),
                RiveExportError::Editor {
                    reason: "the editor refused a call",
                },
            )
        })
    }
}
impl<C: FnMut() -> bool> Guarded<'_, C> {
    fn halt(&mut self, stop: Stop, error: RiveExportError) -> RiveExportError {
        self.stop = Some(stop);
        error
    }
}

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
        touched: bool,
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
        let mut job_error = JobError::new(code, error);
        job_error.details = reason.map(|reason| json!({ "reason": reason }));
        self.receipt.status = status;
        // The wire's cancelled receipt carries no error (the shared JobReceipt codes name failures only).
        self.receipt.error = (status == JobStatus::Failed).then_some(job_error);
        if touched {
            self.receipt.external_effect_disposition = ExternalEffectDisposition::Indeterminate;
        }
        self.release(None)
    }
    fn release(self, editor_reply: Option<Value>) -> ObjectRiveExportOutcome {
        ObjectRiveExportOutcome {
            host: ObjectHostExportOutcome {
                receipt: Ok(self.receipt.clone()),
                release: ExportReleaseReconciliation {
                    receipts: vec![self.receipt],
                    cleanup_complete: !self.work_active,
                },
            },
            editor_reply,
        }
    }
}

/// Export frames `request.host.pins.frame ..= request.end` of the pinned snapshot as one Rive
/// animation in the editor behind `editor`. `witness_for` produces the export witness of a frame.
///
/// One call reads the frames after those `carry` holds, up to `request.through`. A call that stops
/// before `request.end` only reads: the editor is untouched and its receipt is still `Running`. The
/// call that ends the range plans it and holds the whole editor conversation. A refusal leaves
/// `carry` as it was given; a failed job empties it, abandoning the range.
pub fn export_object_rive(
    history: &NativeObjectHistory,
    scheduler: &mut FrameScheduler,
    editor: &mut dyn RiveEditorPort,
    request: ObjectRiveExportRequest,
    carry: &mut RiveCarry,
    mut witness_for: impl FnMut(u32) -> Result<ObjectCompositionWitness, String>,
    mut cancelled: impl FnMut() -> bool,
) -> ObjectRiveExportOutcome {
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
        Err(error) => return refused(error),
    };
    let start = begin.pins.frame;
    let count = u64::from(end).saturating_sub(u64::from(start)) + 1;
    if end < start || count > MAX_OBJECT_RIVE_FRAMES as u64 {
        return refused(invalid("bounded ascending Rive frame range required"));
    }
    if end >= snapshot.document().total_frames() {
        return refused(invalid("source frame is outside the pinned document"));
    }
    let output = &begin.output;
    if output.kind() != "frame"
        || output.format() != "rgba8"
        || output.color_interpretation() != "srgb"
        || output.alpha_mode() != "straight"
    {
        return refused(invalid("native object export output is unavailable"));
    }
    let bounded = |text: &str| !text.is_empty() && !text.chars().any(char::is_control);
    if !fps.as_f64().is_some_and(|fps| fps.is_finite() && fps > 0.0)
        || !bounded(&background)
        || !bounded(&artboard_name)
    {
        return refused(invalid(
            "positive frame rate, background colour and artboard name required",
        ));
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
        return refused(invalid("Rive batch does not continue the frames read"));
    }
    let first_witness = match invoke(|| witness_for(first)) {
        Ok(witness) => witness,
        Err(error) => return refused(invalid(error)),
    };
    let work = match schedule(scheduler, first, &first_witness) {
        Ok(work) => work,
        Err(error) => return refused(invalid(error)),
    };
    if let Err(error) = prepare(scheduler, &work, &first_witness) {
        return refused(match scheduler.cancel(work.work_id()) {
            Ok(_) => invalid(format!("object export permit refused: {error:?}")),
            Err(cancel) => invalid(cancel.to_string()),
        });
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
        match invoke(|| Ok(cancelled())) {
            Ok(false) => {}
            Ok(true) => {
                let error = "object export cancelled".into();
                return run.end(JobStatus::Cancelled, "cancelled", error, None, false);
            }
            Err(error) => return run.end(failed, "frame_failed", error, None, false),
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
                .map_err(|error| format!("Rive plan refused: {error:?}"))?;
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
            return run.end(failed, "frame_failed", error, None, false);
        }
        // The last tenth is the editor conversation.
        run.receipt.progress = 0.9 * read as f64 / count as f64;
    }
    if through < end {
        carry.0 = frames;
        return ObjectRiveExportOutcome {
            host: ObjectHostExportOutcome {
                receipt: Ok(run.receipt),
                release: ExportReleaseReconciliation {
                    receipts: Vec::new(),
                    cleanup_complete: true,
                },
            },
            editor_reply: None,
        };
    }
    let plan = match frames
        .take()
        .map_or(Err(RiveExportError::InvalidRange), RiveFrames::finish)
    {
        Ok(plan) => plan,
        Err(error) => {
            let error = format!("Rive plan refused: {error:?}");
            return run.end(failed, "frame_failed", error, Some(PLAN_REFUSED), false);
        }
    };
    // The last frame's permit is checked again right before the first editor call.
    if let Err(error) = prepare(run.scheduler, &run.work, &witness) {
        return run.end(failed, "frame_failed", format!("{error:?}"), None, false);
    }
    let mut guarded = Guarded {
        port: editor,
        cancelled: &mut cancelled,
        budget: begin.maximum_encoded_bytes,
        sent: 0,
        calls: 0,
        stop: None,
    };
    let reply = drive(&plan, &spec, &mut guarded);
    let touched = guarded.calls > 0;
    match (reply, guarded.stop) {
        (Ok(reply), _) => match run.scheduler.succeed(run.work.work_id()) {
            Ok(_) => {
                run.work_active = false;
                run.receipt.progress = 1.0;
                run.receipt.status = JobStatus::Succeeded;
                run.receipt.artifact = Some(ExportArtifact {
                    target: begin.target,
                    files: Vec::new(),
                });
                run.receipt.external_effect_disposition = ExternalEffectDisposition::Committed;
                run.release(Some(reply))
            }
            // The editor holds the animation, but the last frame's work could not be settled.
            Err(error) => run.end(failed, "frame_failed", error.to_string(), None, true),
        },
        (Err(_), Some(Stop::Cancelled)) => {
            let error = "object export cancelled".into();
            run.end(JobStatus::Cancelled, "cancelled", error, None, touched)
        }
        (Err(_), Some(Stop::Callback(error))) => {
            run.end(failed, "frame_failed", error, None, touched)
        }
        (Err(_), Some(Stop::OverBudget)) => {
            let error = "RIVE editor byte budget exceeded".into();
            run.end(failed, "frame_failed", error, Some(OVER_BUDGET), touched)
        }
        (Err(_), Some(Stop::Failed(error))) => run.end(
            failed,
            "publish_failed",
            error,
            Some(EDITOR_FAILED),
            touched,
        ),
        // The editor answered without what the baseline reads from its reply.
        (Err(error), None) => {
            let error = format!("Rive editor reply refused: {error:?}");
            run.end(
                failed,
                "publish_failed",
                error,
                Some(EDITOR_FAILED),
                touched,
            )
        }
    }
}

#[cfg(test)]
#[path = "../tests/native_vector_export_rive_job.rs"]
mod tests;
