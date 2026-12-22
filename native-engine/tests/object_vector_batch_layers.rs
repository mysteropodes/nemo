//! #2372 MULTI-LAYER-BATCH: one `object.vector.batch` may carry steps for several scene-root layers (a Select over a marquee or a
//! Shift-click across layers): one revision, one undo entry, each step guarded by its own layer, a refusal refuses everything.
use super::support::*;
use serde_json::{json, Value};

fn batch(ops: Vec<Value>) -> Value {
    json!({"command":"object.vector.batch","ops":ops})
}
fn target(layer: &str, frame: u32, stroke: &str) -> Value {
    json!({"contextId":"scene-root","frameScope":{"kind":"authored","frame":frame},"layerUid":layer,"strokeId":stroke})
}
fn restyle(layer: &str, id: &str) -> Value {
    json!({"op":"restyle","stableTarget":target(layer, 0, id),"style":{"width":9.0}})
}
fn move_by(layer: &str, id: &str) -> Value {
    json!({"op":"reshape","stableTarget":target(layer, 0, id),"matrix":[1.0,0.0,0.0,1.0,5.0,7.0]})
}
fn at(state: &Value, id: &str) -> Value {
    objects(state).iter().find(|r| r["target"]["strokeId"] == id).unwrap().clone()
}

#[test]
fn a_two_layer_restyle_and_move_are_each_one_revision_and_one_exact_undo() {
    for ops in [
        vec![restyle("L1", "s-a"), restyle("L2", "s-b")],
        vec![move_by("L1", "s-a"), move_by("L2", "s-b")],
        vec![restyle("L1", "s-a"), move_by("L2", "s-b")],
    ] {
        let mut owner = owner_of(&document(1, seeds(), None));
        let before = state(&owner);
        let r = send(&mut owner, "two", batch(ops.clone()));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["result"]["strokeIds"], json!(["s-a", "s-b"]), "one receipt id per requested step");
        assert_eq!(r["result"]["historyEntriesAdded"], 1);
        assert_eq!(owner.history_depths(), (1, 0), "one history entry for both layers");
        let after = state(&owner);
        for (id, layer) in [("s-a", "L1"), ("s-b", "L2")] {
            assert_ne!(at(&after, id), at(&before, id), "{id} on {layer} changed");
        }
        assert_eq!(at(&after, "s-c"), at(&before, "s-c"), "an unnamed record is untouched");
        owner.undo(1).unwrap();
        assert_eq!(state(&owner), before, "one undo restores both layers exactly");
        owner.redo(2).unwrap();
        assert_eq!(state(&owner), after);
    }
}

#[test]
fn a_locked_layer_in_the_batch_refuses_the_whole_batch_with_nothing_written() {
    for second in [restyle("L2", "s-b"), move_by("L2", "s-b")] {
        for locked in [0usize, 1] {
            let mut source = document(1, seeds(), None);
            source["layers"][locked]["locked"] = json!(true);
            let mut owner = owner_of(&source);
            let before = state(&owner);
            let r = send(&mut owner, "locked", batch(vec![restyle("L1", "s-a"), second.clone()]));
            assert_eq!(r["ok"], false, "{r}");
            assert_eq!((state(&owner), owner.history_depths(), owner.content_revision()), (before, (0, 0), 0), "layer {locked} locked");
        }
    }
}

#[test]
fn a_missing_target_on_the_second_layer_refuses_everything() {
    let mut owner = owner_of(&document(1, seeds(), None));
    let before = state(&owner);
    let r = send(&mut owner, "missing", batch(vec![restyle("L1", "s-a"), restyle("L2", "nope")]));
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!((state(&owner), owner.history_depths()), (before, (0, 0)));
}

