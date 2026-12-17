//! The staged dispatcher envelope of the lane-4 setup / convert operations
//! (L04-M): compact results, exact request replay, and typed refusals that publish
//! nothing and claim no raw ingress.
use super::fixture::{decode, document, layer, s1_document, s1_with_animated_item, s2_document};
use super::*;
use crate::object_codec::encode_storage_project;
use serde_json::{json, Value};

const CONVERT: &str = "command.document.object.component.convert";

fn owner(value: &Value) -> NativeObjectHistory {
    NativeObjectHistory::new("component-dispatch", decode(value)).unwrap()
}
fn value(owner: &NativeObjectHistory) -> Value {
    let snapshot = owner.acquire_snapshot(owner.content_revision()).unwrap();
    serde_json::from_slice(&encode_storage_project(snapshot.document()).unwrap()).unwrap()
}
fn request(owner: &NativeObjectHistory, id: &str, operation: &str, payload: Value) -> Value {
    json!({"apiVersion":2,"requestId":id,"instanceId":owner.instance_id(),
        "documentId":owner.document_id(),"expectedRevision":owner.content_revision(),
        "operation":operation,"payload":payload})
}
fn convert(layers: &[&str]) -> Value {
    json!({"command":"object.component.convert","contextId":"scene-root","layerUids":layers})
}
fn send(owner: &mut NativeObjectHistory, id: &str, operation: &str, payload: Value) -> Value {
    let envelope = request(owner, id, operation, payload);
    dispatch(owner, &envelope)
}
fn dispatch(owner: &mut NativeObjectHistory, request: &Value) -> Value {
    serde_json::to_value(
        owner
            .try_dispatch_object_command(&serde_json::from_value(request.clone()).unwrap())
            .unwrap()
            .unwrap(),
    )
    .unwrap()
}

#[test]
fn compact_results_report_the_layer_only_when_one_was_created() {
    let mut single = owner(&s1_document(json!({})));
    let reply = send(&mut single, "one", CONVERT, convert(&["ly_hand"]));
    assert_eq!(reply["ok"], true);
    assert_eq!(
        reply["result"],
        json!({"applied":true,"historyEntriesAdded":1})
    );
    let mut merged = owner(&s2_document());
    let reply = send(&mut merged, "many", CONVERT, convert(&["ly_a", "ly_b"]));
    assert_eq!(
        reply["result"],
        json!({"applied":true,"historyEntriesAdded":1,"layerUid":"native-layer:1:0"})
    );
    assert_eq!(
        value(&merged)["layers"][1]["layerUid"],
        reply["result"]["layerUid"]
    );
}

#[test]
fn exact_replay_does_not_execute_twice_even_after_an_undo() {
    let mut owner = owner(&s2_document());
    let req = request(&owner, "convert", CONVERT, convert(&["ly_a", "ly_b"]));
    let first = dispatch(&mut owner, &req);
    assert_eq!(first["ok"], true);
    let after = value(&owner);
    assert_eq!(dispatch(&mut owner, &req), first);
    assert_eq!(
        (owner.content_revision(), owner.history_depths()),
        (1, (1, 0))
    );
    let mut altered = req.clone();
    altered["payload"] = convert(&["ly_a", "ly_c"]);
    assert_eq!(dispatch(&mut owner, &altered)["ok"], false);
    assert_eq!(value(&owner), after);
    owner.undo(1).unwrap();
    assert_eq!(
        dispatch(&mut owner, &req),
        first,
        "replay cannot execute after undo"
    );
    assert_eq!(owner.history_depths(), (0, 1));
}

#[test]
fn typed_dispatch_refusals_publish_nothing() {
    let mut owner = owner(&s1_document(json!({})));
    let original = value(&owner);
    let cases = [
        (
            "cancel",
            json!({"cancelledBeforeDispatch":true}),
            "cancelled_before_dispatch",
        ),
        ("stale", json!({"expectedRevision":99}), "stale_revision"),
        (
            "foreign-instance",
            json!({"instanceId":"foreign"}),
            "wrong_instance",
        ),
        (
            "foreign-document",
            json!({"documentId":"foreign"}),
            "wrong_document",
        ),
        ("wrong-api", json!({"apiVersion":1}), "invalid_request"),
        (
            "chosen-symbol",
            json!({"payload":{"command":"object.component.convert","contextId":"scene-root",
                "layerUids":["ly_hand"],"symbolId":"chosen"}}),
            "invalid_request",
        ),
        (
            "nested",
            json!({"payload":{"command":"object.component.convert","contextId":"sym_open",
                "layerUids":["ly_hand"]}}),
            "unavailable",
        ),
        (
            "unknown-layer",
            json!({"payload":{"command":"object.component.convert","contextId":"scene-root",
                "layerUids":["nope"]}}),
            "not_found",
        ),
    ];
    for (id, patch, code) in cases {
        let mut req = request(&owner, id, CONVERT, convert(&["ly_hand"]));
        for (key, val) in patch.as_object().unwrap() {
            req[key] = val.clone();
        }
        let reply = dispatch(&mut owner, &req);
        assert_eq!(reply["ok"], false, "{id}");
        assert_eq!(reply["error"]["code"], code, "{id}");
        assert_eq!(value(&owner), original, "{id}");
        assert_eq!(
            (owner.content_revision(), owner.history_depths()),
            (0, (0, 0)),
            "{id}"
        );
    }
}

