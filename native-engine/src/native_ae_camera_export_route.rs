//! G44 (#2357): the route of the After Effects camera script. The camera read's `aeScriptPage` selector asks for one
//! page: the pinned stored camera goes through the finished kernel (native_ae_camera_export, byte-identical to the
//! baseline writer) and the script comes back as UTF-8 byte pages that each fit the caller's complete read budget,
//! so the desktop saves it exactly as the baseline did. The caller measures and types errors; nothing is written here.
use crate::export_job::native_vector_export::native_ae_camera_export::{
    build_ae_camera_script_in, AeCameraExportError,
};
use crate::object_document::object_component_record_kernels::object_component_records::ComponentRecord;
use crate::revision::ObjectSnapshot;
use serde_json::{json, Value};

impl ObjectSnapshot {
    /// One page from `cursor` (a UTF-8 byte offset on a character boundary). `size` is the encoded size of the complete
    /// response that would carry the page. The baseline refusal (camera layer off, no keys or no camera state at all)
    /// is a successful closed answer, never a partial script; only the first page may give it. `component` is the entered
    /// component whose own camera the baseline exports (`None` for the scene).
    pub(crate) fn ae_camera_script_page<E: Copy>(
        &self,
        component: Option<&ComponentRecord>,
        cursor: u64,
        budget: usize,
        size: impl Fn(&Value) -> Result<usize, E>,
        invalid: E,
        unavailable: E,
    ) -> Result<Value, E> {
        let script = match build_ae_camera_script_in(self, component) {
            Ok(script) => script,
            Err(AeCameraExportError::Unavailable | AeCameraExportError::Refused(_)) => {
                if cursor != 0 {
                    return Err(invalid);
                }
                return Ok(json!({"kind":"aeCameraScriptRefused","reason":"noActiveCamera"}));
            }
            Err(AeCameraExportError::NotFinite) => return Err(unavailable),
        };
        let text = script.script.as_str();
        let total = text.len();
        let start = usize::try_from(cursor).map_err(|_| invalid)?;
        if start >= total || !text.is_char_boundary(start) {
            return Err(invalid);
        }
        let mut end = total.min(start.saturating_add(budget));
        loop {
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            if end <= start {
                return Err(unavailable);
            }
            let page = json!({
                "kind": "aeCameraScriptPage",
                "keyCount": script.key_count,
                "byteLength": total,
                "cursor": cursor,
                "text": &text[start..end],
                "nextCursor": if end < total { json!(end) } else { Value::Null }
            });
            let encoded = size(&page)?;
            if encoded <= budget {
                return Ok(page);
            }
            // Every raw byte encodes to at least one byte, so dropping the excess converges.
            end -= (encoded - budget).min(end - start);
        }
    }
}

#[cfg(all(test, feature = "application", feature = "project_media_codec"))]
#[path = "../tests/native_ae_camera_export_route.rs"]
mod tests;
