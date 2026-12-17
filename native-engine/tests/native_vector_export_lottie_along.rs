//! #2372: the Lottie writer's stroke gradient along the path against the REAL baseline: `BASELINE` is the output of
//! `lottieGradientAlongPathShapes` (src/js/export.js @1065e9d8, with motion.js `buildTrimPolyline` as `SMMotion`'s polyline) run in
//! Node over the stroke dictionary this document's record maps from (three anchors, a curved first span, width 6, round cap,
//! opacity 0.8, `{from: '#f00', to: '#0000ff80'}`). The layer around it is `lottiePathLayer`'s gradient branch.
use crate::export_job::native_vector_export::native_vector_export_lottie::{build_lottie, LottieSpec};
use crate::history::NativeObjectHistory;
use crate::object_codec::decode_storage_project;
use crate::object_document::FrameScopeKind;
use crate::object_frame_packet::{prepare_object_frame, ObjectFrameSelector};
use crate::object_render_scene::{prepare_object_paint_plan, prepare_object_render_scene};
use serde_json::{json, Value};

const BASELINE: &str = concat!(
    r#"[{"ty":"gr","it":[{"ty":"sh","ks":{"a":0,"k":{"i":[[0,0],[0,0]],"o":[[0,0],[0,0]],"v":[[10,20],[46.39265425316"#,
    r#"111,7.572315606686369]],"c":false}}},{"ty":"st","c":{"a":0,"k":[0.9375,0,0.0625,1]},"o":{"a":0,"k":80},"w":{"a"#,
    r#"":0,"k":6},"lc":2,"lj":2},{"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r""#,
    r#":{"a":0,"k":0},"o":{"a":0,"k":100}}]},{"ty":"gr","it":[{"ty":"sh","ks":{"a":0,"k":{"i":[[0,0],[0,0]],"o":[[0,0"#,
    r#"],[0,0]],"v":[[46.39265425316111,7.572315606686369],[85.03088260619012,11.586019498957427]],"c":false}}},{"ty""#,
    r#":"st","c":{"a":0,"k":[0.8125,0,0.1875,1]},"o":{"a":0,"k":80},"w":{"a":0,"k":6},"lc":2,"lj":2},{"ty":"tr","p":{"#,
    r#""a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"k":100}}]},{"ty"#,
    r#"":"gr","it":[{"ty":"sh","ks":{"a":0,"k":{"i":[[0,0],[0,0]],"o":[[0,0],[0,0]],"v":[[85.03088260619012,11.586019"#,
    r#"498957427],[121.76251578901991,24.533883776074827]],"c":false}}},{"ty":"st","c":{"a":0,"k":[0.6875,0,0.3125,1]"#,
    r#"},"o":{"a":0,"k":80},"w":{"a":0,"k":6},"lc":2,"lj":2},{"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},""#,
    r#"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"k":100}}]},{"ty":"gr","it":[{"ty":"sh","ks":{"a":0,"k":"#,
    r#"{"i":[[0,0],[0,0]],"o":[[0,0],[0,0]],"v":[[121.76251578901991,24.533883776074827],[154.57837982883933,44.99459"#,
    r#"617691565]],"c":false}}},{"ty":"st","c":{"a":0,"k":[0.5625,0,0.4375,1]},"o":{"a":0,"k":80},"w":{"a":0,"k":6},""#,
    r#"lc":2,"lj":2},{"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":"#,
    r#"0},"o":{"a":0,"k":100}}]},{"ty":"gr","it":[{"ty":"sh","ks":{"a":0,"k":{"i":[[0,0],[0,0]],"o":[[0,0],[0,0]],"v""#,
    r#":[[154.57837982883933,44.99459617691565],[180.9337848716295,73.74594713268675]],"c":false}}},{"ty":"st","c":{""#,
    r#"a":0,"k":[0.4375,0,0.5625,1]},"o":{"a":0,"k":80},"w":{"a":0,"k":6},"lc":2,"lj":2},{"ty":"tr","p":{"a":0,"k":[0"#,
    r#",0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"k":100}}]},{"ty":"gr","it":"#,
    r#"[{"ty":"sh","ks":{"a":0,"k":{"i":[[0,0],[0,0]],"o":[[0,0],[0,0]],"v":[[180.9337848716295,73.74594713268675],[2"#,
    r#"07.2891899144197,102.49729808845784]],"c":false}}},{"ty":"st","c":{"a":0,"k":[0.3125,0,0.6875,1]},"o":{"a":0,""#,
    r#"k":80},"w":{"a":0,"k":6},"lc":2,"lj":2},{"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":"#,
    r#"[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"k":100}}]},{"ty":"gr","it":[{"ty":"sh","ks":{"a":0,"k":{"i":[[0,0],[0"#,
    r#",0]],"o":[[0,0],[0,0]],"v":[[207.2891899144197,102.49729808845784],[233.64459495720985,131.24864904422893]],"c"#,
    r#"":false}}},{"ty":"st","c":{"a":0,"k":[0.1875,0,0.8125,1]},"o":{"a":0,"k":80},"w":{"a":0,"k":6},"lc":2,"lj":2},"#,
    r#"{"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"#,
    r#""k":100}}]},{"ty":"gr","it":[{"ty":"sh","ks":{"a":0,"k":{"i":[[0,0],[0,0]],"o":[[0,0],[0,0]],"v":[[233.6445949"#,
    r#"5720985,131.24864904422893],[260,160]],"c":false}}},{"ty":"st","c":{"a":0,"k":[0.0625,0,0.9375,1]},"o":{"a":0,"#,
    r#""k":80},"w":{"a":0,"k":6},"lc":2,"lj":2},{"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k""#,
    r#":[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"k":100}}]}]"#,
);

