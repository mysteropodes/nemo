//! Atomic original timeout transactions, stale effects and retained history. ALL UNRUN.
use crate::commands::ObjectFillOwner;
use crate::object_codec::encode_storage_project;
use crate::object_expression_runtime::motion_frame::tests::commit_tests::{
    calls, diagnostic, prepare, target,
};
use crate::object_expression_runtime::motion_frame::tests::{
    add_effector, fixture, ordinary_editable_source, owner, pins, x_values,
};
use crate::object_expression_runtime::{
    finalize_object_motion_frame_effects_for_owner,
    prepare_object_motion_fallback_frame_for_control, ObjectMotionFrameControl,
};
use serde_json::{json, Value};

#[test]
fn outer_and_nested_timeout_disables_are_one_atomic_undo_and_require_a_fresh_owner_read() {
    let mut doc = fixture("while(true){}");
    add_effector(
        &mut doc,
        "E",
        "L0",
        json!([
        {"property":"effOffOpacity","expression":{"enabled":true,"code":"layer('C').opacity"}}]),
    );
    add_effector(
        &mut doc,
        "C",
        "missing",
        json!([
        {"property":"opacity","static":[20],"expression":{"enabled":true,"code":"while(true){}"}}]),
    );
    let mut o = owner(doc);
    let original = o.acquire_snapshot(0).unwrap();
    let before = encode_storage_project(original.document()).unwrap();
    let mut control = ObjectMotionFrameControl::default();
    assert!(prepare(&o, &original, 2, &mut control).is_err());
    assert!(control.requires_revision());
    let retired = calls();
    assert_eq!((o.content_revision(), o.history_depths()), (0, (0, 0)));
    let committed = finalize_object_motion_frame_effects_for_owner(
        &mut o,
        &pins(&original, 2),
        &[2],
        &mut control,
    )
    .unwrap();
    assert_eq!(
        (committed.before_revision(), committed.content_revision()),
        (0, 1),
    );
    assert!(committed.changed() && !committed.frame_ready());
    assert_eq!(
        calls(),
        retired,
        "the atomic finalizer never executes a guest"
    );
    assert!(!control.has_pending());
    assert_eq!(o.history_depths(), (1, 0));
    let current = o.acquire_snapshot(1).unwrap();
    let disabled = encode_storage_project(current.document()).unwrap();
    let stored: Value = serde_json::from_slice(&disabled).unwrap();
    assert_eq!(
        stored["propertyHolders"][0]["properties"][0]["expression"]["enabled"],
        false,
    );
    assert_eq!(
        stored["propertyHolders"][2]["properties"][0]["expression"]["enabled"],
        false,
    );
    assert_eq!(
        stored["propertyHolders"][1]["properties"][0]["expression"]["enabled"],
        true,
    );
    assert_eq!(
        current.project().unwrap().project(),
        original.project().unwrap().project(),
    );
    assert!(
        prepare(&o, &original, 2, &mut control).is_err(),
        "old pins stay stale after the commit",
    );
    assert!(
        prepare_object_motion_fallback_frame_for_control(
            &o,
            &current,
            &pins(&current, 2),
            &control
        )
        .is_err(),
        "R1 numeric values cannot become a current-source cached fallback",
    );
    assert_eq!(
        diagnostic(&control, &current, "E", "effOffOpacity", 2.),
        None
    );
    assert_eq!(
        x_values(&prepare(&o, &current, 2, &mut control).unwrap()),
        [20., 20., 30.],
    );
    assert!(
        calls() > retired,
        "the actual R2 read evaluates its still-enabled outer expression"
    );
    let fresh_calls = calls();
    assert_eq!(
        diagnostic(&control, &current, "C", "opacity", 2.),
        Some(json!({"kind":"timeout"})),
    );
    assert_eq!(diagnostic(&control, &original, "C", "opacity", 2.), None);
    let retry = finalize_object_motion_frame_effects_for_owner(
        &mut o,
        &pins(&current, 2),
        &[2],
        &mut control,
    )
    .unwrap();
    assert!(!retry.changed());
    assert_eq!(
        calls(),
        fresh_calls,
        "sealing the fresh R2 read does not rerun its guest"
    );
    assert_eq!(o.history_depths(), (1, 0));
    o.undo(1).unwrap();
    let undone = o.acquire_snapshot(o.content_revision()).unwrap();
    assert_eq!(encode_storage_project(undone.document()).unwrap(), before);
    assert_eq!(diagnostic(&control, &undone, "C", "opacity", 2.), None);
    o.redo(o.content_revision()).unwrap();
    assert_eq!(
        encode_storage_project(o.acquire_snapshot(o.content_revision()).unwrap().document())
            .unwrap(),
        disabled,
    );
}

