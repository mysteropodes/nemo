//! The layered compositor at an output scale (a preview at the surface's density, or a scaled export): every pass is
//! painted under the scale, as the flat frame is, and blur radii and mask feathers follow it (they are target pixels).
use super::*;

/// The production path at `scale`: a `64 * scale` square target, read back.
fn draw_scaled(
    gpu: &mut Compositor,
    witness: &ObjectCompositionWitness,
    scale: u32,
) -> (bool, Vec<u8>) {
    let effects = witness.scene_effects().expect("production joins").clone();
    let side = 64 * scale;
    let output = ObjectOutputSpec::new(side, side, MODE)
        .unwrap()
        .with_scale(f64::from(scale))
        .unwrap();
    let (layered, result) = match select_composition_path(&effects, witness.plan()).unwrap() {
        PathSelection::Layered(stack) => {
            (true, gpu.compose_object_layered(witness, output, &stack))
        }
        PathSelection::Flat => (false, gpu.compose_object(witness, output)),
    };
    let bytes = gpu
        .readback_object_rgba8(&result.unwrap())
        .unwrap()
        .bytes()
        .to_vec();
    (layered, bytes)
}

fn at2(bytes: &[u8], x: usize, y: usize) -> [u8; 4] {
    bytes[(y * 128 + x) * 4..][..4].try_into().unwrap()
}

#[test]
fn a_layered_frame_at_twice_the_size_is_the_flat_frame_at_twice_the_size() {
    let mut gpu = gpu();
    let multiply = guided(Some("multiply")).acquire_snapshot(0).unwrap();
    let normal = guided(None).acquire_snapshot(0).unwrap();
    for (zoom, pan) in [(1., [0., 0.]), (1.5, [3., -2.])] {
        let (layered, image) = draw_scaled(&mut gpu, &viewport(&multiply, zoom, pan), 2);
        let (flat, reference) = draw_scaled(&mut gpu, &viewport(&normal, zoom, pan), 2);
        assert!(
            layered && !flat,
            "Multiply selects the layer stack, Normal the flat path"
        );
        assert_same_image(&image, &reference, &format!("zoom {zoom}"));
    }
    // Not the 1x frame stretched: the blue square's edge at x 8 lands on x 16, one target pixel wide.
    let (_, image) = draw_scaled(&mut gpu, &viewport(&multiply, 1., [0., 0.]), 2);
    assert_eq!(at2(&image, 15, 30), [255, 255, 255, 255]);
    assert_eq!(at2(&image, 16, 30), [0, 0, 255, 255]);
}

/// The red channel along row `y` of a blue-over-white image, from `x0`, `n` pixels.
fn reds(
    image: &[u8],
    row: impl Fn(&[u8], usize, usize) -> [u8; 4],
    y: usize,
    x0: usize,
    n: usize,
) -> Vec<i32> {
    (x0..x0 + n)
        .map(|x| i32::from(row(image, x, y)[0]))
        .collect()
}

/// The 1x and 2x frames of `owner` (both through the layer stack) and their red channels along the row through `edge`:
/// eight 1x pixels from `edge - 4`, and sixteen 2x pixels from `2 * (edge - 4)`.
fn ramps(gpu: &mut Compositor, owner: &NativeObjectHistory, edge: usize) -> (Vec<i32>, Vec<i32>) {
    let snapshot = owner.acquire_snapshot(0).unwrap();
    let (layered, one) = draw(gpu, &viewport(&snapshot, 1., [0., 0.]));
    let (layered_two, two) = draw_scaled(gpu, &viewport(&snapshot, 1., [0., 0.]), 2);
    assert!(layered && layered_two, "the layer stack paints both");
    let ramp_one = reds(&one, at, 16, edge - 4, 8);
    assert!(
        ramp_one.iter().any(|red| (1..255).contains(red)),
        "the 1x edge is soft: {ramp_one:?}"
    );
    (ramp_one, reds(&two, at2, 32, 2 * (edge - 4), 16))
}

fn worst(a: &[i32], b: &[i32]) -> i32 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).max().unwrap()
}

/// A blur radius follows the output scale (the baseline's scaled export sets `effect_zoom` to its scale): the 2x
/// ramp is the 1x ramp twice as wide, so each 2x pixel pair (2k, 2k + 1) averages the 1x pixel k.
#[test]
fn a_blur_radius_scales_with_the_output() {
    let mut gpu = gpu();
    let blurred = document(
        json!({"effects": [{"type": "blur", "enabled": true, "p1": 3}]}),
        None,
        None,
    );
    let (one, two) = ramps(&mut gpu, &blurred, 8);
    let averaged: Vec<i32> = two.chunks(2).map(|pair| (pair[0] + pair[1]) / 2).collect();
    assert!(
        worst(&one, &averaged) <= 16,
        "1x {one:?} vs 2x averaged {averaged:?}"
    );
}

/// The mask feather stays in target pixels at any output scale, as in the baseline (it never reads `effect_zoom`):
/// the 2x ramp about the edge at x 32 is the 1x ramp about x 16, not twice as wide.
#[test]
fn a_mask_feather_stays_in_target_pixels_at_any_output_scale() {
    let mut gpu = gpu();
    let feathered = document(json!({}), Some(mask([0, 0, 16, 32], 4.)), None);
    let (one, two) = ramps(&mut gpu, &feathered, 16);
    let centred = &two[4..12];
    assert!(
        worst(&one, centred) <= 16,
        "1x {one:?} vs 2x about the edge {centred:?}"
    );
}
