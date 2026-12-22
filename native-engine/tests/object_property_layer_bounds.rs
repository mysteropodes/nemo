//! #2520/#2525: the `layerBounds` view of the property read. Literal oracles over an admitted document: a drawn layer answers
//! its own tight bounds BEFORE its Motion, a Null answers its rest point, a parented layer names its parent, and the view
//! refuses a stroke holder, a fractional or negative frame and an unknown layer with typed codes. `parentAffine` is the map
//! every ancestor applies to a point already moved by the layer's own Motion (the baseline `outerWorldPoint`).
use crate::object_codec::decode_storage_project;
use crate::object_snapshot::ObjectSnapshot;
use crate::request_receipts::DispatchErrorCode;
use serde_json::{json, Value};

fn rect(layer: &str, x: f64, y: f64, w: f64, h: f64) -> Value {
    let corner = |x: f64, y: f64| json!({"point":{"x":x,"y":y},"handleIn":{"x":0,"y":0},"handleOut":{"x":0,"y":0}});
    json!({"schemaVersion":1,"family":"editable-vector-path",
        "target":{"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},
            "layerUid":layer,"strokeId":format!("s{layer}")},
        "geometry":{"kind":"cubic-path","closed":true,"coordinateSpace":"document-world","handleSpace":"relative",
            "segments":[corner(x, y), corner(x + w, y), corner(x + w, y + h), corner(x, y + h)]},
        "fill":{"kind":"solid","r":0.25,"g":0.5,"b":0.75,"a":1},
        "vector":{"stroke":null,"hasRealStroke":false,"strokeWidth":3,"strokeCap":"round","strokeJoin":"round","opacity":1}})
}
fn layer(uid: &str, parent: Option<&str>, null: bool) -> Value {
    let mut layer = json!({"layerUid":uid,"name":uid,"visible":true,"locked":false,"color":"#5fa875",
        "parentLayerUid":parent,"timing":{"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing",
            "contextId":"scene-root","keys":[{"frame":0}],"samples":[]}});
    if null {
        layer["isNullLayer"] = json!(true);
        layer["nullPos"] = json!([123, 45]);
    }
    layer
}
fn source() -> Value {
    let element = |uid: &str| json!({"layerUid":uid,"strokeId":format!("s{uid}"),"naturalPosition":0,"order":{}});
    let order: Vec<Value> = ["A", "B", "N", "C"]
        .iter()
        .enumerate()
        .map(|(n, u)| json!({"layerUid":u,"naturalPosition":n,"order":{}}))
        .collect();
    let source = json!({"format":"nemo.native-object-document","formatVersion":2,"totalFrames":8,
        "layers":[layer("A", None, false), layer("B", Some("A"), false), layer("N", None, true), layer("C", Some("B"), false)],
        "objects":[rect("A", 20., 30., 100., 60.), rect("B", 200., 10., 50., 40.), rect("C", 0., 0., 10., 10.)],
        "propertyHolders":[{"target":{"contextId":"scene-root","layerUid":"A"},
            "properties":[{"property":"position","static":[50, 50]},{"property":"rotation","static":[30]}]}],
        "compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,
            "migration":"explicit-plan-required","referencePolicy":"unresolved","contexts":[{"contextId":"scene-root",
                "layers":order,
                "scopes":[{"frameScope":{"kind":"authored","frame":0},"elements":[element("A"), element("B"), element("C")]}]}]}});
    source
}
fn pin() -> ObjectSnapshot {
    ObjectSnapshot::new("layer-bounds", decode_storage_project(source().to_string().as_bytes()).unwrap()).unwrap()
}
fn read(pin: &ObjectSnapshot, target: Value, frame: Value) -> Result<Value, DispatchErrorCode> {
    let selector = json!({"instanceId":pin.instance_id(),"documentId":pin.document_id(),"atRevision":pin.content_revision(),
        "documentSnapshotId":pin.snapshot_id(),"view":{"kind":"layerBounds","target":target,"frame":frame}});
    pin.query_property_read_json(selector.to_string().as_bytes())
}
fn layer_target(uid: &str) -> Value {
    json!({"contextId":"scene-root","layerUid":uid})
}

