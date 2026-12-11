//! #2357 G44 job join: the Rive range job against the baseline conversation (the Rive oracle's recorded
//! editor replies), its editor failure, budget and cancellation, with a fake editor behind the public
//! port. No socket is opened. The Motion batch tests are in `native_vector_export_rive_job_batches.rs`.
use super::{
    export_object_rive, ObjectRiveExportOutcome, ObjectRiveExportRequest, RiveCarry, RiveEditorPort,
};
use crate::export_job::native_vector_export::native_vector_export_rive::driver::{
    export_rive, RiveEditor,
};
use crate::export_job::native_vector_export::native_vector_export_rive::{
    RiveExportError, RiveSpec,
};
use crate::export_job::{
    CleanupStatus, ExportArtifact, ExternalEffectDisposition as Effect, JobReceipt, JobStatus,
    ObjectHostExportRequest,
};
use crate::history::NativeObjectHistory;
use crate::object_codec::decode_storage_project;
use crate::object_document::FrameScopeKind;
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
/// Status, error code (empty when none), error details and external effect of an ended job.
fn ended(outcome: &ObjectRiveExportOutcome) -> (JobStatus, &'static str, Value, Effect) {
    let receipt = job(outcome);
    let (code, details) = receipt.error.map_or(("", Value::Null), |error| {
        (error.code, error.details.unwrap_or(Value::Null))
    });
    (
        receipt.status,
        code,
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
    let cancelled = |effect| (JobStatus::Cancelled, "", Value::Null, effect);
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

    // A cancel callback that panics between editor calls is a frame failure, as in the Lottie job.
    let (owner, mut editor, request) = held_static();
    let mut asks = 0;
    let outcome = batched(&owner, &mut editor, request, 1200, || {
        asks += 1;
        assert!(asks != 7, "injected cancel panic");
        false
    });
    let failed = (
        JobStatus::Failed,
        "frame_failed",
        Value::Null,
        Effect::Indeterminate,
    );
    assert_eq!((ended(&outcome), editor.calls.len()), (failed, 2));
    let message = job(&outcome).error.unwrap().message;
    assert_eq!(message, "export callback panicked");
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

/// Records the driver's calls and answers with the recorded replies, behind the crate's own editor trait.
struct OneShot<'a>(&'a [Value], Vec<(String, Value)>);
impl RiveEditor for OneShot<'_> {
    fn call(&mut self, tool: &str, args: Value) -> Result<Value, RiveExportError> {
        let reply = self.0.get(self.1.len()).cloned().unwrap_or(Value::Null);
        self.1.push((tool.to_owned(), args));
        Ok(reply)
    }
}

