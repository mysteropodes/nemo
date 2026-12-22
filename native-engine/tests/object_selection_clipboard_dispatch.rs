//! Public sole-owner copy/cut dispatch oracles. These source tests do not establish installed UI acceptance.
use super::object_selection_edit_tests::{
    apply, base, bytes, current, delete, dispatch, document, frozen, layer, owner_of, record_at,
    selection, shape, strokes_at, value,
};
use crate::history::NativeObjectHistory;
use crate::object_codec::decode_storage_project;
use serde_json::{json, Value};

fn request(
    owner: &NativeObjectHistory,
    id: &str,
    action: &str,
    layer: &str,
    frame: u32,
    mode: &str,
    ids: &[&str],
) -> Value {
    json!({"apiVersion":2,"requestId":id,"instanceId":owner.instance_id(),
        "documentId":owner.document_id(),"expectedRevision":owner.content_revision(),
        "operation":format!("command.document.object.clipboard.{action}"),
        "payload":selection(&format!("object.clipboard.{action}"),layer,frame,mode,ids)})
}
fn clipboard(
    owner: &NativeObjectHistory,
    layer: &str,
    playhead: u32,
    authored: u32,
    ids: &[&str],
) -> Value {
    let source = value(owner);
    json!({"contextId":"scene-root","layerUid":layer,"frame":playhead,
        "records":ids.iter().map(|id|record_at(&source,layer,authored,id)).collect::<Vec<_>>()})
}
fn receipt(request: &Value, revision: u64, applied: bool, clipboard: Value) -> Value {
    json!({"apiVersion":2,"requestId":request["requestId"],"instanceId":request["instanceId"],
        "documentId":request["documentId"],"contentRevision":revision,"ok":true,
        "result":{"applied":applied,"historyEntriesAdded":u64::from(applied),"clipboard":clipboard}})
}

#[test]
fn public_copy_and_cut_return_exact_source_records_and_cut_undo_redo_restore_exact_bytes() {
    for version in [1, 2] {
        let mut owner = owner_of(&base(version));
        let before = frozen(&owner);
        let snapshot = current(&owner);
        let expected = clipboard(&owner, "L0", 0, 0, &["c", "a"]);
        let copy = request(
            &owner,
            "copy-source",
            "copy",
            "L0",
            0,
            "animation2d",
            &["c", "a"],
        );
        assert_eq!(
            dispatch(&mut owner, &copy),
            receipt(&copy, 0, false, expected.clone())
        );
        assert_eq!(
            frozen(&owner),
            before,
            "copy changes no content, revision, or stacks"
        );
        let cut = request(&owner, "cut-source", "cut", "L0", 0, "motion", &["c", "a"]);
        assert_eq!(dispatch(&mut owner, &cut), receipt(&cut, 1, true, expected));
        let after = bytes(&owner);
        assert_eq!(strokes_at(&value(&owner), "L0", 0), ["b"]);
        assert_eq!(strokes_at(&value(&owner), "L0", 3), ["a", "d"]);
        assert_eq!(strokes_at(&value(&owner), "L1", 0), ["x"]);
        assert_eq!(
            (owner.content_revision(), owner.history_depths()),
            (1, (1, 0))
        );
        assert_eq!(
            crate::object_codec::encode_storage_project(snapshot.document()).unwrap(),
            before.0,
            "the source snapshot and copied record identities remain immutable"
        );
        owner.undo(1).unwrap();
        assert_eq!(bytes(&owner), before.0);
        assert_eq!(owner.history_depths(), (0, 1));
        owner.redo(2).unwrap();
        assert_eq!(bytes(&owner), after);
        assert_eq!(owner.history_depths(), (1, 0));
    }
}

#[test]
fn group_references_and_authored_identities_travel_without_remapping() {
    for action in ["copy", "cut"] {
        let source = super::object_selection_edit_clipboard::two_tables(2);
        let mut owner = owner_of(&source);
        let mut expected = clipboard(&owner, "L0", 0, 0, &["b", "a"]);
        expected["groups"] = source["layers"][0]["groups"].clone();
        let r = request(
            &owner,
            "group-reference",
            action,
            "L0",
            0,
            "motion",
            &["b", "a"],
        );
        let response = dispatch(&mut owner, &r);
        assert_eq!(response["result"]["clipboard"], expected);
        assert_eq!(
            response["result"]["clipboard"]["groups"]["members"],
            source["layers"][0]["groups"]["members"]
        );
        assert_eq!(strokes_at(&value(&owner), "L1", 0), ["x", "y"]);
    }
}

