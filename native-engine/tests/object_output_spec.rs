//! #2375: the export modal's scale and transparent background on the object compositor. The CPU tests pin the
//! contract; the `gpu_` tests need a real headless adapter (Metal) — a missing adapter is a FAILURE, never a skip.
use super::ObjectOutputSpec;
use crate::compositor::Compositor;
use crate::object_render_scene::prepare_object_composition;
use crate::revision::ObjectSnapshot;
use serde_json::json;
use vello::kurbo::{Affine, Rect};
use vello::peniko::{Color, Fill};

#[path = "render_vector_support.rs"]
mod support;
use support::*;

#[test]
fn modes_choose_what_sits_under_the_artwork() {
    let project = || [170, 187, 204, 128];
    let spec = |mode| ObjectOutputSpec::new(8, 8, mode).unwrap();
    assert_eq!(spec("white-srgb-normal-rgba8-area").background_rgba8(project), [255; 4]);
    assert_eq!(spec("project-srgb-normal-rgba8-area").background_rgba8(project), project());
    assert_eq!(spec("transparent-srgb-normal-rgba8-area").background_rgba8(project), [0; 4]);
    assert!(ObjectOutputSpec::new(8, 8, "transparent").is_err());
    assert!(!spec("white-srgb-normal-rgba8-area").is_scaled());
    for bad in [0., -2., f64::NAN, f64::INFINITY] {
        assert!(spec("project-srgb-normal-rgba8-area").with_scale(bad).is_err(), "{bad}");
    }
}

#[test]
fn only_a_scaled_spec_rewrites_the_scene_and_then_by_one_uniform_affine() {
    let mut scene = vello::Scene::new();
    let square = Rect::new(16., 16., 48., 48.);
    scene.fill(Fill::NonZero, Affine::IDENTITY, Color::BLACK, None, &square);
    let before = scene.encoding().transforms.clone();
    let one = ObjectOutputSpec::new(64, 64, "project-srgb-normal-rgba8-area").unwrap();
    one.scale_scene(&mut scene);
    assert_eq!(scene.encoding().transforms, before, "1x leaves the scene untouched");
    let two = one.with_scale(2.).unwrap();
    two.scale_scene(&mut scene);
    let scaled = &scene.encoding().transforms;
    assert!(!scaled.is_empty() && scaled != &before);
    assert!(scaled.iter().all(|t| t.matrix == [2., 0., 0., 2.] && t.translation == [0., 0.]));
}

fn red_square() -> ObjectSnapshot {
    snapshot(&scene_doc(&[parts(true, &SQUARE, solid(1., 0., 0., 1.), body(json!({})))]))
}

fn render(gpu: &mut Compositor, snap: &ObjectSnapshot, output: ObjectOutputSpec) -> Vec<u8> {
    let plan = plan_of(snap);
    let witness = prepare_object_composition(&plan, &selector(snap, 0)).expect("witness");
    let result = gpu.compose_object(&witness, output).expect("compose");
    let pixels = gpu.readback_object_rgba8(&result).expect("readback");
    assert_eq!(pixels.dimensions(), (output.width, output.height));
    pixels.bytes().to_vec()
}

fn at(bytes: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
    bytes[(y * width + x) * 4..][..4].try_into().unwrap()
}

#[test]
fn gpu_transparent_background_is_zero_outside_the_artwork_and_composites_back_to_white() {
    let mut gpu = Compositor::new().expect("#2375 needs a real headless adapter; never skip");
    let snap = red_square();
    let white = render(&mut gpu, &snap, ObjectOutputSpec::new(64, 64, "white-srgb-normal-rgba8-area").unwrap());
    let clear = render(&mut gpu, &snap, ObjectOutputSpec::new(64, 64, "transparent-srgb-normal-rgba8-area").unwrap());
    assert_eq!(at(&clear, 64, 4, 4), [0; 4]);
    assert_eq!(at(&clear, 64, 32, 32), [255, 0, 0, 255]);
    // Straight alpha: every pixel over white is the white-mode pixel (edges included).
    for (t, w) in clear.chunks_exact(4).zip(white.chunks_exact(4)) {
        let a = f64::from(t[3]) / 255.;
        for c in 0..3 {
            let over = f64::from(t[c]) * a + 255. * (1. - a);
            assert!((over - f64::from(w[c])).abs() <= 2., "t={t:?} w={w:?}");
        }
        assert_eq!(w[3], 255);
    }
}

#[test]
fn gpu_scale_two_doubles_the_target_and_redraws_the_same_geometry() {
    let mut gpu = Compositor::new().expect("#2375 needs a real headless adapter; never skip");
    let snap = red_square();
    let mode = "project-srgb-normal-rgba8-area";
    let one = render(&mut gpu, &snap, ObjectOutputSpec::new(64, 64, mode).unwrap());
    let two = render(
        &mut gpu,
        &snap,
        ObjectOutputSpec::new(128, 128, mode).unwrap().with_scale(2.).unwrap(),
    );
    assert_eq!(at(&two, 128, 8, 8), [255; 4]);
    assert_eq!(at(&two, 128, 64, 64), [255, 0, 0, 255]);
    // The square's pixel-aligned edge moves from x=16 to x=32.
    assert_eq!(at(&two, 128, 31, 64), [255; 4]);
    assert_eq!(at(&two, 128, 32, 64), [255, 0, 0, 255]);
    let mut checked = 0;
    for y in 1..63 {
        for x in 1..63 {
            let p = at(&one, 64, x, y);
            if (y - 1..=y + 1).any(|v| (x - 1..=x + 1).any(|u| at(&one, 64, u, v) != p)) {
                continue;
            }
            for (u, v) in [(2 * x, 2 * y), (2 * x + 1, 2 * y), (2 * x, 2 * y + 1), (2 * x + 1, 2 * y + 1)] {
                assert_eq!(at(&two, 128, u, v), p, "({x},{y})");
            }
            checked += 1;
        }
    }
    assert!(checked > 1000, "{checked}");
}
