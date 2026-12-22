//! A layer or a parent scaled to 0 draws nothing and the rest of the page draws as before. The baseline: `transformSegments` puts every
//! point on the pivot, `(strokeWidth || 1) * strokeScale` is 0, and Vello drops zero-length curves and zero-width strokes
//! (motion.js, engine-bridge.js, vello_encoding `is_zero_length_segment`, `Scene::stroke`). With 0 on one axis only, a fill has no area
//! left and an outline is a line of half its width.
use super::fixture::{Doc, Drawn, Point, Pose, POSED};
use super::{assert_points, centre, draws};
use crate::history::NativeObjectHistory;
use crate::object_render_scene::render_vector_path::{flat, paints_nothing};
use crate::object_render_scene::{prepare_object_composition, prepare_object_paint_plan, prepare_object_viewport_composition, ordered_entries, ObjectCompositionWitness, PaintEntry};
use serde_json::{json, Value};

const fn scaled(x: f64, y: f64) -> Pose {
    Pose { position: [50., -10.], anchor: [7., 4.], rotation: 30., scale: [x, y], opacity: 100. }
}
const ZEROS: [Pose; 3] = [scaled(0., 0.), scaled(0., 100.), scaled(100., 0.)];

/// The document as a project whose images have pixels, so the whole composition is prepared, not only the scene.
fn open(doc: &Doc) -> NativeObjectHistory {
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAADUlEQVR4nGNgYPgPBgAU9AX7uVYDfQAAAABJRU5ErkJggg==";
    let image = json!({"id":"img","name":"Plate","kind":"image","source":{"kind":"embedded","mediaType":"image/png","encoding":"base64","data":png}});
    let assets = if doc.raster.is_empty() { vec![] } else { vec![image] };
    let ids: Vec<&Value> = assets.iter().map(|a| &a["id"]).collect();
    let project = json!({"format":"nemo.native-project-document","formatVersion":2,"project":{"canvasW":800,"canvasH":600,"fps":24},
        "drawing":doc.json(),"viewportReference":null,"assetInventory":{"assetIds":ids,"placements":[]},"assets":assets});
    NativeObjectHistory::from_project_file("zero-scale", project.to_string().as_bytes()).unwrap_or_else(|e| panic!("open: {e:?}"))
}
fn witness(owner: &NativeObjectHistory, drawn: &Drawn, viewport: bool) -> Result<ObjectCompositionWitness, String> {
    let pin = owner.acquire_snapshot(owner.content_revision()).unwrap();
    let selector = crate::object_frame_packet::ObjectFrameSelector {
        instance_id: pin.instance_id(),
        document_id: pin.document_id(),
        content_revision: pin.content_revision(),
        document_snapshot_id: pin.snapshot_id(),
        context_id: drawn.packet.context_id(),
        scope_kind: crate::object_document::FrameScopeKind::Authored,
        frame: drawn.packet.frame(),
    };
    let plan = prepare_object_paint_plan(&drawn.scene, &selector).map_err(|e| format!("plan: {e:?}"))?;
    if viewport { prepare_object_viewport_composition(&plan, &selector, None) } else { prepare_object_composition(&plan, &selector) }
        .map_err(|e| format!("composition: {e:?}"))
}
/// The frame through the composition the preview and the exports paint from.
fn frame(doc: &Doc, at: u32) -> Result<Drawn, String> {
    let owner = open(doc);
    let drawn = Drawn::at(&owner, "scene-root", at)?;
    witness(&owner, &drawn, false)?;
    witness(&owner, &drawn, true)?;
    Ok(drawn)
}
/// Every fill of the layer has lost its area; with 0 on both axes everything sits on one spot.
fn blank(what: &str, drawn: &Drawn, layer: usize, pose: &Pose) {
    for path in drawn.paths(layer) {
        assert!(flat(&path), "{what}: still has an area: {path:?}");
        assert!(pose.scale != [0., 0.] || paints_nothing(&path, true), "{what}: still has a length: {path:?}");
    }
}

