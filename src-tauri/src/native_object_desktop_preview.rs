//! Private strict-byte desktop adapter; common SDK/MCP availability is unchanged.
use crate::application_mcp::ApplicationMcp;
use crate::native_application_contract::{
    bounded_id, host_error, require_api_instance, require_main, work_label, HostResult,
    NativePreviewReceipt, OutputSpecInput, ViewportInput,
};
use crate::native_application_viewport::{self as viewport_host, NativeViewportConsumer};
use crate::native_dispatch::{
    NativeObjectHost, ObjectPreviewAhead, ObjectPreviewObserver, ObservedObjectPreview,
};
use native_engine::{
    compositor::Compositor,
    desktop_viewport::{
        DesktopViewportHost, ObjectPresentedFrame, ObjectPreviewNavigation, ObjectPreviewView,
        ObjectViewProjection, SurfacePort, ViewportDisplayFilter,
    },
    object_document::FrameScopeKind,
    object_frame_packet::ObjectFrameSelector,
    object_render_scene::{GhostReceipt, GhostUnderlayRequest, ViewportReviewRequest},
    scheduler::{OutputScale, OutputSpec},
};
use serde::{Deserialize, Serialize};
use tauri::Manager;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ObjectPreviewReceipt {
    #[serde(flatten)]
    pub(crate) preview: NativePreviewReceipt,
    pub(crate) view: ObjectViewProjection,
    pub(crate) display_filter: ViewportDisplayFilter,
    /// The checker was painted behind the artwork; absent when not asked for.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) alpha_checker: bool,
    /// The items were drawn as outlines (#2372); absent when not asked for.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) current_outline: bool,
    /// The Shadow Brush guide lines were left out (#2373); absent when not asked for.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) hide_shadow_guides: bool,
    /// The layers the renderer painted alone (#2371); absent when none were asked for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) solo_layers: Vec<String>,
    /// The Review view the renderer filtered and outlined the frame with (#2371); absent when none was asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) review: Option<ViewportReviewRequest>,
    /// What the renderer did with the request's onion / Ghost All settings; absent when none were asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) ghosts: Option<GhostReceipt>,
}
impl std::ops::Deref for ObjectPreviewReceipt {
    type Target = NativePreviewReceipt;
    fn deref(&self) -> &Self::Target {
        &self.preview
    }
}

