//! #2357 G43 job join: the Lottie range job against the kernel oracle (the real baseline `lottieBuild`
//! output in `fixtures/native-vector-export-lottie/oracle.json`), its snapshot pin, its refusals and its
//! cancellation. Every witness comes from the codec, history owner, frame packet, render scene and paint
//! plan the PNG and SVG exports use.
use super::{
    export_object_lottie, ObjectLottieExportRequest, MAX_OBJECT_LOTTIE_FRAMES,
    OBJECT_LOTTIE_FILE_NAME,
};
use crate::export_job::{
    CleanupStatus, ExportArtifact, ExportJobErrorKind, ExternalEffectDisposition, JobStatus,
    ObjectHostExportOutcome, ObjectHostExportRequest, StagedArtifactPort,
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

const ORACLE: &str = include_str!("fixtures/native-vector-export-lottie/oracle.json");
const BUDGET: usize = 1 << 20;

/// Every port effect in order; `fail` names the callback that refuses.
#[derive(Default)]
struct Port {
    events: Vec<&'static str>,
    staged: Vec<(String, Vec<u8>)>,
    published: Vec<(String, Vec<u8>)>,
    fail: Option<&'static str>,
    /// How many cleanups refuse before one succeeds.
    failing_cleanups: usize,
    foreign_manifest: bool,
}
impl Port {
    fn callback(&mut self, name: &'static str) -> Result<(), String> {
        self.events.push(name);
        if self.fail == Some(name) {
            return Err("injected callback failure".into());
        }
        Ok(())
    }
}
impl StagedArtifactPort for Port {
    fn begin_staging(&mut self, _: &str, _: &str) -> Result<(), String> {
        self.callback("begin")
    }
    fn write_frame(&mut self, _: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.callback("write")?;
        self.staged.push((name.to_owned(), bytes.to_vec()));
        Ok(())
    }
    fn publish(
        &mut self,
        _: &str,
        target: &str,
        files: &[String],
    ) -> Result<ExportArtifact, String> {
        self.callback("publish")?;
        self.published.append(&mut self.staged);
        Ok(ExportArtifact {
            target: if self.foreign_manifest {
                "foreign".into()
            } else {
                target.into()
            },
            files: files.to_vec(),
        })
    }
    fn cleanup(&mut self, _: &str) -> Result<(), String> {
        self.callback("cleanup")?;
        if self.failing_cleanups > 0 {
            self.failing_cleanups -= 1;
            return Err("injected cleanup failure".into());
        }
        self.staged.clear();
        Ok(())
    }
}

fn case(id: &str) -> Value {
    let oracle: Value = serde_json::from_str(ORACLE).unwrap();
    let cases = oracle["cases"].as_array().unwrap();
    cases.iter().find(|case| case["id"] == id).unwrap().clone()
}
fn owner(case: &Value) -> NativeObjectHistory {
    NativeObjectHistory::new(
        "lottie-job",
        decode_storage_project(&serde_json::to_vec(&case["document"]).unwrap()).unwrap(),
    )
    .unwrap()
}
fn witness(snapshot: &ObjectSnapshot, frame: u32) -> ObjectCompositionWitness {
    let pins = ObjectFrameSelector {
        instance_id: snapshot.instance_id(),
        document_id: snapshot.document_id(),
        content_revision: snapshot.content_revision(),
        document_snapshot_id: snapshot.snapshot_id(),
        context_id: "scene-root",
        scope_kind: FrameScopeKind::Authored,
        frame,
    };
    let packet = prepare_object_frame(snapshot, &pins).unwrap();
    let scene = prepare_object_render_scene(&packet, &pins).unwrap();
    prepare_object_composition(&prepare_object_paint_plan(&scene, &pins).unwrap(), &pins).unwrap()
}
fn request(snapshot: &ObjectSnapshot, case: &Value) -> ObjectLottieExportRequest {
    let spec = &case["spec"];
    let dimension = |key: &str| spec[key].as_u64().unwrap() as u32;
    ObjectLottieExportRequest {
        host: ObjectHostExportRequest {
            request_id: "lottie-job".into(),
            target: "/published/lottie".into(),
            pins: ObjectSchedulePins {
                instance_id: snapshot.instance_id().into(),
                document_id: snapshot.document_id().into(),
                content_revision: snapshot.content_revision(),
                document_snapshot_id: snapshot.snapshot_id().into(),
                context_id: "scene-root".into(),
                frame: dimension("start"),
                scope: ObjectScheduleScope::Authored,
            },
            output: OutputSpec::new(
                "frame",
                "rgba8",
                dimension("width"),
                dimension("height"),
                "srgb",
                "straight",
            )
            .unwrap(),
            maximum_encoded_bytes: BUDGET,
        },
        end: dimension("end"),
        fps: spec["fps"].as_number().unwrap().clone(),
        background: spec["background"].as_str().unwrap().into(),
        include_shadow_guides: spec["includeShadowGuides"].as_bool().unwrap_or(false),
    }
}
fn run(
    owner: &NativeObjectHistory,
    port: &mut Port,
    request: ObjectLottieExportRequest,
    snapshot: &ObjectSnapshot,
) -> ObjectHostExportOutcome {
    let mut scheduler = FrameScheduler::new();
    let outcome = export_object_lottie(
        owner,
        &mut scheduler,
        port,
        request,
        |frame| Ok(witness(snapshot, frame)),
        || false,
    );
    assert_eq!(scheduler.lease_counters().live(), 0);
    outcome
}
/// Numbers equal to 1e-9, as the kernel's own oracle comparison.
fn same(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Number(a), Value::Number(e)) => {
            let (a, e) = (a.as_f64().unwrap(), e.as_f64().unwrap());
            (a - e).abs() <= 1e-9 * (1.0 + e.abs())
        }
        (Value::Array(a), Value::Array(e)) => {
            a.len() == e.len() && a.iter().zip(e).all(|(a, e)| same(a, e))
        }
        (Value::Object(a), Value::Object(e)) => {
            a.keys().eq(e.keys()) && a.iter().all(|(key, value)| same(value, &e[key]))
        }
        _ => actual == expected,
    }
}
/// Nothing reached a destination and the staging area is gone.
fn assert_contained(port: &Port, outcome: &ObjectHostExportOutcome) {
    assert!(port.published.is_empty() && port.staged.is_empty());
    assert_eq!(port.events.last(), Some(&"cleanup"));
    assert!(outcome.release.cleanup_complete);
    let receipt = outcome.receipt.as_ref().unwrap();
    assert!(receipt.artifact.is_none());
    assert_eq!(receipt.cleanup.status, CleanupStatus::Complete);
}

