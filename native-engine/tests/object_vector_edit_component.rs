//! #2256 component writes: the vector edit owner edits a DECLARED component context like the scene (baseline
//! `enterSymbol` swaps `state.layers` for the component's, app.js @1065e9d8): one revision and one undo entry per
//! edit, every instance of the component shows it, the scene root is untouched, and a context the document does not
//! declare (or no longer declares) is refused with nothing prepared.
use super::support::*;
use crate::history::NativeObjectHistory;
use crate::object_document::FrameScopeKind;
use crate::object_frame_packet::{prepare_object_exposure_frame, ObjectFrameSelector};
use crate::object_render_scene::{
    ordered_entries, prepare_object_paint_plan, prepare_object_render_scene, PaintEntry,
};
use serde_json::{json, Value};

const CTX: &str = "comp-a";

fn at(layer: &str, frame: u32, stroke: &str) -> Value {
    let mut t = target(layer, frame, stroke);
    t["contextId"] = json!(CTX);
    t
}
fn crec(frame: u32, stroke: &str) -> Value {
    let mut r = record_at("A", "inner", frame, stroke);
    r["target"] = at("inner", frame, stroke);
    r
}
fn timing(keys: &[u32]) -> Value {
    json!({"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing","contextId":"scene-root",
        "keys":keys.iter().map(|k| json!({"frame":k})).collect::<Vec<_>>(),"samples":[]})
}
fn layers(uids: &[&str]) -> Value {
    json!(uids.iter().enumerate().map(|(i, l)| json!({"layerUid":l,"naturalPosition":i,"order":{}})).collect::<Vec<_>>())
}
fn scope(frame: u32, ids: &[(&str, &str)]) -> Value {
    json!({"frameScope":{"kind":"authored","frame":frame},"elements":ids.iter().enumerate()
        .map(|(i, (l, s))| json!({"layerUid":l,"strokeId":s,"naturalPosition":i,"order":{}})).collect::<Vec<_>>()})
}
/// A scene layer `L1` with one record, two host layers placing component `comp-a` (8 frames, layer `inner`, a record at 0).
fn doc() -> Value {
    let mut d = json!({"format":"nemo.native-object-document","formatVersion":2,"totalFrames":24,
        "layers":[{"layerUid":"L1","timing":timing(&[0])},{"layerUid":"host-a","timing":timing(&[0])},{"layerUid":"host-b","timing":timing(&[0])}],
        "objects":[record_at("A", "L1", 0, "s-a")]});
    d["compositionOrder"] = json!({"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,
        "migration":"explicit-plan-required","referencePolicy":"unresolved","contexts":[
        {"contextId":"scene-root","layers":layers(&["L1","host-a","host-b"]),"scopes":[scope(0,&[("L1","s-a")])]},
        {"contextId":CTX,"layers":layers(&["inner"]),"scopes":[scope(0,&[("inner","c-a")])]}]});
    d["componentTables"] = json!({"components":{"format":"nemo.native-component-set","formatVersion":1,
        "components":[{"symbolId":CTX,"totalFrames":8,"layers":[{"layerUid":"inner","timing":timing(&[0])}],
            "objects":[crec(0, "c-a")]}],
        "instances":[
            {"contextId":"scene-root","layerUid":"host-a","symbolId":CTX,"symPlayMode":"loop"},
            {"contextId":"scene-root","layerUid":"host-b","symbolId":CTX,"symPlayMode":"loop"}]}});
    d
}
fn component(state: &Value) -> &Vec<Value> {
    state["componentTables"]["components"]["components"][0]["objects"].as_array().unwrap()
}
fn ids(state: &Value) -> Vec<String> {
    component(state).iter().map(|r| r["target"]["strokeId"].as_str().unwrap().to_string()).collect()
}
/// Paint entries the scene shows for the component at scene frame 0 (one per instance and drawn stroke).
fn painted(owner: &NativeObjectHistory, stroke: &str) -> usize {
    let s = owner.acquire_snapshot(owner.content_revision()).unwrap();
    let expected = ObjectFrameSelector {
        instance_id: s.instance_id(),
        document_id: s.document_id(),
        content_revision: s.content_revision(),
        document_snapshot_id: s.snapshot_id(),
        context_id: "scene-root",
        scope_kind: FrameScopeKind::Authored,
        frame: 0,
    };
    let packet = prepare_object_exposure_frame(&s, &expected).unwrap_or_else(|e| panic!("{e:?}"));
    let scene = prepare_object_render_scene(&packet, &expected).unwrap();
    let plan = prepare_object_paint_plan(&scene, &expected).unwrap();
    ordered_entries(&plan)
        .filter(|e| matches!(e, PaintEntry::Component(c) if c.target.context_id() == CTX && c.target.stroke_id() == stroke))
        .count()
}
fn undo(owner: &mut NativeObjectHistory) {
    owner.undo(owner.content_revision()).unwrap();
}
fn scene_part(state: &Value) -> Value {
    json!({"layers":state["layers"],"objects":state["objects"]})
}

