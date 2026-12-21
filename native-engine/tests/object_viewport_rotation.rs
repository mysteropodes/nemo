//! #2371: view-only canvas rotation of a native object viewport. Baseline engine.rs `Viewport::transform`
//! fed by engine-bridge.js `syncViewport`: screen = centre + zoom * (rotate(world - centre) - pan).
//! No GPU: these read the sealed witness matrix and its coordinate proof only. The session navigation
//! value (desktop_viewport) is compiled with the viewport selector: `--features test-application,test-viewport`.
#[cfg(feature = "viewport")]
use crate::desktop_viewport::{ObjectPreviewNavigation, ObjectPreviewView, ObjectViewProjection};
use crate::history::NativeObjectHistory;
use crate::object_codec::decode_storage_project;
use crate::object_document::{FrameScopeKind, ProjectEnvelope, ProjectMetadata};
use crate::object_frame_packet::{prepare_object_frame, ObjectFrameSelector};
use crate::object_render_scene::reference::object_rotated_viewport_quality;
use crate::object_render_scene::{
    object_viewport_quality, paint_test_document, prepare_object_composition,
    prepare_object_navigated_viewport_composition, prepare_object_paint_plan,
    prepare_object_render_scene, ObjectCompositionWitness, ObjectPaintPlan,
};
use crate::revision::ObjectSnapshot;
#[cfg(feature = "viewport")]
use serde_json::json;
use std::f64::consts::FRAC_PI_2;

/// A 200 x 100 canvas: the artboard centre (the baseline pivot) is (100, 50).
fn owner() -> NativeObjectHistory {
    let drawing = paint_test_document(&[0]);
    let metadata = ProjectMetadata::new(200, 100, 24.).unwrap();
    let drawing = decode_storage_project(&serde_json::to_vec(&drawing).unwrap()).unwrap();
    NativeObjectHistory::from_admitted_project("rotation", ProjectEnvelope::no_media(metadata, drawing))
        .unwrap()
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
fn plan(s: &ObjectSnapshot) -> ObjectPaintPlan {
    let selector = pins(s);
    let packet = prepare_object_frame(s, &selector).unwrap();
    prepare_object_paint_plan(&prepare_object_render_scene(&packet, &selector).unwrap(), &selector)
        .unwrap()
}
fn apply(m: [f64; 6], p: [f64; 2]) -> [f64; 2] {
    [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]
}
fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
}
/// The baseline formula, written out independently of kurbo.
fn baseline(zoom: f64, pan: [f64; 2], rotation: f64, w: [f64; 2]) -> [f64; 2] {
    let (c, s) = (rotation.cos(), rotation.sin());
    let (dx, dy) = (w[0] - 100., w[1] - 50.);
    [100. + zoom * (c * dx - s * dy - pan[0]), 50. + zoom * (s * dx + c * dy - pan[1])]
}

#[cfg(feature = "viewport")]
#[test]
fn navigation_wire_keeps_the_unrotated_shape_and_accepts_an_optional_rotation() {
    let plain: ObjectPreviewNavigation = serde_json::from_value(json!({"zoom":2,"pan":[1,-3]})).unwrap();
    assert_eq!(plain.rotation(), 0.);
    assert_eq!(serde_json::to_value(plain).unwrap(), json!({"zoom":2.0,"pan":[1.0,-3.0]}));
    let turned: ObjectPreviewNavigation =
        serde_json::from_value(json!({"zoom":2,"pan":[1,-3],"rotation":0.5})).unwrap();
    assert_eq!(turned.rotation(), 0.5);
    assert_eq!(serde_json::to_value(turned).unwrap(), json!({"zoom":2.0,"pan":[1.0,-3.0],"rotation":0.5}));
    let zero = ObjectPreviewNavigation::rotated(1., [0., 0.], -0.).unwrap();
    assert_eq!(zero, ObjectPreviewNavigation::default());
    assert!(serde_json::to_value(zero).unwrap().get("rotation").is_none());
    assert!(serde_json::from_value::<ObjectPreviewNavigation>(json!({"zoom":1,"pan":[0,0],"angle":1})).is_err());
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(ObjectPreviewNavigation::rotated(1., [0., 0.], bad).is_err());
    }
    let parsed: ObjectPreviewNavigation = serde_json::from_value(json!({"zoom":1,"pan":[0,0],"rotation":1e308})).unwrap();
    assert!(parsed.validate().is_ok());
}