#[test]
fn a_refused_source_reports_the_baseline_reason_in_the_receipt() {
    let mut owner = owner(&s1_document(json!({})));
    assert_eq!(
        send(&mut owner, "first", CONVERT, convert(&["ly_hand"]))["ok"],
        true
    );
    let reply = send(&mut owner, "again", CONVERT, convert(&["ly_hand"]));
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "invalid_request");
    assert_eq!(
        reply["error"]["message"],
        "Impossible de convertir : un composant"
    );
}

#[test]
fn every_staged_operation_name_is_routed_and_unrelated_names_are_not() {
    for operation in [
        "command.document.object.component.convert",
        "command.document.object.component.expose",
        "command.document.object.component.place",
        "command.document.object.duplicator.set",
        "command.document.object.duplicator.objects",
        "command.document.object.duplicator.path",
        "command.document.object.duplicator.config",
        "command.document.object.component.instance.set",
    ] {
        assert!(
            NativeObjectHistory::component_setup_operation(operation),
            "{operation}"
        );
    }
    for operation in [
        "command.document.object.group.create",
        "command.document.object.component",
        "",
    ] {
        assert!(
            !NativeObjectHistory::component_setup_operation(operation),
            "{operation}"
        );
    }
    let mut owner = owner(&s1_document(json!({})));
    let place = json!({"command":"object.component.place","symbolId":"nope","name":"x"});
    let reply = send(
        &mut owner,
        "place",
        "command.document.object.component.place",
        place,
    );
    assert_eq!(reply["error"]["code"], "not_found");
}

#[test]
fn an_effect_layer_and_a_layer_with_items_are_refused_in_typed_receipts_that_publish_nothing() {
    let layers = [
        layer("ly_fx", "Effects", &[]).with(json!({"isEffectLayer":true,"effects":[]})),
        layer("ly_plain", "Plain", &[(0, "pa")]),
    ];
    let mut owner = owner(&document(&layers, json!({})));
    let original = value(&owner);
    for (id, uids) in [
        ("fx", vec!["ly_fx"]),
        ("fx-in-selection", vec!["ly_plain", "ly_fx"]),
    ] {
        let reply = send(&mut owner, id, CONVERT, convert(&uids));
        assert_eq!(reply["ok"], false, "{id}");
        assert_eq!(reply["error"]["code"], "invalid_request", "{id}");
        assert_eq!(
            reply["error"]["message"], "Impossible de convertir : un calque d'effet",
            "{id}"
        );
    }
    let mut owner_items = owner_for_items();
    let original_items = value(&owner_items);
    for (id, uids) in [
        ("single", vec!["ly_hand"]),
        ("merge", vec!["ly_other", "ly_hand"]),
    ] {
        let reply = send(&mut owner_items, id, CONVERT, convert(&uids));
        assert_eq!(reply["ok"], false, "{id}");
        assert_eq!(reply["error"]["code"], "unavailable", "{id}");
        assert_eq!(
            reply["error"]["message"],
            "component-convert-items: animated text, brush and mesh-bound items cannot enter a component yet.",
            "{id}"
        );
    }
    assert_eq!(value(&owner), original);
    assert_eq!(value(&owner_items), original_items);
    for held in [&owner, &owner_items] {
        assert_eq!(
            (held.content_revision(), held.history_depths()),
            (0, (0, 0))
        );
    }
}

fn owner_for_items() -> NativeObjectHistory {
    owner(&s1_with_animated_item("ly_hand", 3))
}

/// Converting scene layers in a document whose order plan already stacks a declared component's own layer (`comp-x`,
/// `inner`): the new instance layer joins the scene's contexts only, and that component's context stays as it was.
#[test]
fn a_merge_convert_leaves_a_declared_components_order_context_alone() {
    let mut doc = s2_document();
    doc["componentTables"] = json!({"components":{"format":"nemo.native-component-set","formatVersion":1,
        "components":[{"symbolId":"comp-x","totalFrames":24,"layers":[{"layerUid":"inner"}],"objects":[]}],"instances":[]}});
    let own = json!({"contextId":"comp-x","layers":[{"layerUid":"inner","naturalPosition":0,"order":{}}],"scopes":[]});
    doc["compositionOrder"]["contexts"].as_array_mut().unwrap().push(own.clone());
    let mut merged = owner(&doc);
    let reply = send(&mut merged, "many", CONVERT, convert(&["ly_a", "ly_b"]));
    assert_eq!(reply["ok"], true, "{reply}");
    let contexts = value(&merged)["compositionOrder"]["contexts"].clone();
    assert_eq!(contexts.as_array().unwrap().iter().find(|c| c["contextId"] == "comp-x"), Some(&own));
}

