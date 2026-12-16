//! Staged native viewport policy; N16 owns real window/surface binding.
//!
//! This host borrows N12's device, queue, texture and view. A `SurfacePort`
//! returns an owned acquired-frame token which must be consumed before recovery.
//! N13 creates no GPU context, desktop window, renderer, or pixel readback path.

use crate::compositor::{CompositionResult, Compositor, ScheduledObjectCompositionResult};
use crate::object_render_scene::LiveObjectComposition;
use crate::render_scene::ScheduledFrameIdentity;
use crate::scheduler::{OutputScale, ViewGeneration, WorkId};
use std::collections::BTreeMap;

#[path = "object_viewport_consumer.rs"]
mod object_consumer;
#[path = "viewport_scene_overlay.rs"]
#[allow(dead_code)]
mod viewport_scene_overlay;
pub use object_consumer::ObjectViewportFrame;
#[path = "object_viewport_projection.rs"]
mod object_viewport_projection;
pub use object_viewport_projection::{
    ObjectPresentedFrame, ObjectPreviewNavigation, ObjectPreviewView, ObjectViewProjection,
    ViewportDisplayFilter,
};

#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalExtent { pub width: u32, pub height: u32 }
#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CssBounds { pub x: f64, pub y: f64, pub width: f64, pub height: f64 }
#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CssPoint { pub x: f64, pub y: f64 }
#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompositionEdges { pub x0: f64, pub y0: f64, pub x1: f64, pub y1: f64 }
#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CssEdges { pub x0: f64, pub y0: f64, pub x1: f64, pub y1: f64 }
#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceScalePolicy { StretchToSurface }

#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportMapping { css_bounds: CssBounds, physical: PhysicalExtent, composition: PhysicalExtent, reported_dpr: f64 }

/// The smallest preview scale: a tiny or collapsed surface still composes a usable frame.
const MIN_PREVIEW_SCALE: f64 = 1. / 16.;

#[rustfmt::skip]
impl ViewportMapping {
    pub fn new(css_bounds: CssBounds, physical: PhysicalExtent, composition: PhysicalExtent, reported_dpr: f64) -> Result<Self, ViewportError> {
        if !css_bounds.x.is_finite() || !css_bounds.y.is_finite() || !css_bounds.width.is_finite() || !css_bounds.height.is_finite()
            || css_bounds.width <= 0.0 || css_bounds.height <= 0.0 || physical.width == 0 || physical.height == 0
            || composition.width == 0 || composition.height == 0 || !reported_dpr.is_finite() || reported_dpr <= 0.0 { return Err(ViewportError::InvalidBounds); }
        Ok(Self { css_bounds, physical, composition, reported_dpr })
    }
    pub fn css_bounds(self) -> CssBounds { self.css_bounds }
    pub fn physical_extent(self) -> PhysicalExtent { self.physical }
    pub fn composition_extent(self) -> PhysicalExtent { self.composition }
    pub fn reported_dpr(self) -> f64 { self.reported_dpr }
    pub fn pointer_to_local_css(self, client: CssPoint) -> CssPoint { CssPoint { x: client.x - self.css_bounds.x, y: client.y - self.css_bounds.y } }
    pub fn pointer_to_physical(self, client: CssPoint) -> CssPoint { self.scale_point(client, self.physical) }
    pub fn pointer_to_composition(self, client: CssPoint) -> CssPoint { self.scale_point(client, self.composition) }
    pub fn selection_to_client(self, edges: CompositionEdges) -> Result<CssEdges, ViewportError> {
        let local = self.selection_to_local_css(edges)?;
        Ok(CssEdges { x0: self.css_bounds.x + local.x0, y0: self.css_bounds.y + local.y0, x1: self.css_bounds.x + local.x1, y1: self.css_bounds.y + local.y1 })
    }
    pub fn selection_to_local_css(self, edges: CompositionEdges) -> Result<CssEdges, ViewportError> {
        if ![edges.x0, edges.y0, edges.x1, edges.y1].iter().all(|value| value.is_finite()) || edges.x1 < edges.x0 || edges.y1 < edges.y0 { return Err(ViewportError::InvalidSelection); }
        let scale_x = self.css_bounds.width / f64::from(self.composition.width);
        let scale_y = self.css_bounds.height / f64::from(self.composition.height);
        Ok(CssEdges { x0: edges.x0 * scale_x, y0: edges.y0 * scale_y, x1: edges.x1 * scale_x, y1: edges.y1 * scale_y })
    }
    /// The output scale an on-screen preview composes at so the surface stretch is ~1:1 (baseline parity: the
    /// browser engine renders at the canvas backing store). Composition units stay document px for every mapping;
    /// only the target is resized. Uniform (the smaller axis ratio), down to 1/16, capped so no scaled side passes
    /// `OutputScale::MAX_SIDE`. An export never reads this.
    pub fn supersample_scale(self) -> OutputScale {
        let ratio = |physical: u32, composition: u32| f64::from(physical) / f64::from(composition);
        let fit = ratio(self.physical.width, self.composition.width).min(ratio(self.physical.height, self.composition.height));
        let cap = f64::from(OutputScale::MAX_SIDE) / f64::from(self.composition.width.max(self.composition.height));
        // Below 1x too: a surface smaller than the document (a 1x screen) composes at the surface's own size, as
        // the baseline renders at the canvas backing store, instead of a document-sized frame the display copy
        // must shrink (a two-tap linear shrink past ~1.5x skips texels and steps edges). Floored at 1/16.
        let factor = fit.min(cap).max(MIN_PREVIEW_SCALE);
        if factor == 1. { OutputScale::ONE } else { OutputScale::from_factor(factor).unwrap_or_default() }
    }
    fn scale_point(self, client: CssPoint, target: PhysicalExtent) -> CssPoint {
        CssPoint { x: (client.x - self.css_bounds.x) * f64::from(target.width) / self.css_bounds.width, y: (client.y - self.css_bounds.y) * f64::from(target.height) / self.css_bounds.height }
    }
}

