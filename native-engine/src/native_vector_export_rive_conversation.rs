//! The editor half of the native Rive job (#2357): the planned range and the job's receipt, held
//! by value with no borrow of the document, the scheduler or the owner, so a host can hold the
//! editor conversation on a thread of its own after the frames were read.
//!
//! The semantics are the job's: the byte budget bounds the total bytes sent to the editor (tool name
//! and JSON arguments), checked before each call; cancellation is asked before each call; once one
//! call went out, any end other than success leaves the disposition `Indeterminate`.
use crate::export_job::native_vector_export::native_vector_export_rive::driver::{
    drive, RiveEditor,
};
use crate::export_job::native_vector_export::native_vector_export_rive::{
    RiveExportError, RivePlan, RiveSpec,
};
use crate::export_job::native_vector_export::native_vector_export_rive_job::{
    ObjectRiveExportOutcome, RiveEditorPort,
};
use crate::export_job::{
    ExportArtifact, ExportReleaseReconciliation, ExternalEffectDisposition, JobError, JobReceipt,
    JobStatus, ObjectHostExportOutcome,
};
use crate::export_job_lifecycle::invoke;
use serde_json::{json, Value};

/// `error.details.reason` values.
const OVER_BUDGET: &str = "encoded_budget_exceeded";
const EDITOR_FAILED: &str = "rive_editor_failed";

/// What one call of the job leaves: a settled outcome (a refusal, a failure before the editor, or a
/// `Running` batch), or the range read and planned, its frames settled, the editor untouched.
pub enum ObjectRiveExportStep {
    Settled(ObjectRiveExportOutcome),
    Conversation(RiveConversation),
}

/// The planned range and the job's `Running` receipt; nothing it holds borrows the document.
pub struct RiveConversation {
    pub(crate) plan: RivePlan,
    pub(crate) spec: RiveSpec,
    pub(crate) target: String,
    pub(crate) budget: usize,
    pub(crate) receipt: JobReceipt,
}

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

/// Ends the job's receipt; `touched` says whether an editor call went out. Every code and reason
/// is one the v2 wire admits for a Rive receipt.
pub(crate) fn ended(
    mut receipt: JobReceipt,
    status: JobStatus,
    (code, error, reason): (&'static str, String, Option<&str>),
    touched: bool,
    cleanup_complete: bool,
) -> ObjectRiveExportOutcome {
    let mut job_error = JobError::new(code, error);
    job_error.details = reason.map(|reason| json!({ "reason": reason }));
    receipt.status = status;
    // The wire's cancelled receipt carries no error (the shared JobReceipt codes name failures only).
    receipt.error = (status == JobStatus::Failed).then_some(job_error);
    if touched {
        receipt.external_effect_disposition = ExternalEffectDisposition::Indeterminate;
    }
    released(receipt, None, cleanup_complete)
}

pub(crate) fn released(
    receipt: JobReceipt,
    editor_reply: Option<Value>,
    cleanup_complete: bool,
) -> ObjectRiveExportOutcome {
    ObjectRiveExportOutcome {
        host: ObjectHostExportOutcome {
            receipt: Ok(receipt.clone()),
            release: ExportReleaseReconciliation {
                receipts: vec![receipt],
                cleanup_complete,
            },
        },
        editor_reply,
    }
}

impl RiveConversation {
    /// Holds the whole editor conversation of the planned range through `editor`; `cancelled` is
    /// asked before each call. Needs no document, scheduler or owner.
    pub fn drive(
        self,
        editor: &mut dyn RiveEditorPort,
        mut cancelled: impl FnMut() -> bool,
    ) -> ObjectRiveExportOutcome {
        let Self {
            plan,
            spec,
            target,
            budget,
            mut receipt,
        } = self;
        let mut guarded = Guarded {
            port: editor,
            cancelled: &mut cancelled,
            budget,
            sent: 0,
            calls: 0,
            stop: None,
        };
        let reply = drive(&plan, &spec, &mut guarded);
        let touched = guarded.calls > 0;
        let failed = JobStatus::Failed;
        let end = |code, error, reason| {
            ended(
                receipt.clone(),
                failed,
                (code, error, reason),
                touched,
                true,
            )
        };
        match (reply, guarded.stop) {
            (Ok(reply), _) => {
                receipt.progress = 1.0;
                receipt.status = JobStatus::Succeeded;
                receipt.artifact = Some(ExportArtifact {
                    target,
                    files: Vec::new(),
                });
                receipt.external_effect_disposition = ExternalEffectDisposition::Committed;
                released(receipt, Some(reply), true)
            }
            (Err(_), Some(Stop::Cancelled)) => {
                let cancelled = ("cancelled", "object export cancelled".into(), None);
                ended(receipt, JobStatus::Cancelled, cancelled, touched, true)
            }
            (Err(_), Some(Stop::Callback(error))) => end("frame_failed", error, None),
            (Err(_), Some(Stop::OverBudget)) => {
                let error = "RIVE editor byte budget exceeded".into();
                end("frame_failed", error, Some(OVER_BUDGET))
            }
            (Err(_), Some(Stop::Failed(error))) => {
                end("publish_failed", error, Some(EDITOR_FAILED))
            }
            // The editor answered without what the baseline reads from its reply.
            (Err(error), None) => {
                let error = format!("Rive editor reply refused: {error:?}");
                end("publish_failed", error, Some(EDITOR_FAILED))
            }
        }
    }
}
