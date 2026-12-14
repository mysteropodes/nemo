//! Common validator cases for the L01-J vector operations, authored UNRUN (no compiler by rule). Literal payloads; every
//! guard is paired with a one-member mutation that must refuse.
use super::*;
use serde_json::json;
#[path = "native_fill_trace_contract_tests.rs"]
mod fill_trace;
#[path = "native_mask_contract_tests.rs"]
mod masks;

fn stable() -> Value {
    json!({"contextId":"scene-root","frameScope":{"kind":"authored","frame":3},"layerUid":"L1","strokeId":"native-stroke:8:0"})
}
fn created() -> Value {
    let mut t = stable();
    t["strokeId"] = json!("");
    t
}
fn seg(x: f64, y: f64) -> Value {
    json!({"point":{"x":x,"y":y},"handleIn":{"x":0,"y":0},"handleOut":{"x":0,"y":0}})
}
fn record(target: Value) -> Value {
    json!({"schemaVersion":1,"family":"editable-vector-path","target":target,
        "geometry":{"kind":"cubic-path","closed":false,"coordinateSpace":"document-world","handleSpace":"relative",
            "segments":[seg(10.0, 20.0), seg(110.0, 70.0)]},
        "fill":null,
        "vector":{"stroke":{"kind":"solid","r":0.0,"g":0.5,"b":1.0,"a":1.0},"hasRealStroke":true,"strokeWidth":4,
            "strokeCap":"round","strokeJoin":"miter","miterLimit":10,"dashArray":[4,2],"dashOffset":0,"paintOrder":"strokeFirst","opacity":1}})
}
fn ribbon() -> Value {
    let mut r = record(stable());
    r["vector"]["stroke"] = Value::Null;
    r["vector"]["hasRealStroke"] = json!(false);
    r["fill"] = json!({"kind":"solid","r":0,"g":0,"b":0,"a":1});
    r["vectorExt"] = json!({"pressure":{
        "centerSegments":[{"point":{"x":1,"y":2},"handleIn":{"x":0,"y":0},"handleOut":{"x":3,"y":0},"width":6.5}],
        "widthProfile":[{"t":0,"width":2},{"t":0.5,"width":6},{"t":1,"width":2}],
        "strokeProfile":"taper-both","profileBase":12},
        "paramShape":{"kind":"rect","tl":5,"tr":0,"br":0,"bl":10,"box":{"x1":0,"y1":0,"x2":100,"y2":50}},"boxAngle":30});
    r
}
fn commands() -> Vec<(&'static str, Value)> {
    vec![
        (
            VECTOR,
            json!({"command":"object.vector.create","record":record(created())}),
        ),
        (
            VECTOR,
            json!({"command":"object.vector.replace","record":record(stable())}),
        ),
        (
            VECTOR,
            json!({"command":"object.vector.delete","stableTarget":stable()}),
        ),
        (
            PARAMETRIC,
            json!({"command":"object.parametric.set","stableTarget":stable(),"paramShape":{"kind":"star","pointCount":5,"innerRatio":0.5}}),
        ),
        (
            PARAMETRIC,
            json!({"command":"object.parametric.translate","stableTarget":stable(),"delta":[3,-4.5]}),
        ),
        (
            PARAMETRIC,
            json!({"command":"object.parametric.scale","stableTarget":stable(),"scale":[2,-1],"anchor":[10,20]}),
        ),
        (
            PARAMETRIC,
            json!({"command":"object.parametric.convert","stableTarget":stable()}),
        ),
        (
            EFFECTS,
            json!({"command":"object.path.effects.set","layerUid":"L1","stack":[{"type":"zigzag","enabled":true,"p1":12,"p2":4,"p3":0},{"type":"roughen","p1":null}]}),
        ),
        (
            VECTOR,
            json!({"command":"object.vector.createMany","records":[record(created()),record(created())]}),
        ),
    ]
}
fn envelope(operation: &str, payload: Value, expected: Option<u64>) -> NativeApplicationRequest {
    NativeApplicationRequest {
        api_version: 2,
        request_id: "vector-7".into(),
        instance_id: "instance-A".into(),
        document_id: "document-A".into(),
        expected_revision: expected,
        operation: operation.into(),
        payload,
        cancelled_before_dispatch: false,
    }
}
fn response(
    request: &NativeApplicationRequest,
    revision: u64,
    result: Value,
) -> NativeApplicationResponse {
    NativeApplicationResponse {
        api_version: 2,
        request_id: request.request_id.clone(),
        instance_id: request.instance_id.clone(),
        document_id: request.document_id.clone(),
        content_revision: revision,
        ok: true,
        result: Some(result),
        error: None,
    }
}