#[test]
fn actual_source_edit_refuses_old_effect_commit_and_keeps_its_complete_receipts() {
    let mut o = owner(ordinary_editable_source(fixture("while(true){}")));
    let old = o.acquire_snapshot(0).unwrap();
    let mut control = ObjectMotionFrameControl::default();
    assert!(prepare(&o, &old, 2, &mut control).is_err());
    let retired = calls();
    let fill = o
        .prepare_fill_json(
            &serde_json::to_vec(&json!({"command":"object.fill.set",
        "stableTarget":{"contextId":"scene-root","frameScope":{"kind":"authored","frame":0},
            "layerUid":"Edit","strokeId":"editable"},
        "fill":{"kind":"solid","r":0.25,"g":0.5,"b":0.75,"a":1}}))
            .unwrap(),
        )
        .unwrap();
    o.commit_fill(fill).unwrap();
    let current = o.acquire_snapshot(1).unwrap();
    let before = encode_storage_project(current.document()).unwrap();
    assert!(finalize_object_motion_frame_effects_for_owner(
        &mut o,
        &pins(&current, 2),
        &[2],
        &mut control,
    )
    .is_err());
    assert!(prepare(&o, &current, 2, &mut control).is_err());
    assert!(control.requires_revision() && control.has_pending());
    assert_eq!(control.pending_frames(), [2]);
    assert_eq!(
        calls(),
        retired,
        "stale pending effects are retained, never evaluated again"
    );
    assert_eq!(control.diagnostic_records(), json!([]));
    assert_eq!(encode_storage_project(current.document()).unwrap(), before);
    assert_eq!((o.content_revision(), o.history_depths()), (1, (1, 0)));
}

#[test]
fn failed_retirement_keeps_dependency_timeout_commit_but_never_fabricates_a_frame() {
    let mut doc = fixture("[frame,0]");
    add_effector(
        &mut doc,
        "E",
        "L0",
        json!([
        {"property":"effOffPosition","expression":{"enabled":true,
            "code":"layer('C').opacity; (async()=>{await 0;})(); return [1,2];"}}]),
    );
    add_effector(
        &mut doc,
        "C",
        "missing",
        json!([
        {"property":"opacity","static":[20],"expression":{"enabled":true,"code":"while(true){}"}}]),
    );
    let mut o = owner(doc);
    let s = o.acquire_snapshot(0).unwrap();
    let mut control = ObjectMotionFrameControl::default();
    assert!(prepare(&o, &s, 2, &mut control).is_err());
    let retired = calls();
    assert!(
        prepare_object_motion_fallback_frame_for_control(&o, &s, &pins(&s, 2), &control).is_err(),
    );
    let committed =
        finalize_object_motion_frame_effects_for_owner(&mut o, &pins(&s, 2), &[2], &mut control)
            .unwrap();
    assert!(committed.changed());
    assert!(
        !committed.frame_ready(),
        "no E1 fallback exists for refused retirement",
    );
    let current = o.acquire_snapshot(1).unwrap();
    assert_eq!(
        calls(),
        retired,
        "retiring old values never executes a guest"
    );
    assert!(!control.has_pending());
    assert!(prepare(&o, &current, 2, &mut control).is_err());
    assert!(
        calls() > retired,
        "a new real read may retry the still-enabled expression"
    );
    assert!(
        control.has_pending(),
        "its new refusal is retained at the actual R2 source"
    );
    assert_eq!(
        diagnostic(&control, &current, "C", "opacity", 2.),
        Some(json!({"kind":"timeout"})),
    );
    assert_eq!(o.history_depths(), (1, 0));
}

