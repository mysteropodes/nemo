//! B-eraser-tool: the eraser bites what the baseline bit - a curved ribbon or shape, an open stroke, an open filled path,
//! a held cell - and a drag is ONE undo step (`joinHistory`). Expected values are hand-derived from the geometry.
use crate::history::object_history::object_boolean_ops_tests::{
    apply, bytes, document, erase_payload, frame_records, ids_of, legacy, near, ngon, owner_of, rect,
    ring_points, send, shoelace, square, state, vector, VectorSpec, BLUE, RED,
    op_payload,
};
use serde_json::{json, Value};

fn erase(layer: &str, frame: u32, id: &str, footprint: &[(f64, f64)]) -> Value {
    erase_payload(layer, frame, id, footprint)
}
fn circle(id: &str, cx: f64, cy: f64, r: f64) -> Value {
    let k = 0.5522847498 * r;
    let mut record = legacy("L0", id, 0, &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)], RED);
    let seg = |p: (f64, f64), i: (f64, f64), o: (f64, f64)| {
        json!({"point":{"x":p.0,"y":p.1},"handleIn":{"x":i.0,"y":i.1},"handleOut":{"x":o.0,"y":o.1}})
    };
    record["geometry"]["segments"] = json!([
        seg((cx + r, cy), (0.0, -k), (0.0, k)),
        seg((cx, cy + r), (k, 0.0), (-k, 0.0)),
        seg((cx - r, cy), (0.0, k), (0.0, -k)),
        seg((cx, cy - r), (-k, 0.0), (k, 0.0))
    ]);
    record
}
fn xs(points: &[[f64; 2]]) -> (f64, f64) {
    points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
        (lo.min(p[0]), hi.max(p[0]))
    })
}

#[test]
fn a_curved_shape_is_bitten_and_the_bite_is_one_undo() {
    let doc = document(2, vec![circle("c", 50.0, 50.0, 50.0)], None, None);
    let mut owner = owner_of(&doc);
    let before = bytes(&owner);
    // a bar across the right edge: nothing of the circle remains inside 90 < x, 20 < y < 80
    let bar = rect(90.0, 20.0, 20.0, 60.0);
    assert_eq!(apply(&mut owner, "erase", &erase("L0", 0, "c", &bar)), Ok(true));
    let records = frame_records(&state(&owner), "L0", 0);
    assert_eq!(ids_of(&records), ["c"], "one island keeps the identity");
    let ring = ring_points(&records[0]);
    // the result is refitted (Path#simplify 2.5): the anchors prove where the silhouette ends, not an area
    assert!(ring.iter().all(|p| p[0] <= 93.0 || p[1] <= 23.0 || p[1] >= 77.0), "no anchor inside the bar: {ring:?}");
    assert_ne!(bytes(&owner), before, "the circle changed");
    assert_eq!(owner.history_depths(), (1, 0));
    let after = bytes(&owner);
    owner.undo(1).unwrap();
    assert_eq!(bytes(&owner), before, "one undo restores the circle");
    owner.redo(2).unwrap();
    assert_eq!(bytes(&owner), after);
}

/// The footprint the adapter sends: a stadium of 2 x 21 points (native-object-eraser-tool.js `capsule`).
fn stadium(a: (f64, f64), b: (f64, f64), r: f64) -> Vec<(f64, f64)> {
    let angle = (b.1 - a.1).atan2(b.0 - a.0);
    let arc = |c: (f64, f64), from: f64| -> Vec<(f64, f64)> {
        (0..=20)
            .map(|i| {
                let t = from + std::f64::consts::PI * i as f64 / 20.0;
                (c.0 + r * t.cos(), c.1 + r * t.sin())
            })
            .collect()
    };
    let mut out = arc(b, angle - std::f64::consts::FRAC_PI_2);
    out.extend(arc(a, angle + std::f64::consts::FRAC_PI_2));
    out
}

