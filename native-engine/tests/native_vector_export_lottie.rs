//! #2357 G43: the native Lottie writer against the REAL baseline `lottieBuild` (src/js/export.js @1065e9d8, run in a
//! Node vm over the stored stroke dictionaries by gen-lottie-oracle.cjs). Each case's native document holds the same
//! strokes as records mapped by the shipped vector-stroke mapper; every plan comes from the actual codec, history owner,
//! frame packet, render scene and paint plan the PNG and SVG exports use.
use super::{build_lottie, LottieExportError, LottieSpec};
use crate::history::NativeObjectHistory;
use crate::object_codec::decode_storage_project;
use crate::object_document::FrameScopeKind;
use crate::object_frame_packet::{prepare_object_frame, ObjectFrameSelector};
use crate::object_render_scene::{
    prepare_object_paint_plan, prepare_object_render_scene, ObjectPaintPlan,
};
use crate::revision::ObjectSnapshot;
use serde_json::{json, Value};

const ORACLE: &str = include_str!("fixtures/native-vector-export-lottie/oracle.json");

fn owner(value: &Value) -> NativeObjectHistory {
    NativeObjectHistory::new(
        "lottie",
        decode_storage_project(&serde_json::to_vec(value).unwrap()).unwrap(),
    )
    .unwrap()
}
fn plan(snapshot: &ObjectSnapshot, frame: u32) -> ObjectPaintPlan {
    let pins = ObjectFrameSelector {
        instance_id: snapshot.instance_id(),
        document_id: snapshot.document_id(),
        content_revision: snapshot.content_revision(),
        document_snapshot_id: snapshot.snapshot_id(),
        context_id: "scene-root",
        scope_kind: FrameScopeKind::Authored,
        frame,
    };
    let packet = prepare_object_frame(snapshot, &pins).unwrap();
    let scene = prepare_object_render_scene(&packet, &pins).unwrap();
    prepare_object_paint_plan(&scene, &pins).unwrap()
}
fn spec_of(case: &Value) -> LottieSpec {
    let s = &case["spec"];
    LottieSpec {
        start: s["start"].as_u64().unwrap() as u32,
        end: s["end"].as_u64().unwrap() as u32,
        fps: s["fps"].as_number().unwrap().clone(),
        width: s["width"].as_u64().unwrap() as u32,
        height: s["height"].as_u64().unwrap() as u32,
        background: s["background"].as_str().unwrap().to_string(),
        include_shadow_guides: s["includeShadowGuides"].as_bool().unwrap_or(false),
    }
}
fn export(case: &Value) -> Result<Value, LottieExportError> {
    let spec = spec_of(case);
    // Camera and duplicator cases are whole native project files (the stored camera and the duplicator's canvas live
    // in the project), which only the project-file codec loads (the application target runs these rows; export_job runs the drawing-only ones).
    #[cfg(feature = "project_media_codec")]
    let history = if case["project"].is_null() {
        owner(&case["document"])
    } else {
        NativeObjectHistory::from_project_file(
            "lottie",
            &serde_json::to_vec(&case["project"]).unwrap(),
        )
        .unwrap()
    };
    #[cfg(not(feature = "project_media_codec"))]
    let history = owner(&case["document"]);
    let snapshot = history
        .acquire_snapshot(history.content_revision())
        .unwrap();
    let plans = (spec.start..=spec.end)
        .map(|frame| plan(&snapshot, frame))
        .collect::<Vec<_>>();
    build_lottie(&plans, &spec)
}
/// Structural equality with numbers equal to 1e-9: handles are recovered from the drawn path's absolute control points,
/// so `(point + handle) - point` may differ from the stored handle in the last place.
fn same(actual: &Value, expected: &Value, at: &str) -> Result<(), String> {
    match (actual, expected) {
        (Value::Number(a), Value::Number(e)) => {
            let (a, e) = (a.as_f64().unwrap(), e.as_f64().unwrap());
            if (a - e).abs() <= 1e-9 * (1.0 + e.abs()) {
                Ok(())
            } else {
                Err(format!("{at}: {a} != {e}"))
            }
        }
        (Value::Array(a), Value::Array(e)) => {
            if a.len() != e.len() {
                return Err(format!("{at}: length {} != {}", a.len(), e.len()));
            }
            a.iter()
                .zip(e)
                .enumerate()
                .try_for_each(|(k, (a, e))| same(a, e, &format!("{at}[{k}]")))
        }
        (Value::Object(a), Value::Object(e)) => {
            let keys = |m: &serde_json::Map<String, Value>| m.keys().cloned().collect::<Vec<_>>();
            if keys(a) != keys(e) {
                return Err(format!("{at}: keys {:?} != {:?}", keys(a), keys(e)));
            }
            a.iter()
                .try_for_each(|(k, v)| same(v, &e[k], &format!("{at}.{k}")))
        }
        _ if actual == expected => Ok(()),
        _ => Err(format!("{at}: {actual} != {expected}")),
    }
}

