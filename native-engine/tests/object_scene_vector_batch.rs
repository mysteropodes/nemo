//! Actual retained owner -> common Frame/Scene/Plan -> original SVG family consumer.
//! No test geometry producer, packet mutation or execution outside the real APIs.
use crate::export_job::native_vector_export::native_vector_export_svg::{
    serialize_svg_frame, SvgFrameSpec,
};
use crate::history::NativeObjectHistory;
use crate::object_codec::encode_storage_project;
use crate::object_document::FrameScopeKind;
use crate::object_expression_runtime::prepare_object_motion_exposure_frame_for_owner;
use crate::object_frame_packet::{
    prepare_object_exposure_frame, ObjectFramePacket, ObjectFrameSelector,
};
use crate::object_render_scene::{
    prepare_object_paint_plan, prepare_object_render_scene, ObjectPaintPlan,
};
use crate::revision::ObjectSnapshot;
use serde_json::{json, Value};

fn drawing(legacy: bool) -> Value {
    let row = include_str!("fixtures/render-vector-eval/oracle.txt")
        .lines()
        .find(|line| line.starts_with("vj1\tplain-absent-stack@0\t"))
        .unwrap();
    let columns: Vec<_> = row.split('\t').collect();
    let original: Value = serde_json::from_str(columns[10]).unwrap();
    let mut record = if legacy {
        let examples: Value = serde_json::from_str(include_str!(
            "../../engineering/application/examples/native-object-v1/cases.json"
        ))
        .unwrap();
        // Actual admitted baseline legacy family/paint, with the unchanged original rectangle geometry.
        let mut record = examples["records"][0].clone();
        record["geometry"] = original["objects"][0]["geometry"].clone();
        record
    } else {
        original["objects"][0].clone()
    };
    record["target"] = json!({"contextId":"scene-root","layerUid":"L1","strokeId":"first",
        "frameScope":{"kind":"authored","frame":0}});
    let mut second = record.clone();
    second["target"]["strokeId"] = json!("second");
    for s in second["geometry"]["segments"].as_array_mut().unwrap() {
        s["point"]["x"] = json!(s["point"]["x"].as_f64().unwrap() + 200.);
    }
    json!({"format":"nemo.native-object-document","formatVersion":2,"totalFrames":8,
        "layers":[{"layerUid":"L1","timing":{"format":"nemo.native-layer-timing","formatVersion":1,
            "family":"drawing","contextId":"scene-root","keys":[{"frame":0}],"samples":[]}}],
        "objects":[record,second],"propertyHolders":[{"target":{"contextId":"scene-root","layerUid":"L1"},
            "properties":[{"property":"position","static":[-999,-999],"expression":{"enabled":true,"code":"[frame+5,7]"}},
                {"property":"anchor","static":[10,0]},{"property":"scale","static":[200,100]},
                {"property":"opacity","static":[50]}]}],
        "compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,
            "migration":"explicit-plan-required","referencePolicy":"unresolved","contexts":[{"contextId":"scene-root",
                "layers":[{"layerUid":"L1","naturalPosition":0,"order":{}}],"scopes":[{
                    "frameScope":{"kind":"authored","frame":0},"elements":[
                        {"layerUid":"L1","strokeId":"first","naturalPosition":0,"order":{}},
                        {"layerUid":"L1","strokeId":"second","naturalPosition":1,"order":{}}]}]}]}})
}
#[cfg(feature = "project_media_codec")]
fn owner(drawing: &Value) -> NativeObjectHistory {
    let project = json!({"format":"nemo.native-project-document","formatVersion":1,
        "project":{"canvasW":400,"canvasH":200,"fps":24},"drawing":drawing,
        "viewportReference":null,"assets":[]});
    NativeObjectHistory::from_project_file("ordinary-batch", project.to_string().as_bytes())
        .unwrap()
}
#[cfg(not(feature = "project_media_codec"))]
fn owner(drawing: &Value) -> NativeObjectHistory {
    use crate::object_document::{ProjectEnvelope, ProjectMetadata};
    let document =
        crate::object_codec::decode_storage_project(drawing.to_string().as_bytes()).unwrap();
    let project = ProjectEnvelope::no_media(ProjectMetadata::new(400, 200, 24.).unwrap(), document);
    NativeObjectHistory::from_admitted_project("ordinary-batch", project).unwrap()
}
fn pins(s: &ObjectSnapshot, frame: u32) -> ObjectFrameSelector<'_> {
    ObjectFrameSelector {
        instance_id: s.instance_id(),
        document_id: s.document_id(),
        content_revision: s.content_revision(),
        document_snapshot_id: s.snapshot_id(),
        context_id: "scene-root",
        scope_kind: FrameScopeKind::Authored,
        frame,
    }
}
fn packet(o: &NativeObjectHistory, s: &ObjectSnapshot, frame: u32) -> ObjectFramePacket {
    let mut effects = None;
    let packet =
        prepare_object_motion_exposure_frame_for_owner(o, s, &pins(s, frame), &mut effects)
            .unwrap();
    assert!(effects.is_none());
    packet
}
fn plan(packet: &ObjectFramePacket) -> ObjectPaintPlan {
    let selector = pins(packet.snapshot(), packet.frame());
    let scene = prepare_object_render_scene(packet, &selector).unwrap();
    prepare_object_paint_plan(&scene, &selector).unwrap()
}
fn starts(plan: &ObjectPaintPlan) -> Vec<(String, [f64; 2])> {
    let mut values = plan
        .commands()
        .map(|c| {
            (
                c.source().record().target.stroke_id.clone(),
                c.contour().segments()[0].point,
            )
        })
        .collect::<Vec<_>>();
    values.sort_by(|a, b| a.0.cmp(&b.0));
    values
}
fn svg(plan: &ObjectPaintPlan) -> Result<String, String> {
    serialize_svg_frame(plan, SvgFrameSpec::new(400, 200, 1_000_000).unwrap())
        .map(|frame| String::from_utf8(frame.bytes).unwrap())
        .map_err(|e| format!("{e:?}"))
}

