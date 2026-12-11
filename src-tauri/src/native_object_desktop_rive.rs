//! Desktop route of the native Rive job (#2357): `format: "rive"` on the private main-window object
//! export, with a `frameRange` and no destination. The baseline writes no file: it builds the
//! animation in the running Rive Editor over its local MCP server, whose endpoint is fixed in the
//! engine (`RIVE_EDITOR_MCP_URL`) and never taken from a request.
//!
//! The range is read in batches of one Motion batch (32 frames), as the Lottie range is: each batch
//! is one main-thread callback with one owner borrow, and Motion is finalized between them. The batch
//! that ends the range plans it and settles its frames; the editor conversation then runs on a
//! blocking thread with no owner, document or main-thread state, as the baseline's asynchronous
//! `riveFetch` leaves the window responsive. The editor session is opened before any frame is read,
//! so an editor that is not running refuses the export with no job.
//!
//! One conversation at a time: the editor holds the only effect and has no rollback, so a second
//! Rive export, or a replay of the last request, is refused while or after it runs. The owner keeps
//! no Rive receipt (it stages nothing); the caller gets it, `indeterminate` once a call went out.
//!
//! Cancellation: dropping the awaiting request (the window's request lifetime, as for a PNG
//! sequence) or the window's Cancel (`nemo_native_object_rive_cancel`) raises the job's cancel
//! signal, asked before each frame and each editor call.
use crate::application_mcp::ApplicationMcp;
use crate::native_application_contract::{host_error, require_main, HostResult};
use crate::native_application_viewport::{self as viewport_host, NativeViewportConsumer};
use crate::native_object_desktop_export::{
    receipt, with_export_consumer, AdmittedExport, ObjectExportConsumer, ObjectExportReceipt,
    ObjectExportRequest, OUTPUT_HANDLE,
};
use native_engine::{
    compositor::Compositor,
    desktop_viewport::{DesktopViewportHost, SurfacePort, ViewportMapping},
    export_job::{
        rive_artboard_name, ObjectRiveExportOutcome, ObjectRiveExportStep, RiveCarry,
        RiveConversation, RiveEditorPort, RiveMcpEditor, MAX_OBJECT_EXPORT_FRAMES,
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
/// frames `carry` holds. The batch that ends the range returns the conversation to drive.
pub(super) struct RiveBatch<'a> {
    consumer: ObjectExportConsumer<'a>,
    range: (u32, u32),
    carry: &'a mut RiveCarry,
    artboard_name: &'a str,
    cancelled: &'a AtomicBool,
}
impl RiveBatch<'_> {
    pub(super) fn run(self) -> Result<ObjectRiveExportStep, String> {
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
        owner.plan_pinned_object_rive(
            &selector,
            &frames,
            self.range,
            self.carry,
            request_id,
            OUTPUT_HANDLE.into(),
            output,
            maximum_encoded_bytes,
            self.artboard_name.to_owned(),
            || cancelled.load(Ordering::Acquire),
        )
    }
}
impl NativeViewportConsumer for RiveBatch<'_> {
    type Output = ObjectRiveExportStep;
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
    pub(super) cancelled: &'a AtomicBool,
}

/// One batch's result: a receipt (`running` while batches remain, or the job's end before the
/// editor), or the planned range whose conversation is still to hold.
pub(super) enum Stepped {
    Receipt(ObjectExportReceipt),
    Conversation(RiveConversation),
}

