//! #2371: the paint bucket and linked-fill regeneration treat team-review tags as the baseline does. `fillMergeSameColor`
//! (origin/main tools.js) never absorbs a review ghost, and `fillRegenerateLinked` carries `FILL_REGEN_CARRY_TAGS`
//! (tools.js:2964): the owner tags, never the revision link or ghost state.
use crate::history::object_history::object_boolean_ops_tests as f;
use serde_json::{json, Value};

fn wall(width: f64) -> Value {
    f::vector("L0", "wall", 0, &f::rect(0.0, 0.0, width, 40.0),
        &f::VectorSpec { fill: None, stroke: Some(f::BLUE), ..Default::default() })
}

fn click(point: [f64; 2]) -> Value {
    json!({"command":"object.fill.trace","layerUid":"L0","contextId":"scene-root","frame":0,
        "point":point,"color":"#336699ff","opacity":0.5,"remove":false})
}

fn paint(owner: &mut crate::history::NativeObjectHistory, payload: &Value) {
    let candidate = owner.prepare_fill_trace_json(payload.to_string().as_bytes()).unwrap();
    owner.commit_boolean_edit(candidate).unwrap();
}

fn traced(state: &Value) -> Value {
    state["objects"].as_array().unwrap().iter().find(|r| r["vectorExt"]["fillTrace"].is_object()).unwrap().clone()
}

#[test]
fn a_same_colour_review_ghost_is_never_absorbed_by_a_new_fill() {
    // The absorbed case of object_fill_trace_history (a same-colour island inside the wall), with the island a ghost.
    let mut island = f::vector("L0", "island", 0, &f::rect(30.0, 10.0, 20.0, 20.0),
        &f::VectorSpec { fill: Some([0.2, 0.4, 0.6, 1.0]), ..Default::default() });
    island["vectorExt"] = json!({"review": {"ownerId": "u_bo", "isRevisionGhost": true}});
    let mut owner = f::owner_of(&f::document(2, vec![wall(60.0), island.clone()], None, None));
    paint(&mut owner, &click([10.0, 10.0]));
    let state = f::state(&owner);
    let objects = state["objects"].as_array().unwrap();
    let ids: Vec<&Value> = objects.iter().map(|r| &r["target"]["strokeId"]).collect();
    assert_eq!(ids.len(), 3, "wall, the kept ghost and the new fill: {ids:?}");
    let kept = objects.iter().find(|r| r["target"]["strokeId"] == "island").unwrap();
    assert_eq!(kept["geometry"], island["geometry"], "the ghost is untouched");
    assert_eq!(kept["vectorExt"], island["vectorExt"]);
}

#[test]
fn a_regenerated_fill_keeps_its_owner_and_drops_its_revision_link() {
    let mut owner = f::owner_of(&f::document(2, vec![wall(40.0)], None, None));
    paint(&mut owner, &click([20.0, 20.0]));
    // The fill is an active correction by Ana: owner tags plus the link to the ghost it replaces.
    let mut state = f::state(&owner);
    let id = traced(&state)["target"]["strokeId"].clone();
    for record in state["objects"].as_array_mut().unwrap() {
        if record["target"]["strokeId"] == id {
            record["vectorExt"]["review"] = json!({"ownerId": "u_ana", "ownerName": "Ana", "ownerColor": "#4a9eff",
                "revisionParentId": "st_0"});
        }
    }
    let mut owner = f::owner_of(&state);
    let mut moved = state["objects"].as_array().unwrap().iter().find(|r| r["target"]["strokeId"] == "wall").unwrap().clone();
    moved["geometry"]["segments"] = Value::Array(f::rect(0.0, 0.0, 60.0, 40.0).into_iter().map(f::corner).collect());
    let candidate = owner
        .prepare_vector_edit_json(json!({"command":"object.vector.replace","record":moved}).to_string().as_bytes())
        .unwrap();
    owner.commit_vector_edit(candidate).unwrap();
    let regenerated = traced(&f::state(&owner));
    let xmax = regenerated["geometry"]["segments"].as_array().unwrap().iter()
        .map(|s| s["point"]["x"].as_f64().unwrap()).fold(f64::NEG_INFINITY, f64::max);
    assert_eq!(xmax, 60.0, "the fill was regenerated against the moved wall");
    assert_eq!(regenerated["vectorExt"]["review"], json!({"ownerId": "u_ana", "ownerName": "Ana", "ownerColor": "#4a9eff"}));
}
