//! #2375: the export modal's scale (0.5/1/2/3/4) and transparent background on the private object PNG route.
//! The request keeps naming the 1x project output (the owner still proves it); the frames render into the
//! scaled spec built here, which carries both options to the compositor.
use crate::native_application_contract::{host_error, HostResult};
use native_engine::scheduler::{OutputScale, OutputSpec};
use serde::Deserialize;

/// The object compositor's dimension bound (`object_output_spec.rs`).
const MAX_DIMENSION: u32 = 4096;

/// `scale` may be absent but never `null`.
pub(super) fn non_null_scale<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    f64::deserialize(d).map(Some)
}

/// The spec the frames are rendered into, or a typed refusal: an off-list scale, a scaled side above the
/// compositor bound, or either option on a format other than PNG (SVG, Lottie and Rive have no raster target).
pub(super) fn render_output(
    scale: Option<f64>,
    transparent_background: bool,
    png: bool,
    project: &OutputSpec,
) -> HostResult<OutputSpec> {
    let invalid = |message: &str| host_error("invalid_request", message.to_string());
    let scale = match scale {
        None => OutputScale::One,
        Some(factor) => OutputScale::from_factor(factor)
            .ok_or_else(|| invalid("object export scale must be 0.5, 1, 2, 3 or 4"))?,
    };
    if !png && (scale != OutputScale::One || transparent_background) {
        return Err(invalid("object export scale and transparency apply to PNG only"));
    }
    project
        .scaled_export(scale, transparent_background, MAX_DIMENSION)
        .ok_or_else(|| {
            let (width, height) = scale.scaled_extent(project.dimensions());
            host_error(
                "unavailable",
                format!("a {width}x{height} export exceeds the native {MAX_DIMENSION} px frame bound"),
            )
        })
}