#[test]
fn a_create_in_a_component_is_one_revision_one_undo_and_every_instance_shows_it() {
    let mut owner = owner_of(&doc());
    let (before, rev) = (state(&owner), owner.content_revision());
    assert_eq!((painted(&owner, "c-a"), ids(&before)), (2, vec!["c-a".to_string()]));
    let id = created_id(&send(&mut owner, "make", create(crec(0, ""))));
    let after = state(&owner);
    assert_eq!(owner.content_revision(), rev + 1);
    assert_eq!(owner.history_depths(), (1, 0), "one history entry");
    assert_eq!(ids(&after), vec!["c-a".to_string(), id.clone()]);
    assert_eq!(scene_part(&after), scene_part(&before), "the scene root is untouched");
    assert_eq!(painted(&owner, &id), 2, "both instances re-render with the new stroke");
    let kept = bytes(&owner);
    undo(&mut owner);
    assert_eq!(state(&owner), before, "undo restores exactly");
    assert_eq!(painted(&owner, &id), 0);
    owner.redo(owner.content_revision()).unwrap();
    assert_eq!(bytes(&owner), kept, "redo restores exactly");
}

#[test]
fn replace_and_delete_in_a_component_are_one_entry_each_and_undo_exactly() {
    let mut owner = owner_of(&doc());
    let before = bytes(&owner);
    let mut moved = record_at("B", "inner", 0, "c-a");
    moved["target"] = at("inner", 0, "c-a");
    assert_eq!(send(&mut owner, "swap", replace(moved.clone()))["result"]["applied"], true);
    assert_eq!(component(&state(&owner))[0]["fill"], moved["fill"]);
    assert_eq!(owner.history_depths(), (1, 0));
    assert_eq!(send(&mut owner, "drop", delete(at("inner", 0, "c-a")))["ok"], true);
    assert!(ids(&state(&owner)).is_empty());
    assert_eq!(painted(&owner, "c-a"), 0);
    assert_eq!(owner.history_depths(), (2, 0));
    undo(&mut owner);
    undo(&mut owner);
    assert_eq!(state(&owner)["objects"], serde_json::from_slice::<Value>(&before).unwrap()["objects"]);
    assert_eq!(state(&owner), serde_json::from_slice::<Value>(&before).unwrap());
}

#[test]
fn a_batch_in_a_component_restyles_and_adds_as_one_entry() {
    let mut owner = owner_of(&doc());
    let before = bytes(&owner);
    let state_before = state(&owner);
    let payload = json!({"command":"object.vector.batch","ops":[
        {"op":"create","record":crec(0, "")},
        {"op":"restyle","stableTarget":at("inner", 0, "c-a"),"style":{"stroke":"#00ff00","width":9}}]});
    let response = send(&mut owner, "batch", payload);
    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(response["result"]["strokeIds"].as_array().unwrap().len(), 2);
    assert_eq!(owner.history_depths(), (1, 0), "restyle and create are ONE entry");
    let after = state(&owner);
    assert_eq!(ids(&after).len(), 2);
    assert_ne!(component(&after)[0], component(&state_before)[0], "the stroke was restyled");
    let moved = send(&mut owner, "move", json!({"command":"object.vector.batch","ops":[
        {"op":"reshape","stableTarget":at("inner", 0, "c-a"),"matrix":[1,0,0,1,10,5]}]}));
    assert_eq!(moved["ok"], true, "{moved}");
    assert_ne!(component(&state(&owner))[0]["geometry"], component(&after)[0]["geometry"], "Select moved it");
    assert_eq!(owner.history_depths(), (2, 0));
    undo(&mut owner);
    undo(&mut owner);
    assert_eq!(state(&owner)["objects"], serde_json::from_slice::<Value>(&before).unwrap()["objects"]);
    assert_eq!(state(&owner), serde_json::from_slice::<Value>(&before).unwrap());
}

