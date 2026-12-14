//! #2256 Q5: the closed `object.component.instance.set` payload and the `instance` read selector, against the shipped
//! transport schema and the contract table (literal payloads, spelled out independently of the table under test).
use super::*;
use serde_json::{json, Value};

const SET: &str = "command.document.object.component.instance.set";
const READ: &str = "query.document.object.component.read";

fn set(extra: Value) -> Value {
    let mut payload = json!({"command":"object.component.instance.set","layerUid":"layer-a"});
    for (key, value) in extra.as_object().expect("object") {
        payload[key] = value.clone();
    }
    payload
}

#[test]
fn every_member_is_optional_and_bounded_by_its_kind() {
    for ok in [
        json!({}),
        json!({"mode":"loop"}),
        json!({"mode":"single","singleFrame":0,"atFrame":4_294_967_295u64}),
        json!({"singleFrame":4_294_967_295u64}),
        json!({"placedAt":-2_147_483_648i64}),
        json!({"placedAt":2_147_483_647}),
        json!({"speed":0.1}),
        json!({"speed":8,"mode":"pingpong","placedAt":3}),
        json!({"timeRemap":true,"atFrame":0}),
        json!({"timeRemap":false}),
    ] {
        assert!(request(SET, &set(ok.clone())), "{ok}");
        assert!(
            crate::native_contract::validate_request(SET, &set(ok.clone())),
            "{ok}"
        );
    }
    for bad in [
        json!({"mode":"bounce"}),
        json!({"mode":"Loop"}),
        json!({"mode":null}),
        json!({"singleFrame":-1}),
        json!({"singleFrame":1.5}),
        json!({"singleFrame":4_294_967_296u64}),
        json!({"singleFrame":"3"}),
        json!({"placedAt":2_147_483_648i64}),
        json!({"placedAt":-2_147_483_649i64}),
        json!({"placedAt":0.5}),
        json!({"speed":0}),
        json!({"speed":-1}),
        json!({"speed":"2"}),
        json!({"speed":null}),
        json!({"atFrame":-1}),
        json!({"timeRemap":1}),
        json!({"timeRemap":null}),
        json!({"timeRemap":"on"}),
        json!({"symTrimIn":1}),
        json!({"symbolId":"sym"}),
    ] {
        assert!(!request(SET, &set(bad.clone())), "{bad}");
    }
    let mut anonymous = set(json!({}));
    anonymous.as_object_mut().unwrap().remove("layerUid");
    assert!(!request(SET, &anonymous));
    assert!(!request(
        SET,
        &json!({"command":"object.component.place","layerUid":"layer-a"})
    ));
}