/// C, scaled to 0 or following P scaled to 0, beside D.
fn check(child: &str, parent: Option<&str>) -> Vec<String> {
    let mut failed = Vec::new();
    let mut spec = vec![("C", child, parent.map(|_| "P")), ("D", "vector", None)];
    spec.extend(parent.map(|kind| ("P", kind, None)));
    let rest = frame(&Doc::of(&spec), 0).unwrap_or_else(|e| panic!("{child} following {parent:?}, at rest: {e}"));
    for pose in ZEROS {
        let what = format!("{child} following {parent:?} at {:?}", pose.scale);
        let (uid, at, kind) = parent.map_or(("C", 0, child), |kind| ("P", 2, kind));
        let drawn = match frame(&Doc::of(&spec).pose(uid, &pose), 0) {
            Ok(drawn) => drawn,
            Err(e) => {
                failed.push(format!("{what}: {e}"));
                continue;
            }
        };
        assert_points(&format!("{what}, the other layer"), &drawn.points(1), &rest.points(1));
        let pivot = centre(&rest, at, kind);
        for layer in [Some(0), parent.map(|_| 2)].into_iter().flatten() {
            blank(&what, &drawn, layer, &pose);
            // Text leaves no contour at all.
            if !child.contains("text") && !parent.unwrap_or("").contains("text") {
                let want: Vec<Point> = rest.points(layer).into_iter().map(|p| pose.apply(pivot, p)).collect();
                assert_points(&format!("{what}, layer {layer}"), &drawn.points(layer), &want);
            }
        }
    }
    failed
}
/// Whether the page is drawn at an ordinary scale: what is refused there is not about 0.
fn drawn_at_half(doc: &Doc, what: &str) -> bool {
    let known = frame(doc, 0);
    if let Err(e) = &known {
        println!("REFUSED ANYWAY {what}: {e}");
    }
    known.is_ok()
}
fn none(failed: Vec<String>) {
    assert!(failed.is_empty(), "{} pages are blank:\n{}", failed.len(), failed.join("\n"));
}

const KINDS: [&str; 14] = ["vector", "dabbed", "mask+vector", "vector+image", "vector+text", "image", "text", "image+text", "mask+image", "component",
    "imagecomponent", "textcomponent", "copied", "mask+copied"];

#[test]
fn every_kind_of_layer_scaled_to_zero_leaves_the_page_drawn() {
    none(KINDS.into_iter().filter(|k| draws(k)).flat_map(|kind| check(kind, None)).collect());
}
#[test]
fn every_kind_of_layer_vanishes_with_every_kind_of_parent_scaled_to_zero() {
    let parents = ["null", "folder", "empty", "guide", "effect", "widget"].into_iter().chain(KINDS);
    none(parents.flat_map(|parent| KINDS.into_iter().flat_map(move |child| check(child, Some(parent)))).collect());
}
/// The scale reaches the grandchildren, through a Null, and a turned grandparent does not bring them back.
#[test]
fn a_whole_chain_vanishes() {
    for kind in KINDS {
        let spec = [("C", kind, Some("N")), ("N", "null", Some("P")), ("P", "vector", Some("Q")), ("Q", "image", None)];
        let drawn = frame(&Doc::of(&spec).pose("C", &POSED).pose("P", &ZEROS[0]).pose("Q", &POSED), 0).unwrap_or_else(|e| panic!("{kind}: {e}"));
        blank(kind, &drawn, 0, &ZEROS[0]);
        blank(kind, &drawn, 2, &ZEROS[0]);
        assert!(!drawn.points(3).is_empty());
    }
}