#[test]
fn an_undeclared_or_vanished_context_and_foreign_layers_are_refused_with_nothing_prepared() {
    let mut owner = owner_of(&doc());
    let before = bytes(&owner);
    let rev = owner.content_revision();
    let mut gone = crec(0, "");
    gone["target"]["contextId"] = json!("comp-gone");
    for (id, payload) in [
        ("gone", create(gone)),
        ("scene-layer", create({
            let mut r = crec(0, "");
            r["target"]["layerUid"] = json!("L1");
            r
        })),
        ("frame-past", create(crec(8, ""))),
        ("copy-key-on-a-key-of-another-op", json!({"command":"object.vector.replace","record":crec(0, "c-a"),"keyframe":"copy"})),
    ] {
        let response = send(&mut owner, id, payload);
        assert_eq!(response["ok"], false, "{id}: {response}");
        assert_eq!(owner.content_revision(), rev, "{id}");
        assert_eq!(bytes(&owner), before, "{id}");
        assert_eq!(owner.history_depths(), (0, 0), "{id}");
    }
    let missing = send(&mut owner, "ghost", delete(at("inner", 0, "nope")));
    assert_eq!((missing["ok"].clone(), missing["error"]["code"].clone()), (json!(false), json!("not_found")));
    // A scene-root target keeps editing the scene: the component's records are not reachable through it.
    let scene = send(&mut owner, "scene", create(record_at("B", "L1", 1, "")));
    assert_eq!(scene["ok"], true, "{scene}");
    assert_eq!(ids(&state(&owner)), vec!["c-a".to_string()]);
}

#[test]
fn a_held_cell_of_a_component_takes_draws_plain_key() {
    let mut d = doc();
    d["componentTables"]["components"]["components"][0]["layers"][0]["timing"] = timing(&[0, 6]);
    let mut owner = owner_of(&d);
    let id = created_id(&send(&mut owner, "held", create(crec(3, ""))));
    let layer = &state(&owner)["componentTables"]["components"]["components"][0]["layers"][0];
    assert_eq!(layer["timing"]["keys"], json!([{"frame":0},{"frame":3},{"frame":6}]), "frame 3 was a hold: keyed empty");
    assert!(ids(&state(&owner)).contains(&id));
    undo(&mut owner);
    assert_eq!(state(&owner)["componentTables"]["components"]["components"][0]["layers"][0]["timing"]["keys"],
        json!([{"frame":0},{"frame":6}]), "one undo removes the stroke and the key");
}

fn read(owner: &NativeObjectHistory, context: &str, layer: &str, frame: u32, view: Option<&str>) -> Result<Value, crate::request_receipts::DispatchErrorCode> {
    let s = owner.acquire_snapshot(owner.content_revision()).unwrap();
    let mut selector = json!({"atRevision":s.content_revision(),"documentSnapshotId":s.snapshot_id(),
        "contextId":context,"layerUid":layer,"frame":frame});
    let bytes = |v: &Value| v.to_string().into_bytes();
    match view {
        None => s.query_layer_timing_json(&bytes(&selector)).map(|r| serde_json::to_value(r).unwrap()),
        Some(kind) => {
            selector["view"] = json!(kind);
            if kind == "cells" { s.query_layer_cells_json(&bytes(&selector)) } else { s.query_layer_range_json(&bytes(&selector)) }
        }
    }
}

