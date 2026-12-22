//! L02-I eraser transactions: the target is replaced IN PLACE by the islands of the bite (the first keeps the
//! stroke id, later ones get fresh ids), the outline of a stroked target is redrawn around every island, a bite
//! that leaves nothing deletes the target and its group membership, and a footprint that misses changes nothing.
use super::object_boolean_ops_tests::{
    apply, bytes, cycle, cycle_of, document, frame_records, group_of, ids_of, legacy, near,
    owner_of, plan_order, rect, ring_points, send, shoelace, square, state, vector, VectorSpec,
    BLUE, RED,
};
use super::*;
use serde_json::{json, Value};

fn erase(layer: &str, frame: u32, id: &str, footprint: &[(f64, f64)]) -> Value {
    super::object_boolean_ops_tests::erase_payload(layer, frame, id, footprint)
}
fn green() -> [f64; 4] {
    [0.0, 0.6, 0.0, 1.0]
}

fn three(version: u32) -> Value {
    document(
        version,
        vec![
            legacy("L0", "low", 0, &square(300.0, 0.0, 10.0), BLUE),
            legacy("L0", "t", 0, &square(0.0, 0.0, 100.0), RED),
            legacy("L0", "high", 0, &square(400.0, 0.0, 10.0), BLUE),
        ],
        None,
        None,
    )
}

#[test]
fn a_bar_through_the_target_leaves_two_islands_in_its_place() {
    for version in [1, 2] {
        let mut owner = owner_of(&three(version));
        let bar = rect(40.0, -10.0, 20.0, 120.0);
        assert_eq!(
            apply(&mut owner, "erase", &erase("L0", 0, "t", &bar)),
            Ok(true)
        );
        let after = state(&owner);
        let records = frame_records(&after, "L0", 0);
        // the islands sit where the target sat, between `low` and `high`
        assert_eq!(ids_of(&records), ["low", "t", "native-stroke:1:0", "high"]);
        assert_eq!(
            cycle(&ring_points(&records[1])),
            cycle_of(&rect(0.0, 0.0, 40.0, 100.0))
        );
        assert_eq!(
            cycle(&ring_points(&records[2])),
            cycle_of(&rect(60.0, 0.0, 40.0, 100.0))
        );
        assert!(records[1..3]
            .iter()
            .all(|r| r["fill"] == json!({"kind":"solid","r":1.0,"g":0.0,"b":0.0,"a":1.0})));
        if version == 2 {
            assert_eq!(
                plan_order(&after, "L0", 0),
                ["low", "t", "native-stroke:1:0", "high"]
            );
        }
        assert_eq!(owner.history_depths(), (1, 0));
    }
}

#[test]
fn a_bite_through_the_middle_keeps_the_hole_as_a_slit_and_the_identity() {
    let mut owner = owner_of(&three(2));
    let bite = square(40.0, 40.0, 20.0);
    apply(&mut owner, "erase", &erase("L0", 0, "t", &bite)).unwrap();
    let records = frame_records(&state(&owner), "L0", 0);
    assert_eq!(ids_of(&records), ["low", "t", "high"]);
    let ring = ring_points(&records[1]);
    assert_eq!(ring.len(), 10);
    assert!(near(shoelace(&ring), 9_600.0));
}

#[test]
fn a_bite_that_covers_the_target_deletes_it_and_leaves_its_group() {
    let doc = document(
        2,
        vec![
            legacy("L0", "t", 0, &square(10.0, 10.0, 30.0), RED),
            legacy("L0", "u", 0, &square(200.0, 0.0, 10.0), BLUE),
            legacy("L0", "v", 0, &square(300.0, 0.0, 10.0), BLUE),
        ],
        Some(group_of("g", "unite", &["t", "u"])),
        None,
    );
    let mut owner = owner_of(&doc);
    let original = bytes(&owner);
    apply(
        &mut owner,
        "erase",
        &erase("L0", 0, "t", &rect(0.0, 0.0, 100.0, 100.0)),
    )
    .unwrap();
    let after = state(&owner);
    assert_eq!(ids_of(&frame_records(&after, "L0", 0)), ["u", "v"]);
    assert_eq!(plan_order(&after, "L0", 0), ["u", "v"]);
    // the group fell below two members: dissolved in the same edit, table still present
    assert_eq!(after["layers"][0]["groups"]["entries"], json!([]));
    assert_eq!(after["layers"][0]["groups"]["members"], json!([]));
    assert_eq!(owner.history_depths(), (1, 0));
    let head = owner.content_revision();
    owner.undo(head).unwrap();
    assert_eq!(bytes(&owner), original);
}

