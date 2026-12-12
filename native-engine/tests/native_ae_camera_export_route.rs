//! #2357 G44: the camera read's aeScriptPage selector through the real public envelope. Every page fits the 4096-byte
//! response, the pages chain by UTF-8 byte cursor, and the reassembled text is byte-identical to the baseline oracle.
use crate::history::NativeObjectHistory;
use crate::request_receipts::OpacityRequest;
use crate::revision::ObjectSnapshot;
use serde_json::{json, Value};

const READ: &str = "query.document.object.project.camera.read";
const ORACLE: &str = include_str!("fixtures/native-ae-camera-export/oracle.json");
const NO_ACTIVE_CAMERA: &str = "Aucun calque caméra actif — rien à exporter.";

fn owner(project: Value) -> NativeObjectHistory {
    let wire = json!({
        "format":"nemo.native-project-document","formatVersion":1,
        "project":project,"viewportReference":null,"assets":[],
        "drawing":{"format":"nemo.native-object-document","formatVersion":1,
            "totalFrames":40,"layers":[{"layerUid":"L"}],"objects":[]}
    });
    NativeObjectHistory::from_project_file("ae-camera-read", wire.to_string().as_bytes()).unwrap()
}
fn camera(extra: Value) -> NativeObjectHistory {
    let mut project = json!({"canvasW":320,"canvasH":180,"fps":24});
    project
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    owner(project)
}
fn pin(o: &NativeObjectHistory) -> ObjectSnapshot {
    o.acquire_snapshot(o.content_revision()).unwrap()
}
fn request(p: &ObjectSnapshot, selector: Value) -> OpacityRequest {
    serde_json::from_value(json!({
        "apiVersion":2,"requestId":"ae-camera-read","instanceId":p.instance_id(),
        "documentId":p.document_id(),"operation":READ,
        "payload":{"atRevision":p.content_revision(),"documentSnapshotId":p.snapshot_id(),
            "contextId":"scene-root","selector":selector}
    }))
    .unwrap()
}
fn query(p: &ObjectSnapshot, selector: Value) -> Value {
    let response = p.dispatch(request(p, selector)).unwrap();
    assert!(serde_json::to_vec(&response).unwrap().len() <= 4096);
    serde_json::to_value(response).unwrap()
}
fn code(p: &ObjectSnapshot, q: OpacityRequest) -> Value {
    let v = serde_json::to_value(p.dispatch(q).unwrap()).unwrap();
    assert_eq!(v["ok"], false, "{v}");
    v["error"]["code"].clone()
}
/// Reads every page and returns (script, keyCount, pages).
fn script(p: &ObjectSnapshot) -> (String, u64, usize) {
    let (mut text, mut cursor, mut pages, mut keys) = (String::new(), 0u64, 0, None);
    loop {
        let page = query(p, json!({"kind":"aeScriptPage","cursor":cursor}));
        assert_eq!(page["ok"], true, "{page}");
        let body = &page["result"]["result"];
        assert_eq!(body["kind"], "aeCameraScriptPage");
        assert_eq!(body["cursor"], cursor);
        let chunk = body["text"].as_str().unwrap();
        assert!(!chunk.is_empty());
        assert_eq!(text.len() as u64, cursor);
        text.push_str(chunk);
        pages += 1;
        let count = body["keyCount"].as_u64().unwrap();
        assert_eq!(*keys.get_or_insert(count), count);
        match body["nextCursor"].as_u64() {
            Some(next) => {
                assert_eq!(next, text.len() as u64);
                cursor = next;
            }
            None => {
                assert!(body["nextCursor"].is_null());
                assert_eq!(body["byteLength"].as_u64(), Some(text.len() as u64));
                return (text, count, pages);
            }
        }
    }
}

