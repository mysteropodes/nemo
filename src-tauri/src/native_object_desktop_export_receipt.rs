//! The desktop object export receipt (moved out of `native_object_desktop_export.rs` unchanged,
//! #2357): the job receipt reconciled for the save dialog's caller, plus the Rive editor's reply.
use crate::native_application_contract::{
    host_error, reconcile_export, HostResult, HOST_API_VERSION,
};
use crate::native_object_desktop_export::{lottie, ObjectExportRequest};
use native_engine::export_job::{ExternalEffectDisposition, JobStatus, ObjectHostExportOutcome};
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ObjectExportReceipt {
    pub(super) api_version: u32,
    pub(super) request_id: String,
    pub(super) instance_id: String,
    pub(super) document_id: String,
    pub(super) content_revision: u64,
    pub(super) document_snapshot_id: String,
    pub(super) status: String,
    pub(super) cleanup_status: String,
    pub(super) external_effect_disposition: String,
    pub(super) error_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) error_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) error_reason: Option<String>,
    pub(super) artifact_files: Vec<String>,
    pub(super) published: bool,
    pub(super) cleanup_complete: bool,
    /// The Rive Editor's own receipt (`artboardId`, `animationId`, counts) of a published Rive export.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) rive: Option<serde_json::Value>,
}

pub(super) fn receipt(
    request: &ObjectExportRequest,
    outcome: ObjectHostExportOutcome,
) -> HostResult<ObjectExportReceipt> {
    let job = outcome.receipt.map_err(|error| {
        let mut refused = host_error(
            "unavailable",
            format!("object export refused: {}", error.message),
        );
        refused.details =
            Some(serde_json::json!({"cleanupComplete":outcome.release.cleanup_complete}));
        refused
    })?;
    let disposition = reconcile_export(&job);
    Ok(ObjectExportReceipt {
        api_version: HOST_API_VERSION,
        request_id: request.request_id.clone(),
        instance_id: request.instance_id.clone(),
        document_id: request.document_id.clone(),
        content_revision: job.pinned_revision,
        document_snapshot_id: job.document_snapshot_id,
        status: disposition.status,
        cleanup_status: disposition.cleanup_status,
        external_effect_disposition: disposition.external_effect_disposition,
        error_code: disposition.error_code,
        error_message: job.error.as_ref().map(|error| error.message.clone()),
        error_reason: lottie::reason(job.error.as_ref().and_then(|e| e.details.as_ref())),
        artifact_files: job
            .artifact
            .as_ref()
            .map_or_else(Vec::new, |artifact| artifact.files.clone()),
        published: job.status == JobStatus::Succeeded
            && job.external_effect_disposition == ExternalEffectDisposition::Committed,
        cleanup_complete: outcome.release.cleanup_complete,
        rive: None,
    })
}
