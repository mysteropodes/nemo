//! G44 (#2357): the camera read's `aeScriptPage` selector. The pinned stored camera goes through the finished
//! After Effects kernel (native_ae_camera_export, byte-identical to the baseline writer) and the script comes back
//! in UTF-8 byte pages that each fit the complete read budget, so the desktop saves it exactly as the baseline did.
use super::encoded;
use crate::export_job::native_vector_export::native_ae_camera_export::{
    build_ae_camera_script_for, AeCameraExportError,
};
use crate::object_snapshot::ObjectSnapshot;
use crate::request_receipts::DispatchErrorCode as Error;
use serde_json::{json, Value};

impl ObjectSnapshot {
    /// One page from `cursor` (a UTF-8 byte offset on a character boundary); the baseline refusal (camera layer
    /// off, no keys or no camera state at all) is a successful closed answer, never a partial script.
    pub(super) fn camera_ae_script_page(&self, cursor: u64, budget: usize) -> Result<Value, Error> {
        let script = match build_ae_camera_script_for(self) {
            Ok(script) => script,
            Err(AeCameraExportError::Unavailable | AeCameraExportError::Refused(_)) => {
                if cursor != 0 {
                    return Err(Error::InvalidRequest);
                }
                return Ok(json!({"kind":"aeCameraScriptRefused","reason":"noActiveCamera"}));
            }
            Err(AeCameraExportError::NotFinite) => return Err(Error::Unavailable),
        };
        let text = script.script.as_str();
        let total = text.len();
        let start = usize::try_from(cursor).map_err(|_| Error::InvalidRequest)?;
        if start >= total || !text.is_char_boundary(start) {
            return Err(Error::InvalidRequest);
        }
        let mut end = total.min(start.saturating_add(budget));
        loop {
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            if end <= start {
                return Err(Error::Unavailable);
            }
            let page = json!({
                "kind": "aeCameraScriptPage",
                "keyCount": script.key_count,
                "byteLength": total,
                "cursor": cursor,
                "text": &text[start..end],
                "nextCursor": if end < total { json!(end) } else { Value::Null }
            });
            let size = encoded(&self.camera_response(page.clone()))?;
            if size <= budget {
                return Ok(page);
            }
            // Every raw byte encodes to at least one byte, so dropping the excess converges.
            end -= (size - budget).min(end - start);
        }
    }
}

#[cfg(all(test, feature = "application", feature = "project_media_codec"))]
#[path = "../tests/object_camera_ae_script_read.rs"]
mod tests;
