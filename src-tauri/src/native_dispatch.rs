//! Shared boxed native-application seam used by the UI and bundled MCP host.

use native_engine::{
    application::{ApplicationReleaseReceipt, ExportResourceResolver, NativeApplication},
    commands::{OpacityRequest, ResponseEnvelope},
    document::OpacityDocument,
    export_job::{
        ExportCompositor, JobReceipt, JobStatus, PendingFrame, ReconciliationStage,
        StagedArtifactPort,
    },
    resource_leases::WorkId,
};
use std::{
    any::Any,
    collections::BTreeMap,
    io,
    sync::{Arc, Mutex},
};

pub(crate) type NativeState = Arc<Mutex<NativeAuthority>>;

#[path = "native_object_host.rs"]
mod object_host;
#[path = "native_object_video.rs"]
pub(crate) mod video;
pub(crate) use object_host::{
    NativeObjectHost, PreparedRetainedActivation, PROJECT_INFO_LIMIT_BYTES,
};
pub(crate) use object_host::{ObjectPreviewAhead, ObjectPreviewObserver, ObservedObjectPreview};
#[cfg(test)]
pub(crate) use object_host::{finalizer_fixture, finalizer_svg};

pub(crate) struct NativeInstallReservation {
    native: NativeState,
    generation: u64,
}
impl NativeInstallReservation {
    pub(crate) fn new(native: NativeState, generation: u64) -> Self {
        Self { native, generation }
    }
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }
}
impl Drop for NativeInstallReservation {
    fn drop(&mut self) {
        if let Ok(mut native) = self.native.lock() {
            native.rollback_install(self.generation);
        }
    }
}

#[path = "native_dispatch_replacement.rs"]
mod replacement;
pub(crate) use replacement::{
    ReplacementAdmission, ReplacementIdentity, ReplacementProgress, ReplacementReplay,
    ReplacementStage,
};

#[path = "native_inactive_project.rs"]
mod inactive_project;
#[allow(unused_imports)]
pub(crate) use inactive_project::{
    __cmd__nemo_native_cancel_inactive_project, __cmd__nemo_native_prepare_inactive_project,
    __tauri_command_name_nemo_native_cancel_inactive_project,
    __tauri_command_name_nemo_native_prepare_inactive_project, nemo_native_cancel_inactive_project,
    nemo_native_prepare_inactive_project,
};

pub(crate) struct NativeAuthority {
    generation: u64,
    inactive_project: Option<inactive_project::InactiveProject>,
    retained_releases: BTreeMap<String, ReleaseTombstone>,
    retained_replacements: BTreeMap<String, replacement::ReplacementRecord>,
    retired_replacement_ids: replacement::RetiredIds,
    pub(crate) phase: NativePhase,
}

pub(crate) enum NativePhase {
    Vacant,
    Installing {
        generation: u64,
        origin: InstallOrigin,
    },
    Active {
        generation: u64,
        application: Box<dyn NativeDispatch>,
    },
    Replacing {
        generation: u64,
        application: Box<dyn NativeDispatch>,
        progress: ReplacementProgress,
    },
    Releasing {
        generation: u64,
        request_id: String,
        fingerprint: Vec<u8>,
        application: Option<Box<dyn NativeDispatch>>,
    },
    Released(ReleaseTombstone),
}

pub(crate) enum InstallOrigin {
    Vacant,
    Released(ReleaseTombstone),
}

#[derive(Clone)]
pub(crate) struct ReleaseTombstone {
    pub(crate) generation: u64,
    pub(crate) request_id: String,
    pub(crate) fingerprint: Vec<u8>,
    pub(crate) receipt: serde_json::Value,
    pub(crate) succeeded: bool,
}

#[derive(Debug)]
pub(crate) enum ReleaseAdmission {
    Execute {
        generation: u64,
    },
    Retry {
        generation: u64,
        receipt: serde_json::Value,
    },
}

impl Default for NativeAuthority {
    fn default() -> Self {
        Self {
            generation: 0,
            inactive_project: None,
            retained_releases: BTreeMap::new(),
            retained_replacements: BTreeMap::new(),
            retired_replacement_ids: replacement::RetiredIds::default(),
            phase: NativePhase::Vacant,
        }
    }
}

impl NativeAuthority {
    pub(crate) fn next_generation(&mut self) -> Result<u64, String> {
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or_else(|| "native lifecycle generation exhausted".to_string())?;
        Ok(self.generation)
    }

