//! #2256: the viewport presents an ENTERED component context through the actual owner, scheduler and compositor:
//! a declared component is admitted within its own frame count, anything else is refused as before.
use crate::native_dispatch::object_host::preview::tests::{output, viewport};
use crate::native_dispatch::NativeObjectHost;
use native_engine::{
    compositor::Compositor, desktop_viewport::ViewportStatus, object_codec::decode_storage_project,
    object_document::FrameScopeKind, object_frame_packet::ObjectFrameSelector,
};
use serde_json::{json, Value};

/// The resolver's admitted component world (`D`), with the timing every inner layer needs to be presentable.
fn world() -> Value {
    let rows =
        include_str!("../../native-engine/tests/fixtures/object-context-resolver/oracle.txt");
    let line = rows.lines().find(|l| l.starts_with("D\t")).unwrap();
    let mut value: Value = serde_json::from_str(line.split('\t').nth(1).unwrap()).unwrap();
    for component in value["componentTables"]["components"]["components"]
        .as_array_mut()
        .unwrap()
    {
        for (index, layer) in component["layers"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            let frames: Vec<u32> = if index == 0 {
                (0..12).collect()
            } else {
                vec![0]
            };
            layer["timing"] = json!({"format":"nemo.native-layer-timing","formatVersion":1,
                "family":"drawing","contextId":"scene-root",
                "keys":frames.iter().map(|frame|json!({"frame":frame})).collect::<Vec<_>>(),"samples":[]});
        }
    }
    value
}
fn selector<'a>(
    snapshot: &'a native_engine::object_snapshot::ObjectSnapshot,
    context: &'a str,
    frame: u32,
) -> ObjectFrameSelector<'a> {
    ObjectFrameSelector {
        instance_id: snapshot.instance_id(),
        document_id: snapshot.document_id(),
        content_revision: snapshot.content_revision(),
        document_snapshot_id: snapshot.snapshot_id(),
        context_id: context,
        scope_kind: FrameScopeKind::Authored,
        frame,
    }
}

#[test]
fn gpu_the_viewport_presents_a_declared_component_context_within_its_own_frames() {
    let mut gpu = Compositor::new().unwrap();
    let document = decode_storage_project(world().to_string().as_bytes()).unwrap();
    let mut owner = NativeObjectHost::new("component-owner".into(), document).unwrap();
    let (mut view, _trace) = viewport(&gpu, 64);
    let snapshot = owner
        .history
        .acquire_snapshot(owner.history.content_revision())
        .unwrap();
    // The component has 12 frames while the scene has 24: frame 11 is the component's last, frame 12 is outside it.
    for (context, frame) in [
        ("sym_comp", 0),
        ("sym_comp", 7),
        ("sym_comp", 11),
        ("sym_comp_b", 3),
    ] {
        let shown = owner
            .present_object_preview(
                &selector(&snapshot, context, frame),
                output(),
                &mut gpu,
                &mut view,
            )
            .unwrap_or_else(|error| panic!("{context}@{frame}: {error}"));
        assert_eq!(
            shown.status(),
            &ViewportStatus::Presented,
            "{context}@{frame}"
        );
        // The desktop route finalizes the frame's pending Motion effects after it presents (a trusted owner receipt).
        owner
            .finalize_object_motion_effects(&selector(&snapshot, context, frame), &[frame])
            .unwrap_or_else(|error| panic!("{context}@{frame} finalize: {error}"));
        assert_eq!(shown.identity().evaluation_key().context_id(), context);
        assert_eq!(shown.identity().evaluation_key().frame(), frame);
    }
    for (context, frame) in [("sym_comp", 12), ("sym_comp", 23), ("sym_undeclared", 0)] {
        assert!(
            owner
                .present_object_preview(
                    &selector(&snapshot, context, frame),
                    output(),
                    &mut gpu,
                    &mut view
                )
                .is_err(),
            "{context}@{frame} must stay refused"
        );
    }
    // The scene is still presented over its own 24 frames.
    let scene = owner
        .present_object_preview(
            &selector(&snapshot, "scene-root", 23),
            output(),
            &mut gpu,
            &mut view,
        )
        .unwrap();
    assert_eq!(scene.status(), &ViewportStatus::Presented);
}