fn seg(x: f64, y: f64, ix: f64, iy: f64, ox: f64, oy: f64) -> Value {
    json!({"point":{"x":x,"y":y},"handleIn":{"x":ix,"y":iy},"handleOut":{"x":ox,"y":oy}})
}
fn record(frame: u32, segments: Vec<Value>, real_stroke: bool, along: bool) -> Value {
    let mut r = json!({"schemaVersion":1,"family":"editable-vector-path",
        "target":{"contextId":"scene-root","frameScope":{"kind":"authored","frame":frame},"layerUid":"L0","strokeId":format!("s{frame}")},
        "geometry":{"kind":"cubic-path","closed":false,"coordinateSpace":"document-world","handleSpace":"relative","segments":segments},
        "fill":null,
        "vector":{"stroke":if real_stroke { json!({"kind":"solid","r":0.0,"g":0.0,"b":0.0,"a":1.0}) } else { Value::Null },
            "hasRealStroke":real_stroke,"strokeWidth":6.0,"strokeCap":"round","strokeJoin":"miter","miterLimit":10.0,"dashOffset":0.0,"opacity":0.8}});
    if along {
        r["vectorExt"] = json!({"strokeGradientAlongPath":{"from":"#f00","to":"#0000ff80"}});
    }
    r
}
fn curve() -> Vec<Value> {
    vec![seg(10.0, 20.0, 0.0, 0.0, 40.0, -30.0), seg(150.0, 40.0, -30.0, -20.0, 0.0, 0.0), seg(260.0, 160.0, 0.0, 0.0, 0.0, 0.0)]
}
/// The Lottie layers of a two-frame document whose frames hold `first` and `second` on one layer.
fn export(first: Value, second: Value) -> Vec<Value> {
    let scopes = (0..2u32)
        .map(|frame| json!({"frameScope":{"kind":"authored","frame":frame},
            "elements":[{"layerUid":"L0","strokeId":format!("s{frame}"),"naturalPosition":0,"order":{}}]}))
        .collect::<Vec<_>>();
    let doc = json!({"format":"nemo.native-object-document","formatVersion":2,"totalFrames":2,
        "layers":[{"layerUid":"L0","name":"Ink","blendMode":"normal"}],"objects":[first, second],
        "compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,
            "migration":"explicit-plan-required","referencePolicy":"unresolved","contexts":[{"contextId":"scene-root",
            "layers":[{"layerUid":"L0","naturalPosition":0,"order":{}}],
            "scopes":scopes}]}});
    let history = NativeObjectHistory::new("lottie", decode_storage_project(&serde_json::to_vec(&doc).unwrap()).unwrap()).unwrap();
    let snapshot = history.acquire_snapshot(history.content_revision()).unwrap();
    let plans = (0..=1)
        .map(|frame| {
            let pins = ObjectFrameSelector {
                instance_id: snapshot.instance_id(),
                document_id: snapshot.document_id(),
                content_revision: snapshot.content_revision(),
                document_snapshot_id: snapshot.snapshot_id(),
                context_id: "scene-root",
                scope_kind: FrameScopeKind::Authored,
                frame,
            };
            let packet = prepare_object_frame(&snapshot, &pins).unwrap();
            let scene = prepare_object_render_scene(&packet, &pins).unwrap();
            prepare_object_paint_plan(&scene, &pins).unwrap()
        })
        .collect::<Vec<_>>();
    let spec = LottieSpec { start: 0, end: 1, fps: 24.into(), width: 320, height: 240, background: "#ffffff".into(), include_shadow_guides: false };
    build_lottie(&plans, &spec).unwrap()["layers"].as_array().unwrap().clone()
}
/// Structural equality with numbers equal to 1e-9 (the drawn path's samples and the baseline's differ in the last place).
fn same(actual: &Value, expected: &Value, at: &str) {
    match (actual, expected) {
        (Value::Number(a), Value::Number(e)) => {
            let (a, e) = (a.as_f64().unwrap(), e.as_f64().unwrap());
            assert!((a - e).abs() <= 1e-9 * (1.0 + e.abs()), "{at}: {a} != {e}");
        }
        (Value::Array(a), Value::Array(e)) => {
            assert_eq!(a.len(), e.len(), "{at}");
            a.iter().zip(e).enumerate().for_each(|(k, (a, e))| same(a, e, &format!("{at}[{k}]")));
        }
        (Value::Object(a), Value::Object(e)) => {
            let keys = |m: &serde_json::Map<String, Value>| m.keys().cloned().collect::<Vec<_>>();
            assert_eq!(keys(a), keys(e), "{at}");
            a.iter().for_each(|(k, v)| same(v, &e[k], &format!("{at}.{k}")));
        }
        _ => assert_eq!(actual, expected, "{at}"),
    }
}

