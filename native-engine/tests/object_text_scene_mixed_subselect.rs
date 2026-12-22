//! #2372: Select and Direct Select work on a layer that holds vectors together with text or images.
use super::*;
#[path = "object_vector_edit_support.rs"]
#[allow(dead_code)]
mod edit_support;

/// `drawing()` (a vector, a text block and an image on `L0`) with a plain editable vector record in place of its vector.
fn mixed() -> Value {
    let mut d = drawing();
    d["objects"][0] = edit_support::record_at("A", "L0", 0, "vector");
    d
}

/// One page of the subselect view (the hit-test listing, or the editable one) of the layer `L0` of `doc`.
fn view(doc: &Value, hit_test: bool) -> Result<Value, &'static str> {
    view_of(&owner(doc), hit_test, None)
}
/// The same page read from `owner`'s head, optionally while a vertex `preview` of one of its records is in flight.
fn view_of(owner: &NativeObjectHistory, hit_test: bool, preview: Option<&Value>) -> Result<Value, &'static str> {
    let mut form = json!({"limit":8});
    if let Some(preview) = preview {
        form["preview"] = preview.clone();
    }
    let response = page_of(owner, hit_test, form)?;
    assert_eq!(response["ok"], true, "{response}");
    Ok(response["result"].clone())
}
/// The whole answer to one page of that view: `form` names its limit, and its cursor, preview or outlines when it has one.
fn page_of(owner: &NativeObjectHistory, hit_test: bool, form: Value) -> Result<Value, &'static str> {
    let snapshot = support::head(owner);
    let p = plan(&snapshot, 0);
    let witness = prepare_object_viewport_composition(&p, &selector(&snapshot, 0), None).unwrap();
    let projection = witness
        .subselect_read_projection("L0", form.get("preview"), hit_test)?
        .with_presentation("native-work-1".into(), 1)
        .unwrap();
    let mut v = json!({"kind":"subselect","contextId":"scene-root","layerUid":"L0","frame":0,
        "workId":"native-work-1","viewGeneration":1,"cursor":0});
    if hit_test {
        v["hitTest"] = json!(true);
    }
    v.as_object_mut().unwrap().extend(form.as_object().unwrap().clone());
    let request = json!({"apiVersion":2,"requestId":"mixed","instanceId":snapshot.instance_id(),"documentId":snapshot.document_id(),
        "operation":"query.document.object","payload":{"atRevision":snapshot.content_revision(),
        "documentSnapshotId":snapshot.snapshot_id(),"view":v}});
    let response = snapshot
        .dispatch_with_subselect_view(serde_json::from_value(request).unwrap(), Ok(&projection))
        .unwrap();
    Ok(serde_json::to_value(response).unwrap())
}
/// The per-item geometry page `readPresentedStrokes` (hit test) or `readSubselect` (editable) fetches for one record.
fn geometry(doc: &Value, stroke: &str, hit_test: bool) -> Value {
    let owner = owner(doc);
    let snapshot = support::head(&owner);
    let mut page = json!({"cursor":0,"limit":16});
    if hit_test {
        page["hitTest"] = json!(true);
    }
    let request = json!({"apiVersion":2,"requestId":"geometry","instanceId":snapshot.instance_id(),"documentId":snapshot.document_id(),
        "operation":"query.document.object","payload":{"atRevision":snapshot.content_revision(),
        "documentSnapshotId":snapshot.snapshot_id(),"stableTarget":support::target("L0", stroke),"subselect":page}});
    serde_json::to_value(snapshot.dispatch(serde_json::from_value(request).unwrap()).unwrap()).unwrap()
}
fn without(doc: &Value, kind: &str) -> Value {
    let mut d = doc.clone();
    d["items"].as_object_mut().unwrap().remove(kind);
    let drop = if kind == "text" { "text" } else { "image" };
    let elements = d["compositionOrder"]["contexts"][0]["scopes"][0]["elements"].as_array_mut().unwrap();
    elements.retain(|e| e["strokeId"] != drop);
    for (i, e) in elements.iter_mut().enumerate() {
        e["naturalPosition"] = json!(i);
    }
    d
}
fn strokes(items: &Value) -> Vec<&str> {
    items["items"].as_array().unwrap().iter().map(|i| i["stableTarget"]["strokeId"].as_str().unwrap()).collect()
}

