//! #2354: the `timeRemap` member of `object.component.instance.set` (the baseline `enableTimeRemap` / `disableTimeRemap` of
//! src/js/motion.js for a component layer, behind the script's `Layer.enableTimeRemap` / `disableTimeRemap`) through the one
//! history owner. The expected tracks are hand-derived from the baseline: two linear keys, internal frame 0 at the layer's
//! in point and the component's last frame at `max(in + 1, out)`.
use super::fixture::{decode, document, layer, wire};
use super::*;
use crate::object_codec::encode_storage_project;
use crate::request_receipts::DispatchErrorCode;
use serde_json::{json, Value};

/// A 24-frame scene whose instance layer `ly_inst` places the 12-frame component `sym_x`; `range` is the layer's stored range.
fn base(range: Option<Value>, remap: Option<Value>) -> Value {
    let mut inst = layer("ly_inst", "Inst", &[]);
    if let Some(range) = range {
        inst = inst.with(json!({ "range": range }));
    }
    let mut instance = json!({"contextId":"scene-root","layerUid":"ly_inst","symbolId":"sym_x","symPlayMode":"loop"});
    if let Some(remap) = remap {
        instance["timeRemap"] = remap;
    }
    let components = json!({"format":"nemo.native-component-set","formatVersion":1,
        "components":[{"symbolId":"sym_x","totalFrames":12,"layers":[{"layerUid":"xi"}],"objects":[]}],
        "instances":[instance]});
    document(
        &[inst, layer("ly_plain", "Plain", &[(0, "x1")])],
        json!({"componentTables":{"components":components}}),
    )
}
fn track(start: u32, end: u32, last: u32) -> Value {
    let key = |frame: u32, value: u32| json!({"frame":frame,"v":[value],"curvePoints":[{"x":0,"y":0},{"x":1,"y":1}],"hOut":[0,0],"hIn":[0,0]});
    json!({"keys":[key(start, 0), key(end, last)]})
}
fn set(extra: Value) -> Value {
    let mut payload = json!({"command":"object.component.instance.set","layerUid":"ly_inst"});
    for (key, value) in extra.as_object().expect("object") {
        payload[key] = value.clone();
    }
    payload
}
fn snapshot(owner: &NativeObjectHistory) -> Vec<u8> {
    encode_storage_project(
        owner
            .acquire_snapshot(owner.content_revision())
            .unwrap()
            .document(),
    )
    .unwrap()
}
fn remap_of(owner: &NativeObjectHistory) -> Value {
    let document = owner
        .acquire_snapshot(owner.content_revision())
        .unwrap()
        .document()
        .clone();
    wire(&document)["componentTables"]["components"]["instances"][0]["timeRemap"].clone()
}
fn send(
    owner: &mut NativeObjectHistory,
    payload: &Value,
) -> Result<CompactResult, (DispatchErrorCode, &'static str)> {
    owner.dispatch_component_setup("command.document.object.component.instance.set", payload)
}
const APPLIED: CompactResult = CompactResult::Command {
    applied: true,
    history_entries_added: 1,
};
const NOTHING: CompactResult = CompactResult::Command {
    applied: false,
    history_entries_added: 0,
};

#[test]
fn enabling_seeds_the_two_linear_keys_as_one_exact_undoable_entry() {
    let mut owner = NativeObjectHistory::new(
        "remap",
        decode(&base(Some(json!({"inPoint":4,"outPoint":15})), None)),
    )
    .unwrap();
    let original = snapshot(&owner);
    assert_eq!(
        send(&mut owner, &set(json!({"timeRemap":true,"atFrame":7}))).unwrap(),
        APPLIED
    );
    assert_eq!(remap_of(&owner), track(4, 15, 11));
    assert_eq!(owner.history_depths(), (1, 0));
    let after = snapshot(&owner);
    owner.undo(1).unwrap();
    assert_eq!(snapshot(&owner), original, "undo");
    owner.redo(2).unwrap();
    assert_eq!(snapshot(&owner), after, "redo");
    // Already remapped: the baseline only toasts; nothing is published.
    assert_eq!(
        send(&mut owner, &set(json!({"timeRemap":true,"atFrame":0}))).unwrap(),
        NOTHING
    );
    assert_eq!(owner.history_depths(), (1, 0));
}