#[test]
fn a_drawn_layer_answers_its_bounds_before_its_motion() {
    let pin = pin();
    let result = read(&pin, layer_target("A"), json!(0)).unwrap();
    assert_eq!(result["kind"], "layerBounds");
    assert_eq!(
        result["bounds"],
        json!([20.0, 30.0, 120.0, 90.0]),
        "position 50,50 and rotation 30 do not move the pre-motion bounds"
    );
    assert_eq!(result["parentLayerUid"], Value::Null);
    assert_eq!(result["frame"], json!(0));
    assert_eq!(result["target"], layer_target("A"));
    assert_eq!(result["atRevision"], json!(pin.content_revision()));
    assert_eq!(result["documentSnapshotId"], json!(pin.snapshot_id()));
}
#[test]
fn a_parented_layer_names_its_parent() {
    let result = read(&pin(), layer_target("B"), json!(0)).unwrap();
    assert_eq!(result["bounds"], json!([200.0, 10.0, 250.0, 50.0]));
    assert_eq!(result["parentLayerUid"], "A");
}
fn affine(result: &Value) -> [f64; 6] {
    let a = result["parentAffine"].as_array().unwrap();
    std::array::from_fn(|i| a[i].as_f64().unwrap())
}
fn close(a: [f64; 6], b: [f64; 6]) {
    assert!(a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-9), "{a:?} != {b:?}");
}
#[test]
fn an_unparented_layer_has_the_identity_ancestor_map() {
    close(affine(&read(&pin(), layer_target("A"), json!(0)).unwrap()), [1., 0., 0., 1., 0., 0.]);
    close(affine(&read(&pin(), layer_target("N"), json!(0)).unwrap()), [1., 0., 0., 1., 0., 0.]);
}
#[test]
fn a_parented_layer_carries_the_ancestor_pose_about_the_ancestor_pivot() {
    // A: bounds centre (70, 60), rotation 30 degrees, position (50, 50): p -> pivot + R (p - pivot) + position.
    let (s, c) = 30f64.to_radians().sin_cos();
    let want = [c, s, -s, c, 70. - (c * 70. - s * 60.) + 50., 60. - (s * 70. + c * 60.) + 50.];
    close(affine(&read(&pin(), layer_target("B"), json!(0)).unwrap()), want);
    // C hangs under B, which has no Motion of its own: the chain is the same one pose.
    close(affine(&read(&pin(), layer_target("C"), json!(0)).unwrap()), want);
    // the map takes B's own box corner (200, 10) to where A's pose renders it
    let m = want;
    let (x, y) = (m[0] * 200. + m[2] * 10. + m[4], m[1] * 200. + m[3] * 10. + m[5]);
    assert!((x - (70. + c * 130. - s * -50. + 50.)).abs() < 1e-9 && (y - (60. + s * 130. + c * -50. + 50.)).abs() < 1e-9);
}
#[test]
fn a_null_answers_its_rest_point() {
    let result = read(&pin(), layer_target("N"), json!(3)).unwrap();
    assert_eq!(result["bounds"], json!([123.0, 45.0, 123.0, 45.0]));
}
#[test]
fn the_view_refuses_what_it_cannot_answer() {
    let pin = pin();
    let stroke = json!({"contextId":"scene-root","layerUid":"A","strokeId":"sA"});
    for (target, frame, want) in [
        (stroke, json!(0), DispatchErrorCode::InvalidRequest),
        (
            layer_target("A"),
            json!(1.5),
            DispatchErrorCode::InvalidRequest,
        ),
        (
            layer_target("A"),
            json!(-1),
            DispatchErrorCode::InvalidRequest,
        ),
        (
            layer_target("missing"),
            json!(0),
            DispatchErrorCode::NotFound,
        ),
    ] {
        assert_eq!(
            read(&pin, target.clone(), frame.clone()).unwrap_err(),
            want,
            "{target} at {frame}"
        );
    }
}
#[test]
fn a_stale_snapshot_is_a_stale_revision() {
    let pin = pin();
    let selector = json!({"instanceId":pin.instance_id(),"documentId":pin.document_id(),"atRevision":pin.content_revision() + 1,
        "documentSnapshotId":pin.snapshot_id(),"view":{"kind":"layerBounds","target":layer_target("A"),"frame":0}});
    assert_eq!(
        pin.query_property_read_json(selector.to_string().as_bytes())
            .unwrap_err(),
        DispatchErrorCode::StaleRevision
    );
}

