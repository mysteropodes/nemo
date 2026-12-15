//! Closed session-only viewport choices and proof of the actual painted affine.
use crate::desktop_viewport::{DesktopViewportHost, PresentationReceipt, SurfacePort, ViewportError};
use serde::{Deserialize, Serialize};

/// Session-only color check applied to the final surface, never to export pixels.
/// The `-mirrored` variants also flip the presented image horizontally: the Labs
/// mirror check (#2374), a view-only display transform like the color checks.
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ViewportDisplayFilter {
    #[default]
    None,
    Values,
    Contrast,
    Dim,
    Mirrored,
    ValuesMirrored,
    ContrastMirrored,
    DimMirrored,
}

impl<P: SurfacePort> DesktopViewportHost<P> {
    pub fn register(
        &mut self,
        identity: crate::render_scene::ScheduledFrameIdentity,
    ) -> Result<(), ViewportError> {
        self.register_with_display_filter(identity, ViewportDisplayFilter::None)
    }

    /// Retire exactly the scheduler work terminalized by document replacement;
    /// retained terminal receipts keep their immutable filter binding.
    pub fn reconcile_replaced(
        &mut self,
        work_ids: &[crate::scheduler::WorkId],
    ) -> Vec<crate::scheduler::WorkId> {
        work_ids
            .iter()
            .copied()
            .filter(|id| {
                if self.pending.remove(id).is_none() {
                    return false;
                }
                self.display_filters.remove(id);
                true
            })
            .collect()
    }

    /// An admitted work identity has one immutable display filter, including
    /// deferred retries and cached terminal receipts. A change needs fresh work.
    pub fn register_with_display_filter(
        &mut self,
        identity: crate::render_scene::ScheduledFrameIdentity,
        filter: ViewportDisplayFilter,
    ) -> Result<(), ViewportError> {
        self.ensure_active()?;
        let id = identity.work_id();
        if self
            .display_filters
            .get(&id)
            .is_some_and(|old| *old != filter)
        {
            return Err(ViewportError::IdentityMismatch(id));
        }
        self.register_as(id, identity)?;
        self.display_filters.insert(id, filter);
        Ok(())
    }

    pub fn display_filter(&self, work: crate::scheduler::WorkId) -> ViewportDisplayFilter {
        self.display_filters.get(&work).copied().unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ObjectPreviewView {
    #[default]
    Canvas,
    StoredCamera,
}

/// Desired viewport only; never serialized into a document or used for export.
/// `rotation` is the baseline canvas rotation (radians, `state.canvasRotation`): a view-only spin of the
/// artboard about its own centre, applied before the screen-space pan. It is optional on the wire and
/// omitted when zero, so an unrotated request and receipt keep their exact previous shape.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ObjectPreviewNavigation {
    zoom: f64,
    pan: [f64; 2],
    #[serde(default, skip_serializing_if = "unrotated")]
    rotation: f64,
}
fn unrotated(rotation: &f64) -> bool {
    *rotation == 0.
}
impl Default for ObjectPreviewNavigation {
    fn default() -> Self {
        Self {
            zoom: 1.,
            pan: [0., 0.],
            rotation: 0.,
        }
    }
}
impl ObjectPreviewNavigation {
    pub fn new(zoom: f64, pan: [f64; 2]) -> Result<Self, String> {
        Self::rotated(zoom, pan, 0.)
    }
    pub fn rotated(zoom: f64, pan: [f64; 2], rotation: f64) -> Result<Self, String> {
        let value = Self {
            zoom,
            pan: pan.map(|n| if n == 0. { 0. } else { n }),
            rotation: if rotation == 0. { 0. } else { rotation },
        };
        value.validate()?;
        Ok(value)
    }
    pub fn validate(self) -> Result<(), String> {
        if !self.zoom.is_finite()
            || self.zoom <= 0.
            || self.pan.iter().any(|n| !n.is_finite())
            || !self.rotation.is_finite()
        {
            return Err(
                "native preview navigation requires finite positive zoom, finite pan and finite rotation"
                    .into(),
            );
        }
        Ok(())
    }
    pub fn zoom(self) -> f64 {
        self.zoom
    }
    pub fn pan(self) -> [f64; 2] {
        self.pan
    }
    pub fn rotation(self) -> f64 {
        if self.rotation == 0. {
            0.
        } else {
            self.rotation
        }
    }
    /// The producer owns the one canonical cache identity. This downward port is
    /// available exactly when viewport composition's source provider is built.
    #[cfg(all(feature = "application", feature = "project_media_codec"))]
    pub fn quality(self, mode: ObjectPreviewView) -> String {
        crate::object_render_scene::object_rotated_viewport_quality(
            mode == ObjectPreviewView::StoredCamera,
            self.zoom,
            self.pan,
            self.rotation(),
        )
    }
    /// The live viewport witness of exactly this navigation (zoom, pan and canvas rotation), through the
    /// one viewport producer; the stored camera, the document and every export are untouched.
    #[cfg(all(feature = "application", feature = "project_media_codec"))]
    pub fn compose(
        self,
        plan: &crate::object_render_scene::ObjectPaintPlan,
        expected: &crate::object_frame_packet::ObjectFrameSelector<'_>,
        previous: Option<&crate::object_render_scene::ObjectCompositionWitness>,
        mode: ObjectPreviewView,
    ) -> Result<
        crate::object_render_scene::ObjectCompositionWitness,
        crate::object_render_scene::ObjectSceneError,
    > {
        crate::object_render_scene::prepare_object_rotated_viewport_composition(
            plan,
            expected,
            previous,
            mode == ObjectPreviewView::StoredCamera,
            self.zoom,
            self.pan,
            self.rotation(),
        )
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectViewProjection {
    pub mode: ObjectPreviewView,
    pub navigation: ObjectPreviewNavigation,
    pub camera_available: bool,
    pub document_to_composition: [f64; 6],
    pub composition_to_document: [f64; 6],
}
impl ObjectViewProjection {
    pub fn from_transform(
        mode: ObjectPreviewView,
        forward: [f64; 6],
        camera_available: bool,
    ) -> Result<Self, String> {
        Self::from_navigation(
            mode,
            ObjectPreviewNavigation::default(),
            forward,
            camera_available,
        )
    }
    pub fn from_navigation(
        mode: ObjectPreviewView,
        navigation: ObjectPreviewNavigation,
        forward: [f64; 6],
        camera_available: bool,
    ) -> Result<Self, String> {
        navigation.validate()?;
        let [a, b, c, d, e, f] = forward;
        let determinant = a * d - b * c;
        if forward.iter().any(|n| !n.is_finite()) || !determinant.is_finite() || determinant == 0. {
            return Err("native preview coordinate transform is not invertible".into());
        }
        let inverse = [
            d / determinant,
            -b / determinant,
            -c / determinant,
            a / determinant,
            (c * f - d * e) / determinant,
            (b * e - a * f) / determinant,
        ];
        if inverse.iter().any(|n| !n.is_finite()) {
            return Err("native preview inverse transform is unavailable".into());
        }
        Ok(Self {
            mode,
            navigation,
            camera_available,
            document_to_composition: forward,
            composition_to_document: inverse,
        })
    }
}
#[derive(Debug)]
pub struct ObjectPresentedFrame {
    pub receipt: PresentationReceipt,
    pub view: ObjectViewProjection,
    /// What the renderer did with the onion / Ghost All settings of the request (`None`: none were asked for).
    #[cfg(all(feature = "application", feature = "project_media_codec"))]
    pub ghosts: Option<crate::object_render_scene::GhostReceipt>,
}
