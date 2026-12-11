//! The host side of the native Rive job (#2357), without any I/O: the Rive Editor MCP conversation
//! the baseline speaks (`src/js/rive-export.js`, `riveFetch`/`riveRpc`/`riveEnsureInit`/`riveCall`)
//! over a caller's one-POST transport, the baseline's artboard name, and the job reading its frame
//! rate and background from the pinned snapshot as the Lottie job does.
//!
//! The endpoint is fixed here and nowhere else: the wire never names one, and a host transport posts
//! to [`RIVE_EDITOR_MCP_URL`] only. As in the baseline, the session is one `initialize` and one
//! `notifications/initialized` before the first tool call, request ids count up from 1, and no
//! session header is sent or read.
use crate::export_job::native_vector_export::native_vector_export_lottie_job::DEFAULT_LOTTIE_BACKGROUND;
use crate::export_job::native_vector_export::native_vector_export_rive_conversation::ObjectRiveExportStep;
use crate::export_job::native_vector_export::native_vector_export_rive_job::{
    plan_object_rive, ObjectRiveExportRequest, RiveCarry, RiveEditorPort,
};
use crate::export_job::ObjectHostExportRequest;
use crate::history::NativeObjectHistory;
use crate::object_render_scene::ObjectCompositionWitness;
use crate::scheduler::FrameScheduler;
use serde_json::{json, Number, Value};

/// The only Rive Editor MCP endpoint (`RIVE_MCP_URL`): the editor's local server.
pub const RIVE_EDITOR_MCP_URL: &str = "http://127.0.0.1:9791/mcp";
/// The headers of every POST, as `riveFetch` sends them.
pub const RIVE_EDITOR_MCP_HEADERS: [(&str, &str); 2] = [
    ("Content-Type", "application/json"),
    ("Accept", "application/json, text/event-stream"),
];
/// The frame rate the Lottie job also falls back to when the snapshot stores none.
const DEFAULT_RIVE_FPS: u32 = 24;

/// One POST of `body` to [`RIVE_EDITOR_MCP_URL`]. `Ok(None)` is an answer that is not JSON (the
/// `202 Accepted` of a notification); a failure status or an unreachable editor is `Err`.
pub trait RiveMcpTransport {
    fn post(&mut self, body: &Value) -> Result<Option<Value>, String>;
}

/// [`RiveEditorPort`] over MCP JSON-RPC: one session per value.
pub struct RiveMcpEditor<T> {
    transport: T,
    next_id: u64,
    initialized: bool,
}

impl<T: RiveMcpTransport> RiveMcpEditor<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            next_id: 1,
            initialized: false,
        }
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Opens the session before the job's first tool call, so a host can refuse an export when
    /// the editor is not running, with no job and no effect. Opening twice sends nothing.
    pub fn open(&mut self) -> Result<(), String> {
        self.ensure_initialized()
    }

    /// `riveRpc`: the `result` of the answer, or `Rive MCP: <message>` for a JSON-RPC error.
    fn rpc(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let body = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let Some(answer) = self.transport.post(&body)? else {
            return Ok(Value::Null);
        };
        // `json.error` is tested for truthiness: null, false, 0 and "" are no error.
        let falsy = |error: &Value| match error {
            Value::Null | Value::Bool(false) => true,
            Value::Number(number) => number.as_f64() == Some(0.0),
            Value::String(text) => text.is_empty(),
            _ => false,
        };
        match answer.get("error").filter(|error| !falsy(error)) {
            None => Ok(answer.get("result").cloned().unwrap_or(Value::Null)),
            Some(error) => Err(format!(
                "Rive MCP: {}",
                error
                    .get("message")
                    .and_then(Value::as_str)
                    .map_or_else(|| error.to_string(), str::to_owned)
            )),
        }
    }

    /// `riveEnsureInit`: a failed `initialize` leaves the session uninitialized for the next call.
    fn ensure_initialized(&mut self) -> Result<(), String> {
        if self.initialized {
            return Ok(());
        }
        let client = json!({"name": "nemo", "version": "1.0"});
        let params =
            json!({"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": client});
        self.rpc("initialize", params)?;
        let notice = json!({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}});
        self.transport.post(&notice)?;
        self.initialized = true;
        Ok(())
    }
}

