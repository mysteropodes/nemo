//! #2372 stroke gradient along the path, at the scene level (no GPU here): the stored member reaches the item style with the opacity folded
//! as `cssColorToRgba` folds it, the pieces follow the baseline rule (engine-bridge.js buildSceneJson: 20 samples per segment, piece count
//! `clamp(round(length / 40), 6, 48)`, colour at the middle of each span), and the one paint body draws only those pieces.
use super::super::rows::document;
use super::super::{prepare_item, PreparedItem};
use super::{mix, pieces, polyline};
use crate::evaluation::object_scene_style_kernels::object_scene_style_item::style_of_record;
use crate::evaluation::object_scene_style_kernels::object_scene_style_paint::SceneSolid;
use serde_json::{json, Value};
use vello::kurbo::{Affine, BezPath, Point};
use vello::peniko::Color;
use vello::Scene;

fn record(along: Option<Value>, opacity: f64) -> Value {
    let seg = |x: f64, y: f64| json!({"point":{"x":x,"y":y},"handleIn":{"x":0.0,"y":0.0},"handleOut":{"x":0.0,"y":0.0}});
    let mut r = json!({"schemaVersion":1,"family":"editable-vector-path",
        "target":{"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},"layerUid":"L1","strokeId":"s1"},
        "geometry":{"kind":"cubic-path","closed":true,"coordinateSpace":"document-world","handleSpace":"relative",
            "segments":[seg(0.0, 0.0), seg(100.0, 0.0), seg(100.0, 100.0)]},
        "fill":{"kind":"solid","r":0.0,"g":1.0,"b":0.0,"a":1.0},
        "vector":{"stroke":{"kind":"solid","r":0.0,"g":0.0,"b":0.0,"a":1.0},"hasRealStroke":true,"strokeWidth":4.0,
            "strokeCap":"round","strokeJoin":"miter","dashArray":[5.0, 3.0],"opacity":opacity}});
    if let Some(a) = along {
        r["vectorExt"] = json!({ "strokeGradientAlongPath": a });
    }
    r
}

fn prepared(r: &Value) -> PreparedItem {
    let doc = document(vec![r.clone()]);
    prepare_item(&style_of_record(&doc.objects()[0]).expect("style")).expect("prepared")
}

fn line(length: f64) -> BezPath {
    let mut path = BezPath::new();
    path.move_to((0.0, 0.0));
    path.curve_to((0.0, 0.0), (length, 0.0), (length, 0.0));
    path
}

fn drawn(item: &PreparedItem, path: &BezPath) -> u32 {
    let mut scene = Scene::new();
    item.draw(&mut scene, Affine::IDENTITY, path);
    scene.encoding().n_paths
}

#[test]
fn the_stored_ends_reach_the_item_style_with_the_item_opacity_folded_into_each_alpha() {
    let doc = document(vec![record(Some(json!({"from": "#f00", "to": "#0000ff80"})), 0.5)]);
    let style = style_of_record(&doc.objects()[0]).expect("style");
    let ends = style.stroke.expect("stroke").along.expect("along");
    let solid = |r: f64, g: f64, b: f64, a: f64| {
        SceneSolid::from_fill(&crate::object_document::SolidFill {
            kind: "solid".into(),
            r: serde_json::Number::from_f64(r).unwrap(),
            g: serde_json::Number::from_f64(g).unwrap(),
            b: serde_json::Number::from_f64(b).unwrap(),
            a: serde_json::Number::from_f64(a).unwrap(),
        })
        .unwrap()
    };
    assert_eq!(ends, [solid(1.0, 0.0, 0.0, 0.5), solid(0.0, 0.0, 1.0, 128.0 / 255.0 * 0.5)]);
    let plain = document(vec![record(None, 1.0)]);
    assert!(style_of_record(&plain.objects()[0]).unwrap().stroke.unwrap().along.is_none());
}

#[test]
fn pieces_follow_the_baseline_count_spans_and_colour_positions() {
    // 20 samples per segment after the first point.
    assert_eq!(polyline(&line(400.0)).len(), 21);
    let p = pieces(&line(400.0));
    assert_eq!(p.len(), 10, "round(400 / 40)");
    let near = |a: Point, b: Point| (a - b).hypot() < 1e-6;
    assert!(near(p[0].0, Point::new(0.0, 0.0)) && near(p[0].1, Point::new(40.0, 0.0)), "{:?}", p[0]);
    assert!(near(p[9].1, Point::new(400.0, 0.0)), "the last piece ends at the path's end");
    assert_eq!(p[0].2, 0.05, "colour at the middle of the first span");
    assert_eq!(p[9].2, 0.95);
    assert_eq!(pieces(&line(100.0)).len(), 6, "at least six pieces");
    assert_eq!(pieces(&line(4000.0)).len(), 48, "at most forty-eight pieces");
    assert!(pieces(&line(0.0)).is_empty(), "a path of no length has no pieces");
    let ends = [Color::new([1.0, 0.0, 0.0, 1.0]), Color::new([0.0, 0.0, 1.0, 0.5])];
    assert_eq!(mix(&ends, 0.25).components, [0.75, 0.0, 0.25, 0.875]);
}

#[test]
fn only_the_pieces_are_painted_and_a_path_without_length_draws_as_before() {
    let plain = prepared(&record(None, 1.0));
    let graded = prepared(&record(Some(json!({"from": "#ff0000", "to": "#0000ff"})), 1.0));
    let path = line(400.0);
    assert_eq!(drawn(&plain, &path), 2, "fill and stroke");
    assert_eq!(drawn(&graded, &path), 10, "ten pieces, no fill and no flat stroke");
    assert_eq!(drawn(&graded, &line(0.0)), drawn(&plain, &line(0.0)), "the baseline kept the flat item for a path of no length");
    let mut scene = Scene::new();
    graded.draw_outline(&mut scene, Affine::IDENTITY, &path, 1.0);
    assert_eq!(scene.encoding().n_paths, 10, "the Current frame outline keeps the pieces, as the baseline's outline kept the stroke");
}