#[test]
fn real_common_batch_uses_evaluated_frame_values_and_one_whole_layer_pivot_in_both_families() {
    for legacy in [false, true] {
        let o = owner(&drawing(legacy));
        let s = o.acquire_snapshot(0).unwrap();
        let before = encode_storage_project(s.document()).unwrap();
        assert!(
            prepare_object_exposure_frame(&s, &pins(&s, 0)).is_err(),
            "raw snapshot cannot borrow evaluated values"
        );
        for (frame, x) in [(0, -155.), (2, -153.), (0, -155.)] {
            let packet = packet(&o, &s, frame);
            let plan = plan(&packet);
            // Union [0,0]-[300,60], anchor [10,0] => pivot[160,30]. Position [frame+5,7].
            assert_eq!(
                starts(&plan),
                [("first".into(), [x, 7.]), ("second".into(), [x + 400., 7.])]
            );
            assert_eq!(plan.commands().len(), 2);
            assert_eq!(packet.records().len(), 2);
            for command in plan.commands() {
                assert_eq!(command.contour().segments().len(), 4);
                assert_eq!(
                    command.paint()[3].as_f64(),
                    Some(if legacy { 0.375 } else { 0.5 })
                );
                assert_eq!(
                    command.source().record().geometry.segments[0]
                        .point
                        .y
                        .as_f64(),
                    Some(0.)
                );
            }
        }
        assert_eq!(encode_storage_project(s.document()).unwrap(), before);
        assert_eq!((o.content_revision(), o.history_depths()), (0, (0, 0)));
    }
}

#[test]
fn actual_legacy_svg_serializes_transformed_contours_while_editable_svg_gate_stays_explicit() {
    let o = owner(&drawing(true));
    let s = o.acquire_snapshot(0).unwrap();
    let p = packet(&o, &s, 0);
    let legacy_plan = plan(&p);
    let text = svg(&legacy_plan).unwrap();
    assert!(text.contains("<path d=\"M-155,7 C-155,7 45,7 45,7"));
    assert!(text.contains("<path d=\"M245,7 C245,7 445,7 445,7"));
    assert_eq!(text.matches("fill-opacity=\"0.375\"").count(), 2);
    assert!(!text.contains("M0,0"));
    let o = owner(&drawing(false));
    let s = o.acquire_snapshot(0).unwrap();
    let p = packet(&o, &s, 0);
    let plan = plan(&p);
    assert!(svg(&plan)
        .unwrap_err()
        .contains("record family has no SVG representation"));
}

