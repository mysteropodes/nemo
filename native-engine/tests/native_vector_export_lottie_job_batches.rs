//! #2357 G43 job join, batches: a range read in several calls with a carried accumulator, through
//! the Motion exposure control of the desktop host and with the job test module's plain witnesses.
use crate::export_job::native_vector_export::native_vector_export_lottie_job::tests::{
    case, owner, request, run, witness, Port,
};
use crate::export_job::{
    export_object_lottie, export_pinned_object_lottie, CleanupStatus, JobStatus, LottieCarry,
    MAX_OBJECT_EXPORT_FRAMES,
};
use crate::object_expression_runtime::{
    finalize_object_motion_frame_effects_for_owner,
    prepare_object_motion_exposure_frame_for_control, ObjectMotionFrameControl,
};
use crate::object_frame_packet::ObjectFrameSelector;
use crate::object_render_scene::{
    prepare_object_composition, prepare_object_paint_plan, prepare_object_render_scene,
};
use crate::scheduler::FrameScheduler;
use serde_json::{json, Value};

/// The witnesses of the desktop host: every frame is read through the Motion exposure control,
/// which holds at most one 32-frame batch of unfinalized reads. A longer range is read in batches
/// with the owner's finalization between them, and still publishes one file.
#[test]
fn a_range_past_the_motion_batch_bound_is_read_in_batches_and_published_once() {
    let held = held(None);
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
        // The wire's running receipt keeps cleanup pending: the last batch stages and settles it.
        assert_eq!(receipt.cleanup.status, CleanupStatus::Pending);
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

/// A bare drawing: one square keyed on frame 0 and held over 1300 frames, its layer opacity
/// optionally driven by an expression.
fn held(expression: Option<&str>) -> Value {
    let cases: Value = serde_json::from_str(include_str!(
        "../../engineering/application/examples/native-object-v1/cases.json"
    ))
    .unwrap();
    let mut record = cases["records"][0].clone();
    record["target"] = json!({"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},"layerUid":"L0","strokeId":"vector"});
    let mut held = json!({"document":{"format":"nemo.native-object-document","formatVersion":2,"totalFrames":1300,
        "layers":[{"layerUid":"L0","timing":{"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing","contextId":"scene-root","keys":[{"frame":0}],"samples":[]}}],
        "objects":[record],"compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,
            "contexts":[{"contextId":"scene-root","layers":[{"layerUid":"L0","naturalPosition":0,"order":{}}],"scopes":[{"frameScope":{"kind":"authored","frame":0},
            "elements":[{"layerUid":"L0","strokeId":"vector","naturalPosition":0,"order":{}}]}]}],"migration":"explicit-plan-required","referencePolicy":"unresolved"}}});
    if let Some(code) = expression {
        held["document"]["propertyHolders"] = json!([{"target":{"contextId":"scene-root","layerUid":"L0"},
            "properties":[{"property":"opacity","static":[40],"expression":{"enabled":true,"code":code}}]}]);
    }
    held
}

/// The case's range, or `range` in its place, read in batches of at most `size` frames with the
/// job test's plain witnesses.
fn batched(document: &Value, range: Option<(u32, u32)>, size: u32) -> Vec<u8> {
    let owner = owner(document);
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let mut request = request(&snapshot, &case("two-layers-moving"));
    if let Some((start, end)) = range {
        (request.host.pins.frame, request.end) = (start, end);
    }
    let (mut port, mut scheduler) = (Port::default(), FrameScheduler::new());
    let mut carry = LottieCarry::default();
    let (start, end) = (request.host.pins.frame, request.end);
    for first in (start..=end).step_by(size as usize) {
        request.through = end.min(first + size - 1);
        let outcome = export_object_lottie(
            &owner,
            &mut scheduler,
            &mut port,
            request.clone(),
            &mut carry,
            |frame| Ok(witness(&snapshot, frame)),
            || false,
        );
        let status = outcome.receipt.unwrap().status;
        assert_eq!(status == JobStatus::Succeeded, request.through == end);
    }
    port.published.remove(0).1
}

/// Batching changes when frames are read, never what is written: byte for byte the single job's
/// file, for an oracle range inside one batch and for a range that crosses the 32-frame bound.
#[test]
fn a_batched_range_writes_the_bytes_of_the_single_job() {
    let oracle = case("two-layers-moving");
    // The oracle drawing in a longer document: every added frame has an empty authored scope.
    let mut long = oracle.clone();
    long["document"]["totalFrames"] = json!(60);
    let scopes = long["document"]["compositionOrder"]["contexts"][0]["scopes"]
        .as_array_mut()
        .unwrap();
    for frame in scopes.len() as u32..60 {
        scopes.push(json!({"frameScope":{"kind":"authored","frame":frame},"elements":[]}));
    }
    for (case, range, sizes) in [(&oracle, None, [1, 2]), (&long, Some((0, 39)), [32, 7])] {
        let single = batched(case, range, 1200);
        for size in sizes {
            assert!(batched(case, range, size) == single, "batches of {size}");
        }
    }
    // The single job of the oracle case is the file the kernel oracle is compared with.
    let owner = owner(&oracle);
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let mut port = Port::default();
    run(&owner, &mut port, request(&snapshot, &oracle), &snapshot);
    assert!(port.published[0].1 == batched(&oracle, None, 1));
}

/// A frame whose Motion effects await the owner's finalization refuses its batch before the job,
/// as the host does by visiting the batch's frames first: the carry is untouched, every frame of
/// the batch is pending together, and the same batch is read after the finalization.
#[test]
fn a_batch_with_unfinalized_motion_is_refused_whole_and_read_after_finalization() {
    let held = held(Some("missing.value"));
    let mut owner = owner(&held);
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let mut host = request(&snapshot, &case("two-layers-moving")).host;
    host.pins.frame = 0;
    let selector = |frame| ObjectFrameSelector {
        instance_id: snapshot.instance_id(),
        document_id: snapshot.document_id(),
        content_revision: snapshot.content_revision(),
        document_snapshot_id: snapshot.snapshot_id(),
        context_id: "scene-root",
        scope_kind: crate::object_document::FrameScopeKind::Authored,
        frame,
    };
    // The host's visit: every frame of the batch, the first refusal reported.
    let visit = |owner: &crate::history::NativeObjectHistory,
                 control: &mut ObjectMotionFrameControl,
                 frames: std::ops::RangeInclusive<u32>| {
        let mut prepared = std::collections::BTreeMap::new();
        let mut refusal = None;
        for frame in frames {
            let pins = selector(frame);
            match prepare_object_motion_exposure_frame_for_control(owner, &snapshot, &pins, control)
            {
                Ok(packet) => {
                    let scene = prepare_object_render_scene(&packet, &pins).unwrap();
                    let plan = prepare_object_paint_plan(&scene, &pins).unwrap();
                    prepared.insert(frame, prepare_object_composition(&plan, &pins).unwrap());
                }
                Err(error) => drop(refusal.get_or_insert(error)),
            }
        }
        refusal.map_or(Ok(prepared), Err)
    };
    let (mut control, mut scheduler) = (ObjectMotionFrameControl::default(), FrameScheduler::new());
    let (mut port, mut carry) = (Port::default(), LottieCarry::default());
    for (first, through) in [(0u32, 31u32), (32, 39)] {
        let frames: Vec<u32> = (first..=through).collect();
        let refused = visit(&owner, &mut control, first..=through).unwrap_err();
        assert!(refused.contains("await owner finalization"), "{refused}");
        assert_eq!(control.pending_frames(), frames);
        assert_eq!(carry.read() as u32, first);
        let commit = finalize_object_motion_frame_effects_for_owner(
            &mut owner,
            &selector(first),
            &frames,
            &mut control,
        )
        .unwrap();
        assert!(!commit.changed() && commit.frame_ready());
        let mut prepared = visit(&owner, &mut control, first..=through).unwrap();
        let outcome = export_pinned_object_lottie(
            &owner,
            &mut scheduler,
            &mut port,
            host.clone(),
            (through, 39),
            false,
            &mut carry,
            |frame| prepared.remove(&frame).ok_or_else(|| "consumed".to_owned()),
            || false,
        );
        let status = outcome.receipt.unwrap().status;
        assert_eq!(status == JobStatus::Succeeded, through == 39);
    }
    assert_eq!(port.events, ["begin", "write", "publish"]);
}
