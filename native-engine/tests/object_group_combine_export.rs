//! Evidence defect 1 follow-up (#2108): the vector exporters write a combined group's result island, never nothing.
//! The islands are paint-plan `Dab` entries; the Rive exporter used to skip every `Dab`, so a combined group vanished
//! from the `.riv`. A result styled with a stroke or a gradient is, in Lottie and Rive, the dict
//! `applyCombinesToStrokes` writes from its style source's dict (#2357 parity: `lottieBuild` never refuses it); SVG
//! still refuses it with a combine reason.
use crate::export_job::native_vector_export::native_vector_export_lottie::{
    build_lottie, LottieSpec,
};
use crate::export_job::native_vector_export::native_vector_export_rive::{
    plan_rive, RiveSpec,
};
use crate::export_job::native_vector_export::native_vector_export_svg::{
    serialize_svg_frame, SvgExportError, SvgFrameSpec,
};
use serde_json::{json, Value};

#[path = "render_vector_support.rs"]
mod support;
use super::object_group_combine_render::grouped_of;
use support::*;

fn square(x: f64, y: f64, size: f64, rgba: [f64; 4], vector: Value) -> Value {
    let [r, g, b, a] = rgba;
    parts(
        true,
        &[[x, y], [x + size, y], [x + size, y + size], [x, y + size]],
        solid(r, g, b, a),
        vector,
    )
}

/// Big red square under a small blue one; the blue one (the style source) optionally carries a real stroke.
fn document(mode: &str, stroked: bool) -> Value {
    let blue_body = if stroked {
        body(json!({"stroke": solid(0., 0., 0., 1.), "hasRealStroke": true}))
    } else {
        body(json!({}))
    };
    grouped_of(
        vec![
            square(8., 8., 48., [1., 0., 0., 1.], body(json!({}))),
            square(24., 24., 16., [0., 0., 1., 1.], blue_body),
        ],
        Some(mode),
    )
}

fn rive_spec() -> RiveSpec {
    RiveSpec {
        start: 0,
        end: 0,
        fps: 24.into(),
        width: 64,
        height: 64,
        background: "#ffffff".into(),
        artboard_name: "A".into(),
    }
}

fn lottie_spec() -> LottieSpec {
    LottieSpec {
        start: 0,
        end: 0,
        fps: 24.into(),
        width: 64,
        height: 64,
        background: "#ffffff".into(),
        include_shadow_guides: false,
    }
}

#[test]
fn rive_writes_the_combined_result_and_the_loose_shape() {
    for mode in ["subtract", "unite", "intersect", "exclude"] {
        let snapshot = snapshot(&document(mode, false));
        let plan = plan_rive(&[plan_of(&snapshot)], &rive_spec()).expect("rive plan");
        // The group's result island and the ungrouped shape above it; the two members are not written.
        assert_eq!(plan.shapes.len(), 2, "{mode}: result island + loose shape");
    }
}

#[test]
fn lottie_writes_the_combined_result_and_the_loose_shape() {
    let snapshot = snapshot(&document("unite", false));
    let built = build_lottie(&[plan_of(&snapshot)], &lottie_spec()).expect("lottie");
    let layers = built["layers"].as_array().expect("layers");
    let shapes: usize = layers
        .iter()
        .map(|l| l["shapes"].as_array().map_or(0, Vec::len))
        .sum();
    assert!(shapes >= 2, "island + loose shape, got {shapes}");
}

/// The unite result island in a Lottie document: slot 0 (the loose shape above it is slot 1, first-on-top).
fn island_items(built: &Value) -> Vec<Value> {
    built["layers"][1]["shapes"][0]["it"].as_array().expect("island items").clone()
}

#[test]
fn a_stroked_combine_result_writes_fill_and_stroke_as_the_baseline_dict() {
    // `applyCombinesToStrokes`: a style source with a fill and a real stroke gives a dict filled with its fill and
    // stroked with its stroke at its width, with no cap or join of its own (butt and miter in `lottiePathLayer`).
    let snapshot = snapshot(&document("unite", true));
    let built = build_lottie(&[plan_of(&snapshot)], &lottie_spec()).expect("lottie writes the stroked island");
    let kinds = |items: &[Value]| items.iter().map(|i| i["ty"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let island = built["layers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["shapes"][0]["it"].as_array().unwrap().clone())
        .find(|items| kinds(items).contains(&"st".to_string()))
        .expect("a stroked island");
    assert_eq!(kinds(&island), ["sh", "st", "fl", "tr"]);
    assert_eq!(island[1]["c"]["k"], json!([0., 0., 0., 1]), "the source's stroke colour");
    assert_eq!(island[1]["w"]["k"], json!(3.0), "the source's stroke width");
    assert_eq!((island[1]["lc"].clone(), island[1]["lj"].clone()), (json!(1), json!(1)));
    assert_eq!(island[2]["c"]["k"], json!([0., 0., 1., 1]), "the source's fill");
    let rive = plan_rive(&[plan_of(&snapshot)], &rive_spec()).expect("rive plans the stroked island");
    assert_eq!(rive.shapes.len(), 2, "result island + loose shape");
    let paints = rive.shapes.iter().map(|s| s.paints.clone()).collect::<Vec<_>>();
    assert!(
        paints.iter().any(|p| p.as_array().is_some_and(|a| a.len() == 2 && a[0]["paintType"] == "stroke")),
        "the island is stroked then filled: {paints:?}"
    );
    let svg = serialize_svg_frame(&plan_of(&snapshot), SvgFrameSpec::new(64, 64, 1 << 20).unwrap());
    assert!(
        matches!(svg, Err(SvgExportError::Unsupported { reason, .. }) if reason.contains("combined group")),
        "svg: {:?}",
        svg.map(|_| ())
    );
}

#[test]
fn a_gradient_combine_result_writes_its_stored_fill_colour() {
    // The baseline dict keeps `fillColor` beside `fillGradient`, and `lottiePathLayer` writes that colour.
    let mut value = document("unite", false);
    for record in value["objects"].as_array_mut().unwrap() {
        if record["target"]["strokeId"] == "b" {
            record["vectorExt"] = json!({"fillGradient":{"kind":"linear","from":[0,0],"to":[32,0],
                "stops":[{"offset":0,"color":"#000000"},{"offset":1,"color":"#ffffff"}]}});
        }
    }
    let snapshot = snapshot(&value);
    let built = build_lottie(&[plan_of(&snapshot)], &lottie_spec()).expect("lottie writes the gradient island");
    let flat = build_lottie(&[plan_of(&self::snapshot(&document("unite", false)))], &lottie_spec()).unwrap();
    assert_eq!(island_items(&built)[1]["ty"], "fl");
    assert_eq!(island_items(&built)[1]["c"], island_items(&flat)[1]["c"], "the stored blue fill");
    assert!(plan_rive(&[plan_of(&snapshot)], &rive_spec()).is_ok(), "rive writes it too");
}
