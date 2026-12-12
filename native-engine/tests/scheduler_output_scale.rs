//! #2375: the export scale and the baseline's rounded target size; pure, no GPU.
use super::OutputScale;
use crate::scheduler::OutputSpec;

fn scale(factor: f64) -> OutputScale {
    OutputScale::from_factor(factor).unwrap()
}

#[test]
fn any_finite_positive_factor_is_admitted_and_nothing_else() {
    // Modal presets, 1.5x, a Custom width ratio and a render-queue percent.
    for factor in [0.5, 1., 1.5, 2., 3., 4., 1280. / 1920., 0.37, 1e-6, 7.] {
        assert_eq!(scale(factor).factor(), factor);
    }
    for factor in [0., -0., -1., f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(OutputScale::from_factor(factor), None, "{factor}");
    }
    assert_eq!(OutputScale::default(), OutputScale::ONE);
    assert_eq!(OutputScale::ONE.factor(), 1.);
    assert_eq!(scale(1.), OutputScale::ONE);
    assert!(scale(0.5) < scale(1.5) && scale(1.5) < scale(4.));
}

#[test]
fn scaled_extent_rounds_like_the_baseline_export_target() {
    assert_eq!(OutputScale::ONE.scaled_extent((1920, 1080)), (1920, 1080));
    assert_eq!(scale(2.).scaled_extent((1920, 1080)), (3840, 2160));
    assert_eq!(scale(1.5).scaled_extent((1920, 1080)), (2880, 1620));
    // Math.round(960.5) === 961 and Math.max(1, Math.round(0.5)) === 1.
    assert_eq!(scale(0.5).scaled_extent((1921, 1)), (961, 1));
    assert_eq!(scale(1e-6).scaled_extent((1920, 1080)), (1, 1));
    // A Custom width: 1280 / 1920 of a 1920x1080 canvas, Math.round(1080 * 0.666...) === 720.
    assert_eq!(scale(1280. / 1920.).scaled_extent((1920, 1080)), (1280, 720));
    assert_eq!(scale(1e300).scaled_extent((2, 2)), (u32::MAX, u32::MAX), "saturates, never wraps");
}

#[test]
fn export_options_are_part_of_the_output_identity() {
    let plain = OutputSpec::new("frame", "rgba8", 64, 64, "srgb", "straight").unwrap();
    assert_eq!(plain.scale(), OutputScale::ONE);
    assert!(!plain.transparent_background());
    let scaled = plain.clone().with_export_options(scale(2.), false);
    let clear = plain.clone().with_export_options(OutputScale::ONE, true);
    assert_ne!(plain, scaled);
    assert_ne!(plain, clear);
    assert_eq!(plain, plain.clone().with_export_options(OutputScale::ONE, false));
    assert_eq!(scaled.dimensions(), (64, 64), "the options never resize the spec by themselves");
}

#[test]
fn scaled_export_sizes_the_project_spec_and_refuses_past_the_bound() {
    let full_hd = OutputSpec::new("frame", "rgba8", 1920, 1080, "srgb", "straight").unwrap();
    assert_eq!(full_hd.scaled_export(OutputScale::ONE, false).unwrap(), full_hd);
    let two = full_hd.scaled_export(scale(2.), true).unwrap();
    assert_eq!(two.dimensions(), (3840, 2160));
    assert_eq!((two.scale(), two.transparent_background()), (scale(2.), true));
    assert_eq!((two.kind(), two.format(), two.alpha_mode()), ("frame", "rgba8", "straight"));
    assert_eq!(two.color_interpretation(), "srgb");
    assert_eq!(full_hd.scaled_export(scale(1.5), false).unwrap().dimensions(), (2880, 1620));
    // 4096 / 1920 = 2.1333: the exact bound passes, a hair more does not.
    assert_eq!(full_hd.scaled_export(scale(4096. / 1920.), false).unwrap().dimensions(), (4096, 2304));
    assert_eq!(full_hd.scaled_export(scale(2.14), false), None);
    assert_eq!(full_hd.scaled_export(scale(3.), false), None);
    assert_eq!(OutputScale::MAX_SIDE, 4096);
}