#[test]
fn reassembled_pages_are_byte_identical_to_the_baseline_oracle() {
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    let cases = oracle["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 14);
    let mut paged = 0;
    for case in cases {
        let id = case["id"].as_str().unwrap();
        let o = owner(
            json!({"canvasW":case["canvasW"],"canvasH":180,"fps":case["fps"],
            "cameraKeys":case["keys"],"cameraLayerOn":case["layerOn"]}),
        );
        let p = pin(&o);
        let expected = &case["expected"];
        if expected["ok"] == true {
            let (text, count, pages) = script(&p);
            assert_eq!(text, expected["script"].as_str().unwrap(), "{id}");
            assert_eq!(count, expected["keyCount"].as_u64().unwrap(), "{id}");
            if pages > 1 {
                paged += 1;
            }
        } else {
            assert_eq!(expected["error"], NO_ACTIVE_CAMERA, "{id}");
            let body = &query(&p, json!({"kind":"aeScriptPage","cursor":0}))["result"]["result"];
            assert_eq!(
                body,
                &json!({"kind":"aeCameraScriptRefused","reason":"noActiveCamera"}),
                "{id}"
            );
        }
    }
    assert!(paged >= 1, "the many-keys script spans more than one page");
}

#[test]
fn a_long_camera_pages_to_the_kernel_output_and_nothing_mutates() {
    let keys: Vec<Value> = (0..300)
        .map(|i| json!({"frame":i,"x":960.125+i as f64,"y":-540.5,"w":1920,"rot":(i as f64)/7.0}))
        .collect();
    let o = camera(json!({"cameraKeys":keys,"cameraLayerOn":true}));
    let before = o.content_revision();
    let p = pin(&o);
    let kernel = crate::export_job::native_vector_export::native_ae_camera_export::build_ae_camera_script_for(&p).unwrap();
    let (text, count, pages) = script(&p);
    assert_eq!(text, kernel.script);
    assert_eq!(count, 300);
    assert!(pages > 5);
    assert_eq!(o.content_revision(), before);
}

#[test]
fn a_project_without_camera_state_refuses_like_the_baseline() {
    let p = pin(&camera(json!({})));
    let body = &query(&p, json!({"kind":"aeScriptPage","cursor":0}))["result"]["result"];
    assert_eq!(
        body,
        &json!({"kind":"aeCameraScriptRefused","reason":"noActiveCamera"})
    );
    assert_eq!(
        code(&p, request(&p, json!({"kind":"aeScriptPage","cursor":1}))),
        "invalid_request"
    );
}

#[test]
fn bad_cursors_stale_pins_and_other_contexts_are_typed_refusals() {
    let o = camera(json!({"cameraKeys":[{"frame":0,"x":1,"y":2,"w":3}],"cameraLayerOn":true}));
    let p = pin(&o);
    let (text, _, _) = script(&p);
    let inside = text.find('—').unwrap() as u64 + 1; // inside a three-byte character
    for selector in [
        json!({"kind":"aeScriptPage","cursor":inside}),
        json!({"kind":"aeScriptPage","cursor":text.len()}),
        json!({"kind":"aeScriptPage","cursor":-1}),
        json!({"kind":"aeScriptPage","cursor":0,"limit":1}),
        json!({"kind":"aeScriptPage"}),
    ] {
        assert_eq!(
            code(&p, request(&p, selector.clone())),
            "invalid_request",
            "{selector}"
        );
    }
    let mut stale = request(&p, json!({"kind":"aeScriptPage","cursor":0}));
    stale.payload["atRevision"] = json!(o.content_revision() + 1);
    assert_eq!(code(&p, stale), "stale_revision");
    let mut ctx = request(&p, json!({"kind":"aeScriptPage","cursor":0}));
    ctx.payload["contextId"] = json!("native-component:1:0");
    assert_eq!(code(&p, ctx), "not_found");
}

/// A project whose scene camera differs from the one component `sym_a` stores (`component` extends that record).
fn with_component(component: Value, layer_on: bool) -> NativeObjectHistory {
    let mut record = json!({"symbolId":"sym_a","totalFrames":12,"layers":[{"layerUid":"ai"}],"objects":[]});
    record
        .as_object_mut()
        .unwrap()
        .extend(component.as_object().unwrap().clone());
    let components = json!({"format":"nemo.native-component-set","formatVersion":1,
        "components":[record],"instances":[]});
    let wire = json!({
        "format":"nemo.native-project-document","formatVersion":1,
        "project":{"canvasW":320,"canvasH":180,"fps":24,"cameraLayerOn":layer_on,
            "cameraKeys":[{"frame":0,"x":1,"y":2,"w":3},{"frame":3,"x":4,"y":5,"w":6},{"frame":9,"x":7,"y":8,"w":9}]},
        "viewportReference":null,"assets":[],
        "drawing":{"format":"nemo.native-object-document","formatVersion":2,
            "totalFrames":40,"layers":[{"layerUid":"L"}],"objects":[],
            "compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,
                "documentFormatVersion":2,"migration":"explicit-plan-required",
                "referencePolicy":"unresolved","contexts":[{"contextId":"scene-root",
                "layers":[{"layerUid":"L","naturalPosition":0,"order":{}}],
                "scopes":[{"frameScope":{"kind":"authored","frame":0},"elements":[]}]}]},
            "componentTables":{"components":components}}
    });
    NativeObjectHistory::from_project_file("ae-camera-read", wire.to_string().as_bytes()).unwrap()
}
fn in_context(p: &ObjectSnapshot, context: &str, selector: Value) -> OpacityRequest {
    let mut q = request(p, selector);
    q.payload["contextId"] = json!(context);
    q
}
/// Every page of the entered component's script, each answered for that context.
fn component_script(p: &ObjectSnapshot) -> (String, u64) {
    let (mut text, mut cursor) = (String::new(), 0u64);
    loop {
        let q = in_context(p, "sym_a", json!({"kind":"aeScriptPage","cursor":cursor}));
        let v = serde_json::to_value(p.dispatch(q).unwrap()).unwrap();
        assert!(serde_json::to_vec(&v).unwrap().len() <= 4096);
        assert_eq!(v["ok"], true, "{v}");
        assert_eq!(v["result"]["contextId"], "sym_a");
        let body = &v["result"]["result"];
        assert_eq!(body["kind"], "aeCameraScriptPage", "{body}");
        text.push_str(body["text"].as_str().unwrap());
        match body["nextCursor"].as_u64() {
            Some(next) => cursor = next,
            None => return (text, body["keyCount"].as_u64().unwrap()),
        }
    }
}
const COMPONENT_KEYS: &str =
    r#"[{"frame":6,"x":10.5,"y":-4,"w":640,"rot":15},{"frame":0,"x":160,"y":90,"w":320}]"#;

