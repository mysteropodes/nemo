//! The project camera writer against the actual native owner: each kind publishes once with one undo entry, a no-op
//! publishes nothing and keeps redo, a bad request publishes nothing, and undo/redo restore the exact stored bytes.
use crate::history::NativeObjectHistory;
use crate::request_receipts::DispatchErrorCode as Error;
use serde_json::{json, Value};

fn owner(extra: Value) -> NativeObjectHistory {
    let mut project = json!({"canvasW":320,"canvasH":180,"fps":24});
    project
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let wire = json!({"format":"nemo.native-project-document","formatVersion":1,
        "project":project,"viewportReference":null,"assets":[],
        "drawing":{"format":"nemo.native-object-document","formatVersion":1,
            "totalFrames":40,"layers":[{"layerUid":"L"}],"objects":[]}});
    NativeObjectHistory::from_project_file("camera-edit", wire.to_string().as_bytes()).unwrap()
}
fn saved(o: &NativeObjectHistory) -> Vec<u8> {
    let pin = o.acquire_snapshot(o.content_revision()).unwrap();
    o.serialize_project_file(o.content_revision(), pin.snapshot_id())
        .unwrap()
}
fn project(o: &NativeObjectHistory) -> Value {
    serde_json::from_slice::<Value>(&saved(o)).unwrap()["project"].clone()
}
fn edit(o: &mut NativeObjectHistory, action: Value) -> Result<u64, Error> {
    let bytes = json!({"command":"object.project.camera.edit","action":action}).to_string();
    let candidate = o.prepare_camera_delta_json(bytes.as_bytes())?;
    o.commit_project_settings(candidate)
}
/// One applied edit: one revision, one undo entry, redo cleared; undo gives back the bytes before, redo the bytes after.
fn applied_once(o: &mut NativeObjectHistory, action: Value) -> Value {
    let before = saved(o);
    let (revision, (undo, _)) = (o.content_revision(), o.history_depths());
    assert_eq!(edit(o, action.clone()), Ok(revision + 1), "{action}");
    assert_eq!(o.history_depths(), (undo + 1, 0), "{action}");
    let after = saved(o);
    o.undo(o.content_revision()).unwrap();
    assert_eq!(saved(o), before, "{action}");
    o.redo(o.content_revision()).unwrap();
    assert_eq!(saved(o), after, "{action}");
    let reopened = NativeObjectHistory::from_project_file("camera-reopen", &after).unwrap();
    assert_eq!(saved(&reopened), after, "{action}");
    project(o)
}
/// A no-op: no revision, no history entry, redo kept.
fn unchanged(o: &mut NativeObjectHistory, action: Value) {
    let before = saved(o);
    let (revision, depths) = (o.content_revision(), o.history_depths());
    assert_eq!(edit(o, action.clone()), Ok(revision), "{action}");
    assert_eq!((saved(o), o.history_depths()), (before, depths), "{action}");
}
fn refused(o: &mut NativeObjectHistory, action: Value, code: Error) {
    let before = saved(o);
    let depths = o.history_depths();
    assert_eq!(edit(o, action.clone()), Err(code), "{action}");
    assert_eq!((saved(o), o.history_depths()), (before, depths), "{action}");
}
const DEFAULT: [f64; 4] = [0.42, 0.0, 0.58, 1.0];
fn key(frame: f64, x: f64, y: f64, w: f64, rot: f64) -> Value {
    json!({"frame":frame,"x":x,"y":y,"w":w,"rot":rot,"hOut":[0.0,0.0],"hIn":[0.0,0.0],"ease":DEFAULT})
}

#[test]
fn ensure_camera_layer_turns_it_on_with_the_full_canvas_key_once() {
    let mut o = owner(json!({}));
    let p = applied_once(&mut o, json!({"kind":"ensureCameraLayer"}));
    assert_eq!(p["cameraLayerOn"], true);
    assert_eq!(p["cameraKeys"], json!([key(0.0, 160.0, 90.0, 320.0, 0.0)]));
    // The layer is on with a key: the button adds nothing more (the baseline toggle only switched the tool).
    edit(&mut o, json!({"kind":"toggleKey","frame":7})).unwrap();
    o.undo(o.content_revision()).unwrap();
    unchanged(&mut o, json!({"kind":"ensureCameraLayer"}));
    assert_eq!(o.history_depths(), (1, 1), "a no-op keeps redo");
}