#[test]
fn rotation_is_part_of_the_canonical_quality_and_zero_keeps_the_old_identity() {
    for (camera, zoom, pan) in [(false, 1., [0., 0.]), (true, 2., [10., -5.]), (false, 0.5, [3., 4.])] {
        assert_eq!(object_rotated_viewport_quality(camera, zoom, pan, 0.), object_viewport_quality(camera, zoom, pan));
        assert_eq!(object_rotated_viewport_quality(camera, zoom, pan, -0.), object_viewport_quality(camera, zoom, pan));
        let turned = object_rotated_viewport_quality(camera, zoom, pan, 0.25);
        assert_ne!(turned, object_viewport_quality(camera, zoom, pan));
        assert!(turned.ends_with(&format!(":r{:016x}", 0.25f64.to_bits())), "{turned}");
    }
    assert_eq!(object_rotated_viewport_quality(false, 1., [0., 0.], FRAC_PI_2), format!("final:3ff0000000000000:0000000000000000:0000000000000000:r{:016x}", FRAC_PI_2.to_bits()));
}

#[test]
fn rotated_viewport_spins_about_the_artboard_centre_and_pans_in_screen_space() {
    let owner = owner();
    let s = owner.acquire_snapshot(0).unwrap();
    let (p, selector) = (plan(&s), pins(&s));
    for (zoom, pan, rotation) in [(1., [0., 0.], FRAC_PI_2), (2., [15., -7.], 0.6), (0.5, [-40., 20.], -2.2)] {
        let witness = prepare_object_navigated_viewport_composition(&p, &selector, None, false, zoom, pan, rotation).unwrap();
        let forward = witness.viewport_document_transform().unwrap();
        for w in [[0., 0.], [200., 100.], [37.5, 81.25], [100., 50.]] {
            assert!(close(apply(forward, w), baseline(zoom, pan, rotation, w)), "{w:?} -> {:?}", apply(forward, w));
        }
        // Pivot: the artboard centre stays where the pan alone puts it, whatever the rotation.
        assert!(close(apply(forward, [100., 50.]), [100. - zoom * pan[0], 50. - zoom * pan[1]]));
        assert_eq!(
            witness.expected_quality(),
            ObjectCompositionWitness::navigated_viewport_quality(false, zoom, pan, rotation)
        );
    }
}

/// The session value, its canonical quality and the receipt coordinate proof the JS adapter checks.
#[cfg(feature = "viewport")]
#[test]
fn navigation_composes_the_rotated_witness_and_its_receipt_round_trips_screen_and_world() {
    let owner = owner();
    let s = owner.acquire_snapshot(0).unwrap();
    let (p, selector) = (plan(&s), pins(&s));
    for (zoom, pan, rotation) in [(1., [0., 0.], FRAC_PI_2), (2., [15., -7.], 0.6), (0.5, [-40., 20.], -2.2)] {
        let nav = ObjectPreviewNavigation::rotated(zoom, pan, rotation).unwrap();
        let witness = prepare_object_navigated_viewport_composition(
            &p,
            &selector,
            None,
            false,
            nav.zoom(),
            nav.pan(),
            nav.rotation(),
        )
        .unwrap();
        let forward = witness.viewport_document_transform().unwrap();
        assert!(close(apply(forward, [37.5, 81.25]), baseline(zoom, pan, rotation, [37.5, 81.25])));
        assert_eq!(witness.expected_quality(), nav.quality(ObjectPreviewView::Canvas));
        let view = ObjectViewProjection::from_navigation(ObjectPreviewView::Canvas, nav, forward, false).unwrap();
        for screen in [[0., 0.], [200., 100.], [12.5, 90.]] {
            let world = apply(view.composition_to_document, screen);
            assert!(close(apply(view.document_to_composition, world), screen), "{screen:?}");
        }
        assert_eq!(serde_json::to_value(&view).unwrap()["navigation"]["rotation"], json!(rotation));
    }
}

