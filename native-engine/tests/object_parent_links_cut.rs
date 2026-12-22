//! The frame drawn without the parent links no join can draw (`render_vector_eval_links.rs`): it survives undo and redo, holds for
//! chains of any kind of layer, is judged once per layer, and is the frame the parent and grouping commands measure.
use super::fixture::{Doc, Drawn, Point, MOVED, POSED};
use super::{assert_points, brushed, centre, grid, inked_later, link};
use crate::history::NativeObjectHistory;
use crate::object_frame_packet::solo_view;
use crate::object_snapshot::object_parent_pivot_read::{layer_ancestor_affine, layers_world_union};
use serde_json::json;

fn rename(owner: &mut NativeObjectHistory, name: &str) {
    let payload = json!({"command":"object.layer.rename","layerUid":"D","name":name}).to_string();
    let plan = owner.prepare_layer_rename_json(payload.as_bytes()).unwrap();
    owner.commit_layer_lifecycle(plan).unwrap();
}

/// Undo and redo publish a stored value again under a new content revision: its frame carries the pins of that revision.
#[test]
fn a_page_with_a_cut_link_draws_after_an_edit_an_undo_and_a_redo() {
    let page = || Doc::of(&[("C", "vector", Some("P")), ("P", "vector", None), ("D", "vector", None)]);
    for (what, doc) in [("C inked later", inked_later(page().pose("P", &POSED), "C")), ("P inked later", inked_later(page(), "P")),
        ("C brushed", brushed(page().pose("P", &POSED), "C")), ("P brushed", brushed(page(), "P"))]
    {
        let mut owner = doc.owner();
        // The brush runtime draws bitmap ink, not this scene join: what matters there is the frame packet.
        let ink = what.ends_with("brushed");
        let points = |owner: &NativeObjectHistory, step: &str| match Drawn::of(owner) {
            Ok(drawn) => {
                assert_eq!(drawn.packet.snapshot().content_revision(), owner.content_revision(), "{what}, {step}");
                (0..3).flat_map(|layer| drawn.points(layer)).collect()
            }
            Err(e) if ink && !e.starts_with("packet") => Vec::new(),
            Err(e) => panic!("{what}, {step}: {e}"),
        };
        let first: Vec<Point> = points(&owner, "opened");
        for round in 0..2 {
            rename(&mut owner, &format!("other{round}"));
            assert_points(what, &points(&owner, "renamed"), &first);
            owner.undo(owner.content_revision()).unwrap();
            assert_points(what, &points(&owner, "undone"), &first);
            owner.redo(owner.content_revision()).unwrap();
            assert_points(what, &points(&owner, "redone"), &first);
        }
    }
}

/// A layer follows at most 64 parents, whatever the chain is made of; the link past that is cut and the page stays drawn.
#[test]
fn a_chain_past_the_limit_is_cut_for_every_kind_of_layer() {
    for kind in ["vector", "mask+vector", "null", "folder", "empty", "guide", "image", "text", "component", "imagecomponent", "copied"] {
        let uids: Vec<String> = (0..68).map(|n| format!("L{n}")).collect();
        let mut spec: Vec<(&str, &str, Option<&str>)> = (0..68).map(|n| (uids[n].as_str(), kind, n.checked_sub(1).map(|p| uids[p].as_str()))).collect();
        spec.push(("last", "vector", Some("L62")));
        spec.push(("past", "vector", Some("L64")));
        let rest = Doc::of(&spec).draw().unwrap_or_else(|e| panic!("{kind}, at rest: {e}"));
        let drawn = Doc::of(&spec).pose("L0", &MOVED).draw().unwrap_or_else(|e| panic!("{kind}: {e}"));
        let origin = centre(&rest, 0, kind);
        for (layer, follows) in [(1, true), (64, true), (65, false), (67, false), (68, true), (69, false)] {
            if layer < 68 && !super::draws(kind) {
                continue;
            }
            let want: Vec<Point> = rest.points(layer).into_iter().map(|p| if follows { MOVED.apply(origin, p) } else { p }).collect();
            assert_points(&format!("{kind}, layer {layer}"), &drawn.points(layer), &want);
        }
    }
}