#[test]
fn replay_after_later_edits_and_undo_returns_original_clip_and_never_executes_again() {
    for action in ["copy", "cut"] {
        let mut owner = owner_of(&base(2));
        let r = request(
            &owner,
            "retained-clipboard",
            action,
            "L0",
            0,
            "motion",
            &["b"],
        );
        let first = dispatch(&mut owner, &r);
        assert_eq!(first["ok"], true);
        apply(&mut owner, "delete", &delete("L1", 0, "motion", &["x"])).unwrap();
        let later = frozen(&owner);
        assert_eq!(dispatch(&mut owner, &r), first);
        assert_eq!(frozen(&owner), later);
        owner.undo(owner.content_revision()).unwrap();
        let undone = frozen(&owner);
        assert_eq!(dispatch(&mut owner, &r), first);
        assert_eq!(frozen(&owner), undone);
        let mut changed = r.clone();
        changed["payload"]["strokeIds"] = json!(["a"]);
        assert_eq!(
            dispatch(&mut owner, &changed)["error"]["code"],
            "invalid_request"
        );
        assert_eq!(frozen(&owner), undone);
    }
}

#[test]
fn stale_cancelled_foreign_and_malformed_public_requests_preserve_content_and_history() {
    for action in ["copy", "cut"] {
        let mut owner = owner_of(&base(2));
        let r = request(&owner, "refusal", action, "L0", 0, "motion", &["b"]);
        let before = frozen(&owner);
        for (index, (key, field, code)) in [
            ("expectedRevision", json!(1), "stale_revision"),
            ("instanceId", json!("foreign"), "wrong_instance"),
            ("documentId", json!("foreign"), "wrong_document"),
            (
                "cancelledBeforeDispatch",
                json!(true),
                "cancelled_before_dispatch",
            ),
            ("apiVersion", json!(1), "invalid_request"),
        ]
        .into_iter()
        .enumerate()
        {
            let mut bad = r.clone();
            bad["requestId"] = json!(format!("refusal-{index}"));
            bad[key] = field;
            assert_eq!(dispatch(&mut owner, &bad)["error"]["code"], code);
            assert_eq!(frozen(&owner), before);
        }
        let mut missing = r.clone();
        missing.as_object_mut().unwrap().remove("expectedRevision");
        missing["requestId"] = json!("missing-revision");
        assert_eq!(
            dispatch(&mut owner, &missing)["error"]["code"],
            "invalid_request"
        );
        for (index, (key, field)) in [
            ("mode", json!("drawing")),
            ("strokeIds", json!(["a", "a"])),
            ("frame", json!(-1)),
            ("frame", json!(0.5)),
            ("extra", json!(true)),
            ("command", json!("object.selection.delete")),
        ]
        .into_iter()
        .enumerate()
        {
            let mut bad = r.clone();
            bad["requestId"] = json!(format!("payload-{index}"));
            bad["payload"][key] = field;
            assert_eq!(
                dispatch(&mut owner, &bad)["error"]["code"],
                "invalid_request"
            );
            assert_eq!(frozen(&owner), before);
        }
        let mut absent = r.clone();
        absent["requestId"] = json!("missing-stroke");
        absent["payload"]["strokeIds"] = json!(["absent"]);
        assert_eq!(dispatch(&mut owner, &absent)["error"]["code"], "not_found");
        assert_eq!(frozen(&owner), before);
    }
}

#[test]
fn copy_on_locked_layer_is_read_only_and_cut_refuses_before_publication() {
    let mut source = base(2);
    source["layers"][0]["locked"] = json!(true);
    let mut owner = owner_of(&source);
    let before = frozen(&owner);
    let copy = request(&owner, "locked-copy", "copy", "L0", 0, "motion", &["a"]);
    assert_eq!(dispatch(&mut owner, &copy)["ok"], true);
    assert_eq!(frozen(&owner), before);
    let cut = request(&owner, "locked-cut", "cut", "L0", 0, "motion", &["a"]);
    assert_eq!(dispatch(&mut owner, &cut)["error"]["code"], "unavailable");
    assert_eq!(frozen(&owner), before);
}