#[test]
fn a_vector_text_image_layer_lists_and_pages_its_vector_geometry_for_select() {
    for doc in [mixed(), without(&mixed(), "text"), without(&mixed(), "raster")] {
        let listing = view(&doc, true).unwrap();
        let vector = &listing["items"][0];
        assert_eq!(vector["stableTarget"]["strokeId"], "vector", "{listing}");
        let page = geometry(&doc, "vector", true);
        assert_eq!(page["ok"], true, "{page}");
        let s = &page["result"]["subselect"];
        assert_eq!(s["hitTest"], true);
        assert_eq!(s["total"], vector["count"], "the geometry agrees with the listing's count");
        assert_eq!(s["closed"], vector["closed"], "and with its closed flag");
    }
}
#[test]
fn the_editable_listing_of_a_mixed_layer_carries_only_its_vectors_with_the_hit_listings_pose() {
    for doc in [mixed(), without(&mixed(), "text"), without(&mixed(), "raster")] {
        let hit = view(&doc, true).unwrap();
        let editable = view(&doc, false).unwrap();
        assert_eq!(strokes(&editable), ["vector"], "the image and the text block are never listed for vertex editing: {editable}");
        let (h, e) = (&hit["items"][0], &editable["items"][0]);
        assert_eq!(h["matrix"], e["matrix"], "the listing and the geometry share one pose");
        assert_eq!((h["closed"].clone(), h["count"].clone()), (e["closed"].clone(), e["count"].clone()));
        let page = geometry(&doc, "vector", false);
        assert_eq!(page["ok"], true, "the editable geometry page reads the vector: {page}");
        assert_eq!(page["result"]["subselect"]["total"], e["count"]);
    }
}
#[test]
fn a_layer_with_only_images_or_text_keeps_the_editable_listing_refusal() {
    let only_items = {
        let mut d = mixed();
        d["objects"] = json!([]);
        let elements = d["compositionOrder"]["contexts"][0]["scopes"][0]["elements"].as_array_mut().unwrap();
        elements.retain(|e| e["strokeId"] != "vector");
        for (i, e) in elements.iter_mut().enumerate() {
            e["naturalPosition"] = json!(i);
        }
        d
    };
    for doc in [only_items.clone(), without(&only_items, "text"), without(&only_items, "raster")] {
        assert_eq!(view(&doc, false), Err("Subselect requires a complete native vector layer"));
        assert!(view(&doc, true).is_ok(), "the hit-test listing still lists the images and text");
    }
}
#[test]
fn the_editable_read_and_edit_of_the_raster_and_text_items_stay_refused() {
    let doc = mixed();
    for stroke in ["image", "text"] {
        for hit_test in [false] {
            let page = geometry(&doc, stroke, hit_test);
            assert_eq!(page["ok"], false, "{stroke}: {page}");
        }
        let mut owner = owner(&doc);
        let before = owner.content_revision();
        let request = json!({"apiVersion":2,"requestId":"edit","instanceId":owner.instance_id(),"documentId":owner.document_id(),
            "expectedRevision":before,"operation":"command.document.object.subselect.edit","payload":{"command":"object.subselect.edit",
            "stableTarget":support::target("L0", stroke),"intent":{"kind":"move","indices":[0],"delta":[3,4]}}});
        let response = owner.try_dispatch_object_command(&serde_json::from_value(request).unwrap());
        assert!(!matches!(&response, Ok(Some(r)) if r.ok), "{stroke}: a vertex edit of an item that has no vertices is refused");
        assert_eq!(owner.content_revision(), before);
        assert_eq!(owner.history_depths(), (0, 0));
    }
}
#[test]
fn a_subselect_move_of_the_vector_in_a_mixed_layer_is_one_history_entry() {
    let mut owner = owner(&mixed());
    let before = owner.content_revision();
    let first = |o: &crate::history::NativeObjectHistory| support::head(o).document().objects.iter().find(|r| r.target.stroke_id == "vector").unwrap().geometry.segments[0].point.x.as_f64().unwrap();
    let x0 = first(&owner);
    let request = json!({"apiVersion":2,"requestId":"edit","instanceId":owner.instance_id(),"documentId":owner.document_id(),
        "expectedRevision":before,"operation":"command.document.object.subselect.edit","payload":{"command":"object.subselect.edit",
        "stableTarget":support::target("L0", "vector"),"intent":{"kind":"move","indices":[0],"delta":[3,4]}}});
    let response = owner
        .try_dispatch_object_command(&serde_json::from_value(request).unwrap())
        .unwrap()
        .unwrap();
    let response = serde_json::to_value(response).unwrap();
    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(response["result"], json!({"applied":true,"historyEntriesAdded":1}));
    assert_eq!(owner.history_depths(), (1, 0));
    assert!((first(&owner) - x0 - 3.0).abs() < 1e-9, "the vertex moved by the delta");
}
#[test]
fn a_vertex_preview_on_a_rotated_mixed_layer_poses_like_the_committed_edit() {
    // The layer rotates about the centre of everything it paints, so moving a vertex outward moves that pivot: the preview's
    // listing must re-derive it from the edited geometry, or the shape jumps when the drag is released.
    let mut doc = mixed();
    doc["propertyHolders"] = json!([{"target":{"contextId":"scene-root","layerUid":"L0"},"properties":[{"property":"rotation","static":[30]}]}]);
    let intent = json!({"kind":"move","indices":[0],"delta":[400,300]});
    let preview = json!({"stableTarget":support::target("L0", "vector"),"intent":intent});
    let mut owner = owner(&doc);
    let before = view_of(&owner, false, None).unwrap()["items"][0]["matrix"].clone();
    let during = view_of(&owner, false, Some(&preview)).unwrap()["items"][0]["matrix"].clone();
    let request = json!({"apiVersion":2,"requestId":"edit","instanceId":owner.instance_id(),"documentId":owner.document_id(),
        "expectedRevision":owner.content_revision(),"operation":"command.document.object.subselect.edit",
        "payload":{"command":"object.subselect.edit","stableTarget":support::target("L0", "vector"),"intent":intent}});
    let response = owner.try_dispatch_object_command(&serde_json::from_value(request).unwrap()).unwrap().unwrap();
    let response = serde_json::to_value(response).unwrap();
    assert_eq!(response["ok"], true, "{response}");
    let after = view_of(&owner, false, None).unwrap()["items"][0]["matrix"].clone();
    let m = |v: &Value| v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>();
    let far = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
    assert!(far(&m(&before), &m(&after)) > 1.0, "the edit moves the layer pivot: {before} -> {after}");
    assert!(far(&m(&during), &m(&after)) < 1e-6, "the preview poses like the committed edit: {during} vs {after}");
}


