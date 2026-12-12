//! Lane-9 native vector/media export aggregator (declaration-only).
//!
//! Declared once from `export_job.rs`; each lane-9 export kernel adds one child
//! here so the shared parent never grows.

#[path = "native_vector_export_job.rs"]
pub(crate) mod native_vector_export_job;

#[path = "native_vector_export_svg.rs"]
pub(crate) mod native_vector_export_svg;

#[path = "native_vector_export_lottie.rs"]
pub(crate) mod native_vector_export_lottie;

#[path = "native_vector_export_lottie_job.rs"]
pub(crate) mod native_vector_export_lottie_job;

#[path = "native_vector_export_rive.rs"]
pub(crate) mod native_vector_export_rive;

#[path = "native_vector_export_rive_job.rs"]
pub(crate) mod native_vector_export_rive_job;

#[path = "native_vector_export_rive_conversation.rs"]
pub(crate) mod native_vector_export_rive_conversation;

#[path = "native_vector_export_rive_mcp.rs"]
pub(crate) mod native_vector_export_rive_mcp;

/// The public names of the vector export jobs, listed one by one; `export_job` re-exports this
/// module at its own path, so callers keep naming `export_job::<name>`.
pub mod exports {
    pub use crate::export_job::native_vector_export::native_vector_export_lottie_job::{
        export_object_lottie, export_pinned_object_lottie, LottieCarry, ObjectLottieExportRequest,
        DEFAULT_LOTTIE_BACKGROUND, MAX_OBJECT_LOTTIE_FRAMES, OBJECT_LOTTIE_FILE_NAME,
    };
    pub use crate::export_job::native_vector_export::native_vector_export_rive_job::{
        export_object_rive, plan_object_rive, ObjectRiveExportOutcome, ObjectRiveExportRequest, RiveCarry,
        RiveEditorPort, MAX_OBJECT_RIVE_FRAMES,
    };
    pub use crate::export_job::native_vector_export::native_vector_export_rive_conversation::{
        ObjectRiveExportStep, RiveConversation,
    };
    pub use crate::export_job::native_vector_export::native_vector_export_rive_mcp::{
        plan_pinned_object_rive, rive_artboard_name, RiveMcpEditor, RiveMcpTransport,
        RIVE_EDITOR_MCP_HEADERS, RIVE_EDITOR_MCP_URL,
    };
}

#[path = "native_ae_camera_export.rs"]
pub(crate) mod native_ae_camera_export;

#[path = "native_ae_camera_export_route.rs"]
pub(crate) mod native_ae_camera_export_route;
