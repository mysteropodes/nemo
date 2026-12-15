//! #2371 Review view, slice 2: a native edit stamps the current profile on the records it writes, as the baseline does.
//! `tagOwner` (origin/main tools.js:1978-2001) writes ownerId/ownerName/ownerColor on what a Pen continuation finalizes;
//! `forkIfForeignOwner` (tools.js:2042-2066) without a team folder makes a moved stroke that another profile owns this
//! profile's, and leaves an unowned stroke, one already this profile's and a review ghost alone. Undo and reopen keep it.
use super::super::support::*;
use serde_json::{json, Value};

const ANA: &str = "u_ana";
fn ana() -> Value {
    json!({"ownerId": ANA, "ownerName": "Ana", "ownerColor": "#4a9eff"})
}
fn owned(stroke: &str, review: Value) -> Value {
    let mut record = record_at("A", "L1", 0, stroke);
    if !review.is_null() {
        record["vectorExt"] = json!({ "review": review });
    }
    record
}
fn moved(ids: &[&str], rule: &str) -> Value {
    let ops: Vec<Value> = ids.iter().map(|id| json!({"op":"reshape","stableTarget":target("L1", 0, id),"matrix":[1,0,0,1,10,5]})).collect();
    json!({"command":"object.vector.batch","ops":ops,"owner":ana(),"ownerRule":rule})
}
fn review_of(owner: &crate::history::NativeObjectHistory, id: &str) -> Value {
    objects(&state(owner)).iter().find(|r| r["target"]["strokeId"] == id).unwrap()["vectorExt"]["review"].clone()
}

#[test]
fn a_moved_stroke_of_another_profile_becomes_this_one_and_undo_restores_it() {
    let bo = json!({"ownerId": "u_bo", "ownerName": "Bo", "ownerColor": "#ff8800", "revisionParentId": "st_0"});
    let ghost = json!({"ownerId": "u_bo", "isRevisionGhost": true, "preRevisionOpacity": 1});
    let mine = json!({"ownerId": ANA, "ownerName": "Old name"});
    let objects = vec![owned("s-bo", bo.clone()), owned("s-none", Value::Null), owned("s-ghost", ghost.clone()), owned("s-mine", mine.clone())];
    let mut owner = owner_of(&document(2, objects, None));
    let before = bytes(&owner);
    let response = send(&mut owner, "move", moved(&["s-bo", "s-none", "s-ghost", "s-mine"], "reclaim"));
    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(owner.history_depths(), (1, 0), "the move and the takeover are one entry");
    let mut taken = ana();
    taken["revisionParentId"] = json!("st_0");
    assert_eq!(review_of(&owner, "s-bo"), taken, "the owner tags are replaced; the revision link stays");
    assert_eq!(review_of(&owner, "s-none"), Value::Null, "an unowned stroke stays unowned");
    assert_eq!(review_of(&owner, "s-ghost"), ghost, "a ghost is never taken over");
    assert_eq!(review_of(&owner, "s-mine"), mine, "a stroke already this profile's is left as it is");
    let edited = bytes(&owner);
    assert_eq!(state(&owner_of(&state(&owner))), state(&owner), "the saved document reopens with the tags");
    owner.undo(1).unwrap();
    assert_eq!(bytes(&owner), before, "one undo restores Bo's ownership and the place");
    owner.redo(2).unwrap();
    assert_eq!(bytes(&owner), edited);
}

#[test]
fn a_pen_continuation_stamps_even_an_unowned_stroke() {
    let mut owner = owner_of(&document(2, vec![owned("s-none", Value::Null), owned("s-bo", json!({"ownerId": "u_bo"}))], None));
    let response = send(&mut owner, "stamp", moved(&["s-none", "s-bo"], "stamp"));
    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(review_of(&owner, "s-none"), ana());
    assert_eq!(review_of(&owner, "s-bo"), ana());
    // A name or colour the profile lacks is absent, as serP drops an empty one.
    let mut fresh = owner_of(&document(2, vec![owned("s-x", json!({"ownerId": "u_bo", "ownerName": "Bo"}))], None));
    let mut payload = moved(&["s-x"], "stamp");
    payload["owner"] = json!({"ownerId": ANA});
    assert_eq!(send(&mut fresh, "bare", payload)["ok"], true);
    assert_eq!(review_of(&fresh, "s-x"), json!({"ownerId": ANA}));
}

#[test]
fn a_batch_without_an_owner_is_unchanged_and_a_malformed_owner_is_refused() {
    let mut owner = owner_of(&document(2, vec![owned("s-bo", json!({"ownerId": "u_bo"}))], None));
    let mut plain = moved(&["s-bo"], "reclaim");
    plain.as_object_mut().unwrap().remove("owner");
    plain.as_object_mut().unwrap().remove("ownerRule");
    assert_eq!(send(&mut owner, "plain", plain)["ok"], true);
    assert_eq!(review_of(&owner, "s-bo"), json!({"ownerId": "u_bo"}), "no profile named, nothing stamped");
    let long = "x".repeat(1025);
    for (name, owner_value, rule) in [
        ("no-rule", ana(), Value::Null),
        ("bad-rule", ana(), json!("fork")),
        ("empty-id", json!({"ownerId": ""}), json!("stamp")),
        ("no-id", json!({"ownerName": "Ana"}), json!("stamp")),
        ("long-name", json!({"ownerId": ANA, "ownerName": long}), json!("stamp")),
        ("extra", json!({"ownerId": ANA, "role": "supervisor"}), json!("stamp")),
    ] {
        let mut payload = moved(&["s-bo"], "stamp");
        payload["owner"] = owner_value;
        if rule.is_null() {
            payload.as_object_mut().unwrap().remove("ownerRule");
        } else {
            payload["ownerRule"] = rule;
        }
        assert_eq!(send(&mut owner, name, payload)["ok"], false, "{name} is refused");
    }
    let mut create_owned = create(record_at("A", "L1", 0, ""));
    create_owned["owner"] = ana();
    create_owned["ownerRule"] = json!("stamp");
    assert_eq!(send(&mut owner, "create", create_owned)["ok"], false, "the owner members belong to the batch only");
    assert_eq!(review_of(&owner, "s-bo"), json!({"ownerId": "u_bo"}));
}
