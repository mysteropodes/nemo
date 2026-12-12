//! #2357 G43 job join, controls: the publish disposition across a cleanup retry, the frame cap in
//! isolation, a panicking cancellation probe and every outcome pinned as its v2 wire receipt.
//! Fixtures are the job test module's.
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
    // staging is gone, but the published file may exist, so the cleanup stays failed on the wire.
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
    assert_eq!(receipt.cleanup.status, CleanupStatus::Failed);
    assert_eq!(receipt.error.unwrap().code, "cleanup_failed");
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

/// Every outcome the job ends in, as the v2 wire carries it (`protocol::job_receipt`), pinned in
/// `fixtures/native-vector-export-lottie/receipts.json`, which the Node contract test and the MCP test
/// feed through the wire's receipt checks. `NEMO_WRITE_LOTTIE_RECEIPTS=1` rewrites the fixture.
#[test]
fn every_outcome_is_pinned_as_its_wire_receipt() {
    let case = case("two-layers-moving");
    let owner = owner(&case);
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let frames = {
        let full = request(&snapshot, &case);
        full.end - full.host.pins.frame + 1
    };
    let mut out = serde_json::Map::new();
    for label in [
        "running",
        "succeeded",
        "cancelled_mid_range",
        "cancelled_before_write",
        "cancel_callback_panicked",
        "frame_failed",
        "staging_failed",
        "write_failed",
        "over_budget",
        "over_budget_cleanup_failed",
        "publish_failed",
        "foreign_manifest",
        "publish_failed_cleanup_retried",
    ] {
        let mut request = request(&snapshot, &case);
        // On the wire the target is the begin payload's output handle.
        request.host.target = "output/lottie".into();
        let mut port = Port::default();
        // Asked once per frame and once before the write.
        let mut cancel_at = None;
        match label {
            "running" => request.through = request.host.pins.frame,
            "cancelled_mid_range" => cancel_at = Some(2),
            "cancelled_before_write" => cancel_at = Some(frames + 1),
            "cancel_callback_panicked" => cancel_at = Some(0),
            "staging_failed" => port.fail = Some("begin"),
            "write_failed" => port.fail = Some("write"),
            "over_budget" => request.host.maximum_encoded_bytes = 64,
            "over_budget_cleanup_failed" => {
                request.host.maximum_encoded_bytes = 64;
                port.failing_cleanups = usize::MAX;
            }
            "publish_failed" => port.fail = Some("publish"),
            "foreign_manifest" => port.foreign_manifest = true,
            "publish_failed_cleanup_retried" => {
                port.fail = Some("publish");
                port.failing_cleanups = 1;
            }
            _ => {}
        }
        let mut asked = 0;
        let outcome = export_object_lottie(
            &owner,
            &mut FrameScheduler::new(),
            &mut port,
            request,
            &mut Default::default(),
            |frame| match (label, frame) {
                ("frame_failed", 2) => Err("injected witness failure".to_owned()),
                _ => Ok(witness(&snapshot, frame)),
            },
            || {
                asked += 1;
                assert!(cancel_at != Some(0), "injected cancel panic");
                cancel_at == Some(asked)
            },
        );
        let mut receipt = crate::protocol::job_receipt(&outcome.receipt.unwrap());
        // The document id is process-unique; the pinned receipt names one fixed snapshot.
        assert_eq!(receipt["documentSnapshotId"], snapshot.snapshot_id());
        receipt["documentSnapshotId"] = json!("native-object:native-document-1:0");
        out.insert(label.into(), receipt);
    }
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/native-vector-export-lottie/receipts.json"
    );
    let written = serde_json::to_string_pretty(&Value::Object(out)).unwrap() + "\n";
    if std::env::var_os("NEMO_WRITE_LOTTIE_RECEIPTS").is_some() {
        std::fs::write(path, &written).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        written,
        "the pinned wire receipts"
    );
}

#[path = "native_vector_export_lottie_job_batches.rs"]
mod batches;