/// A drag holds an edit over the committed revision: `native_object_preview_prepare.rs` `with_held_object_edit`.
fn held_owner() -> (
    NativeObjectHost,
    native_engine::object_snapshot::ObjectSnapshot,
    Value,
) {
    let document = decode_storage_project(world().to_string().as_bytes()).unwrap();
    let layer = world()["layers"][0]["layerUid"].clone();
    let owner = NativeObjectHost::new("held-owner".into(), document).unwrap();
    let snapshot = owner.history.acquire_snapshot(0).unwrap();
    let payload = json!({"command":"object.property.edit","target":{"contextId":"scene-root","layerUid":layer},
        "property":"position","action":{"kind":"setValue","frame":0,"values":[21, 34]}});
    (owner, snapshot, payload)
}
const HELD: &str = "command.document.object.property.edit";
fn held_edit(operation: &str, payload: &Value) -> crate::application_mcp::HeldEdit {
    serde_json::from_value(json!({"operation":operation,"payload":payload})).unwrap()
}
fn untouched(owner: &NativeObjectHost) -> bool {
    owner.history.content_revision() == 0
        && owner.history.history_depths() == (0, 0)
        && owner.history.acquire_snapshot(1).is_none()
}

#[test]
fn a_held_edit_request_is_bounded_and_never_a_revision_proof() {
    use crate::native_object_desktop_preview::admit_request;
    let raw = |held: Value| {
        let mut raw = json!({"apiVersion":2,"requestId":"held","instanceId":"held-owner","documentId":"held-document",
            "contentRevision":1,"documentSnapshotId":"native-object:held-owner:1","lifecycleGeneration":1,
            "contextId":"scene-root","scopeKind":"authored","frame":0,
            "outputSpec":{"kind":"frame","format":"rgba8","width":320,"height":180,"colorInterpretation":"srgb","alphaMode":"straight"},
            "viewport":{"cssBounds":{"x":0,"y":0,"width":320,"height":180},"physicalExtent":{"width":320,"height":180},
                "compositionExtent":{"width":320,"height":180},"reportedDpr":1}});
        raw["heldEdit"] = held;
        raw
    };
    let admitted = |raw: &Value| admit_request(&raw.to_string(), "held-owner").is_ok();
    let held = |size: usize| json!({"operation":HELD,"payload":{"value":"v".repeat(size)}});
    assert!(admitted(&raw(held(1))));
    // A command larger than an ordinary preview is held; one past its own bound is not.
    assert!(admitted(&raw(held(9_000))));
    assert!(!admitted(&raw(held(80_000))));
    // The larger bound belongs to the held edit alone.
    let padded = |held: Value| " ".repeat(9_000).replacen(' ', &raw(held).to_string(), 1);
    assert!(admit_request(&padded(held(1)), "held-owner").is_ok());
    assert!(admit_request(&padded(Value::Null), "held-owner").is_err());
    for bad in [
        json!("held"),
        json!({"operation":HELD}),
        json!({"operation":HELD,"payload":[]}),
        json!({"operation":"","payload":{}}),
        json!({"operation":HELD,"payload":{},"extra":true}),
    ] {
        assert!(!admitted(&raw(bad)));
    }
    // Over a selection it is as large as the command its release sends, and a later move names the steps kept.
    let selection = |key: &str| json!({"key":key,"matrices":[[1,0,0,1,5,0]]});
    let over = |size: usize| json!({"operation":HELD,"payload":{"value":"v".repeat(size)},"selection":selection("s1")});
    assert!(admitted(&raw(over(4_800_000))));
    assert!(!admitted(&raw(over(5_300_000))));
    assert!(admitted(&raw(json!({"operation":HELD,"selection":selection("s1")}))));
    for bad in [
        json!({"operation":HELD,"selection":null}),
        json!({"operation":HELD,"selection":selection("")}),
        json!({"operation":HELD,"payload":[],"selection":selection("s1")}),
        json!({"operation":HELD,"selection":{"key":"s1"}}),
        // A matrix is six numbers, however many steps name it.
        json!({"operation":HELD,"selection":{"key":"s1","matrices":[[1, 0, 0, 1, 5]]}}),
        json!({"operation":HELD,"selection":{"key":"s1","matrices":[[1, 0, 0, 1, 5, 0, 0]]}}),
        json!({"operation":HELD,"selection":{"key":"s1","matrices":[vec![1; 60_000]]}}),
        json!({"operation":HELD,"selection":{"key":"s1","matrices":["m".repeat(200_000)]}}),
    ] {
        assert!(!admitted(&raw(bad)));
    }
    let proof = json!({"subscriptionId":"s","event":{"instanceId":"held-owner","documentId":"held-document",
        "lifecycleGeneration":1,"requestId":"r","fromRevision":0,"toRevision":1}});
    let mut both = raw(held(1));
    both["revisionSync"] = proof.clone();
    assert!(!admitted(&both));
    both["heldEdit"] = Value::Null;
    assert!(admitted(&both), "the proof alone is a valid request");
}

