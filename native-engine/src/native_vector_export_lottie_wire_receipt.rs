//! #2357: every receipt the Lottie job ends in is one the v2 wire admits (the shared `JobReceipt`
//! and the staging invariant of `native-media-export-core.js`), as the Rive job's are (#2904).
//!
//! - A cancellation carries no error: the wire's job error codes name failures only, and the PNG
//!   job's own cancellation carries none either.
//! - An attempted publication that did not end in a success cannot prove that nothing was
//!   published. The wire has one shape for an effect the job cannot contain: a failed cleanup
//!   (`cleanup_failed`, at top level and on the cleanup) with an indeterminate effect, the shape
//!   the PNG job gives an authority release it cannot settle. The original code and message stay
//!   in that error's message.
//! - A document over its byte budget is `frame_failed` with the reason `encoded_budget_exceeded`,
//!   the stable detail the desktop host matches and the reason the wire admits for a Lottie receipt.
use crate::export_job::{CleanupStatus, JobError, JobReceipt, JobStatus};
use crate::export_job_lifecycle::retain_cleanup_failure;

/// `error.details.reason` of a job whose document is larger than its byte budget.
pub(super) const OVER_BUDGET: &str = "encoded_budget_exceeded";

/// The error a terminated job carries: a failure names its code, a cancellation none.
pub(super) fn job_error(status: JobStatus, code: &'static str, error: String) -> Option<JobError> {
    (status == JobStatus::Failed).then(|| JobError::new(code, error))
}

/// The message of a failure whose attempted publication cannot be proven absent.
pub(super) fn unproven_publication(code: &str, error: &str) -> String {
    format!("the attempted publication cannot be proven absent ({code}: {error})")
}

/// The message the receipt already carries, kept across a cleanup retry at release.
pub(super) fn retained_message(receipt: &JobReceipt) -> String {
    receipt.error.as_ref().map_or_else(
        || unproven_publication("publish_failed", "publication outcome unknown"),
        |error| error.message.clone(),
    )
}

/// After an attempted publication, any end but success is a failed cleanup with an indeterminate
/// effect. A cleanup failure already recorded is kept as it is.
pub(super) fn retain_unproven(receipt: &mut JobReceipt, message: String) {
    if receipt.status != JobStatus::Succeeded && receipt.cleanup.status != CleanupStatus::Failed {
        retain_cleanup_failure(receipt, message);
    }
}

/// The contract's failure code stays `frame_failed`; the reason is the stable detail a host matches.
/// A cleanup failure replaces the error: the reason is not carried while staging debt remains.
pub(super) fn over_budget(receipt: &mut JobReceipt) {
    if let Some(error) = receipt
        .error
        .as_mut()
        .filter(|error| error.code == "frame_failed")
    {
        error.details = Some(serde_json::json!({ "reason": OVER_BUDGET }));
    }
}