const MAX_BYTES: usize = 8192;
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
/// Exact read-side preview admission for the current external revision. This
/// is not an acknowledgment and never authorizes a document command.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PreviewRevisionProof {
    pub(crate) subscription_id: String,
    pub(crate) event: PreviewRevisionEvent,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PreviewRevisionEvent {
    pub(crate) instance_id: String,
    pub(crate) document_id: String,
    pub(crate) lifecycle_generation: u64,
    pub(crate) request_id: String,
    pub(crate) from_revision: u64,
    pub(crate) to_revision: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ObjectPreviewRequest {
    pub(crate) api_version: u32,
    pub(crate) request_id: String,
    pub(crate) instance_id: String,
    pub(crate) document_id: String,
    pub(crate) content_revision: u64,
    pub(crate) document_snapshot_id: String,
    pub(crate) lifecycle_generation: u64,
    pub(crate) context_id: String,
    pub(crate) scope_kind: FrameScopeKind,
    pub(crate) frame: u32,
    pub(crate) output_spec: OutputSpecInput,
    pub(crate) viewport: ViewportInput,
    #[serde(default)]
    pub(crate) view_mode: ObjectPreviewView,
    #[serde(default)]
    pub(crate) navigation: ObjectPreviewNavigation,
    #[serde(default)]
    pub(crate) display_filter: ViewportDisplayFilter,
    /// "Show transparency" (#2373): the renderer paints the baseline checker behind the artwork in place of the document
    /// background (viewport only, never an export).
    #[serde(default)]
    pub(crate) alpha_checker: bool,
    /// "Current frame outline" (#2372): the renderer draws the items of the presented frame as outlines (viewport only, never an
    /// export, never persisted).
    #[serde(default)]
    pub(crate) current_outline: bool,
    /// "Shadow guides" switched off (#2373): the renderer leaves the shadow-tagged items out of the presented frame (viewport only,
    /// never an export, never persisted).
    #[serde(default)]
    pub(crate) hide_shadow_guides: bool,
    /// The Solo view of the layers (#2371, baseline `layerIsEffectivelyVisible`): while any listed layer belongs to the shown
    /// context only the listed layers (and the children of a listed folder layer) are painted. A session view fact, sorted and
    /// unique, bounded; never a command, never persisted (viewport only here, an export carries its own copy).
    #[serde(default)]
    pub(crate) solo_layers: Vec<String>,
    /// The Review view (#2371, baseline `state.revisionView` and the profile id): the renderer leaves out what the view hides and
    /// outlines another profile's active corrections (viewport only, never an export, never persisted).
    #[serde(default)]
    pub(crate) review: Option<ViewportReviewRequest>,
    /// Onion skin / Ghost All composed under the live frame by the native renderer (viewport only, never an export).
    #[serde(default)]
    pub(crate) ghosts: Option<GhostUnderlayRequest>,
    pub(crate) revision_sync: Option<PreviewRevisionProof>,
    /// The edit a drag holds: this frame shows the document as that command would leave it. Nothing is committed.
    #[serde(default)]
    pub(crate) held_edit: Option<HeldEdit>,
    #[serde(default)]
    pub(crate) cancelled_before_dispatch: bool,
}

/// The command the release of the drag will send, unsent.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HeldEdit {
    pub(crate) operation: String,
    pub(crate) payload: serde_json::Value,
}
/// A held edit carries its command's payload, which its own dispatcher bounds; an ordinary preview keeps `MAX_BYTES`.
const MAX_HELD_BYTES: usize = 65_536 + MAX_BYTES;
impl ObjectPreviewRequest {
    fn selector(&self) -> ObjectFrameSelector<'_> {
        ObjectFrameSelector {
            instance_id: &self.instance_id,
            document_id: &self.document_id,
            content_revision: self.content_revision,
            document_snapshot_id: &self.document_snapshot_id,
            context_id: &self.context_id,
            scope_kind: self.scope_kind.clone(),
            frame: self.frame,
        }
    }
}
/// The Solo set of a request (#2371): bounded, strictly ascending (so unique), every entry a bounded id.
pub(crate) const MAX_SOLO_LAYERS: usize = 512;
pub(crate) fn valid_solo(layers: &[String]) -> bool {
    layers.len() <= MAX_SOLO_LAYERS && layers.iter().all(|id| bounded_id(id)) && layers.windows(2).all(|pair| pair[0] < pair[1])
}
pub(crate) fn admit_request(raw: &str, instance: &str) -> HostResult<ObjectPreviewRequest> {
    if raw.len() > MAX_HELD_BYTES || !raw.trim_start().starts_with('{') {
        return Err(host_error(
            "invalid_request",
            "object preview requires bounded original JSON bytes",
        ));
    }
    let shape: serde_json::Value = serde_json::from_str(raw)
        .map_err(|_| host_error("invalid_request", "invalid raw object preview request"))?;
    if raw.len() > MAX_BYTES && !shape.get("heldEdit").is_some_and(serde_json::Value::is_object) {
        return Err(host_error(
            "invalid_request",
            "object preview requires bounded original JSON bytes",
        ));
    }
    if let Some(proof) = shape.get("revisionSync") {
        if !proof.is_object() || !proof.get("event").is_some_and(serde_json::Value::is_object) {
            return Err(host_error(
                "invalid_request",
                "revision preview proof must be objects",
            ));
        }
    }
    let request: ObjectPreviewRequest = serde_json::from_str(raw)
        .map_err(|_| host_error("invalid_request", "invalid raw object preview request"))?;
    require_api_instance(request.api_version, &request.instance_id, instance)?;
    if [
        &request.request_id,
        &request.instance_id,
        &request.document_id,
        &request.document_snapshot_id,
        &request.context_id,
    ]
    .iter()
    .any(|id| !bounded_id(id))
        || request.content_revision > MAX_SAFE_INTEGER
        || request.lifecycle_generation == 0
        || request.lifecycle_generation > MAX_SAFE_INTEGER
    {
        return Err(host_error("invalid_request", "invalid object preview pins"));
    }
    if request.cancelled_before_dispatch {
        return Err(host_error(
            "cancelled_before_dispatch",
            "object preview was cancelled",
        ));
    }
    // A held edit is a drag over a settled revision, never the proof that a new one was presented.
    if request.held_edit.as_ref().is_some_and(|held| {
        !bounded_id(&held.operation) || !held.payload.is_object() || request.revision_sync.is_some()
    }) {
        return Err(host_error("invalid_request", "invalid held edit"));
    }
    if let Some(proof) = &request.revision_sync {
        let event = &proof.event;
        if !bounded_id(&proof.subscription_id)
            || !bounded_id(&event.instance_id)
            || !bounded_id(&event.document_id)
            || !bounded_id(&event.request_id)
            || event.lifecycle_generation == 0
            || event.lifecycle_generation > MAX_SAFE_INTEGER
            || event.from_revision > MAX_SAFE_INTEGER
            || event.to_revision > MAX_SAFE_INTEGER
            || event.to_revision <= event.from_revision
        {
            return Err(host_error(
                "invalid_request",
                "invalid revision preview proof",
            ));
        }
    }
    request
        .navigation
        .validate()
        .map_err(|message| host_error("invalid_request", message))?;
    if let Some(ghosts) = &request.ghosts {
        ghosts
            .validate()
            .map_err(|message| host_error("invalid_request", message))?;
    }
    if !valid_solo(&request.solo_layers) {
        return Err(host_error("invalid_request", "invalid object preview solo layers"));
    }
    if let Some(review) = &request.review {
        review
            .validate()
            .map_err(|message| host_error("invalid_request", message))?;
    }
    let output = request.output_spec.admit_object()?;
    request.viewport.admit_object(&output)?;
    if (request.alpha_checker || request.current_outline || request.review.is_some()) && !(request.viewport.display_scale().is_finite() && request.viewport.display_scale() > 0.) {
        return Err(host_error("invalid_request", "invalid object preview checker scale"));
    }
    Ok(request)
}

