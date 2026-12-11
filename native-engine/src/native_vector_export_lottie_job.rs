//! One Lottie document for a frame range of ONE pinned snapshot (#2357 G43 job join).
//!
//! The PNG/SVG host (`object_export_host.rs`) stages one artifact per frame. A Lottie
//! export is the opposite shape: every frame of the range is evaluated first and the
//! writer (`build_lottie`) turns all of them into a single file. The rules are the same
//! ones: the request is admitted on the original current owner
//! (`validate_object_begin`), every frame is scheduled against that one snapshot and its
//! paint plan is read only through a live permit, bytes reach a destination only through
//! the staged-artifact port, a refusal or cancellation removes the staging area, and the
//! caller gets the receipt together with its release reconciliation. No GPU is involved.
//!
//! The plan of a frame is read into the writer under its permit and the work is settled at once;
//! the work of the last frame stays live across serialization, write and publish.
use crate::export_job::native_media_export::native_media_export_job::declared_resources;
use crate::export_job::native_vector_export::native_vector_export_lottie::{
    LottieExportError, LottieFrames, LottieSpec,
};
use crate::export_job::{
    CleanupReceipt, CleanupStatus, ExportJobError, ExportJobErrorKind, ExportReleaseReconciliation,
    ExternalEffectDisposition, JobError, JobReceipt, JobStatus, ObjectExportBegin,
    ObjectHostExportOutcome, ObjectHostExportRequest, StagedArtifactPort,
};
use crate::export_job_lifecycle::{
    cleanup_allows_release, invoke, retain_cleanup_failure, retry_failed_cleanup, terminalize,
    validate_object_begin,
};
use crate::history::NativeObjectHistory;
use crate::object_render_scene::{
    prepare_scheduled_object_composition_from_witness as prepare, ObjectCompositionWitness,
};
use crate::scheduler::{
    EvaluationKey, FrameFailure, FrameFailureKind, FrameScheduler, ScheduledFrame,
};
use serde_json::Number;

/// The one file a Lottie export stages and publishes.
pub const OBJECT_LOTTIE_FILE_NAME: &str = "animation.json";
/// Bounds the synchronous occupancy of the original owner (50 s at 24 fps).
pub const MAX_OBJECT_LOTTIE_FRAMES: usize = 1200;

/// `host.pins.frame` is the first frame of the range and `host.output` the composition
/// size; the remaining fields are the document facts the baseline writer reads.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectLottieExportRequest {
    pub host: ObjectHostExportRequest,
    /// Last frame of the range, inclusive.
    pub end: u32,
    /// Last frame this call reads; `end` unless the host reads the range in bounded batches.
    pub through: u32,
    pub fps: Number,
    /// The background solid, as the hex colour the document stores.
    pub background: String,
    pub include_shadow_guides: bool,
}

fn invalid(message: impl Into<String>) -> ExportJobError {
    ExportJobError::new(ExportJobErrorKind::InvalidRequest, message)
}

struct Run<'a, P: StagedArtifactPort> {
    port: &'a mut P,
    scheduler: &'a mut FrameScheduler,
    receipt: JobReceipt,
    work: ScheduledFrame,
    work_active: bool,
    publication_attempted: bool,
}

