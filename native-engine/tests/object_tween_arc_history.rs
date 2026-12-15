//! #2358 motion arcs through the tween history: the arc command and the arc read (a child of object_tween_history.rs).
use super::tests::{assert_frames, bytes, dispatch, document, fixture_cases, head, numeric, request};
use super::*;
use crate::object_codec::decode_storage_project;
use crate::request_receipts::OpacityRequest;
use serde_json::{json, Value};

fn arc_run(o: &mut NativeObjectHistory, id: &str, op: &str, payload: Value) -> Value {
    let q = request(o, id, op, payload);
    dispatch(o, &q)
}

/// #2358 motion arcs: a straight tween, then the two handle drags of the baseline `arc` / `force-arc` cases as `tween.arc`
/// commands (setArcHandle then generateTweens(undefined, true)), give the oracle's frames and arcs, one undo entry per drag.
/// The arc read shows the generator's own pairing with the baseline anchors (bounds centres) and handles.
#[test]
fn motion_arc_drags_regenerate_like_the_baseline_with_one_undo_entry_each() {
    let cases = fixture_cases();
    for name in ["arc", "force-arc"] {
        let c = cases.iter().find(|c| c["input"]["name"] == name).unwrap();
        let input = &c["input"];
        let mut o = NativeObjectHistory::new("arc", document(&input["frames"], true)).unwrap();
        let (op, mut payload) = if name == "force-arc" {
            ("tween.reassign", json!({"command":"object.tween.reassign","layerUid":"L0","options":input["options"],"span":input["span"]}))
        } else {
            ("tween.generate", json!({"command":"object.tween.generate","layerUid":"L0","options":input["options"]}))
        };
        assert_eq!(arc_run(&mut o, "straight", op, payload.take())["ok"], true);
        let straight = bytes(&o);
        let arcs = input["motionArcs"].as_object().unwrap();
        let (key, arc) = arcs.iter().next().unwrap();
        let index: i32 = key.rsplit_once("5-").unwrap().1.parse().unwrap();
        // The read before any drag: the default handles a third of the way along, from the bounds centres.
        let snapshot = o.acquire_snapshot(o.content_revision()).unwrap();
        let (instance, document_id) = (o.instance_id().to_owned(), o.document_id().to_owned());
        let read = |snapshot: &crate::revision::ObjectSnapshot, extra: Value| {
            let mut view = json!({"atRevision":snapshot.content_revision(),"documentSnapshotId":snapshot.snapshot_id(),"contextId":"scene-root",
                "layerUid":"L0","frame":2,"strokeIds":["a"],"cursor":0});
            for (k, v) in extra.as_object().unwrap() {
                view[k] = v.clone();
            }
            let q: OpacityRequest = serde_json::from_value(json!({"apiVersion":2,"requestId":"arcs","instanceId":instance,
                "documentId":document_id,"operation":"query.document.object.tween.arcs","payload":view})).unwrap();
            serde_json::to_value(snapshot.dispatch_tween_arcs(q).unwrap()).unwrap()
        };
        let centre = |frame: usize| {
            let p = &input["frames"][frame]["strokes"][0]["segments"];
            let xs: Vec<f64> = p.as_array().unwrap().iter().map(|s| s["point"][0].as_f64().unwrap()).collect();
            let ys: Vec<f64> = p.as_array().unwrap().iter().map(|s| s["point"][1].as_f64().unwrap()).collect();
            let mid = |v: &[f64]| (v.iter().cloned().fold(f64::MAX, f64::min) + v.iter().cloned().fold(f64::MIN, f64::max)) / 2.;
            [mid(&xs), mid(&ys)]
        };
        let (a, b) = (centre(0), centre(5));
        let shown = read(&snapshot, json!({}));
        assert_eq!(shown["ok"], true, "{shown}");
        let r = &shown["result"];
        assert_eq!((r["from"].as_u64(), r["to"].as_u64(), r["total"].as_u64()), (Some(0), Some(5), Some(1)), "{name}: {r}");
        let item = &r["items"][0];
        assert_eq!(item["matchIndex"], index, "{name}");
        numeric(&item["a"], &json!(a), "a");
        numeric(&item["b"], &json!(b), "b");
        numeric(&item["out"], &json!([a[0] + (b[0] - a[0]) / 3., a[1] + (b[1] - a[1]) / 3.]), "default out");
        assert_eq!(read(&snapshot, json!({"strokeIds":["nobody"]}))["result"]["items"], json!([]));
        assert_eq!(read(&snapshot, json!({"atRevision":0}))["error"]["code"], "stale_revision");
        assert_eq!(read(&snapshot, json!({"bogus":1}))["error"]["code"], "invalid_request");
        // The two drags, each one command and one undo entry.
        for (i, which) in ["out", "in"].iter().enumerate() {
            let p = json!({"command":"object.tween.arc","layerUid":"L0","options":input["options"],
                "arc":{"from":0,"to":5,"matchIndex":index,"which":which,"offset":arc[*which]}});
            let reply = arc_run(&mut o, which, "tween.arc", p);
            assert_eq!(reply["ok"], true, "{name}: {reply}");
            assert_eq!(o.history_depths(), (i + 2, 0), "{name}");
        }
        assert_frames(&head(&o), &c["expected"], name);
        numeric(&serde_json::to_value(head(&o).motion_arcs).unwrap(), &input["motionArcs"], "motionArcs");
        let shown = read(&o.acquire_snapshot(o.content_revision()).unwrap(), json!({}));
        numeric(&shown["result"]["items"][0]["out"], &json!([a[0] + arc["out"][0].as_f64().unwrap(), a[1] + arc["out"][1].as_f64().unwrap()]), "dragged out");
        let arced = bytes(&o);
        for id in ["undo-in", "undo-out"] {
            assert_eq!(arc_run(&mut o, id, "undo", json!({"command":"object.undo"}))["ok"], true);
        }
        assert_eq!(bytes(&o), straight, "{name}: two undos remove both drags and their regeneration");
        for id in ["redo-out", "redo-in"] {
            assert_eq!(arc_run(&mut o, id, "redo", json!({"command":"object.redo"}))["ok"], true);
        }
        assert_eq!(bytes(&o), arced);
        let reopened = NativeObjectHistory::new("reopened", decode_storage_project(&arced).unwrap()).unwrap();
        assert_eq!(bytes(&reopened), arced);
        // A clear (null) drops that side; an unknown span, a bad side and a component context are refused with nothing written.
        let refused = [
            json!({"from":0,"to":4,"matchIndex":index,"which":"out","offset":[1,1]}),
            json!({"from":0,"to":5,"matchIndex":index,"which":"both","offset":[1,1]}),
            json!({"from":0,"to":5,"matchIndex":index,"which":"out"}),
        ];
        for (i, arc) in refused.into_iter().enumerate() {
            let p = json!({"command":"object.tween.arc","layerUid":"L0","arc":arc});
            let reply = arc_run(&mut o, &format!("refused-{i}"), "tween.arc", p);
            assert_eq!(reply["ok"], false, "{name} refused-{i}: {reply}");
        }
        let p = json!({"command":"object.tween.arc","layerUid":"L0","contextId":"component:x","arc":{"from":0,"to":5,"matchIndex":index,"which":"out","offset":[1,1]}});
        assert_eq!(arc_run(&mut o, "component", "tween.arc", p)["ok"], false);
        assert_eq!(bytes(&o), arced);
        let p = json!({"command":"object.tween.arc","layerUid":"L0","options":input["options"],"arc":{"from":0,"to":5,"matchIndex":index,"which":"in","offset":null}});
        assert_eq!(arc_run(&mut o, "clear", "tween.arc", p)["ok"], true);
        let left = serde_json::to_value(head(&o).motion_arcs).unwrap();
        numeric(&left, &json!({key: {"out": arc["out"]}}), "cleared in");
    }
}
