//! #2357: the closed payload of the native Rive export job (job.export.rive.*) and its unavailable
//! registration. The editor endpoint is the host's: the payload names no address. The Lottie job
//! (job.export.lottie.*) takes the same closed range, and its receipts are checked here on the wire.
use super::*;
use crate::contract::NativeApplicationRequest;
use serde_json::json;

const SNAPSHOT: &str = "native-object:native-document-1:0";
const STATUS: &str = "job.export.rive.status";
const CANCEL: &str = "job.export.rive.cancel";

fn rive(start: u64, end: u64) -> Value {
    json!({"documentSnapshotId":SNAPSHOT,"contextId":"scene-root",
        "outputHandle":"output/a","range":{"start":start,"end":end}})
}
fn envelope(operation: &str, payload: Value, revision: Option<u64>) -> NativeApplicationRequest {
    let mut value = json!({"apiVersion":2,"requestId":"export","instanceId":"instance",
        "documentId":"document","operation":operation,"payload":payload});
    if let Some(revision) = revision {
        value["expectedRevision"] = json!(revision);
    }
    serde_json::from_value(value).unwrap()
}

/// One inclusive range of at most 1200 frames and an opaque output handle; no option, no endpoint.
#[test]
fn rive_begin_is_a_closed_bounded_range_and_routes_through_the_shared_gate() {
    let last = u64::from(u32::MAX);
    for payload in [rive(0, 0), rive(5, 1204), rive(last - 1199, last)] {
        assert!(request(RIVE_BEGIN, &payload), "{payload}");
        assert!(crate::native_contract::validate_request(
            RIVE_BEGIN, &payload
        ));
    }
    let with = |key: &str, value: Value| {
        let mut payload = rive(0, 3);
        payload[key] = value;
        payload
    };
    let mut no_handle = rive(0, 3);
    no_handle.as_object_mut().unwrap().remove("outputHandle");
    for payload in [
        rive(3, 2),
        rive(5, 1205),
        rive(0, last + 1),
        no_handle,
        with("range", json!({"start":0})),
        with("range", json!({"start":0.5,"end":3})),
        with("contextId", json!("other")),
        with("outputHandle", json!("")),
        // The editor endpoint is never read from the wire.
        with("endpoint", json!("http://127.0.0.1:9791/mcp")),
        with("url", json!("http://127.0.0.1:9791/mcp")),
        with("includeShadowGuides", json!(false)),
        with("artboardName", json!("Nemo Export")),
        with("frames", json!([0, 1])),
    ] {
        assert!(!request(RIVE_BEGIN, &payload), "{payload}");
        assert!(!crate::native_contract::validate_request(
            RIVE_BEGIN, &payload
        ));
    }
    assert!(!request(LOTTIE_BEGIN, &with("x", json!(1))) && !request(SVG_BEGIN, &rive(0, 3)));
    for control in [STATUS, CANCEL] {
        assert!(request(control, &json!({"jobId":"job"})));
        assert!(!request(control, &json!({})) && !request(control, &rive(0, 3)));
    }
    let refused = envelope(RIVE_BEGIN, rive(3, 2), Some(0));
    assert_eq!(
        refused.validate_input().unwrap_err().code(),
        "invalid_request"
    );
    assert!(envelope(RIVE_BEGIN, rive(0, 3), None)
        .validate_input()
        .is_err());
}

#[test]
fn rive_operations_are_registered_unavailable_and_still_admit_input() {
    assert!(owns(RIVE_BEGIN) && owns(STATUS) && owns(CANCEL));
    for operation in [RIVE_BEGIN, STATUS, CANCEL] {
        let descriptor = crate::capabilities::native_catalog()
            .capability_for_operation(operation)
            .unwrap();
        assert_eq!(descriptor["id"], "native.vector.export");
        assert_eq!(descriptor["availability"]["state"], "unavailable");
        assert_eq!(descriptor["authority"]["fallback"], "none");
    }
    for (operation, payload, revision) in [
        (RIVE_BEGIN, rive(0, 3), Some(0)),
        (STATUS, json!({"jobId":"job"}), None),
        (CANCEL, json!({"jobId":"job"}), None),
    ] {
        let admitted = envelope(operation, payload, revision);
        assert!(admitted.validate_input().is_ok(), "{operation}");
        assert_eq!(admitted.validate().unwrap_err().code(), "unavailable");
    }
}

/// #2357: every receipt the native Lottie job can produce (pinned by the native-engine test
/// every_outcome_is_pinned_as_its_wire_receipt) passes the MCP response check and the v2 JobReceipt.
#[test]
fn every_lottie_job_receipt_passes_the_wire_response_check() {
    let transport: Value = serde_json::from_str(include_str!(
        "../../engineering/application/native-transport-v2.schema.json"
    ))
    .unwrap();
    let defs = &transport["$defs"];
    let names = ["Identifier", "Revision", "JobError", "JobReceipt"];
    let defs: serde_json::Map<_, _> = names
        .iter()
        .map(|n| (n.to_string(), defs[n].clone()))
        .collect();
    let schema = json!({"$ref":"#/$defs/JobReceipt","$defs":defs});
    let receipt_schema = jsonschema::draft202012::new(&schema).unwrap();
    let outcomes: serde_json::Map<String, Value> = serde_json::from_str(include_str!(
        "../../native-engine/tests/fixtures/native-vector-export-lottie/receipts.json"
    ))
    .unwrap();
    assert_eq!(outcomes.len(), 13);
    let job = json!({"jobId":outcomes["running"]["jobId"]});
    let operations = [
        (LOTTIE_BEGIN, rive(0, 3), Some(0)),
        ("job.export.lottie.status", job.clone(), None),
        ("job.export.lottie.cancel", job, None),
    ];
    for (label, receipt) in &outcomes {
        assert!(receipt_schema.is_valid(receipt), "{label}");
        for (operation, payload, revision) in &operations {
            let request = envelope(operation, payload.clone(), *revision);
            let response = serde_json::from_value(json!({"apiVersion":2,"requestId":"export",
                "instanceId":"instance","documentId":"document","contentRevision":0,"ok":true,
                "result":receipt}))
            .unwrap();
            let checked = crate::wire::validate_native_response(&response, &request);
            assert!(checked.is_ok(), "{label} {operation}");
        }
    }
    // The codes the job emitted before are off the wire.
    for code in ["cancelled", "authority_released", "schedule_failed"] {
        let mut receipt = outcomes["frame_failed"].clone();
        receipt["error"]["code"] = json!(code);
        assert!(!receipt_schema.is_valid(&receipt), "{code}");
    }
}
