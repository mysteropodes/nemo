//! #2357 G43 job join, controls: the publish disposition across a cleanup retry, the frame cap in
//! isolation and a panicking cancellation probe. Fixtures are the job test module's.
use super::tests::{assert_contained, case, owner, request, run, witness, Port};
use super::{export_object_lottie, MAX_OBJECT_LOTTIE_FRAMES};
use crate::export_job::{CleanupStatus, ExportJobErrorKind, ExternalEffectDisposition, JobStatus};
use crate::scheduler::FrameScheduler;
use serde_json::{json, Value};

#[test]
fn a_cleanup_retry_after_an_attempted_publish_never_reports_a_clean_release() {
    let case = case("two-layers-moving");
    let owner = owner(&case);
    let snapshot = owner.acquire_snapshot(0).unwrap();
    // The manifest is foreign, the first cleanup fails and the retry at release succeeds:
    // staging is gone, but the published file may exist.
    let mut port = Port {
        foreign_manifest: true,
        failing_cleanups: 1,
        ..Port::default()
    };
    let outcome = run(&owner, &mut port, request(&snapshot, &case), &snapshot);
    assert_eq!(
        port.events,
        ["begin", "write", "publish", "cleanup", "cleanup"]
    );
    let receipt = outcome.receipt.unwrap();
    assert_eq!(receipt.status, JobStatus::Failed);
    assert_eq!(receipt.cleanup.status, CleanupStatus::Complete);
    assert_eq!(
        receipt.external_effect_disposition,
        ExternalEffectDisposition::Indeterminate
    );
    assert!(!outcome.release.cleanup_complete);

    // Without an attempted publish the same retry does contain the effect.
    let mut port = Port {
        fail: Some("write"),
        failing_cleanups: 1,
        ..Port::default()
    };
    let outcome = run(&owner, &mut port, request(&snapshot, &case), &snapshot);
    assert_eq!(
        outcome.receipt.unwrap().external_effect_disposition,
        ExternalEffectDisposition::None
    );
    assert!(outcome.release.cleanup_complete);
}

#[test]
fn the_frame_cap_admits_exactly_its_count_inside_a_longer_document() {
    let mut case = case("two-layers-moving");
    let cap = MAX_OBJECT_LOTTIE_FRAMES as u32;
    case["document"]["totalFrames"] = json!(cap + 100);
    // Every frame of a document has an authored scope; the added ones are empty.
    let scopes = case["document"]["compositionOrder"]["contexts"][0]["scopes"]
        .as_array_mut()
        .unwrap();
    for frame in scopes.len() as u32..cap + 100 {
        scopes.push(json!({"frameScope":{"kind":"authored","frame":frame},"elements":[]}));
    }
    let owner = owner(&case);
    let snapshot = owner.acquire_snapshot(0).unwrap();
    assert_eq!(snapshot.document().total_frames(), cap + 100);
    // Frames 3..=cap+2 are exactly the cap and lie inside the document.
    let mut at_cap = request(&snapshot, &case);
    at_cap.host.pins.frame = 3;
    (at_cap.end, at_cap.through) = (cap + 2, cap + 2);
    at_cap.host.maximum_encoded_bytes = usize::MAX;
    let mut over_cap = at_cap.clone();
    over_cap.end = cap + 3;
    let mut port = Port::default();
    let outcome = run(&owner, &mut port, at_cap, &snapshot);
    assert_eq!(outcome.receipt.unwrap().status, JobStatus::Succeeded);
    let lottie: Value = serde_json::from_slice(&port.published[0].1).unwrap();
    assert_eq!((&lottie["ip"], &lottie["op"]), (&json!(3), &json!(cap + 3)));
    let mut port = Port::default();
    let outcome = run(&owner, &mut port, over_cap, &snapshot);
    let error = outcome.receipt.unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str()),
        (
            ExportJobErrorKind::InvalidRequest,
            "bounded ascending Lottie frame range required"
        )
    );
    assert!(port.events.is_empty());
}

