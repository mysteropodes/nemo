//! Desktop route of the native Rive job (#2357): `format: "rive"` on the private main-window object
//! export, with a `frameRange` and no destination. The baseline writes no file: it builds the
//! animation in the running Rive Editor over its local MCP server, whose endpoint is fixed in the
//! engine (`RIVE_EDITOR_MCP_URL`) and never taken from a request.
//!
//! The range is read in batches of one Motion batch (32 frames), as the Lottie range is: each batch
//! is one main-thread callback with one owner borrow, and Motion is finalized between them. The batch
//! that ends the range holds the whole editor conversation inside that callback, each request bounded
//! by the transport's timeouts. The editor session is opened before any frame is read, so an editor
//! that is not running refuses the export with no job and nothing retained.
//!
//! Cancellation: dropping the awaiting request (the window's request lifetime, as for a PNG
//! sequence) raises the job's cancel signal, which the job asks before each frame and editor call.
use crate::application_mcp::ApplicationMcp;
use crate::native_application_contract::{host_error, HostResult};
use crate::native_application_viewport::{self as viewport_host, NativeViewportConsumer};
use crate::native_object_desktop_export::{
    receipt, with_export_consumer, AdmittedExport, ObjectExportConsumer, ObjectExportReceipt,
    ObjectExportRequest, OUTPUT_HANDLE,
};
use native_engine::{
    compositor::Compositor,
    desktop_viewport::{DesktopViewportHost, SurfacePort, ViewportMapping},
    export_job::{
        rive_artboard_name, ObjectRiveExportOutcome, RiveCarry, RiveEditorPort, RiveMcpEditor,
        MAX_OBJECT_EXPORT_FRAMES,
    },
    scheduler::OutputSpec,
};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::Manager;

#[path = "native_object_rive_http.rs"]
mod http;

/// A Rive export names no file: the destination stays empty and the range is required.
pub(super) fn admit(
    request: ObjectExportRequest,
    output: OutputSpec,
    mapping: ViewportMapping,
) -> HostResult<AdmittedExport> {
    if !request.destination_directory.is_empty() || request.frame_range.is_none() {
        return Err(host_error(
            "invalid_request",
            "invalid original object export request",
        ));
    }
    Ok(AdmittedExport {
        request,
        destination: PathBuf::new(),
        output,
        mapping,
    })
}

/// One owner borrow of a Rive export: the batch of `range` (first and last frame) right after the
/// frames `carry` holds. The batch that ends the range holds the editor conversation.
pub(super) struct RiveBatch<'a> {
    consumer: ObjectExportConsumer<'a>,
    range: (u32, u32),
    carry: &'a mut RiveCarry,
    artboard_name: &'a str,
    editor: &'a mut dyn RiveEditorPort,
    cancelled: &'a AtomicBool,
}
impl RiveBatch<'_> {
    pub(super) fn run(self) -> Result<ObjectRiveExportOutcome, String> {
        let ObjectExportConsumer {
            owner,
            selector,
            frames,
            request_id,
            output,
            maximum_encoded_bytes,
            ..
        } = self.consumer;
        let cancelled = self.cancelled;
        owner.export_pinned_object_rive(
            &selector,
            &frames,
            self.range,
            self.carry,
            request_id,
            OUTPUT_HANDLE.into(),
            output,
            maximum_encoded_bytes,
            self.artboard_name.to_owned(),
            self.editor,
            || cancelled.load(Ordering::Acquire),
        )
    }
}
impl NativeViewportConsumer for RiveBatch<'_> {
    type Output = ObjectRiveExportOutcome;
    fn consume<P: SurfacePort>(
        self,
        _: &mut Compositor,
        _: &mut DesktopViewportHost<P>,
    ) -> Result<Self::Output, String> {
        self.run()
    }
}

/// What one Rive export holds across its batches.
pub(super) struct RiveRun<'a> {
    pub(super) carry: &'a mut RiveCarry,
    pub(super) artboard_name: &'a str,
    pub(super) editor: &'a mut dyn RiveEditorPort,
    pub(super) cancelled: &'a AtomicBool,
}