#[test]
fn a_footprint_that_misses_changes_nothing() {
    let mut owner = owner_of(&three(2));
    let before = (
        bytes(&owner),
        owner.history_depths(),
        owner.content_revision(),
    );
    let far = square(500.0, 500.0, 20.0);
    assert_eq!(
        apply(&mut owner, "erase", &erase("L0", 0, "t", &far)),
        Ok(false)
    );
    assert_eq!(
        (
            bytes(&owner),
            owner.history_depths(),
            owner.content_revision()
        ),
        before
    );
    let response = send(&mut owner, "miss", "erase", &erase("L0", 0, "t", &far));
    assert_eq!(response["ok"], true);
    assert_eq!(
        response["result"],
        json!({"applied":false,"historyEntriesAdded":0})
    );
    assert_eq!(owner.content_revision(), before.2);
}

#[test]
fn a_target_in_a_group_keeps_its_membership_through_the_bite() {
    let doc = document(
        1,
        vec![
            legacy("L0", "t", 0, &square(0.0, 0.0, 100.0), RED),
            legacy("L0", "u", 0, &square(200.0, 0.0, 10.0), BLUE),
        ],
        Some(group_of("g", "unite", &["t", "u"])),
        None,
    );
    let mut owner = owner_of(&doc);
    let table = state(&owner)["layers"][0]["groups"].clone();
    apply(
        &mut owner,
        "erase",
        &erase("L0", 0, "t", &rect(40.0, -10.0, 20.0, 120.0)),
    )
    .unwrap();
    // the first island kept the id `t`, so the table needs no edit
    assert_eq!(state(&owner)["layers"][0]["groups"], table);
    assert_eq!(
        ids_of(&frame_records(&state(&owner), "L0", 0)),
        ["t", "native-stroke:1:0", "u"]
    );
}

#[test]
fn a_stroked_vector_target_gets_its_outline_back_on_every_island() {
    let styled = VectorSpec {
        stroke: Some(green()),
        width: 3.0,
        opacity: 0.5,
        box_angle: Some(7.0),
        ..VectorSpec::default()
    };
    let doc = document(
        1,
        vec![vector("L0", "t", 0, &square(0.0, 0.0, 100.0), &styled)],
        None,
        None,
    );
    let mut owner = owner_of(&doc);
    apply(
        &mut owner,
        "erase",
        &erase("L0", 0, "t", &rect(40.0, -10.0, 20.0, 120.0)),
    )
    .unwrap();
    let records = frame_records(&state(&owner), "L0", 0);
    assert_eq!(ids_of(&records), ["t", "native-stroke:1:0"]);
    for record in &records {
        assert_eq!(record["family"], "editable-vector-path");
        assert_eq!(
            record["fill"],
            json!({"kind":"solid","r":0.9,"g":0.1,"b":0.1,"a":1.0})
        );
        assert_eq!(
            record["vector"]["stroke"],
            json!({"kind":"solid","r":0.0,"g":0.6,"b":0.0,"a":1.0})
        );
        assert_eq!(record["vector"]["hasRealStroke"], true);
        assert_eq!(record["vector"]["strokeWidth"], 3.0);
        assert_eq!(record["vector"]["strokeCap"], "round");
        assert_eq!(record["vector"]["strokeJoin"], "round");
        assert_eq!(record["vector"]["opacity"], 0.5);
        assert_eq!(record["vectorExt"], json!({"boxAngle":7.0}));
    }
}