#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceAttempt<F> { Acquired(F), Lost, Outdated, Timeout, Occluded }
#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettledSurfaceFrame { Presented, ValidationFailure, DeviceLost }
#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceRecoveryError { DeviceLost, Failed }
#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeferredAction { Timeout, Occluded }
#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FatalAction { ValidationFailure, DeviceLost, RetryLost, RetryOutdated, RecreateFailed, ReconfigureFailed }
#[rustfmt::skip]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewportStatus { Presented, StaleDiscarded, Deferred(DeferredAction), Failed(FatalAction) }
#[rustfmt::skip]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresentationReceipt { identity: ScheduledFrameIdentity, status: ViewportStatus }
#[rustfmt::skip]
impl PresentationReceipt { pub fn identity(&self) -> &ScheduledFrameIdentity { &self.identity } pub fn status(&self) -> &ViewportStatus { &self.status } }
#[rustfmt::skip]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewportError { InvalidBounds, InvalidPointer, InvalidSelection, Disposed, Unregistered(WorkId), IdentityMismatch(WorkId), CompositionExtentMismatch { expected: PhysicalExtent, actual: PhysicalExtent }, Fatal(FatalAction) }

/// Borrowed N12 resources; the exact retained GPU context and source/target
/// extents are explicit so a host cannot silently present through another GPU.
pub struct SurfacePresentation<'a> {
    pub instance: &'a wgpu::Instance,
    pub adapter: &'a wgpu::Adapter,
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub texture: &'a wgpu::Texture,
    pub texture_view: &'a wgpu::TextureView,
    pub source_extent: PhysicalExtent,
    pub surface_extent: PhysicalExtent,
    pub scale_policy: SurfaceScalePolicy,
    pub display_filter: ViewportDisplayFilter,
    pub identity: &'a ScheduledFrameIdentity,
}

/// A frame has been acquired. Consuming it is the only way to obtain its result.
pub trait AcquiredSurfaceFrame {
    fn settle(self) -> SettledSurfaceFrame;
}

/// N16 implements this with a same-GPU-context surface. The GAT ties an acquired
/// token to the mutable port borrow, so recovery cannot run while it still exists.
pub trait SurfacePort {
    type Frame<'port, 'source>: AcquiredSurfaceFrame
    where
        Self: 'port;
    fn acquire<'port, 'source>(
        &'port mut self,
        source: SurfacePresentation<'source>,
    ) -> SurfaceAttempt<Self::Frame<'port, 'source>>;
    fn recreate(&mut self, mapping: ViewportMapping) -> Result<(), SurfaceRecoveryError>;
    fn reconfigure(&mut self, mapping: ViewportMapping) -> Result<(), SurfaceRecoveryError>;
    fn dispose(&mut self);
    #[cfg(test)]
    fn simulated_acquire<'port>(
        &'port mut self,
        identity: &ScheduledFrameIdentity,
    ) -> SurfaceAttempt<Self::Frame<'port, 'port>>;
}

