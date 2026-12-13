//! #2372 PAL-REPLACE across frames: `object.vector.recolour` replaces one colour on every stored frame of the listed layers as ONE
//! revision and ONE undo entry (baseline palette-panel.js `replaceAcrossFrames`: fill, stroke, preTextureStroke and gradient stops of
//! every stored stroke of the scope's layers, the glyph fill of a text block; each rewritten place counts once).
use super::super::support::*;
use crate::history::NativeObjectHistory;
use serde_json::{json, Value};

fn recolour(layers: &[&str], from: &str, to: &str) -> Value {
    json!({"command":"object.vector.recolour","recolour":{"contextId":"scene-root","layerUids":layers,"from":from,"to":to}})
}
fn at<'a>(state: &'a Value, id: &str) -> &'a Value {
    objects(state).iter().find(|r| r["target"]["strokeId"] == id).unwrap()
}
fn hex(paint: &Value) -> String {
    let byte = |k: &str| (paint[k].as_f64().unwrap() * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}{:02x}", byte("r"), byte("g"), byte("b"), byte("a"))
}
/// B (fill #11223380, stroke #445566) on L1 at frames 0 and 10, D2 (fill #00ff00, stroke #ff00aa) on L1 at frame 5, B on L2 at 0.
fn frames() -> Value {
    document(1, vec![record_at("B", "L1", 0, "b0"), record_at("D2", "L1", 5, "d5"), record_at("B", "L1", 10, "b10"), record_at("B", "L2", 0, "l2")], None)
}
fn refused(owner: &mut NativeObjectHistory, payload: Value, code: &str) {
    let before = (state(owner), owner.history_depths(), owner.content_revision());
    let r = send(owner, &format!("refused-{}", payload.to_string().len()), payload.clone());
    assert_eq!(r["ok"], false, "{payload} -> {r}");
    assert_eq!(r["error"]["code"], code, "{payload} -> {r}");
    assert_eq!((state(owner), owner.history_depths(), owner.content_revision()), before, "nothing written for {payload}");
}

#[test]
fn every_stored_frame_of_the_layer_is_recoloured_in_one_revision_and_one_exact_undo() {
    let mut owner = owner_of(&frames());
    let before = state(&owner);
    let r = send(&mut owner, "layer", recolour(&["L1"], "#445566", "#abcdef"));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["result"], json!({"applied":true,"historyEntriesAdded":1,"operation":"recolour","strokeId":"L1","recoloured":2}));
    assert_eq!((owner.history_depths(), owner.content_revision()), ((1, 0), 1), "one entry, one revision");
    let after = state(&owner);
    for id in ["b0", "b10"] {
        assert_eq!(hex(&at(&after, id)["vector"]["stroke"]), "#abcdefff", "{id} stroke on its own frame");
        assert_eq!(at(&after, id)["fill"], at(&before, id)["fill"], "{id} fill is another colour");
    }
    assert_eq!(at(&after, "d5"), at(&before, "d5"), "a frame without the colour is untouched");
    assert_eq!(at(&after, "l2"), at(&before, "l2"), "a layer outside the scope is untouched");
    owner.undo(1).unwrap();
    assert_eq!(state(&owner), before, "one undo restores every frame");
    owner.redo(2).unwrap();
    assert_eq!(state(&owner), after);
}

#[test]
fn the_selected_layers_scope_lists_several_layers_and_fill_and_stroke_both_count() {
    let mut owner = owner_of(&frames());
    let r = send(&mut owner, "both", recolour(&["L1", "L2"], "#445566", "#000000"));
    assert_eq!(r["result"]["recoloured"], 3, "{r}");
    let r = send(&mut owner, "fill", recolour(&["L1"], "#00FF00", "#ff0000"));
    assert_eq!(r["result"]["recoloured"], 1, "a fill match, upper-case source accepted: {r}");
    let after = state(&owner);
    assert_eq!(hex(&at(&after, "l2")["vector"]["stroke"]), "#000000ff");
    assert_eq!(hex(&at(&after, "d5")["fill"]), "#ff0000ff");
    assert_eq!(hex(&at(&after, "d5")["vector"]["stroke"]), "#ff00aaff", "the stroke of another colour stays");
    assert_eq!(owner.history_depths(), (2, 0));
}

#[test]
fn the_alpha_byte_is_part_of_the_colour_and_an_opaque_byte_is_the_same_colour() {
    let mut owner = owner_of(&frames());
    let r = send(&mut owner, "no-alpha", recolour(&["L1"], "#112233", "#ffffff"));
    assert_eq!((r["result"]["applied"].clone(), r["result"]["recoloured"].clone()), (json!(false), json!(0)), "#112233 is not #11223380: {r}");
    let r = send(&mut owner, "alpha", recolour(&["L1"], "#11223380", "#ffffff40"));
    assert_eq!(r["result"]["recoloured"], 2, "{r}");
    assert_eq!(hex(&at(&state(&owner), "b10")["fill"]), "#ffffff40", "the target alpha is stored");
    let r = send(&mut owner, "opaque", recolour(&["L1"], "#445566FF", "#010203"));
    assert_eq!(r["result"]["recoloured"], 2, "#445566ff is #445566: {r}");
}

