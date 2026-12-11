//! #2357 G44 job join: the Rive range job against the baseline conversation (the Rive oracle's recorded
//! editor replies), its batches through the Motion exposure control, and its editor failure, budget and
//! cancellation, with a fake editor behind the public port. No socket is opened.
use super::{
    export_object_rive, ObjectRiveExportOutcome, ObjectRiveExportRequest, RiveCarry, RiveEditorPort,
};
use crate::export_job::{
    CleanupStatus, ExportArtifact, ExternalEffectDisposition as Effect, JobReceipt, JobStatus,
    ObjectHostExportRequest, MAX_OBJECT_EXPORT_FRAMES,
};
use crate::history::NativeObjectHistory;
use crate::object_codec::decode_storage_project;
use crate::object_document::FrameScopeKind;
use crate::object_expression_runtime::{
    finalize_object_motion_frame_effects_for_owner,
    prepare_object_motion_exposure_frame_for_control, ObjectMotionFrameControl,
};
use crate::object_frame_packet::{prepare_object_frame, ObjectFrameSelector};
use crate::object_render_scene::{
    prepare_object_composition, prepare_object_paint_plan, prepare_object_render_scene,
    ObjectCompositionWitness,
};
use crate::revision::ObjectSnapshot;
use crate::scheduler::{FrameScheduler, ObjectSchedulePins, ObjectScheduleScope, OutputSpec};
use serde_json::{json, Value};

const ORACLE: &str = include_str!("fixtures/native-vector-export-rive/oracle.json");
const TARGET: &str = "rive-editor/local";

/// Records every call; answers with the recorded reply at its position, else a generic one.
#[derive(Default)]
struct Editor {
    replies: Vec<Value>,
    calls: Vec<(String, Value)>,
    fail_at: Option<usize>,
}
impl RiveEditorPort for Editor {
    fn call(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        let at = self.calls.len();
        let command = args["command"].as_str().unwrap_or("").to_owned();
        self.calls.push((tool.to_owned(), args));
        if self.fail_at == Some(at) {
            return Err("injected editor failure".into());
        }
        Ok(self
            .replies
            .get(at)
            .cloned()
            .unwrap_or_else(|| match command.as_str() {
                "createArtboard" => json!({"artboards":[{"id":format!("a{at}")}]}),
                "createLinearAnimations" => json!({"animations":[{"id":"anim"}]}),
                "addComponents" => json!({"components":[{"id":"c"}]}),
                _ => json!({}),
            }))
    }
}

