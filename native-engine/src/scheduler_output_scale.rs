//! #2375: the export modal's closed scale list (0.5/1/2/3/4) as a typed output property. The value is part of
//! the output spec, so a scaled frame is a different scheduled output than the 1x frame of the same snapshot.
use crate::scheduler::OutputSpec;

/// The baseline export modal's scale options; anything else is refused where the request is admitted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OutputScale {
    Half,
    #[default]
    One,
    Two,
    Three,
    Four,
}

impl OutputScale {
    /// The exact allow-listed factor, or `None` (NaN, infinities, 7, 1.5 ... are all refused).
    pub fn from_factor(factor: f64) -> Option<Self> {
        [Self::Half, Self::One, Self::Two, Self::Three, Self::Four]
            .into_iter()
            .find(|scale| scale.factor() == factor)
    }

    pub fn factor(self) -> f64 {
        match self {
            Self::Half => 0.5,
            Self::One => 1.,
            Self::Two => 2.,
            Self::Three => 3.,
            Self::Four => 4.,
        }
    }

    /// `Math.max(1, Math.round(side * scale))` per side, as the baseline export sizes its target.
    pub fn scaled_extent(self, (width, height): (u32, u32)) -> (u32, u32) {
        let side = |value: u32| ((f64::from(value) * self.factor() + 0.5).floor() as u32).max(1);
        (side(width), side(height))
    }
}

impl OutputSpec {
    /// The spec a 1x project output renders into for an export: sized by `scale`, carrying both options, or
    /// `None` when a scaled side passes `max_side` (the caller's compositor bound; never cropped or reduced).
    pub fn scaled_export(&self, scale: OutputScale, transparent: bool, max_side: u32) -> Option<Self> {
        let (width, height) = scale.scaled_extent(self.dimensions());
        if width > max_side || height > max_side {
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