#[test]
fn a_closed_stroke_only_vector_borrows_its_stroke_as_the_fill() {
    let ring = VectorSpec {
        fill: None,
        stroke: Some(green()),
        width: 2.0,
        ..VectorSpec::default()
    };
    let doc = document(
        1,
        vec![vector("L0", "t", 0, &square(0.0, 0.0, 100.0), &ring)],
        None,
        None,
    );
    let mut owner = owner_of(&doc);
    apply(
        &mut owner,
        "erase",
        &erase("L0", 0, "t", &rect(40.0, -10.0, 20.0, 120.0)),
    )
    .unwrap();
    let records = frame_records(&state(&owner), "L0", 0);
    assert_eq!(records.len(), 2);
    for record in &records {
        assert_eq!(
            record["fill"],
            json!({"kind":"solid","r":0.0,"g":0.6,"b":0.0,"a":1.0})
        );
        assert_eq!(record["vector"]["stroke"], record["fill"]);
        assert_eq!(record["vector"]["strokeWidth"], 2.0);
    }
}

#[test]
fn a_target_with_nothing_to_erase_is_left_alone() {
    let blank = VectorSpec {
        fill: None,
        stroke: None,
        ..VectorSpec::default()
    };
    let doc = document(
        1,
        vec![vector("L0", "t", 0, &square(0.0, 0.0, 100.0), &blank)],
        None,
        None,
    );
    let mut owner = owner_of(&doc);
    assert_eq!(
        apply(
            &mut owner,
            "erase",
            &erase("L0", 0, "t", &square(10.0, 10.0, 20.0))
        ),
        Ok(false)
    );
    assert_eq!(owner.history_depths(), (0, 0));
}

#[test]
fn refusals_are_typed_and_leave_state_and_history_alone() {
    let doc = document(
        1,
        vec![legacy("L0", "t", 0, &square(0.0, 0.0, 100.0), RED)],
        None,
        None,
    );
    let mut owner = owner_of(&doc);
    let frozen = (
        bytes(&owner),
        owner.history_depths(),
        owner.content_revision(),
    );
    let bite = square(40.0, 40.0, 20.0);
    // an unknown stroke is absent; the footprint must be a ring (open and curved targets are bitten since B-eraser-tool)
    assert_eq!(
        apply(&mut owner, "erase", &erase("L0", 0, "nope", &bite)),
        Err(DispatchErrorCode::NotFound)
    );
    assert_eq!(
        apply(&mut owner, "erase", &erase("L9", 0, "t", &bite)),
        Err(DispatchErrorCode::NotFound)
    );
    assert_eq!(
        apply(
            &mut owner,
            "erase",
            &erase("L0", 0, "t", &[(0.0, 0.0), (1.0, 1.0)])
        ),
        Err(DispatchErrorCode::InvalidRequest)
    );
    assert_eq!(
        apply(&mut owner, "erase", &erase("L0", 9, "t", &bite)),
        Err(DispatchErrorCode::InvalidRequest)
    );
    // a degenerate footprint (collapses under the retained geometry's own 1e-3 cleaning)
    let tiny = [(0.0, 0.0), (0.0004, 0.0), (0.0, 0.0004)];
    assert_eq!(
        apply(&mut owner, "erase", &erase("L0", 0, "t", &tiny)),
        Err(DispatchErrorCode::InvalidRequest)
    );
    assert_eq!(
        (
            bytes(&owner),
            owner.history_depths(),
            owner.content_revision()
        ),
        frozen
    );
}

/// `capsule` of src/js/adapters/native-object-eraser-tool.js: the stadium swept from `a` to `b`.
fn eraser_capsule(a: Option<(f64, f64)>, b: (f64, f64), radius: f64) -> Vec<(f64, f64)> {
    let r = radius.max(0.1);
    let k = 2 * (std::f64::consts::PI / (4.0 * (1.0 - 0.25 / r.max(0.3)).max(0.0).acos()))
        .ceil()
        .clamp(2.0, 20.0) as usize;
    let round = |n: f64| (n * 1000.0).round() / 1000.0;
    let pi = std::f64::consts::PI;
    let mut out = Vec::new();
    match a.filter(|a| (b.0 - a.0).hypot(b.1 - a.1) >= 0.5) {
        None => {
            for i in 0..2 * k {
                let t = pi * i as f64 / k as f64;
                out.push((round(b.0 + r * t.cos()), round(b.1 + r * t.sin())));
            }
        }
        Some(a) => {
            let angle = (b.1 - a.1).atan2(b.0 - a.0);
            for i in 0..=k {
                let t = angle - pi / 2.0 + pi * i as f64 / k as f64;
                out.push((round(b.0 + r * t.cos()), round(b.1 + r * t.sin())));
            }
            for i in 0..=k {
                let t = angle + pi / 2.0 + pi * i as f64 / k as f64;
                out.push((round(a.0 + r * t.cos()), round(a.1 + r * t.sin())));
            }
        }
    }
    out
}

