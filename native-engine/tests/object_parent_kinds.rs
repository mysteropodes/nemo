//! Every kind of layer as a child and as a parent, against the baseline rule (`computeMotionMat` / `legacyParentChainMats`,
//! src/js/motion.js, and `buildSceneJson`, src/js/engine-bridge.js): a layer's Motion scales, turns, then moves everything it
//! draws about the centre of the bounds of its content plus its anchor; each ancestor then does the same about ITS content centre,
//! nearest first. A Null turns about its rest point, a layer that draws nothing (an empty drawing, a guide) about the origin.
//! The oracle never reads the engine's chain: it takes the points the scene draws with no Motion at all, moves them with the rule
//! above, and compares them with the points the scene draws for the posed document. The canvas box (`layerBounds`) and the hit-test
//! matrix of the same document must then map the same points to the same place.
use crate::object_render_scene::object_scene_producer_contour::batch::subselect;
use serde_json::json;

#[path = "object_parent_kinds_fixture.rs"]
mod fixture;
use fixture::{target, Doc, Drawn, Point, Pose, MOVED, OWN, POSED};

/// The point a layer of this kind turns about, from what it draws with no Motion.
fn centre(rest: &Drawn, layer: usize, kind: &str) -> Point {
    match kind {
        "null" | "folder" => [layer as f64 * 200. + 50., 55.],
        "guide" | "effect" | "widget" | "empty" => [0., 0.],
        _ => {
            let c = rest.bounds(layer).center();
            [c.x, c.y]
        }
    }
}
fn assert_points(what: &str, got: &[Point], want: &[Point]) {
    assert_eq!(got.len(), want.len(), "{what}: another set of points");
    for (g, w) in got.iter().zip(want) {
        assert!((g[0] - w[0]).abs() < 1e-6 && (g[1] - w[1]).abs() < 1e-6, "{what}: drawn at {g:?}, the baseline draws it at {w:?}");
    }
}
fn draws(child: &str) -> bool {
    !matches!(child, "null" | "folder" | "guide" | "effect" | "widget" | "empty")
}

/// C follows P, P moves, C has its own Motion too: C lands where the baseline puts it.
fn check(child: &str, parent: &str) {
    let spec = [("C", child, Some("P")), ("P", parent, None)];
    let what = format!("{child} following {parent}");
    let rest = Doc::of(&spec).draw().unwrap_or_else(|e| panic!("{what}, at rest: {e}"));
    let pivot = centre(&rest, 1, parent);
    for (name, pose) in [("moved", MOVED), ("posed", POSED)] {
        let drawn = Doc::of(&spec).pose("P", &pose).draw().unwrap_or_else(|e| panic!("{what}, parent {name}: {e}"));
        for at in 0..2 {
            let want: Vec<Point> = rest.points(at).into_iter().map(|p| pose.apply(pivot, p)).collect();
            assert_points(&format!("{what}, parent {name}, layer {at}"), &drawn.points(at), &want);
        }
    }
    if !draws(child) {
        return;
    }
    let both = Doc::of(&spec).pose("C", &OWN).pose("P", &POSED);
    let drawn = both.draw().unwrap_or_else(|e| panic!("{what}, both posed: {e}"));
    let own = centre(&rest, 0, child);
    let want: Vec<Point> = rest.points(0).into_iter().map(|p| POSED.apply(pivot, OWN.apply(own, p))).collect();
    assert_points(&format!("{what}, both posed"), &drawn.points(0), &want);
    hit_test_agrees(&what, &drawn, |p| POSED.apply(pivot, OWN.apply(own, p)));
    let turned = Doc::of(&spec).pose("C", &OWN).pose("P", &POSED).box_affine();
    if parent.contains("text") {
        // Glyph bounds are the render scene's: the box read says so instead of drawing the box where the child is not.
        assert!(turned.is_err(), "{what}: a box about a guessed Text pivot");
    } else {
        box_agrees(&what, &turned.unwrap_or_else(|e| panic!("{what}, box: {e}")), |p| POSED.apply(pivot, p));
    }
    // A parent that only moves needs no pivot at all, its Text included.
    let moved = Doc::of(&spec).pose("P", &MOVED).box_affine().unwrap_or_else(|e| panic!("{what}, box of a moved parent: {e}"));
    box_agrees(&what, &moved, |p| MOVED.apply(pivot, p));
}