#[test]
fn ensure_camera_layer_keeps_existing_keys_and_rekeys_an_on_layer_without_keys() {
    let stored = json!([{"frame":4,"x":1,"y":2,"w":30}]);
    let mut o = owner(json!({"cameraKeys":stored,"cameraLayerOn":false}));
    let p = applied_once(&mut o, json!({"kind":"ensureCameraLayer"}));
    assert_eq!((p["cameraLayerOn"].clone(), p["cameraKeys"].clone()), (json!(true), json!([{"frame":4.0,"x":1.0,"y":2.0,"w":30.0}])));
    // An on layer whose keys were all removed: the button keys frame 0 again (the native panel needs a key to show).
    let mut empty = owner(json!({"cameraKeys":[],"cameraLayerOn":true}));
    let p = applied_once(&mut empty, json!({"kind":"ensureCameraLayer"}));
    assert_eq!(p["cameraKeys"], json!([key(0.0, 160.0, 90.0, 320.0, 0.0)]));
    unchanged(&mut empty, json!({"kind":"ensureCameraLayer"}));
}

#[test]
fn toggle_key_keys_the_evaluated_camera_or_removes_the_key_on_that_frame() {
    let mut o = owner(json!({"cameraLayerOn":true,"cameraKeys":[
        {"frame":0,"x":0,"y":0,"w":100,"rot":0,"ease":[0.0,0.0,1.0,1.0]},
        {"frame":10,"x":100,"y":50,"w":200,"rot":10}]}));
    // Linear ease: halfway between the keys, sorted in between them.
    let p = applied_once(&mut o, json!({"kind":"toggleKey","frame":5}));
    let keys = p["cameraKeys"].as_array().unwrap();
    assert_eq!(keys.len(), 3);
    let near = |v: &Value, want: f64| (v.as_f64().unwrap() - want).abs() < 1e-9;
    assert_eq!(keys[1]["frame"], 5.0);
    for (member, want) in [("x", 50.0), ("y", 25.0), ("w", 150.0), ("rot", 5.0)] {
        assert!(near(&keys[1][member], want), "{member} = {}", keys[1][member]);
    }
    assert_eq!((keys[1]["ease"].clone(), keys[1]["hOut"].clone()), (json!(DEFAULT), json!([0.0, 0.0])));
    // Past the last key: the last key's frame (clamped), keyed at the end.
    let p = applied_once(&mut o, json!({"kind":"toggleKey","frame":20}));
    assert_eq!(p["cameraKeys"][3], key(20.0, 100.0, 50.0, 200.0, 10.0));
    let p = applied_once(&mut o, json!({"kind":"toggleKey","frame":5}));
    assert_eq!(p["cameraKeys"].as_array().unwrap().len(), 3);
    assert_eq!(p["cameraKeys"][1]["frame"], 10.0);
    // No key at all: the default frame; the flag is not touched (setKey never touches it).
    let mut bare = owner(json!({}));
    let p = applied_once(&mut bare, json!({"kind":"toggleKey","frame":3}));
    assert_eq!(p["cameraKeys"], json!([key(3.0, 160.0, 90.0, 320.0, 0.0)]));
    assert!(p.get("cameraLayerOn").is_none());
}

#[test]
fn set_camera_key_upserts_and_keeps_unnamed_members() {
    let mut o = owner(json!({"cameraLayerOn":true,"cameraKeys":[{"frame":8,"x":1,"y":2,"w":30}]}));
    let p = applied_once(&mut o, json!({"kind":"setCameraKey","frame":2,"x":5,"y":6,"w":70,"rot":-3}));
    assert_eq!(p["cameraKeys"][0], key(2.0, 5.0, 6.0, 70.0, -3.0));
    let p = applied_once(&mut o, json!({"kind":"setCameraKey","frame":8,"x":9}));
    assert_eq!(p["cameraKeys"][1], json!({"frame":8.0,"x":9.0,"y":2.0,"w":30.0}));
    unchanged(&mut o, json!({"kind":"setCameraKey","frame":8,"x":9}));
    // A new key needs its frame rectangle.
    refused(&mut o, json!({"kind":"setCameraKey","frame":3,"x":1,"y":1}), Error::InvalidRequest);
}