fn holder(doc: &mut Doc, target: Value, properties: Value) {
    doc.holders.push(json!({"target":target,"properties":properties}));
}
fn layer_scale(doc: &mut Doc, scale: Value) {
    let mut scale = scale;
    scale["property"] = json!("scale");
    holder(doc, json!({"contextId":"scene-root","layerUid":"C"}), json!([scale]));
}
/// Keys from 0, to 0, and through 0 to a mirrored drawing: every frame draws the page.
#[test]
fn keys_that_start_at_end_at_or_pass_through_zero_draw_every_frame() {
    let key = |frame: u32, s: f64| json!({"frame":frame,"v":[s, s],"curvePoints":[]});
    let mut failed = Vec::new();
    for kind in KINDS {
        let rest = frame(&Doc::of(&[("C", kind, None)]), 0).unwrap();
        for (name, from, to, zero) in [("from 0", 0., 100., 0), ("to 0", 100., 0., 4), ("through 0", 100., -100., 2)] {
            let mut doc = Doc::of(&[("C", kind, None)]);
            layer_scale(&mut doc, json!({"track":{"keys":[key(0, from), key(4, to)]}}));
            for at in 0..=4 {
                let what = format!("{kind}, {name}, frame {at}");
                match frame(&doc, at) {
                    Err(e) => failed.push(format!("{what}: {e}")),
                    Ok(drawn) if at == zero => blank(&what, &drawn, 0, &ZEROS[0]),
                    Ok(drawn) => {
                        let s = (from + (to - from) * f64::from(at) / 4.) / 100.;
                        let (got, want) = (drawn.bounds(0), rest.bounds(0));
                        assert!((got.width() - want.width() * s.abs()).abs() < 1e-6 && (got.height() - want.height() * s.abs()).abs() < 1e-6, "{what}: {got:?}");
                    }
                }
            }
        }
    }
    none(failed);
}
#[test]
fn an_expression_that_gives_zero_or_nearly_zero_draws_the_page() {
    let mut failed = Vec::new();
    let posed = |kind: &str, code: &str| {
        let mut doc = Doc::of(&[("C", kind, None), ("D", "vector", None)]);
        layer_scale(&mut doc, json!({"static":[100,100],"expression":{"enabled":true,"code":code}}));
        doc
    };
    for kind in KINDS {
        if !drawn_at_half(&posed(kind, "[50,50]"), kind) {
            continue;
        }
        for code in ["[0,0]", "[0,100]", "[100,0]", "[-0,0]", "[0.0000001,0.0000001]", "[0.0001,100]", "[0.01,0.01]"] {
            match frame(&posed(kind, code), 0) {
                Err(e) => failed.push(format!("{kind}, {code}: {e}")),
                Ok(drawn) if code == "[0,0]" => blank(kind, &drawn, 0, &ZEROS[0]),
                Ok(_) => {}
            }
        }
    }
    none(failed);
}

