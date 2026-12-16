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

#[test]
fn a_mask_feather_and_a_blur_radius_scale_with_the_output() {
    let mut gpu = gpu();
    let feathered = document(json!({}), Some(mask([0, 0, 16, 32], 4.)), None);
    let blurred = document(
        json!({"effects": [{"type": "blur", "enabled": true, "p1": 3}]}),
        None,
        None,
    );
    for (label, owner, edge) in [("feather", feathered, 16usize), ("blur", blurred, 8)] {
        let snapshot = owner.acquire_snapshot(0).unwrap();
        let (layered, one) = draw(&mut gpu, &viewport(&snapshot, 1., [0., 0.]));
        let (layered_two, two) = draw_scaled(&mut gpu, &viewport(&snapshot, 1., [0., 0.]), 2);
        assert!(
            layered && layered_two,
            "{label}: the layer stack paints both"
        );
        // The same ramp, twice as wide: the 2x pixel pair (2k, 2k + 1) averages the 1x pixel k.
        let ramp_one = reds(&one, at, 16, edge - 4, 8);
        let ramp_two = reds(&two, at2, 32, 2 * (edge - 4), 16);
        let averaged: Vec<i32> = ramp_two
            .chunks(2)
            .map(|pair| (pair[0] + pair[1]) / 2)
            .collect();
        assert!(
            ramp_one.iter().any(|red| (1..255).contains(red)),
            "{label}: the 1x edge is soft: {ramp_one:?}"
        );
        let worst = ramp_one
            .iter()
            .zip(&averaged)
            .map(|(a, b)| (a - b).abs())
            .max()
            .unwrap();
        assert!(
            worst <= 16,
            "{label}: 1x {ramp_one:?} vs 2x averaged {averaged:?}"
        );
    }
}
