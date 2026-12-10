//! Desktop admission and routing of a whole-range Lottie export (#2357).
//! Run with `cargo test native_object_lottie`.
use crate::application_mcp::ApplicationMcp;
use crate::native_application_contract::host_error;
use crate::native_dispatch::NativeObjectHost;
use crate::native_object_desktop_export::{
    admit_request, export_with_target, ObjectExportFormat, MAX_PNG_BYTES,
};
use native_engine::{compositor::Compositor, object_codec::decode_storage_project};
use serde_json::{json, Value};
use std::{fs, path::PathBuf};

const TOTAL_FRAMES: u32 = 1300;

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

/// One blue square held over 1300 frames, and a Lottie request for its first 1200.
fn fixture(scratch: &Scratch) -> (ApplicationMcp, Value) {
    let cases: Value = serde_json::from_str(include_str!(
        "../../engineering/application/examples/native-object-v1/cases.json"
    ))
    .unwrap();
    let mut record = cases["records"][0].clone();
    record["target"] = json!({"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},"layerUid":"L0","strokeId":"a"});
    record["geometry"]["segments"] = json!([[4, 4], [28, 4], [28, 28], [4, 28]].map(
        |[x, y]| json!({"point":{"x":x,"y":y},"handleIn":{"x":0,"y":0},"handleOut":{"x":0,"y":0}})
    ));
    record["fill"] = json!({"kind":"solid","r":0,"g":0,"b":1,"a":1});
    let document = json!({"format":"nemo.native-object-document","formatVersion":2,"totalFrames":TOTAL_FRAMES,
        "layers":[{"layerUid":"L0","timing":{"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing","contextId":"scene-root","keys":[{"frame":0}],"samples":[]}}],
        "objects":[record],"compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,
        "contexts":[{"contextId":"scene-root","layers":[{"layerUid":"L0","naturalPosition":0,"order":{}}],
        "scopes":[{"frameScope":{"kind":"authored","frame":0},"elements":[{"layerUid":"L0","strokeId":"a","naturalPosition":0,"order":{}}]}]}],
        "migration":"explicit-plan-required","referencePolicy":"unresolved"}});
    let state = ApplicationMcp::default();
    let (document_id, revision) = state
        .install_native_object(
            decode_storage_project(&serde_json::to_vec(&document).unwrap()).unwrap(),
        )
        .unwrap();
    let generation = state.native_state().lock().unwrap().active().unwrap().0;
    let query = json!({"apiVersion":2,"requestId":"lottie-range-pins","instanceId":state.instance_id(),
        "documentId":document_id,"operation":"query.document.object.serialize","payload":{"atRevision":revision}});
    let response = state
        .serialize_object_file_snapshot(&query.to_string())
        .unwrap();
    assert!(response.ok);
    let raw = json!({"apiVersion":2,"requestId":"main-lottie-export","instanceId":state.instance_id(),
        "documentId":document_id,"contentRevision":revision,"documentSnapshotId":response.result.unwrap()["documentSnapshotId"],
        "lifecycleGeneration":generation,"contextId":"scene-root","scopeKind":"authored","frame":0,
        "frameRange":{"start":0,"end":1199},
        "outputSpec":{"kind":"frame","format":"rgba8","width":320,"height":180,"colorInterpretation":"srgb","alphaMode":"straight"},
        "viewport":{"cssBounds":{"x":0,"y":0,"width":320,"height":180},"physicalExtent":{"width":320,"height":180},
        "compositionExtent":{"width":320,"height":180},"reportedDpr":1},
        "destinationDirectory":scratch.destination(),
        "maximumEncodedBytes":NativeObjectHost::MAX_LOTTIE_EXPORT_BYTES,"format":"lottie"});
    (state, raw)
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
    raw["frame"] = json!(200);
    raw["frameRange"] = json!({"start":200,"end":TOTAL_FRAMES});
    let admitted = admit_request(&raw.to_string(), state.instance_id(), |_| true).unwrap();
    let refused = export_with_target(&state, &admitted, scratch.stage(), |_| {
        Err(host_error("internal", "unexpected target"))
    });
    assert_eq!(
        refused.unwrap_err().message,
        "native object sequence range exceeds the pinned document"
    );
    assert!(!scratch.stage().exists() && !scratch.destination().exists());
}

#[test]
#[cfg(target_os = "macos")]
fn native_object_lottie_main_route_publishes_a_range_longer_than_one_batch_and_names_the_budget() {
    let scratch = Scratch::new();
    let (state, mut raw) = fixture(&scratch);
    let mut gpu = Compositor::new().unwrap();
    raw["frameRange"] = json!({"start":0,"end":39});
    let admitted = admit_request(&raw.to_string(), state.instance_id(), |_| true).unwrap();
    let result = export_with_target(&state, &admitted, scratch.stage(), |consumer| {
        assert_eq!(consumer.frames.len(), 40);
        consumer
            .run(&mut gpu)
            .map_err(|message| host_error("unavailable", message))
    })
    .unwrap();
    assert_eq!(result.status, "succeeded");
    assert!(result.published && result.cleanup_complete);
    assert!(result.error_message.is_none() && result.error_reason.is_none());
    assert_eq!(result.artifact_files, ["animation.json"]);
    let lottie: Value = serde_json::from_slice(&fs::read(scratch.destination()).unwrap()).unwrap();
    assert_eq!((&lottie["ip"], &lottie["op"]), (&json!(0), &json!(40)));
    assert_eq!((&lottie["w"], &lottie["h"]), (&json!(320), &json!(180)));

    // Over budget: a failed, unpublished receipt that carries the job's own message.
    let second = Scratch::new();
    let (state, mut raw) = fixture(&second);
    raw["frameRange"] = json!({"start":0,"end":39});
    raw["maximumEncodedBytes"] = json!(16);
    let admitted = admit_request(&raw.to_string(), state.instance_id(), |_| true).unwrap();
    let result = export_with_target(&state, &admitted, second.stage(), |consumer| {
        consumer
            .run(&mut gpu)
            .map_err(|message| host_error("unavailable", message))
    })
    .unwrap();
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
