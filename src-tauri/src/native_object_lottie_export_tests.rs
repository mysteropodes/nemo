//! Real original-owner Lottie publication (#2357). Run with `cargo test native_object_lottie`.
use crate::native_dispatch::NativeObjectHost;
use native_engine::{
    export_job::{
        ExportArtifact, ExternalEffectDisposition, JobStatus, LottieCarry, StagedArtifactPort,
    },
    object_codec::decode_storage_project,
    object_document::FrameScopeKind,
    object_frame_packet::ObjectFrameSelector,
    scheduler::OutputSpec,
};
use serde_json::{json, Value};

/// Pinned literally: the engine's artifact name and its default background for a bare drawing.
const OBJECT_LOTTIE_FILE_NAME: &str = "animation.json";
const DEFAULT_LOTTIE_BACKGROUND: &str = "#ffffff";

/// Every port effect in order; the published bytes are kept.
#[derive(Default)]
struct MemoryPort {
    events: Vec<&'static str>,
    staged: Option<Vec<u8>>,
    published: Option<Vec<u8>>,
}
impl StagedArtifactPort for MemoryPort {
    fn begin_staging(&mut self, _: &str, _: &str) -> Result<(), String> {
        self.events.push("begin");
        Ok(())
    }
    fn write_frame(&mut self, _: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.events.push("write");
        if name != OBJECT_LOTTIE_FILE_NAME {
            return Err("unexpected artifact name".into());
        }
        self.staged = Some(bytes.to_vec());
        Ok(())
    }
    fn publish(
        &mut self,
        _: &str,
        target: &str,
        files: &[String],
    ) -> Result<ExportArtifact, String> {
        self.events.push("publish");
        self.published = self.staged.take();
        Ok(ExportArtifact {
            target: target.into(),
            files: files.to_vec(),
        })
    }
    fn cleanup(&mut self, _: &str) -> Result<(), String> {
        self.events.push("cleanup");
        self.staged = None;
        Ok(())
    }
}

