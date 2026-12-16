//! Atomic refusal controls for the tween family and its sealed revision candidate.
use super::*;
use crate::request_receipts::DispatchErrorCode;
fn state(o: &NativeObjectHistory) -> (u64, (usize, usize), String, Vec<u8>) {
    (
        o.content_revision(),
        o.history_depths(),
        o.acquire_snapshot(o.content_revision())
            .unwrap()
            .snapshot_id()
            .into(),
        bytes(o),
    )
}
#[test]
fn native_tween_refusals_preserve_revision_bytes_and_redo() {
    let c = fixture_cases()
        .into_iter()
        .find(|c| c["input"]["name"] == "move")
        .unwrap();
    let mut o =
        NativeObjectHistory::new("refusals", document(&c["input"]["frames"], true)).unwrap();
    let payload = json!({"command":"object.tween.generate","layerUid":"L0"});
    let q = request(&o, "seed", "tween.generate", payload.clone());
    assert_eq!(dispatch(&mut o, &q)["ok"], true);
    let q = request(&o, "undo", "undo", json!({"command":"object.undo"}));
    assert_eq!(dispatch(&mut o, &q)["ok"], true);
    assert_eq!(o.history_depths(), (0, 1));
    let before = state(&o);
    for (i,bad)in [json!({"command":"object.tween.generate","layerUid":"missing"}),
        json!({"command":"object.tween.split","layerUid":"L0"}),
        json!({"command":"object.tween.generate","layerUid":"L0","unexpected":true}),
        json!({"command":"object.tween.generate","layerUid":"L0","starts":[999]}),
        json!({"command":"object.tween.generate","layerUid":"L0","starts":[0],"selection":[0]}),
        json!({"command":"object.tween.generate","layerUid":"L0","options":{"resamplePoints":1,"step":1,"skipManual":true,"easing":[]}})].into_iter().enumerate(){
        let q=request(&o,&format!("invalid-{i}"),"tween.generate",bad);assert_eq!(dispatch(&mut o,&q)["ok"],false);assert_eq!(state(&o),before);
    }
    for i in 0..5 {
        let mut q = request(
            &o,
            &format!("envelope-{i}"),
            "tween.generate",
            payload.clone(),
        );
        match i {
            0 => q.instance_id = "wrong".into(),
            1 => q.document_id = "wrong".into(),
            2 => q.expected_revision = Some(999),
            3 => q.cancelled_before_dispatch = true,
            _ => q.api_version = 1,
        }
        assert_eq!(dispatch(&mut o, &q)["ok"], false);
        assert_eq!(state(&o), before);
    }
    assert!(o
        .owner
        .prepare_tween_json(
            "command.document.object.tween.generate",
            br#"{"command":"object.tween.generate","layerUid":"L0","layerUid":"L0"}"#
        )
        .is_err());
    assert_eq!(state(&o), before);
    let candidate = o
        .owner
        .prepare_tween_json(
            "command.document.object.tween.generate",
            &serde_json::to_vec(&payload).unwrap(),
        )
        .unwrap();
    let q = request(&o, "fresh", "tween.generate", payload);
    assert_eq!(dispatch(&mut o, &q)["ok"], true);
    let after = state(&o);
    assert_eq!(
        o.owner.commit_tween(candidate),
        Err(DispatchErrorCode::StaleRevision)
    );
    assert_eq!(state(&o), after);
}
#[test]
fn native_tween_store_and_texture_unknown_fields_are_refused_on_reopen() {
    let c = fixture_cases()
        .into_iter()
        .find(|c| c["input"]["name"] == "texture-both")
        .unwrap();
    let mut o = NativeObjectHistory::new("strict", document(&c["input"]["frames"], true)).unwrap();
    let q = request(
        &o,
        "generate",
        "tween.generate",
        json!({"command":"object.tween.generate","layerUid":"L0"}),
    );
    assert_eq!(dispatch(&mut o, &q)["ok"], true);
    let saved = bytes(&o);
    let wire: Value = serde_json::from_slice(&saved).unwrap();
    let mut bad = wire.clone();
    bad["tweens"]["layers"][0]["options"]["step"] = json!(0);
    assert!(decode_storage_project(&serde_json::to_vec(&bad).unwrap()).is_err());
    let mut bad = wire.clone();
    bad["tweens"]["unexpected"] = json!(true);
    assert!(decode_storage_project(&serde_json::to_vec(&bad).unwrap()).is_err());
    let mut bad = wire;
    bad["objects"][0]["vectorExt"]["brushTexture"]["unexpected"] = json!(true);
    assert!(decode_storage_project(&serde_json::to_vec(&bad).unwrap()).is_err());
    assert_eq!(bytes(&o), saved);
}