#[test]
fn the_seed_reads_the_resolved_clamped_edges_and_the_component_length() {
    // No stored range: the layer spans the whole 24-frame timeline.
    let mut owner = NativeObjectHistory::new("remap", decode(&base(None, None))).unwrap();
    send(&mut owner, &set(json!({"timeRemap":true,"atFrame":0}))).unwrap();
    assert_eq!(remap_of(&owner), track(0, 23, 11));
    // An out point past the timeline is clamped like layerOutPoint; a one-frame range still gets max(in + 1, out).
    let mut owner = NativeObjectHistory::new(
        "remap",
        decode(&base(Some(json!({"inPoint":2,"outPoint":90})), None)),
    )
    .unwrap();
    send(&mut owner, &set(json!({"timeRemap":true,"atFrame":3}))).unwrap();
    assert_eq!(remap_of(&owner), track(2, 23, 11));
    let mut owner = NativeObjectHistory::new(
        "remap",
        decode(&base(Some(json!({"inPoint":6,"outPoint":6})), None)),
    )
    .unwrap();
    send(&mut owner, &set(json!({"timeRemap":true,"atFrame":3}))).unwrap();
    assert_eq!(remap_of(&owner), track(6, 7, 11));
    // With another member, still one entry.
    let mut owner = NativeObjectHistory::new("remap", decode(&base(None, None))).unwrap();
    send(
        &mut owner,
        &set(json!({"timeRemap":true,"singleFrame":2,"atFrame":0})),
    )
    .unwrap();
    assert_eq!(owner.history_depths(), (1, 0));
    assert_eq!(remap_of(&owner), track(0, 23, 11));
}

#[test]
fn disabling_deletes_the_stored_track_and_is_a_no_op_without_one() {
    let mut owner =
        NativeObjectHistory::new("remap", decode(&base(None, Some(track(1, 9, 5))))).unwrap();
    assert_eq!(
        send(&mut owner, &set(json!({"timeRemap":false}))).unwrap(),
        APPLIED
    );
    assert_eq!(remap_of(&owner), Value::Null, "the member is gone");
    assert_eq!(
        send(&mut owner, &set(json!({"timeRemap":false}))).unwrap(),
        NOTHING
    );
    owner.undo(1).unwrap();
    assert_eq!(remap_of(&owner), track(1, 9, 5));
}

#[test]
fn time_remap_refusals_publish_nothing() {
    let mut owner = NativeObjectHistory::new("remap", decode(&base(None, None))).unwrap();
    let before = snapshot(&owner);
    let code =
        |owner: &mut NativeObjectHistory, payload: Value| send(owner, &payload).unwrap_err().0;
    // An enable reads the edges at the playhead: atFrame is required, and must lie inside the timeline.
    assert_eq!(
        code(&mut owner, set(json!({"timeRemap":true}))),
        DispatchErrorCode::InvalidRequest
    );
    assert_eq!(
        code(&mut owner, set(json!({"timeRemap":true,"atFrame":24}))),
        DispatchErrorCode::InvalidRequest
    );
    // atFrame still needs a single frame or an enable.
    assert_eq!(
        code(&mut owner, set(json!({"timeRemap":false,"atFrame":2}))),
        DispatchErrorCode::InvalidRequest
    );
    assert_eq!(
        code(&mut owner, set(json!({"timeRemap":1}))),
        DispatchErrorCode::InvalidRequest
    );
    // Only a component instance remaps (the baseline toast toastTimeRemapAppliesToComponents).
    let mut plain = set(json!({"timeRemap":true,"atFrame":0}));
    plain["layerUid"] = json!("ly_plain");
    assert_eq!(code(&mut owner, plain), DispatchErrorCode::NotFound);
    assert_eq!(snapshot(&owner), before);
    assert_eq!(owner.history_depths(), (0, 0));
}