impl<P: StagedArtifactPort> Run<'_, P> {
    /// Same settlement order as `ObjectExportJob::terminate`.
    fn terminate(&mut self, status: JobStatus, code: &'static str, error: String) {
        let settlement = if !self.work_active {
            Ok(())
        } else if status == JobStatus::Failed {
            let failure = FrameFailure::new(FrameFailureKind::Worker, error.clone());
            self.scheduler
                .fail(self.work.work_id(), failure)
                .map(|_| ())
        } else {
            self.scheduler.cancel(self.work.work_id()).map(|_| ())
        };
        if settlement.is_ok() {
            self.work_active = false;
        }
        let (port, receipt) = (&mut *self.port, &mut self.receipt);
        if invoke(|| {
            terminalize(port, receipt, status, Some(JobError::new(code, error)));
            Ok(())
        })
        .is_err()
        {
            retain_cleanup_failure(&mut self.receipt, "cleanup callback panicked".into());
        }
        if let Err(error) = settlement {
            retain_cleanup_failure(&mut self.receipt, error.to_string());
        }
        // A publish error or a foreign manifest cannot prove that nothing was published.
        if self.publication_attempted {
            self.receipt.external_effect_disposition = ExternalEffectDisposition::Indeterminate;
        }
    }

    fn release(mut self) -> ObjectHostExportOutcome {
        if self.receipt.status == JobStatus::Running || self.work_active {
            self.terminate(
                JobStatus::Cancelled,
                "authority_released",
                "object export authority released".into(),
            );
        } else {
            let (port, receipt) = (&mut *self.port, &mut self.receipt);
            if invoke(|| {
                retry_failed_cleanup(port, receipt);
                Ok(())
            })
            .is_err()
            {
                retain_cleanup_failure(&mut self.receipt, "cleanup callback panicked".into());
            }
            // A cleanup retry only covers private staging, never an attempted publish.
            if self.publication_attempted && self.receipt.status != JobStatus::Succeeded {
                self.receipt.external_effect_disposition = ExternalEffectDisposition::Indeterminate;
            }
        }
        let cleanup_complete = cleanup_allows_release(&self.receipt) && !self.work_active;
        ObjectHostExportOutcome {
            receipt: Ok(self.receipt.clone()),
            release: ExportReleaseReconciliation {
                receipts: vec![self.receipt],
                cleanup_complete,
            },
        }
    }
}

fn refused(error: ExportJobError) -> ObjectHostExportOutcome {
    ObjectHostExportOutcome {
        receipt: Err(error),
        release: ExportReleaseReconciliation {
            receipts: Vec::new(),
            cleanup_complete: true,
        },
    }
}

/// The frames earlier batches of one range have read. A host that may read only a bounded number
/// of frames per owner borrow keeps this between its calls; it is memory only, so dropping it
/// abandons the range with nothing staged.
#[derive(Default)]
pub struct LottieCarry(Option<LottieFrames>);
impl LottieCarry {
    /// How many frames of the range are read: the next batch starts right after them.
    pub fn read(&self) -> usize {
        self.0.as_ref().map_or(0, LottieFrames::read)
    }
}