pub(crate) struct ObjectPreviewConsumer<'a> {
    owner: &'a mut NativeObjectHost,
    selector: ObjectFrameSelector<'a>,
    display_filter: ViewportDisplayFilter,
    /// Screen px per composition px of the shown canvas when the transparency checker is asked for.
    alpha_checker: Option<f64>,
    /// Screen px per composition px of the shown canvas when the Current frame outline is asked for.
    current_outline: Option<f64>,
    /// The Shadow guides switch is off (#2373).
    hide_shadow_guides: bool,
    /// The soloed layers (#2371).
    solo_layers: Vec<String>,
    /// The Review view and the screen px per composition px of the shown canvas (#2371).
    review: Option<(ViewportReviewRequest, f64)>,
    /// The surface's density over the document: the preview composes at this scale so the stretch is ~1:1.
    supersample: OutputScale,
}
impl ObjectPreviewConsumer<'_> {
    pub(crate) fn present<P: SurfacePort>(
        self,
        compositor: &mut Compositor,
        viewport: &mut DesktopViewportHost<P>,
    ) -> Result<ObjectPresentedFrame, String> {
        let mut diagnostic = viewport_host::ObjectPreviewDiagnostic::default();
        let presented = self.owner.present_prepared_object_preview_filtered(
            &self.selector,
            compositor,
            viewport,
            self.display_filter,
            self.alpha_checker,
            self.current_outline,
            self.hide_shadow_guides,
            &self.solo_layers,
            self.review.as_ref().map(|(review, scale)| (review, *scale)),
            self.supersample,
            &mut diagnostic,
        )?;
        diagnostic.finish(presented.receipt.status());
        Ok(presented)
    }
}
impl ObjectPreviewObserver for viewport_host::ObjectPreviewDiagnostic {
    fn begin(&mut self, preview: ObservedObjectPreview<'_>) {
        self.open(
            preview.instance_id,
            &viewport_host::ScheduledPreview {
                document_id: preview.document_id,
                content_revision: preview.content_revision,
                frame: preview.frame,
                work_id: preview.work_id,
                view_generation: preview.view_generation,
            },
        );
    }
}
impl NativeViewportConsumer for ObjectPreviewConsumer<'_> {
    type Output = ObjectPresentedFrame;
    fn consume<P: SurfacePort>(
        self,
        compositor: &mut Compositor,
        viewport: &mut DesktopViewportHost<P>,
    ) -> Result<Self::Output, String> {
        self.present(compositor, viewport)
    }
}