#[test]
fn a_gradient_stroke_is_the_baseline_piece_layer_of_the_runs_first_frame() {
    // The second frame moves the stroke: the layer is still the first frame's pieces, static over the whole run (the baseline's v1 limit).
    let moved = vec![seg(0.0, 0.0, 0.0, 0.0, 0.0, 0.0), seg(300.0, 0.0, 0.0, 0.0, 0.0, 0.0)];
    let layers = export(record(0, curve(), true, true), record(1, moved, true, true));
    assert_eq!(layers.len(), 2, "the stroke layer and the background");
    let baseline: Value = serde_json::from_str(BASELINE).unwrap();
    assert_eq!(baseline.as_array().unwrap().len(), 8);
    let expected = json!({"ddd":0,"ty":4,"nm":"Ink / shape0","sr":1,
        "ks":{"o":{"a":0,"k":100},"r":{"a":0,"k":0},"p":{"a":0,"k":[0,0,0]},"a":{"a":0,"k":[0,0,0]},"s":{"a":0,"k":[100,100,100]}},
        "ao":0,"shapes":baseline,"ip":0,"op":2,"st":0,"bm":0,"ind":2});
    same(&layers[0], &expected, "layer");
}

#[test]
fn without_the_member_or_a_real_stroke_the_ordinary_layer_is_written() {
    let plain = export(record(0, curve(), true, false), record(1, curve(), true, false));
    let unstroked = export(record(0, curve(), false, true), record(1, curve(), false, true));
    for (layers, name) in [(plain, "plain"), (unstroked, "no real stroke")] {
        let shapes = layers[0]["shapes"].as_array().unwrap();
        assert_eq!(shapes.len(), 1, "{name}: one group");
        assert_eq!(shapes[0]["it"][0]["ty"], "sh", "{name}: the keyed path");
        assert_eq!(shapes[0]["it"][0]["ks"]["a"], 1, "{name}: keyed per frame");
    }
}

#[test]
fn a_path_without_length_has_no_pieces_and_keeps_the_ordinary_layer() {
    // The scene refuses a drawn path without extent before the writer sees it; the writer's own rule is the baseline's `totalL <= 0`.
    let mut path = kurbo::BezPath::new();
    path.move_to((40.0, 40.0));
    path.line_to((40.0, 40.0));
    assert_eq!(super::groups(&path, [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], 6.0, 2, 0.8), Ok(None));
    let mut line = kurbo::BezPath::new();
    line.move_to((0.0, 0.0));
    line.line_to((400.0, 0.0));
    let groups = super::groups(&line, [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], 0.0, 1, 1.0).unwrap().unwrap();
    assert_eq!(groups.len(), 10, "round(400 / 40)");
    assert_eq!(groups[0]["it"][1]["w"]["k"], 2, "strokeWidth || 2");
    assert_eq!(groups[0]["it"][1]["lc"], 1);
}
