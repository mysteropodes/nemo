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