#[test]
fn many_long_chains_are_cut_where_each_one_needs_it() {
    let names: Vec<[String; 50]> = (0..20).map(|chain| std::array::from_fn(|n| format!("c{chain}n{n}"))).collect();
    let mut spec: Vec<(&str, &str, Option<&str>)> = Vec::new();
    for chain in &names {
        spec.extend((0..50).map(|n| (chain[n].as_str(), "vector", n.checked_sub(1).map(|p| chain[p].as_str()))));
    }
    let doc = |posed: bool| {
        let doc = inked_later(Doc::of(&spec), "c3n10");
        if posed { doc.pose("c3n0", &MOVED).pose("c4n0", &MOVED) } else { doc }
    };
    let (rest, drawn) = (doc(false).draw().unwrap(), doc(true).draw().unwrap());
    for (layer, moves) in [(149, false), (159, true), (160, false), (199, false), (200, true), (249, true)] {
        let want: Vec<Point> = rest.points(layer).into_iter().map(|p| if moves { [p[0] + 50., p[1] - 10.] } else { p }).collect();
        assert_points(&format!("layer {layer}"), &drawn.points(layer), &want);
    }
}

/// The cut link moved nothing on screen: taking it off writes no Motion and nothing moves.
#[test]
fn a_cut_link_can_be_removed() {
    for uid in ["C", "P"] {
        let doc = inked_later(Doc::of(&[("C", "vector", Some("P")), ("P", "vector", None)]), uid);
        let doc = if uid == "C" { doc.pose("P", &POSED) } else { doc };
        let mut owner = doc.owner();
        let before = Drawn::of(&owner).unwrap().points(0);
        let payload = json!({"command":"object.layer.parent.set","contextId":"scene-root","layerUid":"C","parentLayerUid":null,"frame":0});
        let plan = owner.prepare_layer_parent_json(payload.to_string().as_bytes()).unwrap_or_else(|e| panic!("{uid}: {e:?}"));
        owner.commit_layer_lifecycle(plan).unwrap();
        let pin = owner.acquire_snapshot(owner.content_revision()).unwrap();
        let holders = pin.document().property_holders().unwrap_or(&[]);
        assert!(holders.iter().all(|h| h.target().layer_uid() != "C"), "{uid}");
        assert_points(uid, &Drawn::of(&owner).unwrap().points(0), &before);
    }
}

/// A Null or folder put around the layer is centred on what the page shows of it.
#[test]
fn a_group_is_centred_on_the_layer_as_it_is_drawn() {
    let page = |parent| inked_later(Doc::of(&[("C", "vector", parent), ("P", "vector", None)]).pose("P", &POSED), "C");
    let union = |doc: &Doc| {
        let owner = doc.owner();
        layers_world_union(&owner.acquire_snapshot(0).unwrap(), "scene-root", &["C"], 0).unwrap()
    };
    assert_eq!(union(&page(Some("P"))), union(&page(None)));
}

/// A placed component or a duplicated layer whose parent cannot pose it is drawn where it stands, although nothing has Motion.
#[test]
fn a_component_or_copies_linked_to_a_layer_that_cannot_pose_them_are_drawn_where_they_stand() {
    for child in ["component", "copied"] {
        let page = |parent| inked_later(Doc::of(&[("C", child, parent), ("P", "vector", None)]), "P");
        let drawn = page(Some("P")).draw().unwrap_or_else(|e| panic!("{child}: {e}"));
        assert_points(child, &drawn.points(0), &page(None).draw().unwrap().points(0));
        assert_eq!(page(Some("P")).box_affine(), Err("the frame is drawn without this parent link"), "{child}");
        assert!(link(&page(None)).is_err(), "{child}");
    }
}

