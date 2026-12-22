//! The Motion of a duplicated layer against the baseline: `getEffectiveStrokesRendered` expands the copies first, then
//! `buildSceneJson` moves them all with the layer's Motion about the centre of the bounds of ALL of them (`userLayers[i].bounds`).
use serde_json::{json, Value};

#[allow(dead_code)]
#[path = "object_parent_kinds_fixture.rs"]
mod fixture;
use fixture::{inked_later, Doc, Drawn, Point, Pose, MOVED, OWN, POSED};

/// Four copies of the 100 by 60 rectangle at (0, 20), 30 px apart: they cover (0, 20) to (130, 110).
const CENTRE: Point = [65., 65.];
fn close(what: &str, got: Point, want: Point) {
    assert!((got[0] - want[0]).abs() < 1e-6 && (got[1] - want[1]).abs() < 1e-6, "{what}: drawn at {got:?}, the baseline draws it at {want:?}");
}
/// The top left corner of each copy, in paint order.
fn corners(drawn: &Drawn, layer: usize) -> Vec<Point> {
    let paints = drawn.scene.duplicators.paints.iter().filter(|p| p.layer_index == layer);
    paints.map(|p| p.path.elements()[0].end_point().map(|p| [p.x, p.y]).unwrap()).collect()
}
fn posed(what: &str, doc: &Doc, layer: usize, want: impl Fn(Point) -> Point) -> Drawn {
    let drawn = doc.draw().unwrap_or_else(|e| panic!("{what}: {e}"));
    let got = corners(&drawn, layer);
    assert_eq!(got.len(), 4, "{what}");
    for (got, rest) in got.into_iter().zip([[0., 20.], [30., 20.], [0., 50.], [30., 50.]]) {
        close(what, got, want(rest));
    }
    drawn
}
fn colour(drawn: &Drawn) -> Vec<f64> {
    drawn.scene.duplicators.paints.iter().map(|p| p.svg_rgba.unwrap()[3]).collect()
}

#[test]
fn the_copies_turn_about_the_centre_of_all_of_them() {
    let doc = || Doc::of(&[("C", "copied", None)]);
    posed("at rest", &doc(), 0, |p| p);
    for (name, pose) in [("moved", MOVED), ("posed", POSED), ("own", OWN)] {
        posed(name, &doc().pose("C", &pose), 0, |p| pose.apply(CENTRE, p));
    }
    // A quarter turn of the whole grid, worked out by hand: (0, 20) lands at (110, 0).
    let turn = Pose { position: [0., 0.], anchor: [0., 0.], rotation: 90., scale: [100., 100.], opacity: 100. };
    close("a quarter turn", corners(&doc().pose("C", &turn).draw().unwrap(), 0)[0], [110., 0.]);
    // The box to drag is around all the copies, before the layer's own Motion.
    let owner = doc().pose("C", &turn).owner();
    let pin = owner.acquire_snapshot(0).unwrap();
    let bounds = crate::object_snapshot::object_parent_pivot_read::layer_gizmo_bounds(&pin, "scene-root", "C", 0).unwrap();
    close("the box", [bounds[0], bounds[1]], [0., 20.]);
    close("the box", [bounds[2], bounds[3]], [130., 110.]);
}

#[test]
fn keyed_and_expressed_motion_reach_the_copies() {
    let keyed = |properties: Value| {
        let mut doc = Doc::of(&[("C", "copied", None)]);
        doc.holders.push(json!({"target":{"contextId":"scene-root","layerUid":"C"},"properties":properties}));
        doc
    };
    let track = |v: Value| json!({"keys":[{"frame":0,"v":v,"curvePoints":[]}]});
    let keys = keyed(json!([{"property":"position","track":track(json!([50, -10]))},{"property":"anchor","track":track(json!([7, 4]))},
        {"property":"rotation","track":track(json!([30]))},{"property":"scale","track":track(json!([150, 150]))},{"property":"opacity","track":track(json!([50]))}]));
    let drawn = posed("keyed", &keys, 0, |p| POSED.apply(CENTRE, p));
    assert_eq!(colour(&drawn), [0.5; 4], "keyed opacity");
    let code = |code: &str| json!({"enabled":true,"code":code});
    let expressed = keyed(json!([{"property":"position","static":[1, 1],"expression":code("[50,-10]")},
        {"property":"rotation","static":[1],"expression":code("30")},{"property":"opacity","static":[100],"expression":code("25")}]));
    let pose = Pose { anchor: [0., 0.], scale: [100., 100.], ..POSED };
    let drawn = posed("expressed", &expressed, 0, |p| pose.apply(CENTRE, p));
    assert_eq!(colour(&drawn), [0.25; 4], "expressed opacity");
}

