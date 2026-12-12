//! G44 (#2357): the camera read's aeScriptPage answers. A page carries one non-empty UTF-8 slice of the After Effects
//! camera script at the requested byte cursor; the chain ends with a null nextCursor at byteLength. The baseline
//! refusal (no active camera) is a closed answer that only the first page may give.
use crate::native_contract::exact;
use serde_json::Value;

const SAFE: u64 = 9_007_199_254_740_991;

fn count(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(Value::as_u64).filter(|n| *n <= SAFE)
}
pub(super) fn page(v: &Value, selector: &Value) -> bool {
    let Some(cursor) = selector["cursor"].as_u64() else {
        return false;
    };
    if v["kind"] == "aeCameraScriptRefused" {
        return cursor == 0
            && exact(v, &["kind", "reason"], &[]).is_some()
            && v["reason"] == "noActiveCamera";
    }
    if exact(
        v,
        &[
            "kind",
            "keyCount",
            "byteLength",
            "cursor",
            "text",
            "nextCursor",
        ],
        &[],
    )
    .is_none()
        || v["kind"] != "aeCameraScriptPage"
        || v["cursor"].as_u64() != Some(cursor)
    {
        return false;
    }
    let (Some(keys), Some(total), Some(text)) = (
        count(v, "keyCount"),
        count(v, "byteLength"),
        v["text"].as_str(),
    ) else {
        return false;
    };
    let Some(end) = cursor.checked_add(text.len() as u64) else {
        return false;
    };
    if keys == 0 || text.is_empty() || end > total {
        return false;
    }
    if end < total {
        v["nextCursor"].as_u64() == Some(end)
    } else {
        v["nextCursor"].is_null()
    }
}
#[cfg(test)]
#[path = "native_camera_ae_script_contract_tests.rs"]
mod tests;