fn stroke(width: f64) -> Value {
    json!({"stroke":{"kind":"solid","r":0,"g":0,"b":0,"a":1},"hasRealStroke":true,"strokeWidth":width,"strokeCap":"round","strokeJoin":"round","opacity":1})
}
/// Every way a path is painted, on the first record of the document.
fn paints() -> Vec<(&'static str, Box<dyn Fn(&mut Value)>)> {
    let gradient = |kind: &str| json!({"kind":kind,"from":[0,20],"to":[100,80],"stops":[{"offset":0,"color":"#000000ff"},{"offset":1,"color":"#ffffffff"}]});
    let (linear, radial) = (gradient("linear"), gradient("radial"));
    vec![
        ("stroked", Box::new(|o| o["vector"] = stroke(3.))),
        ("an authored width of 0", Box::new(|o| o["vector"] = stroke(0.))),
        ("outline only", Box::new(|o| {
            o["vector"] = stroke(3.);
            o["fill"] = Value::Null;
        })),
        ("dashed", Box::new(|o| {
            o["vector"] = stroke(3.);
            o["vector"]["dashArray"] = json!([4, 2]);
        })),
        ("open", Box::new(|o| {
            o["vector"] = stroke(3.);
            o["geometry"]["closed"] = json!(false);
        })),
        ("a horizontal line", Box::new(|o| {
            o["vector"] = stroke(3.);
            o["fill"] = Value::Null;
            o["geometry"]["closed"] = json!(false);
            let first = o["geometry"]["segments"][0].clone();
            let second = o["geometry"]["segments"][1].clone();
            o["geometry"]["segments"] = json!([first, second]);
        })),
        ("a linear gradient", Box::new(move |o| o["vectorExt"] = json!({"fillGradient":linear}))),
        ("a radial gradient", Box::new(move |o| o["vectorExt"] = json!({"fillGradient":radial}))),
        ("a legacy fill", Box::new(|o| {
            o["family"] = json!("closed-solid-fill-cubic-path");
            o.as_object_mut().unwrap().remove("vector");
        })),
        ("a pressure ribbon", Box::new(|o| o["vectorExt"] = json!({"pressure":{"centerSegments":[
            {"point":{"x":0,"y":50},"handleIn":{"x":0,"y":0},"handleOut":{"x":0,"y":0},"width":4},
            {"point":{"x":100,"y":50},"handleIn":{"x":0,"y":0},"handleOut":{"x":0,"y":0},"width":9}],
            "widthProfile":[{"t":0,"width":4},{"t":1,"width":9}]}}))),
    ]
}
#[test]
fn every_paint_scaled_to_zero_draws_the_page() {
    let mut failed = Vec::new();
    for (name, paint) in paints() {
        for kind in ["vector", "copied", "component"] {
            for pose in ZEROS {
                for (uid, spec) in [("C", [("C", kind, None), ("P", "vector", None)]), ("P", [("C", kind, Some("P")), ("P", "null", None)])] {
                    let mut doc = Doc::of(&spec).pose(uid, &pose);
                    let mut record = doc.objects.first_mut();
                    if kind == "component" {
                        record = doc.components[0]["objects"].get_mut(0);
                    }
                    paint(record.unwrap());
                    if let Err(e) = frame(&doc, 0) {
                        failed.push(format!("{name}, {kind}, {uid} at {:?}: {e}", pose.scale));
                    }
                }
            }
        }
    }
    none(failed);
}
/// One element of a layer at 0, and a layer inside a component at 0: the others stay.
#[test]
fn an_element_or_an_inner_layer_scaled_to_zero_leaves_its_neighbours() {
    for kind in ["vector+vector", "mask+vector", "vector+image", "vector+text"] {
        for scale in [[0, 0], [0, 100], [100, 0]] {
            let mut doc = Doc::of(&[("C", kind, None)]);
            holder(&mut doc, json!({"contextId":"scene-root","layerUid":"C","strokeId":"aC"}), json!([{"property":"scale","static":scale}]));
            let drawn = frame(&doc, 0).unwrap_or_else(|e| panic!("{kind} {scale:?}: {e}"));
            assert!(!drawn.points(0).is_empty(), "{kind}");
        }
    }
    for kind in ["component", "imagecomponent", "textcomponent"] {
        let inner = |scale: [i32; 2]| {
            let mut doc = Doc::of(&[("C", kind, None), ("D", "vector", None)]);
            holder(&mut doc, json!({"contextId":"symbolC","layerUid":"inner"}), json!([{"property":"scale","static":scale}]));
            doc
        };
        if !drawn_at_half(&inner([50, 50]), kind) {
            continue;
        }
        for scale in [[0, 0], [0, 100], [100, 0]] {
            let doc = inner(scale);
            let owner = open(&doc);
            frame(&doc, 0).unwrap_or_else(|e| panic!("{kind} {scale:?}: {e}"));
            Drawn::in_context(&owner, "symbolC").unwrap_or_else(|e| panic!("entered {kind} {scale:?}: {e}"));
        }
    }
}
/// A matte source at 0 lets nothing through and a layer it cuts, at 0, is nothing: both are frames, not refusals.
#[test]
fn mattes_effects_groups_and_meshes_at_zero_draw_the_page() {
    let mut failed = Vec::new();
    for pose in ZEROS {
        for uid in ["C", "S", "P"] {
            for (child, source) in [("vector", "vector"), ("image", "vector"), ("vector", "image"), ("text", "component"), ("component", "text"), ("copied", "copied")] {
                for mode in ["alpha", "alphaInverted", "luma", "lumaInverted"] {
                    let matted = |pose: &Pose| {
                        let mut doc = Doc::of(&[("C", child, Some("P")), ("S", source, Some("P")), ("P", "null", None)]).pose(uid, pose);
                        doc.layers[0]["matteMode"] = json!(mode);
                        doc.layers[0]["matteSourceLayerUid"] = json!("S");
                        doc
                    };
                    if !drawn_at_half(&matted(&scaled(50., 50.)), &format!("{child} matted by {source} ({mode}), {uid}")) {
                        continue;
                    }
                    if let Err(e) = frame(&matted(&pose), 0) {
                        failed.push(format!("{child} matted by {source} ({mode}), {uid} at {:?}: {e}", pose.scale));
                    }
                }
            }
        }
        for kind in KINDS {
            let mut doc = Doc::of(&[("C", kind, None), ("D", "vector", None)]).pose("C", &pose);
            doc.layers[0]["effects"] = json!([{"type":"blur","enabled":true,"p1":3}]);
            if let Err(e) = frame(&doc, 0) {
                failed.push(format!("{kind} blurred at {:?}: {e}", pose.scale));
            }
        }
        let mut doc = Doc::of(&[("C", "vector+vector", None), ("D", "vector", None)]).pose("C", &pose);
        for mode in ["unite", "subtract", "intersect", "exclude"] {
            doc.layers[0]["groups"] = json!({"contextId":"scene-root","entries":[{"gid":"g","combineMode":mode,"order":["aC","bC"]}],
                "members":[{"strokeId":"aC","groupId":"g"},{"strokeId":"bC","groupId":"g"}]});
            if let Err(e) = frame(&doc, 0) {
                failed.push(format!("combined ({mode}) at {:?}: {e}", pose.scale));
            }
        }
    }
    none(failed);
}

