//! #2371 Review view: the viewport-only filter of `state.revisionView` and the owner-colour outline of another profile's
//! corrections (engine-bridge.js:1334-1344 and 3408-3430). The decisions are checked on the CPU; one pixel oracle needs the
//! actual headless GPU.
use crate::compositor::{object_compositor::ObjectOutputSpec, Compositor};
use crate::history::NativeObjectHistory;
use crate::object_document::FrameScopeKind;
use crate::object_frame_packet::{prepare_object_frame, ObjectFrameSelector};
use crate::object_render_scene::viewport_checker::review::ReviewOutline;
use crate::object_render_scene::{
    ordered_entries, prepare_object_composition, prepare_object_paint_plan, prepare_object_render_scene,
    prepare_object_viewport_composition, viewport_review_quality_suffix, ObjectCompositionWitness, PaintEntry, ReviewView,
    ViewportReviewRequest,
};
use crate::revision::ObjectSnapshot;
use serde_json::{json, Value};

const MODE: &str = "project-srgb-normal-rgba8-area";
const ANA: &str = "u_ana";

fn segments(r: [i32; 4]) -> Value {
    let [x0, y0, x1, y1] = r;
    json!([[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|[x, y]| {
        json!({"point":{"x":x,"y":y},"handleIn":{"x":0,"y":0},"handleOut":{"x":0,"y":0}})
    }))
}
/// A vector-family closed square with its review tags.
fn vector(id: &str, r: [i32; 4], fill: [f64; 3], width: f64, review: Option<Value>) -> Value {
    let mut record = json!({"schemaVersion":1,"family":"editable-vector-path",
        "target":{"contextId":"scene-root","layerUid":"L0","strokeId":id,"frameScope":{"kind":"authored","frame":0}},
        "geometry":{"kind":"cubic-path","closed":true,"coordinateSpace":"document-world","handleSpace":"relative",
            "segments":segments(r)},
        "fill":{"kind":"solid","r":fill[0],"g":fill[1],"b":fill[2],"a":1},
        "vector":{"stroke":null,"hasRealStroke":false,"strokeWidth":width,"strokeCap":"round","strokeJoin":"round",
            "miterLimit":10,"dashOffset":0,"opacity":1}});
    if let Some(review) = review {
        record["vectorExt"] = json!({ "review": review });
    }
    record
}
fn owner(objects: Vec<Value>) -> NativeObjectHistory {
    let elements: Vec<Value> = objects
        .iter()
        .enumerate()
        .map(|(i, o)| json!({"layerUid":"L0","strokeId":o["target"]["strokeId"],"naturalPosition":i,"order":{}}))
        .collect();
    let drawing = json!({"format":"nemo.native-object-document","formatVersion":2,"totalFrames":2,
        "layers":[{"layerUid":"L0","timing":{"format":"nemo.native-layer-timing","formatVersion":1,"family":"drawing",
            "contextId":"scene-root","keys":[{"frame":0}],"samples":[]}}],
        "objects":objects,
        "compositionOrder":{"format":"nemo.native-object-order-plan","formatVersion":1,"documentFormatVersion":2,
            "contexts":[{"contextId":"scene-root","layers":[{"layerUid":"L0","naturalPosition":0,"order":{}}],
                "scopes":[{"frameScope":{"kind":"authored","frame":0},"elements":elements}]}],
            "migration":"explicit-plan-required","referencePolicy":"unresolved"}});
    NativeObjectHistory::from_project_file(
        "review",
        &serde_json::to_vec(&json!({"format":"nemo.native-project-document","formatVersion":1,
            "project":{"canvasW":64,"canvasH":64,"fps":24},"viewportReference":null,"assets":[],"drawing":drawing}))
        .unwrap(),
    )
    .unwrap()
}
/// An unowned square, one of Ana's, one of Bo's, Bo's review ghost, Bo's correction of it and one of Ana's corrections.
fn team() -> NativeObjectHistory {
    owner(vec![
        vector("plain", [2, 2, 12, 12], [0., 0., 1.], 1., None),
        vector("ana", [20, 2, 30, 12], [0., 1., 0.], 1., Some(json!({"ownerId":ANA}))),
        vector("bo", [40, 2, 50, 12], [1., 0., 0.], 1., Some(json!({"ownerId":"u_bo"}))),
        vector("ghost", [2, 30, 12, 40], [1., 0., 0.], 1.,
            Some(json!({"ownerId":"u_bo","isRevisionGhost":true,"revisionAction":"delete","preRevisionOpacity":1}))),
        vector("bo-fix", [20, 30, 30, 40], [1., 0., 0.], 0., Some(json!({"ownerId":"u_bo","ownerColor":"#11aa22","revisionParentId":"ghost"}))),
        vector("ana-fix", [40, 30, 50, 40], [0., 1., 0.], 4., Some(json!({"ownerId":ANA,"revisionParentId":"plain"}))),
    ])
}
fn pins(s: &ObjectSnapshot) -> ObjectFrameSelector<'_> {
    ObjectFrameSelector {
        instance_id: s.instance_id(),
        document_id: s.document_id(),
        content_revision: s.content_revision(),
        document_snapshot_id: s.snapshot_id(),
        context_id: "scene-root",
        scope_kind: FrameScopeKind::Authored,
        frame: 0,
    }
}
fn plan(s: &ObjectSnapshot) -> crate::object_render_scene::ObjectPaintPlan {
    let selector = pins(s);
    let packet = prepare_object_frame(s, &selector).unwrap();
    prepare_object_paint_plan(&prepare_object_render_scene(&packet, &selector).unwrap(), &selector).unwrap()
}
fn viewport(s: &ObjectSnapshot) -> ObjectCompositionWitness {
    prepare_object_viewport_composition(&plan(s), &pins(s), None).unwrap()
}
fn request(view: ReviewView, me: Option<&str>) -> ViewportReviewRequest {
    ViewportReviewRequest { view, owner_id: me.map(str::to_string) }
}
fn id(entry: &PaintEntry<'_>) -> String {
    match entry {
        PaintEntry::Contour(command) => command.source().record().target.stroke_id.clone(),
        _ => panic!("only vector squares here"),
    }
}
/// The stroke ids the view keeps, in paint order.
fn shown(witness: &ObjectCompositionWitness) -> Vec<String> {
    let review = witness.viewport_review();
    ordered_entries(witness.plan()).filter(|e| !review.is_some_and(|r| r.hides(e))).map(|e| id(&e)).collect()
}
fn outlined(witness: &ObjectCompositionWitness) -> Vec<(String, ReviewOutline)> {
    let review = witness.viewport_review().unwrap();
    ordered_entries(witness.plan()).filter_map(|e| review.outline(&e).map(|o| (id(&e), o))).collect()
}