const VECTOR: &str = "command.document.object.vector.edit";

/// A vector create (an open two-anchor line) on `layer` of `context` at frame 0; stroke "" is the create sentinel.
fn draw_in(context: &str, layer: &str, placement: &str) -> Value {
    let point = |x: i32, y: i32| json!({"point":{"x":x,"y":y},"handleIn":{"x":0,"y":0},"handleOut":{"x":0,"y":0}});
    let record = json!({"schemaVersion":1,"family":"editable-vector-path",
        "target":{"contextId":context,"frameScope":{"kind":"authored","frame":0},"layerUid":layer,"strokeId":""},
        "geometry":{"kind":"cubic-path","closed":false,"coordinateSpace":"document-world","handleSpace":"relative",
            "segments":[point(0, 0), point(10, 5)]},
        "fill":null,"vector":{"stroke":{"kind":"solid","r":0,"g":0,"b":0,"a":1},"hasRealStroke":true,
            "strokeWidth":2,"strokeCap":"butt","strokeJoin":"miter","opacity":1}});
    json!({"command":"object.vector.create","record":record,"placement":placement})
}
fn component_order(state: &Value, symbol: &str) -> Option<Value> {
    let contexts = state["compositionOrder"]["contexts"].as_array().unwrap();
    contexts.iter().find(|c| c["contextId"] == symbol).cloned()
}
/// Convert the strokes-only layer `ly_a`; returns the component's symbol and inner layer.
fn convert_strokes_only(owner: &mut NativeObjectHistory) -> (String, String) {
    assert_eq!(send(owner, "convert", CONVERT, convert(&["ly_a"]))["ok"], true);
    let state = value(owner);
    let component = &state["componentTables"]["components"]["components"][0];
    let symbol = component["symbolId"].as_str().unwrap().to_owned();
    assert_eq!(component_order(&state, &symbol), None, "only moved images or text declare an order context");
    (symbol, component["layers"][0]["layerUid"].as_str().unwrap().to_owned())
}

/// Mac report: a layer holding only strokes converts to a component the order plan leaves implicit (natural order),
/// and every draw inside it was refused `not_found`. A front draw keeps natural order; a behind draw needs an
/// explicit order, which the component then declares.
#[test]
fn drawing_inside_a_component_converted_from_a_strokes_only_layer_is_applied() {
    let mut owner = owner(&document(&[layer("ly_a", "A", &[(0, "a1"), (0, "a2")])], json!({})));
    let (symbol, inner) = convert_strokes_only(&mut owner);
    let front = send(&mut owner, "front", VECTOR, draw_in(&symbol, &inner, "front"));
    assert_eq!(front["ok"], true, "{front}");
    assert_eq!(component_order(&value(&owner), &symbol), None, "a front draw is still natural order");
    let behind = send(&mut owner, "behind", VECTOR, draw_in(&symbol, &inner, "behind"));
    assert_eq!(behind["ok"], true, "{behind}");
    let state = value(&owner);
    let order = component_order(&state, &symbol).expect("a behind draw declares an explicit order");
    let elements = order["scopes"][0]["elements"].as_array().unwrap();
    let bottom = elements.iter().find(|e| e["naturalPosition"] == 0).unwrap();
    assert_eq!((elements.len(), &bottom["strokeId"]), (4, &behind["result"]["strokeId"]));
    assert_eq!(state["componentTables"]["components"]["components"][0]["objects"].as_array().unwrap().len(), 4);
}

/// The same component saved and reopened: drawing inside it applies, and undo restores the reopened document.
#[test]
fn drawing_inside_a_saved_strokes_only_component_is_applied_and_undoes_exactly() {
    let mut converted = owner(&document(&[layer("ly_a", "A", &[(0, "a1")])], json!({})));
    let (symbol, inner) = convert_strokes_only(&mut converted);
    let saved = value(&converted);
    let mut reopened = owner(&saved);
    let reply = send(&mut reopened, "draw", VECTOR, draw_in(&symbol, &inner, "front"));
    assert_eq!(reply["ok"], true, "{reply}");
    let objects = &value(&reopened)["componentTables"]["components"]["components"][0]["objects"];
    assert_eq!(objects.as_array().unwrap().len(), 2);
    reopened.undo(reopened.content_revision()).unwrap();
    assert_eq!(value(&reopened), saved);
}