#[test]
fn the_adapters_capsule_footprint_cuts_a_channel_through_a_curved_shape() {
    let doc = document(2, vec![circle("c", 50.0, 50.0, 50.0)], None, None);
    let mut owner = owner_of(&doc);
    let before = bytes(&owner);
    // a 14-wide channel from the middle out through the right edge splits nothing but opens the silhouette
    let sweep = stadium((50.0, 50.0), (120.0, 50.0), 7.0);
    assert_eq!(apply(&mut owner, "erase", &erase("L0", 0, "c", &sweep)), Ok(true));
    let records = frame_records(&state(&owner), "L0", 0);
    assert_eq!(ids_of(&records), ["c"]);
    assert_ne!(bytes(&owner), before);
    // the channel crosses the edge at x = 100: the ring is still one island and its anchors keep out of the channel
    let ring = ring_points(&records[0]);
    assert!(ring.iter().all(|p| !(p[0] > 72.0 && (p[1] - 50.0).abs() < 5.0)), "{ring:?}");
    // a sweep that cuts the circle in two leaves two islands, the first keeping the identity
    let mut owner = owner_of(&doc);
    let across = stadium((50.0, -20.0), (50.0, 120.0), 7.0);
    assert_eq!(apply(&mut owner, "erase", &erase("L0", 0, "c", &across)), Ok(true));
    assert_eq!(ids_of(&frame_records(&state(&owner), "L0", 0)), ["c", "native-stroke:1:0"]);
    assert_eq!(owner.history_depths(), (1, 0));
}

#[test]
fn a_bite_through_the_middle_of_a_curved_shape_keeps_the_slit() {
    let doc = document(2, vec![circle("c", 50.0, 50.0, 50.0)], None, None);
    let mut owner = owner_of(&doc);
    apply(&mut owner, "erase", &erase("L0", 0, "c", &rect(40.0, 40.0, 20.0, 20.0))).unwrap();
    let records = frame_records(&state(&owner), "L0", 0);
    assert_eq!(ids_of(&records), ["c"]);
    let area = shoelace(&ring_points(&records[0])).abs();
    // 7853.98 minus the 400 bite, give or take the flattening of the outline and the slit
    assert!(area > 7300.0 && area < 7500.0, "area {area}");
}

#[test]
fn an_open_stroke_is_cut_in_two_islands_painted_in_its_stroke_colour() {
    let line = VectorSpec {
        fill: None,
        stroke: Some(BLUE),
        width: 10.0,
        closed: false,
        ..VectorSpec::default()
    };
    let doc = document(
        2,
        vec![vector("L0", "line", 0, &[(0.0, 50.0), (200.0, 50.0)], &line)],
        None,
        None,
    );
    let mut owner = owner_of(&doc);
    let before = bytes(&owner);
    let bar = rect(90.0, 0.0, 20.0, 100.0);
    assert_eq!(apply(&mut owner, "erase", &erase("L0", 0, "line", &bar)), Ok(true));
    let records = frame_records(&state(&owner), "L0", 0);
    assert_eq!(ids_of(&records), ["line", "native-stroke:1:0"]);
    for record in &records {
        assert_eq!(record["fill"], json!({"kind":"solid","r":0.0,"g":0.0,"b":1.0,"a":1.0}));
        assert_eq!(record["geometry"]["closed"], json!(true));
    }
    let (left_min, left_max) = xs(&ring_points(&records[0]));
    let (right_min, right_max) = xs(&ring_points(&records[1]));
    assert!(left_min < -3.0 && left_max < 93.0 && left_max > 88.0, "{left_min} {left_max}");
    assert!(right_min > 107.0 && right_min < 112.0 && right_max > 203.0, "{right_min} {right_max}");
    owner.undo(1).unwrap();
    assert_eq!(bytes(&owner), before);
}

#[test]
fn an_open_filled_path_is_bitten_as_its_closed_fill() {
    let open = VectorSpec {
        closed: false,
        ..VectorSpec::default()
    };
    let doc = document(
        1,
        vec![vector("L0", "t", 0, &[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)], &open)],
        None,
        None,
    );
    let mut owner = owner_of(&doc);
    let corner = rect(80.0, -10.0, 40.0, 30.0);
    assert_eq!(apply(&mut owner, "erase", &erase("L0", 0, "t", &corner)), Ok(true));
    let records = frame_records(&state(&owner), "L0", 0);
    assert_eq!(ids_of(&records), ["t"]);
    let ring = ring_points(&records[0]);
    // the result is refitted (Path#simplify), so the anchors are checked, not an area: the corner is gone, the rest stays
    assert!(ring.len() >= 4, "{ring:?}");
    assert!(ring.iter().all(|p| !(p[0] > 80.5 && p[1] < 19.5)), "no anchor in the bitten corner: {ring:?}");
    assert!(ring.iter().any(|p| near(p[0], 100.0) && p[1] > 90.0), "the far side stays: {ring:?}");
}