#[test]
fn the_entered_timeline_reads_the_components_own_frames() {
    let mut d = doc();
    d["componentTables"]["components"]["components"][0]["layers"][0]["timing"] = timing(&[0, 4]);
    let owner = owner_of(&d);
    let cell = |frame| read(&owner, CTX, "inner", frame, None).unwrap();
    assert_eq!((cell(0)["cellKind"].clone(), cell(0)["hasContent"].clone()), (json!("key"), json!(true)));
    assert_eq!((cell(2)["cellKind"].clone(), cell(2)["sourceFrame"].clone()), (json!("held"), json!(0)));
    assert_eq!(cell(4)["cellKind"], "key");
    assert_eq!(cell(7)["contextId"], CTX);
    let cells = read(&owner, CTX, "inner", 0, Some("cells")).unwrap();
    assert_eq!(cells["cells"]["runs"].as_array().unwrap().iter().map(|r| r[1].as_u64().unwrap()).sum::<u64>(), 8, "the component's 8 frames, not the scene's 24");
    let range = read(&owner_of(&doc()), CTX, "inner", 0, Some("range")).unwrap();
    assert_eq!((range["range"]["inPoint"].clone(), range["range"]["outPoint"].clone()), (json!(0.0), json!(7.0)));
    assert_eq!(read(&owner, "scene-root", "L1", 23, None).unwrap()["frame"], 23, "the scene keeps its own length");
}

#[test]
fn component_reads_refuse_an_undeclared_context_a_foreign_layer_and_a_frame_past_the_component() {
    use crate::request_receipts::DispatchErrorCode::{InvalidRequest, NotFound, Unavailable};
    let owner = owner_of(&doc());
    for view in [None, Some("cells"), Some("range")] {
        assert_eq!(read(&owner, "comp-gone", "inner", 0, view).unwrap_err(), Unavailable, "{view:?}");
        assert_eq!(read(&owner, CTX, "L1", 0, view).unwrap_err(), NotFound, "{view:?}: a scene layer is not the component's");
    }
    assert_eq!(read(&owner, CTX, "inner", 8, None).unwrap_err(), InvalidRequest);
    assert_eq!(read(&owner, CTX, "inner", 8, Some("cells")).unwrap_err(), InvalidRequest);
}

/// #2256: Select's hit-test listing of the ENTERED component, as the viewport presents it: the component's own layer and records, named by the
/// component context, with the geometry read of the same record; the editable (Direct Select) listing reads the same way (`subselect`).
pub(super) fn component_view(owner: &NativeObjectHistory, context: &str, layer: &str, hit: bool) -> Result<Value, &'static str> {
    use crate::object_render_scene::prepare_object_viewport_composition;
    let s = owner.acquire_snapshot(owner.content_revision()).unwrap();
    let expected = ObjectFrameSelector {
        instance_id: s.instance_id(), document_id: s.document_id(), content_revision: s.content_revision(),
        document_snapshot_id: s.snapshot_id(), context_id: context, scope_kind: FrameScopeKind::Authored, frame: 0,
    };
    let packet = prepare_object_exposure_frame(&s, &expected).unwrap_or_else(|e| panic!("{e:?}"));
    let scene = prepare_object_render_scene(&packet, &expected).unwrap();
    let plan = prepare_object_paint_plan(&scene, &expected).unwrap();
    let witness = prepare_object_viewport_composition(&plan, &expected, None).unwrap();
    assert_eq!(witness.context_id(), context);
    let projection = witness.subselect_read_projection(layer, None, hit)?.with_presentation("native-work-1".into(), 1).unwrap();
    let mut view = json!({"kind":"subselect","contextId":context,"layerUid":layer,"frame":0,"workId":"native-work-1","viewGeneration":1,"cursor":0,"limit":8});
    if hit { view["hitTest"] = json!(true); }
    let request = json!({"apiVersion":2,"requestId":"hit","instanceId":s.instance_id(),"documentId":s.document_id(),
        "operation":"query.document.object","payload":{"atRevision":s.content_revision(),"documentSnapshotId":s.snapshot_id(),"view":view}});
    let response = s.dispatch_with_subselect_view(serde_json::from_value(request).unwrap(), Ok(&projection)).unwrap();
    let response = serde_json::to_value(response).unwrap();
    assert_eq!(response["ok"], true, "{response}");
    Ok(response["result"].clone())
}