#[test]
fn copy_keyed_edits_on_held_cells_of_two_layers_key_each_layer_and_undo_as_one() {
    let mut doc = document(2, vec![record_at("A", "L1", 0, "s-a"), record_at("B", "L2", 0, "s-b")], None);
    for layer in 0..2 {
        doc["layers"][layer]["timing"] = json!({"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing",
            "contextId":"scene-root","keys":[{"frame":0}],"samples":[]});
    }
    let mut owner = owner_of(&doc);
    let before = state(&owner);
    let held = |layer: &str, id: &str| json!({"op":"reshape","stableTarget":target(layer, 0, id),"matrix":[1.0,0.0,0.0,1.0,3.0,0.0],"frame":3});
    let mut payload = batch(vec![held("L1", "s-a"), held("L2", "s-b")]);
    payload["keyframe"] = json!("copy");
    let r = send(&mut owner, "held", payload);
    assert_eq!(r["ok"], true, "{r}");
    let after = state(&owner);
    for layer in 0..2 {
        assert_eq!(after["layers"][layer]["timing"]["keys"], json!([{"frame":0},{"frame":3}]), "layer {layer} keyed at the edited frame");
    }
    assert_eq!(owner.history_depths(), (1, 0));
    owner.undo(1).unwrap();
    assert_eq!(state(&owner), before);
}

#[test]
fn a_trimmed_batch_stays_on_one_layer_and_another_context_is_refused() {
    let mut owner = owner_of(&document(1, seeds(), None));
    let before = state(&owner);
    let mut trimmed = batch(vec![json!({"op":"create","record":record_at("B", "L1", 0, "")}), json!({"op":"create","record":record_at("C", "L2", 0, "")})]);
    trimmed["trimEnds"] = json!(4);
    let mut other_context = batch(vec![restyle("L1", "s-a"), restyle("L2", "s-b")]);
    other_context["ops"][1]["stableTarget"]["contextId"] = json!("component:c1");
    for payload in [trimmed, other_context] {
        let r = send(&mut owner, "bad", payload);
        assert_eq!(r["ok"], false, "{r}");
        assert_eq!((state(&owner), owner.history_depths()), (before.clone(), (0, 0)));
    }
}

#[path = "object_vector_recolour.rs"]
mod recolour;

// ---- A selection of any size: the baseline moves, restyles, restacks and deletes whatever is selected, in one gesture and one undo.

fn step(op: &str, layer: &str, id: &str) -> Value {
    match op {
        "move" => move_by(layer, id),
        "restyle" => restyle(layer, id),
        "delete" => json!({"op":"delete","stableTarget":target(layer, 0, id)}),
        end => json!({"op":"order","stableTarget":target(layer, 0, id),"placement":end}),
    }
}
/// `count` strokes over two layers, in drawing order, with a ribbon-like linked fill pair and a texture anchor with two stored dabs on L1.
fn crowd(version: u32, count: usize) -> (Value, Vec<(String, String)>) {
    let mut records: Vec<Value> = Vec::new();
    let named = |n: usize| (if n % 3 == 0 { "L2" } else { "L1" }.to_string(), format!("s-{n}"));
    for n in 0..count {
        let (layer, id) = named(n);
        let mut record = record_at("A", &layer, 0, &id);
        let texture = |copy: bool| {
            if copy {
                json!({"brushTexture":{"brushGroupId":"g","isBrushTextureCopy":true}})
            } else {
                json!({"brushTexture":{"brushGroupId":"g","brushTexturePreset":"charcoal-pencil","preTextureOpacity":1}})
            }
        };
        match n {
            4 => record["vectorExt"] = texture(false),
            7 | 10 => record["vectorExt"] = texture(true),
            _ => {}
        }
        records.push(record);
    }
    records.push(record_at("B", "L1", 1, "s-1"));
    let mut document = document(version, records, None);
    document["totalFrames"] = json!(4);
    (document, (0..count).map(named).collect())
}

