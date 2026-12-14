//! #2372: a baseline project with renamed shapes (`ld.shapeNames`, written by `exportJSON` at 382eb0d9) imports with its
//! names, which save, reopen and take a native rename like any other. The table is the baseline's own shape: an object of
//! stroke ids to names on the layer.
use super::*;
use crate::history::NativeObjectHistory;
use serde_json::{json, Value};

fn named(names: Value) -> Value {
    let mut doc: Value = serde_json::from_str(MEDIA).unwrap();
    doc["layers"][0]["shapeNames"] = names;
    doc
}

#[test]
fn renamed_shapes_import_with_their_names_and_keep_them_across_save_reopen_and_a_rename() {
    // Stroke ids are kept as stored, so each name still names its shape; a name for an id the layer no longer holds is
    // kept too, as the baseline keeps it.
    let converted = import(&named(json!({"s_a": "Left eye", "s_shape": "Box", "s_gone": "Old"})).to_string());
    let wire = file(&converted);
    assert_eq!(
        wire["drawing"]["layers"][0]["shapeNames"],
        json!({"s_a": "Left eye", "s_gone": "Old", "s_shape": "Box"})
    );
    assert!(wire["drawing"]["layers"][1].get("shapeNames").is_none());
    assert!(converted.report.warnings.iter().all(|w| !w.path.contains("shapeNames")));
    let mut owner = NativeObjectHistory::from_project_file("named", &converted.project_file).unwrap();
    let first = saved(&owner);
    let reopened = NativeObjectHistory::from_project_file("named-2", &first).unwrap();
    assert_eq!(saved(&reopened), first, "save -> reopen -> save is byte identical");
    let payload = json!({"command": "object.shape.rename", "layerUid": "ly_ink", "contextId": "scene-root",
        "strokeId": "s_b", "name": "Right eye"});
    let prepared = owner.prepare_shape_rename_json(payload.to_string().as_bytes()).unwrap();
    let edited = owner.commit_group_edit(prepared).unwrap();
    let wire: Value = serde_json::from_slice(&saved(&owner)).unwrap();
    assert_eq!(
        wire["drawing"]["layers"][0]["shapeNames"],
        json!({"s_a": "Left eye", "s_b": "Right eye", "s_gone": "Old", "s_shape": "Box"})
    );
    owner.undo(edited).unwrap();
    assert_eq!(saved(&owner), first, "undo restores the imported names exactly");
}

#[test]
fn a_name_the_native_table_cannot_hold_is_dropped_and_reported_never_refused() {
    let converted = import(
        &named(json!({"s_a": "Eye", "s_b": 3, "s_fill": "", "s_mask": "a\nb", "s_tex": "n".repeat(257)})).to_string(),
    );
    let wire = file(&converted);
    assert_eq!(wire["drawing"]["layers"][0]["shapeNames"], json!({"s_a": "Eye"}));
    for id in ["s_b", "s_mask", "s_tex"] {
        assert!(
            converted
                .report
                .warnings
                .iter()
                .any(|w| w.path == format!("layers[0].shapeNames.{id}") && w.code == "shape_name_dropped"),
            "{id}"
        );
    }
    // An empty name is what the baseline showed as the automatic label: dropped without a warning.
    assert!(converted.report.warnings.iter().all(|w| !w.path.ends_with("shapeNames.s_fill")));
    let odd = file(&import(&named(json!(["Eye"])).to_string()));
    assert!(odd["drawing"]["layers"][0].get("shapeNames").is_none());
    let none = file(&import(&named(json!({"s_b": 0})).to_string()));
    assert!(none["drawing"]["layers"][0].get("shapeNames").is_none());
}