#[test]
fn a_range_is_published_as_one_file_matching_the_baseline_oracle() {
    // `range-subset` starts at frame 1: the range is the request's, not the document's.
    for id in [
        "two-layers-moving",
        "slot-runs",
        "fractional",
        "range-subset",
    ] {
        let case = case(id);
        let owner = owner(&case);
        let snapshot = owner.acquire_snapshot(0).unwrap();
        let mut port = Port::default();
        let outcome = run(&owner, &mut port, request(&snapshot, &case), &snapshot);
        let receipt = outcome.receipt.unwrap();
        assert_eq!(receipt.status, JobStatus::Succeeded, "{id}");
        assert_eq!(receipt.progress, 1.0);
        assert_eq!(
            (
                receipt.pinned_revision,
                receipt.document_snapshot_id.as_str()
            ),
            (0, snapshot.snapshot_id())
        );
        assert_eq!(
            receipt.external_effect_disposition,
            ExternalEffectDisposition::Committed
        );
        assert_eq!(
            receipt.artifact.clone().unwrap(),
            ExportArtifact {
                target: "/published/lottie".into(),
                files: vec![OBJECT_LOTTIE_FILE_NAME.into()],
            }
        );
        assert!(outcome.release.cleanup_complete);
        assert_eq!(outcome.release.receipts, [receipt]);
        assert_eq!(port.events, ["begin", "write", "publish"]);
        assert_eq!(port.published.len(), 1);
        assert_eq!(port.published[0].0, OBJECT_LOTTIE_FILE_NAME);
        let lottie: Value = serde_json::from_slice(&port.published[0].1).unwrap();
        assert!(same(&lottie, &case["lottie"]), "{id}: {lottie}");
    }
}

