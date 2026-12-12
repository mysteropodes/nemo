//! Desktop admission and routing of a whole-range Lottie export (#2357).
//! Run with `cargo test native_object_lottie`.
use crate::application_mcp::ApplicationMcp;
use crate::native_application_contract::host_error;
use crate::native_dispatch::NativeObjectHost;
use crate::native_object_desktop_export::lottie::step;
use crate::native_object_desktop_export::{
    admit_request, AdmittedExport, ObjectExportFormat, ObjectExportReceipt, MAX_PNG_BYTES,
};
use native_engine::export_job::LottieCarry;
use serde_json::{json, Value};
use std::{fs, path::PathBuf};

/// The frame count of a native New project.
const TOTAL_FRAMES: u32 = 120;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("nemo-lottie-range-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        Self(root.canonicalize().unwrap())
    }
    fn destination(&self) -> PathBuf {
        self.0.join("walk.json")
    }
    fn stage(&self) -> PathBuf {
        self.0.join("stage")
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A real native New project (64x64, 24 fps, 120 frames): a `frameRange` export reads the
/// project file's metadata, which a bare object document does not have. The request asks for a
/// Lottie file of 1200 frames, which only admission is asked about.
fn fixture(scratch: &Scratch) -> (ApplicationMcp, Value) {
    let state = ApplicationMcp::default();
    let create = json!({"apiVersion":2,"requestId":"lottie-range-new","instanceId":state.instance_id(),
        "newProject":{"canvasW":64,"canvasH":64,"fps":24.0}});
    let created =
        crate::native_object_bootstrap::bootstrap_raw(&state, &create.to_string()).unwrap();
    let created = serde_json::to_value(created).unwrap();
    let info = state
        .native_project_info(created["documentId"].as_str().unwrap())
        .unwrap();
    assert_eq!(info["totalFrames"], json!(TOTAL_FRAMES));
    let raw = json!({"apiVersion":2,"requestId":"main-lottie-export","instanceId":state.instance_id(),
        "documentId":info["documentId"],"contentRevision":info["contentRevision"],
        "documentSnapshotId":info["documentSnapshotId"],"lifecycleGeneration":info["lifecycleGeneration"],
        "contextId":"scene-root","scopeKind":"authored","frame":0,
        "frameRange":{"start":0,"end":1199},
        "outputSpec":{"kind":"frame","format":"rgba8","width":64,"height":64,"colorInterpretation":"srgb","alphaMode":"straight"},
        "viewport":{"cssBounds":{"x":0,"y":0,"width":64,"height":64},"physicalExtent":{"width":64,"height":64},
        "compositionExtent":{"width":64,"height":64},"reportedDpr":1},
        "destinationDirectory":scratch.destination(),
        "maximumEncodedBytes":NativeObjectHost::MAX_LOTTIE_EXPORT_BYTES,"format":"lottie"});
    (state, raw)
}
/// The production driver's loop without its main-thread hops: one owner borrow per batch, until
/// the receipt is no longer `running`. Motion is sealed by the owner borrow itself.
fn drive(state: &ApplicationMcp, admitted: &AdmittedExport, stage: PathBuf) -> ObjectExportReceipt {
    let mut carry = LottieCarry::default();
    let mut batches = Vec::new();
    loop {
        let receipt = step(state, admitted, stage.clone(), &mut carry, |batch| {
            batches.push(batch.consumer.frames.len());
            batch
                .run()
                .map_err(|message| host_error("unavailable", message))
        })
        .unwrap();
        if receipt.status != "running" {
            assert!(batches.iter().all(|frames| *frames <= 32) && batches.len() > 1);
            return receipt;
        }
        assert!(!receipt.published && receipt.cleanup_complete);
        assert_eq!(receipt.external_effect_disposition, "none");
    }
}
fn admits(state: &ApplicationMcp, raw: &Value) -> bool {
    admit_request(&raw.to_string(), state.instance_id(), |_| true).is_ok()
}

#[test]
fn native_object_lottie_admission_takes_the_engine_frame_cap_and_its_own_byte_budget() {
    let scratch = Scratch::new();
    let (state, raw) = fixture(&scratch);
    assert_eq!(NativeObjectHost::MAX_LOTTIE_EXPORT_FRAMES, 1200);
    assert!(NativeObjectHost::MAX_LOTTIE_EXPORT_BYTES > MAX_PNG_BYTES);
    let admitted = admit_request(&raw.to_string(), state.instance_id(), |_| true).unwrap();
    assert_eq!(admitted.request.format, ObjectExportFormat::Lottie);

    let mut longer = raw.clone();
    longer["frameRange"] = json!({"start":0,"end":1200});
    assert!(!admits(&state, &longer), "1201 frames exceed the cap");
    let mut heavier = raw.clone();
    heavier["maximumEncodedBytes"] = json!(NativeObjectHost::MAX_LOTTIE_EXPORT_BYTES + 1);
    assert!(!admits(&state, &heavier));
    let mut both = raw.clone();
    both["frames"] = json!([0, 1]);
    assert!(!admits(&state, &both), "a range and a list are exclusive");
    let mut offset = raw.clone();
    offset["frame"] = json!(1);
    assert!(
        !admits(&state, &offset),
        "the selector frame starts the range"
    );
    // An explicit list keeps the one-batch bound for every format.
    let mut list = raw.clone();
    list.as_object_mut().unwrap().remove("frameRange");
    list["frames"] = json!((0..33).collect::<Vec<u32>>());
    assert!(!admits(&state, &list));
    list["frames"] = json!((0..32).collect::<Vec<u32>>());
    assert!(admits(&state, &list));

    // PNG and SVG bounds are exactly as before.
    let mut svg = raw.clone();
    svg["format"] = json!("svg");
    svg["maximumEncodedBytes"] = json!(MAX_PNG_BYTES);
    assert!(!admits(&state, &svg), "SVG has no range form");
    let mut png = raw.clone();
    png["format"] = json!("png");
    assert!(
        !admits(&state, &png),
        "the Lottie budget is not a PNG budget"
    );
    png["maximumEncodedBytes"] = json!(MAX_PNG_BYTES);
    assert!(admits(&state, &png));
    png["frameRange"] = json!({"start":0,"end":9999});
    assert!(!admits(&state, &png));
}

#[test]
fn native_object_lottie_range_past_the_pinned_document_never_reaches_the_target() {
    let scratch = Scratch::new();
    let (state, mut raw) = fixture(&scratch);
    raw["frame"] = json!(100);
    raw["frameRange"] = json!({"start":100,"end":TOTAL_FRAMES});
    let admitted = admit_request(&raw.to_string(), state.instance_id(), |_| true).unwrap();
    let mut carry = LottieCarry::default();
    let refused = step(&state, &admitted, scratch.stage(), &mut carry, |_| {
        Err(host_error("internal", "unexpected target"))
    });
    assert_eq!(
        refused.unwrap_err().message,
        "native object sequence range exceeds the pinned document"
    );
    assert!(!scratch.stage().exists() && !scratch.destination().exists());
}

#[test]
fn native_object_lottie_main_route_publishes_a_range_longer_than_one_batch_and_names_the_budget() {
    // Forty frames cross the 32-frame Motion batch: two owner borrows, one published file.
    let scratch = Scratch::new();
    let (state, mut raw) = fixture(&scratch);
    raw["frameRange"] = json!({"start":0,"end":39});
    let admitted = admit_request(&raw.to_string(), state.instance_id(), |_| true).unwrap();
    let result = drive(&state, &admitted, scratch.stage());
    assert_eq!(result.status, "succeeded");
    assert!(result.published && result.cleanup_complete);
    assert!(result.error_message.is_none() && result.error_reason.is_none());
    assert_eq!(result.artifact_files, ["animation.json"]);
    let lottie: Value = serde_json::from_slice(&fs::read(scratch.destination()).unwrap()).unwrap();
    assert_eq!((&lottie["ip"], &lottie["op"]), (&json!(0), &json!(40)));
    assert_eq!((&lottie["w"], &lottie["h"]), (&json!(64), &json!(64)));

    // Over budget: a failed, unpublished receipt that carries the job's own message.
    let second = Scratch::new();
    let (state, mut raw) = fixture(&second);
    raw["frameRange"] = json!({"start":0,"end":39});
    raw["maximumEncodedBytes"] = json!(16);
    let admitted = admit_request(&raw.to_string(), state.instance_id(), |_| true).unwrap();
    let result = drive(&state, &admitted, second.stage());
    assert_eq!(result.status, "failed");
    assert_eq!(
        result.error_message.as_deref(),
        Some("LOTTIE encoded byte budget exceeded")
    );
    assert_eq!(
        result.error_reason.as_deref(),
        Some("encoded_budget_exceeded")
    );
    assert!(!result.published && !second.destination().exists());
}