#[test]
fn the_review_view_is_part_of_the_viewport_cache_identity_and_only_a_viewport_witness_takes_it() {
    let owner = team();
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let plain = viewport(&snapshot);
    let mine = request(ReviewView::Mine, Some(ANA));
    let filtered = viewport(&snapshot).with_viewport_review(&mine, 2.).unwrap();
    assert_eq!(filtered.expected_quality(), format!("{}{}", plain.expected_quality(), viewport_review_quality_suffix(&mine, 2.)));
    assert!(plain.viewport_review().is_none() && filtered.viewport_review().is_some());
    // Another view, another profile or another scale is another frame.
    let others = [
        viewport_review_quality_suffix(&request(ReviewView::All, Some(ANA)), 2.),
        viewport_review_quality_suffix(&request(ReviewView::Mine, Some("u_bo")), 2.),
        viewport_review_quality_suffix(&request(ReviewView::Mine, None), 2.),
        viewport_review_quality_suffix(&mine, 1.),
    ];
    assert!(others.iter().all(|other| *other != viewport_review_quality_suffix(&mine, 2.)));
    let export = prepare_object_composition(&plan(&snapshot), &pins(&snapshot)).unwrap();
    assert!(export.clone().with_viewport_review(&mine, 2.).is_err());
    assert!(export.viewport_review().is_none());
    assert_eq!(export.expected_quality(), "final");
    assert!(viewport(&snapshot).with_viewport_review(&request(ReviewView::Mine, Some("")), 2.).is_err());
    assert!(viewport(&snapshot).with_viewport_review(&mine, 0.).is_err());
}