#[test]
fn an_unrotated_view_keeps_its_exact_matrix_and_export_never_sees_the_rotation() {
    let owner = owner();
    let s = owner.acquire_snapshot(0).unwrap();
    let (p, selector) = (plan(&s), pins(&s));
    // Rotation 0 (and -0) keeps the exact unrotated matrix and quality: centre * (1 - zoom) - zoom * pan.
    for (zoom, pan, matrix) in [
        (1., [0., 0.], None),
        (2., [10., -5.], Some([2., 0., 0., 2., -120., -40.])),
        (0.25, [-4., 0.], Some([0.25, 0., 0., 0.25, 76., 37.5])),
    ] {
        for zero in [0., -0.] {
            let witness = prepare_object_navigated_viewport_composition(&p, &selector, None, false, zoom, pan, zero).unwrap();
            assert_eq!(
                witness.viewport_document_transform().map(|m| m.map(f64::to_bits)),
                Some(matrix.unwrap_or([1., 0., 0., 1., 0., 0.]).map(f64::to_bits))
            );
            assert_eq!(witness.expected_quality(), object_viewport_quality(false, zoom, pan));
        }
    }
    for bad in [f64::NAN, f64::INFINITY] {
        assert!(prepare_object_navigated_viewport_composition(&p, &selector, None, false, 1., [0., 0.], bad).is_err());
    }
    let turned = prepare_object_navigated_viewport_composition(&p, &selector, None, false, 1., [0., 0.], 1.).unwrap();
    assert_ne!(turned.viewport_document_transform(), Some([1., 0., 0., 1., 0., 0.]));
    let export = prepare_object_composition(&p, &selector).unwrap();
    assert_eq!(export.viewport_document_transform(), None);
    assert_eq!(export.camera_matrix(), None);
    assert_eq!(owner.history_depths(), (0, 0));
}

#[test]
fn the_viewport_artboard_follows_the_view_on_the_pasteboard_and_an_export_keeps_its_clear() {
    let owner = owner();
    let s = owner.acquire_snapshot(0).unwrap();
    let (p, selector) = (plan(&s), pins(&s));
    // Baseline bgItems: the canvas rect under the same view transform as the artwork, the pasteboard around it.
    let witness = prepare_object_navigated_viewport_composition(&p, &selector, None, false, 0.5, [20., -10.], FRAC_PI_2).unwrap();
    let (transform, rect) = witness.viewport_page().unwrap();
    assert_eq!((rect.x0, rect.y0, rect.x1, rect.y1), (0., 0., 200., 100.));
    let m = witness.viewport_document_transform().unwrap();
    for corner in [[0., 0.], [200., 0.], [200., 100.], [0., 100.]] {
        let shown = transform * vello::kurbo::Point::new(corner[0], corner[1]);
        assert!(close([shown.x, shown.y], apply(m, corner)));
        assert!(close([shown.x, shown.y], baseline(0.5, [20., -10.], FRAC_PI_2, corner)));
    }
    assert!(witness.shows_viewport_pasteboard());
    // The unnavigated view's artboard IS the whole target: nothing of the pasteboard shows and nothing is painted for it.
    let plain = prepare_object_navigated_viewport_composition(&p, &selector, None, false, 1., [0., 0.], 0.).unwrap();
    assert_eq!(plain.viewport_page().unwrap().0, vello::kurbo::Affine::IDENTITY);
    assert!(!plain.shows_viewport_pasteboard());
    let mut scene = vello::Scene::new();
    plain.paint_viewport_pasteboard(&mut scene);
    assert!(scene.encoding().is_empty());
    witness.paint_viewport_pasteboard(&mut scene);
    assert!(!scene.encoding().is_empty());
    // The transparency checker sits on the same pasteboard; an export has neither page nor pasteboard.
    let checked = witness.with_viewport_checker((200, 100), 1.).unwrap();
    assert!(checked.shows_viewport_pasteboard());
    let export = prepare_object_composition(&p, &selector).unwrap();
    assert!(export.viewport_page().is_none() && !export.shows_viewport_pasteboard());
}