#[test]
fn a_selection_of_hundreds_moves_restyles_restacks_and_deletes_as_one_revision_and_one_undo() {
    for version in [1, 2] {
        let (source, named) = crowd(version, 400);
        for op in ["move", "restyle", "front", "back", "delete"] {
            // A dab follows its anchor: the Select never names one beside it.
            let picked: Vec<&(String, String)> = named.iter().filter(|(_, id)| id != "s-7" && id != "s-10").collect();
            let mut owner = owner_of(&source);
            let before = state(&owner);
            let r = send(&mut owner, op, batch(picked.iter().map(|(layer, id)| step(op, layer, id)).collect()));
            assert_eq!(r["ok"], true, "v{version} {op}: {}", r["error"]);
            let receipt: Vec<&str> = r["result"]["strokeIds"].as_array().unwrap().iter().map(|id| id.as_str().unwrap()).collect();
            assert_eq!(receipt, picked.iter().map(|(_, id)| id.as_str()).collect::<Vec<_>>(), "{op}: one receipt id per step, in order");
            assert_eq!((owner.content_revision(), owner.history_depths()), (1, (1, 0)), "{op}: one revision, one entry");
            let after = state(&owner);
            if op == "delete" {
                assert_eq!(objects(&after).len(), 1, "only the drawing on the other frame stays: the dabs go with their anchor");
            }
            owner.undo(1).unwrap();
            assert_eq!(state(&owner), before, "{op}: one undo restores every stroke");
            owner.redo(2).unwrap();
            assert_eq!(state(&owner), after);
        }
    }
}

#[test]
fn deleting_grouped_strokes_takes_them_out_of_their_group_in_the_same_step() {
    let mut source = document(2, ["s-1", "s-2", "s-3", "s-4"].map(|id| record_at("A", "L1", 0, id)).to_vec(), None);
    source["objects"].as_array_mut().unwrap().push(record_at("B", "L1", 5, "s-3"));
    let members = ["s-1", "s-2", "s-3"].map(|id| json!({"strokeId":id,"groupId":"g"}));
    source["layers"][0]["groups"] = json!({"contextId":"scene-root","entries":[{"gid":"g","order":["s-1","s-2","s-3"]}],
        "members":members});
    source["compositionOrder"] = document(2, objects(&source).to_vec(), None)["compositionOrder"].clone();
    let named = |state: &Value| state["layers"][0]["groups"]["entries"].as_array().unwrap().iter().map(|e| e["order"].clone()).collect::<Vec<_>>();
    for (ids, left) in [(vec!["s-1"], vec![json!(["s-2", "s-3"])]), (vec!["s-1", "s-2", "s-4"], vec![]), (vec!["s-3"], vec![json!(["s-1", "s-2", "s-3"])])] {
        let mut owner = owner_of(&source);
        let before = state(&owner);
        let r = send(&mut owner, "grouped", batch(ids.iter().map(|id| step("delete", "L1", id)).collect()));
        assert_eq!(r["ok"], true, "{ids:?}: {}", r["error"]);
        assert_eq!(named(&state(&owner)), left, "{ids:?}: a stroke another frame still draws stays grouped");
        owner.undo(1).unwrap();
        assert_eq!(state(&owner), before);
    }
}

#[test]
fn a_batch_is_its_steps_applied_one_after_the_other() {
    // Runs of one kind are applied in one pass: the document must be the one the steps give in turn, whatever the order of the kinds.
    let mut seed = 7u64;
    let mut next = |bound: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(seed >> 33).unwrap() % bound
    };
    for round in 0..40 {
        let version = 1 + round % 2;
        let (source, mut left) = crowd(u32::try_from(version).unwrap(), 14);
        let mut steps: Vec<Value> = Vec::new();
        let mut restyled: Vec<String> = Vec::new();
        for _ in 0..6 {
            let op = ["front", "back", "delete", "front", "restyle"][next(5)];
            for _ in 0..=next(4) {
                let (layer, id) = left[next(left.len())].clone();
                let dab = id == "s-7" || id == "s-10";
                if dab || left.len() < 5 || (op == "restyle" && restyled.contains(&id)) {
                    continue;
                }
                if op == "restyle" {
                    restyled.push(id.clone());
                }
                if op == "delete" {
                    left.retain(|(_, other)| *other != id && !(id == "s-4" && (other == "s-7" || other == "s-10")));
                }
                steps.push(step(op, &layer, &id));
            }
        }
        if steps.is_empty() {
            continue;
        }
        let (mut whole, mut turns) = (owner_of(&source), owner_of(&source));
        let r = send(&mut whole, "whole", batch(steps.clone()));
        assert_eq!(r["ok"], true, "round {round}: {r} {steps:?}");
        for (at, one) in steps.iter().enumerate() {
            let r = send(&mut turns, &format!("turn-{at}"), batch(vec![one.clone()]));
            assert_eq!(r["ok"], true, "round {round} step {at}: {r}");
        }
        assert_eq!(state(&whole), state(&turns), "round {round}: {steps:?}");
        assert_eq!(whole.content_revision() == 0, turns.content_revision() == 0, "round {round}: a batch that changes nothing is no revision");
    }
}