impl<T: RiveMcpTransport> RiveEditorPort for RiveMcpEditor<T> {
    /// `riveCall`: the tool's first text content parsed as JSON (`null` without one); a text that is
    /// not JSON or a reply with `success: false` is the tool's refusal.
    fn call(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        self.ensure_initialized()?;
        let result = self.rpc("tools/call", json!({"name": tool, "arguments": args}))?;
        let text = result
            .get("content")
            .and_then(|content| content.get(0))
            .and_then(|first| first.get("text"))
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty());
        let Some(text) = text else {
            return Ok(Value::Null);
        };
        let parsed: Value =
            serde_json::from_str(text).map_err(|_| format!("Rive ({tool}): {text}"))?;
        if parsed.get("success") == Some(&Value::Bool(false)) {
            // `errors.length` is truthy: a non-empty list (or string).
            let errors = parsed.get("errors").filter(|errors| match errors {
                Value::Array(errors) => !errors.is_empty(),
                Value::String(errors) => !errors.is_empty(),
                _ => false,
            });
            return Err(format!(
                "Rive ({tool}): {}",
                errors.map_or_else(|| "unknown failure".to_owned(), Value::to_string)
            ));
        }
        Ok(parsed)
    }
}

/// The baseline's artboard name, `Nemo Export YYYY-MM-DD HH:MM` in UTC (`toISOString`), for a clock
/// reading in seconds since the Unix epoch.
pub fn rive_artboard_name(unix_seconds: u64) -> String {
    let days = (unix_seconds / 86_400) as i64;
    let minutes = unix_seconds % 86_400 / 60;
    // Civil date from a day count (H. Hinnant's `civil_from_days`).
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "Nemo Export {year:04}-{month:02}-{day:02} {:02}:{:02}",
        minutes / 60,
        minutes % 60
    )
}

/// [`plan_object_rive`] with the frame rate and the background the pinned snapshot's project
/// stores (`state.fps`, `state.canvasBg`), read as the Lottie job reads them: the caller names the
/// batch, the range, the artboard size (`host.output`) and the artboard name only. The editor is
/// held by the returned conversation, driven wherever the host likes.
#[allow(clippy::too_many_arguments)]
pub fn plan_pinned_object_rive(
    history: &NativeObjectHistory,
    scheduler: &mut FrameScheduler,
    host: ObjectHostExportRequest,
    (through, end): (u32, u32),
    artboard_name: String,
    carry: &mut RiveCarry,
    witness_for: impl FnMut(u32) -> Result<ObjectCompositionWitness, String>,
    cancelled: impl FnMut() -> bool,
) -> ObjectRiveExportStep {
    // The same revision the job pins; an absent snapshot is refused there.
    let snapshot = history.acquire_snapshot(host.pins.content_revision);
    let settings = snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.project())
        .map(|project| project.project());
    let fps = match settings.map(|settings| settings.fps()) {
        None => Number::from(DEFAULT_RIVE_FPS),
        Some(fps) if fps.fract() == 0.0 && (1.0..=f64::from(u32::MAX)).contains(&fps) => {
            Number::from(fps as u32)
        }
        // A non-finite rate has no JSON number; zero is refused by the job.
        Some(fps) => Number::from_f64(fps).unwrap_or_else(|| Number::from(0)),
    };
    let background = settings
        .and_then(|settings| settings.canvas_background())
        .unwrap_or(DEFAULT_LOTTIE_BACKGROUND)
        .to_owned();
    let request = ObjectRiveExportRequest {
        host,
        end,
        through,
        fps,
        background,
        artboard_name,
    };
    plan_object_rive(history, scheduler, request, carry, witness_for, cancelled)
}

#[cfg(test)]
#[path = "../tests/native_vector_export_rive_mcp.rs"]
mod tests;
