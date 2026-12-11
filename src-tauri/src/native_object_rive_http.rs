//! The Rive Editor MCP transport (#2357): one HTTP POST per JSON-RPC message to the editor's local
//! server, as `riveFetch` (`src/js/rive-export.js`) sends it. The endpoint is the engine's
//! `RIVE_EDITOR_MCP_URL`; nothing in a request names another. The conversation itself (session,
//! ids, reply parsing) is the engine's `RiveMcpEditor`.
//!
//! The baseline sets no timeout; a native export holds an owner borrow while it waits, so each
//! request is bounded here. Proxies and redirects are not followed: the editor is local.
use native_engine::export_job::{RiveMcpTransport, RIVE_EDITOR_MCP_HEADERS, RIVE_EDITOR_MCP_URL};
use serde_json::Value;
use std::time::Duration;

/// Connecting to a local server either succeeds at once or the editor is not running.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// One tool call: the baseline's largest batches (100 shapes or keyframes) take seconds.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// The largest answer read: a hierarchy query of a large artboard.
const MAX_ANSWER_BYTES: usize = 32 * 1024 * 1024;

pub(super) struct HttpTransport {
    client: reqwest::Client,
    endpoint: String,
}

impl HttpTransport {
    pub(super) fn new() -> Result<Self, String> {
        Self::at(RIVE_EDITOR_MCP_URL.to_owned())
    }

    fn at(endpoint: String) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|error| format!("Rive MCP client unavailable: {error}"))?;
        Ok(Self { client, endpoint })
    }
}

/// `riveFetch`: a failure status is an error, an answer that is not JSON is `None`.
async fn post(
    client: reqwest::Client,
    endpoint: String,
    body: Vec<u8>,
) -> Result<Option<Value>, String> {
    let mut request = client.post(endpoint);
    for (name, value) in RIVE_EDITOR_MCP_HEADERS {
        request = request.header(name, value);
    }
    let mut response = request
        .body(body)
        .send()
        .await
        .map_err(|error| format!("Rive MCP unavailable: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("Rive MCP unavailable (HTTP {})", status.as_u16()));
    }
    let json = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("application/json"));
    if !json {
        return Ok(None);
    }
    let mut answer = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| format!("Rive MCP answer unreadable: {error}"))?
    {
        if answer.len() + chunk.len() > MAX_ANSWER_BYTES {
            return Err("Rive MCP answer is too large".into());
        }
        answer.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&answer)
        .map(Some)
        .map_err(|error| format!("Rive MCP answer is not JSON: {error}"))
}

impl RiveMcpTransport for HttpTransport {
    /// Blocks its caller (the main thread, during the batch that holds the conversation) on a
    /// thread of its own, which is never inside the async runtime and so may block on it.
    fn post(&mut self, body: &Value) -> Result<Option<Value>, String> {
        let body = serde_json::to_vec(body).map_err(|error| error.to_string())?;
        let (client, endpoint) = (self.client.clone(), self.endpoint.clone());
        std::thread::spawn(move || tauri::async_runtime::block_on(post(client, endpoint, body)))
            .join()
            .map_err(|_| "Rive MCP transport stopped".to_owned())?
    }
}

#[cfg(test)]
#[path = "native_object_rive_http_tests.rs"]
mod tests;