/// The next batch of the admitted `frameRange`. Test and production use this same step; `target`
/// lends one bounded original-owner borrow. A `running` receipt means more batches remain; a
/// published one carries the editor's own receipt.
pub(super) fn step(
    state: &ApplicationMcp,
    admitted: &AdmittedExport,
    run: RiveRun<'_>,
    target: impl FnOnce(RiveBatch<'_>) -> HostResult<ObjectRiveExportOutcome>,
) -> HostResult<ObjectExportReceipt> {
    let range = admitted
        .request
        .frame_range
        .ok_or_else(|| host_error("invalid_request", "native Rive range missing"))?;
    let first = range.start.saturating_add(run.carry.read() as u32);
    let last = range
        .end
        .min(first.saturating_add(MAX_OBJECT_EXPORT_FRAMES as u32 - 1));
    let outcome = with_export_consumer(
        state,
        admitted,
        PathBuf::new(),
        first,
        (first..=last).collect(),
        admitted.request.request_id.clone(),
        |consumer| {
            target(RiveBatch {
                consumer,
                range: (range.start, range.end),
                carry: run.carry,
                artboard_name: run.artboard_name,
                editor: run.editor,
                cancelled: run.cancelled,
            })
        },
    )?;
    let mut settled = receipt(&admitted.request, outcome.host)?;
    settled.rive = outcome.editor_reply;
    Ok(settled)
}

/// Raises the cancel signal when the awaiting request is dropped before the export settles.
struct RequestLifetime(Arc<AtomicBool>);
impl Drop for RequestLifetime {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Opens the editor session, then drives the batches of the `frameRange` as the Lottie driver
/// does: one bounded main-thread callback per batch, Motion sealed or completed after each, and one
/// retry of a batch that was refused before the Motion values it needed were finalized.
pub(super) async fn drive(
    app: &tauri::AppHandle,
    admitted: Arc<AdmittedExport>,
) -> HostResult<ObjectExportReceipt> {
    let unavailable = |message: String| host_error("unavailable", message);
    let cancelled = Arc::new(AtomicBool::new(false));
    let _lifetime = RequestLifetime(Arc::clone(&cancelled));
    let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let artboard_name: Arc<str> =
        rive_artboard_name(clock.map_or(0, |since| since.as_secs())).into();
    let mut editor = RiveMcpEditor::new(http::HttpTransport::new().map_err(unavailable)?);
    let opened = tauri::async_runtime::spawn_blocking(move || editor.open().map(|()| editor))
        .await
        .map_err(|_| unavailable("Rive Editor session was dropped".into()))?;
    let editor = Arc::new(Mutex::new(opened.map_err(|error| {
        let mut refused = unavailable(format!(
            "Rive Editor is not reachable on its local MCP server (127.0.0.1:9791): {error}"
        ));
        refused.details = Some(serde_json::json!({"reason":"rive_editor_unavailable"}));
        refused
    })?));
    let carry = Arc::new(Mutex::new(RiveCarry::default()));
    loop {
        let mut settled = None;
        for attempt in 0..2 {
            let (app_for_main, for_main) = (app.clone(), Arc::clone(&admitted));
            let (held, lent, signal) = (
                Arc::clone(&carry),
                Arc::clone(&editor),
                Arc::clone(&cancelled),
            );
            let artboard_name = Arc::clone(&artboard_name);
            let (result, completion, ready) = viewport_host::on_main_thread(app, move || {
                let state = app_for_main.state::<ApplicationMcp>();
                let poisoned = || host_error("unavailable", "native Rive range lock poisoned");
                let mut carry = held.lock().map_err(|_| poisoned())?;
                let mut editor = lent.lock().map_err(|_| poisoned())?;
                let run = RiveRun {
                    carry: &mut carry,
                    artboard_name: &artboard_name,
                    editor: &mut *editor,
                    cancelled: &signal,
                };
                let result = step(&state, &for_main, run, |batch| {
                    viewport_host::with_object_target(
                        &app_for_main,
                        &for_main.request.instance_id,
                        for_main.request.lifecycle_generation,
                        for_main.mapping,
                        batch,
                    )
                });
                // All original authority/GPU borrows have ended before completion.
                let ready = state
                    .seal_object_motion_diagnostics()
                    .map_err(unavailable)?;
                let completion = state.spawn_object_motion_completion(&app_for_main);
                Ok((result, completion, ready))
            })
            .await?;
            if result.is_err() && ready == Some(true) && attempt == 0 {
                continue;
            }
            if let Some((receiver, false)) = completion {
                let finalized = receiver
                    .await
                    .map_err(|_| unavailable("native Motion completion was cancelled".into()))?
                    .map_err(unavailable)?;
                if result.is_err() && finalized && attempt == 0 {
                    continue;
                }
            }
            settled = Some(result?);
            break;
        }
        let receipt =
            settled.ok_or_else(|| unavailable("native Rive range fallback exhausted".into()))?;
        if receipt.status != "running" {
            return Ok(receipt);
        }
        // A new await schedules the next bounded callback; no native/GPU borrow survives.
    }
}

#[cfg(test)]
#[path = "native_object_desktop_rive_tests.rs"]
mod tests;
