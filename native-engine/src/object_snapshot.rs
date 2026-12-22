//! Immutable staged object reads, including common envelopes; no host activation.
use crate::object_codec::{
    self, object_deserialize, ObjectCodecError, ObjectCodecErrorKind, ObjectDocument, ObjectRecord,
    ObjectTarget,
};
use crate::request_receipts::{
    DispatchErrorCode, OpacityRequest, ResponseEnvelope, APPLICATION_API_VERSION,
};
pub use crate::revision::ObjectSnapshot;
#[path = "object_read_admission.rs"]
mod admission;
use admission::envelope_identifier;
#[cfg(feature = "font_asset_admission")]
#[path = "object_text_font_resources.rs"]
pub(crate) mod object_text_font_resources;
// L03-O (#2109): rig weight / nearest-location / IK kernels for the rig edit transaction (same layering reason).
#[path = "object_rig_edit_read.rs"]
#[allow(dead_code)]
pub(crate) mod object_rig_edit_read;
// L03-Q (#2109): the pinned rig pose evaluation for the commit-pose transaction (commands may not import evaluation).
#[path = "object_rig_pose_read.rs"]
#[allow(dead_code)]
pub(crate) mod object_rig_pose_read;
// #2372: the evaluated parent pivot bases of Parent A keeping the world pose (commands may not import evaluation).
#[path = "object_parent_pivot_read.rs"]
pub(crate) mod object_parent_pivot_read;
// L03-L (#2109): image-mesh retopology through the evaluation kernel (commands may not import it).
#[path = "object_image_mesh_edit_read.rs"]
#[allow(dead_code)]
pub(crate) mod object_image_mesh_edit_read;
// L01-G (#2107): parametric-shape rebuild / move / scale through the evaluation kernels (same reason).
#[path = "object_parametric_edit_read.rs"]
#[allow(dead_code)]
pub(crate) mod object_parametric_edit_read;
#[cfg(feature = "evaluation")]
#[path = "object_subselect_read.rs"]
mod subselect_read;
#[path = "object_subselect_view.rs"]
mod subselect_view;
pub use subselect_view::SubselectReadProjection;
pub(crate) use subselect_view::{Listing, Listings, SubselectReadItem};
#[path = "object_project_metadata_dispatch.rs"]
mod project_metadata_dispatch;
#[cfg(all(test, feature = "test-commands"))]
#[path = "../tests/object_property_metadata_dispatch.rs"]
mod property_metadata_dispatch_tests;
#[path = "object_property_metadata_read.rs"]
mod property_metadata_read;
#[path = "object_property_conditional_rows.rs"]
mod property_conditional_rows;
#[path = "object_property_shape_rows.rs"]
mod property_shape_rows;
#[cfg(all(test, feature = "test-commands"))]
#[path = "../tests/object_property_metadata_read.rs"]
mod property_metadata_tests;
#[cfg(all(test, feature = "test-commands"))]
#[path = "../tests/object_property_public_read.rs"]
mod property_public_read_tests;
#[path = "object_property_read.rs"]
mod property_read;
#[path = "object_property_geometry_read.rs"]
mod property_geometry_read;
#[cfg(all(test, feature = "evaluation"))]
#[path = "../tests/object_property_layer_bounds.rs"]
mod property_layer_bounds_tests;
#[path = "object_text_read.rs"]
mod text_read;
#[cfg(all(
    test,
    any(feature = "test-commands", feature = "application"),
    feature = "history",
    feature = "project_media_codec",
    feature = "font_asset_admission"
))]
#[path = "../tests/object_text_read.rs"]
mod text_read_tests;
#[cfg(feature = "evaluation")]
#[path = "object_timing_snapshot.rs"]
mod timing;
// #2256: the read-only component model (contexts, layers, instances) over the context resolver.
#[path = "object_component_read.rs"]
mod component_read;
// #2256: the pure enter/exit component-context transition (view state, no revision).
#[path = "object_workspace_context.rs"]
mod workspace_context;
// L03-M (#2109): widget write planning through the evaluation kernel (commands may not import it).
#[path = "object_widget_read.rs"]
pub(crate) mod widget_read;
// #2255: the presentation read of the widget layers (pad geometry, puck, axes) for the ordinary gesture.
#[path = "object_widget_presentation.rs"]
mod widget_presentation;
#[path = "object_widget_view.rs"]
mod widget_view;
// #2358 D23: the onion / Ghost All presentation read; the retained ghost query (application layer) implements its facts.
#[path = "object_ghost_view.rs"]
mod ghost_view;
// #2255: the presentation read of one layer's rig (bones, handles, influence circles, binds, weights) for the Rig canvas tool.
#[path = "object_rig_presentation.rs"]
mod rig_presentation;
#[path = "object_rig_view.rs"]
mod rig_view;
// #2255: the candidate rig of a held pose drag and the world map of a rig layer with Motion (presentation only).
#[path = "object_rig_preview.rs"]
mod rig_preview;
#[path = "object_rig_placement.rs"]
mod rig_placement;
use serde::{Deserialize, Serialize};
#[cfg(feature = "evaluation")]
pub use timing::LayerTimingReadResponse;
const MAX_MESSAGE_BYTES: usize = 4096;
enum ReadAdmission {
    Accepted(Vec<u8>),
    Refused(ResponseEnvelope),
}
#[path = "object_image_mesh_snapshot.rs"]
mod image_mesh_read;
pub use image_mesh_read::{ImageMeshReadFailure, ImageMeshReadProjection};

