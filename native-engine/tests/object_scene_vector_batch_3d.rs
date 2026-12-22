//! #2520/#2525: the 3D layer in the common vector batch: a gradient keeps its raw endpoints and a layer parented to a 3D layer keeps
//! that parent's 2D Motion. Same fixtures as the parent module. Also the playback cost benchmark and the revision-index
//! parity tests, which evaluate whole documents through the same real owner -> packet -> plan route.
use super::*;

/// #2520/#2525: a gradient under 3D keeps its raw endpoints (the baseline projects the geometry and leaves the paint alone),
/// where the scene used to refuse the whole frame.
#[test]
fn a_gradient_fill_under_3d_builds_and_keeps_its_raw_endpoints() {
    let mut source = three_d(false);
    source["objects"][0]["vectorExt"] = json!({"fillGradient":{
        "kind":"linear","from":[0,0],"to":[100,60],"stops":[
            {"offset":0,"color":"#000000"},{"offset":1,"color":"#ffffff"}]}});
    let o = owner(&source);
    let s = o.acquire_snapshot(0).unwrap();
    let p = packet(&o, &s, 2);
    let plan = plan(&p);
    let ramps: Vec<String> = plan
        .commands()
        .filter_map(|c| c.style().ok().and_then(|style| style.fill.gradient().map(|g| format!("{:?}", g.geometry))))
        .collect();
    assert_eq!(ramps.len(), 1, "the one gradient record keeps its ramp");
    assert_eq!(ramps[0], "Linear { from: [0.0, 0.0], to: [100.0, 60.0] }", "Position (10, 0) moves the geometry, not the ramp");
}

/// #2520/#2525: a layer parented to a 3D layer keeps the chain of that parent's 2D Motion (baseline `computeMotionMat`
/// ignores the parent's 3D), so the frame is available and the child sits where it does under the same parent switched off.
#[test]
fn a_child_of_a_3d_layer_takes_the_parents_2d_motion_like_the_flat_parent() {
    let child_at = |parent_3d: bool| {
        let mut source = three_d(false);
        source["layers"][0]["threeD"] = json!(parent_3d);
        let mut record = source["objects"][0].clone();
        record["target"]["layerUid"] = json!("L2");
        record["target"]["strokeId"] = json!("child");
        source["objects"].as_array_mut().unwrap().push(record);
        source["layers"].as_array_mut().unwrap().push(json!({"layerUid":"L2","parentLayerUid":"L1",
            "timing":{"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing","contextId":"scene-root","keys":[{"frame":0}],"samples":[]}}));
        let context = &mut source["compositionOrder"]["contexts"][0];
        context["layers"].as_array_mut().unwrap().push(json!({"layerUid":"L2","naturalPosition":1,"order":{}}));
        context["scopes"][0]["elements"].as_array_mut().unwrap()
            .push(json!({"layerUid":"L2","strokeId":"child","naturalPosition":0,"order":{}}));
        let o = owner(&source);
        let s = o.acquire_snapshot(0).unwrap();
        let p = packet(&o, &s, 2);
        starts(&plan(&p)).into_iter().find(|(id, _)| id == "child").unwrap().1
    };
    let flat = child_at(false);
    let under_3d = child_at(true);
    assert_eq!(flat, under_3d);
    // The parent's Motion (scale 200% / 100%, Position 10) really moved it.
    assert_ne!(flat, [0., 0.]);
}