#[test]
fn mine_hides_what_another_profile_owns_and_corrections_keeps_only_ghosts_and_corrections() {
    let owner = team();
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let with = |view, me| shown(&viewport(&snapshot).with_viewport_review(&request(view, me), 1.).unwrap());
    let all: Vec<String> = ["plain", "ana", "bo", "ghost", "bo-fix", "ana-fix"].map(String::from).to_vec();
    assert_eq!(shown(&viewport(&snapshot)), all);
    assert_eq!(with(ReviewView::All, Some(ANA)), all);
    // 'mine': Bo's square, his ghost and his correction go; the unowned square stays.
    assert_eq!(with(ReviewView::Mine, Some(ANA)), ["plain", "ana", "ana-fix"]);
    // 'mine' without a profile hides nothing (`state.userProfile &&`).
    assert_eq!(with(ReviewView::Mine, None), all);
    assert_eq!(with(ReviewView::Revisions, Some(ANA)), ["ghost", "bo-fix", "ana-fix"]);
    assert_eq!(with(ReviewView::Revisions, None), ["ghost", "bo-fix", "ana-fix"]);
}

#[test]
fn another_profiles_correction_is_dashed_in_its_owner_colour_unless_the_view_is_mine_or_there_is_no_profile() {
    let owner = team();
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let at = |view, me, scale| outlined(&viewport(&snapshot).with_viewport_review(&request(view, me), scale).unwrap());
    // Bo's correction only: never the ghost, never Ana's own correction. strokeWidth 0 reads as 2 (`c.strokeWidth || 2`).
    let expected = ReviewOutline { rgba: [0x11, 0xaa, 0x22, 255], width: 5. / 2., dashes: [5. / 2., 4. / 2.] };
    assert_eq!(at(ReviewView::All, Some(ANA), 2.), [("bo-fix".to_string(), expected.clone())]);
    assert_eq!(at(ReviewView::Revisions, Some(ANA), 2.), [("bo-fix".to_string(), expected)]);
    assert!(at(ReviewView::Mine, Some(ANA), 2.).is_empty());
    assert!(at(ReviewView::All, None, 2.).is_empty());
    // Bo sees Ana's correction, 4 + 3 screen px wide, in the fallback orange.
    let fallback = ReviewOutline { rgba: [255, 136, 0, 255], width: 7., dashes: [5., 4.] };
    assert_eq!(at(ReviewView::All, Some("u_bo"), 1.), [("ana-fix".to_string(), fallback)]);
}

#[test]
fn gpu_the_viewport_hides_and_outlines_while_the_export_of_the_same_frame_is_unchanged() {
    let mut gpu = Compositor::new().expect("actual headless GPU is required; never skip");
    let owner = team();
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let pixels = |gpu: &mut Compositor, witness: &ObjectCompositionWitness| {
        let result = gpu.compose_object(witness, ObjectOutputSpec::new(64, 64, MODE).unwrap()).unwrap();
        gpu.readback_object_rgba8(&result).unwrap().bytes().to_vec()
    };
    let at = |bytes: &[u8], x: usize, y: usize| -> [u8; 4] { bytes[(y * 64 + x) * 4..][..4].try_into().unwrap() };
    let plain = pixels(&mut gpu, &viewport(&snapshot));
    let mine = pixels(&mut gpu, &viewport(&snapshot).with_viewport_review(&request(ReviewView::Mine, Some(ANA)), 1.).unwrap());
    assert_eq!(at(&plain, 45, 7), [255, 0, 0, 255], "Bo's square is drawn by default");
    assert_ne!(at(&mine, 45, 7), [255, 0, 0, 255], "'mine' leaves Bo's square out");
    assert_eq!(at(&mine, 25, 7), at(&plain, 25, 7), "Ana's square is unchanged");
    let all = pixels(&mut gpu, &viewport(&snapshot).with_viewport_review(&request(ReviewView::All, Some(ANA)), 1.).unwrap());
    assert_eq!(at(&all, 22, 30), [0x11, 0xaa, 0x22, 255], "the first dash of the outline lies on Bo's correction's top edge");
    let export = pixels(&mut gpu, &prepare_object_composition(&plan(&snapshot), &pins(&snapshot)).unwrap());
    assert_eq!(at(&export, 45, 7), [255, 0, 0, 255]);
    assert_eq!(at(&plain, 7, 35), [255, 0, 0, 255], "the viewport draws the ghost");
    assert_ne!(at(&export, 7, 35), [255, 0, 0, 255], "the export leaves the ghost out");
}