#[cfg(all(feature = "history", feature = "project_media_codec"))]
#[path = "object_project_admission.rs"]
mod project_admission;
#[cfg(all(feature = "history", feature = "project_media_codec"))]
pub(crate) use project_admission::PreparedReferenceAttachment;

// L06-H (lane #2112): typed preparation of an asset attach / remove from one snapshot.
#[cfg(all(feature = "history", feature = "project_media_codec"))]
#[path = "object_raster_asset_prepare.rs"]
#[allow(dead_code)]
mod object_raster_asset_prepare;
#[cfg(all(feature = "history", feature = "project_media_codec"))]
pub(crate) use object_raster_asset_prepare::{AssetEdit, PreparedAssetEdit};

#[cfg(all(feature = "history", feature = "project_media_codec"))]
#[path = "object_project_wire_admission.rs"]
mod project_wire_admission;

// L06-E (lane #2112): immutable per-asset decoded-pixel handle (reads only; no owner authority).
#[cfg(all(feature = "history", feature = "project_media_codec"))]
#[path = "object_raster_asset_resources.rs"]
#[allow(dead_code)]
pub(crate) mod object_raster_asset_resources;

#[cfg(all(feature = "history", feature = "project_media_codec"))]
use crate::revision::{
    shared_image_resource_budget, ImageResourceBudget, ImageResourceCharge, ImageResourceError,
};
#[cfg(all(feature = "history", feature = "project_media_codec"))]
use object_codec::PngWorkspace;
// Shared within the read-query layer, available without the application feature.
#[cfg(all(feature = "history", feature = "project_media_codec"))]
pub(crate) struct ChargedPngWorkspace {
    storage: Box<PngWorkspace>,
    _charge: ImageResourceCharge,
}
#[cfg(all(feature = "history", feature = "project_media_codec"))]
impl AsMut<PngWorkspace> for ChargedPngWorkspace {
    fn as_mut(&mut self) -> &mut PngWorkspace {
        &mut self.storage
    }
}
#[cfg(all(feature = "history", feature = "project_media_codec"))]
pub(crate) fn charged_png_workspace(
    budget: &ImageResourceBudget,
    initialize: impl FnOnce() -> Result<PngWorkspace, ImageResourceError>,
) -> Result<ChargedPngWorkspace, ImageResourceError> {
    // Fields destroy storage before charge, including error/unwind in initialization.
    let mut charge = budget.reserve(std::mem::size_of::<PngWorkspace>())?;
    let storage = charge.allocate_value(initialize)?;
    Ok(ChargedPngWorkspace {
        storage,
        _charge: charge,
    })
}
#[cfg(all(feature = "history", feature = "project_media_codec"))]
fn validate_png_in_domain(
    source: &[u8],
    png: object_codec::ImageAssetLimits,
    cpu: &ImageResourceBudget,
) -> Result<(), object_codec::ProjectWireError> {
    object_codec::validate_png_with_buffers(
        source,
        png,
        || {
            charged_png_workspace(cpu, || Ok(PngWorkspace::new()))
                .map_err(|_| object_codec::ProjectWireError::Budget)
        },
        |n| {
            cpu.allocate_bytes(n)
                .map_err(|_| object_codec::ProjectWireError::Budget)
        },
    )
    .map(|_| ())
}