/// #2520: a mask contour of a 3D layer is projected with the layer (the baseline mask path is a child of the layer, so it takes the
/// same vertex projector), where the scene used to refuse the mixed layer. The mask lands where the same contour lands as a
/// plain vector of that layer; switching 3D off keeps the flat mask.
#[test]
fn a_mask_contour_under_3d_is_projected_with_the_layer() {
    let build = |three_d_on: bool, mask: bool| {
        let mut source = three_d(false);
        source["layers"][0]["threeD"] = json!(three_d_on);
        source["propertyHolders"][0]["properties"] = json!([
            {"property":"positionZ","static":[2000]},{"property":"rotationX","static":[0]},{"property":"rotationY","static":[25]}]);
        if mask {
            source["objects"][1]["vectorExt"] = json!({"isMask":true,"maskMode":"add","maskFeather":0});
        }
        let o = owner(&source);
        let s = o.acquire_snapshot(0).unwrap();
        let p = packet(&o, &s, 0);
        let plan = plan(&p);
        let first = if mask {
            let inputs = plan.mask_inputs();
            let layer = inputs.layer(0).expect("the layer's mask inputs");
            assert_eq!(layer.masks().len(), 1);
            match plan.mask_path(&layer.masks()[0]).unwrap().elements()[0] {
                vello::kurbo::PathEl::MoveTo(point) => [point.x, point.y],
                other => panic!("{other:?}"),
            }
        } else {
            starts(&plan).into_iter().find(|(id, _)| id == "second").unwrap().1
        };
        first
    };
    let as_vector = build(true, false);
    let as_mask = build(true, true);
    assert_eq!(as_vector, as_mask, "the mask takes the layer's projection");
    let flat_mask = build(false, true);
    assert_ne!(flat_mask, as_mask, "the projection really moved it");
}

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
    let flat = [(500, 1, false), (2000, 1, false), (500, 10, true), (2000, 10, true), (500, 500, true), (2000, 2000, true)];
    let parented = [(500, "one parent"), (2000, "one parent"), (500, "chains of 5"), (2000, "chains of 5")];
    let cases = flat.map(|(n, per_layer, element)| (n, per_layer, element, "no parent"));
    for (strokes, per_layer, element, parents) in cases.into_iter().chain(parented.map(|(n, p)| (n, 1, false, p))) {
        let mut source = animated_drawing(strokes, per_layer, element);
        for (i, layer) in source["layers"].as_array_mut().unwrap().iter_mut().enumerate() {
            match parents {
                "one parent" if i > 0 => layer["parentLayerUid"] = json!("L0"),
                "chains of 5" if i % 5 > 0 => layer["parentLayerUid"] = json!(format!("L{}", i - 1)),
                _ => {}
            }
        }
        let o = owner(&source);
        let s = o.acquire_snapshot(0).unwrap();
        let cold = std::time::Instant::now();
        let _ = plan(&packet(&o, &s, 0));
        let cold = cold.elapsed().as_secs_f64() * 1000.;
        let started = std::time::Instant::now();
        let mut commands = 0;
        for frame in 0..24 {
            let p = packet(&o, &s, frame);
            commands += plan(&p).commands().len();
        }
        assert_eq!(commands, strokes * 24);
        let ms = started.elapsed().as_secs_f64() * 1000. / 24.;
        println!("playback {strokes} strokes, {per_layer}/layer, element motion {element}, {parents}: {ms:.2} ms/frame, first {cold:.1} ms");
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
    if level >= 3 {
        // Per-element keys cannot be drawn inside a component yet, so Convert refuses them; L6 keeps its layer Motion.
        source["propertyHolders"]
            .as_array_mut()
            .unwrap()
            .retain(|h| h["target"]["layerUid"] != "L6" || h["target"]["strokeId"].is_null());
    }
    if level >= 4 {
        // Stroke ids shared across layers (and, after the conversion, across contexts): s0-1 and s5-1 both become s-1.
        let mut text = source.to_string();
        for layer in 0..8 {
            text = text.replace(&format!("\"s{layer}-"), "\"s-");
        }
        source = serde_json::from_str(&text).unwrap();
        // One stroke id that only a reference-scope record holds: no authored record answers for it.
        let mut reference = source["objects"][0].clone();
        reference["target"]["strokeId"] = json!("reference-only");
        reference["target"]["frameScope"]["kind"] = json!("reference");
        source["objects"].as_array_mut().unwrap().push(reference);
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

/// Every command of the plan at every frame, in plan order (source, contour points, paint), then each placed component
/// paint (path and style), or the frame's refusal.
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
                // Placed component paints are not plan commands: their path and style are part of the row too.
                for entry in crate::object_render_scene::ordered_entries(&plan) {
                    if let crate::object_render_scene::PaintEntry::Component(paint) = entry {
                        let stroke = &paint.record.target.stroke_id;
                        out += &format!("{frame} component {stroke} {:?} {:?}\n", paint.path.elements(), paint.style);
                    }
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
    // Rows 0-2 recorded on the base revision (1a9e7c2d). Row 3 was (24, 24, 7636155589200576955) there: a converted
    // instance's own layer Motion refused every frame (the blank page of "Convert to component" on a keyed layer). It is
    // re-recorded on this branch now that the placed component draws by the instance's Position and Rotation; with its
    // component paints in the row it pins that output, but no base value exists to compare it with.
    let base: [(usize, usize, u64); 4] = [
        (384, 0, 10516629132520414807),
        (336, 0, 16415319424624003945),
        (336, 0, 10447838352824589461),
        (336, 0, 8010383349648909823),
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
    record_lookups_match_the_document_scans(&o, &targets);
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
        if let Some(stroke) = t.stroke_id() {
            let authored = index.layer_objects(document, t).any(|r| {
                r.target.stroke_id == stroke && r.target.frame_scope.kind == crate::object_document::FrameScopeKind::Authored
            });
            assert_eq!(index.authored_record(t.context_id(), t.layer_uid(), stroke), authored, "{t:?}");
        }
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

/// The same parity on the document whose stroke ids repeat across layers and contexts, plus the record lookups.
#[test]
fn revision_index_record_lookups_match_the_document_scans_with_shared_stroke_ids() {
    use crate::object_document::{Presence, PropertyHolderTarget};
    let o = mixed_owner(4);
    let s = o.acquire_snapshot(o.content_revision()).unwrap();
    let document = s.document();
    let shared = document.objects().iter().filter(|r| r.target.stroke_id == "s-1").count();
    assert!(shared > 2, "{shared} records share one stroke id");
    assert!(document.objects().iter().any(|r| r.target.frame_scope.kind == FrameScopeKind::Reference));
    let mut targets = vec![];
    for record in document.objects() {
        for layer in document.layers().iter().map(|l| l.layer_uid()).chain([record.target.layer_uid.as_str()]) {
            targets.push(PropertyHolderTarget {
                context_id: record.target.context_id.clone(),
                layer_uid: layer.to_owned(),
                stroke_id: Presence::Present(record.target.stroke_id.clone()),
            });
        }
    }
    record_lookups_match_the_document_scans(&o, &targets);
    // The Motion route refuses a document holding a converted component, so the scene packet comes from level 2 and the
    // component packet from the component-context frame fixture.
    let scene = mixed_owner(2);
    let snapshot = scene.acquire_snapshot(scene.content_revision()).unwrap();
    let scene_context = source_layer_lookups_match_the_scans(&snapshot, &packet(&scene, &snapshot, 5));
    use crate::object_frame_packet::context_frame_tests as fixture;
    let snapshot = fixture::admitted(&fixture::source());
    let component =
        crate::object_frame_packet::prepare_object_frame(&snapshot, &fixture::selector(&snapshot, "sym_comp", 7)).unwrap();
    let component_context = source_layer_lookups_match_the_scans(&snapshot, &component);
    assert_eq!([scene_context, component_context], ["scene-root", "sym_comp"]);
}

/// Each keyed record lookup (`authored_record`, `layer_object_indices`, `AuthoredRecords`) against the document scan it
/// replaced, for every target and every stroke id of the document.
fn record_lookups_match_the_document_scans(o: &NativeObjectHistory, targets: &[crate::object_document::PropertyHolderTarget]) {
    use crate::evaluation::object_vector_kernels::render_vector_eval::params::AuthoredRecords;
    use crate::object_frame_packet::SnapshotIndex;
    let s = o.acquire_snapshot(o.content_revision()).unwrap();
    let document = s.document();
    let index = SnapshotIndex::of(&s);
    let authored = AuthoredRecords::of(document);
    let mut strokes: Vec<_> = document.objects().iter().map(|r| r.target.stroke_id.as_str()).collect();
    strokes.extend(["absent"]);
    let mut found = 0;
    for t in targets {
        let on_layer = |r: &&crate::object_document::ObjectRecord| {
            r.target.context_id == t.context_id() && r.target.layer_uid == t.layer_uid()
        };
        let indices: Vec<_> = (0..document.objects().len()).filter(|&i| on_layer(&&document.objects()[i])).collect();
        assert_eq!(index.layer_object_indices(t.context_id(), t.layer_uid()), indices, "{t:?}");
        for &stroke in &strokes {
            let scanned: Vec<_> = document
                .objects()
                .iter()
                .filter(on_layer)
                .filter(|r| r.target.stroke_id == stroke && r.target.frame_scope.kind == FrameScopeKind::Authored)
                .map(|r| r as *const _)
                .collect();
            let keyed: Vec<_> = authored.of_stroke(t, stroke).map(|r| r as *const _).collect();
            assert_eq!(keyed, scanned, "{t:?} {stroke}");
            assert_eq!(index.authored_record(t.context_id(), t.layer_uid(), stroke), !scanned.is_empty(), "{t:?} {stroke}");
            found += usize::from(!scanned.is_empty());
        }
    }
    assert!(found > 0, "some targets hold authored records");
}

/// The parent chain's source-layer position against the scan of the packet's source layers, for every layer uid of the
/// document and its components. Returns the packet's context.
fn source_layer_lookups_match_the_scans(s: &ObjectSnapshot, packet: &ObjectFramePacket) -> String {
    let document = s.document();
    let index = crate::object_frame_packet::SnapshotIndex::of(s);
    let mut uids: Vec<_> = document.layers().iter().map(|l| l.layer_uid().to_owned()).collect();
    for component in document.component_set().iter().flat_map(|set| &set.components) {
        uids.extend(component.layers().iter().map(|l| l.layer_uid().to_owned()));
    }
    uids.push("absent".to_owned());
    let mut found = 0;
    for uid in &uids {
        let scanned = packet.source_layers().iter().position(|l| l.layer_uid() == uid);
        assert_eq!(super::super::batch::parent::source_layer_index(packet, &index, uid), scanned, "{uid}");
        found += usize::from(scanned.is_some());
    }
    assert!(found > 0 && found < uids.len(), "{found} of {} uids are the packet's layers", uids.len());
    packet.context_id().to_owned()
}

/// A child turns about the middle of what its parent shows at the held key: not the parent's later drawing, and a posed
/// stroke as posed. The parent's reference drawing of the same frame is not part of its rest geometry either.
#[test]
fn a_parent_pivots_about_its_held_and_posed_drawing_only() {
    use super::super::batch::parent::{chain, rest, Ancestors};
    use crate::evaluation::object_image_mesh_kernels::rig_pose_eval::{PosedSegment, PosedStroke, RigPoseEvaluation};
    let mut source = animated_drawing(2, 1, false);
    source["layers"][1]["parentLayerUid"] = json!("L0");
    source["layers"][0]["timing"]["keys"] = json!([{"frame":0},{"frame":12}]);
    let mut later = source["objects"][0].clone();
    later["target"]["strokeId"] = json!("later");
    later["target"]["frameScope"]["frame"] = json!(12);
    for s in later["geometry"]["segments"].as_array_mut().unwrap() {
        s["point"]["x"] = json!(s["point"]["x"].as_f64().unwrap() + 300.);
    }
    source["objects"].as_array_mut().unwrap().push(later);
    source["compositionOrder"]["contexts"][0]["scopes"].as_array_mut().unwrap().push(json!({"frameScope":{"kind":"authored","frame":12},
        "elements":[{"layerUid":"L0","strokeId":"later","naturalPosition":0,"order":{}}]}));
    let o = owner(&source);
    let s = o.acquire_snapshot(0).unwrap();
    // The drawing spans [0,0]-[100,60]; L0 keys no Anchor.
    let mut poses = std::collections::BTreeMap::new();
    let pivot = |poses: &_, frame| chain(&packet(&o, &s, frame), 1, poses, &Ancestors::default()).unwrap()[0].pivot;
    assert_eq!([pivot(&poses, 5), pivot(&poses, 13)], [[50., 30.], [350., 30.]]);
    let posed = s.document().objects()[0].geometry.segments.iter().map(|s| PosedSegment {
        point: [s.point.x.as_f64().unwrap() + 40., s.point.y.as_f64().unwrap()],
        handle_in: [0., 0.],
        handle_out: [0., 0.],
    });
    let stroke = PosedStroke { stroke_id: "s0-0".into(), closed: true, segments: posed.collect() };
    poses.insert(0, Ok(RigPoseEvaluation { instance_id: String::new(), document_id: String::new(), content_revision: 0,
        snapshot_id: String::new(), layer_uid: "L0".into(), frame: 5, source_frame: 0, binds: vec![], strokes: vec![stroke], meshes: vec![] }));
    assert_eq!(pivot(&poses, 5), [90., 30.]);
    // A layer holding a reference drawing takes no Motion yet, so this one reads the rest geometry itself.
    let mut source = animated_drawing(1, 1, false);
    source["propertyHolders"] = json!([]);
    let mut reference = source["objects"][0].clone();
    reference["target"]["frameScope"]["kind"] = json!("reference");
    source["objects"].as_array_mut().unwrap().push(reference);
    let o = owner(&source);
    let s = o.acquire_snapshot(0).unwrap();
    assert_eq!(rest(&packet(&o, &s, 5), 0, &Default::default(), &Ancestors::default()).unwrap().len(), 1);
}

/// A duplicator copy of a stroke with its own keys carries them: the same drawing without element keys sits 3 px higher.
#[test]
fn duplicator_geometry_carries_the_element_position() {
    use crate::evaluation::object_vector_kernels::render_vector_eval::duplicator_geometry;
    let points = |element: bool| {
        let mut source = animated_drawing(1, 1, element);
        // Layer Rotation keys have no duplicator route: keep only the element holder.
        source["propertyHolders"].as_array_mut().unwrap().retain(|h| !h["target"]["strokeId"].is_null());
        let o = owner(&source);
        let s = o.acquire_snapshot(0).unwrap();
        let (segments, _) = duplicator_geometry(&packet(&o, &s, 23), &s.document().objects()[0], 0).unwrap();
        segments.into_iter().map(|s| s.point).collect::<Vec<_>>()
    };
    let moved: Vec<_> = points(false).into_iter().map(|[x, y]| [x, y + 3.]).collect();
    assert_eq!(points(true), moved);
}
