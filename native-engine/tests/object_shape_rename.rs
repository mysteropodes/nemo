//! #2372: `object.shape.rename`, the custom element names of a layer (baseline
//! `ld.shapeNames`, `src/js/shapes-panel.js` `commitShapeRename` at 382eb0d9).
//!
//! Baseline facts kept, each read from the baseline source:
//! - a rename stores `ld.shapeNames[strokeId] = name` after one `pushUndo()`;
//! - `duplicateLayer` and `convertLayersToComponent` deep-copy the table;
//!   `splitLayerIntoElementsCore` names each piece `<layer> \u{2014} <elementLabel>`,
//!   which is the custom name when there is one, and gives the pieces no table;
//! - deleting a shape leaves its entry behind (only a vector-text re-edit prunes,
//!   and native text has no per-glyph stroke ids to re-issue);
//! - `exportJSON` writes the table and the reader restores it.
use super::*;
use crate::object_codec::{decode_storage_project, encode_storage_project};
use serde_json::{json, Value};

const RENAME: &str = "command.document.object.shape.rename";

fn rename(stroke: &str, name: &str) -> Value {
    json!({"command":"object.shape.rename","layerUid":"L0","contextId":"scene-root",
        "strokeId":stroke,"name":name})
}
fn envelope(owner: &NativeObjectHistory, id: &str, operation: &str, payload: &Value) -> Value {
    json!({"apiVersion":2,"requestId":id,"instanceId":owner.instance_id(),
        "documentId":owner.document_id(),"expectedRevision":owner.content_revision(),
        "operation":operation,"payload":payload})
}
fn send_to(owner: &mut NativeObjectHistory, id: &str, operation: &str, payload: &Value) -> Value {
    let req = envelope(owner, id, operation, payload);
    dispatch(owner, &req)
}
fn names(document: &Value, layer: usize) -> Value {
    document["layers"][layer]["shapeNames"].clone()
}
fn history_labels(owner: &NativeObjectHistory) -> Value {
    let snapshot = current(owner);
    let request = crate::request_receipts::OpacityRequest::query(
        "labels",
        owner.instance_id(),
        owner.document_id(),
        "query.document.object.history",
        json!({"atRevision":owner.content_revision(),
            "documentSnapshotId":snapshot.snapshot_id()}),
    );
    let read = serde_json::to_value(owner.dispatch_history_read(&request).unwrap()).unwrap();
    read["result"]["entries"].clone()
}

#[test]
fn a_rename_is_one_labelled_undo_entry_and_undo_redo_restore_the_exact_bytes() {
    for version in [1, 2] {
        let mut owner = owner_of(&document(version, &["s1", "s2"], None));
        let before = bytes(&owner);
        let reply = send_to(&mut owner, "r1", RENAME, &rename("s1", "Eye"));
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(
            reply["result"],
            json!({"applied":true,"historyEntriesAdded":1})
        );
        assert_eq!(owner.history_depths(), (1, 0));
        assert_eq!(names(&value(&owner), 0), json!({"s1":"Eye"}));
        assert_eq!(names(&value(&owner), 1), Value::Null, "the other layer is untouched");
        assert_eq!(history_labels(&owner), json!([{"index":0,"label":"Rename Shape"}]));
        let renamed = bytes(&owner);
        // A second name joins the table; renaming again replaces only that entry.
        send_to(&mut owner, "r2", RENAME, &rename("s2", "Mouth"));
        send_to(&mut owner, "r3", RENAME, &rename("s1", "Left eye"));
        assert_eq!(
            names(&value(&owner), 0),
            json!({"s1":"Left eye","s2":"Mouth"})
        );
        assert_eq!(owner.history_depths(), (3, 0));
        for _ in 0..2 {
            owner.undo(owner.content_revision()).unwrap();
        }
        assert_eq!(bytes(&owner), renamed);
        owner.undo(owner.content_revision()).unwrap();
        assert_eq!(bytes(&owner), before, "undo removes the table it created");
        assert_eq!(names(&value(&owner), 0), Value::Null);
        owner.redo(owner.content_revision()).unwrap();
        assert_eq!(bytes(&owner), renamed);
        assert_eq!(owner.history_depths(), (1, 2));
    }
}