enum SurfaceEvent {
    Settled(SettledSurfaceFrame),
    Lost,
    Outdated,
    Timeout,
    Occluded,
}
fn consume_attempt<F: AcquiredSurfaceFrame>(attempt: SurfaceAttempt<F>) -> SurfaceEvent {
    match attempt {
        SurfaceAttempt::Acquired(frame) => SurfaceEvent::Settled(frame.settle()),
        SurfaceAttempt::Lost => SurfaceEvent::Lost,
        SurfaceAttempt::Outdated => SurfaceEvent::Outdated,
        SurfaceAttempt::Timeout => SurfaceEvent::Timeout,
        SurfaceAttempt::Occluded => SurfaceEvent::Occluded,
    }
}

fn acquire_source<P: SurfacePort>(port: &mut P, source: &SurfacePresentation<'_>) -> SurfaceEvent {
    consume_attempt(port.acquire(SurfacePresentation {
        instance: source.instance,
        adapter: source.adapter,
        device: source.device,
        queue: source.queue,
        texture: source.texture,
        texture_view: source.texture_view,
        source_extent: source.source_extent,
        surface_extent: source.surface_extent,
        scale_policy: source.scale_policy,
        display_filter: source.display_filter,
        identity: source.identity,
    }))
}

pub struct DesktopViewportHost<P> {
    port: P,
    mapping: ViewportMapping,
    pending: BTreeMap<WorkId, ScheduledFrameIdentity>,
    receipts: BTreeMap<WorkId, PresentationReceipt>,
    display_filters: BTreeMap<WorkId, ViewportDisplayFilter>,
    newest_generation: Option<ViewGeneration>,
    fatal: Option<FatalAction>,
    disposed: bool,
}