#[test]
fn a_footprint_that_misses_a_curved_or_open_target_changes_nothing() {
    let line = VectorSpec { fill: None, stroke: Some(BLUE), closed: false, ..VectorSpec::default() };
    let doc = document(
        1,
        vec![
            circle("c", 50.0, 50.0, 50.0),
            vector("L0", "line", 0, &[(300.0, 0.0), (400.0, 0.0)], &line),
        ],
        None,
        None,
    );
    let mut owner = owner_of(&doc);
    let before = bytes(&owner);
    let far = rect(1000.0, 1000.0, 10.0, 10.0);
    assert_eq!(apply(&mut owner, "erase", &erase("L0", 0, "c", &far)), Ok(false));
    assert_eq!(apply(&mut owner, "erase", &erase("L0", 0, "line", &far)), Ok(false));
    assert_eq!(bytes(&owner), before);
    assert_eq!(owner.history_depths(), (0, 0));
}

fn held() -> Value {
    let mut d = document(2, vec![legacy("L0", "t", 0, &rect(0.0, 0.0, 100.0, 100.0), RED)], None, None);
    d["layers"][0]["timing"] = json!({"format":"nemo.native-layer-timing","formatVersion":1,
        "family":"drawing","contextId":"scene-root","keys":[{"frame":0}],"samples":[]});
    d
}

#[test]
fn a_bite_on_a_held_cell_keys_it_in_the_same_undo_step() {
    let mut owner = owner_of(&held());
    let before = bytes(&owner);
    let bar = rect(40.0, -10.0, 20.0, 120.0);
    assert_eq!(apply(&mut owner, "erase", &erase("L0", 2, "t", &bar)), Ok(true));
    let after = state(&owner);
    assert_eq!(after["layers"][0]["timing"]["keys"], json!([{"frame":0},{"frame":2}]));
    assert_eq!(frame_records(&after, "L0", 0).len(), 1, "the key the cell held is untouched");
    assert_eq!(ids_of(&frame_records(&after, "L0", 2)), ["t", "native-stroke:1:0"]);
    assert_eq!(owner.history_depths(), (1, 0));
    owner.undo(1).unwrap();
    assert_eq!(bytes(&owner), before, "the key and the bite go in one undo");
}

#[test]
fn a_miss_on_a_held_cell_leaves_it_held() {
    let mut owner = owner_of(&held());
    let before = bytes(&owner);
    let far = rect(1000.0, 1000.0, 10.0, 10.0);
    assert_eq!(apply(&mut owner, "erase", &erase("L0", 2, "t", &far)), Ok(false));
    assert_eq!(bytes(&owner), before);
    assert_eq!(owner.history_depths(), (0, 0));
}

fn joined(footprint: &[(f64, f64)]) -> Value {
    let mut payload = erase("L0", 0, "t", footprint);
    payload["joinHistory"] = json!(true);
    payload
}
/// A 64-gon, so that every bite of a drag meets the silhouette the previous one left (a refitted result of few corners
/// is a different shape).
fn square_doc() -> Value {
    document(2, vec![legacy("L0", "t", 0, &ngon(50.0, 50.0, 50.0, 64), RED)], None, None)
}
fn notch(x: f64) -> Vec<(f64, f64)> {
    rect(x, 40.0, 25.0, 20.0)
}

#[test]
fn bites_that_join_are_one_history_entry_and_one_undo() {
    let mut owner = owner_of(&square_doc());
    let before = bytes(&owner);
    let first = send(&mut owner, "a", "erase", &erase("L0", 0, "t", &notch(-10.0)));
    assert_eq!(first["result"], json!({"applied":true,"historyEntriesAdded":1}));
    let second = send(&mut owner, "b", "erase", &joined(&notch(5.0)));
    assert_eq!(second["result"], json!({"applied":true,"historyEntriesAdded":0}));
    assert_eq!(second["contentRevision"], 2, "every bite is a revision");
    let third = send(&mut owner, "c", "erase", &joined(&notch(20.0)));
    assert_eq!(third["result"], json!({"applied":true,"historyEntriesAdded":0}));
    assert_eq!(third["contentRevision"], 3);
    assert_eq!(owner.history_depths(), (1, 0), "three bites, one entry");
    let ring = ring_points(&frame_records(&state(&owner), "L0", 0)[0]);
    assert!(ring.iter().all(|p| !(p[0] < 40.0 && p[1] > 42.5 && p[1] < 57.5)), "the notch is cut to x = 45: {ring:?}");
    let after = bytes(&owner);
    owner.undo(3).unwrap();
    assert_eq!(bytes(&owner), before, "one undo takes back the whole drag");
    assert_eq!(owner.history_depths(), (0, 1));
    owner.redo(4).unwrap();
    assert_eq!(bytes(&owner), after, "one redo puts the whole drag back");
}