/// The page's undrawable link costs that link there too, not the component one enters.
#[test]
fn a_component_entered_from_a_page_with_a_cut_link_draws() {
    let page = |parent| Doc::of(&[("X", "vector", parent), ("Y", "vector", None), ("D", "vector", None), ("K", "component", None)]);
    let entered = |owner: &NativeObjectHistory, step: &str| {
        Drawn::in_context(owner, "symbolK").unwrap_or_else(|e| panic!("{step}: {e}")).points(0)
    };
    let want = entered(&page(None).owner(), "no link");
    assert!(!want.is_empty());
    for (what, doc) in [("Y inked later", inked_later(page(Some("Y")), "Y")), ("X inked later", inked_later(page(Some("Y")).pose("Y", &POSED), "X"))] {
        let mut owner = doc.owner();
        assert_points(what, &entered(&owner, what), &want);
        rename(&mut owner, "other");
        assert_points(what, &entered(&owner, "renamed"), &want);
        owner.undo(owner.content_revision()).unwrap();
        assert_points(what, &entered(&owner, "undone"), &want);
        owner.redo(owner.content_revision()).unwrap();
        assert_points(what, &entered(&owner, "redone"), &want);
    }
}

/// A Solo hides layers without a new revision: what a frame drawn under it found out does not hold once it is off.
#[test]
fn a_page_with_a_cut_link_draws_under_a_solo_and_after_it() {
    let page = || Doc::of(&[("C", "vector", Some("P")), ("P", "vector", None), ("D", "vector", None)]);
    for (what, doc) in [("C inked later", inked_later(page().pose("P", &POSED), "C")), ("P inked later", inked_later(page(), "P"))] {
        let want = doc.draw().unwrap();
        let mut owner = doc.owner();
        for round in 0..2 {
            {
                let _solo = solo_view::enter("scene-root", &["D".to_owned()]);
                let drawn = Drawn::of(&owner).unwrap_or_else(|e| panic!("{what}, soloed: {e}"));
                assert!(drawn.points(0).is_empty() && drawn.points(1).is_empty(), "{what}: only D is shown");
                assert_points(what, &drawn.points(2), &want.points(2));
            }
            let pin = owner.acquire_snapshot(owner.content_revision()).unwrap();
            let boxed = layer_ancestor_affine(&pin, "scene-root", "C", 0);
            assert_eq!(boxed, Err("the frame is drawn without this parent link"), "{what}");
            let drawn = Drawn::of(&owner).unwrap_or_else(|e| panic!("{what}, Solo off: {e}"));
            for layer in 0..3 {
                assert_points(what, &drawn.points(layer), &want.points(layer));
            }
            rename(&mut owner, &format!("other{round}"));
        }
    }
}

/// A Solo shows a layer whose eye is off: a page it cannot draw comes back when it is off.
#[test]
fn a_page_undrawn_under_a_solo_draws_once_it_is_off() {
    let mut doc = brushed(Doc::of(&[("C", "vector", None), ("H", "vector", None)]), "H");
    doc.layers[1]["visible"] = json!(false);
    doc.layers[1]["threeD"] = json!(true);
    let owner = doc.owner();
    for _ in 0..2 {
        {
            let _solo = solo_view::enter("scene-root", &["H".to_owned()]);
            assert!(Drawn::of(&owner).is_err_and(|e| e.starts_with("packet")), "ink in 3D");
        }
        assert_eq!(Drawn::of(&owner).unwrap().points(0).len(), doc.draw().unwrap().points(0).len());
    }
}