/// A pressure stroke that is also a Fill Brush shape: a record whose centreline Direct Select refuses to edit (#2356).
fn uneditable_record(stroke: &str) -> Value {
    let mut r = edit_support::record_at("A", "L0", 0, stroke);
    let centre = |x: f64, w: f64| json!({"point":{"x":x,"y":0.0},"handleIn":{"x":0.0,"y":0.0},"handleOut":{"x":0.0,"y":0.0},"width":w});
    r["vector"]["stroke"] = Value::Null;
    r["vector"]["hasRealStroke"] = json!(false);
    r["fill"] = json!({"kind":"solid","r":1,"g":0,"b":0,"a":1});
    r["vectorExt"] = json!({"pressure":{"centerSegments":[centre(0.0, 3.0), centre(40.0, 8.0), centre(80.0, 4.0)],
        "widthProfile":[{"t":0,"width":2},{"t":1,"width":1}],"strokeProfile":"bulge","profileBase":8},"isFillShape":true});
    r
}
/// `doc` with the non-editable record `brush` appended to layer `L0` (or standing alone there, when `only`); `plain` also
/// drops the layer's text and image so the layer holds vector records only.
fn with_uneditable(doc: &Value, only: bool, plain: bool) -> Value {
    let mut d = if plain {
        let mut d = without(&without(doc, "text"), "raster");
        d.as_object_mut().unwrap().remove("items");
        d
    } else {
        doc.clone()
    };
    let brush = uneditable_record("brush");
    if only {
        d["objects"] = json!([brush]);
    } else {
        d["objects"].as_array_mut().unwrap().push(brush);
    }
    let elements = d["compositionOrder"]["contexts"][0]["scopes"][0]["elements"].as_array_mut().unwrap();
    if only {
        elements.retain(|e| e["strokeId"] != "vector");
        for (i, e) in elements.iter_mut().enumerate() {
            e["naturalPosition"] = json!(i);
        }
    }
    elements.push(json!({"layerUid":"L0","strokeId":"brush","naturalPosition":elements.len(),"order":{}}));
    d
}
#[test]
fn a_non_editable_record_is_omitted_from_the_editable_listing_instead_of_failing_the_layer() {
    for plain in [true, false] {
        let doc = with_uneditable(&mixed(), false, plain);
        let hit = view(&doc, true).unwrap();
        assert!(strokes(&hit).contains(&"brush"), "Select still lists the stroke: {hit}");
        let editable = view(&doc, false).expect("one non-editable record no longer refuses the layer");
        assert_eq!(strokes(&editable), ["vector"], "the editable quad is listed and the stroke is omitted: {editable}");
        assert_eq!(geometry(&doc, "vector", false)["ok"], true);
        let page = geometry(&doc, "brush", false);
        assert_eq!(page["ok"], false, "the stroke's own geometry read stays refused: {page}");
    }
}
#[test]
fn a_layer_of_only_non_editable_records_keeps_its_whole_layer_refusal() {
    for plain in [true, false] {
        let doc = with_uneditable(&mixed(), true, plain);
        assert_eq!(view(&doc, false), Err("Subselect target geometry is unavailable"));
        assert!(view(&doc, true).is_ok(), "the hit-test listing still lists it");
    }
}

