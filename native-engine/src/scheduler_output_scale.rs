//! #2375: the export's scale (modal presets, 1.5x, Custom width and the render queue's resolution percent) as a
//! typed output property. The value is part of the output spec, so a scaled frame is a different scheduled
//! output than the 1x frame of the same snapshot.
use crate::scheduler::OutputSpec;

/// A finite factor > 0, held by its bits so it is `Eq`/`Ord` (positive finite floats order like their bits).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OutputScale(u64);

impl Default for OutputScale {
    fn default() -> Self {
        Self::ONE
    }
}

impl OutputScale {
    pub const ONE: Self = Self(0x3ff0_0000_0000_0000);
    /// The object compositor's per-side bound; a scaled target past it is refused, never cropped or reduced.
    pub const MAX_SIDE: u32 = 4096;

    /// Any finite factor > 0, or `None` (NaN, infinities, zero, negatives).
    pub fn from_factor(factor: f64) -> Option<Self> {
        (factor.is_finite() && factor > 0.).then(|| Self(factor.to_bits()))
    }

    pub fn factor(self) -> f64 {
        f64::from_bits(self.0)
    }

    /// `Math.max(1, Math.round(side * scale))` per side, as the baseline export sizes its target.
    pub fn scaled_extent(self, (width, height): (u32, u32)) -> (u32, u32) {
        // `as` saturates, so a huge factor lands past MAX_SIDE instead of wrapping.
        let side = |value: u32| ((f64::from(value) * self.factor() + 0.5).floor() as u32).max(1);
        (side(width), side(height))
    }
}

impl OutputSpec {
    /// The spec a 1x project output renders into for an export: sized by `scale`, carrying both options, or
    /// `None` when a scaled side passes `OutputScale::MAX_SIDE`.
    pub fn scaled_export(&self, scale: OutputScale, transparent: bool) -> Option<Self> {
        let (width, height) = scale.scaled_extent(self.dimensions());
        if width > OutputScale::MAX_SIDE || height > OutputScale::MAX_SIDE {
            return None;
        }
        Some(Self {
            width,
            height,
            ..self.clone()
        }
        .with_export_options(scale, transparent))
    }
}

#[cfg(test)]
#[path = "../tests/scheduler_output_scale.rs"]
mod tests;