/// The part of a preview that needs the document but not the surface.
pub(crate) fn preview_ahead(
    state: &ApplicationMcp,
    request: &ObjectPreviewRequest,
) -> Option<ObjectPreviewAhead> {
    let selector = request.selector();
    // The Solo view that will hold for the presenting turn, on this thread.
    let _solo_view = native_engine::object_frame_packet::solo_view::enter(
        selector.context_id,
        &request.solo_layers,
    );
    // The committed frame is not the picture of a held edit.
    if request.held_edit.is_some() {
        return None;
    }
    state.object_preview_ahead(request.lifecycle_generation, &selector)
}

/// The target closure cannot run until full owner/CPU/barrier admission succeeds.
pub(crate) fn preview_with_target(
    state: &ApplicationMcp,
    request: &ObjectPreviewRequest,
    target: impl FnOnce(ObjectPreviewConsumer<'_>) -> HostResult<ObjectPresentedFrame>,
) -> HostResult<ObjectPreviewReceipt> {
    preview_with_target_from(state, request, None, target)
}

/// The same turn, spending the evaluation `preview_ahead` made for this request when the document has not moved since.
pub(crate) fn preview_with_target_from(
    state: &ApplicationMcp,
    request: &ObjectPreviewRequest,
    ahead: Option<ObjectPreviewAhead>,
    target: impl FnOnce(ObjectPreviewConsumer<'_>) -> HostResult<ObjectPresentedFrame>,
) -> HostResult<ObjectPreviewReceipt> {
    let selector = request.selector();
    let output: OutputSpec = request.output_spec.admit_object()?;
    let supersample = request.viewport.admit_object(&output)?.supersample_scale();
    let revision_event = request
        .revision_sync
        .as_ref()
        .map(|proof| serde_json::to_value(&proof.event))
        .transpose()
        .map_err(|_| host_error("invalid_request", "invalid revision preview proof"))?;
    let revision_sync = request
        .revision_sync
        .as_ref()
        .zip(revision_event.as_ref())
        .map(|(proof, event)| (proof.subscription_id.as_str(), event));
    let receipt = state
        .with_object_preview_owner_for_preview(
            request.lifecycle_generation,
            &selector,
            revision_sync,
            |owner| {
                owner.require_preview_output(output.dimensions())?;
                // #2371: the Solo view holds from the packet's preparation through its presentation, so a layer the Solo
                // view shows is built into the packet even when its eye is off (baseline `layerIsEffectivelyVisible`).
                let _solo_view = native_engine::object_frame_packet::solo_view::enter(selector.context_id, &request.solo_layers);
                let present = |owner: &mut NativeObjectHost, selector: &ObjectFrameSelector<'_>, ahead: Option<ObjectPreviewAhead>| {
                    let consume = |owner: &mut NativeObjectHost| {
                        Ok(target(ObjectPreviewConsumer {
                            owner,
                            selector: selector.clone(),
                            display_filter: request.display_filter,
                            alpha_checker: request.alpha_checker.then(|| request.viewport.display_scale()),
                            current_outline: request.current_outline.then(|| request.viewport.display_scale()),
                            hide_shadow_guides: request.hide_shadow_guides,
                            solo_layers: request.solo_layers.clone(),
                            review: request.review.clone().map(|review| (review, request.viewport.display_scale())),
                            supersample,
                        }))
                    };
                    owner.with_prepared_object_preview_for_navigation(
                        selector,
                        output,
                        request.view_mode,
                        request.navigation,
                        request.ghosts.clone(),
                        revision_sync.is_some(),
                        ahead,
                        consume,
                    )
                };
                match &request.held_edit {
                    Some(held) => owner.with_held_object_edit(&selector, &held.operation, &held.payload, |owner, selector| present(owner, selector, None)),
                    None => present(owner, &selector, ahead),
                }
            },
        )
        .map_err(|message| host_error("unavailable", message))??;
    Ok(ObjectPreviewReceipt {
        preview: NativePreviewReceipt {
            work_id: work_label(receipt.receipt.identity().work_id()),
            view_generation: receipt.receipt.identity().view_generation().value(),
            status: viewport_host::status_label(receipt.receipt.status()),
        },
        view: receipt.view,
        display_filter: request.display_filter,
        alpha_checker: request.alpha_checker,
        current_outline: request.current_outline,
        hide_shadow_guides: request.hide_shadow_guides,
        solo_layers: request.solo_layers.clone(),
        review: request.review.clone(),
        ghosts: receipt.ghosts,
    })
}

#[tauri::command]
pub(crate) async fn nemo_native_object_preview(
    app: tauri::AppHandle,
    window: tauri::Window,
    state: tauri::State<'_, ApplicationMcp>,
    request_json: String,
) -> HostResult<ObjectPreviewReceipt> {
    require_main(&window)?;
    let request = std::sync::Arc::new(admit_request(&request_json, state.instance_id())?);
    for attempt in 0..2 {
        let app_for_main = app.clone();
        let for_main = std::sync::Arc::clone(&request);
        // The main thread also runs the window, its events and the page's own compositing, so it is asked only for what needs
        // the surface. A retry evaluates in its own turn, after the Motion completion it waited for.
        let ahead = if attempt == 0 {
            let app_for_worker = app.clone();
            let for_worker = std::sync::Arc::clone(&request);
            tauri::async_runtime::spawn_blocking(move || {
                preview_ahead(&app_for_worker.state::<ApplicationMcp>(), &for_worker)
            })
            .await
            .unwrap_or(None)
        } else {
            None
        };
        let (result, completion, diagnostic_ready, target_entered) =
            viewport_host::on_main_thread(&app, move || {
                let state = app_for_main.state::<ApplicationMcp>();
                let mut target_entered = false;
                let result = preview_with_target_from(&state, &for_main, ahead, |consumer| {
                    target_entered = true;
                    viewport_host::with_object_target(
                        &app_for_main,
                        &for_main.instance_id,
                        for_main.lifecycle_generation,
                        for_main
                            .viewport
                            .admit_object(&for_main.output_spec.admit_object()?)?,
                        consumer,
                    )
                });
                // Guards and target borrow are gone. Close diagnostic-only work
                // before resolving this preview, even while its R1 ACK is pending.
                let diagnostic_ready = state
                    .seal_object_motion_diagnostics()
                    .map_err(|error| host_error("unavailable", error))?;
                let completion = state.spawn_object_motion_completion(&app_for_main);
                Ok((result, completion, diagnostic_ready, target_entered))
            })
            .await?;
        if result.is_err() && !target_entered && diagnostic_ready == Some(true) && attempt == 0 {
            continue;
        }
        if let Some((receiver, waits_for_prior)) = completion {
            // The matching R1 proof must return its cached fallback presentation
            // before the consumer can ACK R1. Its independent worker waits for
            // original settle, then notifies/awaits the R2 disable transaction.
            if waits_for_prior {
                return result;
            }
            let finalized = receiver
                .await
                .map_err(|_| host_error("unavailable", "native Motion completion was cancelled"))?
                .map_err(|error| host_error("unavailable", error))?;
            if result.is_err() && !target_entered && finalized && attempt == 0 {
                continue;
            }
        }
        return result;
    }
    unreachable!("bounded cached fallback retry")
}

#[cfg(test)]
#[path = "native_object_desktop_preview_tests.rs"]
mod tests;