#[cfg(all(test, feature = "history", feature = "project_media_codec"))]
#[path = "../tests/object_project_admission.rs"]
mod managed_tests;


#[derive(Debug)]
struct ReadRequest {
    api_version: u32,
    request_id: String,
    instance_id: String,
    document_id: String,
    operation: String,
    payload: ReadPayload,
}
#[derive(Debug)]
struct ReadPayload {
    at_revision: u64,
    stable_target: ObjectTarget,
}

object_deserialize!(ReadRequest {
    api_version: u32,
    request_id: String,
    instance_id: String,
    document_id: String,
    operation: String,
    payload: ReadPayload
});
object_deserialize!(ReadPayload {
    at_revision: u64,
    stable_target: ObjectTarget
});

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectReadResponse {
    api_version: u32,
    request_id: String,
    instance_id: String,
    document_id: String,
    content_revision: u64,
    ok: bool,
    result: ObjectReadResult,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ObjectReadResult {
    at_revision: u64,
    document_snapshot_id: String,
    object: ObjectRecord,
}

impl ObjectSnapshot {
    /// Shared strict drawing admission for the private composite-owner entry.
    pub(crate) fn validate_drawing(document: &ObjectDocument) -> Result<(), ObjectCodecError> {
        object_codec::validate_storage(document)
    }
    /// Constructor revalidates even a caller's directly deserialized struct.
    /// Each admitted instance is a fresh incarnation; nothing edits revision 0.
    pub fn new(
        instance_id: impl Into<String>,
        document: ObjectDocument,
    ) -> Result<Self, ObjectCodecError> {
        object_codec::validate_storage(&document)?;
        let instance_id = instance_id.into();
        if instance_id.is_empty() {
            return Err(ObjectCodecError::new(
                ObjectCodecErrorKind::Invalid,
                "instanceId must be nonempty",
            ));
        }
        Self::from_admitted(instance_id, document)
            .map_err(|message| ObjectCodecError::new(ObjectCodecErrorKind::Invalid, message))
    }

    /// Staged shared-envelope read only. Unrepresentable correlation identities
    /// return a typed error rather than echoing unbounded IDs or fabricating IDs.
    /// This typed entry cannot detect duplicate members already lost in a Value.
    pub fn dispatch(&self, request: OpacityRequest) -> Result<ResponseEnvelope, DispatchErrorCode> {
        self.dispatch_with_image_mesh_view(request, Err(ImageMeshReadFailure::Unpresented))
    }

    /// A native retained-scene projection is a read port, never execution authority.
    pub fn dispatch_with_image_mesh_view(
        &self,
        request: OpacityRequest,
        image_mesh_view: Result<&ImageMeshReadProjection, ImageMeshReadFailure>,
    ) -> Result<ResponseEnvelope, DispatchErrorCode> {
        let encoded = match self.read_admission(&request)? {
            ReadAdmission::Accepted(bytes) => bytes,
            ReadAdmission::Refused(response) => return Ok(response),
        };
        let failure = |code, message| Ok(self.read_failure(&request, code, message));
        #[cfg(feature = "evaluation")]
        if request.operation == "query.document.object" && request.payload.get("subselect").is_some() {
            return self.dispatch_subselect_read(&request);
        }
        if request.operation == "query.document.object" && request.payload.get("view").is_some() {
            if request.payload["view"]["kind"] == "presentation" {
                return self
                    .dispatch_presentation_read(&request, Err(ImageMeshReadFailure::Unpresented));
            }
            return self.dispatch_image_mesh_read(&request, image_mesh_view);
        }
        if request.operation == "query.document.object.text" {
            return self.dispatch_text_read(&request);
        }
        if request.operation == "query.document.object.serialize" {
            return self.serialize_response(&request);
        }
        #[cfg(feature = "evaluation")]
        if request.operation == "query.document.object.layer.timing" {
            return self.dispatch_layer_timing(&request);
        }
        if request.operation == "query.document.object.property.metadata" {
            return self.dispatch_property_metadata(&request);
        }
        if request.operation == component_read::OPERATION {
            return self.dispatch_component_read(&request);
        }
        if request.operation == workspace_context::OPERATION {
            return self.dispatch_workspace_context(&request);
        }
        if request.operation == "query.document.object.property.read" {
            return self.dispatch_property_read(&request);
        }
        if let Some(response) = self.dispatch_project_metadata_read(&request)? {
            return Ok(response);
        }
        if request.operation != "query.document.object" {
            return failure(
                DispatchErrorCode::InvalidRequest,
                "Unsupported object read operation.",
            );
        }
        let read = match self.query_json(&encoded) {
            Ok(read) => read,
            Err(code) => return failure(code, "Object read selector is invalid or unavailable."),
        };
        let response = ResponseEnvelope {
            api_version: APPLICATION_API_VERSION,
            request_id: request.request_id.clone(),
            instance_id: self.instance_id().to_owned(),
            document_id: self.document_id().to_owned(),
            content_revision: self.content_revision(),
            ok: true,
            result: Some(
                serde_json::to_value(read.result).map_err(|_| DispatchErrorCode::Internal)?,
            ),
            error: None,
        };
        if !matches!(
            serde_json::to_vec(&response).map(|bytes| bytes.len()),
            Ok(0..=MAX_MESSAGE_BYTES)
        ) {
            return failure(
                DispatchErrorCode::Unavailable,
                "Complete object read exceeds the 4096-byte response limit.",
            );
        }
        Ok(response)
    }

    fn serialize_response(
        &self,
        request: &OpacityRequest,
    ) -> Result<ResponseEnvelope, DispatchErrorCode> {
        let failure = |code, message| Ok(self.read_failure(request, code, message));
        let revision = request
            .payload
            .get("atRevision")
            .and_then(serde_json::Value::as_u64);
        if request.payload.as_object().is_none_or(|p| p.len() != 1)
            || !revision.is_some_and(|r| r <= 9_007_199_254_740_991)
        {
            return failure(
                DispatchErrorCode::InvalidRequest,
                "Object serialization requires only atRevision.",
            );
        }
        if revision != Some(self.content_revision()) {
            return failure(
                DispatchErrorCode::NotFound,
                "Object serialization revision is unavailable.",
            );
        }
        if self.project().is_some() {
            return failure(
                DispatchErrorCode::Unavailable,
                "Project persistence is unavailable through drawing-only serialization.",
            );
        }
        let bytes = match object_codec::encode_storage_project(self.document()) {
            Ok(bytes) => bytes,
            Err(_) => {
                return failure(
                    DispatchErrorCode::Internal,
                    "Object serialization codec failed.",
                )
            }
        };
        let document_json = match String::from_utf8(bytes) {
            Ok(json) => json,
            Err(_) => {
                return failure(
                    DispatchErrorCode::Internal,
                    "Object serialization UTF-8 is invalid.",
                )
            }
        };
        let response = ResponseEnvelope {
            api_version: APPLICATION_API_VERSION,
            request_id: request.request_id.clone(),
            instance_id: self.instance_id().into(),
            document_id: self.document_id().into(),
            content_revision: self.content_revision(),
            ok: true,
            error: None,
            result: Some(serde_json::json!({"atRevision":self.content_revision(),
                "documentSnapshotId":self.snapshot_id(),"documentJson":document_json})),
        };
        if !matches!(
            serde_json::to_vec(&response).map(|bytes| bytes.len()),
            Ok(0..=MAX_MESSAGE_BYTES)
        ) {
            return failure(
                DispatchErrorCode::Unavailable,
                "Complete object serialization exceeds the 4096-byte response limit.",
            );
        }
        Ok(response)
    }

    /// Direct bytes preserve duplicate-member rejection. Typed errors must be
    /// wrapped by a later admitted transport; this is not the active dispatcher.
    pub fn query_json(&self, bytes: &[u8]) -> Result<ObjectReadResponse, DispatchErrorCode> {
        let request: ReadRequest =
            serde_json::from_slice(bytes).map_err(|_| DispatchErrorCode::InvalidRequest)?;
        if request.api_version != 2
            || request.operation != "query.document.object"
            || request.request_id.is_empty()
            || request.instance_id.is_empty()
            || request.document_id.is_empty()
            || request.payload.at_revision > 9_007_199_254_740_991
            || !self.document().valid_target(&request.payload.stable_target)
        {
            return Err(DispatchErrorCode::InvalidRequest);
        }
        if request.instance_id != self.instance_id() {
            return Err(DispatchErrorCode::WrongInstance);
        }
        if request.document_id != self.document_id() {
            return Err(DispatchErrorCode::WrongDocument);
        }
        if self
            .document()
            .reference_unavailable(&request.payload.stable_target)
        {
            return Err(DispatchErrorCode::Unavailable);
        }
        if request.payload.at_revision != self.content_revision() {
            return Err(DispatchErrorCode::NotFound);
        }
        let object = self
            .document()
            .objects()
            .iter()
            .find(|object| object.target() == &request.payload.stable_target)
            .ok_or(DispatchErrorCode::NotFound)?
            .clone();
        Ok(ObjectReadResponse {
            api_version: 2,
            request_id: request.request_id,
            instance_id: self.instance_id().to_owned(),
            document_id: self.document_id().to_owned(),
            content_revision: self.content_revision(),
            ok: true,
            result: ObjectReadResult {
                at_revision: self.content_revision(),
                document_snapshot_id: self.snapshot_id().to_owned(),
                object,
            },
        })
    }
}

#[cfg(feature = "application")]
#[path = "object_tween_read.rs"]
pub(crate) mod tween_read;
#[cfg(feature = "application")]
#[path = "tween_bitmap_resources.rs"]
pub(crate) mod tween_resources;
#[cfg(all(feature = "application", feature = "project_media_codec"))]
#[path = "object_vector_rebake_bake.rs"]
pub(crate) mod vector_rebake;

/// Whether each frame gate (the raw route, then the owner route with its Motion port) consumes every Motion holder of
/// `document`. A command that would take a drawable document to an undrawable one refuses instead (component convert).
#[cfg(feature = "evaluation")]
pub(crate) fn motion_holders_drawable(document: &ObjectDocument) -> [bool; 2] {
    use crate::evaluation::object_vector_kernels::render_vector_eval::{
        holders_fully_consumed, params::holders_fully_consumed_with_motion,
    };
    [holders_fully_consumed(document), holders_fully_consumed_with_motion(document)]
}

/// The revision the frames of `snapshot` are drawn from: without the parent links no join can draw (render_vector_eval_links.rs).
pub(crate) fn drawn_revision(snapshot: &ObjectSnapshot) -> Option<ObjectSnapshot> {
    #[cfg(feature = "evaluation")]
    return crate::evaluation::object_vector_kernels::render_vector_eval::links::drawn_revision(snapshot);
    #[cfg(not(feature = "evaluation"))]
    {
        let _ = snapshot;
        None
    }
}

/// Whether the document still draws once `layer` has its new parent: a link no join can draw, or one that would leave the frame
/// unavailable (it was not before), is refused by the command instead of being cut out of every frame.
#[cfg(feature = "evaluation")]
pub(crate) fn parent_link_drawable(before: &ObjectDocument, after: &ObjectDocument, layer: usize) -> bool {
    use crate::evaluation::object_vector_kernels::render_vector_eval::links::link_drawable;
    // A v1 document has no links at all; its codec says so.
    after.format_version() != 2 || link_drawable(after, layer) && (!motion_holders_drawable(before)[1] || motion_holders_drawable(after)[1])
}
