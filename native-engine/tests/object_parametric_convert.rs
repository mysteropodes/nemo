//! #2372 "Rendre dynamique" (`object.parametric.convert`) through the real dispatch caller, history and revision
//! owner. Expected values are the cells of fixtures/object-parametric-edit/convert.txt: the baseline
//! `convertToDynamicEllipse` of origin/main tools.js (buildArcEllipsePath, applyParamShapeEllipse, paramShapeBoxOf,
//! stampParamShapeBox, run verbatim in a Node vm) applied to a shipped Paper.js `Path.Ellipse`, every number written
//! as hex f64 bits. The `turned-30` case is the same ellipse turned 30 degrees, so its `path.bounds` come from the
//! curve extrema and not from the anchors.
use super::support::*;
#[cfg_attr(not(feature = "evaluation"), allow(unused_imports))]
use super::vsupport::{bytes, document, objects, owner_of, state, target};
use crate::history::NativeObjectHistory;
use serde_json::{json, Value};

const CONVERT_ORACLE: &str = include_str!("fixtures/object-parametric-edit/convert.txt");

fn cases() -> Vec<Vec<&'static str>> {
    CONVERT_ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect::<Vec<&'static str>>())
        .filter(|cols| cols[0] == "case")
        .collect()
}

fn convert(stable_target: Value) -> Value {
    json!({"command": "object.parametric.convert", "stableTarget": stable_target})
}

/// A plain record `s-1` on `L1` (no vectorExt unless given) beside an unrelated plain vector on `L2`.
fn plain_owner(segments: &Segs, closed: bool, ext: Option<Value>) -> NativeObjectHistory {
    let shape = record("s-1", "L1", segments, closed, ext);
    let other = record("s-2", "L2", &straight_rect(), true, None);
    owner_of(&document(1, vec![shape, other], None))
}

fn t1() -> Value {
    target("L1", 0, "s-1")
}

fn assert_refused(owner: &mut NativeObjectHistory, id: &str, payload: Value, code: &str) {
    let before = bytes(owner);
    let response = send(owner, id, OP_PARAM, payload);
    assert_eq!(refusal(&response), code, "{id}: {response}");
    assert_eq!(bytes(owner), before, "{id}");
    assert_eq!(owner.content_revision(), 0, "{id}");
    assert_eq!(owner.history_depths(), (0, 0), "{id}");
}

#[test]
fn the_convert_oracle_is_pinned_to_the_baseline() {
    let meta = |key: &str| {
        CONVERT_ORACLE
            .lines()
            .map(|line| line.split('\t').collect::<Vec<&str>>())
            .find(|cols| cols[0] == "meta" && cols[1] == key)
            .map(|cols| cols[2].to_owned())
            .unwrap_or_else(|| panic!("convert meta {key}"))
    };
    assert_eq!(meta("baseline"), "382eb0d9a2348d28a3b734df19562e6882cf3ea4");
    assert_eq!(
        meta("sha256-paper"),
        "13526b252be3856db63b096ca282270454a3bb4567943e137875d9ced54ce9ba"
    );
    let labels: Vec<&str> = cases().iter().map(|cols| cols[1]).collect();
    assert_eq!(labels, ["axis", "turned-30"]);
    // Control: the turned case is only a bounds test if its box is NOT the anchors' own min/max, which is what a
    // straight-only bounds (or a box from the points alone) would stamp.
    let turned = &cases()[1];
    let points = segs(turned[2]);
    let fold = |pick: fn(f64, f64) -> f64, axis: usize| {
        points.iter().map(|s| s[axis]).fold(points[0][axis], pick)
    };
    let naive = [
        fold(f64::min, 0),
        fold(f64::min, 1),
        fold(f64::max, 0),
        fold(f64::max, 1),
    ];
    let stamped = frame(turned[4]).expect("turned box");
    assert!(
        (0..4).all(|slot| (naive[slot] - stamped[slot]).abs() > 1.0),
        "{naive:?} vs {stamped:?}"
    );
}

