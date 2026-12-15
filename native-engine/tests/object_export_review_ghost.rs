//! #2371: a team-review ghost stays on screen but never reaches an output (baseline export.js:72 and 1122, and the raster
//! readback's `excludeGhosts`, engine-bridge.js:4466). The file walkers (SVG, Lottie, Rive) are checked on their output;
//! the raster PNG/video paths read the witness predicate, checked here on an export and a viewport witness.
use crate::export_job::native_vector_export::native_vector_export_lottie::{build_lottie, LottieSpec};
use crate::export_job::native_vector_export::native_vector_export_rive::{plan_rive, RiveSpec};
use crate::export_job::native_vector_export::native_vector_export_svg::{serialize_svg_frame, SvgFrameSpec};
use crate::object_render_scene::viewport_checker::review_ghost::{exported_entries, is_review_ghost};
use crate::object_render_scene::{
    ordered_entries, prepare_object_composition, prepare_object_viewport_composition, ObjectPaintPlan,
};
use serde_json::{json, Value};

#[path = "render_vector_support.rs"]
mod support;
use support::*;

fn square(x: f64, rgba: [f64; 4]) -> Value {
    let [r, g, b, a] = rgba;
    parts(true, &[[x, 8.], [x + 16., 8.], [x + 16., 24.], [x, 24.]], solid(r, g, b, a), body(json!({})))
}

/// A red square and a blue one beside it; `ghost` makes the blue one the frozen review copy of a deleted stroke.
fn document(ghost: bool) -> Value {
    let mut blue = square(32., [0., 0., 1., 1.]);
    if ghost {
        blue["vectorExt"] = json!({"review": {"ownerId": "u_bo", "isRevisionGhost": true, "revisionAction": "delete",
            "preRevisionOpacity": 1}});
    } else {
        // Owner tags alone never hide anything.
        blue["vectorExt"] = json!({"review": {"ownerId": "u_bo", "ownerName": "Bo"}});
    }
    scene_doc(&[square(8., [1., 0., 0., 1.]), blue])
}

/// The red square (stroke `a`) as a LEGACY closed solid fill, the only record family SVG admits.
fn to_legacy(value: &mut Value) {
    let red = value["objects"].as_array_mut().unwrap().iter_mut().find(|r| r["target"]["strokeId"] == "a").unwrap();
    red["family"] = json!("closed-solid-fill-cubic-path");
    red.as_object_mut().unwrap().remove("vector");
}

fn lottie_shapes(plan: &ObjectPaintPlan) -> usize {
    let spec = LottieSpec {
        start: 0,
        end: 0,
        fps: 24.into(),
        width: 64,
        height: 64,
        background: "#ffffff".into(),
        include_shadow_guides: false,
    };
    let built = build_lottie(std::slice::from_ref(plan), &spec).expect("lottie");
    built["layers"].as_array().expect("layers").iter().map(|l| l["shapes"].as_array().map_or(0, Vec::len)).sum()
}

fn rive_shapes(plan: &ObjectPaintPlan) -> usize {
    let spec = RiveSpec {
        start: 0,
        end: 0,
        fps: 24.into(),
        width: 64,
        height: 64,
        background: "#ffffff".into(),
        artboard_name: "A".into(),
    };
    plan_rive(std::slice::from_ref(plan), &spec).expect("rive").shapes.len()
}

fn svg_paths(plan: &ObjectPaintPlan) -> (usize, String) {
    let frame = serialize_svg_frame(plan, SvgFrameSpec::new(64, 64, 1 << 20).unwrap()).expect("svg");
    (frame.path_count, String::from_utf8(frame.bytes).unwrap())
}

#[test]
fn every_file_export_leaves_the_review_ghost_out_and_keeps_an_owned_stroke() {
    let owned = snapshot(&document(false));
    let owned = plan_of(&owned);
    let ghosted = snapshot(&document(true));
    let ghosted = plan_of(&ghosted);
    // The ghost is still in the frame's paint order: only the outputs leave it out.
    assert_eq!(ordered_entries(&ghosted).count(), 2);
    assert_eq!(ordered_entries(&ghosted).filter(is_review_ghost).count(), 1);
    assert_eq!(exported_entries(&ghosted).count(), 1);
    assert_eq!(exported_entries(&owned).count(), 2, "owner tags alone are artwork");

    // SVG admits only the legacy closed fill, so any vector record refuses the frame; a ghost no longer does.
    let mut legacy = document(true);
    to_legacy(&mut legacy);
    let legacy_snapshot = snapshot(&legacy);
    let (paths, text) = svg_paths(&plan_of(&legacy_snapshot));
    assert_eq!(paths, 1, "svg: only the red square");
    assert!(text.contains("<path"), "{text}");
    let mut owned_legacy = document(false);
    to_legacy(&mut owned_legacy);
    let owned_snapshot = snapshot(&owned_legacy);
    let refused = serialize_svg_frame(&plan_of(&owned_snapshot), SvgFrameSpec::new(64, 64, 1 << 20).unwrap());
    assert!(refused.is_err(), "an owned vector stroke is still refused by SVG, as before");
    assert_eq!((lottie_shapes(&ghosted), lottie_shapes(&owned)), (1, 2), "lottie");
    assert_eq!((rive_shapes(&ghosted), rive_shapes(&owned)), (1, 2), "rive");
}

#[test]
fn a_raster_export_witness_skips_ghosts_and_the_viewport_keeps_them() {
    let snapshot = snapshot(&document(true));
    let plan = plan_of(&snapshot);
    let export = prepare_object_composition(&plan, &selector(&snapshot, 0)).expect("export witness");
    assert!(export.skips_review_ghosts(), "PNG/video readback: excludeGhosts");
    let viewport = prepare_object_viewport_composition(&plan, &selector(&snapshot, 0), None).expect("viewport");
    assert!(!viewport.skips_review_ghosts(), "the reviewer still sees the ghost on the canvas");
}