fn owner(document: &Value) -> NativeObjectHistory {
    let project = decode_storage_project(&serde_json::to_vec(document).unwrap()).unwrap();
    NativeObjectHistory::new("rive-job", project).unwrap()
}
fn selector(snapshot: &ObjectSnapshot, frame: u32) -> ObjectFrameSelector<'_> {
    ObjectFrameSelector {
        instance_id: snapshot.instance_id(),
        document_id: snapshot.document_id(),
        content_revision: snapshot.content_revision(),
        document_snapshot_id: snapshot.snapshot_id(),
        context_id: "scene-root",
        scope_kind: FrameScopeKind::Authored,
        frame,
    }
}
fn witness(snapshot: &ObjectSnapshot, frame: u32) -> ObjectCompositionWitness {
    let pins = selector(snapshot, frame);
    let packet = prepare_object_frame(snapshot, &pins).unwrap();
    let scene = prepare_object_render_scene(&packet, &pins).unwrap();
    prepare_object_composition(&prepare_object_paint_plan(&scene, &pins).unwrap(), &pins).unwrap()
}
/// The request of an oracle spec (`start`, `end`, size, fps, background, artboard name).
fn request(snapshot: &ObjectSnapshot, spec: &Value) -> ObjectRiveExportRequest {
    let at = |key: &str| spec[key].as_u64().unwrap() as u32;
    ObjectRiveExportRequest {
        host: ObjectHostExportRequest {
            request_id: "rive-job".into(),
            target: TARGET.into(),
            pins: ObjectSchedulePins {
                instance_id: snapshot.instance_id().into(),
                document_id: snapshot.document_id().into(),
                content_revision: snapshot.content_revision(),
                document_snapshot_id: snapshot.snapshot_id().into(),
                context_id: "scene-root".into(),
                frame: at("start"),
                scope: ObjectScheduleScope::Authored,
            },
            output: OutputSpec::new(
                "frame",
                "rgba8",
                at("width"),
                at("height"),
                "srgb",
                "straight",
            )
            .unwrap(),
            maximum_encoded_bytes: 1 << 20,
        },
        end: at("end"),
        through: at("end"),
        fps: spec["fps"].as_number().unwrap().clone(),
        background: spec["background"].as_str().unwrap().into(),
        artboard_name: spec["artboardName"].as_str().unwrap().into(),
    }
}
/// The whole range of `request` in batches of `size` with plain witnesses; the last outcome.
fn batched(
    owner: &NativeObjectHistory,
    editor: &mut Editor,
    mut request: ObjectRiveExportRequest,
    size: u32,
    mut cancelled: impl FnMut() -> bool,
) -> ObjectRiveExportOutcome {
    let snapshot = owner.acquire_snapshot(owner.content_revision()).unwrap();
    let (mut scheduler, mut carry) = (FrameScheduler::new(), RiveCarry::default());
    let (start, end) = (request.host.pins.frame, request.end);
    let mut first = start;
    loop {
        request.through = end.min(first + size - 1);
        let outcome = export_object_rive(
            owner,
            &mut scheduler,
            editor,
            request.clone(),
            &mut carry,
            |frame| Ok(witness(&snapshot, frame)),
            &mut cancelled,
        );
        assert_eq!(scheduler.lease_counters().live(), 0);
        if request.through == end || job(&outcome).status != JobStatus::Running {
            return outcome;
        }
        assert!(
            editor.calls.is_empty(),
            "a batch that only reads never calls the editor"
        );
        assert_eq!(carry.read() as u32, request.through - start + 1);
        first = request.through + 1;
    }
}
fn job(outcome: &ObjectRiveExportOutcome) -> JobReceipt {
    outcome.host.receipt.clone().unwrap()
}
/// The held-static oracle case behind a fake editor that answers its recorded replies.
fn held_static() -> (NativeObjectHistory, Editor, ObjectRiveExportRequest) {
    let case = serde_json::from_str::<Value>(ORACLE).unwrap()["cases"][0].clone();
    assert_eq!(case["id"], "held-static");
    let owner = owner(&case["document"]);
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let request = request(&snapshot, &case["spec"]);
    let replies = case["calls"].as_array().unwrap().iter();
    let editor = Editor {
        replies: replies.map(|call| call["reply"].clone()).collect(),
        ..Editor::default()
    };
    (owner, editor, request)
}
/// Status, error code, error details and external effect of an ended job.
fn ended(outcome: &ObjectRiveExportOutcome) -> (JobStatus, &'static str, Value, Effect) {
    let receipt = job(outcome);
    let error = receipt.error.unwrap();
    let details = error.details.unwrap_or(Value::Null);
    (
        receipt.status,
        error.code,
        details,
        receipt.external_effect_disposition,
    )
}

/// Every drawing-only oracle case: the job holds the baseline's conversation, whole or one frame per
/// batch, returns the baseline's receipt beside its own, and publishes no file.
#[test]
fn the_job_holds_the_baseline_conversation_whole_or_in_batches() {
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    let cases = oracle["cases"].as_array().unwrap();
    for case in cases.iter().filter(|c| c["project"].is_null()) {
        let id = case["id"].as_str().unwrap();
        let owner = owner(&case["document"]);
        let snapshot = owner.acquire_snapshot(0).unwrap();
        let recorded = case["calls"].as_array().unwrap();
        let baseline: Vec<&str> = recorded
            .iter()
            .map(|c| c["tool"].as_str().unwrap())
            .collect();
        let mut conversations = vec![];
        for size in [1200, 1] {
            let replies = recorded.iter().map(|call| call["reply"].clone()).collect();
            let mut editor = Editor {
                replies,
                ..Editor::default()
            };
            let request = request(&snapshot, &case["spec"]);
            let outcome = batched(&owner, &mut editor, request, size, || false);
            let receipt = job(&outcome);
            assert_eq!(
                receipt.status,
                JobStatus::Succeeded,
                "{id}: {:?}",
                receipt.error
            );
            let artifact = ExportArtifact {
                target: TARGET.into(),
                files: vec![],
            };
            assert_eq!(receipt.artifact, Some(artifact), "{id}");
            assert_eq!(receipt.cleanup.status, CleanupStatus::NotRequired);
            let effect = (receipt.progress, receipt.external_effect_disposition);
            assert_eq!(effect, (1.0, Effect::Committed));
            assert!(outcome.host.release.cleanup_complete);
            assert_eq!(outcome.editor_reply.as_ref(), Some(&case["result"]), "{id}");
            let tools: Vec<&str> = editor.calls.iter().map(|(t, _)| t.as_str()).collect();
            assert_eq!(tools, baseline, "{id}");
            conversations.push(editor.calls);
        }
        assert!(
            conversations[0] == conversations[1],
            "{id}: batching changes nothing"
        );
    }
}