#[test]
fn atomic_seal_cannot_publish_a_partial_disable_or_a_foreign_candidate() {
    let mut o = owner(fixture("while(true){}"));
    let s = o.acquire_snapshot(0).unwrap();
    let before = encode_storage_project(s.document()).unwrap();
    let good = (target("L0"), "dupOffsetPos".to_owned());
    assert!(ObjectFillOwner::prepare_expression_disables(
        s.clone(),
        &[good.clone(), (target("missing"), "opacity".into())],
    )
    .is_err());
    assert_eq!(encode_storage_project(s.document()).unwrap(), before);
    let (candidate, _) = ObjectFillOwner::prepare_expression_disables(s.clone(), &[good]).unwrap();
    let mut foreign = owner(fixture("while(true){}"));
    assert!(foreign.commit_property_edit(candidate.clone()).is_err());
    o.commit_property_edit(candidate).unwrap();
    assert_eq!(
        (o.history_depths(), foreign.history_depths()),
        ((1, 0), (0, 0))
    );
    let current = o.acquire_snapshot(1).unwrap();
    assert!(ObjectFillOwner::prepare_expression_disables(
        current,
        &[(target("L0"), "dupOffsetPos".into())],
    )
    .is_err());
    assert_eq!(o.history_depths(), (1, 0));
}

#[path = "object_expression_motion_commit_revision.rs"]
mod revision_tests;

#[test]
fn a_frame_evaluated_ahead_is_admitted_once_by_its_own_source_and_frame_only() {
    let o = owner(fixture("[frame,0]"));
    let s = o.acquire_snapshot(0).unwrap();
    let mut here = ObjectMotionFrameControl::default();
    let expected = x_values(&prepare(&o, &s, 2, &mut here).unwrap());

    let mut control = ObjectMotionFrameControl::default();
    let ahead = control.evaluate_ahead(&o, &s, &pins(&s, 2)).unwrap();
    assert_eq!(x_values(ahead.ahead_packet().unwrap()), expected);
    assert!(!ahead.has_pending() && !control.has_pending());
    control.adopt_ahead(ahead);
    let entered = calls();
    let packet = prepare(&o, &s, 2, &mut control).unwrap();
    assert_eq!(calls(), entered, "the presenting turn runs no expression");
    assert!(!control.retire_ahead(), "the admitted evaluation is spent");
    assert_eq!(x_values(&packet), expected);
    assert_eq!(control.pending_frames(), here.pending_frames());
    assert_eq!(control.requires_revision(), here.requires_revision());
    // A frame the control already holds is only replayed there, so no guest runs for it again.
    assert!(control.evaluate_ahead(&o, &s, &pins(&s, 2)).is_none());
    assert_eq!(calls(), entered);

    let mut fresh = ObjectMotionFrameControl::default();
    fresh.adopt_ahead(fresh.evaluate_ahead(&o, &s, &pins(&s, 3)).unwrap());
    let packet = prepare(&o, &s, 2, &mut fresh).unwrap();
    assert!(fresh.retire_ahead(), "another frame's evaluation is unused");
    assert_eq!(x_values(&packet), expected);
    assert_eq!(fresh.pending_frames(), here.pending_frames());
}

#[test]
fn a_frame_refused_ahead_runs_its_expressions_once_and_keeps_every_effect_of_the_refusal() {
    // A pending job cannot finish inside the evaluation; a loop is retired by its deadline, which disables the expression and
    // leaves a frame that only the owner's turn refuses.
    for (code, refused_ahead) in [("(async()=>{await 0;})(); return [1,2];", true), ("while(true){}", false)] {
        let (here, there) = (owner(fixture(code)), owner(fixture(code)));
        let (s, t) = (here.acquire_snapshot(0).unwrap(), there.acquire_snapshot(0).unwrap());
        let mut own = ObjectMotionFrameControl::default();
        let start = calls();
        let refusal = prepare(&here, &s, 2, &mut own).unwrap_err();
        let once = calls() - start;
        assert!(once > 0, "{code}");

        let mut control = ObjectMotionFrameControl::default();
        let start = calls();
        let ahead = control.evaluate_ahead(&there, &t, &pins(&t, 2)).unwrap();
        assert_eq!(ahead.ahead_packet().is_none(), refused_ahead, "{code}");
        control.adopt_ahead(ahead);
        let adopted = prepare(&there, &t, 2, &mut control).unwrap_err();
        assert_eq!(calls() - start, once, "{code}: no second run");
        assert!(!control.retire_ahead());
        let head = |text: &str| text.split("; owner=").next().unwrap().to_owned();
        assert_eq!(head(&adopted), head(&refusal), "{code}");
        assert_eq!(control.pending_frames(), own.pending_frames());
        assert_eq!(control.requires_revision(), own.requires_revision());
    }
}