/// How many items the canvas can hit on a layer, read page after page as the app does.
fn listed(doc: &Doc, uid: &str) -> Result<usize, &'static str> {
    let owner = open(doc);
    let shown = witness(&owner, &Drawn::of(&owner).unwrap(), true).unwrap();
    let projection = shown.subselect_read_projection(uid, None, true)?.with_presentation("native-work-1".into(), 1).unwrap();
    let s = owner.acquire_snapshot(owner.content_revision()).unwrap();
    let (mut count, mut cursor) = (0, 0);
    loop {
        let request = json!({"apiVersion":2,"requestId":"hit","instanceId":s.instance_id(),"documentId":s.document_id(),
            "operation":"query.document.object","payload":{"atRevision":s.content_revision(),"documentSnapshotId":s.snapshot_id(),
            "view":{"kind":"subselect","contextId":"scene-root","layerUid":uid,"frame":0,"workId":"native-work-1","viewGeneration":1,
            "cursor":cursor,"limit":8,"hitTest":true}}});
        let answer = s.dispatch_with_subselect_view(serde_json::from_value(request).unwrap(), Ok(&projection)).unwrap();
        let answer = serde_json::to_value(answer).unwrap();
        assert_eq!(answer["ok"], true, "{answer}");
        // The app refuses a matrix it cannot invert, and with it the whole selection.
        let matrices = answer["result"]["items"].as_array().unwrap().iter().map(|i| &i["matrix"]).chain([&answer["result"]["layerMatrix"]]);
        for m in matrices.filter_map(|m| m.as_array()) {
            let v: Vec<f64> = m.iter().map(|v| v.as_f64().unwrap()).collect();
            assert!((v[0] * v[3] - v[1] * v[2]).abs() > 1e-12, "{uid}: {v:?}");
        }
        count += answer["result"]["items"].as_array().unwrap().len();
        match answer["result"]["nextCursor"].as_u64() {
            Some(next) => cursor = next,
            None => return Ok(count),
        }
    }
}
/// What the canvas can hit: the layer at 0 lists nothing and does not stop the listing of the others; its box is on its pivot.
#[test]
fn a_layer_at_zero_cannot_be_hit_and_does_not_block_a_selection() {
    for kind in ["vector", "vector+vector", "mask+vector", "vector+image", "vector+text", "image", "text", "dabbed"] {
        let spec = [("C", kind, Some("P")), ("P", "null", None), ("D", "vector", None)];
        assert!(listed(&Doc::of(&spec), "C").unwrap() > 0, "{kind}, at rest");
        for pose in ZEROS {
            for uid in ["C", "P"] {
                let doc = Doc::of(&spec).pose(uid, &pose);
                assert_eq!(listed(&doc, "C"), Ok(0), "{kind}, {uid} at {:?}", pose.scale);
                assert_eq!(listed(&doc, "D"), Ok(1), "{kind}, {uid} at {:?}: the other layer", pose.scale);
            }
        }
        let m = Doc::of(&spec).pose("P", &ZEROS[0]).box_affine().unwrap();
        assert_eq!(m[..4], [0., 0., 0., 0.].map(|v: f64| v), "{kind}: the box sits on the parent's pivot");
    }
}