#[cfg(feature = "evaluation")]
#[test]
fn convert_rebuilds_what_the_baseline_convert_builds_as_one_undo_step() {
    for row in cases() {
        let (label, input, bounds, want_box, want_out) = (
            row[1],
            segs(row[2]),
            frame(row[3]),
            frame(row[4]),
            segs(row[6]),
        );
        assert_eq!(row[5], "true", "{label}: the baseline path is closed");
        assert_eq!(bounds, want_box, "{label}: the box is path.bounds");
        let mut owner = plain_owner(&input, true, None);
        let before = bytes(&owner);
        let other = objects(&state(&owner))[1].clone();
        let response = send(&mut owner, label, OP_PARAM, convert(t1()));
        assert!(applied(&response), "{label}: {response}");
        assert_eq!(owner.history_depths(), (1, 0), "{label}: one history entry");
        let after = state(&owner);
        let object = &objects(&after)[0];
        assert_eq!(object["target"], t1(), "{label}: same strokeId");
        assert_eq!(object["geometry"]["closed"], true, "{label}");
        // The box goes through the Paper bounds port only (+ - * / and sqrt): bit-exact.
        let got_box = stored_frame(object).expect("stamped box");
        let want = want_box.expect("oracle box");
        for slot in 0..4 {
            assert_eq!(
                got_box[slot].to_bits(),
                want[slot].to_bits(),
                "{label}: box slot {slot}"
            );
        }
        // The anchors went through cos/sin: the trigonometric bound of the parameter-edit oracle.
        within_bound(&stored_segments(object), &want_out)
            .unwrap_or_else(|why| panic!("{label}: {why}"));
        let shape = &object["vectorExt"]["paramShape"];
        assert_eq!(shape["kind"], "ellipse", "{label}");
        assert_eq!(shape["startAngle"].as_f64(), Some(0.0), "{label}");
        assert_eq!(shape["sweep"].as_f64(), Some(359.9), "{label}");
        assert_eq!(shape["innerRadius"].as_f64(), Some(0.0), "{label}");
        assert_eq!(objects(&after)[1], other, "{label}: no other record moves");
        let converted = bytes(&owner);
        assert_eq!(owner.undo(1), Ok(2), "{label}");
        assert_eq!(
            bytes(&owner),
            before,
            "{label}: undo restores the plain path"
        );
        assert_eq!(owner.redo(2), Ok(3), "{label}");
        assert_eq!(bytes(&owner), converted, "{label}");
    }
}

#[cfg(feature = "evaluation")]
#[test]
fn a_converted_ellipse_takes_the_arc_panel_edit_like_any_dynamic_ellipse() {
    let row = &cases()[0];
    let mut owner = plain_owner(&segs(row[2]), true, None);
    assert!(applied(&send(&mut owner, "c", OP_PARAM, convert(t1()))));
    let half = json!({"command": "object.parametric.set", "stableTarget": t1(),
        "paramShape": {"kind": "ellipse", "startAngle": 0, "sweep": 180, "innerRadius": 0.5}});
    let response = send(&mut owner, "s", OP_PARAM, half);
    assert!(applied(&response), "{response}");
    let after = state(&owner);
    let object = &objects(&after)[0];
    assert_eq!(
        stored_frame(object),
        frame(row[4]),
        "the stamped box is the frame of every later rebuild"
    );
    // ceil(180 / 4) = 45 steps: 46 outer and 46 inner anchors.
    assert_eq!(stored_segments(object).len(), 92);
    assert_eq!(owner.history_depths(), (2, 0));
    // Converting again is refused: the record already holds a shape.
    assert_refused_after(&mut owner, "again", convert(t1()));
}

#[cfg(feature = "evaluation")]
fn assert_refused_after(owner: &mut NativeObjectHistory, id: &str, payload: Value) {
    let (before, revision, depths) = (
        bytes(owner),
        owner.content_revision(),
        owner.history_depths(),
    );
    let response = send(owner, id, OP_PARAM, payload);
    assert_eq!(refusal(&response), "unavailable", "{id}: {response}");
    assert_eq!(
        (
            bytes(owner),
            owner.content_revision(),
            owner.history_depths()
        ),
        (before, revision, depths)
    );
}

#[test]
fn only_a_plain_closed_path_of_four_to_eight_anchors_converts() {
    let square = straight_rect();
    let mut three = square.clone();
    three.pop();
    let nine: Segs = (0..9)
        .map(|i| [i as f64 * 10.0, (i % 2) as f64 * 10.0, 0.0, 0.0, 0.0, 0.0])
        .collect();
    let rect_shape =
        json!({"paramShape": {"kind": "rect", "box": {"x1": 0, "y1": 0, "x2": 100, "y2": 60}}});
    let cases = [
        ("open", plain_owner(&square, false, None)),
        ("three", plain_owner(&three, true, None)),
        ("nine", plain_owner(&nine, true, None)),
        (
            "already-dynamic",
            plain_owner(&square, true, Some(rect_shape)),
        ),
    ];
    for (id, mut owner) in cases {
        assert_refused(&mut owner, id, convert(t1()), "unavailable");
    }
    let mut locked = {
        let shape = record("s-1", "L1", &square, true, None);
        let mut doc = document(1, vec![shape], None);
        doc["layers"][0]["locked"] = json!(true);
        owner_of(&doc)
    };
    assert_refused(&mut locked, "locked", convert(t1()), "unavailable");
}

#[test]
fn a_convert_carries_no_other_member() {
    let mut owner = plain_owner(&straight_rect(), true, None);
    let shape = json!({"kind": "ellipse", "startAngle": 0, "sweep": 359.9, "innerRadius": 0});
    let payloads = [
        (
            "with-shape",
            json!({"command": "object.parametric.convert", "stableTarget": t1(), "paramShape": shape}),
        ),
        (
            "with-delta",
            json!({"command": "object.parametric.convert", "stableTarget": t1(), "delta": [1, 1]}),
        ),
        ("no-target", json!({"command": "object.parametric.convert"})),
    ];
    for (id, payload) in payloads {
        assert_refused(&mut owner, id, payload, "invalid_request");
    }
}

#[cfg(not(feature = "evaluation"))]
#[test]
fn without_the_evaluation_layer_a_convert_is_unavailable() {
    let mut owner = plain_owner(&straight_rect(), true, None);
    assert_refused(&mut owner, "u", convert(t1()), "unavailable");
}