/// The map `layerBounds` draws and drags the child's box through is the one its ancestors apply to the drawing.
fn box_agrees(what: &str, m: &[f64; 6], want: impl Fn(Point) -> Point) {
    for p in [[0., 0.], [40., 70.], [120., 15.]] {
        assert_points(&format!("{what}, box"), &[mapped(m, p)], &[want(p)]);
    }
}
fn mapped(m: &[f64; 6], p: Point) -> Point {
    [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]
}

/// The hit-test listing maps a stored point to where the frame draws it.
fn hit_test_agrees(what: &str, drawn: &Drawn, want: impl Fn(Point) -> Point) {
    let chains = &drawn.scene.texts.parent_chains;
    let items = drawn.packet.raster_records().any(|r| r.layer_index() == 0) || drawn.packet.text_records().any(|r| r.layer_index() == 0);
    if drawn.packet.records().all(|r| r.source_layer_index() != 0) && !items {
        return; // A placed component lists nothing of its own.
    }
    let (_, m) = if items {
        subselect::hit_matrices_posed(&drawn.packet, 0, chains)
    } else {
        subselect::matrices_hit_posed(&drawn.packet, 0, Some(chains))
    }
    .unwrap_or_else(|e| panic!("{what}, hit test: {e}"));
    for p in [[0., 0.], [40., 70.], [120., 15.]] {
        assert_points(&format!("{what}, hit test"), &[mapped(&m, p)], &[want(p)]);
    }
}

const COMPONENTS: [&str; 3] = ["component", "imagecomponent", "textcomponent"];

#[test]
fn layers_follow_a_placed_component_about_the_centre_of_what_it_places() {
    for parent in COMPONENTS {
        for child in ["vector", "vector+vector", "dabbed", "image", "text"] {
            check(child, parent);
        }
    }
}
#[test]
fn a_placed_component_follows_its_parent() {
    for child in COMPONENTS {
        for parent in ["null", "folder", "empty", "vector", "dabbed", "image", "vector+image", "component", "textcomponent"] {
            check(child, parent);
        }
    }
}
/// A Null between a component and a drawing: the chain keeps going through it.
#[test]
fn a_drawing_follows_a_null_that_follows_a_component() {
    let spec = [("C", "vector", Some("N")), ("N", "null", Some("P")), ("P", "imagecomponent", None)];
    let rest = Doc::of(&spec).draw().unwrap();
    let (n, p) = (centre(&rest, 1, "null"), centre(&rest, 2, "imagecomponent"));
    let drawn = Doc::of(&spec).pose("N", &OWN).pose("P", &POSED).draw().unwrap();
    let want: Vec<Point> = rest.points(0).into_iter().map(|q| POSED.apply(p, OWN.apply(n, q))).collect();
    assert_points("vector following null following component", &drawn.points(0), &want);
}
/// The child is painted with its parents' opacity, and a component's own opacity reaches what follows it.
#[test]
fn a_component_and_its_children_multiply_their_parents_opacity() {
    let half = Pose { opacity: 50., ..MOVED };
    let drawn = Doc::of(&[("C", "vector", Some("P")), ("P", "component", None)]).pose("P", &half).draw().unwrap();
    assert_eq!(drawn.scene.entries().next().unwrap().layer_opacity(), 0.5, "the drawing");
    let drawn = Doc::of(&[("C", "imagecomponent", Some("P")), ("P", "vector", None)]).pose("P", &half).pose("C", &half).draw().unwrap();
    assert_eq!(drawn.scene.rasters[0].source.opacity, 0.25, "the image a component places");
    assert_eq!(drawn.scene.components.paints[0].dab_opacity, 0.25, "the dabs of a placed contour");
}
/// An instance that places nothing at the frame still poses its children, about the origin of its empty bounds.
#[test]
fn a_component_at_rest_costs_no_second_evaluation_and_a_hidden_one_turns_about_the_origin() {
    let spec = [("C", "vector", Some("P")), ("P", "component", None)];
    let rest = Doc::of(&spec).draw().unwrap();
    assert!(rest.scene.texts.parent_chains.components().is_none(), "nothing turns about it");
    let mut doc = Doc::of(&spec).pose("P", &POSED);
    doc.layers[1]["visible"] = json!(false);
    let want: Vec<Point> = rest.points(0).into_iter().map(|p| POSED.apply([0., 0.], p)).collect();
    assert_points("vector following a hidden component", &doc.draw().unwrap().points(0), &want);
}