#[test]
fn a_joined_bite_that_changes_nothing_adds_nothing() {
    let mut owner = owner_of(&square_doc());
    send(&mut owner, "a", "erase", &erase("L0", 0, "t", &notch(-10.0)));
    let revision = owner.content_revision();
    let miss = send(&mut owner, "b", "erase", &joined(&rect(1000.0, 1000.0, 10.0, 10.0)));
    assert_eq!(miss["result"], json!({"applied":false,"historyEntriesAdded":0}));
    assert_eq!(owner.content_revision(), revision);
    assert_eq!(owner.history_depths(), (1, 0));
}

#[test]
fn a_join_with_nothing_to_continue_is_refused_and_never_a_second_entry() {
    let mut owner = owner_of(&square_doc());
    let before = bytes(&owner);
    let refused = send(&mut owner, "a", "erase", &joined(&notch(-10.0)));
    assert_eq!(refused["ok"], json!(false));
    assert_eq!(refused["error"]["code"], json!("unavailable"));
    assert_eq!(bytes(&owner), before);
    assert_eq!(owner.history_depths(), (0, 0));
    // an undo in between breaks the chain: the next bite cannot reach back past it
    send(&mut owner, "b", "erase", &erase("L0", 0, "t", &notch(-10.0)));
    owner.undo(1).unwrap();
    let broken = send(&mut owner, "c", "erase", &joined(&notch(5.0)));
    assert_eq!(broken["error"]["code"], json!("unavailable"));
    assert_eq!(owner.history_depths(), (0, 1), "redo survives the refusal");
}

#[test]
fn only_the_eraser_may_join_and_only_with_a_boolean() {
    let mut owner = owner_of(&square_doc());
    let mut payload = erase("L0", 0, "t", &notch(-10.0));
    payload["joinHistory"] = json!("yes");
    let response = send(&mut owner, "a", "erase", &payload);
    assert_eq!(response["ok"], json!(false));
    assert_eq!(response["error"]["code"], json!("invalid_request"));
    assert_eq!(owner.history_depths(), (0, 0));
}

#[test]
fn a_join_never_folds_into_an_entry_another_edit_left_on_top() {
    // The eraser entry is NOT the top one: a boolean unite was the last edit, and its revision is the current one.
    let mut owner = owner_of(&document(
        2,
        vec![
            legacy("L0", "t", 0, &ngon(50.0, 50.0, 50.0, 64), RED),
            legacy("L0", "s1", 0, &square(300.0, 0.0, 10.0), RED),
            legacy("L0", "s2", 0, &square(350.0, 0.0, 10.0), BLUE),
        ],
        None,
        None,
    ));
    send(&mut owner, "a", "erase", &erase("L0", 0, "t", &notch(-10.0)));
    let united = send(&mut owner, "b", "apply", &op_payload("unite", "L0", 0, &["s1", "s2"]));
    assert_eq!(united["result"]["applied"], json!(true));
    assert_eq!(owner.history_depths(), (2, 0));
    let (before, revision) = (bytes(&owner), owner.content_revision());
    let refused = send(&mut owner, "c", "erase", &joined(&notch(5.0)));
    assert_eq!(refused["ok"], json!(false));
    assert_eq!(refused["error"]["code"], json!("unavailable"));
    assert_eq!((bytes(&owner), owner.content_revision()), (before, revision), "nothing was erased");
    assert_eq!(owner.history_depths(), (2, 0), "and the unite entry did not grow");
    // an ordinary bite starts its own gesture, and the bites after it join that one
    send(&mut owner, "d", "erase", &erase("L0", 0, "t", &notch(5.0)));
    let again = send(&mut owner, "e", "erase", &joined(&notch(20.0)));
    assert_eq!(again["result"], json!({"applied":true,"historyEntriesAdded":0}));
    assert_eq!(owner.history_depths(), (3, 0));
}

