//! #2357: the closed payload of the native Rive export job (job.export.rive.*) and its unavailable
//! registration. The editor endpoint is the host's: the payload names no address.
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
