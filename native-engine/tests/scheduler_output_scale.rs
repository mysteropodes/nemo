//! #2375: the export scale allow-list and the baseline's rounded target size; pure, no GPU.
use super::OutputScale;
use crate::scheduler::OutputSpec;

#[test]
fn only_the_export_modal_factors_are_admitted() {
    for factor in [0.5, 1., 2., 3., 4.] {
        assert_eq!(OutputScale::from_factor(factor).unwrap().factor(), factor);
    }
    for factor in [0., -1., 0.25, 1.5, 7., 8., f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(OutputScale::from_factor(factor), None, "{factor}");
    }
    assert_eq!(OutputScale::default(), OutputScale::One);
}

#[test]
fn scaled_extent_rounds_like_the_baseline_export_target() {
    assert_eq!(OutputScale::One.scaled_extent((1920, 1080)), (1920, 1080));
    assert_eq!(OutputScale::Two.scaled_extent((1920, 1080)), (3840, 2160));
    assert_eq!(OutputScale::Four.scaled_extent((64, 48)), (256, 192));
    // Math.round(960.5) === 961 and Math.max(1, Math.round(0.5)) === 1.
    assert_eq!(OutputScale::Half.scaled_extent((1921, 1)), (961, 1));
    assert_eq!(OutputScale::Three.scaled_extent((7, 5)), (21, 15));
}

#[test]
fn export_options_are_part_of_the_output_identity() {
    let plain = OutputSpec::new("frame", "rgba8", 64, 64, "srgb", "straight").unwrap();
    assert_eq!(plain.scale(), OutputScale::One);
    assert!(!plain.transparent_background());
    let scaled = plain.clone().with_export_options(OutputScale::Two, false);
    let clear = plain.clone().with_export_options(OutputScale::One, true);
    assert_ne!(plain, scaled);
    assert_ne!(plain, clear);
    assert_eq!(plain, plain.clone().with_export_options(OutputScale::One, false));
    assert_eq!(scaled.dimensions(), (64, 64), "the options never resize the spec by themselves");
}

#[test]
fn scaled_export_sizes_the_project_spec_and_refuses_past_the_bound() {
    let full_hd = OutputSpec::new("frame", "rgba8", 1920, 1080, "srgb", "straight").unwrap();
    assert_eq!(full_hd.scaled_export(OutputScale::One, false, 4096).unwrap(), full_hd);
    let two = full_hd.scaled_export(OutputScale::Two, true, 4096).unwrap();
    assert_eq!(two.dimensions(), (3840, 2160));
    assert_eq!((two.scale(), two.transparent_background()), (OutputScale::Two, true));
    assert_eq!((two.kind(), two.format(), two.alpha_mode()), ("frame", "rgba8", "straight"));
    assert_eq!(two.color_interpretation(), "srgb");
    assert_eq!(full_hd.scaled_export(OutputScale::Three, false, 4096), None);
    assert_eq!(full_hd.scaled_export(OutputScale::Four, false, 4096), None);
    let small = OutputSpec::new("frame", "rgba8", 1024, 576, "srgb", "straight").unwrap();
    assert_eq!(small.scaled_export(OutputScale::Four, false, 4096).unwrap().dimensions(), (4096, 2304));
    assert_eq!(small.scaled_export(OutputScale::Half, false, 4096).unwrap().dimensions(), (512, 288));
}