#[test]
fn the_same_name_again_publishes_nothing_and_adds_no_history() {
    let mut owner = owner_of(&document(2, &["s1", "s2"], None));
    send_to(&mut owner, "r1", RENAME, &rename("s1", "Eye"));
    let (frozen, revision) = (bytes(&owner), owner.content_revision());
    let reply = send_to(&mut owner, "r2", RENAME, &rename("s1", "Eye"));
    assert_eq!(
        reply["result"],
        json!({"applied":false,"historyEntriesAdded":0})
    );
    assert_eq!(
        (bytes(&owner), owner.content_revision(), owner.history_depths()),
        (frozen, revision, (1, 0))
    );
}

#[test]
fn refusals_are_typed_and_change_nothing() {
    let locked = {
        let mut doc = document(2, &["s1"], None);
        doc["layers"][0]["locked"] = json!(true);
        doc
    };
    let cases: Vec<(Value, Value, &str)> = vec![
        (document(2, &["s1"], None), rename("ghost", "Eye"), "not_found"),
        (
            document(2, &["s1"], None),
            json!({"command":"object.shape.rename","layerUid":"nope","contextId":"scene-root",
                "strokeId":"s1","name":"Eye"}),
            "not_found",
        ),
        (
            document(2, &["s1"], None),
            json!({"command":"object.shape.rename","layerUid":"L0","contextId":"symbol-x",
                "strokeId":"s1","name":"Eye"}),
            "not_found",
        ),
        (locked, rename("s1", "Eye"), "unavailable"),
        (document(2, &["s1"], None), rename("s1", ""), "invalid_request"),
        (document(2, &["s1"], None), rename("s1", "a\u{7}b"), "invalid_request"),
        (
            document(2, &["s1"], None),
            rename("s1", &"n".repeat(257)),
            "invalid_request",
        ),
        (document(2, &["s1"], None), rename("", "Eye"), "invalid_request"),
        (
            document(2, &["s1"], None),
            json!({"command":"object.shape.rename","layerUid":"L0","contextId":"scene-root",
                "strokeId":"s1","name":"Eye","extra":1}),
            "invalid_request",
        ),
        (
            document(2, &["s1"], None),
            json!({"command":"object.group.rename","layerUid":"L0","contextId":"scene-root",
                "strokeId":"s1","name":"Eye"}),
            "invalid_request",
        ),
    ];
    for (doc, payload, code) in cases {
        let mut owner = owner_of(&doc);
        let before = bytes(&owner);
        let reply = send_to(&mut owner, "bad", RENAME, &payload);
        assert_eq!(reply["ok"], false, "{payload}");
        assert_eq!(reply["error"]["code"], code, "{payload}");
        assert_eq!(bytes(&owner), before);
        assert_eq!(owner.history_depths(), (0, 0));
    }
    // The longest admitted name is 256 bytes.
    let mut owner = owner_of(&document(2, &["s1"], None));
    let long = "n".repeat(256);
    assert_eq!(send_to(&mut owner, "ok", RENAME, &rename("s1", &long))["ok"], true);
}

