//! #2371 Review view, slice 1: a baseline project whose strokes carry team-review tags (serP origin/main app.js:699-733)
//! is no longer refused or stripped. The tags land in `vectorExt.review` as serP wrote them, and the ghost keeps the
//! dimmed opacity the baseline stored, so it paints as the baseline showed it.
use super::unit_tests::*;
use serde_json::json;

#[test]
fn review_tags_are_carried_into_the_native_record_and_the_ghost_keeps_its_stored_opacity() {
    let mut owned = base_stroke();
    owned["strokeId"] = json!("st_1");
    owned["ownerId"] = json!("u_ana");
    owned["ownerName"] = json!("Ana");
    owned["ownerColor"] = json!("#4a9eff");
    owned["revisionParentId"] = json!("st_0");
    let mut ghost = base_stroke();
    ghost["strokeId"] = json!("st_0");
    ghost["opacity"] = json!(0.21);
    ghost["ownerId"] = json!("u_bo");
    ghost["isRevisionGhost"] = json!(true);
    ghost["revisionAction"] = json!("delete");
    ghost["preRevisionOpacity"] = json!(0.6);
    // serP never writes a falsy text: an empty owner name in an older file is the baseline absent.
    ghost["ownerName"] = json!("");
    let project = json!({"version": 13, "layers": [{"name": "L", "frames": [{"strokes": [owned, ghost], "isKeyframe": true}]}]});
    let converted = import(&project.to_string());
    assert!(
        !warnings(&converted).iter().any(|(path, _)| path.contains("owner") || path.contains("evision")),
        "nothing about review is dropped: {:?}",
        warnings(&converted)
    );
    let objects = file(&converted)["drawing"]["objects"].clone();
    let by_id = |id: &str| objects.as_array().unwrap().iter().find(|r| r["target"]["strokeId"] == id).unwrap().clone();
    assert_eq!(
        by_id("st_1")["vectorExt"],
        json!({"review": {"ownerId": "u_ana", "ownerName": "Ana", "ownerColor": "#4a9eff", "revisionParentId": "st_0"}})
    );
    let g = by_id("st_0");
    assert_eq!(
        g["vectorExt"],
        json!({"review": {"ownerId": "u_bo", "isRevisionGhost": true, "revisionAction": "delete", "preRevisionOpacity": 0.6}})
    );
    assert_eq!(g["vector"]["opacity"], json!(0.21), "the stored (already dimmed) opacity paints the ghost as the baseline did");
}

#[test]
fn a_review_tag_the_native_record_cannot_hold_refuses_at_its_own_path() {
    let mut stroke = base_stroke();
    stroke["revisionAction"] = json!("move");
    let mut project = plain(stroke);
    project["totalFrames"] = json!(4);
    // Plain conversion stores it; admission (the native codec) is what refuses, and names the baseline tag.
    let error = super::convert_admitted(project.to_string().as_bytes()).err().expect("refused");
    assert_eq!(error.path(), "layers[0].frames[0].strokes[0].revisionAction", "{}", error.message());
}

#[test]
fn the_refusal_names_the_invalid_tag_on_its_own_stroke_not_the_first_tag_present() {
    // An earlier stroke with valid owner tags, then one whose owner tag is fine but whose action is not.
    let mut owned = base_stroke();
    owned["strokeId"] = json!("st_1");
    owned["ownerId"] = json!("u_ana");
    let mut bad = base_stroke();
    bad["strokeId"] = json!("st_2");
    bad["ownerId"] = json!("u_bo");
    bad["isRevisionGhost"] = json!(true);
    bad["revisionAction"] = json!("move");
    let project = json!({"version": 13, "totalFrames": 4,
        "layers": [{"name": "L", "frames": [{"strokes": [owned, bad], "isKeyframe": true}]}]});
    let error = super::convert_admitted(project.to_string().as_bytes()).err().expect("refused");
    assert_eq!(error.path(), "layers[0].frames[0].strokes[1].revisionAction", "{}", error.message());
}