const HELD_EDIT: &str = "command.document.object.property.edit";
fn moved(x: i64) -> Value {
    json!({"command":"object.property.edit","target":{"contextId":"scene-root","layerUid":"E"},"property":"position",
        "action":{"kind":"setValue","frame":0,"values":[x, 0]}})
}
/// The picture of `x` held over the current revision, as the drag's turn prepares it; `control` is the committed owner's.
fn held_values(o: &crate::history::NativeObjectHistory, control: &mut ObjectMotionFrameControl, x: i64) -> Vec<f64> {
    let over = o.acquire_snapshot(o.content_revision()).unwrap();
    let mut held = o.held_edit(HELD_EDIT, moved(x)).unwrap();
    let scope = crate::object_document::FrameScopeKind::Authored;
    let ahead = control.evaluate_held(&over, &mut held, "scene-root", scope, 2).unwrap();
    let shown = held.acquire_snapshot(held.content_revision()).unwrap();
    let mut own = ObjectMotionFrameControl::default();
    own.adopt_ahead(ahead);
    let entered = calls();
    let packet = prepare(&held, &shown, 2, &mut own).unwrap();
    // A second read of the same picture, a locked camera for one, only replays it.
    assert_eq!(x_values(&prepare(&held, &shown, 2, &mut own).unwrap()), x_values(&packet));
    assert_eq!(calls(), entered, "the presenting turn runs no expression");
    assert!(!own.has_pending(), "a held picture leaves nothing to finalize");
    x_values(&packet)
}
/// The picture the release of `x` ends on, its effects finalized as the host finalizes them.
fn released_values(o: &mut crate::history::NativeObjectHistory, x: i64) -> Vec<f64> {
    let request = serde_json::from_value(json!({"apiVersion":2,"requestId":format!("release-{x}"),"instanceId":o.instance_id(),
        "documentId":o.document_id(),"expectedRevision":o.content_revision(),"operation":HELD_EDIT,"payload":moved(x)})).unwrap();
    assert!(o.try_dispatch_object_command(&request).unwrap().unwrap().is_ok());
    let mut control = ObjectMotionFrameControl::default();
    for _ in 0..3 {
        let s = o.acquire_snapshot(o.content_revision()).unwrap();
        if let Ok(packet) = prepare(o, &s, 2, &mut control) {
            return x_values(&packet);
        }
        finalize_object_motion_frame_effects_for_owner(o, &pins(&s, 2), &[2], &mut control).unwrap();
    }
    panic!("the released frame never settles");
}

#[test]
fn a_held_picture_shows_a_failing_expression_as_the_release_will_and_a_loop_spends_its_limit_once() {
    for (code, stops) in [("throw new Error('x')", false), ("while(true){}", true), ("[frame*2,0]", false)] {
        let mut doc = fixture(code);
        doc["propertyHolders"][0]["properties"][0]["static"] = json!([3, 0]);
        add_effector(&mut doc, "E", "L0", json!([{"property":"position","static":[0,0]}]));
        let mut o = owner(doc);
        let over = o.acquire_snapshot(0).unwrap();
        let before = encode_storage_project(over.document()).unwrap();
        // The committed frame of a failing expression, settled as before any drag.
        let mut control = ObjectMotionFrameControl::default();
        let committed = prepare(&o, &over, 2, &mut control);
        assert_eq!(committed.is_ok(), code.starts_with('['), "{code}: {:?}", committed.err());
        let pending = control.pending_frames();

        let first = held_values(&o, &mut control, 10);
        let start = calls();
        let mut last = Vec::new();
        for x in 11..21 {
            last = held_values(&o, &mut control, x);
        }
        assert_eq!(calls() == start, stops, "{code}: only the expression that ran out of time is not run again");
        assert_eq!(control.pending_frames(), pending, "{code}: the committed effects wait as they did");
        assert_eq!((o.content_revision(), o.history_depths()), (0, (0, 0)));
        assert_eq!(encode_storage_project(o.acquire_snapshot(0).unwrap().document()).unwrap(), before);
        assert_eq!(first.len(), last.len());
        assert_eq!(released_values(&mut o, 20), last, "{code}: the release changes nothing on screen");
        // The timeouts belong to the revision they were met on.
        let start = calls();
        held_values(&o, &mut control, 30);
        assert_eq!(calls() == start, stops, "{code}: a disabled expression of the new revision does not run");
    }
}