#[test]
fn native_tween_d13_retime_preserves_options_and_rekeys_only_original_motion_arcs() {
    let c = fixture_cases()
        .into_iter()
        .find(|c| c["input"]["name"] == "force-arc")
        .unwrap();
    let mut doc = document(&c["input"]["frames"], true);
    doc.motion_arcs = crate::object_document::Presence::Present(
        serde_json::from_value(c["input"]["motionArcs"].clone()).unwrap(),
    );
    let mut owner = NativeObjectHistory::new("tween-retime", doc).unwrap();
    let q = request(
        &owner,
        "generate",
        "tween.reassign",
        json!({"command":"object.tween.reassign","layerUid":"L0","options":c["input"]["options"],"span":c["input"]["span"]}),
    );
    assert_eq!(dispatch(&mut owner, &q)["ok"], true);
    let before = bytes(&owner);
    let settings = head(&owner).tweens.clone();
    let q = request(
        &owner,
        "move",
        "layer.key.move",
        json!({"command":"object.layer.key.move","layerUid":"L0","activeLayerUid":"L0","from":5,"to":4}),
    );
    assert_eq!(dispatch(&mut owner, &q)["ok"], true);
    assert_eq!(head(&owner).tweens, settings);
    let value = serde_json::to_value(head(&owner).motion_arcs.value().unwrap()).unwrap();
    assert!(value.get("L0:0-5--1").is_none());
    assert_eq!(value["L0:0-4--1"], c["input"]["motionArcs"]["L0:0-5--1"]);
    let saved = bytes(&owner);
    assert_eq!(decode_storage_project(&saved).unwrap().tweens, settings);
    let q = request(
        &owner,
        "undo-move",
        "undo",
        json!({"command":"object.undo"}),
    );
    assert_eq!(dispatch(&mut owner, &q)["ok"], true);
    assert_eq!(bytes(&owner), before);
}

#[test]
fn native_tween_pressure_output_capacity_is_unavailable_without_mutation() {
    let c = fixture_cases()
        .into_iter()
        .find(|c| c["input"]["name"] == "pressure-pair")
        .unwrap();
    let mut doc = document(&c["input"]["frames"], true);
    for r in &mut doc.objects {
        if let crate::object_document::Presence::Present(ext) = &mut r.vector_ext {
            if let crate::object_document::Presence::Present(pressure) = &mut ext.pressure {
                if let crate::object_document::Presence::Present(center) =
                    &mut pressure.center_segments
                {
                    // Past the 8192 samples a centreline may take (6 units each): a refit cannot help.
                    for p in center {
                        p.point.x = serde_json::Number::from_f64(p.point.x.as_f64().unwrap() * 1000.)
                            .unwrap();
                    }
                }
            }
        }
    }
    let mut owner = NativeObjectHistory::new("pressure-capacity", doc).unwrap();
    let before = bytes(&owner);
    let q = request(
        &owner,
        "oversize",
        "tween.generate",
        json!({"command":"object.tween.generate","layerUid":"L0"}),
    );
    let reply = dispatch(&mut owner, &q);
    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(reply["error"]["code"], "unavailable", "{reply}");
    assert_eq!(owner.content_revision(), 0);
    assert_eq!(owner.history_depths(), (0, 0));
    assert_eq!(bytes(&owner), before);
}

