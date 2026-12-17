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

fn brush_payload(x: f64, owner: Option<Value>, copies: Value) -> Value {
    let s = |px: f64, py: f64| json!({"point":[px,py],"handleIn":[0,0],"handleOut":[0,0]});
    let mut p = json!({"command":"object.fill.brush","layerUid":"L0","contextId":"scene-root","frame":0,
        "outline":[s(x, 0.0), s(x + 20.0, 0.0), s(x + 20.0, 20.0), s(x, 20.0)],"color":"#0000ffff","opacity":1.0,
        "placement":"merge","mask":false,"copies":copies,"stamps":[]});
    if let Some(owner) = owner {
        p["owner"] = owner;
    }
    p
}

fn brush(owner: &mut crate::history::NativeObjectHistory, payload: &Value) -> Vec<Value> {
    let candidate = owner.prepare_fill_brush_json(payload.to_string().as_bytes()).unwrap();
    owner.commit_boolean_edit(candidate).unwrap();
    f::frame_records(&f::state(owner), "L0", 0)
}

#[test]
fn a_fill_brush_shape_its_symmetry_copy_and_the_shape_it_merged_into_take_the_profile() {
    // #2371 slice 2: draw-bridge.js:1048 runs tagOwner on the committed Fill Brush path after the same-colour merge, and
    // symmetry-bridge.js tags each copy; without a profile nothing is owned.
    let ana = json!({"ownerId": "u_ana", "ownerName": "Ana", "ownerColor": "#4a9eff"});
    let mut owner = f::owner_of(&f::document(1, vec![], None, None));
    let plain = brush(&mut owner, &brush_payload(0.0, None, json!([])));
    assert!(plain.iter().all(|r| r["vectorExt"].get("review").is_none()), "no profile, no owner");
    let mut owner = f::owner_of(&f::document(1, vec![], None, None));
    let drawn = brush(&mut owner, &brush_payload(0.0, Some(ana.clone()), json!([[1, 0, 0, 1, 100, 0]])));
    assert_eq!(drawn.len(), 2, "the shape and its copy");
    assert!(drawn.iter().all(|r| r["vectorExt"]["review"] == ana), "{drawn:?}");
    // Bo's blue shape absorbs Ana's touching stroke: the merged shape is the one tagOwner tags.
    let mut state = f::state(&owner);
    for record in state["objects"].as_array_mut().unwrap() {
        record["vectorExt"]["review"] = json!({"ownerId": "u_bo"});
    }
    let mut owner = f::owner_of(&state);
    let merged = brush(&mut owner, &brush_payload(10.0, Some(ana.clone()), json!([])));
    assert_eq!(merged.len(), 2, "merged into the first shape: {merged:?}");
    let reviews: Vec<&Value> = merged.iter().map(|r| &r["vectorExt"]["review"]).collect();
    assert!(reviews.contains(&&ana) && reviews.contains(&&json!({"ownerId": "u_bo"})), "the merged shape is Ana's, the copy stays Bo's: {reviews:?}");
    for bad in [json!({"ownerId": ""}), json!({"ownerId": "u", "role": "x"}), json!({"ownerName": "Ana"})] {
        assert!(owner.prepare_fill_brush_json(brush_payload(0.0, Some(bad.clone()), json!([])).to_string().as_bytes()).is_err(), "{bad}");
    }
}

#[test]
fn a_fill_brush_merge_that_leaves_two_islands_stamps_only_the_one_it_hands_back() {
    // #2371: applyFillBrushPlacement (tools.js:5296-5297) returns islands[0] and tagOwner (draw-bridge.js:1048) tags only
    // that path; the other island is inserted with the target's data, so it keeps the target's owner.
    let ana = json!({"ownerId": "u_ana", "ownerName": "Ana", "ownerColor": "#4a9eff"});
    let mut owner = f::owner_of(&f::document(1, vec![], None, None));
    brush(&mut owner, &brush_payload(0.0, None, json!([])));
    // Bo's blue triangle x <= 0.4 y: its box reaches x = 16, so the new square at 15..35 x 0..20 is its merge target,
    // but the two shapes never touch and their union is two islands.
    let mut state = f::state(&owner);
    let s = |x: f64, y: f64| json!({"point":{"x":x,"y":y},"handleIn":{"x":0,"y":0},"handleOut":{"x":0,"y":0}});
    let objects = state["objects"].as_array_mut().unwrap();
    assert_eq!(objects.len(), 1);
    objects[0]["geometry"]["segments"] = json!([s(0.0, 0.0), s(0.0, 40.0), s(16.0, 40.0)]);
    objects[0]["vectorExt"]["review"] = json!({"ownerId": "u_bo"});
    let target = objects[0]["target"]["strokeId"].clone();
    let mut owner = f::owner_of(&state);
    let merged = brush(&mut owner, &brush_payload(15.0, Some(ana.clone()), json!([])));
    assert_eq!(merged.len(), 2, "two islands: {merged:?}");
    for record in &merged {
        let expected = if record["target"]["strokeId"] == target { ana.clone() } else { json!({"ownerId": "u_bo"}) };
        assert_eq!(record["vectorExt"]["review"], expected, "{record}");
    }
}
