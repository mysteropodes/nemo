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
use fixture::{grid, target, Doc, Drawn, Point, Pose, MOVED, OWN, POSED};

/// The point a layer of this kind turns about, from what it draws with no Motion.
fn centre(rest: &Drawn, layer: usize, kind: &str) -> Point {
    match kind {
        "null" | "folder" => [layer as f64 * 200. + 50., 55.],
        // A video has no Paper item in the baseline (engine-bridge.js draws it from the footage cache): empty bounds, the origin.
        "guide" | "effect" | "widget" | "empty" | "video" => [0., 0.],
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
    !matches!(child, "null" | "folder" | "guide" | "effect" | "widget" | "empty" | "video")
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
    if drawn.scene.duplicators.is_host(0) {
        return; // Copies are not listed for vertex editing.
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

/// The kinds a drawing layer can hold together: a mask that clips it, images and Text beside its paths.
const MIXED: [&str; 6] = ["mask+vector", "vector+image", "vector+text", "mask+image", "mask+text", "image+text"];

#[test]
fn a_masked_or_mixed_layer_follows_its_parent() {
    for child in MIXED {
        for parent in ["null", "folder", "empty", "vector", "dabbed", "mask+vector", "image", "vector+image", "component"] {
            check(child, parent);
        }
    }
}
#[test]
fn a_masked_or_mixed_layer_turns_about_everything_it_holds() {
    for kind in MIXED {
        let spec = [("C", kind, None)];
        let rest = Doc::of(&spec).draw().unwrap();
        let own = centre(&rest, 0, kind);
        for pose in [MOVED, POSED, OWN] {
            let drawn = Doc::of(&spec).pose("C", &pose).draw().unwrap_or_else(|e| panic!("{kind}: {e}"));
            let want: Vec<Point> = rest.points(0).into_iter().map(|p| pose.apply(own, p)).collect();
            assert_points(kind, &drawn.points(0), &want);
        }
    }
}
/// A dashed outline on the mask path is never painted, so a scaled masked layer still draws.
#[test]
fn the_paint_of_a_mask_never_refuses_its_layer() {
    let mut doc = Doc::of(&[("C", "mask+vector", None)]).pose("C", &POSED);
    doc.objects[0]["vector"] = json!({"stroke":{"kind":"solid","r":0,"g":0,"b":0,"a":1},"hasRealStroke":true,"strokeWidth":3,
        "strokeCap":"round","strokeJoin":"round","dashArray":[4,2],"opacity":1});
    doc.draw().unwrap();
}

/// Every kind a parent can be, with the kinds that draw nothing at all.
const PARENTS: [&str; 20] = ["null", "folder", "empty", "guide", "effect", "widget", "video", "vector", "dabbed", "mask+vector", "image", "text",
    "vector+image", "vector+text", "image+text", "component", "imagecomponent", "textcomponent", "copied", "mask+copied"];

#[test]
fn every_kind_of_layer_follows_every_kind_of_parent() {
    for child in ["vector", "dabbed", "mask+vector", "vector+image", "vector+text", "image", "text", "component", "textcomponent", "copied", "mask+copied"] {
        for parent in PARENTS {
            check(child, parent);
        }
    }
}
/// A parent whose drawing starts later shows nothing yet: its children turn about the origin, they do not blank the page.
#[test]
fn a_parent_with_nothing_shown_at_the_frame_turns_about_the_origin() {
    for (child, parent) in [("vector", "vector"), ("image", "vector"), ("vector", "text"), ("vector", "image"), ("text", "vector+image")] {
        let spec = [("C", child, Some("P")), ("P", parent, None)];
        let late = |mut doc: Doc| {
            doc.layers[1]["timing"]["keys"] = json!([{"frame":0},{"frame":3}]);
            for record in doc.objects.iter_mut().chain(&mut doc.raster).chain(&mut doc.text).filter(|r| r["target"]["layerUid"] == "P") {
                record["target"]["frameScope"]["frame"] = json!(3);
            }
            doc.elements.retain(|e| e["layerUid"] != "P");
            doc.later = vec![json!({"layerUid":"P","strokeId":"aP","naturalPosition":0,"order":{}})];
            if parent.contains('+') {
                doc.later.push(json!({"layerUid":"P","strokeId":"bP","naturalPosition":1,"order":{}}));
            }
            doc
        };
        let rest = late(Doc::of(&spec)).draw().unwrap();
        let drawn = late(Doc::of(&spec)).pose("P", &POSED).draw().unwrap_or_else(|e| panic!("{child} following blank {parent}: {e}"));
        let want: Vec<Point> = rest.points(0).into_iter().map(|p| POSED.apply([0., 0.], p)).collect();
        assert_points(&format!("{child} following blank {parent}"), &drawn.points(0), &want);
    }
}

/// Only the image the parent holds at the frame counts, not the ones it shows later.
#[test]
fn an_image_parent_turns_about_the_image_it_holds_at_the_frame() {
    let spec = [("C", "vector", Some("P")), ("P", "image", None)];
    let rest = Doc::of(&spec).draw().unwrap();
    let mut doc = Doc::of(&spec).pose("P", &POSED);
    let mut later = doc.raster[0].clone();
    later["target"]["frameScope"]["frame"] = json!(3);
    later["item"]["x"] = json!(900);
    doc.raster.push(later);
    doc.layers[1]["timing"]["keys"] = json!([{"frame":0},{"frame":3}]);
    doc.later = vec![json!({"layerUid":"P","strokeId":"aP","naturalPosition":0,"order":{}})];
    let pivot = centre(&rest, 1, "image");
    let want: Vec<Point> = rest.points(0).into_iter().map(|p| POSED.apply(pivot, p)).collect();
    assert_points("the held image", &doc.draw().unwrap().points(0), &want);
    box_agrees("the held image", &doc.box_affine().unwrap(), |p| POSED.apply(pivot, p));
}

/// `object.layer.parent.set`, C to P, on a document where they are not linked yet.
fn link(doc: &Doc) -> Result<bool, crate::request_receipts::DispatchErrorCode> {
    let owner = doc.owner();
    let payload = json!({"command":"object.layer.parent.set","contextId":"scene-root","layerUid":"C","parentLayerUid":"P","frame":0});
    owner.prepare_layer_parent_json(payload.to_string().as_bytes()).map(|plan| plan.changed())
}
/// Every link the command takes leaves a page that draws, whatever Motion the parent gets next.
#[test]
fn every_accepted_link_draws() {
    for child in PARENTS {
        for parent in PARENTS.into_iter().filter(|p| *p != "folder") {
            let spec = [("C", child, None), ("P", parent, None)];
            assert_eq!(link(&Doc::of(&spec)), Ok(true), "{child} to {parent}");
        }
    }
}
/// The layer also holds a bitmap-brush stroke.
fn brushed(mut doc: Doc, uid: &str) -> Doc {
    doc.raster.push(json!({"target":target(uid, &format!("b{uid}")),"item":{"assetId":"ink","x":16,"y":16,"width":8,"height":8,
        "opacity":1,"isBitmapBrush":true,"isBrushTextureCopy":true,"brushGroupId":"ink"}}));
    doc.element(uid, &format!("b{uid}"), 1);
    doc
}
/// The layer is copied by a duplicator and holds an image beside its drawing.
fn copied_image(mut doc: Doc, uid: &str) -> Doc {
    doc.raster.push(json!({"target":target(uid, &format!("b{uid}")),"item":{"assetId":"img","x":50,"y":50,"width":100,"height":60,"opacity":1}}));
    doc.element(uid, &format!("b{uid}"), 1);
    doc.duplicators.push(grid(uid));
    doc
}
/// What still cannot follow or be followed is refused when the link is made, and the page keeps drawing.
#[test]
fn a_link_that_could_not_be_drawn_is_refused() {
    use crate::request_receipts::DispatchErrorCode::Unavailable;
    let apart = || Doc::of(&[("C", "vector", None), ("P", "vector", None)]);
    let (brushed, copied) = (|uid: &str| brushed(apart(), uid), |uid: &str| copied_image(apart(), uid));
    for (what, doc) in [("a brushed child", brushed("C")), ("a brushed parent", brushed("P")), ("copied images as child", copied("C")), ("copied images as parent", copied("P"))] {
        // The brush runtime draws bitmap ink, not this scene join: what a link can break is the frame packet.
        assert!(!doc.draw().is_err_and(|e| e.starts_with("packet")), "{what}, unlinked");
        assert_eq!(link(&doc), Err(Unavailable), "{what}");
    }
}

/// A saved link the engine cannot draw, or bitmap ink added to a layer that is already linked, costs that link and
/// not the page: the layer is drawn where it stands without a parent, the other links still work, and the box read says so.
#[test]
fn a_saved_link_that_cannot_be_drawn_leaves_the_rest_of_the_page_drawn() {
    // A layer that copies an image cannot have Motion of its own yet, parent or not: it stays at rest here.
    let page = |parent: Option<&'static str>, uid: &str| {
        let doc = Doc::of(&[("C", "vector", parent), ("P", "vector", None), ("D", "vector", Some("N")), ("N", "null", None), ("E", "vector", Some("C"))])
            .pose("N", &POSED);
        let doc = if uid == "P" { doc } else { doc.pose("P", &POSED) };
        if uid == "C" { doc } else { doc.pose("C", &OWN) }
    };
    for uid in ["C", "P"] {
        let drawn = copied_image(page(Some("P"), uid), uid).draw().unwrap_or_else(|e| panic!("{uid} copied: {e}"));
        let unlinked = copied_image(page(None, uid), uid).draw().unwrap_or_else(|e| panic!("{uid} copied, unlinked: {e}"));
        // E follows C, which cannot pose it either when it copies an image.
        for layer in 0..5 {
            assert_points(&format!("{uid} copied, layer {layer}"), &drawn.points(layer), &unlinked.points(layer));
        }
        let rest = Doc::of(&[("C", "vector", None), ("P", "vector", None), ("D", "vector", None)]).draw().unwrap();
        let want: Vec<Point> = rest.points(2).into_iter().map(|p| POSED.apply([650., 55.], p)).collect();
        assert_points("the other link", &drawn.points(2), &want);
        // The brush runtime draws bitmap ink, not this scene join: what a link could break is the frame packet.
        let ink = brushed(page(Some("P"), uid), uid).draw();
        assert!(!ink.as_ref().is_err_and(|e| e.starts_with("packet")), "{uid} brushed: {:?}", ink.err());
        for doc in [copied_image(page(Some("P"), uid), uid), brushed(page(Some("P"), uid), uid)] {
            assert_eq!(doc.box_affine(), Err("the frame is drawn without this parent link"), "{uid}");
        }
    }
    let whole = page(Some("P"), "");
    assert!(whole.box_affine().is_ok(), "a link that is drawn keeps its box");
    // A page that already holds such a link still refuses to make another one.
    let mut held = copied_image(Doc::of(&[("C", "vector", None), ("P", "vector", None), ("D", "vector", Some("P"))]), "P");
    assert_eq!(link(&held), Err(crate::request_receipts::DispatchErrorCode::Unavailable));
    held.duplicators.clear();
    assert_eq!(link(&held), Ok(true));
}

/// The same for a placed component and a duplicated layer whose parent has no Motion at all.
#[test]
fn a_component_or_copies_linked_to_a_layer_that_cannot_pose_them_are_drawn_where_they_stand() {
    for child in ["component", "copied"] {
        let page = |parent| copied_image(Doc::of(&[("C", child, parent), ("P", "vector", None)]), "P");
        let unlinked = page(None).draw().unwrap_or_else(|e| panic!("{child}, unlinked: {e}"));
        let drawn = page(Some("P")).draw().unwrap_or_else(|e| panic!("{child}: {e}"));
        assert_points(child, &drawn.points(0), &unlinked.points(0));
        assert_eq!(page(Some("P")).box_affine(), Err("the frame is drawn without this parent link"), "{child}");
    }
}

/// The baseline numbers of a drawing's corner under a video that moved, turned and scaled unevenly, on an 800 by 600 page.
#[test]
fn a_video_parent_turns_its_children_about_the_origin_and_itself_about_the_page_centre() {
    let pose = Pose { scale: [150., 70.], ..POSED };
    for child in ["vector", "image", "text", "component", "vector+image"] {
        let spec = [("C", child, Some("P")), ("P", "video", None)];
        let rest = Doc::of(&spec).draw().unwrap();
        let doc = Doc::of(&spec).pose("P", &pose);
        if child == "vector" {
            let corner = doc.draw().unwrap().points(0)[0];
            assert!((corner[0] - 42.31).abs() < 0.01 && (corner[1] + 1.55).abs() < 0.01, "drawn at {corner:?}");
        }
        if child == "vector" || child == "component" {
            let want: Vec<Point> = rest.points(0).into_iter().map(|p| pose.apply([0., 0.], p)).collect();
            assert_points(child, &doc.draw().unwrap().points(0), &want);
        }
        box_agrees(child, &doc.box_affine().unwrap(), |p| pose.apply([0., 0.], p));
        let chain = doc.draw().unwrap().scene.texts.parent_chains.chain(1).unwrap();
        assert_eq!(chain[0].pivot, [407., 304.], "the video itself");
    }
}

/// A component that follows a Null takes the value the Null's expression gives, not the one stored under it.
#[test]
fn a_component_follows_the_evaluated_motion_of_its_parent() {
    let spec = [("C", "component", Some("P")), ("P", "null", None)];
    let rest = Doc::of(&spec).draw().unwrap();
    let mut doc = Doc::of(&spec);
    doc.holders.push(json!({"target":{"contextId":"scene-root","layerUid":"P"},"properties":[
        {"property":"position","static":[5,5],"expression":{"enabled":true,"code":"[20,30]"}}]}));
    let want: Vec<Point> = rest.points(0).into_iter().map(|p| [p[0] + 20., p[1] + 30.]).collect();
    assert_points("the expression", &doc.draw().unwrap().points(0), &want);
}

/// A path the baseline strokes through its affine scales its dashes with the pen; one it poses point by point (an uneven scale, a
/// gradient fill, a vertex that moves) keeps the stored pattern under a scaled pen.
#[test]
fn dashes_scale_as_the_baseline_draws_them() {
    use crate::evaluation::object_scene_style_kernels::object_scene_style_item::style_of_record_posed;
    let even = Pose { scale: [150., 150.], ..POSED };
    let uneven = Pose { scale: [150., 70.], ..POSED };
    let gradient = json!({"fillGradient":{"kind":"linear","from":[0,20],"to":[100,80],"stops":[{"offset":0,"color":"#000000"},{"offset":1,"color":"#ffffff"}]}});
    let stroke = |pose: Option<&Pose>, own: bool, ext: Option<&serde_json::Value>, vertex: bool| {
        let mut doc = Doc::of(&[("C", "vector", Some("P")), ("P", "null", None)]);
        doc.objects[0]["vector"] = json!({"stroke":{"kind":"solid","r":0,"g":0,"b":0,"a":1},"hasRealStroke":true,"strokeWidth":3,
            "strokeCap":"round","strokeJoin":"round","dashArray":[4,2],"dashOffset":1,"opacity":1});
        if let Some(ext) = ext {
            doc.objects[0]["vectorExt"] = ext.clone();
        }
        if vertex {
            doc.holders.push(json!({"target":{"contextId":"scene-root","layerUid":"C","strokeId":"aC"},
                "properties":[{"property":"vtx0","static":[2,0]}]}));
        }
        if let Some(pose) = pose {
            doc = doc.pose(if own { "C" } else { "P" }, pose);
        }
        let drawn = doc.draw().unwrap_or_else(|e| panic!("dashed: {e}"));
        let entry = drawn.scene.entries().next().unwrap();
        let stroke = style_of_record_posed(entry.source().record(), 1., &drawn.packet, entry.paint_pose()).unwrap().stroke.unwrap().stroke;
        (stroke.width, stroke.dash.unwrap())
    };
    let (width, dash) = stroke(None, false, None, false);
    let scaled = |by: f64| dash.iter().map(|d| d * by).collect::<Vec<_>>();
    for own in [false, true] {
        assert_eq!(stroke(Some(&even), own, None, false), (width * 1.5, scaled(1.5)), "even scale");
        let (pen, pattern) = stroke(Some(&uneven), own, None, false);
        assert!((pen - width * 1.1).abs() < 1e-9 && pattern == dash, "uneven scale: {pen} {pattern:?}");
        assert_eq!(stroke(Some(&even), own, Some(&gradient), false), (width * 1.5, dash.clone()), "gradient fill");
        assert_eq!(stroke(Some(&even), own, None, true), (width * 1.5, dash.clone()), "moving vertex");
    }
}
