//! #2372 stroke gradient along the path: the baseline `serP` member `strokeGradientAlongPath` (1065e9d8 timeline.js
//! `p-strokegrad-along`, engine-bridge.js buildSceneJson, export.js `lottieGradientAlongPathShapes`), stored as authored: the
//! colour at the start of the stroke (`from`) and at its end (`to`). The baseline reads each through `cssColorToRgba`, which
//! takes `#rgb`, `#rrggbb` or `#rrggbbaa` (the alpha byte multiplies the item opacity); any other spelling is refused here,
//! never coerced. Nothing else is stored: the piece count and colours are derived from the drawn path at paint time.
use crate::object_document::object_deserialize;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct StrokeAlong {
    pub(crate) from: String,
    pub(crate) to: String,
}
object_deserialize!(StrokeAlong {
    from: String,
    to: String
});

/// `#rgb`, `#rrggbb` or `#rrggbbaa` as straight channels 0..1 (alpha 1 when the spelling has none).
pub(crate) fn along_rgba(text: &str) -> Option<[f64; 4]> {
    let digits = text.strip_prefix('#')?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let long: String = match digits.len() {
        3 => digits.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => digits.to_string(),
        _ => return None,
    };
    let byte = |at: usize| u8::from_str_radix(&long[at..at + 2], 16).ok().map(|v| f64::from(v) / 255.0);
    let alpha = if long.len() == 8 { byte(6)? } else { 1.0 };
    Some([byte(0)?, byte(2)?, byte(4)?, alpha])
}

impl StrokeAlong {
    /// Both ends are colours the baseline's reader accepts.
    pub(crate) fn valid(&self) -> bool {
        along_rgba(&self.from).is_some() && along_rgba(&self.to).is_some()
    }

    /// The two ends as `lottieHexToRGBA(hex, 1)` reads them for `lottieGradientAlongPathShapes` (export.js @1065e9d8): red, green
    /// and blue only (an alpha byte is not read there, every piece is written opaque).
    pub(crate) fn lottie_rgb(&self) -> Option<[[f64; 3]; 2]> {
        let (a, b) = (along_rgba(&self.from)?, along_rgba(&self.to)?);
        Some([[a[0], a[1], a[2]], [b[0], b[1], b[2]]])
    }
}