    pub(crate) fn active(&self) -> Option<(u64, &dyn NativeDispatch)> {
        match &self.phase {
            NativePhase::Active {
                generation,
                application,
                ..
            } => Some((*generation, application.as_ref())),
            _ => None,
        }
    }

    pub(crate) fn active_mut(
        &mut self,
        expected_generation: u64,
    ) -> Result<&mut dyn NativeDispatch, String> {
        match &mut self.phase {
            NativePhase::Active {
                generation,
                application,
                ..
            } if *generation == expected_generation => Ok(application.as_mut()),
            _ => Err("native lifecycle generation is stale or unavailable".into()),
        }
    }

    pub(crate) fn active_generation(&self) -> Result<u64, String> {
        self.active()
            .map(|(generation, _)| generation)
            .ok_or_else(|| "native application is unavailable".to_string())
    }

    pub(crate) fn require_installing_generation(&self, expected: u64) -> Result<(), String> {
        match self.phase {
            NativePhase::Installing { generation, .. } if generation == expected => Ok(()),
            _ => Err("native bootstrap generation is stale".into()),
        }
    }

    pub(crate) fn unavailable_reason(&self) -> &'static str {
        match self.phase {
            NativePhase::Vacant => "native application is staged but not active",
            NativePhase::Installing { .. } => "native application installation is in progress",
            NativePhase::Active { .. } => "native application is active",
            NativePhase::Replacing { .. } => "native replacement is in progress or indeterminate",
            NativePhase::Releasing { .. } => "native application release is in progress",
            NativePhase::Released(ref tombstone) if tombstone.succeeded => {
                "native application authority was released"
            }
            NativePhase::Released(_) => "native application cleanup is indeterminate",
        }
    }

    pub(crate) fn reserve_install(&mut self) -> Result<u64, String> {
        match &self.phase {
            NativePhase::Vacant => {}
            NativePhase::Released(tombstone) if tombstone.succeeded => {}
            NativePhase::Installing { .. } => {
                return Err("native application bootstrap is already in progress".into());
            }
            NativePhase::Releasing { .. } => {
                return Err("native application release is in progress".into());
            }
            NativePhase::Replacing { .. } => {
                return Err("native application replacement blocks bootstrap".into());
            }
            NativePhase::Active { .. } => {
                return Err(
                    "native application is already installed; replace its document explicitly"
                        .into(),
                );
            }
            NativePhase::Released(_) => {
                return Err("native application release blocks re-entry".into());
            }
        }
        let generation = self
            .generation
            .checked_add(1)
            .ok_or_else(|| "native lifecycle generation exhausted".to_string())?;
        let phase = std::mem::replace(&mut self.phase, NativePhase::Vacant);
        let origin = match phase {
            NativePhase::Vacant => InstallOrigin::Vacant,
            NativePhase::Released(tombstone) if tombstone.succeeded => {
                InstallOrigin::Released(tombstone)
            }
            _ => unreachable!("install eligibility was validated before phase extraction"),
        };
        self.generation = generation;
        self.phase = NativePhase::Installing { generation, origin };
        Ok(generation)
    }

    pub(crate) fn rollback_install(&mut self, generation: u64) {
        let phase = std::mem::replace(&mut self.phase, NativePhase::Vacant);
        match phase {
            NativePhase::Installing {
                generation: active,
                origin,
            } if active == generation => {
                let _ = self.next_generation();
                self.phase = match origin {
                    InstallOrigin::Vacant => NativePhase::Vacant,
                    InstallOrigin::Released(tombstone) => NativePhase::Released(tombstone),
                };
            }
            other => self.phase = other,
        }
    }

    pub(crate) fn install(
        &mut self,
        generation: u64,
        application: Box<dyn NativeDispatch>,
    ) -> Result<(), String> {
        let phase = std::mem::replace(&mut self.phase, NativePhase::Vacant);
        match phase {
            NativePhase::Installing {
                generation: active,
                origin: _,
            } if active == generation => {
                self.phase = NativePhase::Active {
                    generation,
                    application,
                };
                Ok(())
            }
            other => {
                self.phase = other;
                Err("native bootstrap generation is stale".into())
            }
        }
    }

    pub(crate) fn admit_release(
        &mut self,
        request_id: &str,
        instance_id: &str,
        document_id: &str,
        expected_revision: u64,
        fingerprint: &[u8],
        cancelled_before_dispatch: bool,
    ) -> Result<ReleaseAdmission, String> {
        if let Some(tombstone) = self.retained_releases.get(request_id) {
            if tombstone.fingerprint != fingerprint {
                return Err(
                    "invalid_request:requestId was reused with a changed release body".into(),
                );
            }
            let mut receipt = tombstone.receipt.clone();
            receipt["retrieved"] = serde_json::Value::Bool(true);
            return Ok(ReleaseAdmission::Retry {
                generation: tombstone.generation,
                receipt,
            });
        }
        if cancelled_before_dispatch {
            return Err(
                "cancelled_before_dispatch:native release was cancelled before admission".into(),
            );
        }
        match &self.phase {
            NativePhase::Active { application, .. } => {
                let error = if application.instance_id() != instance_id {
                    Some("wrong_instance:native application instance mismatch")
                } else if application.document_id() != document_id {
                    Some("wrong_document:native document was replaced")
                } else if application.content_revision() != expected_revision {
                    Some("stale_revision:native content revision is stale")
                } else {
                    None
                };
                if let Some(error) = error {
                    return Err(error.into());
                }
            }
            NativePhase::Installing { .. } => {
                return Err("unavailable:native application installation is in progress".into());
            }
            NativePhase::Releasing { .. } => {
                return Err("unavailable:native application release is in progress".into());
            }
            NativePhase::Replacing { .. } => {
                return Err("unavailable:native application replacement is in progress".into());
            }
            NativePhase::Released(_) => {
                return Err("unavailable:native application authority was already released".into());
            }
            NativePhase::Vacant => {
                return Err("unavailable:native application is unavailable".into());
            }
        }
        let next_generation = self
            .generation
            .checked_add(1)
            .ok_or_else(|| "native lifecycle generation exhausted".to_string())?;
        let phase = std::mem::replace(&mut self.phase, NativePhase::Vacant);
        match phase {
            NativePhase::Active { application, .. } => {
                self.generation = next_generation;
                self.phase = NativePhase::Releasing {
                    generation: next_generation,
                    request_id: request_id.into(),
                    fingerprint: fingerprint.to_vec(),
                    application: Some(application),
                };
                Ok(ReleaseAdmission::Execute {
                    generation: next_generation,
                })
            }
            _ => unreachable!("release eligibility was validated before phase extraction"),
        }
    }

    pub(crate) fn finish_release(&mut self, tombstone: ReleaseTombstone) {
        self.expire_replacements();
        self.retained_releases
            .insert(tombstone.request_id.clone(), tombstone.clone());
        self.phase = NativePhase::Released(tombstone);
    }
}