impl<P: SurfacePort> DesktopViewportHost<P> {
    /// Policy-only construction; injection cannot activate Tauri. N16 proves its same-context seam.
    pub fn new(port: P, mapping: ViewportMapping) -> Self {
        Self {
            port,
            mapping,
            pending: BTreeMap::new(),
            receipts: BTreeMap::new(),
            display_filters: BTreeMap::new(),
            newest_generation: None,
            fatal: None,
            disposed: false,
        }
    }
    pub fn surface_scale_policy(&self) -> SurfaceScalePolicy {
        SurfaceScalePolicy::StretchToSurface
    }
    pub fn mapping(&self) -> ViewportMapping {
        self.mapping
    }
    pub fn fatal_action(&self) -> Option<FatalAction> {
        self.fatal
    }
    pub fn resize(&mut self, mapping: ViewportMapping) -> Result<(), ViewportError> {
        self.ensure_active()?;
        if self.mapping.physical_extent() == mapping.physical_extent()
            && self.mapping.css_bounds() == mapping.css_bounds()
        {
            self.mapping = mapping;
            return Ok(());
        }
        if let Err(error) = self.port.reconfigure(mapping) {
            let action = match error {
                SurfaceRecoveryError::DeviceLost => FatalAction::DeviceLost,
                SurfaceRecoveryError::Failed => FatalAction::ReconfigureFailed,
            };
            return Err(self.latch(action));
        }
        self.mapping = mapping;
        Ok(())
    }
    pub fn pointer_intent(&self, client: CssPoint) -> Result<CssPoint, ViewportError> {
        self.ensure_active()?;
        if !client.x.is_finite() || !client.y.is_finite() {
            return Err(ViewportError::InvalidPointer);
        }
        Ok(self.mapping.pointer_to_composition(client))
    }
    pub fn selection_intent(&self, edges: CompositionEdges) -> Result<CssEdges, ViewportError> {
        self.ensure_active()?;
        self.mapping.selection_to_client(edges)
    }
    pub fn present_composition(
        &mut self,
        compositor: &Compositor,
        result: &CompositionResult,
    ) -> Result<PresentationReceipt, ViewportError> {
        self.present_source(SurfacePresentation {
            instance: compositor.instance(),
            adapter: compositor.adapter(),
            device: compositor.device(),
            queue: compositor.queue(),
            texture: result.texture(),
            texture_view: result.texture_view(),
            source_extent: PhysicalExtent {
                width: result.dimensions().0,
                height: result.dimensions().1,
            },
            surface_extent: self.mapping.physical_extent(),
            scale_policy: SurfaceScalePolicy::StretchToSurface,
            display_filter: ViewportDisplayFilter::None,
            identity: result.scheduled_identity(),
        })
    }
    pub(crate) fn present_scheduled_object(
        &mut self,
        compositor: &Compositor,
        result: &ScheduledObjectCompositionResult,
        live: &LiveObjectComposition<'_>,
    ) -> Result<PresentationReceipt, ViewportError> {
        let source = compositor
            .scheduled_object_surface(result, live)
            .map_err(|_| ViewportError::IdentityMismatch(result.identity().work_id()))?;
        let actual = PhysicalExtent {
            width: source.dimensions.0,
            height: source.dimensions.1,
        };
        // Current work/GPU/extent must be rechecked even for a cached receipt.
        self.require_extent(actual, source.identity)?;
        self.present_source(SurfacePresentation {
            instance: source.instance,
            adapter: source.adapter,
            device: source.device,
            queue: source.queue,
            texture: source.texture,
            texture_view: source.texture_view,
            source_extent: actual,
            surface_extent: self.mapping.physical_extent(),
            scale_policy: SurfaceScalePolicy::StretchToSurface,
            display_filter: self.display_filter(source.identity.work_id()),
            identity: source.identity,
        })
    }
    /// The source must be the composition extent at the scheduled output's own scale (1x unless the preview was
    /// supersampled, see `ViewportMapping::supersample_scale`); any other extent is refused.
    pub(crate) fn require_extent(
        &self,
        actual: PhysicalExtent,
        identity: &ScheduledFrameIdentity,
    ) -> Result<(), ViewportError> {
        let composition = self.mapping.composition_extent();
        let (width, height) = identity
            .evaluation_key()
            .output_spec()
            .scale()
            .scaled_extent((composition.width, composition.height));
        let expected = PhysicalExtent { width, height };
        if actual != expected {
            return Err(ViewportError::CompositionExtentMismatch { expected, actual });
        }
        Ok(())
    }
    fn present_source(
        &mut self,
        source: SurfacePresentation<'_>,
    ) -> Result<PresentationReceipt, ViewportError> {
        let identity = source.identity.clone();
        if self.display_filter(identity.work_id()) != source.display_filter {
            return Err(ViewportError::IdentityMismatch(identity.work_id()));
        }
        if let Some(receipt) = self.prepare_present(identity.clone())? {
            return Ok(receipt);
        }
        self.require_extent(source.source_extent, source.identity)?;
        let first = acquire_source(&mut self.port, &source);
        self.complete_event(identity, first, |port| acquire_source(port, &source))
    }
    pub fn pending_work_ids(&self) -> Vec<WorkId> {
        self.pending.keys().copied().collect()
    }
    pub fn dispose(&mut self) -> Vec<WorkId> {
        if self.disposed {
            return Vec::new();
        }
        let pending = self.pending_work_ids();
        self.pending.clear();
        self.display_filters.clear();
        self.port.dispose();
        self.disposed = true;
        pending
    }
    fn register_as(
        &mut self,
        work_id: WorkId,
        identity: ScheduledFrameIdentity,
    ) -> Result<(), ViewportError> {
        self.ensure_active()?;
        if let Some(existing) = self.pending.get(&work_id).or_else(|| {
            self.receipts
                .get(&work_id)
                .map(PresentationReceipt::identity)
        }) {
            return if existing == &identity {
                Ok(())
            } else {
                Err(ViewportError::IdentityMismatch(work_id))
            };
        }
        self.newest_generation = Some(
            self.newest_generation
                .map_or(identity.view_generation(), |value| {
                    value.max(identity.view_generation())
                }),
        );
        self.pending.insert(work_id, identity);
        Ok(())
    }
    fn prepare_present(
        &mut self,
        identity: ScheduledFrameIdentity,
    ) -> Result<Option<PresentationReceipt>, ViewportError> {
        if self.disposed {
            return Err(ViewportError::Disposed);
        }
        if let Some(receipt) = self.receipts.get(&identity.work_id()) {
            return if receipt.identity() == &identity {
                Ok(Some(receipt.clone()))
            } else {
                Err(ViewportError::IdentityMismatch(identity.work_id()))
            };
        }
        if let Some(action) = self.fatal {
            return Err(ViewportError::Fatal(action));
        }
        let registered = self
            .pending
            .get(&identity.work_id())
            .ok_or(ViewportError::Unregistered(identity.work_id()))?;
        if registered != &identity {
            return Err(ViewportError::IdentityMismatch(identity.work_id()));
        }
        if self
            .newest_generation
            .is_some_and(|latest| identity.view_generation() < latest)
        {
            return Ok(Some(
                self.terminal(identity, ViewportStatus::StaleDiscarded),
            ));
        }
        Ok(None)
    }
    fn complete_event<F>(
        &mut self,
        identity: ScheduledFrameIdentity,
        event: SurfaceEvent,
        mut retry: F,
    ) -> Result<PresentationReceipt, ViewportError>
    where
        F: FnMut(&mut P) -> SurfaceEvent,
    {
        match event {
            SurfaceEvent::Settled(SettledSurfaceFrame::Presented) => {
                Ok(self.terminal(identity, ViewportStatus::Presented))
            }
            SurfaceEvent::Settled(SettledSurfaceFrame::ValidationFailure) => {
                Ok(self.fatal_receipt(identity, FatalAction::ValidationFailure))
            }
            SurfaceEvent::Settled(SettledSurfaceFrame::DeviceLost) => {
                Ok(self.fatal_receipt(identity, FatalAction::DeviceLost))
            }
            SurfaceEvent::Timeout => Ok(self.deferred(identity, DeferredAction::Timeout)),
            SurfaceEvent::Occluded => Ok(self.deferred(identity, DeferredAction::Occluded)),
            SurfaceEvent::Lost | SurfaceEvent::Outdated => {
                let initial = event;
                let recovered = if matches!(initial, SurfaceEvent::Lost) {
                    self.port
                        .recreate(self.mapping)
                        .map_err(|error| match error {
                            SurfaceRecoveryError::DeviceLost => FatalAction::DeviceLost,
                            SurfaceRecoveryError::Failed => FatalAction::RecreateFailed,
                        })
                } else {
                    self.port
                        .reconfigure(self.mapping)
                        .map_err(|error| match error {
                            SurfaceRecoveryError::DeviceLost => FatalAction::DeviceLost,
                            SurfaceRecoveryError::Failed => FatalAction::ReconfigureFailed,
                        })
                };
                if let Err(action) = recovered {
                    return Ok(self.fatal_receipt(identity, action));
                }
                match retry(&mut self.port) {
                    SurfaceEvent::Settled(SettledSurfaceFrame::Presented) => {
                        Ok(self.terminal(identity, ViewportStatus::Presented))
                    }
                    SurfaceEvent::Settled(SettledSurfaceFrame::ValidationFailure) => {
                        Ok(self.fatal_receipt(identity, FatalAction::ValidationFailure))
                    }
                    SurfaceEvent::Settled(SettledSurfaceFrame::DeviceLost) => {
                        Ok(self.fatal_receipt(identity, FatalAction::DeviceLost))
                    }
                    SurfaceEvent::Timeout => Ok(self.deferred(identity, DeferredAction::Timeout)),
                    SurfaceEvent::Occluded => Ok(self.deferred(identity, DeferredAction::Occluded)),
                    SurfaceEvent::Lost => Ok(self.fatal_receipt(identity, FatalAction::RetryLost)),
                    SurfaceEvent::Outdated => {
                        Ok(self.fatal_receipt(identity, FatalAction::RetryOutdated))
                    }
                }
            }
        }
    }
    fn deferred(
        &self,
        identity: ScheduledFrameIdentity,
        action: DeferredAction,
    ) -> PresentationReceipt {
        PresentationReceipt {
            identity,
            status: ViewportStatus::Deferred(action),
        }
    }
    fn terminal(
        &mut self,
        identity: ScheduledFrameIdentity,
        status: ViewportStatus,
    ) -> PresentationReceipt {
        let receipt = PresentationReceipt {
            identity: identity.clone(),
            status,
        };
        self.pending.remove(&identity.work_id());
        self.receipts.insert(identity.work_id(), receipt.clone());
        receipt
    }
    fn fatal_receipt(
        &mut self,
        identity: ScheduledFrameIdentity,
        action: FatalAction,
    ) -> PresentationReceipt {
        self.fatal = Some(action);
        self.terminal(identity, ViewportStatus::Failed(action))
    }
    fn latch(&mut self, action: FatalAction) -> ViewportError {
        self.fatal = Some(action);
        ViewportError::Fatal(action)
    }
    fn ensure_active(&self) -> Result<(), ViewportError> {
        if self.disposed {
            Err(ViewportError::Disposed)
        } else if let Some(action) = self.fatal {
            Err(ViewportError::Fatal(action))
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
#[path = "../tests/object_desktop_viewport.rs"]
mod object_tests;