#[test]
fn a_held_selection_keeps_its_steps_until_another_selection_or_an_ordinary_preview() {
    use crate::application_mcp::{HeldEdit, HeldSelections};
    let kept = HeldSelections::default();
    let ops = |a: Value, b: Value| json!({"command":"object.vector.batch","ops":[{"op":"reshape","matrix":a},{"op":"noop"},{"op":"reshape","matrix":b}]});
    let sent = |key: &str, payload: Value, matrices: Value| {
        let mut held: HeldEdit =
            serde_json::from_value(json!({"operation":HELD,"payload":payload,"selection":{"key":key,"matrices":matrices}})).unwrap();
        kept.complete(Some(&mut held)).map(|()| held.payload())
    };
    let missing = Err("held_selection_missing");
    let (near, far) = (json!([1.0, 0.0, 0.0, 1.0, 5.0, 0.0]), json!([1.0, 0.0, 0.0, 1.0, 0.1, 7.0]));
    assert_eq!(sent("a", Value::Null, json!([near])), missing);
    assert_eq!(sent("a", ops(json!([1]), json!([0])), json!([near, far])).unwrap(), ops(far.clone(), near.clone()));
    assert_eq!(sent("a", Value::Null, json!([far, near])).unwrap(), ops(near.clone(), far.clone()));
    // A step naming no matrix of the move refuses it; the steps stay.
    assert_eq!(sent("a", Value::Null, json!([near])).unwrap_err(), "invalid_request");
    assert_eq!(sent("a", Value::Null, json!([near, near])).unwrap(), ops(near.clone(), near.clone()));
    // A command that is not over a selection keeps its payload as it came, and does not end the drag.
    let mut plain: HeldEdit = serde_json::from_value(json!({"operation":HELD,"payload":ops(json!([0]), json!([0]))})).unwrap();
    kept.complete(Some(&mut plain)).unwrap();
    assert_eq!(plain.payload(), ops(json!([0]), json!([0])));
    assert!(sent("b", ops(json!([0]), json!([0])), json!([far])).is_ok());
    assert_eq!(sent("a", Value::Null, json!([near, near])), missing);
    kept.complete(None).unwrap();
    assert_eq!(sent("b", Value::Null, json!([far])), missing);
    // Steps that name no place of a matrix are not kept, nor are the ones before them.
    assert!(sent("b", ops(json!([0]), json!([0])), json!([far])).is_ok());
    assert_eq!(sent("b", ops(json!([0]), near.clone()), json!([far])).unwrap_err(), "invalid_request");
    assert_eq!(sent("b", Value::Null, json!([far])), missing);
}

#[test]
fn a_held_edit_stands_only_inside_its_presentation_even_when_that_unwinds() {
    let (mut owner, snapshot, payload) = held_owner();
    let pins = selector(&snapshot, "scene-root", 0);
    for _ in 0..100 {
        owner
            .with_held_object_edit(&pins, &held_edit(HELD, &payload), None, |owner, held, _| {
                assert_eq!(held.content_revision, owner.history.content_revision());
                assert_eq!(held.content_revision, 1);
                assert_ne!(held.document_snapshot_id, "native-object:held-owner:1");
                Ok(())
            })
            .unwrap();
    }
    assert!(untouched(&owner));
    let refused: Result<(), String> =
        owner.with_held_object_edit(&pins, &held_edit(HELD, &payload), None, |_, _, _| Err("no surface".into()));
    assert_eq!(refused.unwrap_err(), "no surface");
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        owner.with_held_object_edit(&pins, &held_edit(HELD, &payload), None, |_, _, _| -> Result<(), String> {
            panic!("surface lost")
        })
    }));
    assert!(unwound.is_err() && untouched(&owner));
    let stale = native_engine::object_frame_packet::ObjectFrameSelector {
        content_revision: 1,
        ..pins.clone()
    };
    assert!(owner
        .with_held_object_edit(&stale, &held_edit(HELD, &payload), None, |_, _, _| Ok(()))
        .is_err());
    let undo = json!({"command":"object.undo"});
    assert!(owner
        .with_held_object_edit(&pins, &held_edit("command.document.object.undo", &undo), None, |_, _, _| Ok(()))
        .is_err());
    assert!(untouched(&owner));
}