#[test]
fn empty_cut_and_copy_keep_redo_and_noop_receipts_return_explicit_null() {
    let mut owner = owner_of(&base(2));
    apply(&mut owner, "delete", &delete("L0", 0, "motion", &["b"])).unwrap();
    owner.undo(1).unwrap();
    let before = frozen(&owner);
    assert_eq!(owner.history_depths(), (0, 1));
    for action in ["copy", "cut"] {
        let r = request(
            &owner,
            &format!("empty-{action}"),
            action,
            "L0",
            5,
            "animation2d",
            &[],
        );
        let response = dispatch(&mut owner, &r);
        assert_eq!(response, receipt(&r, 2, false, Value::Null));
        assert_eq!(dispatch(&mut owner, &r), response);
        assert_eq!(frozen(&owner), before);
    }
    let copy = request(&owner, "copy-with-redo", "copy", "L0", 5, "motion", &["d"]);
    let expected = clipboard(&owner, "L0", 5, 3, &["d"]);
    assert_eq!(
        dispatch(&mut owner, &copy),
        receipt(&copy, 2, false, expected)
    );
    assert_eq!(frozen(&owner), before);
    owner.redo(2).unwrap();
    assert_eq!(owner.history_depths(), (1, 0));
}

#[test]
fn held_copy_reports_playhead_but_keeps_authored_source_and_cut_obeys_edit_mode() {
    for version in [1, 2] {
        for mode in ["animation2d", "motion"] {
            let mut owner = owner_of(&base(version));
            let before = bytes(&owner);
            let copy = request(&owner, "held-copy", "copy", "L0", 5, mode, &["d"]);
            let expected = clipboard(&owner, "L0", 5, 3, &["d"]);
            assert_eq!(
                dispatch(&mut owner, &copy),
                receipt(&copy, 0, false, expected.clone())
            );
            let cut = request(&owner, "held-cut", "cut", "L0", 5, mode, &["d"]);
            assert_eq!(dispatch(&mut owner, &cut), receipt(&cut, 1, true, expected));
            let after = value(&owner);
            let after_bytes = bytes(&owner);
            assert_eq!(strokes_at(&after, "L0", 0), ["a", "b", "c"]);
            if mode == "animation2d" {
                assert_eq!(strokes_at(&after, "L0", 3), ["a", "d"]);
                assert_eq!(strokes_at(&after, "L0", 5), ["a"]);
                assert_eq!(
                    after["layers"][0]["timing"]["keys"],
                    json!([{"frame":0},{"frame":3},{"frame":5}])
                );
            } else {
                assert_eq!(strokes_at(&after, "L0", 3), ["a"]);
                assert!(strokes_at(&after, "L0", 5).is_empty());
                assert_eq!(
                    after["layers"][0]["timing"]["keys"],
                    json!([{"frame":0},{"frame":3}])
                );
            }
            owner.undo(1).unwrap();
            assert_eq!(bytes(&owner), before);
            owner.redo(2).unwrap();
            assert_eq!(bytes(&owner), after_bytes);
        }
    }
}

// Independently construct the complete expected response from canonical source records, then
// tune only the legal request-id length. This covers the envelope, not merely the clip body.
// A record holds at most 256 segments, so the fixture copies as many complete records as fit (the first one short by `trim`) plus one whose
// segment count is tuned: a segment grows the reply by under 127 bytes, so one count lands it in the id-tuning window below.
fn bounded_fixture(action: &str, target_bytes: usize) -> (NativeObjectHistory, Value, Value) {
    let uid = "L".repeat(128);
    let build = |full: usize, trim: usize, count: usize| {
        let ids: Vec<String> = (0..=full).map(|n| format!("{}{n:03}", "s".repeat(125))).collect();
        let records: Vec<Value> = ids
            .iter()
            .enumerate()
            .map(|(n, stroke)| {
                let mut record = shape(&uid, stroke, 0, 0);
                let point = record["geometry"]["segments"][0].clone();
                let segments = if n == full { count } else { 256 - if n == 0 { trim } else { 0 } };
                record["geometry"]["segments"] = json!(vec![point; segments]);
                record
            })
            .collect();
        let source = document(1, vec![layer(&uid, "Long identity")], records);
        let owner = NativeObjectHistory::new(
            "I".repeat(128),
            decode_storage_project(source.to_string().as_bytes()).unwrap(),
        )
        .unwrap();
        let named: Vec<&str> = ids.iter().map(String::as_str).collect();
        let r = request(&owner, "r", action, &uid, 0, "motion", &named);
        let clip = clipboard(&owner, &uid, 0, 0, &named);
        let expected = receipt(&r, u64::from(action == "cut"), action == "cut", clip);
        let size = serde_json::to_vec(&expected).unwrap().len();
        (owner, r, expected, size)
    };
    let (none, one) = (build(0, 0, 2).3, build(1, 0, 2).3);
    // One record more than fits, then the first one gives back the segments that are too many.
    let full = (target_bytes - none).div_ceil(one - none);
    let (large, next) = (build(full, 0, 2).3, build(full, 0, 3).3);
    let segment = next - large;
    let trim = (large - target_bytes.min(large)).div_ceil(segment);
    let small = build(full, trim, 2).3;
    let count = 2 + (target_bytes - small) / segment;
    let (owner, mut r, mut expected, size) = build(full, trim, count);
    assert!(size <= target_bytes && target_bytes - size <= 127, "{size} of {target_bytes}");
    let id = "r".repeat(1 + target_bytes - size);
    r["requestId"] = json!(id);
    expected["requestId"] = r["requestId"].clone();
    assert_eq!(serde_json::to_vec(&expected).unwrap().len(), target_bytes);
    // No calls to the dispatcher or copy kernel were used to choose this oracle.
    assert_eq!(owner.content_revision(), 0);
    (owner, r, expected)
}