fn three_d(legacy: bool) -> Value {
    let mut source = drawing(legacy);
    source["layers"][0]["threeD"] = json!(true);
    source["propertyHolders"][0]["properties"] = json!([
        {"property":"position","static":[10,0]},{"property":"anchor","static":[10,0]},
        {"property":"scale","static":[200,100]},{"property":"opacity","static":[20],
            "expression":{"enabled":true,"code":"frame+20"}},
        {"property":"positionZ","static":[-999],"expression":{"enabled":true,"code":"frame*1000"}},
        {"property":"rotationX","static":[0]},{"property":"rotationY","static":[0]}]);
    source
}
#[test]
fn real_common_3d_replaces_2d_and_suppresses_original_layer_opacity_and_stroke_scale() {
    for legacy in [false, true] {
        let mut source = three_d(legacy);
        if !legacy {
            for record in source["objects"].as_array_mut().unwrap() {
                record["vector"]["stroke"] = json!({"kind":"solid","r":0,"g":0,"b":0,"a":1});
                record["vector"]["hasRealStroke"] = json!(true);
                record["vector"]["strokeWidth"] = json!(2);
            }
        }
        let o = owner(&source);
        let s = o.acquire_snapshot(0).unwrap();
        let before = encode_storage_project(s.document()).unwrap();
        assert!(prepare_object_exposure_frame(&s, &pins(&s, 2)).is_err());
        let p = packet(&o, &s, 2);
        let plan = plan(&p);
        let target = crate::object_document::PropertyHolderTarget {
            context_id: "scene-root".into(),
            layer_uid: "L1".into(),
            stroke_id: crate::object_document::Presence::Missing,
        };
        // Original outer2D Motion still evaluates opacity before3D suppresses its paint factor.
        assert_eq!(p.sampled_motion_values(&target).unwrap().opacity, 22.);
        // Position is consumed once by3D: global x becomes25/225 at depth2, not a second2D transform.
        assert_eq!(
            starts(&plan),
            [("first".into(), [25., 50.]), ("second".into(), [225., 50.])]
        );
        for command in plan.commands() {
            assert_eq!(
                command.solid().channels()[3].as_f64(),
                Some(if legacy { 0.75 } else { 1. })
            );
            if !legacy {
                assert_eq!(command.style().unwrap().stroke.unwrap().stroke.width, 2.);
            }
        }
        if legacy {
            let text = svg(&plan).unwrap();
            assert!(text.contains("<path d=\"M25,50 C25,50 125,50 125,50"));
            assert!(text.contains("fill-opacity=\"0.75\""));
        }
        assert_eq!(encode_storage_project(s.document()).unwrap(), before);
    }
}

#[test]
fn actual_scene_refuses_unjoined_scaled_stroke_gradient_and_legacy_pathfx_combinations() {
    for (kind, reason) in [
        ("dashed-stroke", "scaled dashed vector stroke awaits"),
        ("gradient", "transformed vector gradient awaits"),
        ("legacy-pathfx", "layer path effects on a legacy record"),
    ] {
        let mut source = drawing(kind == "legacy-pathfx");
        match kind {
            "dashed-stroke" => {
                source["objects"][0]["vector"]["stroke"] =
                    json!({"kind":"solid","r":0,"g":0,"b":0,"a":1});
                source["objects"][0]["vector"]["hasRealStroke"] = json!(true);
                source["objects"][0]["vector"]["dashArray"] = json!([4, 2]);
            }
            "gradient" => {
                source["objects"][0]["vectorExt"] = json!({"fillGradient":{
                "kind":"linear","from":[0,0],"to":[100,60],"stops":[
                    {"offset":0,"color":"#000000"},{"offset":1,"color":"#ffffff"}]}})
            }
            _ => source["layers"][0]["pathFx"] = json!([{"type":"zigzag","enabled":true,"p1":2}]),
        }
        let o = owner(&source);
        let s = o.acquire_snapshot(0).unwrap();
        let before = encode_storage_project(s.document()).unwrap();
        let p = packet(&o, &s, 0);
        let message = format!(
            "{:?}",
            prepare_object_render_scene(&p, &pins(&s, 0)).unwrap_err()
        );
        assert!(message.contains(reason), "{kind}: {message}");
        assert_eq!(encode_storage_project(s.document()).unwrap(), before);
        assert_eq!(o.history_depths(), (0, 0));
    }
}

#[test]
fn stale_common_plan_pin_does_not_publish_a_cached_projection_on_a_different_frame() {
    let o = owner(&drawing(true));
    let s = o.acquire_snapshot(0).unwrap();
    let packet = packet(&o, &s, 0);
    assert!(prepare_object_render_scene(&packet, &pins(&s, 2)).is_err());
    let fresh = packet.clone();
    let plan = plan(&fresh);
    assert_eq!(starts(&plan)[0], ("first".into(), [-155., 7.]));
}