#[test]
fn native_tween_operation_mismatch_refuses_before_layer_lookup_or_baking() {
    let c = fixture_cases()
        .into_iter()
        .find(|c| c["input"]["name"] == "move")
        .unwrap();
    let mut owner =
        NativeObjectHistory::new("mismatch", document(&c["input"]["frames"], true)).unwrap();
    let before = state(&owner);
    // The planner would return NotFound. InvalidRequest proves envelope equality wins.
    let q = request(
        &owner,
        "mismatch",
        "tween.generate",
        json!({"command":"object.tween.regenerate","layerUid":"missing"}),
    );
    let reply = dispatch(&mut owner, &q);
    assert_eq!(reply["error"]["code"], "invalid_request", "{reply}");
    assert_eq!(state(&owner), before);
}

fn refuse_limit(frames: Value) {
    let mut owner = NativeObjectHistory::new("limits", document(&frames, true)).unwrap();
    let before = state(&owner);
    let q = request(
        &owner,
        "limit",
        "tween.generate",
        json!({"command":"object.tween.generate","layerUid":"L0"}),
    );
    let reply = dispatch(&mut owner, &q);
    assert_eq!(reply["error"]["code"], "unavailable", "{reply}");
    assert_eq!(state(&owner), before);
}

#[test]
fn native_tween_stroke_limit_refuses_before_cubic_matcher() {
    let c = fixture_cases()
        .into_iter()
        .find(|c| c["input"]["name"] == "move")
        .unwrap();
    let mut frames = c["input"]["frames"].clone();
    let seed = frames[0]["strokes"][0].clone();
    frames[0]["strokes"] = Value::Array(
        (0..=crate::tween_kernels::limits::STROKES_PER_FRAME)
            .map(|i| {
                let mut s = seed.clone();
                s["strokeId"] = json!(format!("a-{i}"));
                s
            })
            .collect(),
    );
    refuse_limit(frames);
}

#[test]
fn native_tween_span_limit_refuses_before_generation() {
    let c = fixture_cases()
        .into_iter()
        .find(|c| c["input"]["name"] == "move")
        .unwrap();
    let frame = c["input"]["frames"][0].clone();
    refuse_limit(Value::Array(vec![
        frame;
        crate::tween_kernels::limits::SPANS_PER_REQUEST
            + 2
    ]));
}

#[test]
fn native_tween_dab_pair_limit_refuses_without_publishing_partial_frames() {
    let c = fixture_cases()
        .into_iter()
        .find(|c| c["input"]["name"] == "texture-both")
        .unwrap();
    let mut frames = vec![json!({"strokes":[]}); 500];
    frames[0] = c["input"]["frames"][0].clone();
    frames[499] = c["input"]["frames"][3].clone();
    refuse_limit(Value::Array(frames));
}

#[test]
fn native_tween_bake_limit_refuses_before_project_resource_work() {
    let c = fixture_cases()
        .into_iter()
        .find(|c| c["input"]["name"] == "bitmap-both")
        .unwrap();
    let n = crate::tween_kernels::limits::BAKES_PER_COMMAND + 3;
    let mut frames = vec![json!({"strokes":[]}); n];
    frames[0] = c["input"]["frames"][0].clone();
    frames[n - 1] = c["input"]["frames"][2].clone();
    // Strip held endpoint raster companions: the planner limit is reachable with
    // a bare document and therefore precedes the unavailable project/bake seam.
    for frame in &mut frames {
        frame["strokes"]
            .as_array_mut()
            .unwrap()
            .retain(|s| s["isRaster"] != true);
    }
    refuse_limit(Value::Array(frames));
}

#[test]
fn native_tween_noop_and_replay_receipts_preserve_revision_and_history() {
    let c = fixture_cases()
        .into_iter()
        .find(|c| c["input"]["name"] == "move")
        .unwrap();
    let frames = json!([c["input"]["frames"][0].clone()]);
    let mut owner = NativeObjectHistory::new("noop", document(&frames, true)).unwrap();
    let before = state(&owner);
    let q = request(
        &owner,
        "noop",
        "tween.generate",
        json!({"command":"object.tween.generate","layerUid":"L0"}),
    );
    let reply = dispatch(&mut owner, &q);
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["result"]["applied"], false, "{reply}");
    assert_eq!(reply["result"]["historyEntriesAdded"], 0, "{reply}");
    let replay = dispatch(&mut owner, &q);
    assert_eq!(replay["ok"], true, "{replay}");
    assert_eq!(replay["result"], reply["result"]);
    assert_eq!(state(&owner), before);
}

