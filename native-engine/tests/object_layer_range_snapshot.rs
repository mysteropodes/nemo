//! Range projection through the actual immutable reader and existing timing-query dispatcher.
use super::*;
use crate::object_codec::{decode_storage_project, encode_storage_project};
use crate::object_document::ObjectDocument;
use crate::request_receipts::OpacityRequest;
#[path = "object_frame_edit_document_build.rs"]
#[allow(dead_code)]
mod build;
#[path = "object_layer_shift_build.rs"]
#[allow(dead_code)]
mod fixture;
#[path = "object_exposure_edit_key_rows.rs"]
#[allow(dead_code)]
mod rows;
fn selector(s: &ObjectSnapshot) -> Value {
    json!({"atRevision":s.content_revision(),"documentSnapshotId":s.snapshot_id(),
        "contextId":"scene-root","layerUid":"L0","frame":1,"view":"range"})
}
fn snapshot(d: ObjectDocument) -> ObjectSnapshot {
    ObjectSnapshot::from_admitted("range-read".into(), d).unwrap()
}
fn read(s: &ObjectSnapshot, q: &Value) -> Result<Value, DispatchErrorCode> {
    s.query_layer_range_json(q.to_string().as_bytes())
}
#[test]
fn no_timing_layer_has_exact_real_raw_and_clamped_edges_without_a_fabricated_exposure() {
    let mut v = fixture::value(&fixture::document());
    v["layers"][0].as_object_mut().unwrap().remove("timing");
    v["layers"][0]["range"] = json!({"inPoint":-2,"outPoint":9});
    let s = snapshot(decode_storage_project(v.to_string().as_bytes()).unwrap());
    let before = encode_storage_project(s.document()).unwrap();
    let q = selector(&s);
    let value = read(&s, &q).unwrap();
    assert_eq!(
        value,
        json!({"kind":"layerRange","instanceId":s.instance_id(),
        "documentId":s.document_id(),"atRevision":0,"documentSnapshotId":s.snapshot_id(),"contextId":"scene-root",
        "layerUid":"L0","frame":1,"range":{"rawInPoint":-2.0,"rawOutPoint":9.0,"inPoint":0.0,"outPoint":5.0,
            "hasCustomRange":true,"hasTimeLink":false,"keyFrames":[1]}})
    );
    let mut old = q.clone();
    old.as_object_mut().unwrap().remove("view");
    assert!(matches!(
        s.query_layer_timing_json(old.to_string().as_bytes()),
        Err(DispatchErrorCode::Unavailable)
    ));
    assert_eq!(encode_storage_project(s.document()).unwrap(), before);
}
#[test]
fn layer_markers_and_effect_keys_ride_the_range_read_as_the_baseline_snap_targets() {
    let mut v = fixture::value(&fixture::document());
    v["layers"][0].as_object_mut().unwrap().remove("timing");
    let long = "m".repeat(40);
    v["layers"][0]["range"] = json!({"inPoint":-2,"outPoint":9,"markers":[{"frame":4,"name":long,"color":"#fff"},{"frame":1},
        {"frame":2,"name":"Cut","color":"red"},{"frame":3,"color":"#4a9eff80"},{"frame":5,"color":"#e8b64c"}]});
    v["layers"][0]["effects"] = json!([
        {"type":"blur","enabled":true,"keys":{"p1":{"keys":[{"frame":1,"v":[2]},{"frame":3,"v":[1]}]},"p2":null}},
        {"type":"glow","enabled":false,"keys":{"p1":{"keys":[{"frame":3,"v":[1]},{"frame":5,"v":[1]}]}}}]);
    let s = snapshot(decode_storage_project(v.to_string().as_bytes()).unwrap());
    let range = read(&s, &selector(&s)).unwrap()["range"].clone();
    assert_eq!(
        range["markers"],
        json!([{"frame":1,"color":null},{"frame":2,"name":"Cut","color":null},{"frame":3,"color":"#4a9eff80"},
            {"frame":4,"name":"m".repeat(32),"color":"#fff"},{"frame":5}])
    );
    assert_eq!(range["effectKeys"], json!([1, 3, 5]));
    assert_eq!(range["rawInPoint"], -2.0);
    // The fixture layer carries one rotation key at frame 1.
    assert_eq!(range["keyFrames"], json!([1]));
    // A plain layer keeps the six-field range: no list is printed when empty.
    let mut bare = fixture::value(&fixture::document());
    bare.as_object_mut().unwrap().remove("propertyHolders");
    let plain = snapshot(fixture::admit(bare));
    let plain = read(&plain, &selector(&plain)).unwrap();
    assert_eq!(plain["range"].as_object().unwrap().len(), 6);
}
#[test]
fn every_property_key_of_the_layer_rides_the_range_read_one_entry_per_key_and_no_other_layer_is_listed() {
    let mut v = fixture::value(&fixture::document());
    v["layers"][0].as_object_mut().unwrap().remove("timing");
    v["layers"][0]["range"] = json!({"inPoint":-2,"outPoint":9});
    // The fixture's L0 holder already carries a rotation key at frame 1; add a second property with two keys (one shared frame) and another layer's.
    v["propertyHolders"][0]["properties"].as_array_mut().unwrap().push(
        json!({"property":"opacity","track":{"keys":[{"frame":1,"v":[20]},{"frame":5,"v":[10]},{"frame":40,"v":[0]}]}}));
    v["propertyHolders"].as_array_mut().unwrap().push(json!({"target":{"contextId":"scene-root","layerUid":"L1"},
        "properties":[{"property":"opacity","track":{"keys":[{"frame":3,"v":[5]}]}}]}));
    let s = snapshot(decode_storage_project(v.to_string().as_bytes()).expect("holders admitted"));
    let range = read(&s, &selector(&s)).unwrap()["range"].clone();
    // Ascending, a frame shared by two keys printed twice, a frame past the composition left out.
    assert_eq!(range["keyFrames"], json!([1, 1, 5]));
}
#[test]
fn original_timing_selector_and_range_view_are_closed_separate_reads_with_same_snapshot_identity() {
    let s = snapshot(fixture::document());
    let q = selector(&s);
    let mut old = q.clone();
    old.as_object_mut().unwrap().remove("view");
    let timing = serde_json::to_value(
        s.query_layer_timing_json(old.to_string().as_bytes())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(timing.as_object().unwrap().len(), 11);
    assert!(timing.get("range").is_none());
    assert!(timing.get("kind").is_none());
    assert!(s.query_layer_timing_json(q.to_string().as_bytes()).is_err());
    let range = read(&s, &q).unwrap();
    assert_eq!(range.as_object().unwrap().len(), 9);
    for k in [
        "instanceId",
        "documentId",
        "atRevision",
        "documentSnapshotId",
        "contextId",
        "layerUid",
        "frame",
    ] {
        assert_eq!(timing[k], range[k]);
    }
    let typed: OpacityRequest=serde_json::from_value(json!({"apiVersion":2,"requestId":"range-query",
        "instanceId":s.instance_id(),"documentId":s.document_id(),"operation":"query.document.object.layer.timing","payload":q})).unwrap();
    let response = s.dispatch_layer_timing(&typed).unwrap();
    assert!(response.ok);
    assert_eq!(response.result, Some(range));
    assert_eq!(response.content_revision, 0);
    assert_eq!(response.request_id, "range-query");
}
#[test]
fn range_query_rejects_stale_unknown_duplicate_extra_context_and_encoded_bounds_without_mutation() {
    let s = snapshot(fixture::document());
    let before = encode_storage_project(s.document()).unwrap();
    for (field, bad, expected) in [
        ("atRevision", json!(1), DispatchErrorCode::StaleRevision),
        (
            "documentSnapshotId",
            json!("other"),
            DispatchErrorCode::StaleRevision,
        ),
        ("view", json!("unknown"), DispatchErrorCode::InvalidRequest),
        ("extra", json!(1), DispatchErrorCode::InvalidRequest),
        (
            "contextId",
            json!("component"),
            DispatchErrorCode::Unavailable,
        ),
        ("layerUid", json!("missing"), DispatchErrorCode::NotFound),
        ("frame", json!(6), DispatchErrorCode::InvalidRequest),
    ] {
        let mut q = selector(&s);
        q[field] = bad;
        assert_eq!(read(&s, &q).unwrap_err(), expected);
    }
    let raw = selector(&s).to_string();
    let duplicate = raw.replace("\"view\":", "\"view\":\"range\",\"view\":");
    assert_ne!(duplicate, raw);
    assert_eq!(
        s.query_layer_range_json(duplicate.as_bytes()).unwrap_err(),
        DispatchErrorCode::InvalidRequest
    );
    let mut padded = raw.into_bytes();
    padded.resize(4097, b' ');
    assert_eq!(
        s.query_layer_range_json(&padded).unwrap_err(),
        DispatchErrorCode::InvalidRequest
    );
    assert_eq!(encode_storage_project(s.document()).unwrap(), before);
}
#[test]
fn range_query_preserves_inverted_edges_and_its_complete_reply_guard() {
    let mut v = fixture::value(&fixture::document());
    v["layers"][0]["range"] = json!({"inPoint":4,"outPoint":1,"timeLink":null});
    let s = snapshot(fixture::admit(v));
    let q = selector(&s);
    let value = read(&s, &q).unwrap();
    assert_eq!(
        value["range"],
        json!({"rawInPoint":4.0,"rawOutPoint":1.0,"inPoint":4.0,"outPoint":1.0,"hasCustomRange":true,"hasTimeLink":false,"keyFrames":[1]})
    );
    let typed: OpacityRequest=serde_json::from_value(json!({"apiVersion":2,"requestId":"x".repeat(4096),
        "instanceId":s.instance_id(),"documentId":s.document_id(),"operation":"query.document.object.layer.timing","payload":q})).unwrap();
    let response = s.dispatch_layer_timing(&typed).unwrap();
    assert!(!response.ok);
    assert!(response.result.is_none());
}
/// A layer whose `count` markers (all inside the six-frame composition; the record does not dedupe frames) carry `name` and
/// `color`, under the colour label `label`; the markers the range read prints.
fn printed(label: Option<&str>, count: usize, name: &str, color: &str) -> Vec<Value> {
    let mut v = fixture::value(&fixture::document());
    v["layers"][0].as_object_mut().unwrap().remove("timing");
    if let Some(label) = label {
        v["layers"][0]["color"] = json!(label);
    }
    let list: Vec<Value> = (0..count)
        .map(|f| json!({"frame":f % 6,"name":name,"color":color}))
        .collect();
    v["layers"][0]["range"] = json!({"inPoint":0,"outPoint":5,"markers":list});
    let s = snapshot(decode_storage_project(v.to_string().as_bytes()).unwrap());
    let range = read(&s, &selector(&s)).unwrap()["range"].clone();
    range["markers"].as_array().unwrap().clone()
}
#[test]
fn a_marker_in_its_layers_colour_prints_no_colour_and_a_list_holds_at_most_64_markers() {
    // The colour layer.marker.add stores (the label, or the default without one) is left out, so it costs nothing.
    let plain = printed(None, 80, "", "#e8b64c");
    assert_eq!(
        plain.len(),
        64,
        "cut at the schema's 64 entries, not only at 1 KiB"
    );
    assert!(plain.iter().all(|m| m.as_object().unwrap().len() == 1));
    let labelled = printed(Some("#336699"), 80, "", "#336699");
    assert_eq!(labelled.len(), 64);
    assert!(labelled.iter().all(|m| m.get("color").is_none()));
    // Under a label, the default colour is a colour of its own and is printed.
    assert_eq!(
        printed(Some("#336699"), 1, "", "#e8b64c")[0]["color"],
        "#e8b64c"
    );
}
#[test]
fn printed_marker_colours_count_against_the_marker_list_budget() {
    // Relabelled since: every marker keeps (and pays for) its own colour out of the same 1 KiB as the frames and names.
    let markers = printed(Some("#336699"), 60, &"n".repeat(32), "#e8b64c");
    assert!(markers.iter().all(|m| m["color"] == "#e8b64c"));
    let entry = markers[0].to_string().len() + 1;
    let bytes: usize = markers.iter().map(|m| m.to_string().len() + 1).sum();
    assert!(bytes <= 1024 && bytes + entry > 1024);
    assert_eq!(markers.len(), 1024 / entry);
}