#[test]
fn unjoined_second_record_paint_preserves_its_actual_source_index_and_atomic_scene_refusal() {
    let mut source = drawing(false);
    source["objects"][1]["vector"]["stroke"] = json!({"kind":"solid","r":0,"g":0,"b":0,"a":1});
    source["objects"][1]["vector"]["hasRealStroke"] = json!(true);
    source["objects"][1]["vector"]["dashArray"] = json!([4, 2]);
    let o = owner(&source);
    let s = o.acquire_snapshot(0).unwrap();
    let p = packet(&o, &s, 0);
    assert!(matches!(
        prepare_object_render_scene(&p, &pins(&s, 0)),
        Err(
            crate::object_render_scene::ObjectSceneError::UnsupportedGeometry {
                source_object_index: 1,
                reason: "scaled dashed vector stroke awaits its actual paint dash consumer"
            }
        )
    ));
    assert_eq!(o.history_depths(), (0, 0));
}

#[test]
fn shared_motion_admission_refuses_mask_and_multiple_parent_controls_without_publishing() {
    use crate::evaluation::object_vector_kernels::render_vector_eval::common_layer_motion_target;
    use crate::object_document::{Presence, PropertyHolderTarget};
    let target = PropertyHolderTarget {
        context_id: "scene-root".into(),
        layer_uid: "L1".into(),
        stroke_id: Presence::Missing,
    };
    for legacy in [false, true] {
        let o = owner(&drawing(legacy));
        let s = o.acquire_snapshot(0).unwrap();
        assert!(common_layer_motion_target(s.document(), &target));
    }
    for kind in ["mask", "parentBlend"] {
        let mut source = three_d(false);
        if kind == "mask" {
            // Outside 3D a mask keeps the unjoined route (under the layer's own 3D switch it is projected with the layer:
            // `a_mask_contour_under_3d_is_projected_with_the_layer`).
            source["layers"][0]["threeD"] = json!(false);
            source["objects"][0]["vectorExt"] = json!({"isMask":true,"maskMode":"add"});
        } else {
            source["propertyHolders"][0]["properties"]
                .as_array_mut()
                .unwrap()
                .push(json!({"property":kind,"static":[50]}));
        }
        let o = owner(&source);
        let s = o.acquire_snapshot(0).unwrap();
        let before = encode_storage_project(s.document()).unwrap();
        assert!(!common_layer_motion_target(s.document(), &target), "{kind}");
        let mut effects = None;
        assert!(
            prepare_object_motion_exposure_frame_for_owner(&o, &s, &pins(&s, 2), &mut effects)
                .is_err(),
            "{kind}"
        );
        assert_eq!(encode_storage_project(s.document()).unwrap(), before);
        assert_eq!((o.content_revision(), o.history_depths()), (0, (0, 0)));
    }
    // Unsupported descriptor bytes cannot become an apparently single-parent native layer.
    let mut source = three_d(false);
    source["layers"][0]["parentLayerUid2"] = json!("L2");
    assert!(crate::object_codec::decode_storage_project(source.to_string().as_bytes()).is_err());
    #[cfg(feature = "project_media_codec")]
    {
        let project = json!({"format":"nemo.native-project-document","formatVersion":1,
            "project":{"canvasW":400,"canvasH":200,"fps":24},"drawing":source,
            "viewportReference":null,"assets":[]});
        assert!(NativeObjectHistory::from_project_file(
            "ordinary-batch",
            project.to_string().as_bytes()
        )
        .is_err());
    }
}

#[path = "object_scene_vector_parent.rs"]
mod parent_tests;
#[path = "render_layer_transform_keys.rs"]
mod layer_transform_keys;

// A split promotes element Position to a layer shared with differently authored frames.
fn mixed_authored_position(position: Option<[f64; 2]>) -> Value {
    let mut source = drawing(false);
    let first = source["objects"][0].clone();
    let mut later = drawing(true)["objects"][1].clone();
    later["target"]["frameScope"]["frame"] = json!(3);
    source["objects"] = json!([first, later]);
    source["layers"][0]["timing"]["keys"] = json!([{"frame":0},{"frame":3}]);
    source["propertyHolders"] = match position {
        Some(value) => json!([{"target":{"contextId":"scene-root","layerUid":"L1"},
            "properties":[{"property":"position","static":value}]}]),
        None => json!([]),
    };
    source["compositionOrder"]["contexts"][0]["scopes"] = json!([
        {"frameScope":{"kind":"authored","frame":0},"elements":[
            {"layerUid":"L1","strokeId":"first","naturalPosition":0,"order":{}}]},
        {"frameScope":{"kind":"authored","frame":3},"elements":[
            {"layerUid":"L1","strokeId":"second","naturalPosition":0,"order":{}}]}]);
    source
}

