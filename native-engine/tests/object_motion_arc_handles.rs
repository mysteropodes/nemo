//! #2358: one motion-arc handle written or cleared (ObjectDocument::set_motion_arc_handle), a child of object_motion_arcs.rs.
use super::*;

#[test]
fn arc_handle_writes_keep_js_assignment_order_and_clearing_drops_only_what_it_names() {
    let mut doc = document(Build::V2, r#"{"L:0-3-1":{"out":[1,2]},"L:0-3-0":null}"#);
    doc.set_motion_arc_handle("L", 0, 3, 0, true, Some([5.0, -6.5])).unwrap();
    doc.set_motion_arc_handle("L", 0, 3, -1, false, Some([0.0, 80.0])).unwrap();
    doc.set_motion_arc_handle("L", 0, 3, 1, false, Some([7.0, 8.0])).unwrap();
    assert_arcs(
        &doc,
        r#"{"L:0-3-1":{"out":[1,2],"in":[7.0,8.0]},"L:0-3-0":{"out":[5.0,-6.5]},"L:0-3--1":{"in":[0.0,80.0]}}"#,
    );
    assert_eq!(handles(&doc, "L", 0, 3, 0).0, [8.0, -0.5]);
    doc.set_motion_arc_handle("L", 0, 3, 1, true, None).unwrap();
    doc.set_motion_arc_handle("L", 0, 3, 0, true, None).unwrap();
    assert_arcs(&doc, r#"{"L:0-3-1":{"in":[7.0,8.0]},"L:0-3--1":{"in":[0.0,80.0]}}"#);
    let before = bytes(&doc);
    doc.set_motion_arc_handle("L", 0, 3, 9, true, None).unwrap();
    assert!(doc.set_motion_arc_handle("L", 0, 3, 9, true, Some([f64::NAN, 0.0])).is_err());
    assert!(doc.set_motion_arc_handle("", 0, 3, 9, true, Some([0.0, 0.0])).is_err());
    assert_eq!(bytes(&doc), before, "a no-op clear and refused writes change nothing");
    for presence in ["null", "{}"] {
        let mut empty = document(Build::V1, presence);
        empty.set_motion_arc_handle("L", 2, 4, 0, false, None).unwrap();
        assert_arcs(&empty, presence);
        empty.set_motion_arc_handle("L", 2, 4, 0, false, Some([1.0, 1.0])).unwrap();
        assert_arcs(&empty, r#"{"L:2-4-0":{"in":[1.0,1.0]}}"#);
    }
}
