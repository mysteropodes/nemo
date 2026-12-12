//! Desktop admission and routing of a native Rive export behind a fake editor (#2357).
//! Run with `cargo test native_object_rive`.
use super::{converse, step, Registry, RiveRun, Stepped};
use crate::application_mcp::ApplicationMcp;
use crate::native_application_contract::host_error;
use crate::native_dispatch::NativeObjectHost;
use crate::native_object_desktop_export::{
    admit_request, AdmittedExport, ObjectExportFormat, ObjectExportReceipt,
};
use native_engine::export_job::{RiveCarry, RiveEditorPort};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The frame count of a native New project.
const TOTAL_FRAMES: u32 = 120;
const ARTBOARD: &str = "Nemo Export 2026-12-11 09:30";

/// Records every call; answers with the ids the conversation reads, `{}` otherwise.
#[derive(Default)]
struct Editor {
    calls: Vec<String>,
}
impl RiveEditorPort for Editor {
    fn call(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        let at = self.calls.len();
        self.calls.push(tool.to_owned());
        Ok(match args["command"].as_str().unwrap_or("") {
            "createArtboard" => json!({"artboards":[{"id":format!("a{at}")}]}),
            "createLinearAnimations" => json!({"animations":[{"id":"anim"}]}),
            "addComponents" => json!({"components":[{"id":"c"}]}),
            _ => json!({}),
        })
    }
}

/// A real native New project (64x64, 24 fps, 120 frames) and a Rive request for its first 40
/// frames: no destination, the Rive byte budget.
fn fixture() -> (ApplicationMcp, Value) {
    let state = ApplicationMcp::default();
    let create = json!({"apiVersion":2,"requestId":"rive-range-new","instanceId":state.instance_id(),
        "newProject":{"canvasW":64,"canvasH":64,"fps":24.0}});
    let created =
        crate::native_object_bootstrap::bootstrap_raw(&state, &create.to_string()).unwrap();
    let created = serde_json::to_value(created).unwrap();
    let info = state
        .native_project_info(created["documentId"].as_str().unwrap())
        .unwrap();
    assert_eq!(info["totalFrames"], json!(TOTAL_FRAMES));
    let raw = json!({"apiVersion":2,"requestId":"main-rive-export","instanceId":state.instance_id(),
        "documentId":info["documentId"],"contentRevision":info["contentRevision"],
        "documentSnapshotId":info["documentSnapshotId"],"lifecycleGeneration":info["lifecycleGeneration"],
        "contextId":"scene-root","scopeKind":"authored","frame":0,
        "frameRange":{"start":0,"end":39},
        "outputSpec":{"kind":"frame","format":"rgba8","width":64,"height":64,"colorInterpretation":"srgb","alphaMode":"straight"},
        "viewport":{"cssBounds":{"x":0,"y":0,"width":64,"height":64},"physicalExtent":{"width":64,"height":64},
        "compositionExtent":{"width":64,"height":64},"reportedDpr":1},
        "destinationDirectory":"",
        "maximumEncodedBytes":NativeObjectHost::MAX_RIVE_EXPORT_BYTES,"format":"rive"});
    (state, raw)
}
fn admits(state: &ApplicationMcp, raw: &Value) -> bool {
    // No filesystem scope is asked about: a Rive export names no path.
    admit_request(&raw.to_string(), state.instance_id(), |_| false).is_ok()
}
/// The production driver's loop without its main-thread hops: one owner borrow per batch, until
/// the range is planned or ends; Motion is sealed by the owner borrow itself. The conversation is
/// then held on another thread with nothing of the application state, as production holds it.
fn drive(
    state: &ApplicationMcp,
    admitted: &AdmittedExport,
    editor: &mut Editor,
    cancelled: &AtomicBool,
) -> (ObjectExportReceipt, Vec<usize>) {
    let mut carry = RiveCarry::default();
    let mut batches = Vec::new();
    loop {
        let run = RiveRun {
            carry: &mut carry,
            artboard_name: ARTBOARD,
            cancelled,
        };
        let stepped = step(state, admitted, run, |batch| {
            batches.push(batch.consumer.frames.len());
            batch
                .run()
                .map_err(|message| host_error("unavailable", message))
        })
        .unwrap();
        let receipt = match stepped {
            Stepped::Conversation(conversation) => {
                let signal = cancelled.load(std::sync::atomic::Ordering::Acquire);
                let receipt = std::thread::scope(|scope| {
                    scope
                        .spawn(|| {
                            let cancelled = AtomicBool::new(signal);
                            converse(admitted, conversation, &mut *editor, &cancelled)
                        })
                        .join()
                        .unwrap()
                });
                return (receipt.unwrap(), batches);
            }
            Stepped::Receipt(receipt) if receipt.status != "running" => return (receipt, batches),
            Stepped::Receipt(receipt) => receipt,
        };
        assert!(!receipt.published && receipt.cleanup_complete && receipt.rive.is_none());
        assert_eq!(receipt.external_effect_disposition, "none");
    }
}

