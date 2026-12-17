//! #2372 stroke gradient along the path: the stored member (codec round trip, refusals, old documents) and the `strokeGradientAlongPath`
//! member of a `restyle` step (baseline 1065e9d8 timeline.js `applyStrokeGradAlongToSelection`): one revision and one history entry per
//! edit, exact undo, an edit of its own, and the records with no stroke to follow refused with nothing written.
use super::super::batch_style::{at, ribbon_doc};
use super::{apply, trio, undo_to};
use super::super::support::*;
use crate::object_codec::decode_storage_project;
use serde_json::{json, Value};

fn along(from: &str, to: &str) -> Value {
    json!({"from": from, "to": to})
}

#[test]
fn a_stored_stroke_gradient_round_trips_and_an_unreadable_colour_or_member_is_refused() {
    let mut doc = trio();
    doc["objects"][0]["vectorExt"] = json!({"strokeGradientAlongPath": along("#f00", "#0000ff80")});
    let owner = owner_of(&doc);
    assert_eq!(
        at(&owner, "s-a")["vectorExt"]["strokeGradientAlongPath"],
        along("#f00", "#0000ff80"),
        "stored as authored"
    );
    assert_eq!(state(&owner_of(&state(&owner))), state(&owner), "the saved document reopens unchanged");
    assert!(at(&owner_of(&trio()), "s-a").get("vectorExt").is_none(), "a document without the member decodes as before");
    for bad in [
        along("red", "#0000ff"),
        along("#ff00", "#0000ff"),
        json!({"from": "#ff0000"}),
        json!({"from": "#ff0000", "to": "#0000ff", "stops": 2}),
        json!(true),
    ] {
        let mut doc = trio();
        doc["objects"][0]["vectorExt"] = json!({ "strokeGradientAlongPath": bad.clone() });
        assert!(decode_storage_project(doc.to_string().as_bytes()).is_err(), "{bad} is refused");
    }
}

#[test]
fn the_gradient_turns_on_changes_an_end_and_turns_off_in_one_entry_each_and_undo_is_exact() {
    let mut owner = owner_of(&trio());
    let before = state(&owner);
    let on = apply(&mut owner, &["s-a", "s-b"], json!({"strokeGradientAlongPath": along("#ff0000", "#0000ff")}));
    assert_eq!(on["ok"], true, "{on}");
    assert_eq!(owner.history_depths(), (1, 0), "one edit over two records is one entry");
    for id in ["s-a", "s-b"] {
        assert_eq!(at(&owner, id)["vectorExt"]["strokeGradientAlongPath"], along("#ff0000", "#0000ff"));
    }
    let b = at(&owner, "s-b");
    let was = before["objects"][1].clone();
    assert_eq!((&b["fill"], &b["vector"]), (&was["fill"], &was["vector"]), "the flat paint and the stroke details stay as they were");
    assert_eq!(at(&owner, "s-c"), before["objects"][2], "an unnamed record is untouched");
    // The panel's From colour: the record keeps its own To.
    let edit = apply(&mut owner, &["s-a"], json!({"strokeGradientAlongPath": along("#00ff00", "#0000ff")}));
    assert_eq!(edit["ok"], true, "{edit}");
    assert_eq!(owner.history_depths(), (2, 0));
    assert_eq!(at(&owner, "s-a")["vectorExt"]["strokeGradientAlongPath"], along("#00ff00", "#0000ff"));
    let off = apply(&mut owner, &["s-a", "s-b"], json!({"strokeGradientAlongPath": null}));
    assert_eq!(off["ok"], true, "{off}");
    assert_eq!(owner.history_depths(), (3, 0));
    assert!(at(&owner, "s-a").get("vectorExt").is_none(), "the empty extension is dropped");
    assert_eq!(state(&owner)["objects"], before["objects"], "off is the record before the gradient");
    undo_to(&mut owner, 0);
    assert_eq!(state(&owner), before, "undo restores every record exactly");
    owner.redo(owner.content_revision()).unwrap();
    assert_eq!(at(&owner, "s-b")["vectorExt"]["strokeGradientAlongPath"], along("#ff0000", "#0000ff"), "redo replays the edit");
}

#[test]
fn the_gradient_edit_stands_alone_and_bad_values_or_a_ribbon_are_refused_with_nothing_written() {
    let mut owner = owner_of(&trio());
    let before = state(&owner);
    for style in [
        json!({"strokeGradientAlongPath": along("#ff0000", "#0000ff"), "stroke": "#00ff00"}),
        json!({"strokeGradientAlongPath": along("#ff0000", "#0000ff"), "cap": "round"}),
        json!({"strokeGradientAlongPath": along("#ff0000", "#0000ff"), "fillGradient": null}),
        json!({"strokeGradientAlongPath": along("#ff0000", "#0000ff"), "xformAnchorKey": "tl"}),
        json!({"strokeGradientAlongPath": along("#ff0000", "blue")}),
        json!({"strokeGradientAlongPath": {"from": "#ff0000"}}),
        json!({"strokeGradientAlongPath": true}),
    ] {
        let r = apply(&mut owner, &["s-a"], style.clone());
        assert_eq!(r["error"]["code"], "invalid_request", "{style}: {r}");
    }
    assert_eq!(state(&owner), before);
    let mut ribbon = ribbon_doc();
    let was = state(&ribbon);
    let r = apply(&mut ribbon, &["native-stroke:1:1"], json!({"strokeGradientAlongPath": along("#ff0000", "#0000ff")}));
    assert_eq!(r["error"]["code"], "unavailable", "a pressure ribbon is inked by its fill: {r}");
    assert_eq!(state(&ribbon), was);
}

#[test]
fn a_baseline_project_stroke_gradient_is_carried_over_and_an_unreadable_one_names_its_path() {
    use crate::history::legacy_project_import::convert_admitted;
    let project = |sg: Value| {
        json!({"version": 13, "totalFrames": 4, "layers": [{"name": "L", "frames": [{"isKeyframe": true, "strokes": [{
            "segments": [{"point": [0, 0]}, {"point": [40, 10]}], "closed": false, "strokeColor": "#000000", "hasRealStroke": true,
            "strokeGradientAlongPath": sg}]}]}]})
    };
    let converted = convert_admitted(project(along("#ff0000", "#0000ff")).to_string().as_bytes())
        .unwrap_or_else(|e| panic!("{}", e.message()));
    let wire: Value = serde_json::from_slice(&converted.project_file).unwrap();
    let record = &wire["drawing"]["objects"][0];
    assert_eq!(record["vectorExt"]["strokeGradientAlongPath"], along("#ff0000", "#0000ff"), "{record}");
    let refused = convert_admitted(project(along("#ff0000", "blue")).to_string().as_bytes()).err().expect("refused");
    assert_eq!(refused.path(), "layers[0].frames[0].strokes[0].strokeGradientAlongPath");
}