#[test]
fn select_lists_the_entered_components_records_and_reads_their_geometry() {
    let owner = owner_of(&doc());
    let listing = component_view(&owner, CTX, "inner", true).unwrap();
    assert_eq!(listing["contextId"], CTX);
    let items = listing["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{listing}");
    assert_eq!(items[0]["stableTarget"]["contextId"], CTX);
    assert_eq!(items[0]["stableTarget"]["layerUid"], "inner");
    assert_eq!(items[0]["stableTarget"]["strokeId"], "c-a");
    // The geometry read of the same record (what Select pages for the records its click reaches).
    let s = owner.acquire_snapshot(owner.content_revision()).unwrap();
    let request = json!({"apiVersion":2,"requestId":"geo","instanceId":s.instance_id(),"documentId":s.document_id(),
        "operation":"query.document.object","payload":{"atRevision":s.content_revision(),"documentSnapshotId":s.snapshot_id(),
        "stableTarget":items[0]["stableTarget"],"subselect":{"cursor":0,"limit":16,"hitTest":true}}});
    let response = serde_json::to_value(s.dispatch(serde_json::from_value(request.clone()).unwrap()).unwrap()).unwrap();
    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(response["result"]["subselect"]["stableTarget"]["contextId"], CTX);
    assert_eq!(response["result"]["subselect"]["total"].as_u64().unwrap() as usize, items[0]["count"].as_u64().unwrap() as usize);
    // The scene root is listed as before (the editable read of a component record: see `subselect`).
    let scene = component_view(&owner, "scene-root", "L1", true).unwrap();
    assert_eq!(scene["contextId"], "scene-root");
}

/// The ids a component cell lists in the order plan (the entered component's own stack at that frame).
fn plan_ids(state: &Value, frame: u64) -> Vec<String> {
    let contexts = state["compositionOrder"]["contexts"].as_array().unwrap();
    let ctx = contexts.iter().find(|c| c["contextId"] == CTX).unwrap();
    ctx["scopes"].as_array().unwrap().iter().filter(|s| s["frameScope"]["frame"] == frame)
        .flat_map(|s| s["elements"].as_array().unwrap().iter().map(|e| e["strokeId"].as_str().unwrap().to_string())).collect()
}
fn at_frame<'a>(state: &'a Value, frame: u64, stroke: &str) -> Option<&'a Value> {
    component(state).iter().find(|r| r["target"]["strokeId"] == stroke && r["target"]["frameScope"]["frame"] == frame)
}
fn held_doc() -> Value {
    let mut d = doc();
    d["componentTables"]["components"]["components"][0]["layers"][0]["timing"] = timing(&[0, 6]);
    d
}
fn keyed(mut payload: Value) -> Value {
    payload["keyframe"] = json!("copy");
    payload
}