#[test]
fn native_object_rive_admission_takes_the_engine_frame_cap_its_budget_and_no_destination() {
    let (state, raw) = fixture();
    assert_eq!(NativeObjectHost::MAX_RIVE_EXPORT_FRAMES, 1200);
    let admitted = admit_request(&raw.to_string(), state.instance_id(), |_| false).unwrap();
    assert_eq!(admitted.request.format, ObjectExportFormat::Rive);
    assert!(admitted.destination.as_os_str().is_empty());

    let mut whole = raw.clone();
    whole["frameRange"] = json!({"start":0,"end":1199});
    assert!(admits(&state, &whole), "admission only bounds the range");
    whole["frameRange"] = json!({"start":0,"end":1200});
    assert!(!admits(&state, &whole), "1201 frames exceed the cap");
    let mut heavier = raw.clone();
    heavier["maximumEncodedBytes"] = json!(NativeObjectHost::MAX_RIVE_EXPORT_BYTES + 1);
    assert!(!admits(&state, &heavier));
    let mut named = raw.clone();
    named["destinationDirectory"] = json!("/tmp/walk.riv");
    assert!(
        !admits(&state, &named),
        "the editor is the only destination"
    );
    let mut listed = raw.clone();
    listed.as_object_mut().unwrap().remove("frameRange");
    listed["frames"] = json!([0, 1]);
    assert!(!admits(&state, &listed), "a Rive export is a range");
    let mut guides = raw.clone();
    guides["includeShadowGuides"] = json!(true);
    assert!(!admits(&state, &guides));
    let mut endpoint = raw.clone();
    endpoint["endpoint"] = json!("http://example.com/mcp");
    assert!(!admits(&state, &endpoint), "no request names an editor");
}

#[test]
fn native_object_rive_range_past_the_pinned_document_never_reaches_the_target() {
    let (state, mut raw) = fixture();
    raw["frame"] = json!(100);
    raw["frameRange"] = json!({"start":100,"end":TOTAL_FRAMES});
    let admitted = admit_request(&raw.to_string(), state.instance_id(), |_| false).unwrap();
    let mut carry = RiveCarry::default();
    let run = RiveRun {
        carry: &mut carry,
        artboard_name: ARTBOARD,
        cancelled: &AtomicBool::new(false),
    };
    let refused = step(&state, &admitted, run, |_| {
        Err(host_error("internal", "unexpected target"))
    });
    // `Stepped` holds the conversation, which has no `Debug`: match rather than `unwrap_err`.
    let Err(refused) = refused else {
        panic!("a range past the pinned document is refused");
    };
    assert_eq!(
        refused.message,
        "native object sequence range exceeds the pinned document"
    );
    assert_eq!(carry.read(), 0);
}

#[test]
fn native_object_rive_main_route_holds_one_conversation_over_a_range_longer_than_one_batch() {
    // Forty frames cross the 32-frame Motion batch: two owner borrows, one conversation.
    let (state, raw) = fixture();
    let admitted = admit_request(&raw.to_string(), state.instance_id(), |_| false).unwrap();
    let mut editor = Editor::default();
    let (result, batches) = drive(&state, &admitted, &mut editor, &AtomicBool::new(false));
    assert_eq!(batches, [32, 8]);
    assert_eq!(result.status, "succeeded");
    assert_eq!(
        (
            result.cleanup_status.as_str(),
            result.external_effect_disposition.as_str()
        ),
        ("not_required", "committed")
    );
    assert!(result.published && result.cleanup_complete && result.artifact_files.is_empty());
    assert!(result.error_message.is_none() && result.error_reason.is_none());
    assert!(result.rive.is_some() && !editor.calls.is_empty());
    assert_eq!(editor.calls[0], "open_file_editor");

    // Cancelled before the first frame: a settled receipt with no effect and no editor call.
    let (state, raw) = fixture();
    let admitted = admit_request(&raw.to_string(), state.instance_id(), |_| false).unwrap();
    let mut editor = Editor::default();
    let (result, _) = drive(&state, &admitted, &mut editor, &AtomicBool::new(true));
    assert_eq!(
        (
            result.status.as_str(),
            result.external_effect_disposition.as_str()
        ),
        ("cancelled", "none")
    );
    assert!(!result.published && result.error_code.is_none() && editor.calls.is_empty());

    // Over budget: a failed, unpublished receipt that names the reason.
    let (state, mut raw) = fixture();
    raw["maximumEncodedBytes"] = json!(16);
    let admitted = admit_request(&raw.to_string(), state.instance_id(), |_| false).unwrap();
    let mut editor = Editor::default();
    let (result, _) = drive(&state, &admitted, &mut editor, &AtomicBool::new(false));
    assert_eq!(result.status, "failed");
    assert_eq!(
        result.error_reason.as_deref(),
        Some("encoded_budget_exceeded")
    );
    assert!(!result.published && editor.calls.is_empty());
}

#[test]
fn native_object_rive_cancel_before_the_request_claims_is_kept_for_that_request_once() {
    let mut registry = Registry::new();
    // The window's Cancel lands before the export command claims the conversation.
    assert!(registry.cancel("rive-early"));
    let other = Arc::new(AtomicBool::new(false));
    registry.claim("rive-other", &other).unwrap();
    assert!(
        !other.load(Ordering::Acquire),
        "another request is not cancelled"
    );
    registry.release();
    let early = Arc::new(AtomicBool::new(false));
    registry.claim("rive-early", &early).unwrap();
    assert!(
        early.load(Ordering::Acquire),
        "the kept Cancel stops the job before its first frame"
    );
    registry.release();
    // Consumed once: a later request is not cancelled by it.
    let later = Arc::new(AtomicBool::new(false));
    registry.claim("rive-later", &later).unwrap();
    assert!(!later.load(Ordering::Acquire));
    // A Cancel during the conversation raises its signal; one after it ended is refused.
    assert!(registry.cancel("rive-later"));
    assert!(later.load(Ordering::Acquire));
    registry.release();
    assert!(!registry.cancel("rive-later"));
    assert!(
        registry.claim("rive-later", &later).is_err(),
        "a replay stays refused"
    );
}