/// The next batch of the admitted `frameRange`. Test and production use this same step; `target`
/// lends one bounded original-owner borrow.
pub(super) fn step(
    state: &ApplicationMcp,
    admitted: &AdmittedExport,
    run: RiveRun<'_>,
    target: impl FnOnce(RiveBatch<'_>) -> HostResult<ObjectRiveExportStep>,
) -> HostResult<Stepped> {
    let range = admitted
        .request
        .frame_range
        .ok_or_else(|| host_error("invalid_request", "native Rive range missing"))?;
    let first = range.start.saturating_add(run.carry.read() as u32);
    let last = range
        .end
        .min(first.saturating_add(MAX_OBJECT_EXPORT_FRAMES as u32 - 1));
    let stepped = with_export_consumer(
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
                cancelled: run.cancelled,
            })
        },
    )?;
    Ok(match stepped {
        ObjectRiveExportStep::Settled(outcome) => Stepped::Receipt(settle(admitted, outcome)?),
        ObjectRiveExportStep::Conversation(conversation) => Stepped::Conversation(conversation),
    })
}

/// Holds the conversation through `editor` and reconciles its receipt; it needs no owner, document
/// or main thread. A published receipt carries the editor's own receipt.
pub(super) fn converse(
    admitted: &AdmittedExport,
    conversation: RiveConversation,
    editor: &mut dyn RiveEditorPort,
    cancelled: &AtomicBool,
) -> HostResult<ObjectExportReceipt> {
    let outcome = conversation.drive(editor, || cancelled.load(Ordering::Acquire));
    settle(admitted, outcome)
}

fn settle(
    admitted: &AdmittedExport,
    outcome: ObjectRiveExportOutcome,
) -> HostResult<ObjectExportReceipt> {
    let mut settled = receipt(&admitted.request, outcome.host)?;
    settled.rive = outcome.editor_reply;
    Ok(settled)
}

/// The Rive conversation registry: the last request, whether its conversation still runs and its
/// cancel signal, plus a Cancel that reached the host before its request claimed the slot (the
/// window's Cancel and its export request are two independent commands, so either may land first).
struct Registry {
    last: Option<(String, bool, Arc<AtomicBool>)>,
    early_cancel: Option<String>,
}
impl Registry {
    const fn new() -> Self {
        Self {
            last: None,
            early_cancel: None,
        }
    }

    /// Claims the single conversation for `request_id`; a Cancel already recorded for it raises
    /// `cancelled` at once, so the job stops before its first frame and its first editor call.
    fn claim(&mut self, request_id: &str, cancelled: &Arc<AtomicBool>) -> HostResult<()> {
        match self.last.as_ref() {
            Some((_, true, _)) => {
                return Err(host_error(
                    "unavailable",
                    "another native Rive export is talking to the Rive Editor",
                ))
            }
            Some((last, false, _)) if last == request_id => {
                return Err(host_error(
                    "unavailable",
                    "native Rive request is already terminal",
                ))
            }
            _ => {}
        }
        if self.early_cancel.as_deref() == Some(request_id) {
            self.early_cancel = None;
            cancelled.store(true, Ordering::Release);
        }
        self.last = Some((request_id.to_owned(), true, Arc::clone(cancelled)));
        Ok(())
    }

    fn release(&mut self) {
        if let Some((_, active, _)) = self.last.as_mut() {
            *active = false;
        }
    }

    /// Cancels `request_id`: raises the signal of its running conversation, or keeps the Cancel for
    /// its claim when it has not claimed yet (only the latest such Cancel is kept: one export runs at
    /// a time). A request that already ended is left alone. Answers whether the Cancel was taken.
    fn cancel(&mut self, request_id: &str) -> bool {
        match self.last.as_ref() {
            Some((running, true, cancelled)) if running == request_id => {
                cancelled.store(true, Ordering::Release);
                true
            }
            Some((ended, false, _)) if ended == request_id => false,
            _ => {
                self.early_cancel = Some(request_id.to_owned());
                true
            }
        }
    }
}

static CONVERSATION: Mutex<Registry> = Mutex::new(Registry::new());

/// The single conversation slot of one request, freed when dropped: by the driver when the export
/// ends before the editor, or by the blocking thread once the conversation has returned.
struct Slot;
impl Slot {
    fn claim(request_id: &str, cancelled: &Arc<AtomicBool>) -> HostResult<Self> {
        CONVERSATION
            .lock()
            .map_err(|_| host_error("unavailable", "native Rive registry lock poisoned"))?
            .claim(request_id, cancelled)
            .map(|()| Self)
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        CONVERSATION
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .release();
    }
}

