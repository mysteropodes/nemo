//! Per-operation bodies of the staged object command dispatcher, moved verbatim out of
//! object_command_dispatch.rs (#2106). The common envelope, replay and revision checks already ran
//! there, so only the typed preparation and the sealed commit of each operation remain.
use crate::commands::HeldBatch;
use crate::history::object_history::object_command_dispatch::{
    MAX_SAFE_REVISION, OP_OBJECT_VECTOR, OP_PROPERTY_EDIT, OP_PROPERTY_TRACK_EDIT,
};
use crate::history::NativeObjectHistory;
use crate::request_receipts::{DispatchErrorCode, OpacityRequest, APPLICATION_API_VERSION};
use crate::transaction::{CompactResult, RetainedDisposition};

// These field-specific namespaces share preparation/commit, not action shapes.
pub(super) const OP_PROJECT_SETTINGS: &str = "command.document.object.project.settings.edit";
const OP_PROJECT_COMPOSITION: &str = "command.document.object.project.composition.edit";
const OP_PROJECT_CAMERA: &str = "command.document.object.project.camera.edit";
const OP_PROJECT_PALETTE: &str = "command.document.object.project.palette.edit";
const OP_PROJECT_GUIDE: &str = "command.document.object.project.guide.edit";
const OP_PROJECT_SHADOW: &str = "command.document.object.project.shadow.edit";
const OP_PROJECT_PERSPECTIVE: &str = "command.document.object.project.perspective.edit";
const OP_PROJECT_SYMMETRY: &str = "command.document.object.project.symmetry.edit";
const OP_PROJECT_WORKSPACE: &str = "command.document.object.project.workspace.edit";
const OP_PROJECT_COMMENTS: &str = "command.document.object.project.comments.edit";
const OP_PROJECT_CUSTOM_BRUSH: &str = "command.document.object.project.customBrushPreset.edit";

pub(super) fn is_project_settings_operation(operation: &str) -> bool {
    matches!(
        operation,
        OP_PROJECT_SETTINGS
            | OP_PROJECT_COMPOSITION
            | OP_PROJECT_CAMERA
            | OP_PROJECT_PALETTE
            | OP_PROJECT_GUIDE
            | OP_PROJECT_SHADOW
            | OP_PROJECT_PERSPECTIVE
            | OP_PROJECT_SYMMETRY
            | OP_PROJECT_WORKSPACE
            | OP_PROJECT_CUSTOM_BRUSH
            | OP_PROJECT_COMMENTS
    )
}

/// The commands a drag or a scrub commits on release: Motion values, the Motion box over several targets, stroke geometry.
const HELD_OPERATIONS: [&str; 3] = [
    OP_PROPERTY_EDIT,
    "command.document.object.property.batch",
    OP_OBJECT_VECTOR,
];

/// The steps of a drag over a selection and the revision they were read over.
#[derive(Debug)]
pub struct HeldSteps {
    over: String,
    batch: HeldBatch,
}

