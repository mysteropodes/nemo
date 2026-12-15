//! #2371: the Review view of a desktop preview is a strict, viewport-only view fact (`review`: the view and the current profile
//! id); the receipt echoes it only when asked for and it is part of the presentation identity, the export request has no such
//! field (baseline exports never filter by owner). The pixels are proved by the engine suite `object_viewport_review.rs`.
use super::*;

/// Pixels are checked by the engine suite; this one is about the request.
fn anything(_: &SurfacePresentation<'_>) {}

#[test]
fn the_review_request_is_strict_and_echoed_only_when_asked_for() {
    let f = Fixture::new();
    let long = "u".repeat(1025);
    for bad in [
        json!("mine"),
        json!(1),
        json!({}),
        json!({ "view": "everything" }),
        json!({ "view": "mine", "ownerId": "" }),
        json!({ "view": "mine", "ownerId": long }),
        json!({ "view": "mine", "ownerId": 7 }),
        json!({ "view": "mine", "extra": true }),
    ] {
        let mut raw = f.raw.clone();
        raw["review"] = bad;
        assert!(f.run(&raw.to_string()).is_err());
    }
    assert_eq!(f.creations.get(), 0, "a malformed request never reaches the GPU");
    let plain = f.run(&f.raw.to_string()).unwrap();
    assert!(plain.review.is_none());
    assert!(serde_json::to_value(&plain).unwrap().get("review").is_none());
    f.trace.borrow_mut().pixel_check = Some(anything);
    let mut raw = f.raw.clone();
    raw["review"] = json!({ "view": "mine", "ownerId": "u_ana" });
    let mine = f.run(&raw.to_string()).unwrap();
    assert_eq!(mine.status, "presented");
    assert_eq!(serde_json::to_value(&mine).unwrap()["review"], json!({ "view": "mine", "ownerId": "u_ana" }));
    // Part of the presentation identity: no cached plain frame is reused for it, and another view is another frame.
    assert_ne!(mine.work_id, plain.work_id);
    let mut other = f.raw.clone();
    other["review"] = json!({ "view": "revisions", "ownerId": "u_ana" });
    other["requestId"] = json!("desktop-preview-review-other");
    assert_ne!(f.run(&other.to_string()).unwrap().work_id, mine.work_id);
    let mut off = f.raw.clone();
    off["requestId"] = json!("desktop-preview-review-off");
    assert!(f.run(&off.to_string()).unwrap().review.is_none());
}

#[test]
fn the_review_composes_with_the_other_view_aids_and_leaves_exports_untouched() {
    let f = Fixture::new();
    f.trace.borrow_mut().pixel_check = Some(anything);
    let mut raw = f.raw.clone();
    raw["review"] = json!({ "view": "all", "ownerId": "u_ana" });
    raw["hideShadowGuides"] = json!(true);
    raw["soloLayers"] = json!(["L0"]);
    let all = f.run(&raw.to_string()).unwrap();
    assert!(all.review.is_some() && all.hide_shadow_guides);
    let mut only = f.raw.clone();
    only["review"] = json!({ "view": "all", "ownerId": "u_ana" });
    only["requestId"] = json!("desktop-preview-review-only");
    assert_ne!(all.work_id, f.run(&only.to_string()).unwrap().work_id);
    // A view fact of the preview request only: the export request type has no such field.
    assert!(!include_str!("native_object_desktop_export.rs").contains("ViewportReviewRequest"));
}