#[test]
fn the_output_is_the_pinned_revision_and_no_other_revision_can_enter_it() {
    let case = case("two-layers-moving");
    let mut owner = owner(&case);
    let pinned = owner.acquire_snapshot(0).unwrap();
    let mut before = Port::default();
    let outcome = run(&owner, &mut before, request(&pinned, &case), &pinned);
    assert_eq!(outcome.receipt.unwrap().status, JobStatus::Succeeded);

    // Revision 1: the first stroke of L0 at frame 0 gets a green fill.
    let edit = json!({"command":"object.fill.set",
        "stableTarget":{"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},
            "layerUid":"L0","strokeId":"s-0-0-0"},
        "fill":{"kind":"solid","r":0,"g":1,"b":0,"a":1}});
    let fill = owner
        .prepare_fill_json(&serde_json::to_vec(&edit).unwrap())
        .unwrap();
    assert_eq!(owner.commit_fill(fill), Ok(1));
    let edited = owner.acquire_snapshot(1).unwrap();

    // A request still pinned to revision 0 is refused before any effect.
    let mut stale = Port::default();
    let outcome = run(&owner, &mut stale, request(&pinned, &case), &pinned);
    assert_eq!(
        outcome.receipt.unwrap_err().kind,
        ExportJobErrorKind::InvalidRequest
    );
    assert!(stale.events.is_empty() && outcome.release.receipts.is_empty());

    // A job pinned to revision 1 fails, with nothing published, as soon as one frame of
    // its range is evaluated from another revision.
    let mut mixed = Port::default();
    let mut scheduler = FrameScheduler::new();
    let outcome = export_object_lottie(
        &owner,
        &mut scheduler,
        &mut mixed,
        request(&edited, &case),
        |frame| Ok(witness(if frame == 2 { &pinned } else { &edited }, frame)),
        || false,
    );
    let receipt = outcome.receipt.clone().unwrap();
    assert_eq!(receipt.status, JobStatus::Failed);
    assert_eq!(receipt.error.unwrap().code, "frame_failed");
    assert_eq!(mixed.events, ["begin", "cleanup"]);
    assert_contained(&mixed, &outcome);
    assert_eq!(scheduler.lease_counters().live(), 0);

    // The edit is visible only to a job pinned to it.
    let mut after = Port::default();
    let outcome = run(&owner, &mut after, request(&edited, &case), &edited);
    assert_eq!(outcome.receipt.unwrap().pinned_revision, 1);
    assert_ne!(after.published[0].1, before.published[0].1);
}

#[test]
fn an_empty_oversized_or_out_of_document_range_is_refused_before_any_effect() {
    let case = case("two-layers-moving");
    let owner = owner(&case);
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let base = || request(&snapshot, &case);
    let total = snapshot.document().total_frames();
    let mut inverted = base();
    inverted.host.pins.frame = 2;
    inverted.end = 1;
    let mut outside = base();
    outside.end = total;
    let mut oversized = base();
    oversized.end = MAX_OBJECT_LOTTIE_FRAMES as u32;
    let mut no_rate = base();
    no_rate.fps = 0.into();
    let mut no_background = base();
    no_background.background.clear();
    let mut no_budget = base();
    no_budget.host.maximum_encoded_bytes = 0;
    for refused in [
        inverted,
        outside,
        oversized,
        no_rate,
        no_background,
        no_budget,
    ] {
        let mut port = Port::default();
        let mut asked = 0;
        let mut scheduler = FrameScheduler::new();
        let outcome = export_object_lottie(
            &owner,
            &mut scheduler,
            &mut port,
            refused,
            |frame| {
                asked += 1;
                Ok(witness(&snapshot, frame))
            },
            || false,
        );
        assert_eq!(
            outcome.receipt.unwrap_err().kind,
            ExportJobErrorKind::InvalidRequest
        );
        assert!(outcome.release.receipts.is_empty() && outcome.release.cleanup_complete);
        assert!(port.events.is_empty());
        assert_eq!((asked, scheduler.lease_counters().live()), (0, 0));
    }
}