/// `count` filled ten-unit squares on layer `L0`, twenty units apart in rows of a hundred: `s0` is painted first.
fn crowded(count: usize) -> Value {
    let mut d = drawing();
    d.as_object_mut().unwrap().remove("items");
    let mut square = edit_support::record_at("A", "L0", 0, "s");
    square["fill"] = json!({"kind":"solid","r":1,"g":0,"b":0,"a":1});
    square["geometry"]["closed"] = json!(true);
    let corner = |x: usize, y: usize| json!({"point":{"x":x,"y":y},"handleIn":{"x":0,"y":0},"handleOut":{"x":0,"y":0}});
    let (mut objects, mut elements) = (Vec::with_capacity(count), Vec::with_capacity(count));
    for i in 0..count {
        let (x, y, id) = (i % 100 * 20, i / 100 * 20, format!("s{i}"));
        let mut r = square.clone();
        r["target"] = support::target("L0", &id);
        r["geometry"]["segments"] = json!([corner(x, y), corner(x + 10, y), corner(x + 10, y + 10), corner(x, y + 10)]);
        objects.push(r);
        elements.push(json!({"layerUid":"L0","strokeId":id,"naturalPosition":i,"order":{}}));
    }
    d["objects"] = json!(objects);
    d["compositionOrder"]["contexts"][0]["scopes"][0]["elements"] = json!(elements);
    d
}
/// The presented witness of `snapshot`, the one every page of a listing is read from.
fn presented(snapshot: &ObjectSnapshot) -> crate::object_render_scene::ObjectCompositionWitness {
    prepare_object_viewport_composition(&plan(snapshot, 0), &selector(snapshot, 0), None).unwrap()
}
/// Every hit-test item of `L0`, page after page as a client reads them; `read` gives the listing each page is cut from.
fn all_pages(snapshot: &ObjectSnapshot, mut read: impl FnMut() -> crate::object_snapshot::SubselectReadProjection) -> Vec<Value> {
    let (mut items, mut cursor) = (Vec::new(), 0);
    loop {
        let projection = read().with_presentation("native-work-1".into(), 1).unwrap();
        let request = json!({"apiVersion":2,"requestId":"crowded","instanceId":snapshot.instance_id(),"documentId":snapshot.document_id(),
            "operation":"query.document.object","payload":{"atRevision":snapshot.content_revision(),
            "documentSnapshotId":snapshot.snapshot_id(),"view":{"kind":"subselect","contextId":"scene-root","layerUid":"L0","frame":0,
            "workId":"native-work-1","viewGeneration":1,"cursor":cursor,"limit":8,"hitTest":true}}});
        let response = snapshot.dispatch_with_subselect_view(serde_json::from_value(request).unwrap(), Ok(&projection)).unwrap();
        let mut response = serde_json::to_value(response).unwrap();
        assert_eq!(response["ok"], true, "{response}");
        items.append(response["result"]["items"].as_array_mut().unwrap());
        match response["result"]["nextCursor"].as_u64() {
            Some(next) => cursor = next,
            None => return items,
        }
    }
}
/// The topmost listed item under a world point (these layers have no pose, so bounds are world boxes).
fn hit_at(items: &[Value], x: f64, y: f64) -> Option<&str> {
    let inside = |b: &Value| b[0].as_f64().unwrap() <= x && x <= b[2].as_f64().unwrap() && b[1].as_f64().unwrap() <= y && y <= b[3].as_f64().unwrap();
    items.iter().rev().find(|i| inside(&i["bounds"])).map(|i| i["stableTarget"]["strokeId"].as_str().unwrap())
}