#[test]
fn the_shipped_schema_and_the_capability_descriptor_declare_the_same_closed_payload() {
    let schema: Value = serde_json::from_str(include_str!(
        "../../engineering/application/native-transport-v2.schema.json"
    ))
    .unwrap();
    let payload = &schema["$defs"]["ObjectComponentInstanceSetPayload"];
    assert_eq!(payload["additionalProperties"], false);
    assert_eq!(payload["required"], json!(["command", "layerUid"]));
    let mut members: Vec<&str> = payload["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    members.sort_unstable();
    let mut table: Vec<&str> = SPECS
        .iter()
        .find(|row| row.0 == "component.instance.set")
        .unwrap()
        .3
        .split(' ')
        .map(|m| m.split(':').next().unwrap())
        .collect();
    table.push("command");
    table.sort_unstable();
    assert_eq!(
        members, table,
        "the schema and the table name the same members"
    );
    let requests = schema["$defs"]["Request"]["oneOf"].as_array().unwrap();
    let branches = requests
        .iter()
        .filter(|b| b["allOf"][1]["properties"]["operation"]["const"] == SET)
        .count();
    assert_eq!(branches, 1);
    let descriptor: Value = serde_json::from_str(include_str!(
        "../../engineering/application/capabilities-v2/native-object-component.json"
    ))
    .unwrap();
    assert!(descriptor["operations"]
        .as_array()
        .unwrap()
        .contains(&json!(SET)));
}

#[test]
fn the_instance_read_selector_names_one_layer_and_one_frame_and_nothing_else() {
    for selector in [
        json!({"kind":"instance","layerUid":"layer-a","frame":0}),
        json!({"kind":"instance","layerUid":"x".repeat(128),"frame":9_007_199_254_740_991u64}),
    ] {
        let payload = json!({"atRevision":7,"documentSnapshotId":"native-object:document:7","selector":selector});
        assert!(read::request(&payload), "{payload}");
        assert!(
            crate::native_contract::validate_request(READ, &payload),
            "{payload}"
        );
    }
    for selector in [
        json!({"kind":"instance","layerUid":"layer-a"}),
        json!({"kind":"instance","frame":0}),
        json!({"kind":"instance","layerUid":"","frame":0}),
        json!({"kind":"instance","layerUid":"x".repeat(129),"frame":0}),
        json!({"kind":"instance","layerUid":"layer-a","frame":-1}),
        json!({"kind":"instance","layerUid":"layer-a","frame":1.5}),
        json!({"kind":"instance","layerUid":"layer-a","frame":9_007_199_254_740_992u64}),
        json!({"kind":"instance","layerUid":"layer-a","frame":0,"cursor":0}),
    ] {
        let payload = json!({"atRevision":7,"documentSnapshotId":"native-object:document:7","selector":selector});
        assert!(!read::request(&payload), "{payload}");
    }
}

#[test]
fn a_malformed_instance_view_is_not_an_answer() {
    let payload = json!({"atRevision":7,"documentSnapshotId":"native-object:document:7","selector":{"kind":"instance","layerUid":"ly_inst","frame":3}});
    let view = json!({"atRevision":7,"documentSnapshotId":"native-object:document:7","kind":"instance","layerUid":"ly_inst",
        "componentId":"sym_a","mode":"once","singleFrame":0,"speed":1,"placedAt":0,"totalFrames":24,"resolvedFrame":3,"explicit":false});
    assert!(read::result(&payload, &view));
    let mut blank = view.clone();
    blank["resolvedFrame"] = Value::Null;
    assert!(read::result(&payload, &blank));
    let patch = |key: &str, value: Value| {
        let mut bad = view.clone();
        bad[key] = value;
        bad
    };
    for bad in [
        patch("layerUid", json!("other")),
        patch("componentId", json!("")),
        patch("mode", json!("bounce")),
        patch("singleFrame", json!(-1)),
        patch("speed", json!(0)),
        patch("speed", json!("1")),
        patch("placedAt", json!(null)),
        patch("totalFrames", json!(-1)),
        patch("resolvedFrame", json!(1.5)),
        patch("resolvedFrame", json!(-1)),
        patch("explicit", json!(0)),
        patch("kind", json!("duplicator")),
        patch("atRevision", json!(8)),
    ] {
        assert!(!read::result(&payload, &bad), "{bad}");
    }
    let mut extra = view.clone();
    extra["extra"] = json!(true);
    assert!(!read::result(&payload, &extra));
    let mut missing = view.clone();
    missing.as_object_mut().unwrap().remove("explicit");
    assert!(!read::result(&payload, &missing));
}

const BREAK: &str = "command.document.object.component.breakApart";

fn break_apart(extra: Value) -> Value {
    let mut payload = json!({"command":"object.component.breakApart","contextId":"scene-root","layerUid":"layer-a"});
    for (key, value) in extra.as_object().expect("object") {
        payload[key] = value.clone();
    }
    payload
}

#[test]
fn break_apart_names_a_context_and_a_layer_and_nothing_else() {
    assert!(request(BREAK, &break_apart(json!({}))));
    assert!(crate::native_contract::validate_request(BREAK, &break_apart(json!({}))));
    for bad in [
        json!({"extra":1}),
        json!({"layerUid":""}),
        json!({"layerUid":null}),
        json!({"layerUid":7}),
        json!({"contextId":null}),
        json!({"command":"object.component.convert"}),
    ] {
        assert!(!request(BREAK, &break_apart(bad.clone())), "{bad}");
    }
    let mut missing = break_apart(json!({}));
    missing.as_object_mut().unwrap().remove("layerUid");
    assert!(!request(BREAK, &missing));
    let mut no_context = break_apart(json!({}));
    no_context.as_object_mut().unwrap().remove("contextId");
    assert!(!request(BREAK, &no_context));
}

const STATE: &str = "command.document.object.component.state.edit";

fn state_edit(extra: Value) -> Value {
    let mut payload = json!({"command":"object.component.state.edit","contextId":"component-a","kind":"clearMarkers"});
    for (key, value) in extra.as_object().expect("object") {
        payload[key] = value.clone();
    }
    payload
}

#[test]
fn state_edit_admits_each_kind_with_its_members_and_nothing_else() {
    for good in [
        json!({}),
        json!({"kind":"clearCamera"}),
        json!({"kind":"setCameraKey","frame":0,"x":1,"y":2,"w":3}),
        json!({"kind":"setCameraKey","frame":9,"x":-1.5,"y":0,"w":640,"rot":90,"hOut":[1,2],"hIn":[3,4],"ease":[0.25,0.1,0.25,1]}),
        json!({"kind":"removeCameraKey","frame":4}),
        json!({"kind":"setCameraEase","frame":4,"ease":[0,0,1,1]}),
        json!({"kind":"addMarker","frame":3}),
        json!({"kind":"addMarker","frame":3,"name":"","color":"#e8b64c"}),
        json!({"kind":"updateMarker","frame":3,"newFrame":5,"name":"x","color":"#000"}),
        json!({"kind":"removeMarker","frame":3}),
    ] {
        assert!(request(STATE, &state_edit(good.clone())), "{good}");
        assert!(crate::native_contract::validate_request(STATE, &state_edit(good.clone())), "{good}");
    }
    for bad in [
        json!({"kind":"nope"}),
        json!({"kind":null}),
        json!({"contextId":""}),
        json!({"contextId":7}),
        json!({"extra":1}),
        json!({"frame":-1}),
        json!({"frame":1.5}),
        json!({"frame":4294967296u64}),
        json!({"x":"1"}),
        json!({"w":0}),
        json!({"w":-3}),
        json!({"hOut":[1]}),
        json!({"hIn":[1,2,3]}),
        json!({"ease":[0,0,1]}),
        json!({"ease":[2,0,0.5,1]}),
        json!({"ease":[0.5,0,-1,1]}),
        json!({"name":7}),
        json!({"name":"a".repeat(257)}),
        json!({"color":""}),
        json!({"newFrame":-2}),
        json!({"command":"object.component.convert"}),
    ] {
        assert!(!request(STATE, &state_edit(bad.clone())), "{bad}");
    }
    let mut no_kind = state_edit(json!({}));
    no_kind.as_object_mut().unwrap().remove("kind");
    assert!(!request(STATE, &no_kind));
    let mut no_context = state_edit(json!({}));
    no_context.as_object_mut().unwrap().remove("contextId");
    assert!(!request(STATE, &no_context));
}