/// An editor refusal mid-run ends the job as a typed failure; the calls already made may have built a
/// partial scene, so the effect is indeterminate. A reply without the id the baseline reads is the same.
#[test]
fn an_editor_failure_mid_run_is_a_typed_indeterminate_failure() {
    let failed = || {
        let reason = json!({"reason":"rive_editor_failed"});
        (
            JobStatus::Failed,
            "publish_failed",
            reason,
            Effect::Indeterminate,
        )
    };
    let (owner, mut editor, request) = held_static();
    editor.fail_at = Some(3);
    let outcome = batched(&owner, &mut editor, request, 1200, || false);
    assert_eq!(ended(&outcome), failed());
    assert_eq!(
        (job(&outcome).artifact, editor.calls.len()),
        (None, 4),
        "no call after it"
    );
    assert!(outcome.editor_reply.is_none() && outcome.host.release.cleanup_complete);

    let (owner, mut editor, request) = held_static();
    editor.replies[0] = json!({"artboards":[]});
    let outcome = batched(&owner, &mut editor, request, 1200, || false);
    assert_eq!((ended(&outcome), editor.calls.len()), (failed(), 1));
}

/// Cancellation before any editor call leaves no effect; between editor calls it stops the
/// conversation there and, like a failure, leaves an indeterminate effect.
#[test]
fn a_cancel_stops_before_the_next_frame_or_editor_call() {
    let cancelled = |effect| (JobStatus::Cancelled, "cancelled", Value::Null, effect);
    let (owner, mut editor, request) = held_static();
    let outcome = batched(&owner, &mut editor, request, 1200, || true);
    assert_eq!(
        (ended(&outcome), editor.calls.len()),
        (cancelled(Effect::None), 0)
    );

    // Four frames ask first, then one ask per editor call: the seventh ask comes before the third call.
    let (owner, mut editor, request) = held_static();
    let mut asks = 0;
    let outcome = batched(&owner, &mut editor, request, 1200, || {
        asks += 1;
        asks == 7
    });
    let stopped = (ended(&outcome), editor.calls.len());
    assert_eq!(stopped, (cancelled(Effect::Indeterminate), 2));
    assert!(job(&outcome).artifact.is_none() && outcome.host.release.cleanup_complete);
}

/// The byte budget counts what is sent to the editor and is checked before each call.
#[test]
fn the_budget_bounds_the_bytes_sent_to_the_editor() {
    let (owner, mut editor, request) = held_static();
    batched(&owner, &mut editor, request, 1200, || false);
    let sent: Vec<usize> = editor
        .calls
        .iter()
        .map(|(t, a)| t.len() + a.to_string().len())
        .collect();
    let total: usize = sent.iter().sum();
    let over = |effect| {
        (
            JobStatus::Failed,
            "frame_failed",
            json!({"reason":"encoded_budget_exceeded"}),
            effect,
        )
    };
    for (budget, calls, effect) in [
        (sent[0] - 1, 0, Effect::None),
        (sent[0] + sent[1], 2, Effect::Indeterminate),
        (total - 1, sent.len() - 1, Effect::Indeterminate),
    ] {
        let (owner, mut editor, mut request) = held_static();
        request.host.maximum_encoded_bytes = budget;
        let outcome = batched(&owner, &mut editor, request, 1200, || false);
        assert_eq!((ended(&outcome), editor.calls.len()), (over(effect), calls));
    }
    let (owner, mut editor, mut request) = held_static();
    request.host.maximum_encoded_bytes = total;
    let outcome = batched(&owner, &mut editor, request, 1200, || false);
    assert_eq!(job(&outcome).status, JobStatus::Succeeded);
}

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