/// Retained cleanup evidence, including stages completed before a terminal error.
/// A host owner must reconcile its own preview work before allowing re-entry.
pub(crate) struct NativeReleaseProgress {
    pub(crate) application: ApplicationReleaseReceipt,
    pub(crate) cancelled_preview: Vec<WorkId>,
    pub(crate) unresolved_preview: Vec<WorkId>,
    pub(crate) preview_error: Option<String>,
    pub(crate) preview_stage: ReconciliationStage,
}

impl NativeReleaseProgress {
    pub(crate) fn reconciliation_complete(&self) -> bool {
        self.application.transaction_stage == ReconciliationStage::Complete
            && self.application.cleanup_complete()
            && self.preview_stage == ReconciliationStage::Complete
            && self.unresolved_preview.is_empty()
    }
}

pub(crate) trait NativeDispatch: Send {
    fn instance_id(&self) -> &str;
    fn document_id(&self) -> &str;
    fn content_revision(&self) -> u64;
    /// Kind of the open document as discovery names it: `object` or `opacity`.
    fn document_kind(&self) -> &'static str { "opacity" }
    /// Only an active owner implementing the bounded raw object client opts in.
    fn object_client_available(&self) -> bool {
        false
    }
    /// Err refuses dispatch before any mutation or content revision advance.
    /// A committed operation must return its envelope, never a refusal.
    fn dispatch(&mut self, request: OpacityRequest) -> Result<ResponseEnvelope, String>;
    fn replace_document(&mut self, document: OpacityDocument) -> Result<Vec<JobReceipt>, String>;
    fn start_next_export_frame(&mut self, job_id: &str) -> Result<Option<PendingFrame>, String>;
    fn finish_export_frame(&mut self, pending: PendingFrame) -> Result<JobReceipt, String>;
    /// No successful default: each owner explicitly supports or rejects cleanup.
    fn release_project(&mut self) -> Result<NativeReleaseProgress, String>;
    fn release_progress(&self) -> Option<NativeReleaseProgress>;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<P, C, R> NativeDispatch for NativeApplication<P, C, R>
where
    P: StagedArtifactPort + Send + 'static,
    C: ExportCompositor + Send + 'static,
    R: ExportResourceResolver + Send + 'static,
{
    fn instance_id(&self) -> &str {
        NativeApplication::instance_id(self)
    }
    fn document_id(&self) -> &str {
        NativeApplication::document_id(self)
    }
    fn content_revision(&self) -> u64 {
        NativeApplication::content_revision(self)
    }
    fn dispatch(&mut self, request: OpacityRequest) -> Result<ResponseEnvelope, String> {
        Ok(NativeApplication::dispatch(self, request))
    }
    fn replace_document(&mut self, document: OpacityDocument) -> Result<Vec<JobReceipt>, String> {
        NativeApplication::replace_document(self, document)
    }
    fn start_next_export_frame(&mut self, job_id: &str) -> Result<Option<PendingFrame>, String> {
        NativeApplication::start_next_export_frame(self, job_id).map_err(|error| error.message)
    }
    fn finish_export_frame(&mut self, pending: PendingFrame) -> Result<JobReceipt, String> {
        NativeApplication::finish_export_frame(self, pending).map_err(|error| error.message)
    }
    fn release_project(&mut self) -> Result<NativeReleaseProgress, String> {
        Err("native application has no host preview cleanup owner".into())
    }
    fn release_progress(&self) -> Option<NativeReleaseProgress> {
        None
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Advance at most one frame per lock interval so cancellation and document
/// replacement can observe and terminalize a running job between frames.
pub(crate) fn spawn_export_pump(native: NativeState, generation: u64, job_id: String) {
    let _ = spawn_export_pump_with(native, generation, job_id, |task| {
        std::thread::Builder::new()
            .name("nemo-native-export".into())
            .spawn(task)
            .map(|_| ())
    });
}

type PumpTask = Box<dyn FnOnce() + Send + 'static>;

/// A failed OS thread allocation falls back to the calling transport worker,
/// so an already-accepted export cannot remain running without an owner.
fn spawn_export_pump_with(
    native: NativeState,
    generation: u64,
    job_id: String,
    spawn: impl FnOnce(PumpTask) -> io::Result<()>,
) -> bool {
    let thread_native = Arc::clone(&native);
    let thread_job = job_id.clone();
    match spawn(Box::new(move || {
        run_export_pump(thread_native, generation, thread_job)
    })) {
        Ok(()) => true,
        Err(_) => {
            run_export_pump(native, generation, job_id);
            false
        }
    }
}

fn run_export_pump(native: NativeState, generation: u64, job_id: String) {
    run_export_pump_with(native, generation, job_id, std::thread::yield_now);
}

fn run_export_pump_with(
    native: NativeState,
    generation: u64,
    job_id: String,
    mut between_locks: impl FnMut(),
) {
    loop {
        let pending = match native.lock() {
            Ok(mut guard) => guard
                .active_mut(generation)
                .and_then(|application| application.start_next_export_frame(&job_id)),
            Err(_) => return,
        };
        let Ok(Some(pending)) = pending else {
            return;
        };
        between_locks();
        let receipt = match native.lock() {
            Ok(mut guard) => guard
                .active_mut(generation)
                .and_then(|application| application.finish_export_frame(pending)),
            Err(_) => return,
        };
        if !matches!(receipt, Ok(receipt) if receipt.status == JobStatus::Running) {
            return;
        }
    }
}

#[cfg(test)]
pub(crate) fn run_export_pump_interleaved(
    native: NativeState,
    generation: u64,
    job_id: String,
    between_locks: impl FnMut(),
) {
    run_export_pump_with(native, generation, job_id, between_locks);
}

#[cfg(test)]
#[path = "native_dispatch_tests.rs"]
pub(crate) mod tests;
#[cfg(test)]
pub(crate) use tests::TerminalPump;