/// A bare drawing: one blue square on frame 0, held over eight frames.
fn host() -> NativeObjectHost {
    host_with(8, None)
}
/// `expression` drives the layer's opacity; one that fails is a Motion effect to finalize.
fn host_with(total_frames: u32, expression: Option<&str>) -> NativeObjectHost {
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
    let mut document = json!({"format":"nemo.native-object-document","formatVersion":2,"totalFrames":total_frames,
        "layers":[{"layerUid":"L0","timing":{"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing","contextId":"scene-root","keys":[{"frame":0}],"samples":[]}}],
        "objects":[record],"compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,
            "contexts":[{"contextId":"scene-root","layers":[{"layerUid":"L0","naturalPosition":0,"order":{}}],"scopes":[{"frameScope":{"kind":"authored","frame":0},
            "elements":[{"layerUid":"L0","strokeId":"vector","naturalPosition":0,"order":{}}]}]}],"migration":"explicit-plan-required","referencePolicy":"unresolved"}});
    if let Some(code) = expression {
        document["propertyHolders"] = json!([{"target":{"contextId":"scene-root","layerUid":"L0"},
            "properties":[{"property":"opacity","static":[40],"expression":{"enabled":true,"code":code}}]}]);
    }
    NativeObjectHost::new(
        "lottie-owner".into(),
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
/// An explicit list is its own whole range, read in one batch with nothing carried.
fn whole(frames: &[u32]) -> (u32, u32) {
    (
        frames.first().copied().unwrap_or(0),
        frames.last().copied().unwrap_or(0),
    )
}
fn output() -> OutputSpec {
    OutputSpec::new("frame", "rgba8", 64, 64, "srgb", "straight").unwrap()
}

#[test]
fn native_object_lottie_range_publishes_one_file_without_document_or_history_changes() {
    let mut owner = host();
    let snapshot = owner.history.acquire_snapshot(0).unwrap();
    let document = serde_json::to_value(snapshot.document()).unwrap();
    let history = owner.history.history_depths();
    let mut port = MemoryPort::default();
    let result = owner
        .export_pinned_object_lottie(
            &selector(&snapshot, 2),
            &[2, 3, 4],
            whole(&[2, 3, 4]),
            &mut LottieCarry::default(),
            "lottie-first".into(),
            "object-output".into(),
            output(),
            1 << 20,
            false,
            &mut port,
        )
        .unwrap();
    assert!(result.release.cleanup_complete);
    let receipt = result.receipt.unwrap();
    assert_eq!(receipt.status, JobStatus::Succeeded);
    assert_eq!(
        receipt.external_effect_disposition,
        ExternalEffectDisposition::Committed
    );
    assert_eq!(receipt.document_snapshot_id, snapshot.snapshot_id());
    assert_eq!(receipt.pinned_revision, 0);
    assert_eq!(receipt.artifact.unwrap().files, [OBJECT_LOTTIE_FILE_NAME]);
    assert_eq!(port.events, ["begin", "write", "publish"]);
    let lottie: Value = serde_json::from_slice(port.published.as_ref().unwrap()).unwrap();
    // The request's range and size; the bare drawing's default rate and background.
    assert_eq!(
        (&lottie["ip"], &lottie["op"], &lottie["w"], &lottie["h"]),
        (&json!(2), &json!(5), &json!(64), &json!(64))
    );
    assert_eq!(lottie["fr"], json!(24));
    let layers = lottie["layers"].as_array().unwrap();
    assert_eq!(layers.len(), 2, "the held square and the background solid");
    assert_eq!(layers[1]["sc"], DEFAULT_LOTTIE_BACKGROUND);
    assert_eq!(
        serde_json::to_value(owner.history.acquire_snapshot(0).unwrap().document()).unwrap(),
        document
    );
    assert_eq!(owner.history.history_depths(), history);

    // The session barrier of the PNG and SVG exports: the same request id is not replayed.
    let replay = owner.export_pinned_object_lottie(
        &selector(&snapshot, 2),
        &[2, 3, 4],
        whole(&[2, 3, 4]),
        &mut LottieCarry::default(),
        "lottie-first".into(),
        "object-output".into(),
        output(),
        1 << 20,
        false,
        &mut MemoryPort::default(),
    );
    assert_eq!(
        replay.unwrap_err(),
        "native object export session is unavailable"
    );
}

#[test]
fn native_object_lottie_refuses_gapped_frames_a_stale_owner_and_a_small_budget() {
    let mut owner = host();
    let snapshot = owner.history.acquire_snapshot(0).unwrap();
    // A macro, so the outcome type stays inferred from the host method.
    macro_rules! run {
        ($owner:expr, $expected:expr, $frames:expr, $id:expr, $budget:expr, $port:expr $(,)?) => {
            $owner.export_pinned_object_lottie(
                $expected,
                $frames,
                whole($frames),
                &mut LottieCarry::default(),
                $id.into(),
                "object-output".into(),
                output(),
                $budget,
                false,
                $port,
            )
        };
    }
    let gapped: [&[u32]; 4] = [&[0, 2], &[1, 2], &[], &[0, 0]];
    for frames in gapped {
        let mut port = MemoryPort::default();
        let refused = run!(
            owner,
            &selector(&snapshot, 0),
            frames,
            "gapped",
            1 << 20,
            &mut port,
        );
        assert_eq!(
            refused.unwrap_err(),
            "native Lottie export frames must be one bounded contiguous range"
        );
        assert!(port.events.is_empty());
    }
    let mut stale = selector(&snapshot, 0);
    stale.content_revision = 1;
    let mut port = MemoryPort::default();
    let refused = run!(owner, &stale, &[0, 1], "stale", 1 << 20, &mut port);
    assert_eq!(refused.unwrap_err(), "native object export owner is stale");
    assert!(port.events.is_empty());

    // A document larger than the budget is staged, then removed: nothing is published.
    let mut port = MemoryPort::default();
    let outcome = run!(
        owner,
        &selector(&snapshot, 0),
        &[0, 1],
        "small",
        16,
        &mut port,
    )
    .unwrap();
    let receipt = outcome.receipt.unwrap();
    assert_eq!(receipt.status, JobStatus::Failed);
    assert_eq!(receipt.error.unwrap().code, "frame_failed");
    assert_eq!(port.events, ["begin", "cleanup"]);
    assert!(port.published.is_none() && outcome.release.cleanup_complete);

    // The clean failure left no debt: the same range is exported again under a workable budget.
    let mut port = MemoryPort::default();
    let retried = run!(
        owner,
        &selector(&snapshot, 0),
        &[0, 1],
        "retried",
        1 << 20,
        &mut port,
    )
    .unwrap();
    assert_eq!(retried.receipt.unwrap().status, JobStatus::Succeeded);
    assert_eq!(port.events, ["begin", "write", "publish"]);
}

#[test]
fn native_object_lottie_range_runs_to_the_engine_cap_in_motion_batches_and_not_one_frame_further() {
    let mut owner = host_with(1400, None);
    let snapshot = owner.history.acquire_snapshot(0).unwrap();
    let mut port = MemoryPort::default();
    // A 1201-frame range, and a batch of 33 frames: refused before any witness or port effect.
    let refusals: [((u32, u32), u32); 2] = [((0, 1200), 32), ((0, 1199), 33)];
    for (range, batch) in refusals {
        let frames: Vec<u32> = (0..batch).collect();
        let refused = owner.export_pinned_object_lottie(
            &selector(&snapshot, 0),
            &frames,
            range,
            &mut LottieCarry::default(),
            "lottie-over".into(),
            "object-output".into(),
            output(),
            NativeObjectHost::MAX_LOTTIE_EXPORT_BYTES,
            false,
            &mut port,
        );
        assert_eq!(
            refused.unwrap_err(),
            "native Lottie export frames must be one bounded contiguous range"
        );
    }
    assert!(port.events.is_empty());

    // Exactly the cap: 38 batches, Motion finalized by the owner after each, one file at the end.
    let (start, end) = (100u32, 1299u32);
    assert_eq!(
        (end - start + 1) as usize,
        NativeObjectHost::MAX_LOTTIE_EXPORT_FRAMES
    );
    let mut carry = LottieCarry::default();
    let mut first = start;
    let receipt = loop {
        let frames: Vec<u32> = (first..=end.min(first + 31)).collect();
        let outcome = owner
            .export_pinned_object_lottie(
                &selector(&snapshot, first),
                &frames,
                (start, end),
                &mut carry,
                "lottie-full".into(),
                "object-output".into(),
                output(),
                NativeObjectHost::MAX_LOTTIE_EXPORT_BYTES,
                false,
                &mut port,
            )
            .unwrap();
        let receipt = outcome.receipt.unwrap();
        assert_eq!(receipt.error, None, "batch at frame {first}");
        assert_eq!(owner.pending_object_motion_frames(), frames);
        let commit = owner
            .finalize_object_motion_effects(&selector(&snapshot, first), &frames)
            .unwrap();
        assert!(commit.is_some_and(|commit| !commit.changed()));
        first += frames.len() as u32;
        if first > end {
            break receipt;
        }
        assert_eq!(receipt.status, JobStatus::Running);
        assert!(outcome.release.receipts.is_empty() && outcome.release.cleanup_complete);
        assert!(
            port.events.is_empty(),
            "only the last batch touches the port"
        );
        assert_eq!(carry.read() as u32, first - start);
    };
    assert_eq!(receipt.status, JobStatus::Succeeded);
    assert_eq!(port.events, ["begin", "write", "publish"]);
    let lottie: Value = serde_json::from_slice(port.published.as_ref().unwrap()).unwrap();
    assert_eq!((&lottie["ip"], &lottie["op"]), (&json!(100), &json!(1300)));
    assert_eq!(lottie["layers"].as_array().unwrap().len(), 2);
}

/// A frame whose Motion effects await the owner's finalization refuses the whole batch before the
/// job, as the SVG branch does: every frame is pending together, nothing is staged or carried,
/// and the same batch is exported once the owner has finalized them.
#[test]
fn native_object_lottie_batch_with_unfinalized_motion_is_refused_whole_then_exported() {
    let mut owner = host_with(8, Some("missing.value"));
    let snapshot = owner.history.acquire_snapshot(0).unwrap();
    let (mut port, mut carry) = (MemoryPort::default(), LottieCarry::default());
    let frames = [0u32, 1, 2];
    macro_rules! export {
        () => {
            owner.export_pinned_object_lottie(
                &selector(&snapshot, 0),
                &frames,
                whole(&frames),
                &mut carry,
                "lottie-motion".into(),
                "object-output".into(),
                output(),
                1 << 20,
                false,
                &mut port,
            )
        };
    }
    let refused = export!().unwrap_err();
    assert!(
        refused.contains("await owner finalization"),
        "unexpected refusal: {refused}"
    );
    assert_eq!(owner.pending_object_motion_frames(), frames);
    assert!(port.events.is_empty() && carry.read() == 0);
    let commit = owner
        .finalize_object_motion_effects(&selector(&snapshot, 0), &frames)
        .unwrap();
    assert!(commit.is_some_and(|commit| !commit.changed()));
    let exported = export!().unwrap();
    assert_eq!(exported.receipt.unwrap().status, JobStatus::Succeeded);
    assert_eq!(port.events, ["begin", "write", "publish"]);
}