/// Better than base, Cyrill 2026-12-15: a hole erased in the middle of an outlined rectangle is stored as before (one ring
/// with a zero-width slit, its outline restored), but the path every paint and export reads (`build_path`, which
/// `VectorShape::new` uses) is the outer loop and the hole loop: nothing is stroked along the slit. The baseline stroked a
/// line from a corner to the hole.
#[test]
fn an_erased_hole_in_an_outlined_rectangle_is_never_stroked_along_its_slit() {
    use crate::object_render_scene::render_vector_path::build_path;
    use crate::render_geometry::CubicSegment;
    use vello::kurbo::{ParamCurveNearest, PathEl, Point, Shape};
    let outlined = VectorSpec { stroke: Some(BLUE), width: 4.0, ..VectorSpec::default() };
    let doc = document(2, vec![vector("L0", "r", 0, &rect(100.0, 100.0, 400.0, 300.0), &outlined)], None, None);
    let mut owner = owner_of(&doc);
    apply(&mut owner, "erase", &erase("L0", 0, "r", &ngon(300.0, 250.0, 20.0, 32))).unwrap();
    let record = &frame_records(&state(&owner), "L0", 0)[0];
    assert_eq!(record["vector"]["hasRealStroke"], true);
    let ring = ring_points(record);
    // stored model unchanged: 4 corners + 32 hole anchors + the hole's slit vertex again + the corner again
    assert_eq!(ring.len(), 38);
    let (corner, hole) = (Point::new(ring[0][0], ring[0][1]), Point::new(ring[1][0], ring[1][1]));
    assert_eq!(ring[ring.len() - 5..ring.len() - 3], [ring[1], ring[0]][..]);
    let segments: Vec<CubicSegment> = ring
        .iter()
        .map(|p| CubicSegment { point: *p, handle_in: [0.0, 0.0], handle_out: [0.0, 0.0] })
        .collect();
    let drawn = build_path(&segments, true);
    let moves = drawn.elements().iter().filter(|e| matches!(e, PathEl::MoveTo(_))).count();
    let closes = drawn.elements().iter().filter(|e| matches!(e, PathEl::ClosePath)).count();
    assert_eq!((moves, closes), (2, 2), "the outer loop and the hole loop, each closed");
    // same NonZero fill: the slit's two traversals cancel
    assert!(near(drawn.area().abs(), shoelace(&ring).abs()));
    // no drawn piece passes within a pixel of the slit's middle
    let middle = corner.midpoint(hole);
    assert!(drawn.segments().all(|piece| piece.nearest(middle, 1e-9).distance_sq > 1.0));
}

#[test]
fn a_bite_that_leaves_a_collapsed_sliver_deletes_the_target_as_the_baseline_shows_it() {
    // The tip of a leftover triangle sticks 0.4 px out of the footprint: the baseline folds its three anchors onto one, which paints nothing.
    let tip = [(950.768, 477.833), (946.425, 474.138), (951.773, 475.857)];
    let footprint = stadium((957.955, 470.455), (925.227, 470.455), 7.0);
    let outlined = VectorSpec { stroke: Some([0.0, 0.6, 0.0, 1.0]), ..VectorSpec::default() };
    for target in [legacy("L0", "t", 0, &tip, RED), vector("L0", "t", 0, &tip, &outlined)] {
        let doc = document(2, vec![target, legacy("L0", "u", 0, &square(0.0, 0.0, 10.0), BLUE)], None, None);
        let mut owner = owner_of(&doc);
        let before = bytes(&owner);
        assert_eq!(apply(&mut owner, "erase", &erase("L0", 0, "t", &footprint)), Ok(true));
        assert_eq!(ids_of(&frame_records(&state(&owner), "L0", 0)), ["u"]);
        assert_eq!(owner.history_depths(), (1, 0));
        owner.undo(1).unwrap();
        assert_eq!(bytes(&owner), before, "one undo brings the leftover back");
    }
}