#[test]
fn real_common_position_handles_absent_identity_and_nonzero_across_vector_and_legacy_keys() {
    let mut identity_baseline = std::collections::BTreeMap::new();
    for position in [None, Some([0., 0.]), Some([5., 7.])] {
        let drawing = mixed_authored_position(position);
        let owner = owner(&drawing);
        let snapshot = owner.acquire_snapshot(0).unwrap();
        let before = encode_storage_project(snapshot.document()).unwrap();
        let [dx, dy] = position.unwrap_or([0., 0.]);
        for (frame, id, x) in [(0, "first", 0.), (3, "second", 200.), (0, "first", 0.)] {
            let packet = packet(&owner, &snapshot, frame);
            let selector = pins(&snapshot, frame);
            let scene = prepare_object_render_scene(&packet, &selector)
                .unwrap_or_else(|error| panic!("position={position:?} frame={frame}: {error:?}"));
            let prepared = prepare_object_paint_plan(&scene, &selector).unwrap();
            assert_eq!(starts(&prepared), [(id.into(), [x + dx, dy])]);
            let command = prepared.commands().next().unwrap();
            let actual = command
                .contour()
                .segments()
                .iter()
                .map(|segment| (segment.point, segment.handle_in, segment.handle_out))
                .collect::<Vec<_>>();
            let original = drawing["objects"]
                .as_array()
                .unwrap()
                .iter()
                .find(|record| record["target"]["strokeId"] == id)
                .unwrap();
            let pair = |value: &Value| [value["x"].as_f64().unwrap(), value["y"].as_f64().unwrap()];
            let expected = original["geometry"]["segments"]
                .as_array()
                .unwrap()
                .iter()
                .map(|segment| {
                    let [x, y] = pair(&segment["point"]);
                    (
                        [x + dx, y + dy],
                        pair(&segment["handleIn"]),
                        pair(&segment["handleOut"]),
                    )
                })
                .collect::<Vec<_>>();
            assert_eq!(actual, expected);
            let paint = command.paint().map(|component| component.as_f64().unwrap());
            assert_eq!(
                paint,
                ["r", "g", "b", "a"].map(|key| original["fill"][key].as_f64().unwrap())
            );
            if position.is_none() {
                identity_baseline.insert(frame, (actual, paint));
            } else if position == Some([0., 0.]) {
                assert_eq!(&(actual, paint), identity_baseline.get(&frame).unwrap());
            }
            assert_eq!(packet.records().len(), 1);
            assert_eq!(prepared.commands().len(), 1);
            assert_eq!(
                prepared
                    .commands()
                    .next()
                    .unwrap()
                    .source()
                    .record()
                    .target
                    .frame_scope
                    .frame,
                frame
            );
            assert_eq!(encode_storage_project(snapshot.document()).unwrap(), before);
            assert_eq!(
                (owner.content_revision(), owner.history_depths()),
                (0, (0, 0))
            );
        }
    }
}