/// Every argument of every editor call of a multi-frame range read one frame per batch equals what
/// `plan_rive` and the driver produce from all the paint plans in one shot.
#[test]
fn every_call_argument_matches_the_one_shot_plan_and_driver() {
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    let case = &oracle["cases"][1];
    assert_eq!(case["id"], "translation-and-morph");
    let owner = owner(&case["document"]);
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let request = request(&snapshot, &case["spec"]);
    let replies: Vec<Value> = case["calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["reply"].clone())
        .collect();
    let spec = RiveSpec {
        start: request.host.pins.frame,
        end: request.end,
        fps: request.fps.clone(),
        width: request.host.output.dimensions().0,
        height: request.host.output.dimensions().1,
        background: request.background.clone(),
        artboard_name: request.artboard_name.clone(),
    };
    let plans: Vec<_> = (spec.start..=spec.end)
        .map(|frame| {
            let pins = selector(&snapshot, frame);
            let packet = prepare_object_frame(&snapshot, &pins).unwrap();
            let scene = prepare_object_render_scene(&packet, &pins).unwrap();
            prepare_object_paint_plan(&scene, &pins).unwrap()
        })
        .collect();
    assert!(plans.len() > 1);
    let mut one_shot = OneShot(&replies, vec![]);
    let reply = export_rive(&plans, &spec, &mut one_shot).unwrap();
    let mut editor = Editor {
        replies: replies.clone(),
        ..Editor::default()
    };
    let outcome = batched(&owner, &mut editor, request, 1, || false);
    assert_eq!(outcome.editor_reply, Some(reply));
    assert_eq!(editor.calls.len(), one_shot.1.len());
    for (k, (job_call, direct)) in editor.calls.iter().zip(&one_shot.1).enumerate() {
        assert!(job_call == direct, "call {k}: {job_call:?} != {direct:?}");
    }
}

/// Every outcome the job ends in, as the v2 wire carries it (`protocol::job_receipt`), pinned in
/// `fixtures/native-vector-export-rive/receipts.json`, which the Node contract test feeds through the wire's
/// receipt check. `NEMO_WRITE_RIVE_RECEIPTS=1` rewrites the fixture.
#[test]
fn every_outcome_is_pinned_as_its_wire_receipt() {
    let sent = {
        let (owner, mut editor, request) = held_static();
        batched(&owner, &mut editor, request, 1200, || false);
        editor
            .calls
            .iter()
            .map(|(t, a)| t.len() + a.to_string().len())
            .collect::<Vec<_>>()
    };
    let panicking = |asks: &mut u32| {
        *asks += 1;
        assert!(*asks != 7, "injected cancel panic");
        false
    };
    let mut out = serde_json::Map::new();
    for label in [
        "running",
        "succeeded",
        "editor_refused",
        "editor_reply_refused",
        "over_budget_before_editor",
        "over_budget_mid_conversation",
        "cancelled_before_editor",
        "cancelled_mid_conversation",
        "cancel_callback_panicked",
        "frame_failed",
    ] {
        let (owner, mut editor, mut request) = held_static();
        let snapshot = owner.acquire_snapshot(0).unwrap();
        let mut asks = 0;
        let mut cancelled = |_: &mut u32| false;
        let mut cancel: &mut dyn FnMut(&mut u32) -> bool = &mut cancelled;
        let (mut always, mut seventh, mut panics) = (
            |_: &mut u32| true,
            |a: &mut u32| {
                *a += 1;
                *a == 7
            },
            panicking,
        );
        match label {
            "running" => request.through = request.host.pins.frame,
            "editor_refused" => editor.fail_at = Some(3),
            "editor_reply_refused" => editor.replies[0] = json!({"artboards":[]}),
            "over_budget_before_editor" => request.host.maximum_encoded_bytes = 1,
            "over_budget_mid_conversation" => {
                request.host.maximum_encoded_bytes = sent[0] + sent[1]
            }
            "cancelled_before_editor" => cancel = &mut always,
            "cancelled_mid_conversation" => cancel = &mut seventh,
            "cancel_callback_panicked" => cancel = &mut panics,
            _ => {}
        }
        let outcome = export_object_rive(
            &owner,
            &mut FrameScheduler::new(),
            &mut editor,
            request,
            &mut RiveCarry::default(),
            |frame| match (label, frame) {
                ("frame_failed", 2) => Err("injected witness failure".to_owned()),
                _ => Ok(witness(&snapshot, frame)),
            },
            || cancel(&mut asks),
        );
        let mut receipt = crate::protocol::job_receipt(&job(&outcome));
        // The document id is process-unique; the pinned receipt names one fixed snapshot.
        assert_eq!(receipt["documentSnapshotId"], snapshot.snapshot_id());
        receipt["documentSnapshotId"] = json!("native-object:native-document-1:0");
        out.insert(label.into(), receipt);
    }
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/native-vector-export-rive/receipts.json"
    );
    let written = serde_json::to_string_pretty(&Value::Object(out)).unwrap() + "\n";
    if std::env::var_os("NEMO_WRITE_RIVE_RECEIPTS").is_some() {
        std::fs::write(path, &written).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        written,
        "the pinned wire receipts"
    );
}

#[path = "native_vector_export_rive_job_batches.rs"]
mod batches;
