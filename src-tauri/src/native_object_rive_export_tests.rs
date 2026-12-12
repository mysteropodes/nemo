//! Real original-owner Rive export behind a fake editor (#2357). Run with `cargo test native_object_rive`.
use crate::native_dispatch::NativeObjectHost;
use native_engine::{
    export_job::{
        CleanupStatus, ExternalEffectDisposition, JobReceipt, JobStatus, ObjectRiveExportOutcome,
        ObjectRiveExportStep, RiveCarry, RiveEditorPort,
    },
    object_codec::decode_storage_project,
    object_document::FrameScopeKind,
    object_frame_packet::ObjectFrameSelector,
    scheduler::OutputSpec,
};
use serde_json::{json, Value};

/// Records every call; answers with the ids the conversation reads, `{}` otherwise.
#[derive(Default)]
struct Editor {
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
        Ok(match command.as_str() {
            "createArtboard" => json!({"artboards":[{"id":format!("a{at}")}]}),
            "createLinearAnimations" => json!({"animations":[{"id":"anim"}]}),
            "addComponents" => json!({"components":[{"id":"c"}]}),
            _ => json!({}),
        })
    }
}

/// A bare drawing: one blue square on frame 0, held over eight frames.
fn host() -> NativeObjectHost {
    let cases: Value = serde_json::from_str(include_str!(
        "../../engineering/application/examples/native-object-v1/cases.json"
    ))
    .unwrap();
    let mut record = cases["records"][0].clone();
    record["target"] = json!({"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},"layerUid":"L0","strokeId":"vector"});
    record["geometry"]["segments"] = json!([[4, 4], [28, 4], [28, 28], [4, 28]].map(
        |[x, y]| json!({"point":{"x":x,"y":y},"handleIn":{"x":0,"y":0},"handleOut":{"x":0,"y":0}})
    ));
    record["fill"] = json!({"kind":"solid","r":0,"g":0,"b":1,"a":1});
    let document = json!({"format":"nemo.native-object-document","formatVersion":2,"totalFrames":8,
        "layers":[{"layerUid":"L0","timing":{"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing","contextId":"scene-root","keys":[{"frame":0}],"samples":[]}}],
        "objects":[record],"compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,
            "contexts":[{"contextId":"scene-root","layers":[{"layerUid":"L0","naturalPosition":0,"order":{}}],"scopes":[{"frameScope":{"kind":"authored","frame":0},
            "elements":[{"layerUid":"L0","strokeId":"vector","naturalPosition":0,"order":{}}]}]}],"migration":"explicit-plan-required","referencePolicy":"unresolved"}});
    NativeObjectHost::new(
        "rive-owner".into(),
        decode_storage_project(&serde_json::to_vec(&document).unwrap()).unwrap(),
    )
    .unwrap()
}
fn selector(
    snapshot: &native_engine::object_snapshot::ObjectSnapshot,
    frame: u32,
) -> ObjectFrameSelector<'_> {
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
fn output() -> OutputSpec {
    OutputSpec::new("frame", "rgba8", 64, 64, "srgb", "straight").unwrap()
}
const ARTBOARD: &str = "Nemo Export 2026-12-11 09:30";

/// Frames 2..=4 as one whole range, under `budget`, with `cancelled` answering every ask.
fn export(
    owner: &mut NativeObjectHost,
    editor: &mut Editor,
    id: &str,
    frames: &[u32],
    budget: usize,
    cancelled: bool,
) -> Result<ObjectRiveExportOutcome, String> {
    Ok(match plan(owner, id, frames, budget, cancelled)? {
        ObjectRiveExportStep::Settled(outcome) => outcome,
        ObjectRiveExportStep::Conversation(conversation) => {
            conversation.drive(editor, || cancelled)
        }
    })
}
/// The owner's half alone: frames 2..=4 read and planned, the editor not yet called.
fn plan(
    owner: &mut NativeObjectHost,
    id: &str,
    frames: &[u32],
    budget: usize,
    cancelled: bool,
) -> Result<ObjectRiveExportStep, String> {
    let snapshot = owner.history.acquire_snapshot(0).unwrap();
    owner.plan_pinned_object_rive(
        &selector(&snapshot, frames[0]),
        frames,
        (frames[0], frames[frames.len() - 1]),
        &mut RiveCarry::default(),
        id.into(),
        "object-output".into(),
        output(),
        budget,
        ARTBOARD.into(),
        || cancelled,
    )
}
fn job(outcome: &ObjectRiveExportOutcome) -> JobReceipt {
    outcome.host.receipt.clone().unwrap()
}

#[test]
fn native_object_rive_range_builds_one_artboard_without_document_or_history_changes() {
    let mut owner = host();
    let snapshot = owner.history.acquire_snapshot(0).unwrap();
    let document = serde_json::to_value(snapshot.document()).unwrap();
    let history = owner.history.history_depths();
    let mut editor = Editor::default();
    let outcome = export(
        &mut owner,
        &mut editor,
        "rive-first",
        &[2, 3, 4],
        1 << 20,
        false,
    )
    .unwrap();
    assert!(outcome.host.release.cleanup_complete);
    let receipt = job(&outcome);
    assert_eq!(receipt.status, JobStatus::Succeeded);
    assert_eq!(
        receipt.external_effect_disposition,
        ExternalEffectDisposition::Committed
    );
    assert!(matches!(receipt.cleanup.status, CleanupStatus::NotRequired));
    assert_eq!(receipt.document_snapshot_id, snapshot.snapshot_id());
    let artifact = receipt.artifact.unwrap();
    assert_eq!(
        (artifact.target.as_str(), artifact.files.len()),
        ("object-output", 0)
    );
    assert!(outcome.editor_reply.is_some());
    // The artboard the request names, at the output size, with the bare drawing's default rate.
    let (tool, args) = &editor.calls[0];
    assert_eq!(tool, "open_file_editor");
    let artboard = &args["data"]["createArtboard"][0];
    assert_eq!(
        (&artboard["name"], &artboard["width"], &artboard["height"]),
        (&json!(ARTBOARD), &json!(64), &json!(64))
    );
    let rate = editor
        .calls
        .iter()
        .find(|(tool, _)| tool == "set_property_values");
    assert!(rate.unwrap().1.to_string().contains("\"56\":24"));
    assert_eq!(
        serde_json::to_value(owner.history.acquire_snapshot(0).unwrap().document()).unwrap(),
        document
    );
    assert_eq!(owner.history.history_depths(), history);

    // The owner keeps no Rive receipt after the editor, so the next export is admitted.
    let next = export(
        &mut owner,
        &mut Editor::default(),
        "rive-second",
        &[2, 3, 4],
        1 << 20,
        false,
    );
    assert_eq!(job(&next.unwrap()).status, JobStatus::Succeeded);
}

#[test]
fn native_object_rive_refuses_gapped_frames_and_settles_cancel_budget_and_editor_failure() {
    let mut owner = host();
    let gapped = export(
        &mut owner,
        &mut Editor::default(),
        "rive-gap",
        &[2, 4],
        1 << 20,
        false,
    );
    assert_eq!(
        gapped.unwrap_err(),
        "native Rive export frames must be one bounded contiguous range"
    );

    // Cancelled and over budget before any editor call: no effect, nothing retained.
    let mut editor = Editor::default();
    let cancelled = export(
        &mut owner,
        &mut editor,
        "rive-cancel",
        &[2, 3],
        1 << 20,
        true,
    )
    .unwrap();
    let receipt = job(&cancelled);
    assert!(receipt.status == JobStatus::Cancelled && receipt.error.is_none());
    assert_eq!(
        receipt.external_effect_disposition,
        ExternalEffectDisposition::None
    );
    let over = export(&mut owner, &mut editor, "rive-budget", &[2, 3], 16, false).unwrap();
    let error = job(&over).error.unwrap();
    assert_eq!(error.code, "frame_failed");
    assert_eq!(error.details.unwrap()["reason"], "encoded_budget_exceeded");
    assert!(editor.calls.is_empty());

    // A refusal after the first call leaves a partial artboard: indeterminate. The effect is in
    // the editor, not in the owner, which keeps no Rive receipt and admits the next export.
    let mut failing = Editor {
        fail_at: Some(1),
        ..Editor::default()
    };
    let failed = export(
        &mut owner,
        &mut failing,
        "rive-fail",
        &[2, 3],
        1 << 20,
        false,
    )
    .unwrap();
    let receipt = job(&failed);
    assert_eq!(receipt.status, JobStatus::Failed);
    assert_eq!(
        receipt.external_effect_disposition,
        ExternalEffectDisposition::Indeterminate
    );
    let error = receipt.error.unwrap();
    assert_eq!(error.code, "publish_failed");
    assert_eq!(error.details.unwrap()["reason"], "rive_editor_failed");
    let after = export(
        &mut owner,
        &mut Editor::default(),
        "rive-after",
        &[2, 3],
        1 << 20,
        false,
    );
    assert_eq!(job(&after.unwrap()).status, JobStatus::Succeeded);
}

#[test]
fn native_object_rive_conversation_is_driven_on_another_thread_after_the_owner_is_gone() {
    let mut owner = host();
    let step = plan(&mut owner, "rive-thread", &[2, 3, 4], 1 << 20, false).unwrap();
    let ObjectRiveExportStep::Conversation(conversation) = step else {
        panic!("the batch that ends the range returns its conversation");
    };
    drop(owner);
    let (outcome, editor) = std::thread::spawn(move || {
        let mut editor = Editor::default();
        (conversation.drive(&mut editor, || false), editor)
    })
    .join()
    .unwrap();
    assert_eq!(job(&outcome).status, JobStatus::Succeeded);
    assert_eq!(editor.calls[0].0, "open_file_editor");
}