impl NativeObjectHistory {
    /// What the current revision becomes under `operation`, in a transient owner the caller evaluates and drops. The
    /// command runs through the dispatcher its commit uses, so the held picture is the one the commit gives. `self` is
    /// only read: no revision, history entry or receipt is added to it, and nothing the result publishes can reach it.
    pub fn held_edit(&self, operation: &str, payload: serde_json::Value) -> Result<Self, String> {
        if !HELD_OPERATIONS.contains(&operation) {
            return Err("this command cannot be held".into());
        }
        let mut held = self.hold()?;
        let request = OpacityRequest {
            api_version: APPLICATION_API_VERSION,
            request_id: "held-edit".into(),
            instance_id: self.instance_id().into(),
            document_id: self.document_id().into(),
            expected_revision: Some(self.content_revision()),
            operation: operation.into(),
            payload,
            cancelled_before_dispatch: false,
        };
        let reply = held
            .try_dispatch_object_command(&request)
            .map_err(|code| format!("held edit refused: {code:?}"))?
            .ok_or("held edit has no owner")?;
        match reply.error {
            None => Ok(held),
            Some(error) => Err(format!("held edit refused: {}", error.message)),
        }
    }
    fn hold(&self) -> Result<Self, String> {
        Ok(Self {
            owner: self
                .owner
                .hold()
                .ok_or("held edit revision is unavailable")?,
            undo: Vec::new(),
            redo: Vec::new(),
            labels: Default::default(),
            receipts: Default::default(),
        })
    }
    /// Keep the steps of `payload`, which `held_edit` has just accepted over the current revision, for the next pictures of its
    /// drag. `named` says which step takes which of their matrices.
    pub fn held_steps(&self, payload: &serde_json::Value, named: &[(usize, usize)]) -> Option<HeldSteps> {
        Some(HeldSteps {
            over: self.current_snapshot_id()?,
            batch: HeldBatch::read(payload, named)?,
        })
    }
    /// Whether `steps` were read over the revision that is current.
    pub fn held_steps_stand(&self, steps: &HeldSteps) -> bool {
        self.current_snapshot_id().as_ref() == Some(&steps.over)
    }
    /// `held_edit` of the steps kept, with other matrices. The bounds on the request and its reply are the ones the first picture
    /// met; everything that reads the document or a matrix runs again, on the preparation and the commit of the command itself.
    pub fn held_steps_edit(&self, steps: &HeldSteps, matrices: &[[f64; 6]]) -> Result<Self, String> {
        if !self.held_steps_stand(steps) {
            return Err("held steps are of another revision".into());
        }
        let mut held = self.hold()?;
        let candidate = held
            .owner
            .prepare_held_batch(&steps.batch, matrices)
            .map_err(|_| "held edit refused: Vector edit payload or target is invalid or unavailable.")?;
        held.commit_vector_edit(candidate)
            .map_err(|_| "held edit refused: Vector edit could not commit.")?;
        Ok(held)
    }
    fn current_snapshot_id(&self) -> Option<String> {
        self.acquire_snapshot(self.content_revision())
            .map(|current| current.snapshot_id().to_owned())
    }
    /// Raster-item / text-block edit: the typed preparation, the response-bound preflight and the sealed commit.
    pub(super) fn dispatch_item_edit_command(
        &mut self,
        request: &OpacityRequest,
        payload: &[u8],
    ) -> Result<CompactResult, (DispatchErrorCode, &'static str)> {
        match self.prepare_item_edit_json(payload) {
            Ok(candidate) => {
                let result = candidate.result();
                // The echoed stroke id comes from the request; check the complete success envelope
                // before publishing. This temporary reply is never retained.
                let preflight = RetainedDisposition::Exact {
                    content_revision: MAX_SAFE_REVISION,
                    outcome: Ok(CompactResult::ItemEdit(result.clone())),
                };
                if self.object_reply(request, &preflight).is_err() {
                    Err((
                        DispatchErrorCode::InvalidRequest,
                        "Item edit result exceeds the response bound.",
                    ))
                } else {
                    self.commit_item_edit(candidate)
                        .map(|_| CompactResult::ItemEdit(result))
                        .map_err(|code| (code, "Item edit could not commit."))
                }
            }
            Err(code) => Err((
                code,
                "Item edit payload or target is invalid or unavailable.",
            )),
        }
    }
    /// Editable-vector edit: the typed preparation, the response-bound preflight and the sealed commit.
    pub(super) fn dispatch_vector_edit_command(
        &mut self,
        request: &OpacityRequest,
        payload: &[u8],
    ) -> Result<CompactResult, (DispatchErrorCode, &'static str)> {
        match self.prepare_vector_edit_json(payload) {
            Ok(candidate) => {
                let result = candidate.result();
                // Imported stroke IDs may be large. Check the complete success
                // envelope before publishing; this temporary reply is never retained.
                let preflight = RetainedDisposition::Exact {
                    content_revision: MAX_SAFE_REVISION,
                    outcome: Ok(CompactResult::VectorEdit(result.clone())),
                };
                if self.object_reply(request, &preflight).is_err() {
                    Err((
                        DispatchErrorCode::InvalidRequest,
                        "Vector edit result exceeds the response bound.",
                    ))
                } else {
                    self.commit_vector_edit(candidate)
                        .map(|_| CompactResult::VectorEdit(result))
                        .map_err(|code| (code, "Vector edit could not commit."))
                }
            }
            Err(code) => Err((
                code,
                "Vector edit payload or target is invalid or unavailable.",
            )),
        }
    }
    /// Layer creation: the typed preparation and the sealed commit that reports the minted layer id.
    pub(super) fn dispatch_layer_create_command(
        &mut self,
        payload: &[u8],
    ) -> Result<CompactResult, (DispatchErrorCode, &'static str)> {
        match self.prepare_layer_create_json(payload) {
            Ok(candidate) => {
                let layer_uid = candidate.layer_uid().to_owned();
                self.commit_layer_create(candidate)
                    .map(|_| CompactResult::LayerCreated { layer_uid })
                    .map_err(|code| (code, "Layer creation could not commit."))
            }
            Err(code) => Err((code, "Layer creation payload is invalid.")),
        }
    }
    /// Persisted layer flags: the typed preparation and the sealed commit.
    pub(super) fn dispatch_layer_policy_command(
        &mut self,
        payload: &[u8],
    ) -> Result<CompactResult, (DispatchErrorCode, &'static str)> {
        match self.prepare_layer_policy_json(payload) {
            Ok(candidate) => {
                let before = self.content_revision();
                let disclosure = candidate.disclosure();
                self.commit_layer_policy(candidate)
                    .map(|revision| CompactResult::Command {
                        applied: revision != before,
                        history_entries_added: u64::from(revision != before && !disclosure),
                    })
                    .map_err(|code| (code, "Layer policy could not commit."))
            }
            Err(code) => Err((code, "Layer policy payload is invalid or target is absent.")),
        }
    }
    /// Layer visibility: the typed preparation and the sealed commit.
    pub(super) fn dispatch_layer_visibility_command(
        &mut self,
        payload: &[u8],
    ) -> Result<CompactResult, (DispatchErrorCode, &'static str)> {
        match self.prepare_layer_visibility_json(payload) {
            Ok(candidate) => {
                let before = self.content_revision();
                self.commit_layer_visibility(candidate)
                    .map(|revision| CompactResult::Command {
                        applied: revision != before,
                        history_entries_added: u64::from(revision != before),
                    })
                    .map_err(|code| (code, "Layer visibility could not commit."))
            }
            Err(code) => Err((
                code,
                "Layer visibility payload is invalid or target is absent.",
            )),
        }
    }
    /// Field-specific metadata deltas use one existing typed preparation/sealed commit.
    pub(super) fn dispatch_project_settings_command(
        &mut self,
        request: &OpacityRequest,
    ) -> Result<CompactResult, (DispatchErrorCode, &'static str)> {
        let payload = serde_json::to_vec(&request.payload).map_err(|_| {
            (
                DispatchErrorCode::InvalidRequest,
                "Project settings payload cannot be encoded.",
            )
        })?;
        let prepared = match request.operation.as_str() {
            OP_PROJECT_SETTINGS => self.prepare_project_settings_json(&payload),
            OP_PROJECT_COMPOSITION => self.prepare_composition_delta_json(&payload),
            OP_PROJECT_CAMERA => self.prepare_camera_delta_json(&payload),
            OP_PROJECT_PALETTE => self.prepare_palette_delta_json(&payload),
            OP_PROJECT_GUIDE => self.prepare_guide_delta_json(&payload),
            OP_PROJECT_SHADOW => self.prepare_shadow_delta_json(&payload),
            OP_PROJECT_PERSPECTIVE => self.prepare_perspective_delta_json(&payload),
            OP_PROJECT_SYMMETRY => self.prepare_symmetry_delta_json(&payload),
            OP_PROJECT_WORKSPACE => self.prepare_workspace_capture_json(&payload),
            OP_PROJECT_COMMENTS => self.prepare_comments_delta_json(&payload),
            OP_PROJECT_CUSTOM_BRUSH => self.prepare_custom_brush_delta_json(&payload),
            _ => {
                return Err((
                    DispatchErrorCode::InvalidRequest,
                    "Unsupported project metadata edit.",
                ))
            }
        };
        match prepared {
            Ok(candidate) => {
                let before = self.content_revision();
                self.commit_project_settings(candidate)
                    .map(|revision| CompactResult::Command {
                        applied: revision != before,
                        history_entries_added: u64::from(revision != before),
                    })
                    .map_err(|code| (code, "Project settings could not commit."))
            }
            Err(DispatchErrorCode::Unavailable) => Err((
                DispatchErrorCode::Unavailable,
                if request.operation == OP_PROJECT_SETTINGS {
                    self.project_length_refusal(&payload)
                } else {
                    None
                }
                .unwrap_or("Native project settings are unavailable."),
            )),
            Err(code) => Err((
                code,
                "Project settings payload is invalid or project is absent.",
            )),
        }
    }
    /// Property value and track edits: the typed preparation and the sealed commit.
    pub(super) fn dispatch_property_edit_command(
        &mut self,
        request: &OpacityRequest,
        payload: &[u8],
    ) -> Result<CompactResult, (DispatchErrorCode, &'static str)> {
        let candidate = if request.operation == OP_PROPERTY_TRACK_EDIT {
            self.prepare_property_track_edit_json(payload)
        } else {
            self.prepare_property_edit_json(payload)
        };
        match candidate {
            Ok(candidate) => {
                let before = self.content_revision();
                self.commit_property_edit(candidate)
                    .map(|revision| CompactResult::Command {
                        applied: revision != before,
                        history_entries_added: u64::from(revision != before),
                    })
                    .map_err(|code| (code, "Property edit could not commit."))
            }
            Err(code) => Err((
                code,
                "Property edit payload or target is invalid or unavailable.",
            )),
        }
    }
    /// The application supplies the real evaluator; this layer owns only sealing/commit.
    pub(super) fn dispatch_property_bake_command(
        &mut self,
        payload: &[u8],
        bake: impl FnOnce(
            &Self,
            &[u8],
        ) -> Result<crate::commands::PreparedPropertyEdit, DispatchErrorCode>,
    ) -> Result<CompactResult, (DispatchErrorCode, &'static str)> {
        let before = self.content_revision();
        bake(self, payload)
            .and_then(|candidate| self.commit_property_edit(candidate))
            .map(|revision| CompactResult::Command {
                applied: revision != before,
                history_entries_added: u64::from(revision != before),
            })
            .map_err(|code| {
                (
                    code,
                    "Property bake is invalid, unavailable or could not commit.",
                )
            })
    }
    /// Object fill: the typed preparation and the sealed commit.
    pub(super) fn dispatch_fill_command(
        &mut self,
        payload: &[u8],
    ) -> Result<CompactResult, (DispatchErrorCode, &'static str)> {
        match self.prepare_fill_json(payload) {
            Ok(candidate) => {
                let before = self.content_revision();
                self.commit_fill(candidate)
                    .map(|revision| CompactResult::Command {
                        applied: revision != before,
                        history_entries_added: u64::from(revision != before),
                    })
                    .map_err(|code| (code, "Object fill could not commit."))
            }
            Err(code) => Err((code, "Object fill payload is invalid or target is absent.")),
        }
    }
}
