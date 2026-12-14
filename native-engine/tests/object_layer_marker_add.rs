//! #2354: the layer marker add (`layer.marker.add`, the baseline `addLayerMarker` of src/js/markers.js behind the script's
//! `Layer.addMarker`) through the actual owner, history and dispatcher, on the L02-F three-layer document (24 frames; colour
//! labels L0 #5fa875, L1 #b49be6, L2 #f0a585). Expectations are hand-derived literals read back through plain
//! `serde_json::Value` projections.
use crate::history::object_history::object_layer_lifecycle_tests::{
    base, bytes, owner_of, send, value,
};
use crate::history::object_history::NativeObjectHistory;
use crate::object_codec::decode_storage_project;
use serde_json::{json, Value};

fn mark(layer: &str, frame: u32, name: Option<&str>) -> Value {
    let mut payload = json!({"command":"object.layer.marker.add","layerUid":layer,"frame":frame});
    if let Some(name) = name {
        payload["name"] = json!(name);
    }
    payload
}
fn markers(owner: &NativeObjectHistory, at: usize) -> Value {
    value(owner)["layers"][at]["range"]["markers"].clone()
}
fn refused(owner: &mut NativeObjectHistory, id: &str, payload: &Value, code: &str) {
    let (before, depths, revision) = (
        bytes(owner),
        owner.history_depths(),
        owner.content_revision(),
    );
    let reply = send(owner, id, "marker.add", payload);
    assert_eq!(reply["ok"], false, "{id}: {reply}");
    assert_eq!(reply["error"]["code"], code, "{id}: {reply}");
    assert_eq!(bytes(owner), before, "{id} bytes");
    assert_eq!(
        (owner.history_depths(), owner.content_revision()),
        (depths, revision),
        "{id}"
    );
}

#[test]
fn a_layer_marker_is_one_exact_undoable_entry_and_survives_save_and_reopen() {
    let mut owner = owner_of(&base(2));
    let before = bytes(&owner);
    let reply = send(&mut owner, "m1", "marker.add", &mark("L1", 5, Some("Hit")));
    assert_eq!(
        reply["result"],
        json!({"applied":true,"historyEntriesAdded":1}),
        "{reply}"
    );
    assert_eq!(
        markers(&owner, 1),
        json!([{"frame":5,"name":"Hit","color":"#b49be6"}])
    );
    assert!(
        value(&owner)["layers"][0].get("range").is_none(),
        "only the named layer changes"
    );
    assert_eq!(
        (owner.content_revision(), owner.history_depths()),
        (1, (1, 0))
    );
    let kept = bytes(&owner);
    assert_eq!(owner.undo(1).unwrap(), 2);
    assert_eq!(bytes(&owner), before, "undo");
    assert_eq!(owner.redo(2).unwrap(), 3);
    assert_eq!(bytes(&owner), kept, "redo");
    let reopened =
        NativeObjectHistory::new("reopened", decode_storage_project(&kept).unwrap()).unwrap();
    assert_eq!(bytes(&reopened), kept, "save and reopen");
}

#[test]
fn one_marker_per_frame_clamped_into_the_timeline_and_kept_sorted() {
    let mut owner = owner_of(&base(2));
    send(&mut owner, "a", "marker.add", &mark("L0", 10, Some("ten")));
    send(&mut owner, "b", "marker.add", &mark("L0", 3, None));
    // Past the last frame (23 of 24) the baseline clamps onto it.
    send(&mut owner, "c", "marker.add", &mark("L0", 99, Some("end")));
    assert_eq!(
        markers(&owner, 0),
        json!([{"frame":3,"name":"","color":"#5fa875"},{"frame":10,"name":"ten","color":"#5fa875"},
            {"frame":23,"name":"end","color":"#5fa875"}])
    );
    assert_eq!(owner.history_depths(), (3, 0));
    // A marker already on the frame wins: nothing is published, the stored name stays.
    let reply = send(
        &mut owner,
        "again",
        "marker.add",
        &mark("L0", 10, Some("other")),
    );
    assert_eq!(
        reply["result"],
        json!({"applied":false,"historyEntriesAdded":0}),
        "{reply}"
    );
    let reply = send(
        &mut owner,
        "clamped-again",
        "marker.add",
        &mark("L0", 4000, None),
    );
    assert_eq!(
        reply["result"],
        json!({"applied":false,"historyEntriesAdded":0}),
        "{reply}"
    );
    assert_eq!(markers(&owner, 0)[1]["name"], "ten");
    assert_eq!(owner.history_depths(), (3, 0));
}

#[test]
fn the_stored_range_is_kept_and_an_unlabelled_layer_takes_the_default_colour() {
    let mut document = base(2);
    document["layers"][2]["range"] =
        json!({"inPoint":2,"outPoint":null,"markers":[{"frame":8,"name":"b"},{"frame":1}]});
    document["layers"][2]
        .as_object_mut()
        .unwrap()
        .remove("color");
    let mut owner = owner_of(&document);
    send(&mut owner, "m", "marker.add", &mark("L2", 4, Some("mid")));
    let range = value(&owner)["layers"][2]["range"].clone();
    // The baseline sorts the whole list on every add; stored members without a name or colour stay without them.
    assert_eq!(
        range,
        json!({"inPoint":2,"outPoint":null,"markers":[{"frame":1},{"frame":4,"name":"mid","color":"#e8b64c"},
            {"frame":8,"name":"b"}]})
    );
}

#[test]
fn marker_refusals_are_typed_and_change_nothing() {
    let mut owner = owner_of(&base(2));
    refused(&mut owner, "ghost", &mark("nope", 2, None), "not_found");
    refused(
        &mut owner,
        "empty-uid",
        &mark("", 2, None),
        "invalid_request",
    );
    let mut extra = mark("L0", 2, None);
    extra["color"] = json!("#112233");
    refused(&mut owner, "extra", &extra, "invalid_request");
    let mut wrong = mark("L0", 2, None);
    wrong["command"] = json!("object.layer.color.set");
    refused(&mut owner, "command", &wrong, "invalid_request");
    let mut negative = mark("L0", 2, None);
    negative["frame"] = json!(-1);
    refused(&mut owner, "negative", &negative, "invalid_request");
    let mut fraction = mark("L0", 2, None);
    fraction["frame"] = json!(1.5);
    refused(&mut owner, "fraction", &fraction, "invalid_request");
    // Storage admission: a marker name holds at most 1024 bytes.
    refused(
        &mut owner,
        "long",
        &mark("L0", 2, Some(&"x".repeat(1025))),
        "invalid_request",
    );
    // The baseline addLayerMarker never checked a lock.
    let mut document = base(2);
    document["layers"][1]["locked"] = json!(true);
    let mut locked = owner_of(&document);
    let reply = send(
        &mut locked,
        "locked",
        "marker.add",
        &mark("L1", 0, Some("x")),
    );
    assert_eq!(
        reply["result"],
        json!({"applied":true,"historyEntriesAdded":1}),
        "{reply}"
    );
}