#[test]
fn a_panicking_cancellation_probe_fails_the_job_and_leaves_nothing_behind() {
    let case = case("two-layers-moving");
    let owner = owner(&case);
    let snapshot = owner.acquire_snapshot(0).unwrap();
    // The probe is asked five times: panic at the first, a middle and the last question.
    for panic_at in [1, 3, 5] {
        let mut port = Port::default();
        let mut scheduler = FrameScheduler::new();
        let mut asked = 0;
        let outcome = export_object_lottie(
            &owner,
            &mut scheduler,
            &mut port,
            request(&snapshot, &case),
            &mut Default::default(),
            |frame| Ok(witness(&snapshot, frame)),
            || {
                asked += 1;
                if asked == panic_at {
                    panic!("injected probe unwind");
                }
                false
            },
        );
        let receipt = outcome.receipt.clone().unwrap();
        assert_eq!(receipt.status, JobStatus::Failed, "{panic_at}");
        let error = receipt.error.unwrap();
        assert_eq!(
            (error.code, error.message.as_str()),
            ("frame_failed", "export callback panicked")
        );
        assert_eq!(port.events, ["begin", "cleanup"]);
        assert_contained(&port, &outcome);
        assert_eq!(scheduler.lease_counters().live(), 0);
    }
}

/// The pinned entry reads the frame rate and the background from the snapshot's project, and a bare
/// drawing (no project) exports at the baseline defaults.
#[test]
fn the_pinned_entry_takes_frame_rate_and_background_from_the_pinned_project() {
    use super::{export_pinned_object_lottie, DEFAULT_LOTTIE_BACKGROUND};
    let export = |history: &crate::history::NativeObjectHistory, case: &Value| {
        let snapshot = history.acquire_snapshot(0).unwrap();
        let full = request(&snapshot, case);
        let mut port = Port::default();
        let outcome = export_pinned_object_lottie(
            history,
            &mut FrameScheduler::new(),
            &mut port,
            full.host,
            (full.end, full.end),
            false,
            &mut Default::default(),
            |frame| Ok(witness(&snapshot, frame)),
            || false,
        );
        assert_eq!(outcome.receipt.unwrap().status, JobStatus::Succeeded);
        String::from_utf8(port.published.remove(0).1).unwrap()
    };
    // A bare drawing stores neither: 24 fps on white, which is what this oracle case was built with.
    let bare = case("two-layers-moving");
    let text = export(&owner(&bare), &bare);
    let lottie: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(lottie["fr"], bare["lottie"]["fr"]);
    assert_eq!(
        lottie["layers"].as_array().unwrap().len(),
        bare["lottie"]["layers"].as_array().unwrap().len()
    );
    assert!(text.contains(r#""fr":24,"#), "a whole rate is an integer");
    assert_eq!(
        lottie["layers"].as_array().unwrap().last().unwrap()["sc"],
        DEFAULT_LOTTIE_BACKGROUND
    );

    #[cfg(feature = "project_media_codec")]
    {
        let mut stored = case("camera-move");
        let project = |case: &Value| {
            let bytes = serde_json::to_vec(&case["project"]).unwrap();
            crate::history::NativeObjectHistory::from_project_file("lottie-job", &bytes).unwrap()
        };
        let lottie: Value = serde_json::from_str(&export(&project(&stored), &stored)).unwrap();
        assert_eq!(lottie["fr"], stored["lottie"]["fr"]);
        stored["project"]["project"]["fps"] = json!(12.5);
        stored["project"]["project"]["canvasBg"] = json!("#123456");
        let lottie: Value = serde_json::from_str(&export(&project(&stored), &stored)).unwrap();
        assert_eq!(lottie["fr"], json!(12.5));
        assert_eq!(
            lottie["layers"].as_array().unwrap().last().unwrap()["sc"],
            "#123456"
        );
    }
}

#[test]
fn the_byte_budget_is_exact_and_an_over_budget_document_stops_encoding_at_it() {
    let case = case("brush-texture");
    let owner = owner(&case);
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let mut port = Port::default();
    let outcome = run(&owner, &mut port, request(&snapshot, &case), &snapshot);
    assert_eq!(outcome.receipt.unwrap().status, JobStatus::Succeeded);
    let exact = port.published[0].1.len();

    let mut fits = request(&snapshot, &case);
    fits.host.maximum_encoded_bytes = exact;
    let mut port = Port::default();
    let outcome = run(&owner, &mut port, fits, &snapshot);
    assert_eq!(outcome.receipt.unwrap().status, JobStatus::Succeeded);
    assert_eq!(port.published[0].1.len(), exact);

    let mut over = request(&snapshot, &case);
    over.host.maximum_encoded_bytes = exact - 1;
    let mut port = Port::default();
    let outcome = run(&owner, &mut port, over, &snapshot);
    let error = outcome.receipt.clone().unwrap().error.unwrap();
    assert_eq!(
        (error.code, error.message.as_str()),
        ("frame_failed", "LOTTIE encoded byte budget exceeded")
    );
    assert_eq!(
        error.details,
        Some(json!({"reason": "encoded_budget_exceeded"}))
    );
    assert_eq!(port.events, ["begin", "cleanup"]);
    assert_contained(&port, &outcome);

    // Over budget with a cleanup that keeps failing: the debt is the error, without the reason.
    let mut over = request(&snapshot, &case);
    over.host.maximum_encoded_bytes = exact - 1;
    let mut port = Port {
        failing_cleanups: usize::MAX,
        ..Port::default()
    };
    let outcome = run(&owner, &mut port, over, &snapshot);
    let receipt = outcome.receipt.clone().unwrap();
    let error = receipt.error.unwrap();
    assert_eq!(receipt.cleanup.status, CleanupStatus::Failed);
    assert_eq!((error.code, error.details), ("cleanup_failed", None));
    assert!(!outcome.release.cleanup_complete);
}

/// The witnesses of the desktop host: every frame is read through the Motion exposure control,
/// which holds at most one 32-frame batch of unfinalized reads. A longer range is read in batches
/// with the owner's finalization between them, and still publishes one file.
#[test]
fn a_range_past_the_motion_batch_bound_is_read_in_batches_and_published_once() {
    use super::{export_pinned_object_lottie, LottieCarry};
    use crate::export_job::MAX_OBJECT_EXPORT_FRAMES;
    use crate::object_expression_runtime::{
        finalize_object_motion_frame_effects_for_owner,
        prepare_object_motion_exposure_frame_for_control, ObjectMotionFrameControl,
    };
    use crate::object_frame_packet::ObjectFrameSelector;
    use crate::object_render_scene::{
        prepare_object_composition, prepare_object_paint_plan, prepare_object_render_scene,
    };
    // A bare drawing: one square keyed on frame 0 and held over 1300 frames.
    let cases: Value = serde_json::from_str(include_str!(
        "../../engineering/application/examples/native-object-v1/cases.json"
    ))
    .unwrap();
    let mut record = cases["records"][0].clone();
    record["target"] = json!({"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},"layerUid":"L0","strokeId":"vector"});
    let held = json!({"document":{"format":"nemo.native-object-document","formatVersion":2,"totalFrames":1300,
        "layers":[{"layerUid":"L0","timing":{"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing","contextId":"scene-root","keys":[{"frame":0}],"samples":[]}}],
        "objects":[record],"compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,
            "contexts":[{"contextId":"scene-root","layers":[{"layerUid":"L0","naturalPosition":0,"order":{}}],"scopes":[{"frameScope":{"kind":"authored","frame":0},
            "elements":[{"layerUid":"L0","strokeId":"vector","naturalPosition":0,"order":{}}]}]}],"migration":"explicit-plan-required","referencePolicy":"unresolved"}}});
    let mut owner = owner(&held);
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let (start, end, batch) = (100u32, 1299u32, MAX_OBJECT_EXPORT_FRAMES as u32);
    let mut host = request(&snapshot, &case("two-layers-moving")).host;
    host.pins.frame = start;
    host.maximum_encoded_bytes = usize::MAX;
    let selector = |frame| ObjectFrameSelector {
        instance_id: snapshot.instance_id(),
        document_id: snapshot.document_id(),
        content_revision: snapshot.content_revision(),
        document_snapshot_id: snapshot.snapshot_id(),
        context_id: "scene-root",
        scope_kind: crate::object_document::FrameScopeKind::Authored,
        frame,
    };
    let mut read = |owner: &crate::history::NativeObjectHistory,
                    control: &mut ObjectMotionFrameControl,
                    scheduler: &mut FrameScheduler,
                    port: &mut Port,
                    carry: &mut LottieCarry,
                    through: u32| {
        export_pinned_object_lottie(
            owner,
            scheduler,
            port,
            host.clone(),
            (through, end),
            false,
            carry,
            |frame| {
                let pins = selector(frame);
                let packet = prepare_object_motion_exposure_frame_for_control(
                    owner, &snapshot, &pins, control,
                )?;
                let scene = prepare_object_render_scene(&packet, &pins).unwrap();
                let plan = prepare_object_paint_plan(&scene, &pins).unwrap();
                Ok(prepare_object_composition(&plan, &pins).unwrap())
            },
            || false,
        )
    };

    // One call over the whole range is refused by the control at its thirty-third frame.
    let (mut control, mut scheduler) = (ObjectMotionFrameControl::default(), FrameScheduler::new());
    let (mut port, mut carry) = (Port::default(), LottieCarry::default());
    let whole = read(
        &owner,
        &mut control,
        &mut scheduler,
        &mut port,
        &mut carry,
        end,
    );
    let error = whole.receipt.unwrap().error.unwrap();
    assert_eq!(
        (error.code, error.message.as_str()),
        (
            "frame_failed",
            "Motion control exceeds the existing original frame-batch bound"
        )
    );
    assert_eq!(
        (port.events.as_slice(), carry.read()),
        (&["begin", "cleanup"][..], 0)
    );
    assert_eq!(control.pending_frames().len(), batch as usize);

    // The same range in batches of the bound: only the last one touches the port.
    let (mut control, mut scheduler) = (ObjectMotionFrameControl::default(), FrameScheduler::new());
    let (mut port, mut carry) = (Port::default(), LottieCarry::default());
    let mut first = start;
    let last = loop {
        let through = end.min(first + batch - 1);
        let outcome = read(
            &owner,
            &mut control,
            &mut scheduler,
            &mut port,
            &mut carry,
            through,
        );
        let frames: Vec<u32> = (first..=through).collect();
        assert_eq!(control.pending_frames(), frames);
        let commit = finalize_object_motion_frame_effects_for_owner(
            &mut owner,
            &selector(first),
            &frames,
            &mut control,
        )
        .unwrap();
        assert!(!commit.changed() && !control.has_pending());
        assert_eq!(scheduler.lease_counters().live(), 0);
        if through == end {
            break outcome;
        }
        let receipt = outcome.receipt.unwrap();
        assert_eq!((receipt.status, receipt.error), (JobStatus::Running, None));
        assert_eq!(receipt.cleanup.status, CleanupStatus::NotRequired);
        assert!(outcome.release.receipts.is_empty() && outcome.release.cleanup_complete);
        assert!(port.events.is_empty());
        assert_eq!(carry.read() as u32, through - start + 1);
        // A batch that does not continue the frames read is refused and the carry is kept.
        let again = read(
            &owner,
            &mut control,
            &mut scheduler,
            &mut port,
            &mut carry,
            through,
        );
        assert_eq!(
            again.receipt.unwrap_err().message,
            "Lottie batch does not continue the frames read"
        );
        assert_eq!(carry.read() as u32, through - start + 1);
        first = through + 1;
    };
    assert_eq!(last.receipt.unwrap().status, JobStatus::Succeeded);
    assert_eq!(port.events, ["begin", "write", "publish"]);
    assert_eq!(carry.read(), 0);
    let lottie: Value = serde_json::from_slice(&port.published[0].1).unwrap();
    assert_eq!((&lottie["ip"], &lottie["op"]), (&json!(100), &json!(1300)));
    assert_eq!(lottie["layers"].as_array().unwrap().len(), 2);
}