/// #2256 review: Select's move / restyle / delete on a HELD component frame copy-key the cell like the scene route: the cell becomes a key holding
/// a copy of what it showed (same stroke ids), the edit lands on the copy, the key every held frame carries is untouched, and it is one entry.
#[test]
fn a_copy_keyed_select_edit_on_a_held_component_frame_edits_the_copy_not_the_source_key() {
    for (name, op) in [
        // As the scene's Select names them: the listed (source key) record and the shown frame; a delete names the cell it removes from.
        ("move", json!({"op":"reshape","stableTarget":at("inner", 0, "c-a"),"matrix":[1,0,0,1,10,5],"frame":3})),
        ("restyle", json!({"op":"restyle","stableTarget":at("inner", 0, "c-a"),"style":{"stroke":"#00ff00","width":9},"frame":3})),
        ("delete", json!({"op":"delete","stableTarget":at("inner", 3, "c-a")})),
    ] {
        let mut owner = owner_of(&held_doc());
        let before = state(&owner);
        let plain = send(&mut owner, name, json!({"command":"object.vector.batch","ops":[op.clone()]}));
        assert_eq!(plain["ok"], false, "{name}: without the copy key a held cell has no record to edit: {plain}");
        assert_eq!(state(&owner), before, "{name}: refused, nothing written");
        let response = send(&mut owner, &format!("{name}-keyed"), keyed(json!({"command":"object.vector.batch","ops":[op]})));
        assert_eq!(response["ok"], true, "{name}: {response}");
        assert_eq!(owner.history_depths(), (1, 0), "{name}: one history entry");
        let after = state(&owner);
        let layer = &after["componentTables"]["components"]["components"][0]["layers"][0];
        assert_eq!(layer["timing"]["keys"], json!([{"frame":0},{"frame":3},{"frame":6}]), "{name}: the held cell became a key");
        assert_eq!(at_frame(&after, 0, "c-a"), at_frame(&before, 0, "c-a"), "{name}: the source key is untouched (every held frame keeps it)");
        assert_eq!(plan_ids(&after, 0), vec!["c-a".to_string()], "{name}");
        match name {
            "delete" => {
                assert!(at_frame(&after, 3, "c-a").is_none(), "{name}: the copy is gone");
                assert!(plan_ids(&after, 3).is_empty(), "{name}");
            }
            _ => {
                let copy = at_frame(&after, 3, "c-a").unwrap_or_else(|| panic!("{name}: the copy keeps the stroke id"));
                let source = at_frame(&after, 0, "c-a").unwrap();
                let (c, s) = if name == "move" { (&copy["geometry"], &source["geometry"]) } else { (&copy["vector"], &source["vector"]) };
                assert_ne!(c, s, "{name}: the copy took the edit");
                assert_eq!(plan_ids(&after, 3), vec!["c-a".to_string()], "{name}: the copy is in the component's order");
            }
        }
        assert_eq!(scene_part(&after), scene_part(&before), "{name}: the scene root is untouched");
        undo(&mut owner);
        assert_eq!(state(&owner), before, "{name}: one undo removes the key and the edit");
    }
}

#[test]
fn a_copy_keyed_create_on_a_held_component_frame_copies_what_the_cell_showed() {
    let mut owner = owner_of(&held_doc());
    let before = state(&owner);
    let id = created_id(&send(&mut owner, "held", keyed(create(crec(3, "")))));
    let after = state(&owner);
    assert_eq!(after["componentTables"]["components"]["components"][0]["layers"][0]["timing"]["keys"], json!([{"frame":0},{"frame":3},{"frame":6}]));
    assert!(at_frame(&after, 3, "c-a").is_some(), "the copy of the shown stroke");
    assert!(at_frame(&after, 3, &id).is_some());
    assert_eq!(plan_ids(&after, 3), vec!["c-a".to_string(), id]);
    assert_eq!(owner.history_depths(), (1, 0));
    undo(&mut owner);
    assert_eq!(state(&owner), before);
}

/// #2256 review: a LOCKED component layer (or one whose ordered path-effect stack is active) refuses every vector write the owner offers, exactly as
/// the scene layer does (typed `unavailable`): the owner's Drawing guard is the same kernel over the component's view.
#[test]
fn a_locked_or_path_effect_component_layer_refuses_every_vector_write_like_the_scene() {
    for (case, field, value) in [("locked", "locked", json!(true)), ("path-fx", "pathFx", json!([{"type": "zigzag"}]))] {
    let mut d = held_doc();
    d["componentTables"]["components"]["components"][0]["layers"][0][field] = value;
    let mut owner = owner_of(&d);
    let before = bytes(&owner);
    let mut moved = record_at("B", "inner", 0, "c-a");
    moved["target"] = at("inner", 0, "c-a");
    for (id, payload) in [
        ("create", create(crec(0, ""))),
        ("copy-keyed", keyed(create(crec(3, "")))),
        ("replace", replace(moved)),
        ("delete", delete(at("inner", 0, "c-a"))),
        ("batch", keyed(json!({"command":"object.vector.batch","ops":[{"op":"delete","stableTarget":at("inner", 0, "c-a")}]}))),
    ] {
        let response = send(&mut owner, &format!("{case}-{id}"), payload);
        assert_eq!((response["ok"].clone(), response["error"]["code"].clone()), (json!(false), json!("unavailable")), "{case} {id}: {response}");
        assert_eq!((bytes(&owner), owner.history_depths()), (before.clone(), (0, 0)), "{case} {id}");
    }
    }
}

