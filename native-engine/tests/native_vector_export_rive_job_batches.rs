//! #2357 G44 job join, batches: a Rive range read through the desktop host's Motion exposure control,
//! in batches of at most 32 frames with the owner's finalization between them.
use super::super::{
    export_object_rive, ObjectRiveExportOutcome, ObjectRiveExportRequest, RiveCarry,
};
use super::{job, owner, request, selector, Editor};
use crate::export_job::{
    plan_pinned_object_rive, JobStatus, ObjectRiveExportStep, MAX_OBJECT_EXPORT_FRAMES,
};
use crate::history::NativeObjectHistory;
use crate::object_expression_runtime::{
    finalize_object_motion_frame_effects_for_owner,
    prepare_object_motion_exposure_frame_for_control, ObjectMotionFrameControl,
};
use crate::object_render_scene::{
    prepare_object_composition, prepare_object_paint_plan, prepare_object_render_scene,
    ObjectCompositionWitness,
};
use crate::revision::ObjectSnapshot;
use crate::scheduler::FrameScheduler;
use serde_json::{json, Value};

/// A bare drawing: one square keyed on frame 0 and held over 1300 frames, its layer opacity
/// optionally driven by an expression (the Lottie batch tests' document).
fn held(expression: Option<&str>) -> Value {
    let cases: Value = serde_json::from_str(include_str!(
        "../../engineering/application/examples/native-object-v1/cases.json"
    ))
    .unwrap();
    let mut record = cases["records"][0].clone();
    record["target"] = json!({"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},"layerUid":"L0","strokeId":"vector"});
    let mut held = json!({"format":"nemo.native-object-document","formatVersion":2,"totalFrames":1300,
        "layers":[{"layerUid":"L0","timing":{"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing","contextId":"scene-root","keys":[{"frame":0}],"samples":[]}}],
        "objects":[record],"compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,
            "contexts":[{"contextId":"scene-root","layers":[{"layerUid":"L0","naturalPosition":0,"order":{}}],"scopes":[{"frameScope":{"kind":"authored","frame":0},
            "elements":[{"layerUid":"L0","strokeId":"vector","naturalPosition":0,"order":{}}]}]}],"migration":"explicit-plan-required","referencePolicy":"unresolved"}});
    if let Some(code) = expression {
        held["propertyHolders"] = json!([{"target":{"contextId":"scene-root","layerUid":"L0"},
            "properties":[{"property":"opacity","static":[40],"expression":{"enabled":true,"code":code}}]}]);
    }
    held
}
fn held_request(snapshot: &ObjectSnapshot, end: u32) -> ObjectRiveExportRequest {
    let spec = json!({"start":0,"end":end,"width":64,"height":64,"fps":24,"background":"#ffffff",
        "artboardName":"Nemo Export 2026-01-01 00:00"});
    request(snapshot, &spec)
}

/// The desktop host's witness: the frame read through the Motion exposure control.
fn exposed(
    owner: &NativeObjectHistory,
    snapshot: &ObjectSnapshot,
    control: &mut ObjectMotionFrameControl,
    frame: u32,
) -> Result<ObjectCompositionWitness, String> {
    let pins = selector(snapshot, frame);
    let packet = prepare_object_motion_exposure_frame_for_control(owner, snapshot, &pins, control)?;
    let scene = prepare_object_render_scene(&packet, &pins).unwrap();
    let plan = prepare_object_paint_plan(&scene, &pins).unwrap();
    Ok(prepare_object_composition(&plan, &pins).unwrap())
}
/// One host's state across the batches of a range.
#[derive(Default)]
struct Host {
    control: ObjectMotionFrameControl,
    scheduler: FrameScheduler,
    editor: Editor,
    carry: RiveCarry,
}
impl Host {
    fn read(
        &mut self,
        owner: &NativeObjectHistory,
        snapshot: &ObjectSnapshot,
        mut request: ObjectRiveExportRequest,
        through: u32,
    ) -> ObjectRiveExportOutcome {
        request.through = through;
        let control = &mut self.control;
        let witness = |frame| exposed(owner, snapshot, control, frame);
        let (scheduler, carry) = (&mut self.scheduler, &mut self.carry);
        export_object_rive(
            owner,
            scheduler,
            &mut self.editor,
            request,
            carry,
            witness,
            || false,
        )
    }
}

/// Through the desktop host's Motion exposure control a range past 32 frames is refused whole, and read
/// in batches with the owner's finalization between them it holds one conversation, whatever the batch size.
#[test]
fn a_range_past_the_motion_batch_bound_is_read_in_batches() {
    let (end, batch) = (69u32, MAX_OBJECT_EXPORT_FRAMES as u32);
    let mut owner = owner(&held(None));
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let request = held_request(&snapshot, end);
    let mut host = Host::default();
    let error = job(&host.read(&owner, &snapshot, request.clone(), end))
        .error
        .unwrap();
    let message = "Motion control exceeds the existing original frame-batch bound";
    assert_eq!(
        (error.code, error.message.as_str()),
        ("frame_failed", message)
    );
    assert_eq!((host.editor.calls.len(), host.carry.read()), (0, 0));
    assert_eq!(host.control.pending_frames().len(), batch as usize);

    let mut conversations = vec![];
    for size in [batch, 7] {
        let (mut host, mut first) = (Host::default(), 0);
        let last = loop {
            let through = end.min(first + size - 1);
            let outcome = host.read(&owner, &snapshot, request.clone(), through);
            let frames: Vec<u32> = (first..=through).collect();
            assert_eq!(host.control.pending_frames(), frames);
            let selector = selector(&snapshot, first);
            let control = &mut host.control;
            let commit = finalize_object_motion_frame_effects_for_owner(
                &mut owner, &selector, &frames, control,
            )
            .unwrap();
            assert!(!commit.changed() && !host.control.has_pending());
            assert_eq!(host.scheduler.lease_counters().live(), 0);
            if through == end {
                break outcome;
            }
            assert_eq!(job(&outcome).status, JobStatus::Running);
            assert!(host.editor.calls.is_empty() && outcome.host.release.receipts.is_empty());
            // A batch that does not continue the frames read is refused and the carry is kept.
            let again = host.read(&owner, &snapshot, request.clone(), through);
            let refusal = again.host.receipt.unwrap_err().message;
            assert_eq!(refusal, "Rive batch does not continue the frames read");
            assert_eq!(host.carry.read() as u32, through + 1);
            first = through + 1;
        };
        assert_eq!(
            (job(&last).status, host.carry.read()),
            (JobStatus::Succeeded, 0)
        );
        conversations.push(host.editor.calls);
    }
    assert!(conversations[0] == conversations[1] && !conversations[0].is_empty());
}

/// A frame whose Motion effects await finalization refuses its batch before the job, as the host does
/// by visiting the batch's frames first; the same batch is read after the finalization.
#[test]
fn a_batch_with_unfinalized_motion_is_read_after_finalization() {
    let mut owner = owner(&held(Some("missing.value")));
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let request = held_request(&snapshot, 39);
    let visit = |owner: &NativeObjectHistory,
                 control: &mut ObjectMotionFrameControl,
                 frames: std::ops::RangeInclusive<u32>| {
        let mut prepared = std::collections::BTreeMap::new();
        let mut refusal = None;
        for frame in frames {
            match exposed(owner, &snapshot, control, frame) {
                Ok(witness) => drop(prepared.insert(frame, witness)),
                Err(error) => drop(refusal.get_or_insert(error)),
            }
        }
        refusal.map_or(Ok(prepared), Err)
    };
    let mut host = Host::default();
    for (first, through) in [(0u32, 31u32), (32, 39)] {
        let frames: Vec<u32> = (first..=through).collect();
        let refused = visit(&owner, &mut host.control, first..=through).unwrap_err();
        assert!(refused.contains("await owner finalization"), "{refused}");
        let read = (host.control.pending_frames(), host.carry.read() as u32);
        assert_eq!(read, (frames.clone(), first));
        let (selector, control) = (selector(&snapshot, first), &mut host.control);
        let commit =
            finalize_object_motion_frame_effects_for_owner(&mut owner, &selector, &frames, control)
                .unwrap();
        assert!(!commit.changed() && commit.frame_ready());
        let mut prepared = visit(&owner, &mut host.control, first..=through).unwrap();
        let mut request = request.clone();
        request.through = through;
        let outcome = export_object_rive(
            &owner,
            &mut host.scheduler,
            &mut host.editor,
            request,
            &mut host.carry,
            |frame| prepared.remove(&frame).ok_or_else(|| "consumed".to_owned()),
            || false,
        );
        let receipt = job(&outcome);
        assert_eq!(
            receipt.status == JobStatus::Succeeded,
            through == 39,
            "{:?}",
            receipt.error
        );
        assert_eq!(host.editor.calls.is_empty(), through < 39);
    }
}

/// The pinned entry reads the frame rate and background from the snapshot (none stored here, so the
/// Lottie job's defaults). Its conversation holds nothing of the document or the host: the owner,
/// snapshot, scheduler and Motion control are dropped, and it is driven on another thread, with the
/// same calls and reply as the one-call job given those values.
#[test]
fn the_pinned_plan_is_driven_on_another_thread_without_the_document() {
    let owner = owner(&held(None));
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let request = held_request(&snapshot, 9);
    let mut given = Host::default();
    let expected = given.read(&owner, &snapshot, request.clone(), 9);
    let conversation = {
        let mut pinned = Host::default();
        let control = &mut pinned.control;
        let step = plan_pinned_object_rive(
            &owner,
            &mut pinned.scheduler,
            request.host.clone(),
            (9, 9),
            request.artboard_name.clone(),
            &mut pinned.carry,
            |frame| exposed(&owner, &snapshot, control, frame),
            || false,
        );
        assert_eq!(pinned.scheduler.lease_counters().live(), 0);
        match step {
            ObjectRiveExportStep::Conversation(conversation) => conversation,
            ObjectRiveExportStep::Settled(outcome) => panic!("{:?}", job(&outcome)),
        }
    };
    drop((snapshot, owner));
    let (outcome, editor) = std::thread::spawn(move || {
        let mut editor = Editor::default();
        (conversation.drive(&mut editor, || false), editor)
    })
    .join()
    .unwrap();
    assert_eq!(job(&outcome).status, JobStatus::Succeeded);
    assert_eq!(outcome.editor_reply, expected.editor_reply);
    assert!(!editor.calls.is_empty() && editor.calls == given.editor.calls);
}