fn ring_box(points: &[[f64; 2]]) -> [f64; 4] {
    points.iter().fold(
        [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
        |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])],
    )
}

/// Parity (Mac 2026-12-09): a shape-tool rectangle (400x300, green, paramShape rect) cut by one vertical
/// eraser sweep (size 30, ~10 px samples) through its middle splits in two with straight corners, as the
/// baseline `eraseAtPoint` did.
#[test]
fn a_vertical_sweep_cuts_a_shape_tool_rectangle_in_two_with_straight_corners() {
    let spec = VectorSpec {
        fill: Some(green()),
        stroke: None,
        ..VectorSpec::default()
    };
    let mut record = vector("L0", "r", 0, &rect(100.0, 100.0, 400.0, 300.0), &spec);
    record["vectorExt"] = json!({"paramShape":{"kind":"rect","tl":0,"tr":0,"br":0,"bl":0,
        "box":{"x1":100,"y1":100,"x2":500,"y2":400}}});
    let mut owner = owner_of(&document(2, vec![record], None, None));
    let mut from: Option<(f64, f64)> = None;
    let mut y = 85.0;
    while y <= 415.0 {
        let p = (300.0, y);
        let footprint = eraser_capsule(from, p, 15.0);
        // every record the sweep reaches (the adapter bites each distinct hit along the sweep)
        for id in ids_of(&frame_records(&state(&owner), "L0", 0)) {
            apply(&mut owner, "erase", &erase("L0", 0, &id, &footprint)).unwrap();
        }
        from = Some(p);
        y += 10.0;
    }
    let records = frame_records(&state(&owner), "L0", 0);
    assert_eq!(records.len(), 2, "two islands: {records:#?}");
    let mut boxes: Vec<[f64; 4]> = records.iter().map(|r| ring_box(&ring_points(r))).collect();
    boxes.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap());
    let want = [[100.0, 100.0, 285.0, 400.0], [315.0, 100.0, 500.0, 400.0]];
    for (got, want) in boxes.iter().zip(want) {
        for i in 0..4 {
            assert!((got[i] - want[i]).abs() <= 2.5, "box {got:?} vs {want:?}");
        }
    }
    // the four outer corners of the rectangle survive as anchors
    let all: Vec<[f64; 2]> = records.iter().flat_map(ring_points).collect();
    for c in [[100.0, 100.0], [500.0, 100.0], [500.0, 400.0], [100.0, 400.0]] {
        assert!(
            all.iter().any(|p| (p[0] - c[0]).hypot(p[1] - c[1]) <= 2.5),
            "corner {c:?} lost: {all:?}"
        );
    }
    let area: f64 = records.iter().map(|r| shoelace(&ring_points(r)).abs()).sum();
    let want_area = 400.0 * 300.0 - 30.0 * 300.0;
    assert!(
        (area - want_area).abs() <= 0.02 * want_area,
        "area {area} vs {want_area}"
    );
}

/// A closed smooth record through `n` points on a (wobbly) ellipse: Catmull-Rom style relative handles.
fn smooth_blob(id: &str, cx: f64, cy: f64, rx: f64, ry: f64, n: usize, wobble: f64) -> Value {
    let tau = std::f64::consts::TAU;
    let at = |i: usize| {
        let t = tau * (i % n) as f64 / n as f64;
        let k = 1.0 + wobble * (7.0 * t).sin();
        (cx + rx * k * t.cos(), cy + ry * k * t.sin())
    };
    let pts: Vec<(f64, f64)> = (0..n).map(at).collect();
    let spec = VectorSpec {
        fill: Some(green()),
        stroke: None,
        ..VectorSpec::default()
    };
    let mut record = vector("L0", id, 0, &pts, &spec);
    let c = if n == 4 { 0.5522847498 } else { 1.0 / 3.0 };
    for i in 0..n {
        let (p, q) = (at(i + n - 1), at(i + 1));
        let (dx, dy) = ((q.0 - p.0) / 2.0 * c, (q.1 - p.1) / 2.0 * c);
        record["geometry"]["segments"][i]["handleIn"] = json!({"x": -dx, "y": -dy});
        record["geometry"]["segments"][i]["handleOut"] = json!({"x": dx, "y": dy});
    }
    record
}