/// Export frames `request.host.pins.frame ..= request.end` of the pinned snapshot as one
/// Lottie file. `witness_for` produces the export witness of a frame; `cancelled` is
/// asked before each frame and before anything is written, and a `true` answer ends the
/// job as `Cancelled` with its staging removed.
///
/// One call reads the frames after those `carry` holds, up to `request.through`. A call that
/// stops before `request.end` only reads: nothing is staged, and its receipt is still `Running`,
/// released with no debt. The call that ends the range stages, writes and publishes the whole
/// file. A refusal leaves `carry` as it was given; a failed job empties it, abandoning the range.
pub fn export_object_lottie<P: StagedArtifactPort>(
    history: &NativeObjectHistory,
    scheduler: &mut FrameScheduler,
    port: &mut P,
    request: ObjectLottieExportRequest,
    carry: &mut LottieCarry,
    mut witness_for: impl FnMut(u32) -> Result<ObjectCompositionWitness, String>,
    mut cancelled: impl FnMut() -> bool,
) -> ObjectHostExportOutcome {
    let ObjectLottieExportRequest {
        host,
        end,
        through,
        fps,
        background,
        include_shadow_guides,
    } = request;
    let begin = ObjectExportBegin {
        request_id: host.request_id,
        target: host.target,
        pins: host.pins,
        output: host.output,
        maximum_encoded_bytes: host.maximum_encoded_bytes,
    };
    // Admission: nothing is scheduled, materialized or staged before all of it holds.
    let snapshot = match validate_object_begin(history, &begin, scheduler) {
        Ok(snapshot) => snapshot,
        Err(error) => return refused(error),
    };
    let start = begin.pins.frame;
    let count = u64::from(end).saturating_sub(u64::from(start)) + 1;
    if end < start || count > MAX_OBJECT_LOTTIE_FRAMES as u64 {
        return refused(invalid("bounded ascending Lottie frame range required"));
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
    if !fps.as_f64().is_some_and(|fps| fps.is_finite() && fps > 0.0)
        || background.is_empty()
        || background.chars().any(char::is_control)
    {
        return refused(invalid(
            "positive frame rate and background colour required",
        ));
    }
    let (width, height) = output.dimensions();
    let spec = LottieSpec {
        start,
        end,
        fps,
        width,
        height,
        background,
        include_shadow_guides,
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
        return refused(invalid("Lottie batch does not continue the frames read"));
    }
    // The first frame is scheduled and permitted before a job exists, as in `begin_frames`.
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
            job_id: format!("native-object-lottie-export-{}", work.work_id().value()),
            status: JobStatus::Running,
            pinned_revision: begin.pins.content_revision,
            document_snapshot_id: begin.pins.document_snapshot_id.clone(),
            progress: 0.0,
            artifact: None,
            cleanup: CleanupReceipt {
                status: CleanupStatus::Pending,
                error: None,
            },
            external_effect_disposition: ExternalEffectDisposition::None,
            error: None,
        },
        port,
        scheduler,
        work,
        work_active: true,
        publication_attempted: false,
    };
    let (job_id, target) = (run.receipt.job_id.clone(), begin.target.clone());
    if through < end {
        run.receipt.cleanup.status = CleanupStatus::NotRequired; // Only reads: the port is untouched.
    } else if let Err(error) = invoke(|| run.port.begin_staging(&job_id, &target)) {
        run.terminate(JobStatus::Failed, "staging_failed", error);
        return run.release();
    } else {
        run.receipt.external_effect_disposition = ExternalEffectDisposition::Contained;
    }
    // Each frame's plan is read into the writer and dropped with its render scene: the job holds
    // the extracted shapes of the range, never its scenes.
    let mut frames = Some(carry.0.take().unwrap_or_else(|| LottieFrames::new(spec)));
    let mut read = u64::from(first - start);
    let mut witness = first_witness;
    for frame in first..=through {
        match invoke(|| Ok(cancelled())) {
            Ok(false) => {}
            Ok(true) => {
                run.terminate(
                    JobStatus::Cancelled,
                    "cancelled",
                    "object export cancelled".into(),
                );
                return run.release();
            }
            Err(error) => {
                run.terminate(JobStatus::Failed, "frame_failed", error);
                return run.release();
            }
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
                .ok_or("Lottie frames already consumed")?
                .push(live.prepared().composition().plan())
                .map_err(|error| format!("Lottie serialization refused: {error:?}"))?;
            read += 1;
            if frame < end {
                // Also the last frame of a batch that only reads: no work outlives its borrow.
                run.scheduler
                    .succeed(run.work.work_id())
                    .map_err(|error| error.to_string())?;
                run.work_active = false;
            }
            Ok::<(), String>(())
        })();
        if let Err(error) = step {
            run.terminate(JobStatus::Failed, "frame_failed", error);
            return run.release();
        }
        // The last tenth is serialization, write and publish.
        run.receipt.progress = 0.9 * read as f64 / count as f64;
    }
    if through < end {
        carry.0 = frames;
        return ObjectHostExportOutcome {
            receipt: Ok(run.receipt),
            release: ExportReleaseReconciliation {
                receipts: Vec::new(),
                cleanup_complete: true,
            },
        };
    }
    let files = vec![OBJECT_LOTTIE_FILE_NAME.to_owned()];
    let written = (|| {
        let lottie = frames
            .take()
            .ok_or(LottieExportError::InvalidRange)
            .and_then(LottieFrames::finish)
            .map_err(|error| {
                (
                    "frame_failed",
                    format!("Lottie serialization refused: {error:?}"),
                )
            })?;
        // Encoding stops at the budget: an over-budget document never allocates past it.
        let mut bytes = Budgeted(Vec::new(), begin.maximum_encoded_bytes);
        if serde_json::to_writer(&mut bytes, &lottie).is_err() {
            return Err((OVER_BUDGET, "LOTTIE encoded byte budget exceeded".into()));
        }
        drop(lottie);
        let bytes = bytes.0;
        if invoke(|| Ok(cancelled())).map_err(|error| ("frame_failed", error))? {
            return Err(("cancelled", "object export cancelled".into()));
        }
        // The last frame's permit is checked again right before the first external byte.
        prepare(run.scheduler, &run.work, &witness)
            .map_err(|error| ("frame_failed", format!("{error:?}")))?;
        invoke(|| {
            run.port
                .write_frame(&job_id, OBJECT_LOTTIE_FILE_NAME, &bytes)
        })
        .map_err(|error| ("write_failed", error))?;
        run.publication_attempted = true;
        let artifact = invoke(|| run.port.publish(&job_id, &target, &files))
            .map_err(|error| ("publish_failed", error))?;
        if artifact.target != target || artifact.files != files {
            return Err((
                "publish_failed",
                "artifact manifest does not match pinned target/file".into(),
            ));
        }
        Ok(artifact)
    })();
    match written {
        Ok(artifact) => match run.scheduler.succeed(run.work.work_id()) {
            Ok(_) => {
                run.work_active = false;
                run.receipt.progress = 1.0;
                run.receipt.status = JobStatus::Succeeded;
                run.receipt.artifact = Some(artifact);
                run.receipt.cleanup.status = CleanupStatus::Complete;
                run.receipt.external_effect_disposition = ExternalEffectDisposition::Committed;
            }
            Err(error) => run.terminate(JobStatus::Failed, "schedule_failed", error.to_string()),
        },
        Err(("cancelled", error)) => run.terminate(JobStatus::Cancelled, "cancelled", error),
        // The contract's failure code stays `frame_failed`; the reason is the stable detail a host matches.
        // A cleanup failure replaces the error: the reason is not carried while staging debt remains.
        Err((OVER_BUDGET, error)) => {
            run.terminate(JobStatus::Failed, "frame_failed", error);
            if let Some(error) = run.receipt.error.as_mut() {
                if error.code == "frame_failed" {
                    error.details = Some(serde_json::json!({ "reason": OVER_BUDGET }));
                }
            }
        }
        Err((code, error)) => run.terminate(JobStatus::Failed, code, error),
    }
    run.release()
}

