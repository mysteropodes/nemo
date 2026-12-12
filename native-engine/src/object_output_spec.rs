//! The object compositor's output contract: target size budget, what sits under the artwork and, for an export,
//! the modal's scale (#2375). Moved out of `object_compositor.rs` unchanged apart from those two export options.
use crate::compositor::{align_to, CompositorError};
use crate::object_render_scene::ScheduledObjectComposition;
use crate::scheduler::OutputScale;
use vello::kurbo::Affine;

const MAX_DIMENSION: u32 = 4096;
const MAX_PIXELS: u64 = 16_777_216;
const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// What the target is cleared to before the artwork: explicit white compatibility, the immutable project
/// witness' canvas background, or nothing at all (#2375 "transparent background", straight zero RGBA).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Under {
    White,
    Project,
    Transparent,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ObjectOutputSpec {
    pub(super) width: u32,
    pub(super) height: u32,
    under: Under,
    scale: OutputScale,
}

impl ObjectOutputSpec {
    pub(crate) fn new(width: u32, height: u32, mode: &str) -> Result<Self, CompositorError> {
        let under = match mode {
            "white-srgb-normal-rgba8-area" => Under::White,
            "project-srgb-normal-rgba8-area" => Under::Project,
            "transparent-srgb-normal-rgba8-area" => Under::Transparent,
            _ => return Err(CompositorError::new("unsupported object output mode")),
        };
        output_budget(width, height, MAX_DIMENSION)?;
        Ok(Self {
            width,
            height,
            under,
            scale: OutputScale::One,
        })
    }

    /// The scheduled frame's own output: its size, its scale and whether the project background is omitted.
    pub(super) fn scheduled(prepared: &ScheduledObjectComposition) -> Result<Self, CompositorError> {
        let spec = prepared.output_spec();
        let (width, height) = spec.dimensions();
        let mode = if spec.transparent_background() {
            "transparent-srgb-normal-rgba8-area"
        } else {
            "project-srgb-normal-rgba8-area"
        };
        Ok(Self::new(width, height, mode)?.with_scale(spec.scale()))
    }

    pub(crate) fn with_scale(mut self, scale: OutputScale) -> Self {
        self.scale = scale;
        self
    }

    pub(crate) fn scale(&self) -> OutputScale {
        self.scale
    }

    /// The straight RGBA the target is cleared to; `project` is read only in project mode.
    pub(crate) fn background_rgba8(&self, project: impl FnOnce() -> [u8; 4]) -> [u8; 4] {
        match self.under {
            Under::White => [255; 4],
            Under::Project => project(),
            Under::Transparent => [0; 4],
        }
    }

    /// The whole canvas-space scene drawn at the export scale: one uniform affine over every family, exactly as
    /// the baseline renders `canvas * scale` natively. At 1x the scene is left untouched (no re-encoding).
    pub(crate) fn scale_scene(&self, scene: &mut vello::Scene) {
        if self.scale == OutputScale::One {
            return;
        }
        let canvas = std::mem::take(scene);
        scene.append(&canvas, Some(Affine::scale(self.scale.factor())));
    }
}

/// Check both the GPU target and padded readback BEFORE either allocation.
pub(super) fn output_budget(width: u32, height: u32, device_max: u32) -> Result<(), CompositorError> {
    let dimension = MAX_DIMENSION.min(device_max);
    if width == 0 || height == 0 || width > dimension || height > dimension {
        return Err(CompositorError::new(
            "object output dimensions exceed budget",
        ));
    }
    let pixels = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or_else(|| CompositorError::new("object output pixel count overflow"))?;
    let row = width
        .checked_mul(4)
        .ok_or_else(|| CompositorError::new("object output row overflow"))?;
    let padded = align_to(row, wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let raw = pixels.checked_mul(4);
    let aligned = u64::from(padded).checked_mul(u64::from(height));
    if pixels > MAX_PIXELS
        || raw.is_none_or(|n| n > MAX_BYTES)
        || aligned.is_none_or(|n| n > MAX_BYTES)
    {
        return Err(CompositorError::new(
            "object RGBA allocation exceeds budget",
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/object_output_spec.rs"]
mod tests;