#[test]
fn a_duplicated_layer_keeps_the_names_of_its_shapes() {
    let mut owner = owner_of(&document(2, &["s1", "s2"], None));
    send_to(&mut owner, "r1", RENAME, &rename("s2", "Mouth"));
    let reply = send_to(
        &mut owner,
        "dup",
        "command.document.object.layer.duplicate",
        &json!({"command":"object.layer.duplicate","layerUid":"L0"}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let after = value(&owner);
    let copies: Vec<&Value> = after["layers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|layer| layer["shapeNames"] == json!({"s2":"Mouth"}))
        .collect();
    assert_eq!(copies.len(), 2, "the original and its copy: {after}");
    assert_ne!(copies[0]["layerUid"], copies[1]["layerUid"]);
}

#[test]
fn deleting_a_shape_leaves_its_name_behind_as_the_baseline_does() {
    let mut owner = owner_of(&document(2, &["s1", "s2"], None));
    send_to(&mut owner, "r1", RENAME, &rename("s1", "Eye"));
    let reply = send_to(
        &mut owner,
        "del",
        "command.document.object.selection.delete",
        &json!({"command":"object.selection.delete","contextId":"scene-root","layerUid":"L0",
            "frame":0,"mode":"animation2d","strokeIds":["s1"]}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let after = value(&owner);
    assert!(
        !after["objects"].as_array().unwrap().iter().any(|o| o["target"]["strokeId"] == "s1"),
        "the shape is gone"
    );
    assert_eq!(names(&after, 0), json!({"s1":"Eye"}));
    // The inert entry reloads and the layer still takes renames.
    let reloaded = decode_storage_project(&bytes(&owner)).unwrap();
    assert_eq!(encode_storage_project(&reloaded).unwrap(), bytes(&owner));
    assert_eq!(send_to(&mut owner, "r2", RENAME, &rename("s2", "Nose"))["ok"], true);
}

#[test]
fn a_split_names_a_renamed_piece_after_its_shape_and_the_pieces_hold_no_table() {
    let mut owner = owner_of(&document(2, &["s1", "s2"], None));
    send_to(&mut owner, "r1", RENAME, &rename("s2", "Mouth"));
    let reply = send_to(
        &mut owner,
        "split",
        "command.document.object.layer.split",
        &json!({"command":"object.layer.split","contextId":"scene-root","layerUid":"L0",
            "frame":0,"labels":{"shape":"Shape","stroke":"Stroke"}}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let after = value(&owner);
    let layers = after["layers"].as_array().unwrap();
    let piece_names: Vec<&str> = layers
        .iter()
        .filter(|layer| layer["layerUid"] != "L1")
        .map(|layer| layer["name"].as_str().unwrap())
        .collect();
    assert_eq!(piece_names, ["A \u{2014} Shape 1", "A \u{2014} Mouth"]);
    assert!(layers.iter().all(|layer| layer.get("shapeNames").is_none()));
}

#[test]
fn convert_keeps_the_table_where_the_baseline_keeps_it() {
    // One layer: the baseline instance (`ld` itself) keeps `shapeNames`; its inner layer gets none.
    let mut owner = owner_of(&document(2, &["s1", "s2"], None));
    send_to(&mut owner, "r1", RENAME, &rename("s1", "Eye"));
    let convert = |layers: &[&str]| {
        json!({"command":"object.component.convert","contextId":"scene-root","layerUids":layers})
    };
    let reply = send_to(
        &mut owner,
        "one",
        "command.document.object.component.convert",
        &convert(&["L0"]),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let after = value(&owner);
    assert_eq!(names(&after, 0), json!({"s1":"Eye"}));
    let inner = &after["componentTables"]["components"]["components"][0]["layers"][0];
    assert_eq!(inner["shapeNames"], Value::Null, "{inner}");
    // Several layers: every source layer moves inside with its table.
    let mut owner = owner_of(&document(2, &["s1", "s2"], None));
    send_to(&mut owner, "r1", RENAME, &rename("s2", "Mouth"));
    let reply = send_to(
        &mut owner,
        "many",
        "command.document.object.component.convert",
        &convert(&["L0", "L1"]),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let after = value(&owner);
    let inner = &after["componentTables"]["components"]["components"][0]["layers"];
    assert_eq!(inner[0]["shapeNames"], json!({"s2":"Mouth"}), "{inner}");
    assert!(after["layers"].as_array().unwrap().iter().all(|l| l.get("shapeNames").is_none()));
}

#[test]
fn the_codec_round_trips_the_table_and_refuses_one_it_cannot_hold() {
    let mut doc = document(2, &["s1"], None);
    doc["layers"][0]["shapeNames"] = json!({"s1":"Eye","gone":"Old name"});
    let decoded = decode_storage_project(doc.to_string().as_bytes()).unwrap();
    let encoded = encode_storage_project(&decoded).unwrap();
    let again = decode_storage_project(&encoded).unwrap();
    assert_eq!(encode_storage_project(&again).unwrap(), encoded);
    let reread: Value = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(names(&reread, 0), json!({"gone":"Old name","s1":"Eye"}));
    for bad in [
        json!(null),
        json!([]),
        json!("Eye"),
        json!({"s1":""}),
        json!({"s1":3}),
        json!({"":"Eye"}),
        json!({"s1":"a\nb"}),
        json!({"s1":"n".repeat(257)}),
    ] {
        let mut doc = document(2, &["s1"], None);
        doc["layers"][0]["shapeNames"] = bad.clone();
        assert!(
            decode_storage_project(doc.to_string().as_bytes()).is_err(),
            "{bad}"
        );
    }
    let raw = document(2, &["s1"], None).to_string().replacen(
        r#""name":"A""#,
        r#""name":"A","shapeNames":{"s1":"x","s1":"y"}"#,
        1,
    );
    assert!(decode_storage_project(raw.as_bytes()).is_err(), "a repeated id");
}