/// #2520/#2525: switching a plain layer to 3D through the layer policy, with Position Z and both rotations still at their
/// defaults, projects at depth 0 and must leave every contour where it was (the baseline `toggleLayer3D` invariant).
#[test]
fn switching_a_layer_to_3d_through_the_policy_leaves_the_contours_in_place_until_a_3d_value_moves() {
    let source = drawing(false);
    let mut o = owner(&source);
    let flat = starts(&plan(&packet(&o, &o.acquire_snapshot(0).unwrap(), 2)));
    let switch = |o: &mut NativeObjectHistory, on: bool| {
        let payload = json!({"command":"object.layer.policy.edit","layerUid":"L1","flag":"threeD","value":on});
        let candidate = o.prepare_layer_policy_json(payload.to_string().as_bytes()).unwrap();
        o.commit_layer_policy(candidate).unwrap()
    };
    let at = |o: &NativeObjectHistory| {
        let s = o.acquire_snapshot(o.content_revision()).unwrap();
        starts(&plan(&packet(o, &s, 2)))
    };
    assert_eq!(switch(&mut o, true), 1);
    let near = |a: &[(String, [f64; 2])], b: &[(String, [f64; 2])]| {
        a.len() == b.len()
            && a.iter().zip(b).all(|(x, y)| x.0 == y.0 && (x.1[0] - y.1[0]).abs() < 1e-9 && (x.1[1] - y.1[1]).abs() < 1e-9)
    };
    let on = at(&o);
    assert!(near(&on, &flat), "3D at depth 0 is the 2D picture: {on:?} vs {flat:?}");
    // A real Position Z moves it, and switching back off restores the flat picture exactly.
    let payload = json!({"command":"object.property.edit","target":{"contextId":"scene-root","layerUid":"L1"},
        "property":"positionZ","action":{"kind":"setValue","frame":0,"values":[-400]}});
    let candidate = o.prepare_property_edit_json(payload.to_string().as_bytes()).unwrap();
    o.commit_property_edit(candidate).unwrap();
    for key in ["rotationX", "rotationY"] {
        let payload = json!({"command":"object.property.edit","target":{"contextId":"scene-root","layerUid":"L1"},
            "property":key,"action":{"kind":"setValue","frame":0,"values":[0]}});
        let candidate = o.prepare_property_edit_json(payload.to_string().as_bytes()).unwrap();
        o.commit_property_edit(candidate).unwrap();
    }
    assert!(!near(&at(&o), &flat), "a layer pushed back in depth shrinks toward the centre");
    assert_eq!(switch(&mut o, false), 5);
    assert!(near(&at(&o), &flat), "positionZ is stored but inactive while the switch is off");
}

#[path = "object_scene_vector_batch_3d.rs"]
mod three_d_scene_tests;

/// `per_layer` strokes on each of `strokes / per_layer` layers. Every layer keys Position and Rotation; with `element` every
/// stroke also keys its own Position (element Motion), the shape of a real animated drawing.
fn animated_drawing(strokes: usize, per_layer: usize, element: bool) -> Value {
    let base = drawing(false);
    let template = base["objects"][0].clone();
    let (mut layers, mut order, mut objects, mut holders, mut elements) = (vec![], vec![], vec![], vec![], vec![]);
    let key = |frame: u32, v: Value| json!({"frame":frame,"v":v});
    for layer in 0..strokes.div_ceil(per_layer) {
        let uid = format!("L{layer}");
        layers.push(json!({"layerUid":uid,"timing":{"format":"nemo.native-layer-timing","formatVersion":1,
            "family":"drawing","contextId":"scene-root","keys":[{"frame":0}],"samples":[]}}));
        order.push(json!({"layerUid":uid,"naturalPosition":layer,"order":{}}));
        holders.push(json!({"target":{"contextId":"scene-root","layerUid":uid},"properties":[
            {"property":"position","track":{"keys":[key(0, json!([0,0])),key(23, json!([layer % 50,7]))]}},
            {"property":"rotation","track":{"keys":[key(0, json!([0])),key(23, json!([layer % 30]))]}}]}));
        for n in 0..per_layer.min(strokes - layer * per_layer) {
            let stroke = format!("s{layer}-{n}");
            let mut record = template.clone();
            record["target"] = json!({"contextId":"scene-root","layerUid":uid,"strokeId":stroke,
                "frameScope":{"kind":"authored","frame":0}});
            for s in record["geometry"]["segments"].as_array_mut().unwrap() {
                s["point"]["x"] = json!(s["point"]["x"].as_f64().unwrap() + n as f64);
            }
            objects.push(record);
            elements.push(json!({"layerUid":uid,"strokeId":stroke,"naturalPosition":n,"order":{}}));
            if element {
                holders.push(json!({"target":{"contextId":"scene-root","layerUid":uid,"strokeId":stroke},
                    "properties":[{"property":"position","track":{"keys":[key(0, json!([0,0])),key(23, json!([n % 9,3]))]}}]}));
            }
        }
    }
    json!({"format":"nemo.native-object-document","formatVersion":2,"totalFrames":24,"layers":layers,"objects":objects,
        "propertyHolders":holders,"compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,
            "documentFormatVersion":2,"migration":"explicit-plan-required","referencePolicy":"unresolved","contexts":[{
                "contextId":"scene-root","layers":order,"scopes":[{"frameScope":{"kind":"authored","frame":0},
                    "elements":elements}]}]}})
}