#[test]
fn native_tween_stamping_seed_is_persisted_per_pair_and_never_on_dabs() {
    let c = fixture_cases()
        .into_iter()
        .find(|c| c["input"]["name"] == "texture-both")
        .unwrap();
    let mut frames = c["input"]["frames"].clone();
    frames[0]["strokes"][0]["strokeSeed"] = json!(99);
    frames[3]["strokes"][0]["strokeSeed"] = json!(88);
    let mut owner = NativeObjectHistory::new("tween-seed", document(&frames, true)).unwrap();
    let q = request(
        &owner,
        "seed",
        "tween.generate",
        json!({"command":"object.tween.generate","layerUid":"L0"}),
    );
    assert_eq!(dispatch(&mut owner, &q)["ok"], true);
    let reopened = decode_storage_project(&bytes(&owner)).unwrap();
    let mut anchors = 0;
    let mut dabs = 0;
    for record in &reopened.objects {
        let Some(tags) = record
            .vector_ext
            .value()
            .and_then(|ext| ext.brush_texture.value())
        else {
            continue;
        };
        if tags.brush_texture_preset.value().is_some() {
            let expected = match record.target.frame() {
                0 => 99,
                3 => 88,
                _ => 1,
            };
            assert_eq!(
                tags.stroke_seed.value().and_then(|n| n.as_u64()),
                Some(expected)
            );
            anchors += 1;
        } else if tags.is_brush_texture_copy.value() == Some(&true) {
            assert!(tags.stroke_seed.missing());
            dabs += 1;
        }
    }
    assert_eq!(anchors, 4);
    assert!(dabs > 0);
}
/// A Brush stroke drawn across an HD canvas (here 1200 units) tweens like a short one: the generated ribbon's outline samples past the
/// 256 anchors a native record holds, so it is refitted the way the drawing tool refits its own (baseline tweens.js has no cap).
#[test]
fn a_long_pressure_brush_pair_tweens_with_its_outline_refitted_to_a_record() {
    let case = fixture_cases()
        .into_iter()
        .find(|c| c["input"]["name"] == "pressure-backdrop-both")
        .unwrap();
    let mut frames = case["input"]["frames"].clone();
    let scale = |v: &mut Value| {
        for key in ["point", "handleIn", "handleOut"] {
            v[key] = json!([v[key][0].as_f64().unwrap() * 20., v[key][1].as_f64().unwrap() * 20.]);
        }
    };
    for f in frames.as_array_mut().unwrap() {
        for s in f["strokes"].as_array_mut().unwrap() {
            for key in ["segments", "centerSegments"] {
                if let Some(list) = s.get_mut(key).and_then(Value::as_array_mut) {
                    list.iter_mut().for_each(scale);
                }
            }
        }
    }
    let mut o = NativeObjectHistory::new("long-brush", document(&frames, true)).unwrap();
    let q = request(&o, "long", "tween.generate", json!({"command":"object.tween.generate","layerUid":"L0"}));
    let response = dispatch(&mut o, &q);
    assert_eq!(response["ok"], true, "{response}");
    let doc = head(&o);
    let ribbons: Vec<_> = doc
        .objects
        .iter()
        .filter(|r| r.target.frame_scope.frame == 1 && r.vector_ext.value().is_some_and(|v| v.pressure.value().is_some()))
        .collect();
    assert_eq!(ribbons.len(), 1, "one interpolated ribbon on the in-between");
    let outline = &ribbons[0].geometry;
    assert!(outline.closed && (2..=256).contains(&outline.segments.len()), "{}", outline.segments.len());
    let xs: Vec<f64> = outline.segments.iter().map(|s| s.point.x.as_f64().unwrap()).collect();
    let (lo, hi) = xs.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    // Between the keys' centrelines (x 0..1200 and 240..1500), it still spans more than 1100 units.
    assert!(lo > -20. && hi < 1520. && hi - lo > 1100., "the refit keeps the stroke's extent: {lo}..{hi}");
}