#[test]
fn every_vector_command_is_admitted_in_its_closed_shape() {
    for (operation, payload) in commands() {
        assert!(request(operation, &payload), "{payload}");
    }
    assert!(
        super::record(&ribbon()),
        "a ribbon with pressure, paramShape and boxAngle is a valid read-back record"
    );
    assert!(
        owns(VECTOR)
            && owns(PARAMETRIC)
            && owns(EFFECTS)
            && !owns("command.document.object.item.edit")
    );
}

#[test]
fn a_missing_null_or_extra_member_refuses_every_command() {
    for (operation, payload) in commands() {
        for key in payload.as_object().unwrap().keys() {
            let mut missing = payload.clone();
            missing.as_object_mut().unwrap().remove(key);
            assert!(!request(operation, &missing), "missing {key}: {payload}");
            let mut null = payload.clone();
            null[key] = Value::Null;
            assert!(!request(operation, &null), "null {key}: {payload}");
        }
        let mut extra = payload.clone();
        extra["extra"] = json!(1);
        assert!(!request(operation, &extra), "extra: {payload}");
        assert!(
            !request(
                if operation == VECTOR {
                    PARAMETRIC
                } else {
                    VECTOR
                },
                &payload
            ),
            "wrong operation: {payload}"
        );
    }
}

#[test]
fn created_records_name_no_stroke_and_replaced_records_name_an_authored_one() {
    let named = json!({"command":"object.vector.create","record":record(stable())});
    assert!(
        !request(VECTOR, &named),
        "a create must not choose its stroke id"
    );
    let unnamed = json!({"command":"object.vector.replace","record":record(created())});
    assert!(!request(VECTOR, &unnamed), "a replace names the stroke");
    let mut reference = record(stable());
    reference["target"]["frameScope"]["kind"] = json!("reference");
    assert!(!request(
        VECTOR,
        &json!({"command":"object.vector.replace","record":reference.clone()})
    ));
    assert!(
        super::record(&reference),
        "a reference-scope record is readable"
    );
}

#[test]
fn parameter_and_effect_payloads_keep_their_own_member_sets() {
    let set_with_box = json!({"command":"object.parametric.set","stableTarget":stable(),
        "paramShape":{"kind":"rect","tl":1,"box":{"x1":0,"y1":0,"x2":1,"y2":1}}});
    assert!(
        !request(PARAMETRIC, &set_with_box),
        "a parameter set carries no box"
    );
    let bad_kind = json!({"command":"object.parametric.set","stableTarget":stable(),"paramShape":{"kind":"line"}});
    assert!(!request(PARAMETRIC, &bad_kind));
    let short_delta =
        json!({"command":"object.parametric.translate","stableTarget":stable(),"delta":[1]});
    assert!(!request(PARAMETRIC, &short_delta));
    let nan_scale = json!({"command":"object.parametric.scale","stableTarget":stable(),"scale":[1,"2"],"anchor":[0,0]});
    assert!(!request(PARAMETRIC, &nan_scale));
    let convert_with_shape = json!({"command":"object.parametric.convert","stableTarget":stable(),
        "paramShape":{"kind":"ellipse","startAngle":0,"sweep":359.9,"innerRadius":0}});
    assert!(
        !request(PARAMETRIC, &convert_with_shape),
        "a convert carries only its target"
    );
    let convert_created = json!({"command":"object.parametric.convert","stableTarget":created()});
    assert!(
        !request(PARAMETRIC, &convert_created),
        "a convert names an existing stroke"
    );
    for stack in [
        json!([{"type":"wave"}]),
        json!([{"type":"zigzag","enabled":null}]),
        json!([{"type":"zigzag","p1":"12"}]),
        json!([{"type":"zigzag","p4":1}]),
        json!({"type":"zigzag"}),
    ] {
        let payload = json!({"command":"object.path.effects.set","layerUid":"L1","stack":stack});
        assert!(!request(EFFECTS, &payload), "{payload}");
    }
    let empty = json!({"command":"object.path.effects.set","layerUid":"L1","stack":[]});
    assert!(
        request(EFFECTS, &empty),
        "an empty stack is an authored empty stack"
    );
}