/// `error.details.reason` of a job whose document is larger than its byte budget.
const OVER_BUDGET: &str = "encoded_budget_exceeded";

/// A byte sink that refuses the write that would pass its budget.
struct Budgeted(Vec<u8>, usize);
impl std::io::Write for Budgeted {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.1.saturating_sub(self.0.len()) {
            return Err(std::io::Error::other("byte budget exceeded"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The baseline `state.canvasBg` default: a project that stores no background exports white.
pub const DEFAULT_LOTTIE_BACKGROUND: &str = "#ffffff";
/// The frame rate of a snapshot that is a bare drawing and so stores none.
const DEFAULT_LOTTIE_FPS: u32 = 24;

/// [`export_object_lottie`] with the frame rate and the background the pinned snapshot's project
/// stores (`state.fps`, `state.canvasBg`): the caller names the batch and the range, the composition size
/// (`host.output`) and the shadow-guide setting only. A whole frame rate is written as an integer,
/// as `JSON.stringify` writes it.
pub fn export_pinned_object_lottie<P: StagedArtifactPort>(
    history: &NativeObjectHistory,
    scheduler: &mut FrameScheduler,
    port: &mut P,
    host: ObjectHostExportRequest,
    (through, end): (u32, u32),
    include_shadow_guides: bool,
    carry: &mut LottieCarry,
    witness_for: impl FnMut(u32) -> Result<ObjectCompositionWitness, String>,
    cancelled: impl FnMut() -> bool,
) -> ObjectHostExportOutcome {
    // The same revision the job pins; an absent snapshot is refused there.
    let snapshot = history.acquire_snapshot(host.pins.content_revision);
    let settings = snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.project())
        .map(|project| project.project());
    let fps = match settings.map(|settings| settings.fps()) {
        None => Number::from(DEFAULT_LOTTIE_FPS),
        Some(fps) if fps.fract() == 0.0 && (1.0..=f64::from(u32::MAX)).contains(&fps) => {
            Number::from(fps as u32)
        }
        // A non-finite rate has no JSON number; zero is refused by the job.
        Some(fps) => Number::from_f64(fps).unwrap_or_else(|| Number::from(0)),
    };
    let background = settings
        .and_then(|settings| settings.canvas_background())
        .unwrap_or(DEFAULT_LOTTIE_BACKGROUND)
        .to_owned();
    let request = ObjectLottieExportRequest {
        host,
        end,
        through,
        fps,
        background,
        include_shadow_guides,
    };
    export_object_lottie(
        history,
        scheduler,
        port,
        request,
        carry,
        witness_for,
        cancelled,
    )
}

#[cfg(test)]
#[path = "../tests/native_vector_export_lottie_job_controls.rs"]
mod controls;
#[cfg(test)]
#[path = "../tests/native_vector_export_lottie_job.rs"]
mod tests;