#[test]
fn a_closed_line_with_no_area_goes_when_the_eraser_touches_it_and_stays_when_it_does_not() {
    let outlined = VectorSpec { stroke: Some([0.0, 0.6, 0.0, 1.0]), ..VectorSpec::default() };
    let line = [(26.0, 0.0), (30.0, 0.0)];
    let mut owner = owner_of(&document(2, vec![vector("L0", "t", 0, &line, &outlined)], None, None));
    assert_eq!(apply(&mut owner, "erase", &erase("L0", 0, "t", &square(100.0, 100.0, 10.0))), Ok(false));
    assert_eq!(ids_of(&frame_records(&state(&owner), "L0", 0)), ["t"]);
    assert_eq!(apply(&mut owner, "erase", &erase("L0", 0, "t", &square(27.0, -5.0, 15.0))), Ok(true));
    assert!(frame_records(&state(&owner), "L0", 0).is_empty(), "nothing with an area is left to cut");
}

/// Each island's left end, right end and area, the eraser having bitten `target`.
fn bitten(target: Value, footprint: &[(f64, f64)]) -> Vec<(f64, f64, f64)> {
    let mut owner = owner_of(&document(2, vec![target], None, None));
    assert_eq!(apply(&mut owner, "erase", &erase("L0", 0, "t", footprint)), Ok(true));
    let measure = |record: &Value| {
        let ring = ring_points(record);
        let (left, right) = xs(&ring);
        (left, right, shoelace(&ring).abs())
    };
    frame_records(&state(&owner), "L0", 0).iter().map(measure).collect()
}

#[test]
fn a_thin_line_or_bar_nibbled_at_one_end_keeps_the_rest() {
    let end = stadium((500.0, 100.0), (490.0, 100.0), 10.0);
    for width in [0.5, 1.0, 1.4] {
        let pen = VectorSpec { fill: None, stroke: Some(BLUE), width, closed: false, ..VectorSpec::default() };
        let outlined = VectorSpec { stroke: Some([0.0, 0.6, 0.0, 1.0]), ..VectorSpec::default() };
        let bar = rect(100.0, 100.0 - width / 2.0, 400.0, width);
        for target in [
            vector("L0", "t", 0, &[(100.0, 100.0), (500.0, 100.0)], &pen),
            legacy("L0", "t", 0, &bar, RED),
            vector("L0", "t", 0, &bar, &outlined),
        ] {
            let left = bitten(target, &end);
            assert_eq!(left.len(), 1, "width {width}: {left:?}");
            let (from, to, area) = left[0];
            assert!((from - 100.0).abs() < 1.0 && (to - 480.0).abs() < 1.0, "width {width}: {left:?}");
            assert!((area - 380.0 * width).abs() < 2.0, "width {width}: {left:?}");
        }
    }
}

#[test]
fn a_bite_that_leaves_a_thin_strip_of_a_bigger_shape_keeps_the_strip() {
    // a 400 x 20 bar swept lengthwise: only its bottom pixel sticks out
    let sweep = stadium((80.0, 109.0), (520.0, 109.0), 10.0);
    let left = bitten(legacy("L0", "t", 0, &rect(100.0, 100.0, 400.0, 20.0), RED), &sweep);
    assert_eq!(left.len(), 1, "{left:?}");
    assert!((left[0].2 - 400.0).abs() < 2.0, "the strip is 400 x 1: {left:?}");
}

#[test]
fn a_line_with_no_area_beside_the_sweep_stays() {
    // the line lies in the box of the diagonal sweep, 50 px away from it
    let outlined = VectorSpec { stroke: Some([0.0, 0.6, 0.0, 1.0]), ..VectorSpec::default() };
    let line = vector("L0", "t", 0, &[(100.0, 100.0), (160.0, 100.0)], &outlined);
    let mut owner = owner_of(&document(2, vec![line], None, None));
    let before = bytes(&owner);
    let sweep = stadium((50.0, 300.0), (300.0, 50.0), 7.0);
    assert_eq!(apply(&mut owner, "erase", &erase("L0", 0, "t", &sweep)), Ok(false));
    assert_eq!(bytes(&owner), before);
}

/// An open pen line through these points.
fn pen(points: &[(f64, f64)], width: f64) -> Value {
    let spec = VectorSpec { fill: None, stroke: Some(BLUE), width, closed: false, ..VectorSpec::default() };
    vector("L0", "t", 0, points, &spec)
}