/// #2361 Fill Brush inside an entered component (draw-bridge.js Fill Brush @1065e9d8 runs on the symbol layer enterSymbol swaps in):
/// the shape lands in THAT component, one revision, one undo entry, and the scene root is untouched.
#[test]
fn a_fill_brush_in_a_component_places_in_that_component_as_one_entry_and_one_undo() {
    let mut owner = owner_of(&doc());
    let (before, bytes_before) = (state(&owner), bytes(&owner));
    let s = |x: f64, y: f64| json!({"point":[x,y],"handleIn":[0,0],"handleOut":[0,0]});
    let p = json!({"command":"object.fill.brush","layerUid":"inner","contextId":CTX,"frame":0,
        "outline":[s(0.0, 0.0), s(40.0, 0.0), s(40.0, 30.0), s(0.0, 30.0)],"color":"#0000ffff","opacity":0.75,
        "placement":"above","mask":false,"copies":[],"stamps":[]});
    let candidate = owner.prepare_fill_brush_json(p.to_string().as_bytes()).unwrap();
    owner.commit_boolean_edit(candidate).unwrap();
    let after = state(&owner);
    assert_eq!(owner.history_depths(), (1, 0), "one history entry");
    assert_eq!(ids(&after).len(), 2, "the shape joined the component");
    assert_eq!(component(&after)[1]["vectorExt"], json!({"isFillShape": true}));
    assert_eq!(scene_part(&after), scene_part(&before), "the scene root is untouched");
    undo(&mut owner);
    assert_eq!(bytes(&owner), bytes_before, "one Undo restores the bytes");
    // A component layer the context does not declare is refused with nothing prepared.
    let mut stray = p.clone();
    stray["layerUid"] = json!("L1");
    assert!(owner.prepare_fill_brush_json(stray.to_string().as_bytes()).is_err());
}

/// #2256 Paint bucket (Fill tool, `fill.trace`) inside an entered component: it traces the component's own walls, places the fill in that
/// component, keys a held component cell first, and is one revision and one undo entry; the scene root is untouched.
#[test]
fn a_paint_bucket_fill_in_a_component_traces_its_walls_and_keys_a_held_cell() {
    let wall = |frame: u32| {
        let mut w = crec(frame, "wall");
        w["geometry"]["closed"] = json!(true);
        w["geometry"]["segments"] = json!([[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]]
            .map(|p| json!({"handleIn":{"x":0,"y":0},"handleOut":{"x":0,"y":0},"point":{"x":p[0],"y":p[1]}})));
        w
    };
    let mut d = doc();
    d["componentTables"]["components"]["components"][0]["objects"] = json!([wall(0)]);
    d["compositionOrder"]["contexts"][1]["scopes"] = json!([scope(0, &[("inner", "wall")])]);
    let mut owner = owner_of(&d);
    let (before, bytes_before) = (state(&owner), bytes(&owner));
    let trace = |frame: u32| json!({"command":"object.fill.trace","layerUid":"inner","contextId":CTX,"frame":frame,
        "point":[20,20],"color":"#336699ff","opacity":1,"remove":false});
    let candidate = owner.prepare_fill_trace_json(trace(0).to_string().as_bytes()).unwrap();
    owner.commit_boolean_edit(candidate).unwrap();
    let after = state(&owner);
    assert_eq!(owner.history_depths(), (1, 0), "one history entry");
    let filled = component(&after).iter().find(|r| r["vectorExt"]["fillTrace"].is_object()).expect("the fill joined the component");
    assert_eq!(filled["vectorExt"]["fillTrace"]["walls"], json!(["wall"]));
    assert_eq!(filled["target"]["contextId"], CTX);
    assert_eq!(scene_part(&after), scene_part(&before), "the scene root is untouched");
    undo(&mut owner);
    assert_eq!(bytes(&owner), bytes_before, "one Undo restores the bytes");
    // Held cell 3 of the 8-frame component: keyed with a copy of the key's wall first, then filled -- in the same entry.
    let candidate = owner.prepare_fill_trace_json(trace(3).to_string().as_bytes()).unwrap();
    owner.commit_boolean_edit(candidate).unwrap();
    let held = state(&owner);
    let at_frame = |n: u64| component(&held).iter().filter(|r| r["target"]["frameScope"]["frame"] == n).count();
    assert_eq!((at_frame(0), at_frame(3)), (1, 2), "the key keeps its wall; the keyed cell holds the wall copy and the fill");
    assert_eq!(owner.history_depths(), (1, 0), "key and fill are one entry");
    undo(&mut owner);
    assert_eq!(bytes(&owner), bytes_before);
    // Past the component's 8 frames and an undeclared layer are refused with nothing prepared.
    assert!(owner.prepare_fill_trace_json(trace(8).to_string().as_bytes()).is_err());
    let mut stray = trace(0);
    stray["layerUid"] = json!("L1");
    assert!(owner.prepare_fill_trace_json(stray.to_string().as_bytes()).is_err());
}

