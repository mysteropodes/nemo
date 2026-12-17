//! The project camera edit through the actual public envelope: one revision and one history entry per applied edit, an
//! exact replay, a no-op receipt, typed refusals, undo/redo, and the camera read / After Effects script of the result.
use crate::history::NativeObjectHistory;
use crate::request_receipts::OpacityRequest;
use crate::revision::ObjectSnapshot;
use serde_json::{json, Value};

const EDIT: &str = "command.document.object.project.camera.edit";
const READ: &str = "query.document.object.project.camera.read";

fn owner() -> NativeObjectHistory {
    let wire = json!({"format":"nemo.native-project-document","formatVersion":1,
        "project":{"canvasW":320,"canvasH":180,"fps":24},"viewportReference":null,"assets":[],
        "drawing":{"format":"nemo.native-object-document","formatVersion":1,
            "totalFrames":40,"layers":[{"layerUid":"L"}],"objects":[]}});
    NativeObjectHistory::from_project_file("public-camera-edit", wire.to_string().as_bytes()).unwrap()
}
fn pin(o: &NativeObjectHistory) -> ObjectSnapshot {
    o.acquire_snapshot(o.content_revision()).unwrap()
}
fn command(o: &NativeObjectHistory, id: &str, action: Value) -> OpacityRequest {
    serde_json::from_value(json!({"apiVersion":2,"requestId":id,"instanceId":o.instance_id(),"documentId":o.document_id(),
        "expectedRevision":o.content_revision(),"operation":EDIT,
        "payload":{"command":"object.project.camera.edit","action":action}})).unwrap()
}
fn dispatch(o: &mut NativeObjectHistory, q: OpacityRequest) -> Value {
    serde_json::to_value(o.dispatch_object_command(&q).unwrap().expect("registered camera command")).unwrap()
}
fn read(p: &ObjectSnapshot, selector: Value) -> Value {
    let q: OpacityRequest = serde_json::from_value(json!({"apiVersion":2,"requestId":"read","instanceId":p.instance_id(),
        "documentId":p.document_id(),"operation":READ,"payload":{"atRevision":p.content_revision(),
        "documentSnapshotId":p.snapshot_id(),"contextId":"scene-root","selector":selector}})).unwrap();
    serde_json::to_value(p.dispatch(q).unwrap()).unwrap()["result"]["result"].clone()
}

#[test]
fn the_camera_button_creates_the_layer_that_the_script_then_exports() {
    let mut o = owner();
    let script = json!({"kind":"aeScriptPage","cursor":0});
    assert_eq!(read(&pin(&o), script.clone())["kind"], "aeCameraScriptRefused");
    let q = command(&o, "camera-1", json!({"kind":"ensureCameraLayer"}));
    let applied = dispatch(&mut o, q.clone());
    assert_eq!(applied["ok"], true);
    assert_eq!(applied["contentRevision"], 1);
    assert_eq!(applied["result"], json!({"applied":true,"historyEntriesAdded":1}));
    assert_eq!(dispatch(&mut o, q), applied, "an exact replay answers the same receipt");
    assert_eq!(o.history_depths(), (1, 0));
    let current = pin(&o);
    assert_eq!(read(&current, json!({"kind":"settings"})), json!({"keysPresent":true,"keyCount":1,"layerOn":true}));
    let page = read(&current, script.clone());
    assert_eq!((page["kind"].clone(), page["keyCount"].clone()), (json!("aeCameraScriptPage"), json!(1)));
    // The button again: nothing changes, no history entry.
    let q = command(&o, "camera-2", json!({"kind":"ensureCameraLayer"}));
    let again = dispatch(&mut o, q);
    assert_eq!((again["contentRevision"].clone(), again["result"].clone()), (json!(1), json!({"applied":false,"historyEntriesAdded":0})));
    // Add a key, then undo it and the layer: back to no camera.
    let q = command(&o, "camera-3", json!({"kind":"toggleKey","frame":12}));
    let added = dispatch(&mut o, q);
    assert_eq!(added["contentRevision"], 2);
    assert_eq!(read(&pin(&o), json!({"kind":"settings"}))["keyCount"], 2);
    o.undo(o.content_revision()).unwrap();
    o.undo(o.content_revision()).unwrap();
    assert_eq!(read(&pin(&o), script)["kind"], "aeCameraScriptRefused");
    assert_eq!(o.history_depths(), (0, 2));
}

#[test]
fn refusals_are_typed_and_publish_nothing() {
    let mut o = owner();
    for (at, (action, code)) in [
        (json!({"kind":"removeCameraKey","frame":3}), "not_found"),
        (json!({"kind":"toggleKey","frame":40}), "invalid_request"),
        (json!({"kind":"setCameraKey","frame":0,"x":1}), "invalid_request"),
    ]
    .into_iter()
    .enumerate()
    {
        let q = command(&o, &format!("refuse-{at}"), action.clone());
        let refused = dispatch(&mut o, q);
        assert_eq!((refused["ok"].clone(), refused["error"]["code"].clone()), (json!(false), json!(code)), "{action}");
        assert_eq!(o.content_revision(), 0);
        assert_eq!(o.history_depths(), (0, 0));
    }
}