#[test]
fn a_pen_loop_drawn_past_its_own_start_is_cut_on_the_overlap_and_elsewhere() {
    let at = |angle: f64| (300.0 + 100.0 * angle.cos(), 300.0 + 100.0 * angle.sin());
    // 7 radians of a circle: the last 0.72 lie over the first ones
    let points: Vec<(f64, f64)> = (0..=60).map(|i| at(7.0 * f64::from(i) / 60.0)).collect();
    // 4 wide: cut across. 30 wide: a hole in the ink
    for (width, radius, nibble) in [(4.0, 3.0, 22.0), (30.0, 8.0, 200.0)] {
        for place in [at(0.35), at(3.0)] {
            let left = bitten(pen(&points, width), &stadium(place, place, radius));
            // the ink of one full turn, the overlap counted once, less the nibble
            let ink = std::f64::consts::TAU * 100.0 * width - nibble;
            assert_eq!(left.len(), 1, "width {width}: {left:?}");
            assert!((left[0].2 - ink).abs() < 20.0, "width {width}, {ink}: {left:?}");
        }
    }
}

#[test]
fn a_pressure_loop_drawn_past_its_own_start_is_cut_like_the_pen_one() {
    // a pressure stroke is stored as its closed outline: out along one side, back along the other, 24 to 30 px apart
    let side = |sign: f64| {
        move |i: i32| {
            let angle = 0.07 * f64::from(i);
            let radius = 100.0 + sign * (12.0 + 3.0 * (angle / 2.0).cos().powi(2));
            (300.0 + radius * angle.cos(), 300.0 + radius * angle.sin())
        }
    };
    let ribbon: Vec<(f64, f64)> = (0..=100).map(side(1.0)).chain((0..=100).rev().map(side(-1.0))).collect();
    for angle in [0.35f64, 3.0] {
        let place = (300.0 + 100.0 * angle.cos(), 300.0 + 100.0 * angle.sin());
        let left = bitten(legacy("L0", "t", 0, &ribbon, RED), &stadium(place, place, 8.0));
        assert_eq!(left.len(), 1, "{left:?}");
        // 27 px wide on average over one full turn, less the hole
        let ink = std::f64::consts::TAU * 100.0 * 27.0 - 200.0;
        assert!((left[0].2 - ink).abs() < 60.0, "{ink}: {left:?}");
    }
}

#[test]
fn a_pen_line_keeps_its_ink_where_it_crosses_itself() {
    let bow = [(100.0, 100.0), (300.0, 300.0), (300.0, 100.0), (100.0, 300.0)];
    let left = bitten(pen(&bow, 10.0), &stadium((300.0, 200.0), (300.0, 200.0), 8.0));
    // cut on its right side, the line still holds together at the crossing, whose 10 x 10 is there once
    assert_eq!(left.len(), 1, "{left:?}");
    let ink = 10.0 * (80000f64.sqrt() * 2.0 + 200.0) - 100.0 - 160.0;
    assert!((left[0].2 - ink).abs() < 100.0, "{ink}: {left:?}");
}

#[test]
fn a_shape_drawn_round_twice_leaves_no_sliver_between_its_turns() {
    let points: Vec<(f64, f64)> = (0..120)
        .map(|i| 12.6 * f64::from(i) / 120.0)
        .map(|angle| (300.0 + 100.0 * angle.cos(), 300.0 + 100.0 * angle.sin()))
        .collect();
    let outlined = VectorSpec { stroke: Some(BLUE), width: 30.0, ..VectorSpec::default() };
    let left = bitten(vector("L0", "t", 0, &points, &outlined), &stadium((200.0, 300.0), (200.0, 300.0), 5.0));
    assert_eq!(left.len(), 1, "a sliver would carry the 30 px outline: {left:?}");
}

#[test]
fn a_filled_star_drawn_in_one_line_keeps_its_centre() {
    let star: Vec<(f64, f64)> = (0..5)
        .map(|i| (f64::from(i) * 0.8 - 0.5) * std::f64::consts::PI)
        .map(|angle| (300.0 + 150.0 * angle.cos(), 300.0 + 150.0 * angle.sin()))
        .collect();
    for closed in [true, false] {
        let spec = VectorSpec { closed, ..VectorSpec::default() };
        let left = bitten(vector("L0", "t", 0, &star, &spec), &stadium(star[0], star[0], 8.0));
        // a five-pointed star of radius 150 covers 25258, its centre included; the nibble takes the tip
        assert_eq!(left.len(), 1, "{left:?}");
        assert!((left[0].2 - 25_258.0).abs() < 40.0, "{left:?}");
    }
}