/// The baseline Path has no anchor cap; a native record stores 2..=256. A smooth 200-anchor outline flattens
/// (tolerance 0.25) to a ring that a short scribble pushes past the cap: the bite still lands, as a polygon
/// thinned by under a document unit, straight (never the old `simplify(2.5)` refit) and with its area kept.
#[test]
fn a_scribble_through_a_dense_curved_outline_keeps_cutting_past_the_anchor_cap() {
    let blob = smooth_blob("e", 400.0, 400.0, 300.0, 260.0, 200, 0.04);
    let mut owner = owner_of(&document(2, vec![blob], None, None));
    let mut from: Option<(f64, f64)> = None;
    let mut erased = 0.0;
    let mut densest = 0;
    for s in 0..60 {
        let p = (150.0 + 10.0 * s as f64, 180.0 + if s % 2 == 0 { 0.0 } else { 3.0 });
        let footprint = eraser_capsule(from, p, 4.0);
        for id in ids_of(&frame_records(&state(&owner), "L0", 0)) {
            let area = |o: &NativeObjectHistory| -> f64 {
                let records = frame_records(&state(o), "L0", 0);
                records.iter().map(|r| shoelace(&ring_points(r)).abs()).sum()
            };
            let before = area(&owner);
            apply(&mut owner, "erase", &erase("L0", 0, &id, &footprint)).unwrap();
            erased += before - area(&owner);
        }
        from = Some(p);
        for record in frame_records(&state(&owner), "L0", 0) {
            let segments = record["geometry"]["segments"].as_array().unwrap().clone();
            assert!(segments.len() <= 256, "{} anchors", segments.len());
            densest = densest.max(segments.len());
            // a dab beside the blob, before the first bite, leaves the curves as drawn
            let straight = segments.iter().all(|s| s["handleOut"] == json!({"x":0.0,"y":0.0}));
            assert_eq!(straight, erased > 0.0, "dab {s}");
        }
    }
    assert_eq!(densest, 256, "the ring stays as dense as a record can be, it is not refitted");
    // the 8 px wide chord at y = 180 (~320 px inside the blob) and nothing else: thinning moved the outline
    // by far less than the cut
    assert!((2200.0..2900.0).contains(&erased), "erased {erased}");
    assert_eq!(frame_records(&state(&owner), "L0", 0).len(), 2, "the scribble cut the blob in two");
}

/// A shape-tool sized ellipse (300 x 200, four smooth anchors) stays far below the cap: one bite leaves the
/// 0.25-flattened polygon the baseline subtracted from, minus the footprint.
#[test]
fn a_bite_through_an_ellipse_cuts_its_flattened_polygon() {
    let ellipse = smooth_blob("e", 300.0, 250.0, 150.0, 100.0, 4, 0.0);
    let mut owner = owner_of(&document(2, vec![ellipse], None, None));
    let bite = eraser_capsule(None, (300.0, 150.0), 15.0);
    assert_eq!(apply(&mut owner, "erase", &erase("L0", 0, "e", &bite)), Ok(true));
    let records = frame_records(&state(&owner), "L0", 0);
    assert_eq!(ids_of(&records), ["e"]);
    let ring = ring_points(&records[0]);
    assert!((40..=80).contains(&ring.len()), "{} anchors", ring.len());
    let full = std::f64::consts::PI * 150.0 * 100.0;
    let area = shoelace(&ring).abs();
    assert!(area < full - 250.0 && area > full - 450.0, "area {area} of {full}");
    // the notch: no anchor is left inside the bitten disc
    assert!(ring.iter().all(|p| (p[0] - 300.0).hypot(p[1] - 150.0) >= 14.5));
}