/// The baseline canvas fills the whole canvas area (style.css `#drawing-canvas` 100%): a host target larger than the
/// canvas frames it centred, so the pasteboard and off-page artwork reach the target's edges at any zoom and pan, while
/// navigation and the checker keep the canvas' own meaning.
#[test]
fn a_framed_viewport_centres_the_canvas_in_the_larger_target_with_the_pasteboard_around() {
    let owner = owner();
    let s = owner.acquire_snapshot(0).unwrap();
    let (p, selector) = (plan(&s), pins(&s));
    let plain = prepare_object_navigated_viewport_composition(&p, &selector, None, false, 1., [0., 0.], 0.).unwrap();
    // A target equal to the canvas is the unframed view, bit for bit.
    let same = plain.clone().with_viewport_frame((200, 100)).unwrap();
    assert!(same.same_identity_as(&plain));
    assert_eq!(same.camera_matrix(), None);
    // A larger one: the canvas centred, the rest pasteboard, the artwork clipped to the whole target, not to the page.
    let framed = plain.clone().with_viewport_frame((300, 140)).unwrap();
    assert!(!framed.same_identity_as(&plain));
    assert_eq!(framed.viewport_document_transform(), Some([1., 0., 0., 1., 50., 20.]));
    assert_eq!(framed.viewport_page().unwrap().0, vello::kurbo::Affine::translate((50., 20.)));
    assert!(framed.shows_viewport_pasteboard());
    assert_eq!(framed.camera_clip_dimensions(), Some((300, 140)));
    assert_eq!(framed.camera_canvas_dimensions(), Some((200, 100)));
    let mut scene = vello::Scene::new();
    framed.paint_viewport_pasteboard(&mut scene);
    assert!(!scene.encoding().is_empty());
    // Navigation keeps its exact canvas-space meaning; the framing is the outermost step.
    let navigated = prepare_object_navigated_viewport_composition(&p, &selector, None, false, 0.4, [30., -12.], FRAC_PI_2).unwrap();
    let m = navigated.viewport_document_transform().unwrap();
    let framed_nav = navigated.clone().with_viewport_frame((300, 141)).unwrap();
    let f = framed_nav.viewport_document_transform().unwrap();
    for corner in [[0., 0.], [200., 0.], [37.5, 91.25], [0., 100.]] {
        let [x, y] = apply(m, corner);
        assert!(close(apply(f, corner), [x + 50., y + 20.5]));
    }
    assert_eq!(framed_nav.camera_clip_dimensions(), Some((300, 141)));
    // The transparency checker stays on the artboard: the canvas' tiles, not the target's.
    let checked = framed.clone().with_viewport_checker((300, 140), 1.).unwrap();
    let page = plain.clone().with_viewport_checker((200, 100), 1.).unwrap();
    assert_eq!(checked.viewport_checker.unwrap().tile_counts(), page.viewport_checker.unwrap().tile_counts());
    // Refusals: a target smaller than the canvas on either axis, a second framing, an export witness.
    assert!(plain.clone().with_viewport_frame((199, 140)).is_err());
    assert!(plain.clone().with_viewport_frame((300, 99)).is_err());
    assert!(framed.clone().with_viewport_frame((320, 160)).is_err());
    let export = prepare_object_composition(&p, &selector).unwrap();
    assert!(export.with_viewport_frame((300, 140)).is_err());
}

/// A bare drawing has no project canvas: the host pins its exact 320 x 180 compatibility extent, and the framing step every
/// preview now passes through must leave it untouched rather than refuse it.
#[test]
fn a_bare_drawing_preview_passes_the_framing_step_unchanged() {
    let drawing = decode_storage_project(&serde_json::to_vec(&paint_test_document(&[0])).unwrap()).unwrap();
    let owner = NativeObjectHistory::new("bare", drawing).unwrap();
    let s = owner.acquire_snapshot(0).unwrap();
    assert!(s.project().is_none());
    let (p, selector) = (plan(&s), pins(&s));
    let plain = prepare_object_navigated_viewport_composition(&p, &selector, None, false, 1., [0., 0.], 0.).unwrap();
    let framed = plain.clone().with_viewport_frame((320, 180)).unwrap();
    assert!(framed.same_identity_as(&plain));
    assert_eq!(framed.viewport_document_transform(), plain.viewport_document_transform());
    assert_eq!(framed.camera_clip_dimensions(), plain.camera_clip_dimensions());
}
