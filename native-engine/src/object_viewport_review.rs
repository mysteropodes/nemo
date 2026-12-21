//! #2371 Review view, slice 3: the viewport-only "Tout / Mes traits / Corrections" cycle and the owner-colour outline.
//! Baseline origin/main: `state.revisionView` (app.js:320, session only) cycles all -> mine -> revisions
//! (timeline.js:11191-11202) and is read by the live scene builder only (engine-bridge.js:1334-1344, `buildSceneJson`):
//! 'mine' leaves out every item another profile owns (an unowned item stays, and a ghost keeps its original author),
//! 'revisions' keeps only the review ghosts and the active corrections (`revisionParentId`). Then the editor overlay
//! `buildRevisionOutlineItems` (engine-bridge.js:3408-3430) dashes every active correction another profile made, in its
//! owner colour (`#ff8800` when it has none), `(strokeWidth || 2) + 3` screen px wide with 5/4 screen px dashes, unless the
//! view is 'mine', and only when there is a profile. An export never reads either: only a viewport witness carries this,
//! so the plain viewport's cached frame can never be mistaken for a filtered one.
use crate::object_frame_packet::ObjectRecord;
use crate::object_render_scene::{ObjectCompositionWitness, ObjectSceneError, PaintEntry};
use serde::{Deserialize, Serialize};
use vello::kurbo::{Affine, BezPath, Stroke};
use vello::peniko::Color;

/// Longest profile id the review tags admit (`REVIEW_TEXT_MAX` of the record).
const OWNER_ID_MAX: usize = 1024;
/// Baseline outline: `(c.strokeWidth || 2) + 3` and `[5, 4]`, all in screen px.
const OUTLINE_EXTRA_PX: f64 = 3.;
const DASH_PX: [f64; 2] = [5., 4.];
/// `cssColorToRgba(c.data.ownerColor || '#ff8800', 1) || [255, 136, 0, 230]`.
const FALLBACK_COLOR: [u8; 4] = [255, 136, 0, 230];

/// The baseline `state.revisionView`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewView {
    All,
    Mine,
    Revisions,
}

/// What a viewport request asks for: the view, and the current profile id when there is a profile.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewportReviewRequest {
    pub view: ReviewView,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<String>,
}

impl ViewportReviewRequest {
    /// Bounded and well-formed, or the reason it is not.
    pub fn validate(&self) -> Result<(), &'static str> {
        match &self.owner_id {
            Some(id) if id.is_empty() || id.chars().count() > OWNER_ID_MAX => Err("review view owner id is invalid"),
            _ => Ok(()),
        }
    }
}

/// The part of the viewport's canonical cache identity that belongs to the Review view: the view, the profile and the
/// display scale the outline is drawn at.
pub fn viewport_review_quality_suffix(review: &ViewportReviewRequest, display_scale: f64) -> String {
    let view = match review.view {
        ReviewView::All => "all",
        ReviewView::Mine => "mine",
        ReviewView::Revisions => "revisions",
    };
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in review.owner_id.as_deref().unwrap_or("").bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    let owner = if review.owner_id.is_some() { "1" } else { "0" };
    format!("+review:{view}:{owner}:{hash:016x}:{:016x}", display_scale.to_bits())
}

/// The viewport-only filters a witness carries; an export witness keeps the default (nothing filtered).
#[derive(Debug, Clone, Default)]
pub(crate) struct ViewportFilter {
    /// #2373: the Shadow guides switch is off.
    pub(crate) hide_shadow: bool,
    /// #2371: the Review view, with the baseline `view.zoom` its outline is measured in.
    pub(crate) review: Option<ViewportReview>,
    /// The host's target when it frames the project canvas, centred, in a larger one (the baseline canvas fills the whole
    /// canvas area); `None` when the target is the canvas itself. Framing moves the camera, which keeps identities apart.
    pub(crate) frame: Option<(u32, u32)>,
}

#[derive(Debug, Clone)]
pub(crate) struct ViewportReview {
    view: ReviewView,
    owner_id: Option<String>,
    zoom: f64,
}

/// One dashed owner-colour outline of an active correction, in artwork units.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ReviewOutline {
    pub(crate) rgba: [u8; 4],
    pub(crate) width: f64,
    pub(crate) dashes: [f64; 2],
}

impl ObjectCompositionWitness {
    /// Filter and outline this VIEWPORT witness for the Review view. `display_scale` is screen px per composition px; the
    /// witness' own camera / navigation scale completes the baseline `view.zoom`. An export witness refuses it.
    pub fn with_viewport_review(
        mut self,
        review: &ViewportReviewRequest,
        display_scale: f64,
    ) -> Result<Self, ObjectSceneError> {
        if !self.viewport {
            return Err(ObjectSceneError::WrongSnapshot);
        }
        let zoom = display_scale * self.camera.map_or(1., |m| m[0].hypot(m[1]));
        if review.validate().is_err() || !(zoom.is_finite() && zoom > 0.) {
            return Err(ObjectSceneError::UnsupportedGeometry {
                source_object_index: 0,
                reason: "viewport review view unavailable",
            });
        }
        let base = self
            .viewport_quality
            .take()
            .ok_or(ObjectSceneError::WrongSnapshot)?;
        self.viewport_quality = Some(format!(
            "{base}{}",
            viewport_review_quality_suffix(review, display_scale)
        ));
        self.viewport_filter.review = Some(ViewportReview {
            view: review.view,
            owner_id: review.owner_id.clone(),
            zoom,
        });
        Ok(self)
    }