#[test]
fn a_colour_not_present_or_the_same_colour_writes_nothing_and_adds_no_history() {
    let mut owner = owner_of(&frames());
    let before = state(&owner);
    for (n, (from, to)) in [("#123456", "#654321"), ("#445566", "#445566ff")].into_iter().enumerate() {
        let r = send(&mut owner, &format!("none-{n}"), recolour(&["L1", "L2"], from, to));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["result"], json!({"applied":false,"historyEntriesAdded":0,"operation":"recolour","strokeId":"L1","recoloured":0}));
        assert_eq!((state(&owner), owner.history_depths(), owner.content_revision()), (before.clone(), (0, 0), 0));
    }
}

#[test]
fn a_locked_layer_refuses_the_whole_command_and_a_hidden_layer_is_recoloured() {
    let mut locked = frames();
    locked["layers"][1]["locked"] = json!(true);
    let mut owner = owner_of(&locked);
    refused(&mut owner, recolour(&["L1", "L2"], "#445566", "#000000"), "unavailable");
    let mut hidden = frames();
    hidden["layers"][1]["visible"] = json!(false);
    let mut owner = owner_of(&hidden);
    let r = send(&mut owner, "hidden", recolour(&["L2"], "#445566", "#000000"));
    assert_eq!(r["result"]["recoloured"], 1, "{r}");
}

#[test]
fn gradient_stops_the_remembered_texture_stroke_and_a_text_block_count_and_a_mask_is_left_alone() {
    let mut gradient = record_at("C", "L1", 0, "grad");
    gradient["vectorExt"] = json!({"fillGradient":{"kind":"linear","from":[0,5],"to":[10,5],"stops":[{"offset":0,"color":"#ff0000"},{"offset":1,"color":"#FF0000FF"}]}});
    let mut texture = record_at("A", "L1", 3, "tex");
    texture["vectorExt"] = json!({"brushTexture":{"brushGroupId":"g","brushTexturePreset":"charcoal-pencil","preTextureOpacity":1,"preTextureStroke":"#ff0000","strokeSeed":1}});
    let mut mask = record_at("D2", "L1", 4, "mask");
    mask["fill"] = json!({"kind":"solid","r":1,"g":0,"b":0,"a":1});
    mask["vectorExt"] = json!({"isMask":true});
    let mut doc = document(1, vec![gradient, texture, mask], None);
    doc["items"] = json!({"text":[{"target":target("L1", 7, "txt"),"block":{"text":"Hi","font":{"kind":"bundled","fontKey":"Roboto-Regular"},"size":24,
        "color":"#ff0000","align":"left","fixedWidth":200,"letterSpacing":2,"anchorTopLeft":{"x":10,"y":20}}}]});
    let mut owner = owner_of(&doc);
    let before = state(&owner);
    let r = send(&mut owner, "places", recolour(&["L1"], "#ff0000", "#00ff00"));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["result"]["recoloured"], 4, "two stops, one remembered stroke, one text block: {r}");
    let after = state(&owner);
    let stops = &at(&after, "grad")["vectorExt"]["fillGradient"]["stops"];
    assert_eq!((stops[0]["color"].clone(), stops[1]["color"].clone()), (json!("#00ff00"), json!("#00ff00")));
    assert_eq!(at(&after, "tex")["vectorExt"]["brushTexture"]["preTextureStroke"], "#00ff00");
    assert_eq!(after["items"]["text"][0]["block"]["color"], "#00ff00");
    assert_eq!(at(&after, "mask"), at(&before, "mask"), "a mask's paint is never shown and is not recoloured");
    owner.undo(1).unwrap();
    assert_eq!(state(&owner), before);
}

#[test]
fn malformed_requests_are_refused_before_anything_is_written() {
    let mut owner = owner_of(&frames());
    let many: Vec<String> = (0..65).map(|n| format!("L{n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    for payload in [
        recolour(&[], "#445566", "#000000"),
        recolour(&many, "#445566", "#000000"),
        recolour(&["L1", "L1"], "#445566", "#000000"),
        recolour(&["L1"], "445566", "#000000"),
        recolour(&["L1"], "#445566", "#abc"),
        json!({"command":"object.vector.recolour","recolour":{"contextId":"scene-root","layerUids":["L1"],"from":"#445566","to":"#000000","frame":0}}),
        json!({"command":"object.vector.recolour"}),
        json!({"command":"object.vector.batch","recolour":{"contextId":"scene-root","layerUids":["L1"],"from":"#445566","to":"#000000"}}),
        json!({"command":"object.vector.recolour","recolour":{"contextId":"scene-root","layerUids":["L1"],"from":"#445566","to":"#000000"},"keyframe":"copy"}),
    ] {
        refused(&mut owner, payload, "invalid_request");
    }
    refused(&mut owner, recolour(&["L1", "nope"], "#445566", "#000000"), "not_found");
}