#[test]
fn cancellation_at_any_point_removes_staging_and_publishes_nothing() {
    let case = case("two-layers-moving");
    let owner = owner(&case);
    let snapshot = owner.acquire_snapshot(0).unwrap();
    // Four frames ask five times: once before each frame and once before the write.
    for cancel_at in 0..5 {
        let mut port = Port::default();
        let mut scheduler = FrameScheduler::new();
        let (mut asked, mut evaluated) = (0, 0);
        let outcome = export_object_lottie(
            &owner,
            &mut scheduler,
            &mut port,
            request(&snapshot, &case),
            |frame| {
                evaluated += 1;
                Ok(witness(&snapshot, frame))
            },
            || {
                asked += 1;
                asked > cancel_at
            },
        );
        let receipt = outcome.receipt.clone().unwrap();
        assert_eq!(receipt.status, JobStatus::Cancelled, "{cancel_at}");
        assert_eq!(receipt.error.unwrap().code, "cancelled");
        assert_eq!(
            receipt.external_effect_disposition,
            ExternalEffectDisposition::None
        );
        assert_eq!(port.events, ["begin", "cleanup"]);
        assert_contained(&port, &outcome);
        // The first frame is evaluated at admission, before the first question.
        assert_eq!(evaluated, cancel_at.max(1));
        assert_eq!(scheduler.lease_counters().live(), 0);
    }
}

#[test]
fn producer_port_and_budget_failures_end_failed_with_staging_removed() {
    let case = case("two-layers-moving");
    let owner = owner(&case);
    let snapshot = owner.acquire_snapshot(0).unwrap();
    // A producer that fails mid-range.
    let mut port = Port::default();
    let mut scheduler = FrameScheduler::new();
    let outcome = export_object_lottie(
        &owner,
        &mut scheduler,
        &mut port,
        request(&snapshot, &case),
        |frame| match frame {
            2 => Err("producer failed".into()),
            _ => Ok(witness(&snapshot, frame)),
        },
        || false,
    );
    assert_eq!(
        outcome.receipt.clone().unwrap().error.unwrap().code,
        "frame_failed"
    );
    assert_contained(&port, &outcome);
    assert_eq!(scheduler.lease_counters().live(), 0);

    // A document larger than the budget never reaches the port's write.
    let mut small = request(&snapshot, &case);
    small.host.maximum_encoded_bytes = 64;
    let mut port = Port::default();
    let outcome = run(&owner, &mut port, small, &snapshot);
    let error = outcome.receipt.clone().unwrap().error.unwrap();
    assert_eq!(
        (error.code, error.message.as_str()),
        ("frame_failed", "LOTTIE encoded byte budget exceeded")
    );
    assert_eq!(port.events, ["begin", "cleanup"]);
    assert_contained(&port, &outcome);

    for (callback, code) in [("begin", "staging_failed"), ("write", "write_failed")] {
        let mut port = Port {
            fail: Some(callback),
            ..Port::default()
        };
        let outcome = run(&owner, &mut port, request(&snapshot, &case), &snapshot);
        let receipt = outcome.receipt.clone().unwrap();
        assert_eq!(receipt.status, JobStatus::Failed);
        assert_eq!(receipt.error.unwrap().code, code);
        assert_contained(&port, &outcome);
    }

    // A refused publish, or a manifest naming another target, cannot prove that nothing
    // was published: the effect is indeterminate and release is not clean.
    for foreign_manifest in [false, true] {
        let mut port = Port {
            fail: (!foreign_manifest).then_some("publish"),
            foreign_manifest,
            ..Port::default()
        };
        let outcome = run(&owner, &mut port, request(&snapshot, &case), &snapshot);
        let receipt = outcome.receipt.unwrap();
        assert_eq!(receipt.status, JobStatus::Failed);
        assert_eq!(receipt.error.unwrap().code, "publish_failed");
        assert_eq!(
            receipt.external_effect_disposition,
            ExternalEffectDisposition::Indeterminate
        );
        assert!(!outcome.release.cleanup_complete);
    }
}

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
    at_cap.end = cap + 2;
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