/// The shape clipboard returns its detached clip inline: a copy or cut reply may use the message budget (a refusal stays a compact 4096).
const SHAPE_CLIP_REPLY: usize = crate::request_receipts::frame_clipboard_transport::MESSAGE_BYTES;

#[test]
fn a_reply_of_the_whole_budget_succeeds_and_one_byte_more_refuses_before_cut_or_history_mutation() {
    for action in ["copy", "cut"] {
        let (mut owner, r, expected) = bounded_fixture(action, SHAPE_CLIP_REPLY);
        let response = dispatch(&mut owner, &r);
        assert_eq!(response, expected);
        assert_eq!(serde_json::to_vec(&response).unwrap().len(), SHAPE_CLIP_REPLY);
        assert_eq!(owner.content_revision(), u64::from(action == "cut"));
        let (mut owner, r, expected) = bounded_fixture(action, SHAPE_CLIP_REPLY + 1);
        assert_eq!(serde_json::to_vec(&expected).unwrap().len(), SHAPE_CLIP_REPLY + 1);
        let before = frozen(&owner);
        let snapshot = current(&owner).snapshot_id().to_string();
        let response = dispatch(&mut owner, &r);
        assert_eq!(response["error"]["code"], "invalid_request");
        assert!(serde_json::to_vec(&response).unwrap().len() <= 4096);
        assert_eq!(frozen(&owner), before);
        assert_eq!(current(&owner).snapshot_id(), snapshot);
        assert_eq!(
            dispatch(&mut owner, &r),
            response,
            "oversize refusal is retained exactly"
        );
        assert_eq!(frozen(&owner), before);
    }
}

#[test]
fn a_clip_over_the_old_4096_bytes_pastes_into_another_layer_and_frame_survives_reload_and_undo_redo() {
    // A hand-drawn shape: 60 distinct segments is far over the old 4096-byte envelope.
    let mut record = shape("L0", "big", 0, 0);
    record["geometry"]["segments"] = json!((0..60)
        .map(|n| {
            let t = f64::from(n);
            json!({"point":{"x":t * 1.2345678901234, "y":(t % 7.0) * 3.5432109876543},
                "handleIn":{"x":0.5123456789012, "y":-0.2512345678901},
                "handleOut":{"x":-0.5123456789012, "y":0.2512345678901}})
        })
        .collect::<Vec<_>>());
    let source = document(
        1,
        vec![layer("L0", "Hero"), layer("L1", "Side")],
        vec![record],
    );
    let mut owner = NativeObjectHistory::new(
        "instance-A",
        decode_storage_project(source.to_string().as_bytes()).unwrap(),
    )
    .unwrap();
    let before = bytes(&owner);
    let copy = request(&owner, "copy-big", "copy", "L0", 0, "animation2d", &["big"]);
    let reply = dispatch(&mut owner, &copy);
    let size = serde_json::to_vec(&reply).unwrap().len();
    assert!(size > 4096 && size <= SHAPE_CLIP_REPLY, "{size}");
    assert_eq!(reply["result"]["applied"], false);
    assert_eq!(bytes(&owner), before);
    assert_eq!((owner.content_revision(), owner.history_depths()), (0, (0, 0)));
    let mut paste = request(&owner, "paste-big", "paste", "L1", 2, "animation2d", &["big"]);
    paste["payload"] = json!({"command":"object.clipboard.paste","contextId":"scene-root",
        "layerUid":"L1","frame":2,"mode":"animation2d","clip":reply["result"]["clipboard"]});
    let asked = serde_json::to_vec(&paste).unwrap().len();
    assert!(asked > 4096 && asked <= SHAPE_CLIP_REPLY, "{asked}");
    let pasted = dispatch(&mut owner, &paste);
    assert_eq!(pasted["ok"], true, "{pasted}");
    assert_eq!(pasted["result"]["applied"], true);
    assert_eq!((owner.content_revision(), owner.history_depths()), (1, (1, 0)));
    // Another layer and frame: one fresh stroke, exactly in place (no 12 px nudge), the source untouched.
    let landed = strokes_at(&value(&owner), "L1", 2);
    assert_eq!(landed.len(), 1);
    assert_ne!(landed[0], "big");
    let original = record_at(&value(&owner), "L0", 0, "big");
    let copied = record_at(&value(&owner), "L1", 2, &landed[0]);
    assert_eq!(copied["geometry"]["segments"], original["geometry"]["segments"]);
    assert_eq!(strokes_at(&value(&owner), "L0", 0), ["big"]);
    // Save and reload: the encoded project decodes to the same bytes.
    let after = bytes(&owner);
    let reloaded = NativeObjectHistory::new(
        "instance-B",
        decode_storage_project(&after).unwrap(),
    )
    .unwrap();
    assert_eq!(bytes(&reloaded), after);
    assert_eq!(strokes_at(&value(&reloaded), "L1", 2), landed);
    // One undo entry, then redo.
    owner.undo(1).unwrap();
    assert_eq!(bytes(&owner), before);
    owner.redo(2).unwrap();
    assert_eq!(bytes(&owner), after);
}