#[test]
fn every_oracle_case_matches_the_baseline_writer() {
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    assert_eq!(oracle["commit"].as_str().unwrap().len(), 40);
    let cases = oracle["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 13);
    let runs = |case: &&Value| cfg!(feature = "project_media_codec") || case["project"].is_null();
    assert_eq!(
        cases.iter().filter(runs).count(),
        if cfg!(feature = "project_media_codec") {
            13
        } else {
            10
        }
    );
    for case in cases.iter().filter(runs) {
        let lottie = export(case).unwrap_or_else(|error| panic!("{}: {error:?}", case["id"]));
        if let Err(diff) = same(&lottie, &case["lottie"], case["id"].as_str().unwrap()) {
            panic!("{diff}");
        }
    }
}

#[test]
fn slots_runs_and_drops_follow_the_baseline_structure() {
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    let by_id = |id: &str| {
        oracle["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .unwrap()
            .clone()
    };
    let names = |lottie: &Value| {
        lottie["layers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| format!("{}@{}-{}", l["nm"].as_str().unwrap(), l["ip"], l["op"]))
            .collect::<Vec<_>>()
    };
    // A slot that appears on frames 2-3 only is its own layer over that run; the background spans the range.
    assert_eq!(
        names(&export(&by_id("slot-runs")).unwrap()),
        ["Rough / shape1@2-4", "Rough / shape0@0-5", "Background@0-5"]
    );
    // The zero-opacity stroke is dropped, so three slots remain.
    let mixed = export(&by_id("filters-and-paint")).unwrap();
    assert_eq!(mixed["layers"].as_array().unwrap().len(), 4);
    assert_eq!(mixed["layers"][0]["bm"], json!(3), "overlay");
}

#[test]
fn a_range_needs_one_plan_per_frame_pinned_in_order() {
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    let case = &oracle["cases"][0];
    let spec = spec_of(case);
    let history = owner(&case["document"]);
    let snapshot = history
        .acquire_snapshot(history.content_revision())
        .unwrap();
    let plans = [plan(&snapshot, 0), plan(&snapshot, 2)];
    assert_eq!(
        build_lottie(&plans[..1], &spec),
        Err(LottieExportError::InvalidRange)
    );
    let two = LottieSpec {
        end: 1,
        ..spec.clone()
    };
    assert_eq!(
        build_lottie(&plans, &two),
        Err(LottieExportError::WrongFrame { index: 1 })
    );
    let backwards = LottieSpec {
        start: 2,
        end: 1,
        ..spec
    };
    assert_eq!(
        build_lottie(&plans, &backwards),
        Err(LottieExportError::InvalidRange)
    );
}

#[test]
fn the_comparison_catches_a_moved_anchor_a_missing_member_and_a_changed_paint() {
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    let case = &oracle["cases"][0];
    let lottie = export(case).unwrap();
    assert!(same(&lottie, &case["lottie"], "ok").is_ok());
    let mut moved = case["lottie"].clone();
    let x = moved["layers"][0]["shapes"][0]["it"][0]["ks"]["k"][0]["s"][0]["v"][1][0]
        .as_f64()
        .unwrap();
    moved["layers"][0]["shapes"][0]["it"][0]["ks"]["k"][0]["s"][0]["v"][1][0] = json!(x + 1e-6);
    assert!(same(&lottie, &moved, "moved").is_err());
    let mut missing = case["lottie"].clone();
    missing["layers"][1].as_object_mut().unwrap().remove("bm");
    assert!(same(&lottie, &missing, "missing").is_err());
    let mut paint = case["lottie"].clone();
    paint["layers"][0]["shapes"][0]["it"][1]["lc"] = json!(1);
    assert!(same(&lottie, &paint, "paint").is_err());
}

#[cfg(feature = "project_media_codec")]
#[test]
fn a_stored_camera_moves_every_anchor_and_turns_every_handle() {
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    let case = oracle["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "camera-move")
        .unwrap();
    let with = export(case).unwrap();
    let mut flat = case.clone();
    flat["project"] = Value::Null;
    let without = export(&flat).unwrap();
    // Frame 0 sits on the identity key; by frame 4 the camera has zoomed and rolled, so anchors and handles both move.
    let key =
        |l: &Value, k: usize| l["layers"][0]["shapes"][0]["it"][0]["ks"]["k"][k]["s"][0].clone();
    assert!(same(&key(&with, 0), &key(&without, 0), "identity").is_ok());
    assert!(same(&key(&with, 4)["v"], &key(&without, 4)["v"], "v").is_err());
    assert!(same(&key(&with, 4)["i"], &key(&without, 4)["i"], "i").is_err());
}

/// Case 0 with a real bundled-font text block on `L0` frame 0, above its stroke.
#[cfg(feature = "font_asset_admission")]
pub(super) fn with_text_block(case: &Value) -> Value {
    let mut with_text = case.clone();
    let document = &mut with_text["document"];
    document["items"] = serde_json::json!({"text":[{"target":{"contextId":"scene-root","layerUid":"L0",
        "strokeId":"words","frameScope":{"kind":"authored","frame":0}},"block":{"text":"Hi o",
        "font":{"kind":"bundled","fontKey":"Roboto-Regular"},"size":48,"color":"#336699","align":"left",
        "anchorTopLeft":{"x":10,"y":20},"underline":true}}]});
    let scope = &mut document["compositionOrder"]["contexts"][0]["scopes"][0]["elements"];
    let next = scope.as_array().unwrap().iter().filter(|e| e["layerUid"] == "L0").count();
    scope.as_array_mut().unwrap().push(serde_json::json!(
        {"layerUid":"L0","strokeId":"words","naturalPosition":next,"order":{}}));
    with_text
}
/// The same frame with the text block's painted contours written as the baseline's vector-text glyph
/// dicts (`buildGlyphPaths`): closed fill-only paths in the block colour, each its own record.
#[cfg(feature = "font_asset_admission")]
pub(super) fn as_glyph_records(case: &Value, with_text: &Value) -> Value {
    let history = owner(&with_text["document"]);
    let snapshot = history.acquire_snapshot(history.content_revision()).unwrap();
    let painted = plan(&snapshot, 0);
    let mut glyphs = case.clone();
    let template = glyphs["document"]["objects"][0].clone();
    let mut records = Vec::new();
    for entry in crate::object_render_scene::ordered_entries(&painted) {
        let crate::object_render_scene::PaintEntry::Text(text) = entry else { continue };
        for (contour, _) in text.item.painted() {
            let mut r = template.clone();
            r["target"] = json!({"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},
                "layerUid":"L0","strokeId":contour.key});
            r["geometry"]["closed"] = json!(true);
            r["geometry"]["segments"] = json!(contour.contour.segments().iter().map(|s| json!({
                "point":{"x":s.point[0],"y":s.point[1]},"handleIn":{"x":s.handle_in[0],"y":s.handle_in[1]},
                "handleOut":{"x":s.handle_out[0],"y":s.handle_out[1]}})).collect::<Vec<_>>());
            r["fill"] = json!({"kind":"solid","r":51.0/255.0,"g":102.0/255.0,"b":153.0/255.0,"a":1});
            r["vector"] = json!({"stroke":null,"hasRealStroke":false,"strokeWidth":1,"strokeCap":"butt",
                "strokeJoin":"miter","opacity":contour.opacity});
            records.push(r);
        }
    }
    assert!(records.len() > 3, "the block really paints glyph and underline contours");
    let document = &mut glyphs["document"];
    let scope = &mut document["compositionOrder"]["contexts"][0]["scopes"][0]["elements"];
    let mut next = scope.as_array().unwrap().iter().filter(|e| e["layerUid"] == "L0").count();
    for r in &records {
        scope.as_array_mut().unwrap().push(json!(
            {"layerUid":"L0","strokeId":r["target"]["strokeId"],"naturalPosition":next,"order":{}}));
        next += 1;
    }
    document["objects"].as_array_mut().unwrap().extend(records);
    glyphs
}

#[test]
#[cfg(feature = "font_asset_admission")]
fn a_text_block_writes_as_its_vector_text_glyph_paths() {
    // Native text is the baseline's vector text: buildGlyphPaths makes each contour a closed path filled with the
    // block colour and no stroke, and lottieBuild writes those as ordinary shapes. A text block must therefore
    // export exactly as its contours written as such records, a path the baseline oracle above pins.
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    let case = &oracle["cases"][0];
    let with_text = with_text_block(case);
    let glyphs = as_glyph_records(case, &with_text);
    assert_eq!(export(&with_text).unwrap(), export(&glyphs).unwrap());
    // The layer's own opacity never reaches a written shape, text included (its glyph factor is divided out).
    let mut faded = with_text.clone();
    faded["document"]["propertyHolders"] = json!([{"target":{"contextId":"scene-root","layerUid":"L0"},
        "properties":[{"property":"opacity","static":[40]}]}]);
    assert_eq!(export(&faded).unwrap(), export(&with_text).unwrap());
    assert_ne!(export(&with_text).unwrap(), export(case).unwrap(), "the text really reaches the Lottie");
}

/// A project whose layer `V` places a linked video beside a vector stroke on `D` (no decode needed to plan).
#[cfg(feature = "project_media_codec")]
pub(super) fn video_project(case: &Value, placed: bool) -> Value {
    let timing = json!({"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing",
        "contextId":"scene-root","keys":[{"frame":0}],"samples":[]});
    let mut stroke = case["document"]["objects"][0].clone();
    stroke["target"] = json!({"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},
        "layerUid":"D","strokeId":"s"});
    let placements = if placed {
        json!([{"id":"p1","assetId":"v1","target":{"kind":"drawing","contextId":"scene-root","layerUid":"V"},
            "offsetFrames":0}])
    } else {
        json!([])
    };
    json!({"format":"nemo.native-project-document","formatVersion":2,
        "project":{"canvasW":320,"canvasH":240,"fps":24},
        "drawing":{"format":"nemo.native-object-document","formatVersion":2,"totalFrames":4,
            "layers":[{"layerUid":"D","name":"Ink","blendMode":"normal","timing":timing},
                      {"layerUid":"V","name":"Clip","blendMode":"normal","timing":timing}],
            "objects":[stroke],
            "compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,
                "contexts":[{"contextId":"scene-root","layers":[
                    {"layerUid":"D","naturalPosition":0,"order":{}},{"layerUid":"V","naturalPosition":1,"order":{}}],
                "scopes":[{"frameScope":{"kind":"authored","frame":0},
                    "elements":[{"layerUid":"D","strokeId":"s","naturalPosition":0,"order":{}}]}]}],
                "migration":"explicit-plan-required","referencePolicy":"unresolved"}},
        "viewportReference":null,
        "assets":[{"id":"v1","name":"take-1","kind":"video","source":{"kind":"linked","locator":"clips/one.mov"}}],
        "assetInventory":{"assetIds":["v1"],"placements":placements}})
}

#[test]
#[cfg(feature = "project_media_codec")]
fn a_video_frame_writes_nothing_as_lottiebuild_never_sees_it() {
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    let case = &oracle["cases"][0];
    let lottie = |placed: bool| {
        let history = NativeObjectHistory::from_project_file(
            "lottie-video",
            video_project(case, placed).to_string().as_bytes(),
        )
        .unwrap();
        let snapshot = history.acquire_snapshot(history.content_revision()).unwrap();
        let plans = vec![plan(&snapshot, 0)];
        if placed {
            assert!(crate::object_render_scene::ordered_entries(&plans[0])
                .any(|entry| matches!(entry, crate::object_render_scene::PaintEntry::Video(_))));
        }
        let mut spec = spec_of(case);
        spec.start = 0;
        spec.end = 0;
        build_lottie(&plans, &spec).unwrap()
    };
    assert_eq!(lottie(true), lottie(false));
}

/// Case 0 with a v1 closed solid fill on `L0` frame 0 (`legacy`) or the fill-only vector record it is (`!legacy`).
pub(super) fn with_closed_fill(case: &Value, legacy: bool) -> Value {
    let mut doc = case.clone();
    let point = |x: f64, y: f64| json!({"point":{"x":x,"y":y},"handleIn":{"x":0,"y":0},"handleOut":{"x":-4,"y":2}});
    let geometry = json!({"kind":"cubic-path","closed":true,"coordinateSpace":"document-world","handleSpace":"relative",
        "segments":[point(30.0, 30.0), point(90.0, 40.0), point(50.0, 100.0)]});
    let target = json!({"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},"layerUid":"L0","strokeId":"v1"});
    let fill = json!({"kind":"solid","r":1,"g":0.25,"b":0,"a":0.75});
    let record = if legacy {
        json!({"schemaVersion":1,"family":"closed-solid-fill-cubic-path","target":target,"geometry":geometry,"fill":fill})
    } else {
        json!({"schemaVersion":1,"family":"editable-vector-path","target":target,"geometry":geometry,"fill":fill,
            "vector":{"stroke":null,"hasRealStroke":false,"strokeWidth":1,"strokeCap":"butt","strokeJoin":"miter","opacity":1}})
    };
    doc["document"]["objects"].as_array_mut().unwrap().push(record);
    let scope = &mut doc["document"]["compositionOrder"]["contexts"][0]["scopes"][0]["elements"];
    let next = scope.as_array().unwrap().iter().filter(|e| e["layerUid"] == "L0").count();
    scope.as_array_mut().unwrap().push(json!({"layerUid":"L0","strokeId":"v1","naturalPosition":next,"order":{}}));
    doc
}

#[test]
fn a_v1_closed_solid_fill_writes_as_its_fill_only_vector_record() {
    // A v1 record is one solid fill, no stroke: the dict of a fill-only path at opacity one, the row the oracle pins.
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    let case = &oracle["cases"][0];
    let legacy = export(&with_closed_fill(case, true)).unwrap();
    assert_eq!(legacy, export(&with_closed_fill(case, false)).unwrap());
    assert_ne!(legacy, export(case).unwrap(), "the fill really reaches the Lottie");
}

#[test]
fn a_path_with_several_subpaths_writes_one_sh_per_subpath() {
    // `lottieBuild` never refuses a stroke: a drawn path of two closed subpaths (a ring) is one `sh` per subpath in the
    // stroke's one group, under the one fill (nonzero, as the compositor fills); lines and quadratics are exact cubics.
    use super::shapes::{path_items, shape_value};
    use kurbo::{BezPath, Point};
    let mut ring = BezPath::new();
    ring.move_to((0.0, 0.0));
    ring.line_to((30.0, 0.0));
    ring.quad_to((30.0, 30.0), (0.0, 30.0));
    ring.close_path();
    ring.move_to((10.0, 10.0));
    ring.curve_to((12.0, 10.0), (20.0, 18.0), (20.0, 20.0));
    ring.line_to((10.0, 20.0));
    ring.close_path();
    let shapes = shape_value(&ring, None).unwrap();
    assert_eq!(shapes.len(), 2);
    assert_eq!(shapes[0]["v"], json!([[0.0, 0.0], [30.0, 0.0], [0.0, 30.0]]));
    assert_eq!(shapes[0]["c"], json!(true));
    // The quadratic's control (30, 30) is the cubic's 2/3 points: (30, 20) after (30, 0), (20, 30) before (0, 30).
    assert_eq!(shapes[0]["o"][1], json!([0.0, 20.0]));
    assert_eq!(shapes[0]["i"][2], json!([20.0, 0.0]));
    assert_eq!(shapes[1]["v"], json!([[10.0, 10.0], [20.0, 20.0], [10.0, 20.0]]));
    assert_eq!((shapes[1]["o"][0].clone(), shapes[1]["i"][1].clone()), (json!([2.0, 0.0]), json!([0.0, -2.0])));
    // A run whose frames hold two subpaths then one keys an empty path in the second `sh` on the later frame.
    let one = shape_value(&BezPath::from_vec(ring.elements()[..4].to_vec()), None).unwrap();
    let items = path_items(&[&shapes, &one], 5);
    assert_eq!(items.len(), 2);
    assert_eq!(items[1]["ks"]["k"][0]["s"][0], shapes[1]);
    assert_eq!(items[1]["ks"]["k"][1]["t"], json!(6));
    assert_eq!(items[1]["ks"]["k"][1]["s"][0], json!({"i": [], "o": [], "v": [], "c": false}));
    // A single anchor, or an empty path, is still written (the baseline keys whatever segments a dict holds).
    let mut dot = BezPath::new();
    dot.move_to(Point::new(4.0, 5.0));
    assert_eq!(shape_value(&dot, None).unwrap()[0]["v"], json!([[4.0, 5.0]]));
    assert_eq!(path_items(&[&shape_value(&BezPath::new(), None).unwrap()], 0).len(), 1);
}

#[test]
fn a_dab_no_closed_contour_admits_writes_its_drawn_segments_rounded() {
    // `serP` stores every dab as its segments through `_r3`; a dab outside `ClosedCubicPath`'s 2..=256 anchors
    // (here one anchor) is still that dict, read from the path the compositor draws.
    use super::shapes::dab_shape;
    use crate::object_render_scene::render_vector_path::build_path;
    use crate::render_geometry::CubicSegment;
    let one = [CubicSegment { point: [1.00049, 2.0], handle_in: [0.0, -1.23456], handle_out: [0.0, 1.0] }];
    let path = build_path(&one, true);
    let shape = dab_shape(None, &path, true, None).unwrap();
    assert_eq!(shape.len(), 1);
    assert_eq!(shape[0]["v"], json!([[1.0, 2.0]]));
    assert_eq!(shape[0]["i"], json!([[0.0, -1.235]]));
    assert_eq!(shape[0]["c"], json!(true));
}

#[test]
fn a_record_of_another_family_is_skipped_not_refused() {
    // The baseline stores no such dict, so nothing is written for it and the frame still exports.
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    let history = owner(&oracle["cases"][0]["document"]);
    let snapshot = history.acquire_snapshot(history.content_revision()).unwrap();
    let painted = plan(&snapshot, 0);
    let mut record = painted.packet().source_objects()[0].clone();
    // The writer's own record reading, at the scope it is written in.
    use super::shapes::*;
    use super::*;
    let path = BezPath::from_svg("M0 0 L10 0 L10 10 Z").unwrap();
    type Written = Result<Option<Shown>, LottieExportError>;
    let written = |record: &crate::object_document::ObjectRecord| -> Written {
        shown_of!(record, &path, 0, None, false)
    };
    assert!(written(&record).unwrap().is_some(), "the vector record itself is written");
    record.family = "some-later-family".into();
    assert!(written(&record).unwrap().is_none());
    record.family = LEGACY_FAMILY.into();
    record.fill = crate::object_document::Presence::Missing;
    assert!(written(&record).unwrap().is_none(), "a legacy record with no fill to write");
}

#[test]
fn a_glyph_writes_its_dict_opacity_even_on_a_fully_transparent_layer() {
    use super::shapes::glyph_opacity;
    // The host factor is divided out as before; at zero (or unreadable) only the stage factors remain to write.
    assert_eq!(glyph_opacity(0.25, 0.5, Some(0.5)), 0.5);
    assert_eq!(glyph_opacity(0.0, 0.75, Some(0.0)), 0.75);
    assert_eq!(glyph_opacity(0.0, 0.75, None), 0.75);
    assert_eq!(glyph_opacity(0.0, 0.0, Some(0.0)), 0.0, "an animator that hides the glyph still drops it");
}

#[test]
#[cfg(feature = "font_asset_admission")]
fn text_on_a_fully_transparent_layer_writes_at_its_glyph_opacity() {
    // The glyph dict never holds its layer's opacity, so a layer at 0 writes the same text as a layer at 100.
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    let with_text = with_text_block(&oracle["cases"][0]);
    let mut hidden = with_text.clone();
    hidden["document"]["propertyHolders"] = json!([{"target":{"contextId":"scene-root","layerUid":"L0"},
        "properties":[{"property":"opacity","static":[0]}]}]);
    assert_eq!(export(&hidden).unwrap(), export(&with_text).unwrap());
}

/// Better than base, Cyrill 2026-12-15: a slit hole of an outlined record writes its two loops (no slit) under `st` and `fl`.
#[test]
fn an_outlined_record_with_a_slit_hole_writes_its_loops_not_the_slit() {
    use super::{shapes::*, *};
    use crate::{object_render_scene::render_vector_path::build_path, render_geometry::CubicSegment};
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    let history = owner(&oracle["cases"][0]["document"]);
    let mut record = plan(&history.acquire_snapshot(history.content_revision()).unwrap(), 0).packet().source_objects()[0].clone();
    let paint = record.solid_fill().cloned();
    let body = record.vector.value_mut().expect("a vector record");
    (body.stroke, body.has_real_stroke) = (crate::object_document::Presence::Present(paint), true);
    let at = |&(x, y): &(f64, f64)| CubicSegment { point: [x, y], handle_in: [0.0; 2], handle_out: [0.0; 2] };
    let ring = [(0., 0.), (40., 40.), (40., 60.), (60., 60.), (60., 40.), (40., 40.), (0., 0.), (100., 0.), (100., 100.), (0., 100.)];
    let path = build_path(&ring.iter().map(at).collect::<Vec<_>>(), true);
    let written = || -> Result<Option<Shown>, LottieExportError> { shown_of!(&record, &path, 0, None, false) };
    let shown = written().unwrap().expect("written");
    assert!(shown.stroke.is_some());
    let loops: Vec<&Value> = shown.shape.iter().map(|s| &s["v"]).collect();
    assert_eq!(loops, [&json!([[40., 40.], [40., 60.], [60., 60.], [60., 40.]]), &json!([[0., 0.], [100., 0.], [100., 100.], [0., 100.]])]);
}