/// A textured stroke keeps its stamps while it has a size, and at 0 on one axis they are lines, which a fill does not draw.
#[test]
fn the_stamps_of_a_textured_stroke_vanish_with_it() {
    let mut inked = Doc::of(&[("C", "dabbed", Some("P")), ("P", "null", None), ("D", "vector", None)]);
    inked.objects[0]["vectorExt"]["brushTexture"]["preTextureStroke"] = json!("#112233");
    let stamps = |doc: &Doc| {
        let owner = open(doc);
        let drawn = Drawn::of(&owner).unwrap_or_else(|e| panic!("{e}"));
        let shown = witness(&owner, &drawn, false).unwrap();
        let dab = |entry| if let PaintEntry::Dab(dab) = entry { Some(dab.path.clone()) } else { None };
        ordered_entries(shown.plan()).filter_map(dab).collect::<Vec<_>>()
    };
    let rest = stamps(&inked);
    assert!(rest.iter().any(|dab| !flat(dab)));
    for pose in ZEROS {
        for uid in ["C", "P"] {
            let mut doc = std::mem::take(&mut inked).pose(uid, &pose);
            let zero = stamps(&doc);
            assert_eq!(zero.len(), rest.len());
            assert!(zero.iter().all(flat), "{uid} at {:?}", pose.scale);
            doc.holders.clear();
            inked = doc;
        }
    }
}

/// A scale that is not a number is not a scale of 0: the frame is refused, or the property keeps its own value.
#[test]
fn a_scale_that_is_not_a_number_is_not_taken_for_zero() {
    for kind in KINDS {
        let rest = frame(&Doc::of(&[("C", kind, None)]), 0).unwrap();
        for code in ["[0/0,0]", "[0,0/0]", "[1/0,0]", "[0,-1/0]", "[0/0,0/0]", "[1/0,1/0]"] {
            let mut doc = Doc::of(&[("C", kind, None)]);
            layer_scale(&mut doc, json!({"static":[100,100],"expression":{"enabled":true,"code":code}}));
            match frame(&doc, 0) {
                Ok(drawn) => assert_points(&format!("{kind}, {code}"), &drawn.points(0), &rest.points(0)),
                Err(e) => println!("REFUSED {kind}, {code}: {e}"),
            }
        }
    }
}

/// Setting the scale to 0, and undoing it.
#[test]
fn undo_brings_the_layer_back() {
    for kind in KINDS {
        let mut owner = open(&Doc::of(&[("C", kind, None), ("D", "vector", None)]));
        let rest = Drawn::of(&owner).unwrap();
        let payload = json!({"command":"object.property.edit","target":{"contextId":"scene-root","layerUid":"C"},"property":"scale",
            "action":{"kind":"setValue","frame":0,"values":[0, 0]}});
        let plan = owner.prepare_property_edit_json(payload.to_string().as_bytes()).unwrap_or_else(|e| panic!("{kind}: {e:?}"));
        owner.commit_property_edit(plan).unwrap();
        let zero = Drawn::of(&owner).unwrap_or_else(|e| panic!("{kind} at 0: {e}"));
        blank(kind, &zero, 0, &ZEROS[0]);
        owner.undo(owner.content_revision()).unwrap();
        assert_points(kind, &Drawn::of(&owner).unwrap().points(0), &rest.points(0));
        owner.redo(owner.content_revision()).unwrap();
        blank(kind, &Drawn::of(&owner).unwrap(), 0, &ZEROS[0]);
    }
}

/// The files say the same: the layer at 0 is not in them, the other one is.
#[test]
fn an_export_leaves_out_what_has_no_size() {
    use crate::export_job::native_vector_export::native_vector_export_svg::{serialize_svg_frame, SvgFrameSpec};
    let paths = |doc: &Doc| {
        let owner = open(doc);
        let drawn = Drawn::of(&owner).unwrap();
        let shown = witness(&owner, &drawn, false).unwrap();
        let frame = serialize_svg_frame(shown.plan(), SvgFrameSpec::new(800, 600, 1 << 20).unwrap()).unwrap_or_else(|e| panic!("{e:?}"));
        String::from_utf8(frame.bytes.to_vec()).unwrap().matches("<path").count()
    };
    // A file holds plain fills only.
    let plain = |mut doc: Doc| {
        let inner = doc.components.iter_mut().flat_map(|c| c["objects"].as_array_mut().unwrap());
        for record in doc.objects.iter_mut().chain(inner) {
            record["family"] = json!("closed-solid-fill-cubic-path");
            record.as_object_mut().unwrap().remove("vector");
        }
        doc
    };
    for kind in ["vector", "text", "component", "copied"] {
        let spec = [("C", kind, None), ("D", "vector", None)];
        assert!(paths(&plain(Doc::of(&spec))) > 1, "{kind}");
        for pose in ZEROS {
            assert_eq!(paths(&plain(Doc::of(&spec).pose("C", &pose))), 1, "{kind} at {:?}", pose.scale);
        }
    }
}
