//! L01-J closed public contract of the native vector operations (G14, G22, G13) and of the `editable-vector-path` record
//! the object read returns. Shape and receipt validation only: the one native owner repeats every rule on the original
//! bytes. Mirrored by `src/js/adapters/native-object-vector-contract.js`.
use crate::contract::{
    NativeApplicationRequest, NativeApplicationResponse,
};
use crate::native_contract::{exact, frame};
use serde_json::Value;

pub(crate) const VECTOR: &str = "command.document.object.vector.edit";
pub(crate) const PARAMETRIC: &str = "command.document.object.parametric.edit";
pub(crate) const EFFECTS: &str = "command.document.object.path.effects.edit";
pub(crate) const FAMILY: &str = "editable-vector-path";
const MAX_ANCHORS: usize = 256;
const CAPS: [&str; 3] = ["butt", "round", "square"];
const JOINS: [&str; 3] = ["miter", "round", "bevel"];
const ORDERS: [&str; 2] = ["fillFirst", "strokeFirst"];
const PROFILES: [&str; 5] = ["taper-in", "taper-out", "taper-both", "bulge", "even"];
const EFFECT_TYPES: [&str; 2] = ["zigzag", "roughen"];

pub(crate) fn owns(operation: &str) -> bool {
    matches!(operation, VECTOR | PARAMETRIC | EFFECTS)
}

fn opaque(value: &Value) -> bool {
    value.as_str().is_some_and(|text| !text.is_empty())
}

fn finite(value: &Value) -> bool {
    value.as_f64().is_some_and(f64::is_finite)
}

fn non_negative(value: &Value) -> bool {
    value.as_f64().is_some_and(|n| n.is_finite() && n >= 0.0)
}

fn unit(value: &Value) -> bool {
    value
        .as_f64()
        .is_some_and(|n| n.is_finite() && (0.0..=1.0).contains(&n))
}

fn one_of(value: &Value, list: &[&str]) -> bool {
    value.as_str().is_some_and(|text| list.contains(&text))
}

fn pair(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|parts| parts.len() == 2 && parts.iter().all(finite))
}

/// #2256: the scene root or the id of a component context. Only the native owner knows which components the document
/// declares and refuses any other id (`not_found`); this contract bounds the shape, so a context is an id and never text.
pub(crate) fn context(value: &Value) -> bool {
    value.as_str().is_some_and(|text| {
        !text.is_empty()
            && text.len() <= 128
            && text.chars().all(|c| c.is_ascii_alphanumeric() || "._:/-".contains(c))
    })
}

fn target(value: &Value, create: bool) -> bool {
    let stroke = if create {
        value["strokeId"] == ""
    } else {
        opaque(&value["strokeId"])
    };
    exact(
        value,
        &["contextId", "frameScope", "layerUid", "strokeId"],
        &[],
    )
    .is_some()
        && context(&value["contextId"])
        && opaque(&value["layerUid"])
        && stroke
        && exact(&value["frameScope"], &["kind", "frame"], &[]).is_some()
        && one_of(&value["frameScope"]["kind"], &["authored", "reference"])
        && frame(value["frameScope"].get("frame")).is_some()
}

#[path = "native_vector_contract_shapes.rs"]
mod shapes;
#[path = "native_vector_batch_contract.rs"]
mod batch;
use shapes::{record_shape, shape};

#[path = "native_vector_bitmap_read.rs"]
mod bitmap_read;

pub(crate) fn record(value: &Value) -> bool {
    bitmap_read::record(value)
}

fn effect(value: &Value) -> bool {
    exact(value, &["type"], &["enabled", "p1", "p2", "p3"]).is_some_and(|object| {
        one_of(&value["type"], &EFFECT_TYPES)
            && object.get("enabled").is_none_or(Value::is_boolean)
            && ["p1", "p2", "p3"]
                .iter()
                .all(|key| object.get(*key).is_none_or(|v| v.is_null() || finite(v)))
    })
}

fn mask_edit(value: &Value) -> bool {
    match value["kind"].as_str() {
        Some("mode") => {
            exact(value, &["kind", "mode"], &[]).is_some()
                && one_of(&value["mode"], &["add", "subtract", "intersect"])
        }
        Some("feather") => {
            exact(value, &["kind", "value"], &[]).is_some() && finite(&value["value"])
        }
        Some("unset") => exact(value, &["kind"], &[]).is_some(),
        _ => false,
    }
}