#[test]
fn a_layer_above_1024_items_is_listed_hit_and_erased() {
    // Before, a layer of 1,025 items refused its whole listing: the eraser and Select found nothing on it.
    for count in [1_025, 5_000] {
        let mut owner = owner(&crowded(count));
        let snapshot = support::head(&owner);
        let witness = presented(&snapshot);
        let items = all_pages(&snapshot, || witness.subselect_read_projection("L0", None, true).unwrap());
        assert_eq!(items.len(), count);
        assert!(items.iter().enumerate().all(|(i, item)| item["stableTarget"]["strokeId"] == format!("s{i}")), "in paint order, none twice");
        let last = count - 1;
        let (x, y) = ((last % 100 * 20) as f64, (last / 100 * 20) as f64);
        let id = format!("s{last}");
        assert_eq!(hit_at(&items, x + 5.0, y + 5.0), Some(id.as_str()));
        assert_eq!(hit_at(&items, x + 15.0, y + 5.0), None);

        let bar = json!([[x + 4.0, y - 1.0], [x + 6.0, y - 1.0], [x + 6.0, y + 11.0], [x + 4.0, y + 11.0]]);
        let request = json!({"apiVersion":2,"requestId":"bite","instanceId":owner.instance_id(),"documentId":owner.document_id(),
            "expectedRevision":owner.content_revision(),"operation":"command.document.object.boolean.erase",
            "payload":{"command":"object.boolean.erase","layerUid":"L0","contextId":"scene-root","frame":0,"strokeId":id,"footprint":bar}});
        let response = owner.try_dispatch_object_command(&serde_json::from_value(request).unwrap()).unwrap().unwrap();
        assert!(response.ok, "{response:?}");

        // The erased revision is another presentation with its own listing: one more item, and a gap where the eraser went.
        let after = support::head(&owner);
        let shown = presented(&after);
        let items = all_pages(&after, || shown.subselect_read_projection("L0", None, true).unwrap());
        assert_eq!(items.len(), count + 1, "the square is cut in two");
        assert_eq!(hit_at(&items, x + 5.0, y + 5.0), None);
        assert_eq!(hit_at(&items, x + 2.0, y + 5.0), Some(id.as_str()));
        // The former revision's listing never answers for the new one.
        let stale = witness.subselect_read_projection("L0", None, true).unwrap().with_presentation("native-work-1".into(), 1).unwrap();
        let request = json!({"apiVersion":2,"requestId":"stale","instanceId":after.instance_id(),"documentId":after.document_id(),
            "operation":"query.document.object","payload":{"atRevision":after.content_revision(),"documentSnapshotId":after.snapshot_id(),
            "view":{"kind":"subselect","contextId":"scene-root","layerUid":"L0","frame":0,"workId":"native-work-1","viewGeneration":1,
            "cursor":0,"limit":8,"hitTest":true}}});
        assert!(!after.dispatch_with_subselect_view(serde_json::from_value(request).unwrap(), Ok(&stale)).unwrap().ok);
    }
}
#[test]
fn a_layer_above_the_listing_bound_is_still_refused() {
    let snapshot = support::head(&owner(&crowded(16_385)));
    let refused = presented(&snapshot).subselect_read_projection("L0", None, true).map(|_| ());
    assert_eq!(refused, Err("Subselect layer exceeds the selection bound"));
}
#[test]
fn the_pages_of_one_presentation_share_one_built_listing() {
    let snapshot = support::head(&owner(&crowded(20)));
    let witness = presented(&snapshot);
    let read = |preview: Option<&Value>, hit_test: bool| witness.subselect_read_projection("L0", preview, hit_test).unwrap();
    let (hit, editable) = (read(None, true), read(None, false));
    assert!(read(None, true).shares_items_with(&hit), "a second page reuses the listing");
    assert!(read(None, false).shares_items_with(&editable));
    assert!(!hit.shares_items_with(&editable), "the hit-test and the editable listing stay apart");
    let drag = |x: i32| json!({"stableTarget":support::target("L0", "s0"),"intent":{"kind":"move","indices":[0],"delta":[x,0]}});
    let first = read(Some(&drag(1)), false);
    assert!(read(Some(&drag(1)), false).shares_items_with(&first));
    for x in 2..12 {
        assert!(!read(Some(&drag(x)), false).shares_items_with(&first), "another preview is another listing");
    }
    assert!(read(None, true).shares_items_with(&hit), "a drag does not push the settled listings out");
    assert!(!read(Some(&drag(1)), false).shares_items_with(&first), "only the last preview is kept");
    assert!(!witness.clone().subselect_read_projection("L0", None, true).unwrap().shares_items_with(&hit), "a clone builds its own");
}
#[test]
fn a_kept_listing_answers_only_for_its_own_layer() {
    let mut d = crowded(6);
    let mut above = d["layers"][0].clone();
    above["layerUid"] = json!("L1");
    d["layers"].as_array_mut().unwrap().push(above);
    let context = &mut d["compositionOrder"]["contexts"][0];
    context["layers"].as_array_mut().unwrap().push(json!({"layerUid":"L1","naturalPosition":1,"order":{}}));
    for (position, element) in context["scopes"][0]["elements"].as_array_mut().unwrap()[4..].iter_mut().enumerate() {
        element["layerUid"] = json!("L1");
        element["naturalPosition"] = json!(position);
    }
    for id in 4..6 {
        d["objects"][id]["target"] = support::target("L1", &format!("s{id}"));
    }
    let snapshot = support::head(&owner(&d));
    let witness = presented(&snapshot);
    for hit_test in [true, false] {
        let read = |layer: &str| {
            let mut request = json!({"apiVersion":2,"requestId":"layers","instanceId":snapshot.instance_id(),"documentId":snapshot.document_id(),
                "operation":"query.document.object","payload":{"atRevision":snapshot.content_revision(),"documentSnapshotId":snapshot.snapshot_id(),
                "view":{"kind":"subselect","contextId":"scene-root","layerUid":layer,"frame":0,"workId":"native-work-1","viewGeneration":1,"cursor":0,"limit":8}}});
            if hit_test {
                request["payload"]["view"]["hitTest"] = json!(true);
            }
            let listing = witness.subselect_read_projection(layer, None, hit_test).unwrap().with_presentation("native-work-1".into(), 1).unwrap();
            let response = snapshot.dispatch_with_subselect_view(serde_json::from_value(request).unwrap(), Ok(&listing)).unwrap();
            let response = serde_json::to_value(response).unwrap();
            assert_eq!(response["ok"], true, "{response}");
            strokes(&response["result"]).iter().map(|s| s.to_string()).collect::<Vec<_>>()
        };
        // Twice each, so the second round is answered from what was kept.
        for _ in 0..2 {
            assert_eq!(read("L0"), ["s0", "s1", "s2", "s3"]);
            assert_eq!(read("L1"), ["s4", "s5"]);
        }
    }
}
#[test]
fn a_linked_fill_names_its_own_ribbon_as_owner() {
    let mut d = crowded(6);
    let centre = |x: f64| json!({"point":{"x":x,"y":0},"handleIn":{"x":0,"y":0},"handleOut":{"x":0,"y":0},"width":4});
    let ribbon = |link: &str| json!({"pressure":{"centerSegments":[centre(0.0), centre(40.0)],
        "widthProfile":[{"t":0,"width":2},{"t":1,"width":1}],"strokeProfile":"bulge","profileBase":8},"linkedFillId":link});
    let fill = |link: &str| json!({"isLinkedFillCompanion":true,"linkedFillId":link});
    // s0 and s1 are the fills of the ribbons s3 and s2; s4 and s5 are ordinary squares.
    for (at, ext) in [(0, fill("a")), (1, fill("b")), (2, ribbon("b")), (3, ribbon("a"))] {
        // A ribbon is painted through its fill and carries no stroke of its own.
        d["objects"][at]["vector"]["stroke"] = Value::Null;
        d["objects"][at]["vector"]["hasRealStroke"] = json!(false);
        d["objects"][at]["vectorExt"] = ext;
    }
    let listing = view(&d, true).unwrap();
    let owners: Vec<_> = listing["items"].as_array().unwrap().iter().map(|i| i["owner"].as_str()).collect();
    assert_eq!(owners, [Some("s3"), Some("s2"), None, None, None, None], "{listing}");
}
/// Not a check: prints the time of the first full read of a layer, building the listing for every page (as before) and once.
/// `cargo test … --lib first_full_read_time -- --ignored --nocapture`
#[test]
#[ignore = "timing report"]
fn first_full_read_time() {
    for count in [200, 2_000, 10_000] {
        let snapshot = support::head(&owner(&crowded(count)));
        let witness = presented(&snapshot);
        let start = std::time::Instant::now();
        assert_eq!(all_pages(&snapshot, || witness.subselect_read_projection("L0", None, true).unwrap()).len(), count);
        let once = start.elapsed();
        // A clone starts without listings, so its first read is one build. Ten of them stand for the page count of the old read.
        let fresh: Vec<_> = (0..10).map(|_| witness.clone()).collect();
        let start = std::time::Instant::now();
        for w in &fresh {
            w.subselect_read_projection("L0", None, true).unwrap();
        }
        let build = start.elapsed() / 10;
        println!("{count} items: one build {build:?}; {} pages, listing built once {once:?}, built per page about {:?}",
            count.div_ceil(8), once + build * (count.div_ceil(8) as u32 - 1));
    }
}