#[test]
fn a_held_edit_evaluated_on_the_worker_is_the_one_presented_and_never_over_another_revision() {
    let (mut owner, snapshot, payload) = held_owner();
    let pins = selector(&snapshot, "scene-root", 23);
    let shown = |owner: &mut NativeObjectHost, ahead| {
        owner.with_held_object_edit(&pins, &held_edit(HELD, &payload), ahead, |_, held, ahead| {
            assert!(ahead.is_some(), "the presenting turn is always handed the evaluated frame");
            let (_, order) = held.document_snapshot_id.rsplit_once(":held-").unwrap();
            Ok(order.parse::<u64>().unwrap())
        })
    };
    let [first, second] =
        [(); 2].map(|()| owner.evaluate_object_preview_ahead(&pins, Some(&held_edit(HELD, &payload))));
    assert!(first.is_some() && untouched(&owner));
    // Held documents are numbered in the order they are made: one made again here would come after both.
    let later = shown(&mut owner, second).unwrap();
    assert!(shown(&mut owner, first).unwrap() < later);
    assert!(shown(&mut owner, None).unwrap() > later);
    // The committed frame evaluated ahead is never the picture of a held edit.
    let committed = owner.evaluate_object_preview_ahead(&pins, None);
    assert!(committed.is_some() && shown(&mut owner, committed).unwrap() > later);
    let stale = owner.evaluate_object_preview_ahead(&pins, Some(&held_edit(HELD, &payload)));
    let request = serde_json::from_value(json!({"apiVersion":2,"requestId":"release","instanceId":snapshot.instance_id(),
        "documentId":snapshot.document_id(),"expectedRevision":0,"operation":HELD,"payload":payload})).unwrap();
    assert!(owner.history.try_dispatch_object_command(&request).unwrap().unwrap().is_ok());
    assert_eq!(shown(&mut owner, stale).unwrap_err(), "held edit revision is stale");
    assert!(owner.evaluate_object_preview_ahead(&pins, Some(&held_edit(HELD, &payload))).is_none());
}

#[test]
fn a_held_edit_the_worker_refused_is_reported_and_not_evaluated_again() {
    let (mut owner, snapshot, payload) = held_owner();
    let pins = selector(&snapshot, "scene-root", 23);
    let mut refused = payload.clone();
    refused["property"] = json!("nosuchproperty");
    let ahead = owner.evaluate_object_preview_ahead(&pins, Some(&held_edit(HELD, &refused)));
    // The presenting turn takes the refusal as it is: an edit it would evaluate itself is accepted here.
    let taken: Result<(), String> =
        owner.with_held_object_edit(&pins, &held_edit(HELD, &payload), ahead, |_, _, _| panic!("nothing to present"));
    assert!(taken.unwrap_err().starts_with("held edit refused"));
    assert!(untouched(&owner));
    assert!(owner.with_held_object_edit(&pins, &held_edit(HELD, &payload), None, |_, _, _| Ok(())).is_ok());
}

#[test]
fn gpu_a_held_edit_is_presented_and_the_committed_frame_still_presents_after_it() {
    let mut gpu = Compositor::new().unwrap();
    let (mut owner, snapshot, payload) = held_owner();
    let (mut view, _trace) = viewport(&gpu, 64);
    // The scene's last frame, as above: its first one places a component that needs the expression runtime.
    let pins = selector(&snapshot, "scene-root", 23);
    for _ in 0..3 {
        let held = owner
            .with_held_object_edit(&pins, &held_edit(HELD, &payload), None, |owner, held, _| {
                owner.present_object_preview(held, output(), &mut gpu, &mut view)
            })
            .unwrap();
        assert_eq!(held.status(), &ViewportStatus::Presented);
        assert!(untouched(&owner));
        let committed = owner
            .present_object_preview(&pins, output(), &mut gpu, &mut view)
            .unwrap();
        assert_eq!(committed.status(), &ViewportStatus::Presented);
    }
}