/// Playback cost per frame: the real owner -> evaluated packet -> scene -> paint plan route the viewport takes.
/// `cargo test --release ... playback_cost -- --ignored --nocapture`
#[test]
#[ignore = "timing benchmark"]
fn playback_cost_per_frame_of_animated_vector_documents() {
    for (strokes, per_layer, element) in [(500, 1, false), (2000, 1, false), (500, 10, true), (2000, 10, true)] {
        let o = owner(&animated_drawing(strokes, per_layer, element));
        let s = o.acquire_snapshot(0).unwrap();
        let _ = plan(&packet(&o, &s, 0));
        let started = std::time::Instant::now();
        let mut commands = 0;
        for frame in 0..24 {
            let p = packet(&o, &s, frame);
            commands += plan(&p).commands().len();
        }
        assert_eq!(commands, strokes * 24);
        let ms = started.elapsed().as_secs_f64() * 1000. / 24.;
        println!("playback {strokes} strokes, {per_layer}/layer, element motion {element}: {ms:.2} ms/frame");
    }
}

/// Parents (a chain), then a Null parent, then a Position expression, then a component instance, added one per `level`.
fn mixed_owner(level: u8) -> NativeObjectHistory {
    let mut source = animated_drawing(16, 2, true);
    let layers = source["layers"].as_array_mut().unwrap();
    layers[1]["parentLayerUid"] = json!("L0");
    layers[2]["parentLayerUid"] = json!("L1");
    layers[6]["name"] = json!("Six");
    if level >= 1 {
        layers[3]["isNullLayer"] = json!(true);
        layers[4]["parentLayerUid"] = json!("L3");
        source["objects"].as_array_mut().unwrap().retain(|o| o["target"]["layerUid"] != "L3");
        source["propertyHolders"]
            .as_array_mut()
            .unwrap()
            .retain(|h| h["target"]["layerUid"] != "L3" || h["target"]["strokeId"].is_null());
        for scope in source["compositionOrder"]["contexts"][0]["scopes"].as_array_mut().unwrap() {
            scope["elements"].as_array_mut().unwrap().retain(|e| e["layerUid"] != "L3");
        }
    }
    if level >= 2 {
        source["propertyHolders"][0]["properties"][0] = json!({"property":"position","static":[0,0],
            "expression":{"enabled":true,"code":"[frame*2,frame-3]"}});
    }
    let mut o = owner(&source);
    if level >= 3 {
        let convert = json!({"command":"object.component.convert","contextId":"scene-root","layerUids":["L6"]});
        let candidate = o
            .prepare_component_setup_json(crate::commands::SetupKind::Convert, convert.to_string().as_bytes())
            .unwrap();
        o.commit_component_setup(candidate).unwrap();
    }
    o
}

/// Every command of the plan at every frame, in plan order (source, contour points, paint), or the frame's refusal.
fn mixed_plans(o: &NativeObjectHistory) -> String {
    let s = o.acquire_snapshot(o.content_revision()).unwrap();
    let mut out = String::new();
    for frame in 0..24 {
        let mut effects = None;
        let selector = pins(&s, frame);
        let plan = prepare_object_motion_exposure_frame_for_owner(o, &s, &selector, &mut effects).and_then(|p| {
            let scene = prepare_object_render_scene(&p, &selector).map_err(|e| format!("{e:?}"))?;
            prepare_object_paint_plan(&scene, &selector).map_err(|e| format!("{e:?}"))
        });
        match plan {
            Ok(plan) => {
                for c in plan.commands() {
                    let points: Vec<_> = c.contour().segments().iter().map(|s| s.point).collect();
                    let stroke = &c.source().record().target.stroke_id;
                    out += &format!("{frame} {stroke} {points:?} {:?}\n", c.paint());
                }
            }
            Err(error) => out += &format!("{frame} refused {error}\n"),
        }
    }
    out
}

fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

/// Plans of the mixed documents, recorded on the base revision before the revision index existed: lookups through the
/// index and the per-revision memos leave every evaluated contour, paint and refusal identical.
#[test]
fn mixed_document_plans_are_unchanged_by_the_revision_index() {
    let mut recorded = vec![];
    for level in 0..4 {
        let o = mixed_owner(level);
        let first = mixed_plans(&o);
        assert_eq!(first, mixed_plans(&o), "a warm memo answers what a cold one did");
        let refused = first.lines().filter(|l| l.contains(" refused ")).count();
        recorded.push((first.lines().count(), refused, fnv(&first)));
        if std::env::var_os("NEMO_PRINT_MIXED_PLANS").is_some() {
            println!("mixed plans {level}: {:?}\n{}", recorded[level as usize], first.lines().take(3).collect::<Vec<_>>().join("\n"));
        }
    }
    // Recorded on the base revision (1a9e7c2d): three rendered documents and the component one the frame refuses.
    let base: [(usize, usize, u64); 4] = [
        (384, 0, 10516629132520414807),
        (336, 0, 16415319424624003945),
        (336, 0, 10447838352824589461),
        (24, 24, 7636155589200576955),
    ];
    assert_eq!(recorded, base);
}