#[test]
fn an_outlines_page_answers_what_each_items_own_geometry_read_answers() {
    let mut doc = with_uneditable(&mixed(), false, false);
    doc["objects"][1]["vectorExt"].as_object_mut().unwrap().remove("isFillShape"); // the plain pressure stroke: its centreline is editable
    let owner = owner(&doc);
    let rows = |page: &Value| -> Value {
        let s = page["result"]["subselect"]["segments"].as_array().unwrap();
        s.iter().map(|a| json!([a["point"][0], a["point"][1], a["handleIn"][0], a["handleIn"][1], a["handleOut"][0], a["handleOut"][1]])).collect()
    };
    for hit_test in [true, false] {
        let listing = view_of(&owner, hit_test, None).unwrap();
        let bulk = page_of(&owner, hit_test, json!({"limit":512,"outlines":true})).unwrap()["result"].clone();
        assert_eq!((strokes(&bulk), &bulk["outlines"], &bulk["nextCursor"]), (strokes(&listing), &json!(true), &Value::Null));
        for item in bulk["items"].as_array().unwrap() {
            let stroke = item["stableTarget"]["strokeId"].as_str().unwrap();
            if ["text", "image"].contains(&stroke) {
                assert!(item.get("outline").is_none(), "{stroke} has no points");
                continue;
            }
            let own = geometry(&doc, stroke, hit_test);
            assert_eq!((&item["closed"], &item["outline"]), (&own["result"]["subselect"]["closed"], &rows(&own)), "{stroke}");
            assert_eq!(item.get("pointTypes"), own["result"]["subselect"].get("pointTypes"), "{stroke}");
            assert_eq!(item.get("paint").is_some(), !hit_test && stroke == "brush", "a pressure stroke's painted outline rides its centreline");
        }
    }
}
#[test]
fn a_long_page_is_split_by_its_bytes_and_every_item_is_read_once() {
    let mut doc = crowded(600);
    let anchor = |i: usize| (0..6).map(|k| (i * 6 + k) as f64 + 1.0 / 3.0).collect::<Vec<_>>();
    for r in doc["objects"].as_array_mut().unwrap() {
        r["geometry"]["segments"] = (0..60).map(anchor).map(|a| json!({"point":{"x":a[0],"y":a[1]},"handleIn":{"x":a[2],"y":a[3]},"handleOut":{"x":a[4],"y":a[5]}})).collect();
    }
    let owner = owner(&doc);
    for form in [json!({"limit":512}), json!({"limit":512,"outlines":true})] {
        let (mut cursor, mut seen, mut pages) = (0, Vec::new(), 0);
        loop {
            let mut form = form.clone();
            form["cursor"] = json!(cursor);
            let page = page_of(&owner, true, form).unwrap();
            assert_eq!(page["ok"], true, "{page}");
            assert!(serde_json::to_vec(&page).unwrap().len() <= 524_288);
            seen.extend(strokes(&page["result"]).iter().map(|s| s.to_string()));
            pages += 1;
            let Some(next) = page["result"]["nextCursor"].as_u64() else { break };
            assert_eq!(next as usize, seen.len());
            cursor = next;
        }
        assert_eq!(seen, (0..600).map(|n| format!("s{n}")).collect::<Vec<_>>());
        assert!(if form.get("outlines").is_some() { pages > 2 } else { pages == 2 }, "dense strokes shorten the page, they are never refused: {pages}");
    }
}
#[test]
fn a_long_page_never_carries_a_preview_and_stays_inside_its_bound() {
    let owner = owner(&mixed());
    let preview = json!({"stableTarget":support::target("L0", "vector"),"intent":{"kind":"move","indices":[0],"delta":[1,1]}});
    for form in [json!({"limit":513}), json!({"limit":0}), json!({"limit":8,"outlines":false}), json!({"limit":9,"preview":preview}), json!({"limit":8,"outlines":true,"preview":preview})] {
        let page = page_of(&owner, false, form.clone()).unwrap();
        assert_eq!((&page["ok"], &page["error"]["code"]), (&json!(false), &json!("invalid_request")), "{form}");
    }
}
