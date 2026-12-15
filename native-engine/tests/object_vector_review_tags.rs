//! #2371 Review view, slice 1: the baseline team-review tags (`serP` origin/main app.js:699-733) are stored in
//! `vectorExt.review`, round-trip through both codecs with absent, zero and present values kept apart, and what serP can
//! never write is refused. A document without the member decodes and saves exactly as before.
use super::{brush, decode, decoded, kind_of, put, record_doc};
use crate::object_codec::{decode_storage_project, encode_project, encode_storage_project, ObjectCodecErrorKind};
use serde_json::{json, Value};

fn tagged(review: Value) -> Value {
    put(brush(), "/vectorExt", json!({ "review": review }))
}
fn ghost() -> Value {
    json!({"ownerId": "u_ana", "ownerName": "Ana", "ownerColor": "#ff8800", "isRevisionGhost": true,
        "revisionAction": "delete", "preRevisionOpacity": 0.0})
}

#[test]
fn the_review_tags_round_trip_through_both_codecs_and_old_documents_are_unchanged() {
    for review in [ghost(), json!({"ownerId": "u_bo", "revisionParentId": "st_9"}), json!({"preRevisionOpacity": 0.6})] {
        let bytes = encode_project(&decoded(tagged(review.clone()))).unwrap();
        let saved = serde_json::from_slice::<Value>(&bytes).unwrap()["objects"][0].clone();
        assert_eq!(saved["vectorExt"], json!({ "review": review }), "stored as authored");
        let storage = encode_storage_project(&decoded(tagged(review.clone()))).unwrap();
        let reopened = decode_storage_project(&storage).unwrap();
        assert_eq!(encode_storage_project(&reopened).unwrap(), storage, "{review}: reopens unchanged");
    }
    let plain = encode_project(&decoded(brush())).unwrap();
    assert!(serde_json::from_slice::<Value>(&plain).unwrap()["objects"][0].get("vectorExt").is_none(), "no member, no slot");
}

#[test]
fn what_the_baseline_serializer_never_writes_is_refused() {
    let long = "x".repeat(1025);
    for review in [
        json!({}),
        json!({"ownerId": ""}),
        json!({"ownerName": long}),
        json!({"ownerColor": 7}),
        json!({"isRevisionGhost": false}),
        json!({"revisionAction": "move"}),
        json!({"preRevisionOpacity": "1"}),
        json!({"ownerId": "u", "role": "supervisor"}),
    ] {
        let kind = kind_of(&record_doc(vec![tagged(review.clone())]));
        assert!(matches!(kind, ObjectCodecErrorKind::Invalid | ObjectCodecErrorKind::Unsupported), "{review}: {kind:?}");
    }
    assert!(decode(&record_doc(vec![tagged(json!({"ownerName": "x".repeat(1024)}))])).is_ok(), "control at the bound");
}

#[test]
fn a_ghost_is_recognised_and_a_boolean_island_keeps_only_the_owner() {
    let doc = decoded(tagged(ghost()));
    let record = &doc.objects()[0];
    assert!(record.is_revision_ghost());
    assert!(!decoded(tagged(json!({"ownerId": "u_ana"}))).objects()[0].is_revision_ghost());
    assert!(!decoded(brush()).objects()[0].is_revision_ghost());
    let tags = record.vector_ext.value().unwrap().review.value().unwrap();
    assert_eq!(
        serde_json::to_value(tags.owner_only().unwrap()).unwrap(),
        json!({"ownerId": "u_ana", "ownerName": "Ana", "ownerColor": "#ff8800"})
    );
    let link = decoded(tagged(json!({"revisionParentId": "st_9"})));
    assert!(link.objects()[0].vector_ext.value().unwrap().review.value().unwrap().owner_only().is_none());
}
