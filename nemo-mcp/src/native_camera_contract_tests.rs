use super::*;
use crate::contract::{NativeApplicationRequest, NativeApplicationResponse};
use serde_json::json;

fn query(selector: Value) -> NativeApplicationRequest {
    serde_json::from_value(json!({"apiVersion":2,"requestId":"camera-read","instanceId":"i","documentId":"d",
        "operation":READ,"payload":{"atRevision":7,"documentSnapshotId":"s7","contextId":"scene-root","selector":selector}})).unwrap()
}
fn response(q: &NativeApplicationRequest, body: Value) -> NativeApplicationResponse {
    serde_json::from_value(
        json!({"apiVersion":2,"requestId":q.request_id,"instanceId":"i","documentId":"d",
        "contentRevision":7,"ok":true,"result":{"instanceId":"i","documentId":"d","atRevision":7,
        "documentSnapshotId":"s7","contextId":"scene-root","result":body}}),
    )
    .unwrap()
}
fn wire(q: &NativeApplicationRequest, r: &NativeApplicationResponse) -> bool {
    crate::wire::validate_native_response(r, q).is_ok()
}
fn key(ordinal: u64) -> Value {
    json!({"ordinal":ordinal,"frame":(ordinal-1)*4,"x":1.5,"y":-2,"w":320,"rot":0.5,"ease":[0.25,0.1,0.25,1]})
}

#[test]
fn the_read_is_a_closed_pinned_selector_without_a_revision_pin() {
    let q = query(json!({"kind":"settings"}));
    assert!(crate::native_contract::validate_request(READ, &q.payload));
    for bad in [
        json!({"kind":"settings","extra":1}),
        json!({"kind":"keyPage","cursor":0,"limit":17}),
        json!({"kind":"keyPage","cursor":0,"limit":0}),
        json!({"kind":"keyPage","cursor":-1,"limit":1}),
        json!({"kind":"all"}),
    ] {
        assert!(!request(READ, &query(bad).payload), "{}", q.request_id);
    }
    assert!(crate::native_contract::forbids_expected_revision(READ));
}

#[test]
fn settings_answers_are_closed_and_an_absent_set_has_no_keys() {
    let q = query(json!({"kind":"settings"}));
    for ok in [
        json!({"keysPresent":false,"keyCount":0}),
        json!({"keysPresent":true,"keyCount":4,"layerOn":true}),
    ] {
        assert!(wire(&q, &response(&q, ok)));
    }
    for bad in [
        json!({"keysPresent":false,"keyCount":2}),
        json!({"keysPresent":true,"keyCount":1,"layerOn":"yes"}),
        json!({"keysPresent":true,"keyCount":1,"cameraView":{}}),
        json!({"keyCount":1}),
    ] {
        assert!(!wire(&q, &response(&q, bad)));
    }
}

#[test]
fn key_pages_are_dense_ordinal_bounded_and_chain_by_next_cursor() {
    let q = query(json!({"kind":"keyPage","cursor":2,"limit":2}));
    let page = |items: Vec<Value>, next: Value| json!({"kind":"cameraKeyPage","keysPresent":true,"keyCount":5,"cursor":2,"items":items,"nextCursor":next});
    assert!(wire(
        &q,
        &response(&q, page(vec![key(3), key(4)], json!(4)))
    ));
    assert!(wire(&q, &response(&q, page(vec![key(3)], json!(3)))));
    assert!(!wire(
        &q,
        &response(&q, page(vec![key(3), key(5)], json!(4)))
    ));
    assert!(!wire(
        &q,
        &response(&q, page(vec![key(3), key(4)], Value::Null))
    ));
    assert!(!wire(
        &q,
        &response(&q, page(vec![key(3), key(4), key(5)], Value::Null))
    ));
    assert!(!wire(&q, &response(&q, page(vec![], json!(2)))));
    let mut bad = key(3);
    bad["ease"] = json!([0, 1, 2]);
    assert!(!wire(&q, &response(&q, page(vec![bad], json!(3)))));
    let last = query(json!({"kind":"keyPage","cursor":4,"limit":16}));
    let end = json!({"kind":"cameraKeyPage","keysPresent":true,"keyCount":5,"cursor":4,"items":[key(5)],"nextCursor":null});
    assert!(wire(&last, &response(&last, end)));
}