/// `trimClip` (#2361): the stop-at-axis clip a mirror takes after Trim Stroke Ends, as `{axis, mirrors}`: four finite axis
/// numbers and 1..=32 `[drawn, mirror]` pairs of record indices, each index used once. Valid only beside `trimEnds`; absent is
/// valid. The one native owner checks the indices against the records.
pub(crate) fn trim_clip(payload: &Value) -> bool {
    let Some(clip) = payload.get("trimClip") else {
        return true;
    };
    let pairs = clip["mirrors"].as_array();
    let index = |v: &Value| v.as_u64().filter(|n| u32::try_from(*n).is_ok());
    let used: Vec<Option<u64>> = pairs.into_iter().flatten().flat_map(|p| p.as_array().filter(|p| p.len() == 2).into_iter().flatten().map(index)).collect();
    exact(clip, &["axis", "mirrors"], &[]).is_some()
        && payload.get("trimEnds").is_some()
        && clip["axis"].as_array().is_some_and(|axis| axis.len() == 4 && axis.iter().all(finite))
        && pairs.is_some_and(|p| (1..=32).contains(&p.len()) && p.iter().all(|pair| pair.as_array().is_some_and(|pair| pair.len() == 2)))
        && used.iter().all(Option::is_some)
        && used.iter().collect::<std::collections::HashSet<_>>().len() == used.len()
}

/// #2371 slice 2: the current profile an edit stamps (`owner` of a vector batch and of a Fill Brush commit): a non-empty
/// `ownerId` and an optional non-empty `ownerName` and `ownerColor`, each at most 1024 characters.
pub(crate) fn review_owner(value: &Value) -> bool {
    let text = |v: &Value| v.as_str().is_some_and(|s| !s.is_empty() && s.chars().count() <= 1024);
    exact(value, &["ownerId"], &["ownerName", "ownerColor"])
        .is_some_and(|o| text(&o["ownerId"]) && ["ownerName", "ownerColor"].iter().all(|k| o.get(*k).is_none_or(text)))
}

pub(crate) fn request(operation: &str, payload: &Value) -> bool {
    let Some(command) = payload["command"].as_str() else {
        return false;
    };
    let named = |extra: &[&str]| {
        let mut keys = vec!["command"];
        keys.extend_from_slice(extra);
        exact(payload, &keys, &[]).is_some()
    };
    // G15: the two creates take an optional `placement` (front by default, or behind), an optional
    // `trimEnds` overshoot limit (finite, above zero; the baseline trimStrokeEndsMax) and an optional
    // `keyframe: "copy"` (a held cell keys with what it showed; absent keys it empty, as Draw does).
    let creates = |extra: &[&str]| {
        let mut keys = vec!["command"];
        keys.extend_from_slice(extra);
        exact(payload, &keys, &["placement", "trimEnds", "trimClip", "keyframe"]).is_some()
            && trim_clip(payload)
            && payload
                .get("placement")
                .is_none_or(|p| p == "front" || p == "behind")
            && payload
                .get("trimEnds")
                .is_none_or(|t| t.as_f64().is_some_and(|v| v.is_finite() && v > 0.))
            && payload.get("keyframe").is_none_or(|k| k == "copy")
    };
    match (operation, command) {
        (VECTOR, "object.vector.create") => {
            creates(&["record"]) && record_shape(&payload["record"], true)
        }
        // G23: 2..=32 creates sharing one layer and frame, as one revision and one undo entry.
        (VECTOR, "object.vector.createMany") => {
            creates(&["records"])
                && payload["records"].as_array().is_some_and(|records| {
                    (2..=32).contains(&records.len())
                        && records.iter().all(|r| record_shape(r, true))
                        && records.iter().all(|r| {
                            r["target"]["layerUid"] == records[0]["target"]["layerUid"]
                                && r["target"]["contextId"] == records[0]["target"]["contextId"]
                                && r["target"]["frameScope"] == records[0]["target"]["frameScope"]
                        })
                })
        }
        (VECTOR, "object.vector.batch") => batch::request(payload),
        (VECTOR, "object.vector.recolour") => batch::recolour_request(payload),
        (VECTOR, "object.vector.replace") => {
            named(&["record"])
                && record_shape(&payload["record"], false)
                && payload["record"]["target"]["frameScope"]["kind"] == "authored"
        }
        (VECTOR, "object.vector.delete") => {
            named(&["stableTarget"]) && target(&payload["stableTarget"], false)
        }
        (VECTOR, "object.vector.mask.edit") => {
            named(&["stableTarget", "maskEdit"])
                && target(&payload["stableTarget"], false)
                && mask_edit(&payload["maskEdit"])
        }
        (PARAMETRIC, "object.parametric.set") => {
            named(&["stableTarget", "paramShape"])
                && target(&payload["stableTarget"], false)
                && shape(&payload["paramShape"], true)
        }
        (PARAMETRIC, "object.parametric.translate") => {
            named(&["stableTarget", "delta"])
                && target(&payload["stableTarget"], false)
                && pair(&payload["delta"])
        }
        (PARAMETRIC, "object.parametric.scale") => {
            named(&["stableTarget", "scale", "anchor"])
                && target(&payload["stableTarget"], false)
                && pair(&payload["scale"])
                && pair(&payload["anchor"])
        }
        // #2372 "Rendre dynamique": the engine fixes the ellipse intent and stamps the box, so only the target travels.
        (PARAMETRIC, "object.parametric.convert") => {
            named(&["stableTarget"]) && target(&payload["stableTarget"], false)
        }
        (EFFECTS, "object.path.effects.set") => {
            named(&["layerUid", "stack"])
                && opaque(&payload["layerUid"])
                && payload["stack"]
                    .as_array()
                    .is_some_and(|stack| stack.iter().all(effect))
        }
        _ => false,
    }
}

