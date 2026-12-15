//! #2358: independent production frame outputs through the real dispatcher, history and storage codec.
use super::*;
use crate::object_codec::{decode_storage_project, encode_storage_project};
use crate::object_document::ObjectDocument;
use crate::request_receipts::OpacityRequest;
use serde_json::{json, Value};
fn fixture_cases() -> Vec<Value> {
    serde_json::from_str::<Value>(include_str!("fixtures/tween-baseline/oracle.json")).unwrap()
        ["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["operation"] == "generate")
        .cloned()
        .collect()
}
fn paint(v: &Value) -> Value {
    let Some(s) = v.as_str() else {
        return Value::Null;
    };
    let rgb = crate::object_document::bitmap_brush::rgba(s).unwrap();
    json!({"kind":"solid","r":rgb[0] as f64/255.,"g":rgb[1] as f64/255.,"b":rgb[2] as f64/255.,"a":rgb[3] as f64/255.})
}
fn record(s: &Value, frame: usize) -> Value {
    let fallback = |key: &str, default: Value| s.get(key).cloned().unwrap_or(default);
    if s["isRaster"] == true {
        let mut item = s.clone();
        let map = item.as_object_mut().unwrap();
        for key in ["isRaster", "src", "strokeId"] {
            map.remove(key);
        }
        item["assetId"] = s["src"].clone();
        return json!({"target":{"contextId":"scene-root","frameScope":{"kind":"authored","frame":frame},"layerUid":"L0","strokeId":fallback("strokeId",json!("native-generated-id"))},"item":item});
    }
    let segments: Vec<_> = s["segments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let p = |key: &str| json!({"x":s[key][0],"y":s[key][1]});
            json!({"point":p("point"),"handleIn":p("handleIn"),"handleOut":p("handleOut")})
        })
        .collect();
    let mut vector = json!({"stroke":paint(&s["strokeColor"]),"hasRealStroke":s["hasRealStroke"].as_bool().unwrap_or(s["strokeColor"].is_string()),
        "strokeWidth":fallback("strokeWidth",json!(3)),"strokeCap":fallback("strokeCap",json!("round")),"strokeJoin":fallback("strokeJoin",json!("round")),"opacity":fallback("opacity",json!(1))});
    for key in ["dashArray", "dashOffset", "miterLimit", "paintOrder"] {
        if let Some(v) = s.get(key) {
            vector[key] = v.clone();
        }
    }
    let mut record = json!({"schemaVersion":1,"family":"editable-vector-path","target":{"contextId":"scene-root","frameScope":{"kind":"authored","frame":frame},"layerUid":"L0","strokeId":fallback("strokeId",json!("native-dab-id"))},
        "geometry":{"kind":"cubic-path","closed":s["closed"].as_bool().unwrap_or(false),"coordinateSpace":"document-world","handleSpace":"relative","segments":segments},"fill":paint(&s["fillColor"]),"vector":vector});
    let mut texture = json!({});
    for (old, new) in [
        ("brushTexturePreset", "brushTexturePreset"),
        ("strokeSeed", "strokeSeed"),
        ("brushGroupId", "brushGroupId"),
        ("isBrushTextureCopy", "isBrushTextureCopy"),
        ("preTextureStroke", "preTextureStroke"),
        ("preTextureOpacity", "preTextureOpacity"),
    ] {
        if s.get("bitmapBrushSpec").is_some() && old != "isBrushTextureCopy" {
            continue;
        }
        if let Some(value) = s.get(old) {
            texture[new] = value.clone();
        }
    }
    if !texture.as_object().unwrap().is_empty() {
        record["vectorExt"] = json!({"brushTexture":texture});
    }
    if let Some(spec) = s.get("bitmapBrushSpec") {
        if record.get("vectorExt").is_none() {
            record["vectorExt"] = json!({});
        }
        let mut bitmap = json!({"bitmapBrushSpec":spec,"brushGroupId":s["brushGroupId"]});
        if s.get("preTextureStroke").is_none() && s.get("preTextureOpacity").is_none() {
            bitmap["tweenGenerated"] = json!(true);
        }
        for key in [
            "preTextureStroke",
            "preTextureOpacity",
            "bitmapPressureProfile",
        ] {
            if let Some(v) = s.get(key) {
                bitmap[key] = v.clone();
            }
        }
        record["vectorExt"]["bitmapBrush"] = bitmap;
    }
    for key in ["linkedFillId", "isLinkedFillCompanion", "fillGradient"] {
        if let Some(value) = s.get(key) {
            if record.get("vectorExt").is_none() {
                record["vectorExt"] = json!({});
            }
            record["vectorExt"][key] = value.clone();
        }
    }
    if s["isVectorBrush"] == true {
        let mut pressure = json!({});
        if let Some(cs) = s.get("centerSegments") {
            pressure["centerSegments"] = Value::Array(cs.as_array().unwrap().iter().map(|s| {
                let p = |key: &str| json!({"x":s[key][0],"y":s[key][1]});
                json!({"point":p("point"),"handleIn":p("handleIn"),"handleOut":p("handleOut"),"width":s["width"]})
            }).collect());
        }
        for key in ["widthProfile", "strokeProfile", "profileBase"] {
            if let Some(value) = s.get(key) {
                pressure[key] = value.clone();
            }
        }
        if record.get("vectorExt").is_none() {
            record["vectorExt"] = json!({});
        }
        record["vectorExt"]["pressure"] = pressure;
    }
    record
}
fn document(frames: &Value, v2: bool) -> ObjectDocument {
    let frames = frames.as_array().unwrap();
    let mut objects = vec![];
    let mut scopes = vec![];
    let mut rasters = vec![];
    let mut keys = vec![];
    let mut samples = vec![];
    for (i, f) in frames.iter().enumerate() {
        if f["isKeyframe"] == true {
            keys.push(json!({"frame":i}));
        } else if f["isInterpolated"] == true {
            let mut s = json!({"frame":i});
            if let Some(v) = f.get("isManualEdit") {
                s["manualEdit"] = v.clone();
            }
            samples.push(s);
        }
        let strokes = f["strokes"].as_array().unwrap();
        objects.extend(
            strokes
                .iter()
                .filter(|s| s["isRaster"] != true)
                .map(|s| record(s, i)),
        );
        rasters.extend(
            strokes
                .iter()
                .filter(|s| s["isRaster"] == true)
                .map(|s| record(s, i)),
        );
        if !strokes.is_empty() {
            scopes.push(json!({"frameScope":{"kind":"authored","frame":i},"elements":strokes.iter().enumerate().map(|(j,s)|json!({"layerUid":"L0","strokeId":s["strokeId"],"naturalPosition":j,"order":{}})).collect::<Vec<_>>()}));
        }
    }
    let mut value = json!({"format":"nemo.native-object-document","formatVersion":if v2{2}else{1},"totalFrames":frames.len(),"layers":[{"layerUid":"L0","timing":{"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing","contextId":"scene-root","keys":keys,"samples":samples}}],"objects":objects});
    if v2 {
        value["compositionOrder"] = json!({"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,"migration":"explicit-plan-required","referencePolicy":"unresolved","contexts":[{"contextId":"scene-root","layers":[{"layerUid":"L0","naturalPosition":0,"order":{}}],"scopes":scopes}]});
    }
    if !rasters.is_empty() {
        value["items"] = json!({"raster":rasters});
    }
    serde_json::from_value(value).unwrap()
}
fn head(o: &NativeObjectHistory) -> ObjectDocument {
    o.acquire_snapshot(o.content_revision())
        .unwrap()
        .document()
        .clone()
}
fn bytes(o: &NativeObjectHistory) -> Vec<u8> {
    encode_storage_project(&head(o)).unwrap()
}
fn request(o: &NativeObjectHistory, id: &str, op: &str, payload: Value) -> OpacityRequest {
    serde_json::from_value(json!({"apiVersion":2,"requestId":id,"instanceId":o.instance_id(),"documentId":o.document_id(),"expectedRevision":o.content_revision(),"operation":format!("command.document.object.{op}"),"payload":payload})).unwrap()
}
fn dispatch(o: &mut NativeObjectHistory, q: &OpacityRequest) -> Value {
    serde_json::to_value(o.try_dispatch_object_command(q).unwrap().unwrap()).unwrap()
}
fn numeric(actual: &Value, expected: &Value, path: &str) {
    numeric_within(actual, expected, path, 1e-8);
}
fn numeric_within(actual: &Value, expected: &Value, path: &str, tolerance: f64) {
    match (actual, expected) {
        (Value::Number(a), Value::Number(b)) => assert!(
            (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < tolerance,
            "{path}: {a} != {b}"
        ),
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{path}");
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                numeric_within(a, b, &format!("{path}[{i}]"), tolerance);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(a.len(), b.len(), "{path}: {a:?} != {b:?}");
            for (k, v) in b {
                numeric_within(&a[k], v, &format!("{path}.{k}"), tolerance);
            }
        }
        _ => assert_eq!(actual, expected, "{path}"),
    }
}
fn assert_frames(doc: &ObjectDocument, expected: &Value, name: &str) {
    assert_frames_within(doc, expected, name, 1e-8);
}
fn assert_frames_within(doc: &ObjectDocument, expected: &Value, name: &str, tolerance: f64) {
    for (frame, f) in expected.as_array().unwrap().iter().enumerate() {
        let mut records: Vec<Value> = doc
            .objects
            .iter()
            .filter(|r| r.target.frame_scope.frame == frame as u32)
            .map(|r| serde_json::to_value(r).unwrap())
            .chain(
                doc.items
                    .value()
                    .into_iter()
                    .flat_map(|i| i.raster_entries())
                    .filter(|r| r.target.frame_scope.frame == frame as u32)
                    .map(|r| serde_json::to_value(r).unwrap()),
            )
            .collect();
        if let Some(order) = doc.composition_order.value() {
            if let Some(scope) = order.contexts[0]
                .scopes
                .iter()
                .find(|s| s.frame_scope.frame == frame as u32)
            {
                records.sort_by_key(|r| {
                    scope
                        .elements
                        .iter()
                        .find(|e| e.stroke_id == r["target"]["strokeId"].as_str().unwrap())
                        .unwrap()
                        .natural_position
                });
            }
        }
        let wanted = f["strokes"].as_array().unwrap();
        assert_eq!(records.len(), wanted.len(), "{name} frame {frame}");
        for (r, s) in records.into_iter().zip(wanted) {
            let wanted = record(s, frame);
            let mut actual = r;
            if s["src"]
                .as_str()
                .is_some_and(|s| s.starts_with("baseline-bitmap:"))
            {
                actual["item"]["assetId"] = wanted["item"]["assetId"].clone();
            }
            // Baseline generated brush companions have no id; native records require one.
            if s.get("strokeId").is_none() {
                actual["target"]["strokeId"] = wanted["target"]["strokeId"].clone();
            }
            // strokeSeed is native-only metadata added by G16; fixed baseline
            // geometry/style remains exact. Its value and persistence have a
            // separate fixed-seed test below, rather than altering the oracle.
            if wanted["vectorExt"]["brushTexture"]
                .get("strokeSeed")
                .is_none()
            {
                if let Some(texture) = actual
                    .get_mut("vectorExt")
                    .and_then(|ext| ext.get_mut("brushTexture"))
                    .and_then(Value::as_object_mut)
                {
                    texture.remove("strokeSeed");
                }
            }
            numeric_within(&actual, &wanted, &format!("{name}:{frame}"), tolerance);
        }
        let exposure = doc.layers[0].timing.value().unwrap().exposure(frame as u32);
        assert_eq!(
            exposure.0,
            if f["isKeyframe"] == true {
                "key"
            } else if f["isInterpolated"] == true {
                "interpolated"
            } else {
                "held"
            },
            "{name}:{frame}"
        );
        assert_eq!(exposure.2, f["isManualEdit"].as_bool().unwrap_or(false));
    }
}
#[test]
fn native_tween_generation_matches_baseline_with_one_undo_redo_and_reopen() {
    for c in fixture_cases() {
        for v2 in [false, true] {
            let input = &c["input"];
            let name = input["name"].as_str().unwrap();
            // Format 1 has separate family arrays and no mixed composition order.
            // The interleaved fixture requires the explicit format-2 order plan.
            if !v2 && input["requiresCompositionOrder"] == true {
                continue;
            }
            let mut doc = document(&input["frames"], v2);
            if let Some(settings) = input.get("tweens") {
                doc.tweens = crate::object_document::Presence::Present(
                    serde_json::from_value(settings.clone()).unwrap(),
                );
            }
            if let Some(arcs) = input.get("motionArcs") {
                doc.motion_arcs = crate::object_document::Presence::Present(
                    serde_json::from_value(arcs.clone()).unwrap(),
                );
            }
            let mut o = if doc.items.value().is_some() || input.get("customBrushPresets").is_some()
            {
                let project = crate::object_document::ProjectEnvelope::no_media(
                    crate::object_document::ProjectMetadata::new(320, 180, 24.)
                        .unwrap()
                        .with_custom_brush_presets(
                            input
                                .get("customBrushPresets")
                                .map(|v| serde_json::from_value(v.clone()).unwrap()),
                        )
                        .unwrap(),
                    doc,
                )
                .with_asset_inventory(Some(assets::images_only()));
                NativeObjectHistory::from_admitted_project("tween", project).unwrap()
            } else {
                NativeObjectHistory::new("tween", doc).unwrap()
            };
            let before = bytes(&o);
            let retained = o.acquire_snapshot(0).unwrap();
            let op = match input["command"].as_str() {
                Some("split") => "tween.split",
                Some("regenerate") => "tween.regenerate",
                _ if name.starts_with("force") => "tween.reassign",
                _ => "tween.generate",
            };
            let mut payload = json!({"command":format!("object.{op}"),"layerUid":"L0","options":input["options"]});
            if name.starts_with("force") {
                payload["span"] = input["span"].clone();
            }
            for key in ["frame", "selection"] {
                if let Some(value) = input.get(key) {
                    payload[key] = value.clone();
                }
            }
            let q = request(&o, "generate", op, payload);
            let reply = dispatch(&mut o, &q);
            assert_eq!(reply["ok"], true, "{name}: {reply}");
            assert_eq!(o.history_depths(), (1, 0));
            assert_eq!(o.content_revision(), 1);
            assert_frames(&head(&o), &c["expected"], name);
            bitmap::assert_native_bitmap_resources(&o, &c["expected"]);
            if input["command"].as_str() == Some("split") {
                // Baseline #126: the corrected frame is re-tweened as a key, then stays a SOFT manually edited in-between.
                let doc = head(&o);
                let timing = doc.layers[0].timing.value().unwrap();
                assert_eq!(timing.exposure(2), ("interpolated", Some(2), true), "{name}");
                assert_eq!(timing.exposure(1), ("interpolated", Some(1), false), "{name}");
                assert_eq!(timing.exposure(0).0, "key", "{name}");
            }
            let after = bytes(&o);
            assert_eq!(dispatch(&mut o, &q), reply);
            assert_eq!(bytes(&o), after);
            assert_eq!(o.history_depths(), (1, 0));
            for (op, want) in [("undo", &before), ("redo", &after)] {
                let q = request(&o, op, op, json!({"command":format!("object.{op}")}));
                assert_eq!(dispatch(&mut o, &q)["ok"], true);
                assert_eq!(&bytes(&o), want);
            }
            assert_eq!(encode_storage_project(retained.document()).unwrap(), before);
            let reopened = if o.is_project_file() {
                let saved = o
                    .acquire_snapshot(o.content_revision())
                    .unwrap()
                    .serialize_project_file()
                    .unwrap();
                let reopened = NativeObjectHistory::from_project_file("reopened", &saved).unwrap();
                assert_eq!(
                    reopened
                        .acquire_snapshot(0)
                        .unwrap()
                        .serialize_project_file()
                        .unwrap(),
                    saved
                );
                reopened
            } else {
                NativeObjectHistory::new("reopened", decode_storage_project(&after).unwrap())
                    .unwrap()
            };
            assert_eq!(bytes(&reopened), after);
        }
    }
}

/// D21: the baseline leaves in-betweens untouched when an endpoint key is edited (no regeneration, no flag, no
/// manual-edit mark); only an explicit regenerate recomputes them. Both phases are fixed by the pinned baseline.
#[test]
fn endpoint_key_edit_keeps_in_betweens_until_regenerate_recomputes_them() {
    let oracle: Value =
        serde_json::from_str(include_str!("fixtures/tween-baseline/oracle.json")).unwrap();
    let c = oracle["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["operation"] == "endpoint-edit")
        .unwrap();
    let (input, wanted) = (&c["input"], &c["expected"]);
    let edit = &input["edited"];
    let (frame, stroke) = (
        edit["frame"].as_u64().unwrap(),
        edit["strokes"][0]["strokeId"].as_str().unwrap(),
    );
    let axis = |i: usize| {
        edit["strokes"][0]["segments"][0]["point"][i].as_f64().unwrap()
            - input["frames"][frame as usize]["strokes"][0]["segments"][0]["point"][i]
                .as_f64()
                .unwrap()
    };
    let delta = [axis(0), axis(1)];
    assert!(delta != [0., 0.]);
    for v2 in [false, true] {
        let mut doc = document(&input["frames"], v2);
        doc.tweens = crate::object_document::Presence::Present(
            serde_json::from_value(json!({"layers":[{"layerUid":"L0","options":input["options"],"spans":[input["span"]]}]})).unwrap(),
        );
        let mut o = NativeObjectHistory::new("endpoint", doc).unwrap();
        assert_frames(&head(&o), &input["frames"], "endpoint-generated");
        let (original, retained) = (bytes(&o), o.acquire_snapshot(0).unwrap());
        let target = json!({"contextId":"scene-root","frameScope":{"kind":"authored","frame":frame},"layerUid":"L0","strokeId":stroke});
        let q = request(&o, "edit", "subselect.edit", json!({"command":"object.subselect.edit","stableTarget":target,"intent":{"kind":"move","indices":[0],"delta":delta}}));
        let reply = dispatch(&mut o, &q);
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!((o.history_depths(), o.content_revision()), ((1, 0), 1));
        // Stay: the edited key moved, every in-between keeps its generated record and exposure.
        assert_frames(&head(&o), &wanted["stay"], "endpoint-stay");
        let edited = bytes(&o);
        assert_ne!(edited, original);
        let q = request(&o, "regenerate", "tween.regenerate", json!({"command":"object.tween.regenerate","layerUid":"L0","options":input["options"]}));
        let reply = dispatch(&mut o, &q);
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!((o.history_depths(), o.content_revision()), ((2, 0), 2));
        // The edited key turns the stroke 18 degrees and moves it four radii away. The JavaScript
        // baseline drops that turn; the rigid swing keeps it, so the result sits near the oracle.
        assert_frames(&head(&o), &wanted["regenerated"], "endpoint-regenerated");
        assert_ne!(bytes(&o), edited);
        let regenerated = bytes(&o);
        for (id, want) in [("undo-regenerate", &edited), ("undo-edit", &original)] {
            let q = request(&o, id, "undo", json!({"command":"object.undo"}));
            assert_eq!(dispatch(&mut o, &q)["ok"], true);
            assert_eq!(&bytes(&o), want, "{id}");
        }
        for id in ["redo-edit", "redo-regenerate"] {
            let q = request(&o, id, "redo", json!({"command":"object.redo"}));
            assert_eq!(dispatch(&mut o, &q)["ok"], true);
        }
        assert_eq!(bytes(&o), regenerated);
        assert_eq!(encode_storage_project(retained.document()).unwrap(), original);
        let reopened = NativeObjectHistory::new("reopened", decode_storage_project(&regenerated).unwrap()).unwrap();
        assert_frames(&head(&reopened), &wanted["regenerated"], "endpoint-reopened");
    }
}

#[path = "object_tween_refusals.rs"]
mod refusals;

#[path = "object_raster_asset_commands_support.rs"]
mod assets;

#[path = "object_tween_ghosts.rs"]
mod ghosts;

#[path = "object_tween_ghost_view.rs"]
mod ghost_view;

#[path = "object_tween_bitmap.rs"]
mod bitmap;

#[path = "object_tween_public_shapes.rs"]
mod public_shapes;

#[path = "object_tween_component.rs"]
mod component;
/// A symmetric shape cannot tell a 110 degree turn from 70 the other way; whatever carries it can.
#[test]
#[rustfmt::skip]
fn a_symmetric_shape_takes_its_turn_from_what_carries_it() {
    let stroke = |id: String, closed: bool, p: Vec<[f64; 2]>| json!({"segments":p.iter().map(|p| json!({"point":p,"handleIn":[0,0],"handleOut":[0,0]})).collect::<Vec<_>>(),"closed":closed,"strokeColor":"#112233","strokeWidth":4,"strokeCap":"round","strokeJoin":"round","fillColor":null,"opacity":1,"strokeId":id,"hasRealStroke":true});
    let oval = |a: f64| [150. + 30. * a.cos(), 15. * a.sin()];
    let lobed = |a: f64| { let r = 60. + 25. * (a - 0.5).cos().max(0.).powi(4); [150. + r * a.cos(), r * a.sin()] };
    let ring = |f: &dyn Fn(f64) -> [f64; 2], n: i32| (0..n).map(|i| f(f64::from(i) * std::f64::consts::TAU / f64::from(n))).collect::<Vec<_>>();
    // An arm (open, rigid) carries the hand; a lobed head (closed, one possible turn) carries the eye.
    for carrier in ["arm", "head"] {
        let key = |degrees: f64| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let turn = |p: [f64; 2]| [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos];
            let (shape, closed, points) = if carrier == "arm" { ("hand", false, [[0., 0.], [40., 6.], [80., 6.], [120., 0.]].to_vec()) } else { ("head", true, ring(&lobed, 24)) };
            let carried = ring(&oval, 12).into_iter().map(turn).collect();
            json!({"strokes":[stroke(format!("{shape}{degrees}"), closed, points.into_iter().map(turn).collect()), stroke(format!("eye{degrees}"), true, carried)],"isKeyframe":true,"isInterpolated":false})
        };
        let blank = json!({"strokes":[],"isKeyframe":false,"isInterpolated":false});
        let mut o = NativeObjectHistory::new("figure", document(&json!([key(0.), blank, key(110.)]), true)).unwrap();
        let q = request(&o, "generate", "tween.generate", json!({"command":"object.tween.generate","layerUid":"L0","options":{"resamplePoints":12,"step":1,"skipManual":true,"easing":[]}}));
        assert_eq!(dispatch(&mut o, &q)["ok"], true);
        let doc = head(&o);
        let eye = doc.objects.iter().filter(|r| r.target.frame_scope.frame == 1).map(|r| serde_json::to_value(r).unwrap()).find(|r| r["target"]["strokeId"] == "eye0").unwrap();
        let points: Vec<[f64; 2]> = eye["geometry"]["segments"].as_array().unwrap().iter().map(|s| [s["point"]["x"].as_f64().unwrap(), s["point"]["y"].as_f64().unwrap()]).collect();
        let c = points.iter().fold([0., 0.], |c, p| [c[0] + p[0] / points.len() as f64, c[1] + p[1] / points.len() as f64]);
        let (sin, cos) = 55_f64.to_radians().sin_cos();
        assert!((c[0] - 150. * cos).hypot(c[1] - 150. * sin) < 6., "{carrier}: eye centre {c:?}");
        let far = points.iter().map(|p| [p[0] - c[0], p[1] - c[1]]).max_by(|x, y| x[0].hypot(x[1]).total_cmp(&y[0].hypot(y[1]))).unwrap();
        assert!((far[0].hypot(far[1]) - 30.).abs() < 3. && (far[0] * sin - far[1] * cos).abs() < 6., "{carrier}: long axis {far:?}");
    }
}

fn arc_run(o: &mut NativeObjectHistory, id: &str, op: &str, payload: Value) -> Value {
    let q = request(o, id, op, payload);
    dispatch(o, &q)
}

/// #2358 motion arcs: a straight tween, then the two handle drags of the baseline `arc` / `force-arc` cases as `tween.arc`
/// commands (setArcHandle then generateTweens(undefined, true)), give the oracle's frames and arcs, one undo entry per drag.
/// The arc read shows the generator's own pairing with the baseline anchors (bounds centres) and handles.
#[test]
fn motion_arc_drags_regenerate_like_the_baseline_with_one_undo_entry_each() {
    let cases = fixture_cases();
    for name in ["arc", "force-arc"] {
        let c = cases.iter().find(|c| c["input"]["name"] == name).unwrap();
        let input = &c["input"];
        let mut o = NativeObjectHistory::new("arc", document(&input["frames"], true)).unwrap();
        let (op, mut payload) = if name == "force-arc" {
            ("tween.reassign", json!({"command":"object.tween.reassign","layerUid":"L0","options":input["options"],"span":input["span"]}))
        } else {
            ("tween.generate", json!({"command":"object.tween.generate","layerUid":"L0","options":input["options"]}))
        };
        assert_eq!(arc_run(&mut o, "straight", op, payload.take())["ok"], true);
        let straight = bytes(&o);
        let arcs = input["motionArcs"].as_object().unwrap();
        let (key, arc) = arcs.iter().next().unwrap();
        let index: i32 = key.rsplit_once("5-").unwrap().1.parse().unwrap();
        // The read before any drag: the default handles a third of the way along, from the bounds centres.
        let snapshot = o.acquire_snapshot(o.content_revision()).unwrap();
        let (instance, document_id) = (o.instance_id().to_owned(), o.document_id().to_owned());
        let read = |snapshot: &crate::revision::ObjectSnapshot, extra: Value| {
            let mut view = json!({"atRevision":snapshot.content_revision(),"documentSnapshotId":snapshot.snapshot_id(),"contextId":"scene-root",
                "layerUid":"L0","frame":2,"strokeIds":["a"],"cursor":0});
            for (k, v) in extra.as_object().unwrap() {
                view[k] = v.clone();
            }
            let q: OpacityRequest = serde_json::from_value(json!({"apiVersion":2,"requestId":"arcs","instanceId":instance,
                "documentId":document_id,"operation":"query.document.object.tween.arcs","payload":view})).unwrap();
            serde_json::to_value(snapshot.dispatch_tween_arcs(q).unwrap()).unwrap()
        };
        let centre = |frame: usize| {
            let p = &input["frames"][frame]["strokes"][0]["segments"];
            let xs: Vec<f64> = p.as_array().unwrap().iter().map(|s| s["point"][0].as_f64().unwrap()).collect();
            let ys: Vec<f64> = p.as_array().unwrap().iter().map(|s| s["point"][1].as_f64().unwrap()).collect();
            let mid = |v: &[f64]| (v.iter().cloned().fold(f64::MAX, f64::min) + v.iter().cloned().fold(f64::MIN, f64::max)) / 2.;
            [mid(&xs), mid(&ys)]
        };
        let (a, b) = (centre(0), centre(5));
        let shown = read(&snapshot, json!({}));
        assert_eq!(shown["ok"], true, "{shown}");
        let r = &shown["result"];
        assert_eq!((r["from"].as_u64(), r["to"].as_u64(), r["total"].as_u64()), (Some(0), Some(5), Some(1)), "{name}: {r}");
        let item = &r["items"][0];
        assert_eq!(item["matchIndex"], index, "{name}");
        numeric(&item["a"], &json!(a), "a");
        numeric(&item["b"], &json!(b), "b");
        numeric(&item["out"], &json!([a[0] + (b[0] - a[0]) / 3., a[1] + (b[1] - a[1]) / 3.]), "default out");
        assert_eq!(read(&snapshot, json!({"strokeIds":["nobody"]}))["result"]["items"], json!([]));
        assert_eq!(read(&snapshot, json!({"atRevision":0}))["error"]["code"], "stale_revision");
        assert_eq!(read(&snapshot, json!({"bogus":1}))["error"]["code"], "invalid_request");
        // The two drags, each one command and one undo entry.
        for (i, which) in ["out", "in"].iter().enumerate() {
            let p = json!({"command":"object.tween.arc","layerUid":"L0","options":input["options"],
                "arc":{"from":0,"to":5,"matchIndex":index,"which":which,"offset":arc[*which]}});
            let reply = arc_run(&mut o, which, "tween.arc", p);
            assert_eq!(reply["ok"], true, "{name}: {reply}");
            assert_eq!(o.history_depths(), (i + 2, 0), "{name}");
        }
        assert_frames(&head(&o), &c["expected"], name);
        numeric(&serde_json::to_value(head(&o).motion_arcs).unwrap(), &input["motionArcs"], "motionArcs");
        let shown = read(&o.acquire_snapshot(o.content_revision()).unwrap(), json!({}));
        numeric(&shown["result"]["items"][0]["out"], &json!([a[0] + arc["out"][0].as_f64().unwrap(), a[1] + arc["out"][1].as_f64().unwrap()]), "dragged out");
        let arced = bytes(&o);
        for id in ["undo-in", "undo-out"] {
            assert_eq!(arc_run(&mut o, id, "undo", json!({"command":"object.undo"}))["ok"], true);
        }
        assert_eq!(bytes(&o), straight, "{name}: two undos remove both drags and their regeneration");
        for id in ["redo-out", "redo-in"] {
            assert_eq!(arc_run(&mut o, id, "redo", json!({"command":"object.redo"}))["ok"], true);
        }
        assert_eq!(bytes(&o), arced);
        let reopened = NativeObjectHistory::new("reopened", decode_storage_project(&arced).unwrap()).unwrap();
        assert_eq!(bytes(&reopened), arced);
        // A clear (null) drops that side; an unknown span, a bad side and a component context are refused with nothing written.
        let refused = [
            json!({"from":0,"to":4,"matchIndex":index,"which":"out","offset":[1,1]}),
            json!({"from":0,"to":5,"matchIndex":index,"which":"both","offset":[1,1]}),
            json!({"from":0,"to":5,"matchIndex":index,"which":"out"}),
        ];
        for (i, arc) in refused.into_iter().enumerate() {
            let p = json!({"command":"object.tween.arc","layerUid":"L0","arc":arc});
            let reply = arc_run(&mut o, &format!("refused-{i}"), "tween.arc", p);
            assert_eq!(reply["ok"], false, "{name} refused-{i}: {reply}");
        }
        let p = json!({"command":"object.tween.arc","layerUid":"L0","contextId":"component:x","arc":{"from":0,"to":5,"matchIndex":index,"which":"out","offset":[1,1]}});
        assert_eq!(arc_run(&mut o, "component", "tween.arc", p)["ok"], false);
        assert_eq!(bytes(&o), arced);
        let p = json!({"command":"object.tween.arc","layerUid":"L0","options":input["options"],"arc":{"from":0,"to":5,"matchIndex":index,"which":"in","offset":null}});
        assert_eq!(arc_run(&mut o, "clear", "tween.arc", p)["ok"], true);
        let left = serde_json::to_value(head(&o).motion_arcs).unwrap();
        numeric(&left, &json!({key: {"out": arc["out"]}}), "cleared in");
    }
}