#[test]
fn receipts_name_the_operation_and_the_stroke_they_touched() {
    let create = commands()[0].1.clone();
    let replace = commands()[1].1.clone();
    let delete = commands()[2].1.clone();
    let receipt = |operation: &str, stroke: &str, applied: bool| json!({"applied":applied,"historyEntriesAdded":u64::from(applied),"operation":operation,"strokeId":stroke});
    assert!(result(
        VECTOR,
        &create,
        &receipt("create", "native-stroke:8:0", true)
    ));
    assert!(!result(
        VECTOR,
        &create,
        &receipt("create", "native-stroke:8:0", false)
    ));
    assert!(!result(
        VECTOR,
        &create,
        &receipt("create", "other:8:0", true)
    ));
    assert!(!result(
        VECTOR,
        &create,
        &receipt("replace", "native-stroke:8:0", true)
    ));
    assert!(result(
        VECTOR,
        &replace,
        &receipt("replace", "native-stroke:8:0", false)
    ));
    assert!(!result(
        VECTOR,
        &replace,
        &receipt("replace", "native-stroke:9:0", true)
    ));
    assert!(result(
        VECTOR,
        &delete,
        &receipt("delete", "native-stroke:8:0", true)
    ));
    assert!(!result(
        VECTOR,
        &delete,
        &json!({"applied":true,"historyEntriesAdded":1})
    ));
    let compact = json!({"applied":true,"historyEntriesAdded":1});
    assert!(result(PARAMETRIC, &commands()[4].1, &compact));
    assert!(result(
        EFFECTS,
        &commands()[6].1,
        &json!({"applied":false,"historyEntriesAdded":0})
    ));
    assert!(!result(
        EFFECTS,
        &commands()[6].1,
        &json!({"applied":false,"historyEntriesAdded":1})
    ));
    assert!(!result(
        EFFECTS,
        &commands()[6].1,
        &json!({"applied":true,"historyEntriesAdded":1,"strokeId":"x"})
    ));
}

#[test]
fn a_receipt_advances_the_revision_by_exactly_its_own_disposition() {
    let q = envelope(PARAMETRIC, commands()[4].1.clone(), Some(7));
    let changed = json!({"applied":true,"historyEntriesAdded":1});
    let noop = json!({"applied":false,"historyEntriesAdded":0});
    assert!(response_matches(&q, &response(&q, 8, changed.clone())));
    assert!(response_matches(&q, &response(&q, 7, noop.clone())));
    assert!(!response_matches(&q, &response(&q, 7, changed)));
    assert!(!response_matches(&q, &response(&q, 8, noop)));
    let mut foreign = response(&q, 8, json!({"applied":true,"historyEntriesAdded":1}));
    foreign.document_id = "document-B".into();
    assert!(!response_matches(&q, &foreign));
    let mut missing = response(&q, 8, Value::Null);
    missing.result = None;
    assert!(!response_matches(&q, &missing));
    let other = envelope("command.document.object.item.edit", json!({}), Some(7));
    assert!(
        response_matches(&other, &response(&other, 99, json!({}))),
        "other operations are not this hook's"
    );
}

#[test]
fn a_well_formed_vector_receipt_cannot_bless_a_missing_or_foreign_command() {
    let valid = json!({"command":"object.vector.create","record":record(created())});
    let receipt = json!({
        "applied":true,
        "historyEntriesAdded":1,
        "operation":"create",
        "strokeId":"native-stroke:8:0"
    });
    assert!(request(VECTOR, &valid));
    assert!(result(VECTOR, &valid, &receipt));

    let mut missing = valid.clone();
    missing.as_object_mut().unwrap().remove("command");
    assert!(!request(VECTOR, &missing));
    assert!(!result(VECTOR, &missing, &receipt));

    for command in [Value::Null, json!(7), json!("object.parametric.set")] {
        let mut forged = valid.clone();
        forged["command"] = command;
        assert!(!request(VECTOR, &forged));
        assert!(!result(VECTOR, &forged, &receipt));
    }

    let mut unknown = valid;
    unknown["command"] = json!("object.vector.retarget");
    let mut echoed = receipt;
    echoed["operation"] = json!("retarget");
    assert!(!request(VECTOR, &unknown));
    assert!(
        !result(VECTOR, &unknown, &echoed),
        "echoing an unknown operation with a valid-looking native stroke is not admission"
    );
}

/// #2256: a target names the scene root or a component context id; the shape is bounded, the declared set is the owner's.
#[test]
fn a_target_may_name_a_component_context_id_but_never_free_text() {
    let in_context = |context: &str| {
        let mut t = created();
        t["contextId"] = json!(context);
        json!({"command":"object.vector.create","record":record(t)})
    };
    assert!(request(VECTOR, &in_context("comp-a")));
    assert!(request(VECTOR, &in_context("component:c_1.v2/x")));
    for bad in ["", "two words", "semi;colon", &"x".repeat(129)] {
        assert!(!request(VECTOR, &in_context(bad)), "{bad:?}");
    }
    let mut t = stable();
    t["contextId"] = json!("comp-a");
    assert!(request(VECTOR, &json!({"command":"object.vector.delete","stableTarget":t})));
    let mut mixed = created();
    mixed["contextId"] = json!("comp-a");
    let many = json!({"command":"object.vector.createMany","records":[record(mixed.clone()), record(created())]});
    assert!(!request(VECTOR, &many), "createMany stays on one context");
}

#[path = "native_vector_contract_record_tests.rs"]
mod vector_contract_record;