#[test]
fn the_shared_settings_arm_routes_camera_and_symmetry_to_their_own_validators() {
    use crate::native_contract::settings::{route_request, route_result, symmetry};
    let q = query(json!({"kind":"settings"}));
    assert!(route_request(READ, &q.payload));
    assert!(!route_request(
        symmetry::READ,
        &query(json!({"kind":"keyPage","cursor":0,"limit":1})).payload
    ));
    let body = json!({"instanceId":"i","documentId":"d","atRevision":7,"documentSnapshotId":"s7",
        "contextId":"scene-root","result":{"keysPresent":true,"keyCount":1,"layerOn":false}});
    assert!(route_result(READ, "d", &q.payload, &body));
    assert!(!route_result(symmetry::READ, "d", &q.payload, &body));
    assert!(!route_result(READ, "other", &q.payload, &body));
    let mut moved = body.clone();
    moved["atRevision"] = json!(8);
    assert!(!route_result(READ, "d", &q.payload, &moved));
    let mut wrong = body.clone();
    wrong["contextId"] = json!("elsewhere");
    assert!(!route_result(READ, "d", &q.payload, &wrong));
    let page_q = query(json!({"kind":"keyPage","cursor":0,"limit":1}));
    assert!(!route_result(READ, "d", &page_q.payload, &body));
    assert!(!item(&json!({"ordinal":0,"frame":0,"x":0,"y":0,"w":1})));
    assert!(!item(
        &json!({"ordinal":1,"frame":0,"x":0,"y":0,"w":1,"hOut":[1]})
    ));
    assert!(item(
        &json!({"ordinal":1,"frame":0,"x":0,"y":0,"w":1,"hOut":[1,2],"hIn":[0,0]})
    ));
}

#[test]
fn camera_page_wire_rejects_nonarray_items_and_more_keys_than_requested() {
    let q=query(json!({"kind":"keyPage","cursor":0,"limit":2}));
    let body=|items: Value| json!({"kind":"cameraKeyPage","keysPresent":true,"keyCount":3,"cursor":0,"items":items,"nextCursor":2});
    assert!(wire(&q,&response(&q,body(json!([key(1),key(2)])))));
    assert!(!wire(&q,&response(&q,body(Value::Null))));
    assert!(!wire(&q,&response(&q,body(json!([key(1),key(2),key(3)])))));
}

fn edit(action: Value) -> Value {
    json!({"command":"object.project.camera.edit","action":action})
}
#[test]
fn the_edit_is_a_closed_schema_owned_command_with_the_settings_receipt() {
    for action in [
        json!({"kind":"ensureCameraLayer"}),
        json!({"kind":"toggleKey","frame":0}),
        json!({"kind":"setCameraKey","frame":3,"x":1.5,"y":-2,"w":320,"rot":0,"hOut":[0,0],"hIn":[1,2],"ease":[0.42,0,0.58,1]}),
        json!({"kind":"setCameraKey","frame":3,"x":4}),
        json!({"kind":"removeCameraKey","frame":3}),
        json!({"kind":"setCameraEase","frame":3,"ease":[0,0,1,1]}),
        json!({"kind":"deleteCameraLayer"}),
    ] {
        assert!(request(EDIT, &edit(action.clone())), "{action}");
        assert!(crate::native_contract::validate_request(EDIT, &edit(action.clone())), "{action}");
    }
    for action in [
        json!({"kind":"clearCamera"}),
        json!({"kind":"ensureCameraLayer","frame":0}),
        json!({"kind":"toggleKey"}),
        json!({"kind":"toggleKey","frame":-1}),
        json!({"kind":"toggleKey","frame":1.5}),
        json!({"kind":"setCameraKey","frame":0,"w":0}),
        json!({"kind":"setCameraKey","frame":0,"hOut":[1]}),
        json!({"kind":"setCameraEase","frame":0}),
    ] {
        assert!(!request(EDIT, &edit(action.clone())), "{action}");
    }
    assert!(!request(EDIT, &json!({"command":"object.project.symmetry.edit","action":{"kind":"ensureCameraLayer"}})));
    assert!(!request(READ, &edit(json!({"kind":"ensureCameraLayer"}))));
    let payload = edit(json!({"kind":"ensureCameraLayer"}));
    assert!(result(EDIT, "d", &payload, &json!({"applied":true,"historyEntriesAdded":1})));
    assert!(result(EDIT, "d", &payload, &json!({"applied":false,"historyEntriesAdded":0})));
    assert!(!result(EDIT, "d", &payload, &json!({"applied":true,"historyEntriesAdded":0})));
    let descriptor = crate::capabilities::native_catalog().capability_for_operation(EDIT).unwrap();
    assert_eq!(descriptor["id"], "native.project-camera");
    assert_eq!(descriptor["authority"]["fallback"], "none");
}
#[test]
fn an_edit_response_must_move_the_revision_by_what_it_applied() {
    let q: NativeApplicationRequest = serde_json::from_value(json!({"apiVersion":2,"requestId":"camera-edit","instanceId":"i",
        "documentId":"d","expectedRevision":7,"operation":EDIT,"payload":edit(json!({"kind":"toggleKey","frame":2}))})).unwrap();
    assert!(q.validate_input().is_ok());
    let reply = |revision: u64, applied: bool| -> NativeApplicationResponse {
        serde_json::from_value(json!({"apiVersion":2,"requestId":"camera-edit","instanceId":"i","documentId":"d",
            "contentRevision":revision,"ok":true,"result":{"applied":applied,"historyEntriesAdded":u64::from(applied)}})).unwrap()
    };
    assert!(wire(&q, &reply(8, true)));
    assert!(wire(&q, &reply(7, false)));
    assert!(!wire(&q, &reply(7, true)));
    assert!(!wire(&q, &reply(9, true)));
    let mut unpinned = q.clone();
    unpinned.expected_revision = None;
    assert!(unpinned.validate_input().is_err());
}