/// The window's export Cancel for the Rive request `request_id`, whether its conversation already
/// runs or the request has not reached the host yet. Answers whether the Cancel was taken.
#[tauri::command]
pub(crate) fn nemo_native_object_rive_cancel(
    window: tauri::Window,
    request_id: String,
) -> HostResult<bool> {
    require_main(&window)?;
    Ok(CONVERSATION
        .lock()
        .map_err(|_| host_error("unavailable", "native Rive registry lock poisoned"))?
        .cancel(&request_id))
}

/// Raises the cancel signal when the awaiting request is dropped before the export settles.
struct RequestLifetime(Arc<AtomicBool>);
impl Drop for RequestLifetime {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Opens the editor session, drives the batches of the `frameRange` as the Lottie driver does (one
/// bounded main-thread callback per batch, Motion sealed or completed after each, one retry of a
/// batch refused before the Motion values it needed were finalized), then holds the conversation
/// on a blocking thread.
pub(super) async fn drive(
    app: &tauri::AppHandle,
    admitted: Arc<AdmittedExport>,
) -> HostResult<ObjectExportReceipt> {
    let unavailable = |message: String| host_error("unavailable", message);
    let cancelled = Arc::new(AtomicBool::new(false));
    let slot = Slot::claim(&admitted.request.request_id, &cancelled)?;
    let _lifetime = RequestLifetime(Arc::clone(&cancelled));
    let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let artboard_name: Arc<str> =
        rive_artboard_name(clock.map_or(0, |since| since.as_secs())).into();
    let mut editor = RiveMcpEditor::new(http::HttpTransport::new().map_err(unavailable)?);
    let opened = tauri::async_runtime::spawn_blocking(move || editor.open().map(|()| editor))
        .await
        .map_err(|_| unavailable("Rive Editor session was dropped".into()))?;
    let mut editor = opened.map_err(|error| {
        let mut refused = unavailable(format!(
            "Rive Editor is not reachable on its local MCP server (127.0.0.1:9791): {error}"
        ));
        refused.details = Some(serde_json::json!({"reason":"rive_editor_unavailable"}));
        refused
    })?;
    let carry = Arc::new(Mutex::new(RiveCarry::default()));
    let conversation = loop {
        let mut settled = None;
        for attempt in 0..2 {
            let (app_for_main, for_main) = (app.clone(), Arc::clone(&admitted));
            let (held, signal) = (Arc::clone(&carry), Arc::clone(&cancelled));
            let artboard_name = Arc::clone(&artboard_name);
            let (result, completion, ready) = viewport_host::on_main_thread(app, move || {
                let state = app_for_main.state::<ApplicationMcp>();
                let mut carry = held
                    .lock()
                    .map_err(|_| host_error("unavailable", "native Rive range lock poisoned"))?;
                let run = RiveRun {
                    carry: &mut carry,
                    artboard_name: &artboard_name,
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
        match settled.ok_or_else(|| unavailable("native Rive range fallback exhausted".into()))? {
            Stepped::Conversation(conversation) => break conversation,
            Stepped::Receipt(receipt) if receipt.status != "running" => return Ok(receipt),
            // A new await schedules the next bounded callback; no native/GPU borrow survives.
            Stepped::Receipt(_) => {}
        }
    };
    // No owner, document or main-thread state crosses into the conversation.
    tauri::async_runtime::spawn_blocking(move || {
        let _slot = slot;
        converse(&admitted, conversation, &mut editor, &cancelled)
    })
    .await
    .map_err(|_| unavailable("native Rive conversation was dropped".into()))?
}

#[cfg(test)]
#[path = "native_object_desktop_rive_tests.rs"]
mod tests;