    /// The Review view of this witness; `None` for every export and for a viewport that asked for none.
    pub(crate) fn viewport_review(&self) -> Option<&ViewportReview> {
        self.viewport_filter.review.as_ref()
    }
}

fn entry_record<'e>(entry: &'e PaintEntry<'_>) -> Option<&'e ObjectRecord> {
    match entry {
        PaintEntry::Contour(command) => Some(command.source().record()),
        PaintEntry::Component(paint) => Some(&paint.record),
        PaintEntry::Duplicator(paint) => Some(&paint.record),
        _ => None,
    }
}

/// The path an outline follows: the item's painted geometry.
pub(crate) fn entry_path<'e>(entry: &'e PaintEntry<'_>) -> Option<&'e BezPath> {
    match entry {
        PaintEntry::Contour(command) => Some(command.path()),
        PaintEntry::Component(paint) => Some(&paint.path),
        PaintEntry::Duplicator(paint) => Some(&paint.path),
        _ => None,
    }
}

fn owner(record: &ObjectRecord) -> Option<&str> {
    record
        .vector_ext
        .value()
        .and_then(|ext| ext.review.value())
        .and_then(|tags| tags.owner_id.value())
        .map(String::as_str)
}

fn is_correction(record: &ObjectRecord) -> bool {
    record
        .vector_ext
        .value()
        .and_then(|ext| ext.review.value())
        .is_some_and(|tags| tags.revision_parent_id.value().is_some())
}

fn owner_color(record: &ObjectRecord) -> [u8; 4] {
    let color = record
        .vector_ext
        .value()
        .and_then(|ext| ext.review.value())
        .and_then(|tags| tags.owner_color.value())
        .map_or("#ff8800", String::as_str);
    hex_rgba(color).unwrap_or(FALLBACK_COLOR)
}

/// `#rgb`, `#rrggbb` or `#rrggbbaa` at alpha 1, as `cssColorToRgba(color, 1)` reads a hex colour.
fn hex_rgba(color: &str) -> Option<[u8; 4]> {
    let hex = color.strip_prefix('#')?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |s: &str| u8::from_str_radix(s, 16).ok();
    match hex.len() {
        3 => {
            let d: Vec<u8> = hex.chars().map(|c| byte(&c.to_string()).map(|v| v * 17)).collect::<Option<_>>()?;
            Some([d[0], d[1], d[2], 255])
        }
        6 | 8 => Some([byte(&hex[0..2])?, byte(&hex[2..4])?, byte(&hex[4..6])?, 255]),
        _ => None,
    }
}

impl ViewportReview {
    /// Whether the view leaves this item out of the viewport (engine-bridge.js:1334-1344).
    pub(crate) fn hides(&self, entry: &PaintEntry<'_>) -> bool {
        let record = entry_record(entry);
        match self.view {
            ReviewView::All => false,
            // `c.data.ownerId && state.userProfile && c.data.ownerId !== state.userProfile.id`
            ReviewView::Mine => match (record.and_then(owner), self.owner_id.as_deref()) {
                (Some(owner), Some(me)) => owner != me,
                _ => false,
            },
            // Only a review ghost or an active correction stays. A video slot is no item of the layer in the baseline (it is
            // drawn before the item loop), so it stays; every other item without the tags is left out.
            ReviewView::Revisions => match record {
                Some(record) => !(record.is_revision_ghost() || is_correction(record)),
                None => !matches!(entry, PaintEntry::Video(_)),
            },
        }
    }

    /// The dashed outline of an active correction another profile made, or `None` (engine-bridge.js:3408-3430).
    pub(crate) fn outline(&self, entry: &PaintEntry<'_>) -> Option<ReviewOutline> {
        let me = self.owner_id.as_deref()?;
        if self.view == ReviewView::Mine {
            return None;
        }
        let record = entry_record(entry)?;
        if !is_correction(record) || record.is_revision_ghost() || owner(record) == Some(me) {
            return None;
        }
        if record.geometry.segments.len() < 2 {
            return None;
        }
        let authored = record.vector.value().and_then(|v| v.stroke_width.as_f64()).unwrap_or(0.);
        let width = if authored != 0. && authored.is_finite() { authored } else { 2. };
        Some(ReviewOutline {
            rgba: owner_color(record),
            width: (width + OUTLINE_EXTRA_PX) / self.zoom,
            dashes: [DASH_PX[0] / self.zoom, DASH_PX[1] / self.zoom],
        })
    }
}

/// The outline of one entry with the path it follows, kept until the artwork is painted (the outlines sit over it).
pub(crate) fn outline_of(review: &ViewportReview, entry: &PaintEntry<'_>) -> Option<(ReviewOutline, BezPath)> {
    Some((review.outline(entry)?, entry_path(entry)?.clone()))
}

/// Draw the collected outlines over the artwork, in the artwork scene (the camera / navigation applies once).
pub(crate) fn draw_review_outlines(outlines: &[(ReviewOutline, BezPath)], scene: &mut vello::Scene) {
    for (outline, path) in outlines {
        let [r, g, b, a] = outline.rgba;
        let stroke = Stroke::new(outline.width).with_dashes(0., outline.dashes);
        scene.stroke(&stroke, Affine::IDENTITY, Color::from_rgba8(r, g, b, a), None, path);
    }
}