#[test]
fn remove_key_and_ease_need_a_key_on_the_frame() {
    let mut o = owner(json!({"cameraLayerOn":true,"cameraKeys":[{"frame":0,"x":0,"y":0,"w":10},{"frame":6,"x":0,"y":0,"w":10}]}));
    let p = applied_once(&mut o, json!({"kind":"setCameraEase","frame":0,"ease":[0.1,0.2,0.9,0.8]}));
    assert_eq!(p["cameraKeys"][0]["ease"], json!([0.1, 0.2, 0.9, 0.8]));
    unchanged(&mut o, json!({"kind":"setCameraEase","frame":0,"ease":[0.1,0.2,0.9,0.8]}));
    let p = applied_once(&mut o, json!({"kind":"removeCameraKey","frame":6}));
    assert_eq!(p["cameraKeys"].as_array().unwrap().len(), 1);
    refused(&mut o, json!({"kind":"removeCameraKey","frame":6}), Error::NotFound);
    refused(&mut o, json!({"kind":"setCameraEase","frame":6,"ease":DEFAULT}), Error::NotFound);
}

#[test]
fn delete_camera_layer_clears_keys_and_flag_once() {
    let mut o = owner(json!({"cameraLayerOn":true,"cameraKeys":[{"frame":0,"x":0,"y":0,"w":10}]}));
    let p = applied_once(&mut o, json!({"kind":"deleteCameraLayer"}));
    assert_eq!((p["cameraLayerOn"].clone(), p["cameraKeys"].clone()), (json!(false), json!([])));
    unchanged(&mut o, json!({"kind":"deleteCameraLayer"}));
    // Nothing stored: still nothing stored.
    let mut bare = owner(json!({}));
    unchanged(&mut bare, json!({"kind":"deleteCameraLayer"}));
    assert!(project(&bare).get("cameraKeys").is_none());
}

#[test]
fn malformed_out_of_range_or_unknown_requests_publish_nothing() {
    let mut o = owner(json!({"cameraLayerOn":true,"cameraKeys":[{"frame":0,"x":0,"y":0,"w":10}]}));
    for action in [
        json!([]),
        json!({"kind":"clearCamera"}),
        json!({"kind":"ensureCameraLayer","extra":1}),
        json!({"kind":"toggleKey","frame":40}),
        json!({"kind":"toggleKey","frame":1.5}),
        json!({"kind":"toggleKey","frame":-1}),
        json!({"kind":"toggleKey"}),
        json!({"kind":"setCameraKey","frame":0,"w":0}),
        json!({"kind":"setCameraKey","frame":0,"x":null}),
        json!({"kind":"setCameraKey","frame":0,"hOut":[1]}),
        json!({"kind":"setCameraKey","frame":0,"ease":[2,0,0.5,1]}),
        json!({"kind":"setCameraEase","frame":0,"ease":[0.5,0,1.5,1]}),
        json!({"kind":"removeCameraKey","frame":99}),
    ] {
        refused(&mut o, action, Error::InvalidRequest);
    }
    let bytes = br#"{"command":"object.project.composition.edit","action":{"kind":"ensureCameraLayer"}}"#;
    assert_eq!(o.prepare_camera_delta_json(bytes).unwrap_err(), Error::InvalidRequest);
    let duplicate = br#"{"command":"object.project.camera.edit","action":{"kind":"toggleKey","frame":1,"frame":2}}"#;
    assert_eq!(o.prepare_camera_delta_json(duplicate).unwrap_err(), Error::InvalidRequest);
    let long = format!(r#"{{"command":"object.project.camera.edit","action":{{"kind":"ensureCameraLayer"}},"pad":"{}"}}"#, "x".repeat(4096));
    assert_eq!(o.prepare_camera_delta_json(long.as_bytes()).unwrap_err(), Error::InvalidRequest);
}

#[test]
fn a_prepared_edit_cannot_publish_over_a_newer_revision() {
    let mut o = owner(json!({}));
    let bytes = json!({"command":"object.project.camera.edit","action":{"kind":"ensureCameraLayer"}}).to_string();
    let stale = o.prepare_camera_delta_json(bytes.as_bytes()).unwrap();
    edit(&mut o, json!({"kind":"toggleKey","frame":1})).unwrap();
    let before = saved(&o);
    assert_eq!(o.commit_project_settings(stale), Err(Error::StaleRevision));
    assert_eq!(saved(&o), before);
}