#[path = "object_subselect_component.rs"]
mod subselect;

/// Duplicating an instance layer (`dupOne`, origin/main timeline.js:1417) gives another instance of the SAME component with
/// the same playback but not the trims: the copy shows the component's strokes, one revision and one undo entry, and undo removes it.
#[test]
fn duplicating_an_instance_layer_places_the_same_component_again() {
    let mut d = doc();
    d["layers"][1]["name"] = json!("Host A");
    let source = &mut d["componentTables"]["components"]["instances"][0];
    (source["symSpeed"], source["symTrimIn"], source["symTrimOut"]) = (json!(2), json!(1), json!(5));
    let mut owner = owner_of(&d);
    let before = bytes(&owner);
    let req = json!({"apiVersion":2,"requestId":"dup","instanceId":owner.instance_id(),"documentId":owner.document_id(),
        "expectedRevision":owner.content_revision(),"operation":"command.document.object.layer.duplicate",
        "payload":{"command":"object.layer.duplicate","layerUid":"host-a"}});
    let response = dispatch(&mut owner, &req);
    assert_eq!(response["ok"], true, "{response}");
    let after = state(&owner);
    let copy = after["layers"].as_array().unwrap().last().unwrap()["layerUid"].clone();
    let rows = after["componentTables"]["components"]["instances"].as_array().unwrap();
    let mut expected = d["componentTables"]["components"]["instances"][0].clone();
    expected["layerUid"] = copy;
    ["symTrimIn", "symTrimOut"].iter().for_each(|k| drop(expected.as_object_mut().unwrap().remove(*k)));
    assert_eq!((rows.len(), &rows[2]), (3, &expected), "the copy is an instance of comp-a with the source's playback");
    assert_eq!(painted(&owner, "c-a"), 3, "the copy shows the component like both originals");
    assert_eq!(owner.history_depths(), (1, 0));
    undo(&mut owner);
    assert_eq!(bytes(&owner), before, "one undo removes the copy and its instance row");
}

/// #2371 slice 2 inside a component: a Draw create carrying the profile's tags and a batch naming the owner both write the component.
#[test]
fn owner_tags_and_a_batch_owner_are_admitted_inside_a_component() {
    let mut owner = owner_of(&doc());
    let mut tagged = crec(0, "");
    tagged["vectorExt"] = json!({"review":{"ownerId":"u_ana","ownerName":"Ana","ownerColor":"#4a9eff"}});
    created_id(&send(&mut owner, "make", create(tagged)));
    let batch = json!({"command":"object.vector.batch","ops":[{"op":"create","record":crec(0, "")}],"owner":{"ownerId":"u_ana"},"ownerRule":"stamp"});
    assert_eq!(send(&mut owner, "batch", batch)["ok"], true);
    assert_eq!((ids(&state(&owner)).len(), owner.history_depths()), (3, (2, 0)));
}