#[test]
fn an_entered_component_exports_its_own_camera_like_the_baseline() {
    let keys: Value = serde_json::from_str(COMPONENT_KEYS).unwrap();
    let o = with_component(json!({"fps":12,"cameraKeys":keys}), true);
    let before = o.content_revision();
    let p = pin(&o);
    let (text, count) = component_script(&p);
    // Lines of the baseline writer run after `enterSymbol` (state.cameraKeys = sym.cameraKeys, state.fps = sym.fps):
    // the component's two keys sorted by frame, times at the component's 12 fps, Zoom at the project canvas width.
    assert_eq!(count, 2);
    assert!(text.contains("property(\"Zoom\").setValue(320);"), "{text}");
    assert!(text.contains("    var times = [0,0.5];\n"), "{text}");
    assert!(text.contains("poi.setValuesAtTimes(times, [[160,90,0],[10.5,-4,0]]);"));
    assert!(text.contains("pos.setValuesAtTimes(times, [[160,90,-320],[10.5,-4,-640]]);"));
    assert!(text.contains("rotZ.setValuesAtTimes(times, [0,15]);"));
    let parsed: Vec<crate::export_job::native_vector_export::native_ae_camera_export::AeCameraKey> =
        serde_json::from_str(COMPONENT_KEYS).unwrap();
    let kernel = crate::export_job::native_vector_export::native_ae_camera_export::build_ae_camera_script(
        Some(&parsed), Some(true), 12.0, 320,
    )
    .unwrap();
    assert_eq!(text, kernel.script);
    // The scene keeps its own three-key camera.
    let (scene, scene_count, _) = script(&p);
    assert_eq!(scene_count, 3);
    assert_ne!(scene, text);
    assert_eq!(o.content_revision(), before);
}

#[test]
fn a_component_without_fps_uses_the_project_fps() {
    let keys: Value = serde_json::from_str(COMPONENT_KEYS).unwrap();
    let p = pin(&with_component(json!({"cameraKeys":keys}), true));
    let (text, count) = component_script(&p);
    assert_eq!(count, 2);
    assert!(text.contains("    var times = [0,0.25];\n"), "{text}");
}

#[test]
fn a_component_camera_keeps_the_baseline_refusals_and_typed_errors() {
    let keys: Value = serde_json::from_str(COMPONENT_KEYS).unwrap();
    let refused = json!({"kind":"aeCameraScriptRefused","reason":"noActiveCamera"});
    for o in [
        with_component(json!({"fps":12}), true),                    // never stored a camera
        with_component(json!({"cameraKeys":[]}), true),             // cleared camera
        with_component(json!({"cameraKeys":keys.clone()}), false),  // project camera layer off
    ] {
        let p = pin(&o);
        let q = in_context(&p, "sym_a", json!({"kind":"aeScriptPage","cursor":0}));
        let v = serde_json::to_value(p.dispatch(q).unwrap()).unwrap();
        assert_eq!(v["result"]["contextId"], "sym_a", "{v}");
        assert_eq!(v["result"]["result"], refused, "{v}");
        let next = in_context(&p, "sym_a", json!({"kind":"aeScriptPage","cursor":1}));
        assert_eq!(code(&p, next), "invalid_request");
    }
    let p = pin(&with_component(json!({"cameraKeys":keys}), true));
    let unknown = in_context(&p, "sym_missing", json!({"kind":"aeScriptPage","cursor":0}));
    assert_eq!(code(&p, unknown), "not_found");
    use crate::export_job::native_vector_export::native_ae_camera_export as kernel;
    assert_eq!(
        kernel::build_ae_camera_script_in(&p, Some("sym_missing")),
        Err(kernel::AeCameraExportError::UnknownComponent)
    );
    // Settings and key pages stay the scene camera's: a component context is unavailable there.
    for selector in [json!({"kind":"settings"}), json!({"kind":"keyPage","cursor":0,"limit":4})] {
        assert_eq!(code(&p, in_context(&p, "sym_a", selector)), "unavailable");
    }
}