#[cfg(feature = "project_media_codec")]
#[test]
fn clipboard_dispatch_preserves_project_reference_identity_and_metadata() {
    use crate::object_document::{ProjectEnvelope, ProjectMetadata, ProjectReferenceState};
    let hex="89504e470d0a1a0a0000000d494844520000000200000002080600000072b60d240000001a49444154789c63105432feef129ad6c050de319361d5ee33ff01378a07ad4ff3864d0000000049454e44ae426082";
    let png: Vec<u8> = hex
        .as_bytes()
        .chunks_exact(2)
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
        .collect();
    let drawing = decode_storage_project(base(2).to_string().as_bytes()).unwrap();
    let project =
        ProjectEnvelope::no_media(ProjectMetadata::new(320, 180, 29.97).unwrap(), drawing)
            .with_reference(
                ProjectReferenceState::admitted_still(
                    "source-ref".into(),
                    "plate.png".into(),
                    false,
                    0.5,
                    -7,
                    png,
                    1024,
                )
                .unwrap(),
            );
    let mut owner =
        NativeObjectHistory::from_admitted_project("clipboard-reference", project).unwrap();
    let saved = |owner: &NativeObjectHistory| -> Value {
        serde_json::from_slice(&current(owner).serialize_project_file().unwrap()).unwrap()
    };
    let before = saved(&owner);
    for action in ["copy", "cut"] {
        let r = request(&owner, action, action, "L0", 0, "motion", &["b"]);
        assert_eq!(dispatch(&mut owner, &r)["ok"], true);
        let mut after = saved(&owner);
        after["drawing"] = before["drawing"].clone();
        assert_eq!(
            after, before,
            "{action} must preserve exact reference bytes, identity and metadata"
        );
    }
    owner.undo(1).unwrap();
    assert_eq!(saved(&owner), before);
}

#[test]
fn cut_then_paste_preserves_authored_effect_presence_after_the_source_is_gone() {
    for effects in [
        None,
        Some(Value::Null),
        Some(json!([])),
        Some(json!([{"type":"blur","enabled":false,"p1":null,"p2":0,"keys":null}])),
    ] {
        let mut source = base(2);
        if let Some(effects) = effects {
            source["objects"][1]["effects"] = effects;
        }
        let mut owner = owner_of(&source);
        let before = bytes(&owner);
        let expected = record_at(&value(&owner), "L0", 0, "b");
        let cut = request(&owner, "effect-cut", "cut", "L0", 0, "motion", &["b"]);
        let response = dispatch(&mut owner, &cut);
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["clipboard"]["records"][0], expected);
        let paste = json!({"apiVersion":2,"requestId":"effect-paste","instanceId":owner.instance_id(),"documentId":owner.document_id(),
            "expectedRevision":1,"operation":"command.document.object.clipboard.paste",
            "payload":{"command":"object.clipboard.paste","contextId":"scene-root","layerUid":"L1","frame":0,"mode":"motion","clip":response["result"]["clipboard"]}});
        assert_eq!(dispatch(&mut owner, &paste)["ok"], true);
        let restored = record_at(&value(&owner), "L1", 0, "native-stroke:2:0");
        assert_eq!(restored.get("effects"), expected.get("effects"));
        owner.undo(2).unwrap();
        owner.undo(3).unwrap();
        assert_eq!(bytes(&owner), before);
    }
}