#[test]
fn a_batch_names_as_many_strokes_as_the_presented_listing_and_not_one_more() {
    let mut owner = owner_of(&document(1, seeds(), None));
    let before = state(&owner);
    let mut refused = |steps: usize| {
        let ops = (0..steps).map(|n| json!({"op":"delete","stableTarget":target("L1", 0, &format!("n{n}"))})).collect();
        send(&mut owner, &format!("many-{steps}"), batch(ops))["error"]["code"].clone()
    };
    assert_eq!(refused(16_384), "not_found", "every step is read and looked up");
    assert_eq!(refused(16_385), "invalid_request");
    assert_eq!((state(&owner), owner.history_depths()), (before, (0, 0)));
}

#[test]
fn a_batch_creates_a_thousand_strokes_in_order_as_one_undo() {
    // A stamp of a crowded pose: the document is not copied and its ids are not tried again for every stroke.
    let mut owner = owner_of(&document(1, vec![record_at("A", "L1", 0, "native-stroke:1:2"), record_at("A", "L1", 0, "native-stroke:1:04")], None));
    let before = state(&owner);
    let mut ops = vec![json!({"op":"create","record":record_at("A", "L1", 0, "")})];
    ops.extend((0..998).map(|_| json!({"op":"clone","stableTarget":target("L1", 0, "native-stroke:1:2"),"frame":0,"offset":[1.0, 2.0]})));
    ops.push(json!({"op":"copy","fromStep":0,"frame":1}));
    let r = send(&mut owner, "stamp", batch(ops));
    assert_eq!(r["ok"], true, "{r}");
    let ids: Vec<String> = (0..=1000).filter(|n| *n != 2).map(|n| format!("native-stroke:1:{n}")).collect();
    assert_eq!(r["result"]["strokeIds"], json!(ids), "the first free numbers of the revision, a name already taken left out");
    assert_eq!(objects(&state(&owner)).len(), 1002);
    assert_eq!(owner.history_depths(), (1, 0));
    owner.undo(1).unwrap();
    assert_eq!(state(&owner), before);
}

#[test]
fn deleting_a_thousand_pairs_dissolves_every_group_and_leaves_the_others() {
    let mut source = document(1, (0..2004).map(|n| record_at("A", "L1", 0, &format!("s-{n}"))).collect(), None);
    let entry = |n: usize| json!({"gid":format!("g-{n}"),"order":[format!("s-{}", 2 * n), format!("s-{}", 2 * n + 1)]});
    let members: Vec<Value> = (0..2004).map(|n| json!({"strokeId":format!("s-{n}"),"groupId":format!("g-{}", n / 2)})).collect();
    source["layers"][0]["groups"] = json!({"contextId":"scene-root","entries":(0..1002).map(entry).collect::<Vec<_>>(),"members":members});
    let mut owner = owner_of(&source);
    let r = send(&mut owner, "pairs", batch((0..2000).map(|n| step("delete", "L1", &format!("s-{n}"))).collect()));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(state(&owner)["layers"][0]["groups"]["entries"].as_array().unwrap().len(), 2);
    assert_eq!(objects(&state(&owner)).len(), 4);
}