fn command_receipt(value: &Value) -> bool {
    value["applied"].is_boolean()
        && value["historyEntriesAdded"].as_u64() == Some(u64::from(value["applied"] == true))
}

/// The vector edit receipt names the operation it ran and the stroke it touched: an owner-allocated id for a create, the
/// stable target for a replace or delete. Parameter and effect-stack receipts are the compact command result.
pub(crate) fn result(operation: &str, payload: &Value, value: &Value) -> bool {
    match operation {
        VECTOR => {
            let Some(ran) = payload["command"]
                .as_str()
                .and_then(|command| command.strip_prefix("object.vector."))
            else {
                return false;
            };
            if ran == "batch" {
                return batch::result(payload, value);
            }
            if ran == "recolour" {
                return batch::recolour_result(payload, value);
            }
            let Some(stroke) = value["strokeId"].as_str() else {
                return false;
            };
            if ran == "createMany" {
                let Some(ids) = value["strokeIds"].as_array() else {
                    return false;
                };
                let count = payload["records"].as_array().map_or(0, Vec::len);
                return exact(
                    value,
                    &["applied", "historyEntriesAdded", "operation", "strokeId", "strokeIds"],
                    &[],
                )
                .is_some()
                    && command_receipt(value)
                    && value["applied"] == true
                    && value["operation"] == "createMany"
                    && ids.len() == count
                    && ids.first().and_then(Value::as_str) == Some(stroke)
                    && ids
                        .iter()
                        .all(|id| id.as_str().is_some_and(|id| id.starts_with("native-stroke:")))
                    && ids.iter().collect::<std::collections::HashSet<_>>().len() == ids.len();
            }
            let stroke_matches = match ran {
                "create" => value["applied"] == true && stroke.starts_with("native-stroke:"),
                "replace" => payload["record"]["target"]["strokeId"].as_str() == Some(stroke),
                "delete" | "mask.edit" => {
                    payload["stableTarget"]["strokeId"].as_str() == Some(stroke)
                }
                _ => false,
            };
            exact(
                value,
                &["applied", "historyEntriesAdded", "operation", "strokeId"],
                &[],
            )
            .is_some()
                && command_receipt(value)
                && value["operation"].as_str() == Some(ran)
                && stroke_matches
        }
        PARAMETRIC | EFFECTS => {
            exact(value, &["applied", "historyEntriesAdded"], &[]).is_some()
                && command_receipt(value)
        }
        _ => true,
    }
}

/// A successful receipt belongs to the request owner and advances the revision by exactly its own disposition: one when
/// applied, none for an exact no-op. Complete responses stay within the operation's reply bound: 4096 bytes, larger for a batch.
pub(crate) fn response_matches(
    request: &NativeApplicationRequest,
    response: &NativeApplicationResponse,
) -> bool {
    if !owns(&request.operation) {
        return true;
    }
    let Some(value) = &response.result else {
        return false;
    };
    response.request_id == request.request_id
        && response.instance_id == request.instance_id
        && response.document_id == request.document_id
        && request
            .expected_revision
            .and_then(|before| before.checked_add(u64::from(value["applied"] == true)))
            == Some(response.content_revision)
        && serde_json::to_vec(response).is_ok_and(|bytes| bytes.len() <= crate::wire::native_response_byte_limit(&request.operation))
}

#[cfg(test)]
#[path = "native_vector_contract_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "native_vector_create_many_tests.rs"]
mod create_many_tests;

#[cfg(test)]
#[path = "native_vector_bitmap_read_tests.rs"]
mod bitmap_read_tests;