/// Opacity multiplies along the chain, the pen scales by the mean of the two factors, and the dashes of a copy never scale: the
/// baseline registers no path for a copy (`layerRetainable`).
#[test]
fn the_paint_of_the_copies_follows_the_layer_and_its_parent() {
    let mut doc = Doc::of(&[("C", "copied", Some("P")), ("P", "copied", None)]);
    let half = Pose { opacity: 50., ..MOVED };
    let drawn = Doc::of(&[("C", "copied", Some("P")), ("P", "copied", None)]).pose("C", &half).pose("P", &half).draw().unwrap();
    assert_eq!(colour(&drawn), [0.25, 0.25, 0.25, 0.25, 0.5, 0.5, 0.5, 0.5]);
    doc.objects[0]["vector"] = json!({"stroke":{"kind":"solid","r":0,"g":0,"b":0,"a":1},"hasRealStroke":true,"strokeWidth":3,
        "strokeCap":"round","strokeJoin":"round","dashArray":[4,2],"dashOffset":1,"opacity":1});
    doc.objects[0]["vectorExt"] = json!({"fillGradient":{"kind":"linear","from":[0,20],"to":[100,80],
        "stops":[{"offset":0,"color":"#000000"},{"offset":1,"color":"#ffffff"}]}});
    let paint = |doc: &Doc| {
        let drawn = doc.draw().unwrap();
        let copy = &drawn.scene.duplicators.paints[0].prepared;
        format!("{copy:?}")
    };
    let rest = paint(&doc);
    let even = Pose { scale: [150., 150.], ..MOVED };
    let scaled = doc.pose("P", &even);
    let posed = paint(&scaled);
    assert!(rest.contains("width: 3.0") && posed.contains("width: 4.5"), "the pen: {posed}");
    let dashes = |paint: &str| paint.split("dash_pattern: ").nth(1).unwrap().split(']').next().unwrap().to_owned();
    assert!(dashes(&rest).contains("2.0") && dashes(&rest) == dashes(&posed), "the dashes: {posed}");
    // The gradient starts at the corner of the path wherever the parent puts it.
    let from = even.apply([265., 65.], [0., 20.]);
    assert!(posed.contains(&format!("{}", from[0] as f32)) || posed.contains(&format!("{}", from[0])), "the gradient from {from:?}: {posed}");
}

/// A hidden duplicated parent still turns its children about the centre of its copies.
#[test]
fn a_hidden_duplicated_parent_turns_about_its_copies() {
    let spec = [("C", "vector", Some("P")), ("P", "copied", None)];
    let rest = Doc::of(&spec).draw().unwrap();
    let mut doc = Doc::of(&spec).pose("P", &POSED);
    doc.layers[1]["visible"] = json!(false);
    let drawn = doc.draw().unwrap();
    assert!(drawn.scene.duplicators.paints.is_empty(), "nothing draws a hidden layer");
    for (got, p) in drawn.points(0).into_iter().zip(rest.points(0)) {
        close("a child of a hidden duplicated layer", got, POSED.apply([265., 65.], p));
    }
    let m = doc.box_affine().unwrap();
    close("its box", [m[4], m[5]], POSED.apply([265., 65.], [0., 0.]));
}

/// Object mode: the layer has no drawing of its own and shows copies of other, hidden layers.
#[test]
fn an_object_duplicator_takes_its_motion_and_follows_or_poses_other_layers() {
    let page = |child: Option<&'static str>, host: Option<&'static str>| {
        let mut doc = Doc::of(&[("C", "vector", child), ("H", "empty", host), ("N", "null", None), ("S", "vector", None)]);
        doc.layers[3]["visible"] = json!(false);
        doc.duplicators.push(json!({"contextId":"scene-root","layerUid":"H","duplicator":{"mode":"grid","rows":1,"cols":2,"spacingX":300,"spacingY":0,
            "sourceMode":"objects","sourceLayerUids":["S"]}}));
        doc
    };
    let rest = page(None, None).draw().unwrap();
    let centre = rest.bounds(1).center();
    let centre = [centre.x, centre.y];
    let points = |what: &str, doc: Doc, layer: usize, want: &dyn Fn(Point) -> Point| {
        let drawn = doc.draw().unwrap_or_else(|e| panic!("{what}: {e}"));
        let (got, rest) = (drawn.points(layer), rest.points(layer));
        assert_eq!(got.len(), rest.len(), "{what}");
        for (got, p) in got.into_iter().zip(rest) {
            close(what, got, want(p));
        }
    };
    points("its own Motion", page(None, None).pose("H", &POSED), 1, &|p| POSED.apply(centre, p));
    points("a child", page(Some("H"), None).pose("H", &POSED), 0, &|p| POSED.apply(centre, p));
    points("a parent", page(None, Some("N")).pose("H", &OWN).pose("N", &POSED), 1, &|p| POSED.apply([450., 55.], OWN.apply(centre, p)));
    // A parent with bitmap ink cannot pose the copies: they stay where they are and the page is drawn.
    points("a parent with ink", inked_later(page(None, Some("C")), "C"), 1, &|p| p);
}

/// Undoing the switch: one copy, or a duplicator with nothing to copy, leaves an ordinary layer.
#[test]
fn a_duplicator_that_copies_nothing_leaves_the_layer_as_drawn() {
    for (what, change) in [("one copy", json!({"rows":1,"cols":1})), ("a missing source", json!({"sourceMode":"objects","sourceLayerUids":["gone"]}))] {
        let mut doc = Doc::of(&[("C", "copied", None)]).pose("C", &POSED);
        for (key, value) in change.as_object().unwrap() {
            doc.duplicators[0]["duplicator"][key] = value.clone();
        }
        let drawn = doc.draw().unwrap_or_else(|e| panic!("{what}: {e}"));
        assert!(drawn.scene.duplicators.paints.is_empty(), "{what}");
        close(what, drawn.points(0)[0], POSED.apply([50., 50.], [0., 20.]));
    }
}

/// The 3D switch replaces the 2D pose; a Position beside 3D keys used to blank the page.
#[test]
fn a_duplicated_3d_layer_with_a_position_draws() {
    let mut doc = Doc::of(&[("C", "copied", None)]);
    doc.layers[0]["threeD"] = json!(true);
    doc.holders.push(json!({"target":{"contextId":"scene-root","layerUid":"C"},"properties":[
        {"property":"position","static":[50, -10]},{"property":"rotationY","static":[0]},{"property":"positionZ","static":[0]},{"property":"opacity","static":[50]}]}));
    let drawn = posed("3D", &doc, 0, |p| [p[0] + 50., p[1] - 10.]);
    assert_eq!(colour(&drawn), [1.; 4], "3D drops the 2D opacity");
}
