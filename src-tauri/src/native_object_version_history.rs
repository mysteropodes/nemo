//! Version history for native object projects: the base app's rolling on-disk
//! history (project.js pushVersionSnapshot) written Rust-side. Each snapshot is
//! the exact native Save As bytes at `<appData>/history/<historyKey>/<unixms>.json`;
//! the newest 120 are kept, as in the base app. The Version history panel lists
//! that folder unchanged and restores a file through the ordinary Open route.
//!
//! A staged write (`<unixms>.json.pending`) is the pre-restore backup: the base
//! app records the replaced document only after a successful restore, so the
//! pending file is published or removed by `settle` once the restore is known.
use crate::application_mcp::ApplicationMcp;
use crate::native_application_contract::{
    bounded_id, host_error, require_api_instance, require_main, HostResult,
};
use crate::native_object_bootstrap::recovery::store::ensure_dir;
use crate::native_object_bootstrap::reference::RecoverySnapshot;
use nemo_mcp::contract::NativeApplicationError;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::Manager;

/// 60 minutes of history at the 30 s autosave cadence (base HISTORY_MAX).
pub(crate) const HISTORY_MAX: usize = 120;
const MAX_REQUEST_BYTES: usize = 4096;
const PENDING: &str = ".pending";

static HISTORY_LOCK: Mutex<()> = Mutex::new(());

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WriteRequest {
    api_version: u32,
    request_id: String,
    instance_id: String,
    document_id: String,
    at_revision: u64,
    document_snapshot_id: String,
    history_key: String,
    #[serde(default)]
    staged: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SettleRequest {
    api_version: u32,
    request_id: String,
    instance_id: String,
    history_key: String,
    file: String,
    keep: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryWriteReceipt {
    api_version: u32,
    request_id: String,
    instance_id: String,
    document_id: String,
    at_revision: u64,
    published: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    byte_count: usize,
    saved_at_ms: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistorySettleReceipt {
    api_version: u32,
    request_id: String,
    instance_id: String,
    file: String,
    kept: bool,
    settled: bool,
}

fn invalid() -> NativeApplicationError {
    host_error("invalid_request", "invalid native version history request")
}

fn unavailable() -> NativeApplicationError {
    host_error("unavailable", "native version history unavailable")
}

fn parse<T: for<'de> Deserialize<'de>>(raw: &str) -> HostResult<T> {
    if raw.len() > MAX_REQUEST_BYTES || !raw.trim_start().starts_with('{') {
        return Err(invalid());
    }
    serde_json::from_str(raw).map_err(|_| invalid())
}

/// The base historyKey(): a lowercase slug of the file name plus a hash, or
/// `untitled-autosave`. One path component, never a path.
pub(crate) fn valid_history_key(key: &str) -> bool {
    (1..=255).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn stamp(name: &str) -> Option<u64> {
    let digits = name.strip_suffix(".json")?;
    ((1..=20).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

fn valid_pending(name: &str) -> bool {
    name.strip_suffix(PENDING).and_then(stamp).is_some()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Writes one snapshot (temp, sync, rename) under a fresh millisecond name and,
/// unless staged, prunes the folder to HISTORY_MAX. Returns the file name.
pub(crate) fn write_snapshot(
    root: &Path,
    key: &str,
    bytes: &[u8],
    now: u64,
    staged: bool,
) -> io::Result<String> {
    ensure_dir(root)?;
    let dir = root.join(key);
    ensure_dir(&dir)?;
    let mut at = now;
    let name = loop {
        let base = format!("{at}.json");
        if !dir.join(&base).exists() && !dir.join(format!("{base}{PENDING}")).exists() {
            break if staged {
                format!("{base}{PENDING}")
            } else {
                base
            };
        }
        at += 1;
    };
    let tmp = dir.join(format!(".{at}.tmp"));
    let written = (|| {
        let mut file = File::options().write(true).create_new(true).open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&tmp, dir.join(&name))
    })();
    if let Err(error) = written {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    if !staged {
        prune(&dir, HISTORY_MAX)?;
    }
    Ok(name)
}

/// Removes the oldest `<unixms>.json` files beyond `keep`, as the base app does.
pub(crate) fn prune(dir: &Path, keep: usize) -> io::Result<()> {
    let mut stamps: Vec<(u64, PathBuf)> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            Some((stamp(&name)?, entry.path()))
        })
        .collect();
    stamps.sort();
    let excess = stamps.len().saturating_sub(keep);
    for (_, path) in stamps.into_iter().take(excess) {
        let _ = fs::remove_file(path);
    }
    Ok(())
}

/// Publishes (keep) or removes a staged snapshot. False when it is gone.
pub(crate) fn settle(root: &Path, key: &str, file: &str, keep: bool) -> io::Result<bool> {
    let dir = root.join(key);
    let pending = dir.join(file);
    if !pending.is_file() {
        return Ok(false);
    }
    if !keep {
        fs::remove_file(pending)?;
        return Ok(true);
    }
    let published = &file[..file.len() - PENDING.len()];
    fs::rename(&pending, dir.join(published))?;
    prune(&dir, HISTORY_MAX)?;
    Ok(true)
}

pub(super) fn write_request(
    state: &ApplicationMcp,
    root: &Path,
    raw: &str,
    now: u64,
) -> HostResult<HistoryWriteReceipt> {
    let request: WriteRequest = parse(raw)?;
    require_api_instance(
        request.api_version,
        &request.instance_id,
        state.instance_id(),
    )?;
    if !bounded_id(&request.request_id)
        || !bounded_id(&request.document_id)
        || !bounded_id(&request.document_snapshot_id)
        || request.at_revision > 9_007_199_254_740_991
        || !valid_history_key(&request.history_key)
    {
        return Err(invalid());
    }
    let receipt = |published, reason, file, byte_count, saved_at_ms| HistoryWriteReceipt {
        api_version: request.api_version,
        request_id: request.request_id.clone(),
        instance_id: request.instance_id.clone(),
        document_id: request.document_id.clone(),
        at_revision: request.at_revision,
        published,
        reason,
        file,
        byte_count,
        saved_at_ms,
    };
    let bytes = match state
        .native_project_recovery_snapshot(
            &request.document_id,
            request.at_revision,
            &request.document_snapshot_id,
        )
        .map_err(|_| host_error("unavailable", "native project snapshot refused"))?
    {
        RecoverySnapshot::Bytes(bytes) => bytes,
        RecoverySnapshot::Stale => return Ok(receipt(false, Some("stale"), None, 0, 0)),
        RecoverySnapshot::NotProject => return Ok(receipt(false, Some("unsupported"), None, 0, 0)),
    };
    let _lock = HISTORY_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let name = write_snapshot(root, &request.history_key, &bytes, now, request.staged)
        .map_err(|_| unavailable())?;
    let saved = stamp(name.trim_end_matches(PENDING)).unwrap_or(now);
    Ok(receipt(true, None, Some(name), bytes.len(), saved))
}

pub(super) fn settle_request(
    state: &ApplicationMcp,
    root: &Path,
    raw: &str,
) -> HostResult<HistorySettleReceipt> {
    let request: SettleRequest = parse(raw)?;
    require_api_instance(
        request.api_version,
        &request.instance_id,
        state.instance_id(),
    )?;
    if !bounded_id(&request.request_id)
        || !valid_history_key(&request.history_key)
        || !valid_pending(&request.file)
    {
        return Err(invalid());
    }
    let _lock = HISTORY_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let settled = settle(root, &request.history_key, &request.file, request.keep)
        .map_err(|_| unavailable())?;
    Ok(HistorySettleReceipt {
        api_version: request.api_version,
        request_id: request.request_id,
        instance_id: request.instance_id,
        file: request.file,
        kept: request.keep,
        settled,
    })
}

fn root_of(window: &tauri::Window) -> HostResult<PathBuf> {
    window
        .path()
        .app_data_dir()
        .map(|dir| dir.join("history"))
        .map_err(|_| unavailable())
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> HostResult<T> + Send + 'static,
) -> HostResult<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| unavailable())?
}

#[tauri::command]
pub(crate) async fn nemo_native_object_history_write(
    window: tauri::Window,
    request_json: String,
) -> HostResult<HistoryWriteReceipt> {
    require_main(&window)?;
    let root = root_of(&window)?;
    let app = window.app_handle().clone();
    blocking(move || {
        let state = app.state::<ApplicationMcp>();
        write_request(&state, &root, &request_json, now_ms())
    })
    .await
}

#[tauri::command]
pub(crate) async fn nemo_native_object_history_settle(
    window: tauri::Window,
    request_json: String,
) -> HostResult<HistorySettleReceipt> {
    require_main(&window)?;
    let root = root_of(&window)?;
    let app = window.app_handle().clone();
    blocking(move || {
        let state = app.state::<ApplicationMcp>();
        settle_request(&state, &root, &request_json)
    })
    .await
}