/// Each keyed lookup of the revision index answers exactly what the document scan it replaced answers, for every holder,
/// layer and record target of the mixed document (scene and component contexts) and for absent ones.
#[test]
fn revision_index_lookups_match_the_document_scans() {
    use crate::evaluation::object_vector_kernels::render_vector_eval::{
        common_layer_motion_target, common_layer_motion_target_at,
    };
    use crate::object_document::{Presence, PropertyHolderTarget};
    use crate::object_frame_packet::SnapshotIndex;
    let o = mixed_owner(3);
    let s = o.acquire_snapshot(o.content_revision()).unwrap();
    let document = s.document();
    assert!(document.component_set().is_some(), "the mixed document holds a component");
    let index = SnapshotIndex::of(&s);
    let target = |context: &str, layer: &str, stroke: Option<&str>| PropertyHolderTarget {
        context_id: context.to_owned(),
        layer_uid: layer.to_owned(),
        stroke_id: stroke.map_or(Presence::Missing, |s| Presence::Present(s.to_owned())),
    };
    let holders = document.property_holders().unwrap_or(&[]);
    let mut targets: Vec<_> = holders.iter().map(|h| h.target().clone()).collect();
    for record in document.objects() {
        let t = &record.target;
        targets.push(target(&t.context_id, &t.layer_uid, Some(&t.stroke_id)));
        targets.push(target(&t.context_id, &t.layer_uid, None));
        targets.push(target(&t.context_id, &t.layer_uid, Some("absent")));
    }
    for layer in document.layers() {
        targets.push(target("scene-root", layer.layer_uid(), None));
        targets.push(target("other", layer.layer_uid(), None));
    }
    for component in &document.component_set().unwrap().components {
        for layer in component.layers() {
            targets.push(target(component.symbol_id(), layer.layer_uid(), None));
        }
    }
    targets.push(target("scene-root", "absent", None));
    let mut motion = 0;
    for t in &targets {
        let scanned: Vec<_> = holders.iter().filter(|h| h.target() == t).collect();
        let indexed: Vec<_> = index.holders(document, t).collect();
        let same = |a: &[&crate::object_document::PropertyHolder], b: &[&crate::object_document::PropertyHolder]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| std::ptr::eq(*x, *y))
        };
        assert!(same(&indexed, &scanned), "{t:?}");
        let first = index.first_holder(document, t);
        assert!(first.is_some() == !scanned.is_empty() && first.is_none_or(|h| std::ptr::eq(h, scanned[0])));
        let retained = holders.iter().any(|h| h.target() == t && h.has_retained_mesh_source());
        assert_eq!(index.retains_mesh_source(t), retained, "{t:?}");
        let records: Vec<_> = document
            .objects()
            .iter()
            .filter(|r| r.target.context_id == t.context_id() && r.target.layer_uid == t.layer_uid())
            .map(|r| r as *const _)
            .collect();
        assert_eq!(index.layer_objects(document, t).map(|r| r as *const _).collect::<Vec<_>>(), records);
        assert_eq!(
            index.layer(t.layer_uid()),
            document.layers().iter().position(|l| l.layer_uid() == t.layer_uid())
        );
        let ordered = document.composition_order.value().and_then(|o| o.contexts.iter().find(|c| c.context_id == "scene-root"))
            .is_some_and(|c| c.layers.iter().any(|l| l.layer_uid == t.layer_uid()));
        assert_eq!(index.ordered_in_scene(t.layer_uid()), ordered);
        for _ in 0..2 {
            assert_eq!(common_layer_motion_target_at(&s, t), common_layer_motion_target(document, t), "{t:?}");
        }
        motion += usize::from(common_layer_motion_target(document, t));
        if let Some(holder) = scanned.first() {
            for property in ["position", "rotation", "opacity", "vtx0"] {
                assert_eq!(
                    holder.metadata_with_retained(document, property, Some(retained)),
                    holder.metadata_in_document(document, property),
                    "{t:?} {property}"
                );
            }
        }
    }
    assert!(motion > 0 && targets.len() > 60, "{motion} common layers of {} targets", targets.len());
}