/// Only the pose of a link is left out: the layer stays in its folder, so the folder's eye, Solo, time range and place in the
/// stack hold for it as they do for a member that can be linked.
#[test]
fn a_member_whose_link_is_cut_stays_in_its_folder() {
    let page = |child: &str, change: &str| {
        let mut doc = Doc::of(&[("C", child, Some("F")), ("Z", "vector", None), ("F", "folder", Some("G")), ("G", "folder", None)]);
        let range = json!({"inPoint":3,"outPoint":4});
        match change {
            "F hidden" => doc.layers[2]["visible"] = json!(false),
            "F out of range" => doc.layers[2]["range"] = range,
            "G hidden" => doc.layers[3]["visible"] = json!(false),
            "G out of range" => doc.layers[3]["range"] = range,
            _ => {}
        }
        doc
    };
    let cases = [
        ("shown", None, 0, true), ("F hidden", None, 0, false), ("F out of range", None, 0, false), ("F out of range", None, 3, true),
        ("G out of range", None, 0, false), ("G out of range", None, 3, true), ("G hidden", None, 0, true),
        ("F soloed", Some("F"), 0, true), ("F hidden", Some("F"), 0, true), ("Z soloed", Some("Z"), 0, false), ("G soloed", Some("G"), 0, false),
    ];
    type Change = fn(Doc, &str) -> Doc;
    let copied: Change = |mut doc, uid| {
        doc.duplicators.push(grid(uid));
        doc
    };
    let members: [(&str, &str, Option<(Change, &str)>); 7] = [
        ("plain", "vector", None), ("copied", "vector", Some((copied, "C"))), ("inked", "vector", Some((brushed, "C"))),
        ("inked later", "vector", Some((inked_later, "C"))),
        ("in a copied folder", "vector", Some((copied, "F"))),
        ("component", "component", None), ("component in a copied folder", "component", Some((copied, "F"))),
    ];
    for (member, child, cut) in members {
        for (change, solo, frame, want) in cases {
            let doc = page(child, change);
            let owner = match cut { Some((cut, uid)) => cut(doc, uid), None => doc }.owner();
            let _solo = solo.map(|uid: &str| solo_view::enter("scene-root", &[uid.to_owned()]));
            assert_eq!(Drawn::shows(&owner, "scene-root", frame, 0), want, "{member}, {change}, solo {solo:?}, frame {frame}");
        }
    }
    let ranks = |doc: Doc| crate::object_render_scene::folder_ranks(&doc.draw().unwrap().packet);
    let plain = ranks(page("vector", "shown"));
    assert!(plain.as_ref().is_some_and(|ranks| ranks[&0].0 == 2), "painted at the folder's place: {plain:?}");
    assert_eq!(ranks(copied(page("vector", "shown"), "C")), plain);
    assert_eq!(ranks(inked_later(page("vector", "shown"), "C")), plain);
}

/// The page's linked copies and a Solo inside an entered component do not touch each other.
#[test]
fn a_component_and_its_solo_draw_beside_linked_copies() {
    let page = |parent| {
        let mut doc = Doc::of(&[("C", "copied", parent), ("P", "vector", None), ("K", "component", None)]).pose("P", &POSED);
        let (inner, order) = (&mut doc.components[0], &mut doc.contexts[0]);
        for (list, member) in [("layers", "layerUid"), ("objects", "target")] {
            let mut second = inner[list][0].clone();
            if member == "target" { second["target"]["layerUid"] = json!("second") } else { second["layerUid"] = json!("second") }
            inner[list].as_array_mut().unwrap().push(second);
        }
        order["layers"].as_array_mut().unwrap().push(json!({"layerUid":"second","naturalPosition":1,"order":{}}));
        order["scopes"][0]["elements"].as_array_mut().unwrap().push(json!({"layerUid":"second","strokeId":"ink","naturalPosition":0,"order":{}}));
        doc
    };
    let doc = page(Some("P"));
    let (owner, free) = (doc.owner(), page(None).owner());
    let want = Drawn::of(&owner).unwrap().points(0);
    assert!(want.len() > 4 && want != Drawn::of(&free).unwrap().points(0), "the copies follow P");
    let inside = Drawn::in_context(&free, "symbolK").unwrap();
    for solo in [None, Some("inner"), Some("second"), None] {
        {
            let _solo = solo.map(|uid: &str| solo_view::enter("symbolK", &[uid.to_owned()]));
            let drawn = Drawn::in_context(&owner, "symbolK").unwrap_or_else(|e| panic!("solo {solo:?}: {e}"));
            for (layer, uid) in ["inner", "second"].into_iter().enumerate() {
                let shown = solo.is_none_or(|solo| solo == uid);
                let want = if shown { inside.points(layer) } else { Vec::new() };
                assert_points(uid, &drawn.points(layer), &want);
            }
            // The Solo belongs to the component: the page keeps all its layers.
            assert_points("page under the Solo", &Drawn::of(&owner).unwrap().points(0), &want);
        }
        assert_points("page", &Drawn::of(&owner).unwrap().points(0), &want);
    }
}
