//! #2371: a frozen review ghost belongs to its own keyframe only. Baseline `splitTweenables` (origin/main tweens.js:3598)
//! returns before the ghost reaches matching or the held list, so a generated in-between neither morphs it nor repeats it.
use super::*;
use crate::object_document::ObjectDocument;
use serde_json::{json, Value};

fn line(id: &str, frame: u32, x: f64, review: Option<Value>) -> Value {
    let p = |x: f64, y: f64| json!({"point":{"x":x,"y":y},"handleIn":{"x":0,"y":0},"handleOut":{"x":0,"y":0}});
    let mut record = json!({"schemaVersion":1,"family":"editable-vector-path",
        "target":{"contextId":"scene-root","frameScope":{"kind":"authored","frame":frame},"layerUid":"L0","strokeId":id},
        "geometry":{"kind":"cubic-path","closed":false,"coordinateSpace":"document-world","handleSpace":"relative","segments":[p(x, 0.), p(x + 40., 0.)]},
        "fill":null,"vector":{"stroke":{"kind":"solid","r":0.0,"g":0.0,"b":0.0,"a":1.0},"hasRealStroke":true,"strokeWidth":4,"strokeCap":"round","strokeJoin":"round","opacity":1}});
    if let Some(review) = review {
        record["vectorExt"] = json!({ "review": review });
    }
    record
}

fn generated(with_ghost: bool) -> (ObjectDocument, Value) {
    let mut objects = vec![line("a", 0, 0., Some(json!({"ownerId": "u_ana"})))];
    if with_ghost {
        objects.push(line("g", 0, 100., Some(json!({"ownerId": "u_bo", "isRevisionGhost": true, "preRevisionOpacity": 1}))));
    }
    objects.push(line("a", 4, 60., None));
    let doc: ObjectDocument = serde_json::from_value(json!({"format":"nemo.native-object-document","formatVersion":1,"totalFrames":5,
        "layers":[{"layerUid":"L0","timing":{"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing","contextId":"scene-root",
            "keys":[{"frame":0},{"frame":4}],"samples":[]}}],"objects":objects}))
    .unwrap();
    let mut o = NativeObjectHistory::new("tween-ghost", doc).unwrap();
    let q: crate::request_receipts::OpacityRequest = serde_json::from_value(json!({"apiVersion":2,"requestId":"gen","instanceId":o.instance_id(),
        "documentId":o.document_id(),"expectedRevision":o.content_revision(),"operation":"command.document.object.tween.generate",
        "payload":{"command":"object.tween.generate","layerUid":"L0","options":{"resamplePoints":12,"step":1,"skipManual":true,"easing":[]}}}))
    .unwrap();
    let reply = serde_json::to_value(o.try_dispatch_object_command(&q).unwrap().unwrap()).unwrap();
    let head = o.acquire_snapshot(o.content_revision()).unwrap().document().clone();
    (head, reply)
}

fn on(doc: &ObjectDocument, frame: u32) -> Vec<Value> {
    doc.objects
        .iter()
        .filter(|r| r.target.frame_scope.frame == frame)
        .map(|r| serde_json::to_value(r).unwrap())
        .collect()
}

#[test]
fn a_review_ghost_is_neither_matched_nor_held_and_stays_on_its_keyframe() {
    let (plain, plain_reply) = generated(false);
    let (doc, reply) = generated(true);
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(plain_reply["ok"], true, "{plain_reply}");
    for frame in 1..4 {
        let got = on(&doc, frame);
        assert_eq!(got.len(), 1, "frame {frame}: only the matched stroke is generated: {got:?}");
        assert_eq!(got, on(&plain, frame), "frame {frame}: the in-between is the one generated without the ghost");
    }
    let key = on(&doc, 0);
    assert_eq!(key.len(), 2, "the ghost stays on its keyframe");
    assert!(key.iter().any(|r| r["vectorExt"]["review"]["isRevisionGhost"] == true));
    assert!(
        on(&doc, 2)[0].get("vectorExt").is_none(),
        "a generated in-between carries no review tags (baseline _carryTweenStyle)"
    );
}