// #2256 B-comp-edit-rest: the same document with ALL its layers moved into the declared component `comp` placed by a scene layer `host`. Its Motion
// holders stay behind: the component paints render a component layer's Opacity only, and the box is read BEFORE the layer's own Motion.
const COMP: &str = "comp";
fn component_pin() -> ObjectSnapshot {
    let out = component_pin_source();
    ObjectSnapshot::new("layer-bounds-component", decode_storage_project(out.to_string().as_bytes()).unwrap()).unwrap()
}
fn component_pin_source() -> Value {
    fn retag(value: &mut Value) {
        match value {
            Value::Object(map) => {
                if let Some(Value::Object(target)) = map.get_mut("target") {
                    target.insert("contextId".into(), json!(COMP));
                }
                map.values_mut().for_each(retag);
            }
            Value::Array(rows) => rows.iter_mut().for_each(retag),
            _ => {}
        }
    }
    let d = source();
    let (mut objects, mut order) = (d["objects"].clone(), d["compositionOrder"]["contexts"][0].clone());
    retag(&mut objects);
    // The storage format admits no parenting inside a component yet: every component layer is a root.
    let mut layers = d["layers"].clone();
    layers.as_array_mut().unwrap().iter_mut().for_each(|l| l["parentLayerUid"] = Value::Null);
    order["contextId"] = json!(COMP);
    let out = json!({"format":"nemo.native-object-document","formatVersion":2,"totalFrames":8,"layers":[layer("host", None, false)],"objects":[],
        "compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,"migration":"explicit-plan-required",
            "referencePolicy":"unresolved","contexts":[{"contextId":"scene-root","layers":[{"layerUid":"host","naturalPosition":0,"order":{}}],"scopes":[]},order]},
        "componentTables":{"components":{"format":"nemo.native-component-set","formatVersion":1,
            "components":[{"symbolId":COMP,"totalFrames":8,"layers":layers,"objects":objects}],
            "instances":[{"contextId":"scene-root","layerUid":"host","symbolId":COMP,"symPlayMode":"loop"}]}}});
    out
}
fn component_target(uid: &str) -> Value {
    json!({"contextId":COMP,"layerUid":uid})
}

#[test]
fn a_component_layer_answers_the_same_bounds_and_identity_ancestor_map_as_the_scene_layer() {
    let (scene, inside) = (pin(), component_pin());
    for uid in ["A", "B", "C", "N"] {
        let expected = read(&scene, layer_target(uid), json!(0)).unwrap();
        let got = read(&inside, component_target(uid), json!(0)).unwrap();
        assert_eq!(got["bounds"], expected["bounds"], "{uid}: bounds, before the layer's own Motion");
        assert_eq!(got["parentLayerUid"], Value::Null, "{uid}: a component layer is a root");
        close(affine(&got), [1., 0., 0., 1., 0., 0.]);
        assert_eq!(got["target"], component_target(uid), "{uid}: the answer names the component context");
        assert_eq!(got["frame"], json!(0));
    }
}

#[test]
fn a_component_read_never_answers_for_another_context_or_an_unknown_layer() {
    let inside = component_pin();
    assert_eq!(read(&inside, component_target("nope"), json!(0)), Err(DispatchErrorCode::NotFound));
    assert_eq!(read(&inside, json!({"contextId":"comp-gone","layerUid":"A"}), json!(0)), Err(DispatchErrorCode::NotFound));
    assert_eq!(read(&inside, layer_target("A"), json!(0)), Err(DispatchErrorCode::NotFound), "the scene root has no layer A here");
    assert_eq!(read(&inside, json!({"contextId":COMP,"layerUid":"A","strokeId":"sA"}), json!(0)), Err(DispatchErrorCode::InvalidRequest));
}

// The box of a parented layer against the real renderer: every corner of the box (the layer's own bounds, moved by its own
// Motion about the bounds centre plus its anchor, then by `parentAffine`) must be a contour point the paint plan draws for
// the same rectangle, at the same frame. A wrong pivot, a skipped ancestor or a missing rotation moves a corner.
#[cfg(feature = "export_job")]
mod against_the_renderer {
    use super::*;
    use crate::object_document::FrameScopeKind;
    use crate::object_frame_packet::{prepare_object_exposure_frame, ObjectFrameSelector};
    use crate::object_render_scene::{prepare_object_paint_plan, prepare_object_render_scene};

