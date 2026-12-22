//! #2520 / #2525: a batch of Motion value edits is one owner transaction with one exact history entry.
use super::*;
use crate::object_codec::{decode_storage_project, encode_storage_project};
use crate::request_receipts::DispatchErrorCode;
use serde_json::{json, Value};
fn target(layer: &str) -> Value {
    json!({"contextId":"scene-root","layerUid":layer})
}
fn fixture() -> Value {
    json!({"format":"nemo.native-object-document","formatVersion":1,"totalFrames":40,
    "layers":[{"layerUid":"A","name":"first"},{"layerUid":"B","name":"second"}],"objects":[],
    "propertyHolders":[
      {"target":target("A"),"properties":[{"property":"position","static":[10,20]}]},
      {"target":target("B"),"properties":[{"property":"rotation","track":{"keys":[
          {"frame":10,"v":[5],"curvePoints":[{"x":0,"y":0},{"x":1,"y":1}]},{"frame":20,"v":[90]}]}}]}
    ]})
}
fn from(value: Value) -> NativeObjectHistory {
    NativeObjectHistory::new(
        "property-batch-owner",
        decode_storage_project(value.to_string().as_bytes()).unwrap(),
    )
    .unwrap()
}
fn wire(o: &NativeObjectHistory) -> Value {
    let doc = o.acquire_snapshot(o.content_revision()).unwrap();
    serde_json::from_slice(&encode_storage_project(doc.document()).unwrap()).unwrap()
}
fn record(w: &Value, layer: &str, property: &str) -> Value {
    w["propertyHolders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["target"]["layerUid"] == layer)
        .and_then(|h| h["properties"].as_array()?.iter().find(|r| r["property"] == property))
        .cloned()
        .unwrap_or(Value::Null)
}
fn edit(layer: &str, property: &str, kind: &str, frame: i64, values: Value) -> Value {
    json!({"target":target(layer),"property":property,"action":{"kind":kind,"frame":frame,"values":values}})
}
fn apply(o: &mut NativeObjectHistory, edits: Value) -> Result<u64, DispatchErrorCode> {
    let payload = json!({"command":"object.property.batch","edits":edits});
    let candidate = o
        .owner
        .prepare_property_batch_edit_json(payload.to_string().as_bytes())?;
    o.commit_property_edit(candidate)
}
#[test]
fn two_layers_move_as_one_revision_and_one_history_entry_and_undo_is_exact() {
    let initial = fixture();
    let mut o = from(initial.clone());
    let before = wire(&o);
    let edits = json!([
        edit("A", "position", "setValue", 0, json!([110, 70])),
        edit("B", "position", "setValue", 0, json!([-5, 8.5]))
    ]);
    assert_eq!(apply(&mut o, edits).unwrap(), 1);
    assert_eq!(o.history_depths(), (1, 0), "one entry for two layers");
    let after = wire(&o);
    assert_eq!(record(&after, "A", "position")["static"], json!([110, 70]));
    assert_eq!(record(&after, "B", "position")["static"], json!([-5, 8.5]));
    assert_eq!(record(&after, "B", "rotation"), record(&before, "B", "rotation"), "other properties are untouched");
    assert_eq!(o.undo(1).unwrap(), 2);
    assert_eq!(wire(&o), before, "undo restores the exact document");
    assert_eq!(o.redo(2).unwrap(), 3);
    assert_eq!(wire(&o), after, "redo restores the exact edit");
}
#[test]
fn a_key_edit_and_a_value_edit_mix_in_one_candidate() {
    let mut o = from(fixture());
    let edits = json!([
        edit("B", "rotation", "setKey", 30, json!([180])),
        edit("A", "scale", "setValue", 0, json!([150, 150]))
    ]);
    assert_eq!(apply(&mut o, edits).unwrap(), 1);
    let w = wire(&o);
    let frames: Vec<Value> = record(&w, "B", "rotation")["track"]["keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["frame"].clone())
        .collect();
    assert_eq!(frames, vec![json!(10), json!(20), json!(30)]);
    assert_eq!(record(&w, "A", "scale")["static"], json!([150, 150]));
    assert_eq!(o.history_depths(), (1, 0));
}
#[test]
fn a_refused_entry_publishes_nothing() {
    let mut o = from(fixture());
    let before = wire(&o);
    let revision = o.content_revision();
    let unowned = json!([
        edit("A", "position", "setValue", 0, json!([1, 2])),
        edit("B", "nosuchproperty", "setValue", 0, json!([3, 4]))
    ]);
    assert_eq!(apply(&mut o, unowned), Err(DispatchErrorCode::Unavailable), "an unowned property refuses the whole batch");
    let wrong_size = json!([
        edit("A", "position", "setValue", 0, json!([1, 2])),
        edit("B", "position", "setValue", 0, json!([3, 4, 5]))
    ]);
    assert!(apply(&mut o, wrong_size).is_err(), "a value of the wrong dimension refuses the whole batch");
    let unknown = json!([
        edit("A", "position", "setValue", 0, json!([1, 2])),
        edit("ZZ", "position", "setValue", 0, json!([3, 4]))
    ]);
    assert_eq!(apply(&mut o, unknown), Err(DispatchErrorCode::NotFound));
    assert_eq!(o.content_revision(), revision);
    assert_eq!(wire(&o), before);
    assert_eq!(o.history_depths(), (0, 0));
}
#[test]
fn the_shape_of_a_batch_is_closed() {
    let mut o = from(fixture());
    let one = || edit("A", "position", "setValue", 0, json!([1, 2]));
    for bad in [
        json!([]),
        json!([one(), one()]),
        json!([{"target":target("A"),"property":"position","action":{"kind":"removeKey","frame":0}}]),
        json!([{"target":target("A"),"property":"anchor","action":{"kind":"setValue","frame":0,"values":[1,2],"keepPose":true}}]),
        json!([{"target":target("A"),"property":"position","action":{"kind":"setValue","frame":0,"values":[1,2]},"extra":1}]),
    ] {
        assert_eq!(apply(&mut o, bad.clone()), Err(DispatchErrorCode::InvalidRequest), "{bad}");
    }
    let too_many = Value::Array((0..65).map(|i| edit("A", &format!("p{i}"), "setValue", 0, json!([1]))).collect());
    assert_eq!(apply(&mut o, too_many), Err(DispatchErrorCode::InvalidRequest));
    let wrong = json!({"command":"object.property.edit","edits":[one()]});
    assert!(o.owner.prepare_property_batch_edit_json(wrong.to_string().as_bytes()).is_err());
    assert_eq!(o.history_depths(), (0, 0));
}
#[test]
fn a_batch_that_changes_nothing_adds_no_history_entry() {
    let mut o = from(fixture());
    let revision = o.content_revision();
    let same = json!([edit("A", "position", "setValue", 0, json!([10, 20]))]);
    assert_eq!(apply(&mut o, same).unwrap(), revision);
    assert_eq!(o.history_depths(), (0, 0));
}

// ---- Held edits: the picture of a drag before its release ----
use crate::object_document::FrameScopeKind;
use crate::object_expression_runtime::{prepare_object_motion_exposure_frame_for_control, ObjectMotionFrameControl};
use crate::object_frame_packet::ObjectFrameSelector;
use crate::object_render_scene::{prepare_object_paint_plan, prepare_object_render_scene};
#[path = "object_component_convert_fixture.rs"]
#[allow(dead_code)]
mod parts;
const EDIT: &str = "command.document.object.property.edit";
const BATCH: &str = "command.document.object.property.batch";
const VECTOR: &str = "command.document.object.vector.edit";
/// `P` is the parent of `K`; beside them, a layer clipped by its own mask and a layer placing a component. (The renderer draws neither
/// of those two once it has a parent, and moves the masked one only by its strokes.)
fn family() -> Value {
    let mut doc = parts::document(
        &[
            parts::layer("P", "Parent", &[(0, "p1")]),
            parts::layer("K", "Child", &[(0, "k1"), (0, "k2")]).with(json!({"parentLayerUid":"P"})),
            parts::layer("M", "Masked", &[(0, "m1"), (0, "m2")]),
            parts::layer("H", "Host", &[]),
        ],
        json!({}),
    );
    let mask = doc["objects"].as_array_mut().unwrap().iter_mut().find(|r| r["target"]["strokeId"] == "m1").unwrap();
    mask["family"] = json!("editable-vector-path");
    mask["vector"] = json!({"stroke":null,"hasRealStroke":false,"strokeWidth":1,"strokeCap":"butt","strokeJoin":"miter",
        "miterLimit":10,"dashOffset":0,"opacity":1});
    mask["vectorExt"] = json!({"isMask":true,"maskMode":"add","maskFeather":0});
    let mut inner = parts::record("inner", "c1", 0);
    inner["target"]["contextId"] = json!("comp");
    let timing = doc["layers"][0]["timing"].clone();
    doc["compositionOrder"]["contexts"].as_array_mut().unwrap().push(json!({"contextId":"comp",
        "layers":[{"layerUid":"inner","naturalPosition":0,"order":{}}],
        "scopes":[{"frameScope":{"kind":"authored","frame":0},
            "elements":[{"layerUid":"inner","strokeId":"c1","naturalPosition":0,"order":{}}]}]}));
    doc["componentTables"] = json!({"components":{"format":"nemo.native-component-set","formatVersion":1,
        "components":[{"symbolId":"comp","totalFrames":8,"layers":[{"layerUid":"inner","timing":timing}],"objects":[inner]}],
        "instances":[{"contextId":"scene-root","layerUid":"H","symbolId":"comp","symPlayMode":"loop"}]}});
    doc
}
/// Everything the renderer paints at `frame`: clips, paths and colours in order, and the placed component's own.
fn picture(o: &NativeObjectHistory, frame: u32) -> String {
    let s = o.acquire_snapshot(o.content_revision()).unwrap();
    let pins = ObjectFrameSelector {
        instance_id: s.instance_id(),
        document_id: s.document_id(),
        content_revision: s.content_revision(),
        document_snapshot_id: s.snapshot_id(),
        context_id: "scene-root",
        scope_kind: FrameScopeKind::Authored,
        frame,
    };
    let mut control = ObjectMotionFrameControl::default();
    let packet = prepare_object_motion_exposure_frame_for_control(o, &s, &pins, &mut control).unwrap();
    let scene = prepare_object_render_scene(&packet, &pins).unwrap();
    let plan = prepare_object_paint_plan(&scene, &pins).unwrap();
    assert!(plan.has_components() && plan.mask_inputs().layer(2).is_some());
    let clips: Vec<_> = plan.mask_inputs().layers().iter().flat_map(|l| l.masks().iter().map(|m| (l.source_layer_index(), m.mode(),
        m.rgba(), plan.mask_path(m).cloned()))).collect();
    let painted: Vec<_> = plan.commands().map(|c| (c.path(), c.solid(), c.layer_opacity())).collect();
    format!("{clips:?}\n{painted:?}\n{:?}", plan.component_paints())
}
fn one(layer: &str, property: &str, values: Value) -> Value {
    json!({"command":"object.property.edit","target":target(layer),"property":property,
        "action":{"kind":"setValue","frame":0,"values":values}})
}
fn commit(o: &mut NativeObjectHistory, operation: &str, payload: Value) {
    let request = serde_json::from_value(json!({"apiVersion":2,"requestId":format!("commit-{}", o.content_revision()),
        "instanceId":o.instance_id(),"documentId":o.document_id(),"expectedRevision":o.content_revision(),
        "operation":operation,"payload":payload})).unwrap();
    let reply = o.try_dispatch_object_command(&request).unwrap().unwrap();
    assert!(reply.is_ok(), "{operation}: {reply:?}");
}
#[test]
fn the_held_picture_is_the_committed_one_for_children_a_component_and_a_mask() {
    let shape = json!({"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},"layerUid":"M","strokeId":"m1"});
    let cases = [
        (EDIT, one("P", "position", json!([31, -12]))),
        (EDIT, one("P", "rotation", json!([40]))),
        (EDIT, one("P", "scale", json!([150, 60]))),
        (EDIT, one("P", "anchor", json!([5, 9]))),
        (EDIT, one("K", "position", json!([3, 3]))),
        (EDIT, one("H", "position", json!([7, 8]))),
        (EDIT, one("H", "rotation", json!([25]))),
        (EDIT, one("M", "opacity", json!([50]))),
        (BATCH, json!({"command":"object.property.batch","edits":[
            edit("P", "position", "setValue", 0, json!([4, 5])), edit("H", "scale", "setValue", 0, json!([150, 90]))]})),
        (VECTOR, json!({"command":"object.vector.batch","ops":[
            {"op":"reshape","stableTarget":shape,"frame":0,"matrix":[1, 0, 0, 1, 12, 6]}]})),
    ];
    let mut o = from(family());
    for (operation, payload) in cases {
        let shown = picture(&o, 0);
        let held = o.held_edit(operation, payload.clone()).unwrap_or_else(|e| panic!("{payload}: {e}"));
        let during = picture(&held, 0);
        assert_ne!(during, shown, "{payload} is seen while held");
        assert_eq!(picture(&o, 0), shown, "the document still shows what is committed");
        commit(&mut o, operation, payload.clone());
        assert_eq!(during, picture(&o, 0), "{payload}: the release changes nothing on screen");
        let name = |h: &NativeObjectHistory| h.acquire_snapshot(h.content_revision()).unwrap().snapshot_id().to_owned();
        assert_ne!(name(&held), name(&o), "a held snapshot is never named like a revision");
    }
}
#[test]
fn a_hundred_held_moves_leave_no_revision_history_or_receipt() {
    let mut o = from(family());
    commit(&mut o, EDIT, one("P", "position", json!([1, 1])));
    let (before, shown, state) = (wire(&o), picture(&o, 0), (o.content_revision(), o.history_depths()));
    for step in 0..100 {
        drop(o.held_edit(EDIT, one("P", "position", json!([step, 2 * step]))).unwrap());
    }
    assert_eq!((o.content_revision(), o.history_depths()), state);
    assert!(o.acquire_snapshot(state.0 + 1).is_none(), "no held revision can be read");
    assert_eq!((wire(&o), picture(&o, 0)), (before, shown), "a cancelled drag shows the committed picture");
    // The release is one entry, and its undo goes back to the state before the drag.
    commit(&mut o, EDIT, one("P", "position", json!([99, 198])));
    assert_eq!((o.content_revision(), o.history_depths()), (state.0 + 1, (state.1 .0 + 1, 0)));
}
#[test]
fn only_a_drag_can_be_held_and_a_refused_command_holds_nothing() {
    let o = from(family());
    let error = |operation: &str, payload: Value| o.held_edit(operation, payload).unwrap_err();
    assert_eq!(error("command.document.object.undo", json!({"command":"object.undo"})), "this command cannot be held");
    assert!(error(EDIT, one("P", "nosuchproperty", json!([1]))).starts_with("held edit refused"));
    assert!(error(EDIT, one("ZZ", "position", json!([1, 2]))).starts_with("held edit refused"));
    assert_eq!((o.content_revision(), o.history_depths()), (0, (0, 0)));
}
