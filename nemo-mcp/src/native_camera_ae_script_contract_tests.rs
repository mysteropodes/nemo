use super::super::{request, READ};
use crate::contract::{NativeApplicationRequest, NativeApplicationResponse};
use serde_json::{json, Value};

fn query(selector: Value) -> NativeApplicationRequest {
    serde_json::from_value(json!({"apiVersion":2,"requestId":"ae-camera","instanceId":"i","documentId":"d",
        "operation":READ,"payload":{"atRevision":7,"documentSnapshotId":"s7","contextId":"scene-root","selector":selector}})).unwrap()
}
fn wire(q: &NativeApplicationRequest, body: Value) -> bool {
    let r: NativeApplicationResponse = serde_json::from_value(
        json!({"apiVersion":2,"requestId":q.request_id,"instanceId":"i","documentId":"d",
        "contentRevision":7,"ok":true,"result":{"instanceId":"i","documentId":"d","atRevision":7,
        "documentSnapshotId":"s7","contextId":"scene-root","result":body}}),
    )
    .unwrap();
    crate::wire::validate_native_response(&r, q).is_ok()
}
fn page(cursor: u64, text: &str, total: u64, next: Value) -> Value {
    json!({"kind":"aeCameraScriptPage","keyCount":2,"byteLength":total,"cursor":cursor,"text":text,"nextCursor":next})
}

#[test]
fn the_script_selector_is_a_closed_cursor_on_the_camera_read() {
    assert!(crate::native_contract::validate_request(
        READ,
        &query(json!({"kind":"aeScriptPage","cursor":0})).payload
    ));
    assert!(request(
        READ,
        &query(json!({"kind":"aeScriptPage","cursor":1200})).payload
    ));
    for bad in [
        json!({"kind":"aeScriptPage"}),
        json!({"kind":"aeScriptPage","cursor":-1}),
        json!({"kind":"aeScriptPage","cursor":1.5}),
        json!({"kind":"aeScriptPage","cursor":0,"limit":16}),
        json!({"kind":"aeScriptPage","cursor":9_007_199_254_740_992u64}),
    ] {
        assert!(!request(READ, &query(bad.clone()).payload), "{bad}");
    }
    assert!(crate::native_contract::forbids_expected_revision(READ));
}

#[test]
fn script_pages_chain_by_utf8_byte_cursor_to_byte_length() {
    let first = query(json!({"kind":"aeScriptPage","cursor":0}));
    // "é" is two UTF-8 bytes: the cursor counts bytes, not characters.
    assert!(wire(&first, page(0, "// é", 10, json!(5))));
    assert!(wire(&first, page(0, "// é", 5, Value::Null)));
    assert!(!wire(&first, page(0, "// é", 10, json!(4))));
    assert!(!wire(&first, page(0, "// é", 10, Value::Null)));
    assert!(!wire(&first, page(0, "// é", 4, Value::Null)));
    assert!(!wire(&first, page(0, "", 10, json!(0))));
    assert!(!wire(&first, page(1, "// é", 10, json!(6))));
    let last = query(json!({"kind":"aeScriptPage","cursor":5}));
    assert!(wire(&last, page(5, "abcde", 10, Value::Null)));
    let mut extra = page(5, "abcde", 10, Value::Null);
    extra["script"] = json!("abcde");
    assert!(!wire(&last, extra));
    let mut keyless = page(5, "abcde", 10, Value::Null);
    keyless["keyCount"] = json!(0);
    assert!(!wire(&last, keyless));
}

#[test]
fn only_the_first_page_may_answer_the_baseline_refusal() {
    let refused = json!({"kind":"aeCameraScriptRefused","reason":"noActiveCamera"});
    assert!(wire(
        &query(json!({"kind":"aeScriptPage","cursor":0})),
        refused.clone()
    ));
    assert!(!wire(
        &query(json!({"kind":"aeScriptPage","cursor":3})),
        refused
    ));
    assert!(!wire(
        &query(json!({"kind":"aeScriptPage","cursor":0})),
        json!({"kind":"aeCameraScriptRefused","reason":"other"})
    ));
    // A settings or key-page answer is never a script page.
    assert!(!wire(
        &query(json!({"kind":"aeScriptPage","cursor":0})),
        json!({"keysPresent":true,"keyCount":1,"layerOn":true})
    ));
}

#[test]
fn an_entered_component_answers_its_script_in_its_own_context() {
    let mut q = query(json!({"kind":"aeScriptPage","cursor":0}));
    q.payload["contextId"] = json!("sym_a");
    assert!(request(READ, &q.payload));
    let answer = |context: &str, selector: Value, body: Value| {
        let mut q = query(selector);
        q.payload["contextId"] = json!(context);
        let r: NativeApplicationResponse = serde_json::from_value(
            json!({"apiVersion":2,"requestId":q.request_id,"instanceId":"i","documentId":"d",
            "contentRevision":7,"ok":true,"result":{"instanceId":"i","documentId":"d","atRevision":7,
            "documentSnapshotId":"s7","contextId":context,"result":body}}),
        )
        .unwrap();
        crate::wire::validate_native_response(&r, &q).is_ok()
    };
    let script = json!({"kind":"aeScriptPage","cursor":0});
    assert!(answer("sym_a", script.clone(), page(0, "// é", 5, Value::Null)));
    let refused = json!({"kind":"aeCameraScriptRefused","reason":"noActiveCamera"});
    assert!(answer("sym_a", script.clone(), refused));
    // The answer must name the asked context, and settings stay the scene camera's.
    assert!(!wire(&q, page(0, "// é", 5, Value::Null)));
    let settings = json!({"keysPresent":true,"keyCount":1,"layerOn":true});
    assert!(!answer("sym_a", json!({"kind":"settings"}), settings));
}