    /// C (a 100 x 60 rect with its own pose), a drawn parent P, a drawing layer E with nothing on it, a drawn grandparent G.
    fn document(parents: &[(&str, &str)], poses: &[(&str, &str, Value)]) -> Value {
        let uids = ["C", "P", "E", "G"];
        let parent_of = |u: &str| parents.iter().find(|(c, _)| *c == u).map(|(_, p)| *p);
        let holders: Vec<Value> = uids
            .iter()
            .filter(|u| poses.iter().any(|(h, _, _)| h == *u))
            .map(|u| {
                let properties: Vec<Value> = poses
                    .iter()
                    .filter(|(h, _, _)| h == u)
                    .map(|(_, k, v)| json!({"property":k,"static":v}))
                    .collect();
                json!({"target":{"contextId":"scene-root","layerUid":u},"properties":properties})
            })
            .collect();
        let drawn = [("C", 0.), ("P", 200.), ("G", -150.)];
        let element = |uid: &str| json!({"layerUid":uid,"strokeId":format!("s{uid}"),"naturalPosition":0,"order":{}});
        json!({"format":"nemo.native-object-document","formatVersion":2,"totalFrames":8,
            "layers":uids.iter().map(|u| layer(u, parent_of(u), false)).collect::<Vec<_>>(),
            "objects":drawn.iter().map(|(u, x)| rect(u, *x, 20., 100., 60.)).collect::<Vec<_>>(),
            "propertyHolders":holders,
            "compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,
                "migration":"explicit-plan-required","referencePolicy":"unresolved","contexts":[{"contextId":"scene-root",
                    "layers":uids.iter().enumerate().map(|(n, u)| json!({"layerUid":u,"naturalPosition":n,"order":{}})).collect::<Vec<_>>(),
                    "scopes":[{"frameScope":{"kind":"authored","frame":0},
                        "elements":drawn.iter().map(|(u, _)| element(u)).collect::<Vec<_>>()}]}]}})
    }
    /// The contour points the paint plan draws for stroke `sC` at `frame`.
    fn rendered(pin: &ObjectSnapshot, frame: u32) -> Vec<[f64; 2]> {
        let selector = ObjectFrameSelector {
            instance_id: pin.instance_id(),
            document_id: pin.document_id(),
            content_revision: pin.content_revision(),
            document_snapshot_id: pin.snapshot_id(),
            context_id: "scene-root",
            scope_kind: FrameScopeKind::Authored,
            frame,
        };
        let packet = prepare_object_exposure_frame(pin, &selector).unwrap();
        let scene = prepare_object_render_scene(&packet, &selector).unwrap();
        let plan = prepare_object_paint_plan(&scene, &selector).unwrap();
        let points = plan
            .commands()
            .find(|c| c.source().record().target.stroke_id == "sC")
            .expect("C is drawn")
            .contour()
            .segments()
            .iter()
            .map(|s| s.point)
            .collect();
        points
    }
    /// The four box corners the Motion canvas draws for C (native-motion-canvas-math.js `layout`: fwd, then the outer map).
    fn boxed(pin: &ObjectSnapshot, own: ([f64; 2], [f64; 2], f64, [f64; 2])) -> Vec<[f64; 2]> {
        let result = read(pin, layer_target("C"), json!(0)).unwrap();
        let b: Vec<f64> = result["bounds"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let m = affine(&result);
        let (pos, anc, rot, scl) = own;
        let (px, py) = ((b[0] + b[2]) / 2. + anc[0], (b[1] + b[3]) / 2. + anc[1]);
        let (s, c) = rot.to_radians().sin_cos();
        [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]]
            .iter()
            .map(|&[x, y]| {
                let (lx, ly) = ((x - px) * scl[0] / 100., (y - py) * scl[1] / 100.);
                let (wx, wy) = (px + lx * c - ly * s + pos[0], py + lx * s + ly * c + pos[1]);
                [m[0] * wx + m[2] * wy + m[4], m[1] * wx + m[3] * wy + m[5]]
            })
            .collect()
    }
    fn check(parents: &[(&str, &str)], poses: &[(&str, &str, Value)], what: &str) {
        check_with(parents, poses, what, |_| {});
    }
    fn pin_of(doc: &Value) -> ObjectSnapshot {
        ObjectSnapshot::new("box-vs-render", decode_storage_project(doc.to_string().as_bytes()).unwrap()).unwrap()
    }
    fn check_with(parents: &[(&str, &str)], poses: &[(&str, &str, Value)], what: &str, edit: impl Fn(&mut Value)) {
        let mut all = vec![
            ("C", "position", json!([3, 7])),
            ("C", "rotation", json!([12])),
            ("C", "anchor", json!([4, -2])),
        ];
        all.extend(poses.iter().cloned());
        let mut doc = document(parents, &all);
        edit(&mut doc);
        let pin = pin_of(&doc);
        let drawn = rendered(&pin, 0);
        let corners = boxed(&pin, ([3., 7.], [4., -2.], 12., [100., 100.]));
        for corner in &corners {
            assert!(
                drawn.iter().any(|p| (p[0] - corner[0]).abs() < 1e-6 && (p[1] - corner[1]).abs() < 1e-6),
                "{what}: box corner {corner:?} is not drawn; drawn {drawn:?}"
            );
        }
    }

    #[test]
    fn the_box_follows_a_drawn_parent_moved_rotated_and_scaled_about_its_anchor() {
        let pose = [
            ("P", "position", json!([10, -4])),
            ("P", "rotation", json!([30])),
            ("P", "scale", json!([200, 200])),
            ("P", "anchor", json!([6, -9])),
        ];
        check(&[("C", "P")], &pose, "C -> P");
        let grand = [("G", "position", json!([-25, 60])), ("G", "rotation", json!([-70])), ("G", "anchor", json!([8, -3]))];
        check(&[("C", "P"), ("P", "G")], &[pose.as_slice(), grand.as_slice()].concat(), "C -> P -> G");
    }

    #[test]
    fn the_box_follows_a_parent_with_nothing_drawn_about_the_origin_as_the_renderer() {
        // #2927: an empty drawing parent moves its child about the origin of its empty bounds plus its anchor. The box used
        // to skip that ancestor entirely, so it stayed where the child would be unparented while the drawing moved.
        let empty = [
            ("E", "position", json!([40, 25])),
            ("E", "rotation", json!([90])),
            ("E", "scale", json!([150, 150])),
            ("E", "anchor", json!([10, 5])),
        ];
        check(&[("C", "E")], &empty, "C -> E");
        let pose = [("P", "position", json!([10, -4])), ("P", "rotation", json!([30]))];
        check(&[("C", "E"), ("E", "P")], &[empty.as_slice(), pose.as_slice()].concat(), "C -> E -> P");
        check(&[("C", "P"), ("P", "E")], &[empty.as_slice(), pose.as_slice()].concat(), "C -> P -> E");
        // translation alone is enough to show the skip
        check(&[("C", "E")], &[("E", "position", json!([30, -12]))], "C -> E translated");
    }

    #[test]
    fn the_box_follows_a_parent_drawn_with_a_legacy_contour() {
        // The renderer pivots a `closed-solid-fill-cubic-path` parent about its rest contour (`legacy_record_rest`).
        let legacy = |doc: &mut Value| {
            let p = &mut doc["objects"][1];
            p["family"] = json!("closed-solid-fill-cubic-path");
            p.as_object_mut().unwrap().remove("vector");
        };
        let pose = [("P", "position", json!([10, -4])), ("P", "rotation", json!([30])), ("P", "anchor", json!([6, -9]))];
        check_with(&[("C", "P")], &pose, "C -> legacy P", legacy);
    }

    #[test]
    fn the_posed_union_follows_a_parent_with_nothing_drawn() {
        // `layersWorldUnion` through an empty, turned parent is the extent of what the renderer draws.
        let doc = document(&[("C", "E")], &[("E", "position", json!([40, 25])), ("E", "rotation", json!([90]))]);
        let pin = pin_of(&doc);
        let drawn = rendered(&pin, 0);
        let extent = drawn.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |u, p| [u[0].min(p[0]), u[1].min(p[1]), u[2].max(p[0]), u[3].max(p[1])]);
        let union = crate::object_snapshot::object_parent_pivot_read::layers_world_union(&pin, "scene-root", &["C"], 0).unwrap();
        assert!(union.iter().zip(&extent).all(|(a, b)| (a - b).abs() < 1e-6), "{union:?} != {extent:?}");
    }

    fn with_item(doc: &mut Value, layer: &str, stroke: &str, item: (&str, Value)) {
        let target = json!({"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},"layerUid":layer,"strokeId":stroke});
        let entry = if item.0 == "raster" { json!({"target":target,"item":item.1}) } else { json!({"target":target,"block":item.1}) };
        doc["items"][item.0] = json!([entry]);
        let n = doc["compositionOrder"]["contexts"][0]["scopes"][0]["elements"].as_array().unwrap().iter().filter(|e| e["layerUid"] == layer).count();
        doc["compositionOrder"]["contexts"][0]["scopes"][0]["elements"].as_array_mut().unwrap()
            .push(json!({"layerUid":layer,"strokeId":stroke,"naturalPosition":n,"order":{}}));
    }

    #[test]
    fn the_box_follows_a_parent_holding_paths_and_an_image_about_their_union() {
        // The scene parent chain (`include_vectors` + `include_rasters`) pivots P about the union of its rect and its image; the
        // box used the rect alone. The oracle is that chain, for an image child Q of P.
        use crate::evaluation::motion_parent_chain::{apply_chain_to_segments, Segment};
        let mut doc = document(&[], &[("P", "position", json!([10, -4])), ("P", "rotation", json!([30])), ("P", "anchor", json!([6, -9]))]);
        doc["layers"].as_array_mut().unwrap().push(layer("Q", Some("P"), false));
        doc["compositionOrder"]["contexts"][0]["layers"].as_array_mut().unwrap().push(json!({"layerUid":"Q","naturalPosition":4,"order":{}}));
        doc["items"] = json!({});
        let image = |x: i32, y: i32| json!({"assetId":"img","x":x,"y":y,"width":40,"height":40,"opacity":1});
        with_item(&mut doc, "P", "rP", ("raster", image(-50, -30)));
        let mut both = doc["items"]["raster"].as_array().unwrap().clone();
        with_item(&mut doc, "Q", "rQ", ("raster", image(300, 40)));
        both.extend(doc["items"]["raster"].as_array().unwrap().iter().cloned());
        doc["items"]["raster"] = json!(both);
        let pin = pin_of(&doc);
        let selector = ObjectFrameSelector { instance_id: pin.instance_id(), document_id: pin.document_id(), content_revision: pin.content_revision(),
            document_snapshot_id: pin.snapshot_id(), context_id: "scene-root", scope_kind: FrameScopeKind::Authored, frame: 0 };
        let packet = crate::object_frame_packet::prepare_object_rest_geometry_frame(&pin, &selector).unwrap();
        let q = packet.source_layers().iter().position(|l| l.layer_uid() == "Q").unwrap();
        let chains = crate::object_render_scene::text_scene::parent_chain::SceneParentChains::new(&packet).unwrap();
        let chain = chains.chain(q).unwrap();
        let unit = [[0., 0.], [1., 0.], [0., 1.]].map(|point| Segment { point, handle_in: None, handle_out: None });
        let [o, x, y] = [0, 1, 2].map(|i| apply_chain_to_segments(&unit, &chain)[i].point);
        let want = [x[0] - o[0], x[1] - o[1], y[0] - o[0], y[1] - o[1], o[0], o[1]];
        close(affine(&read(&pin, layer_target("Q"), json!(0)).unwrap()), want);
    }

    #[test]
    fn a_drawing_child_of_an_image_parent_is_drawn_about_the_image() {
        // Baseline `legacyParentChainMats` pivots the parent about `userLayers[idx].bounds`, which for an image layer is the
        // image rect. The vector batch pivoted an image-only parent about the origin, so the drawing missed its own box.
        let image_only = |doc: &mut Value| {
            doc["objects"].as_array_mut().unwrap().remove(1);
            doc["compositionOrder"]["contexts"][0]["scopes"][0]["elements"].as_array_mut().unwrap().retain(|e| e["layerUid"] != "P");
            doc["items"] = json!({});
            with_item(doc, "P", "rP", ("raster", json!({"assetId":"img","x":-50,"y":-30,"width":40,"height":40,"opacity":1})));
        };
        let pose = [("P", "position", json!([10, -4])), ("P", "rotation", json!([30])), ("P", "scale", json!([150, 150])), ("P", "anchor", json!([6, -9]))];
        check_with(&[("C", "P")], &pose, "C -> image P", image_only);
        let grand = [("G", "position", json!([-25, 60])), ("G", "rotation", json!([-70]))];
        check_with(&[("C", "G"), ("G", "P")], &[pose.as_slice(), grand.as_slice()].concat(), "C -> G -> image P", image_only);
        // A parent holding its rect AND an image pivots about their union, as the item chain does.
        let rect_and_image = |doc: &mut Value| {
            doc["items"] = json!({});
            with_item(doc, "P", "rP", ("raster", json!({"assetId":"img","x":-50,"y":-30,"width":40,"height":40,"rotation":20,"opacity":1})));
        };
        check_with(&[("C", "P")], &pose, "C -> rect and image P", rect_and_image);
        // With its eye off the parent draws nothing and still poses its children about what it holds: the box goes with them.
        let hide = |doc: &mut Value| {
            let layers = doc["layers"].as_array_mut().unwrap();
            layers.iter_mut().find(|l| l["layerUid"] == "P").unwrap()["visible"] = json!(false);
        };
        check_with(&[("C", "P")], &pose, "C -> hidden image P", |doc: &mut Value| {
            image_only(doc);
            hide(doc);
        });
        check_with(&[("C", "P")], &pose, "C -> hidden rect and image P", |doc: &mut Value| {
            rect_and_image(doc);
            hide(doc);
        });
    }

    #[test]
    fn a_text_parent_refuses_the_box_instead_of_drawing_it_unparented() {
        // A Text ancestor's glyph bounds live in the render-scene text join, which this read cannot reach: the read refuses
        // (the canvas says so once) rather than skip the ancestor and draw the box where the child is not.
        let mut doc = document(&[("C", "P")], &[("P", "rotation", json!([30]))]);
        doc["objects"].as_array_mut().unwrap().remove(1);
        doc["compositionOrder"]["contexts"][0]["scopes"][0]["elements"].as_array_mut().unwrap().retain(|e| e["layerUid"] != "P");
        let block = json!({"text":"Hi","font":{"kind":"bundled","fontKey":"Roboto-Regular"},"size":48,"color":"#112233","align":"left","anchorTopLeft":{"x":10,"y":20}});
        doc["items"] = json!({});
        with_item(&mut doc, "P", "tP", ("text", block));
        assert_eq!(read(&pin_of(&doc), layer_target("C"), json!(0)), Err(DispatchErrorCode::Unavailable));
    }
}

#[test]
fn a_component_layer_never_takes_the_parent_chain_of_a_scene_layer_with_the_same_uid() {
    // A legacy import may keep a symbol layer's uid equal to a scene layer's. The scene's B hangs under a rotated A; the
    // component's own B is a root (component storage admits no parenting), so its box is the identity map inside the component.
    let mut d = component_pin_source();
    let scene = source();
    let mut layers = d["layers"].as_array().unwrap().clone();
    layers.extend(scene["layers"].as_array().unwrap().iter().cloned());
    d["layers"] = json!(layers);
    d["objects"] = scene["objects"].clone();
    // the component's own A is turned too: a chain read in the wrong table would carry it to the component's B
    let mut holders = scene["propertyHolders"].as_array().unwrap().clone();
    holders.push(json!({"target":{"contextId":COMP,"layerUid":"A"},"properties":[{"property":"rotation","static":[45]}]}));
    d["propertyHolders"] = json!(holders);
    let mut root = scene["compositionOrder"]["contexts"][0].clone();
    root["layers"].as_array_mut().unwrap().push(json!({"layerUid":"host","naturalPosition":4,"order":{}}));
    d["compositionOrder"]["contexts"][0] = root;
    let inside = ObjectSnapshot::new("layer-bounds-shared-uid", decode_storage_project(d.to_string().as_bytes()).unwrap()).unwrap();
    assert_eq!(inside.document().layers().iter().find(|l| l.layer_uid() == "B").unwrap().parent_layer_uid.value(), Some(&Some("A".to_owned())));
    let got = read(&inside, component_target("B"), json!(0)).unwrap();
    assert_eq!(got["parentLayerUid"], Value::Null);
    close(affine(&got), [1., 0., 0., 1., 0., 0.]);
    // the scene's own B still carries A's pose
    let scene_b = read(&inside, layer_target("B"), json!(0)).unwrap();
    assert_eq!(scene_b["parentLayerUid"], "A");
    assert!((affine(&scene_b)[0] - 30f64.to_radians().cos()).abs() < 1e-9);
}
