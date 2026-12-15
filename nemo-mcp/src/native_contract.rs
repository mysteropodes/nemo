//! Closed request and result validation for descriptor-declared native operations.

use crate::contract::bounded_identifier;
use serde_json::{Map, Value};
use std::collections::HashSet;

#[path = "native_media_export_contract.rs"]
mod export;

#[path = "native_font_contract.rs"]
pub(crate) mod font;

#[path = "native_brush_resource_contract.rs"]
pub(crate) mod brush;

#[path = "native_reproduction_contract.rs"]
mod reproduction;

#[path = "native_property_metadata_contract.rs"]
pub(crate) mod metadata;
#[path = "native_object_contract.rs"]
mod object;
#[path = "native_text_read_contract.rs"]
pub(crate) mod text_read;

#[path = "native_audio_track_contract.rs"]
pub(crate) mod audio_track;
#[path = "native_composition_contract.rs"]
pub(crate) mod composition;
#[path = "native_custom_brush_contract.rs"]
pub(crate) mod custom_brush;
#[path = "native_guide_contract.rs"]
pub(crate) mod guide;
#[path = "native_palette_contract.rs"]
pub(crate) mod palette;
#[path = "native_perspective_contract.rs"]
pub(crate) mod perspective;
#[path = "native_project_placement_contract.rs"]
pub(crate) mod placement;
#[path = "native_project_settings_contract.rs"]
pub(crate) mod settings;
#[path = "native_shadow_contract.rs"]
pub(crate) mod shadow;
#[path = "native_workspace_contract.rs"]
pub(crate) mod workspace;

#[path = "native_comments_contract.rs"]
pub(crate) mod comments;

#[path = "native_diagnostics_contract.rs"]
mod diagnostics;
#[path = "native_frame_edit_contract.rs"]
pub(crate) mod frame_edit;
#[path = "native_history_read_contract.rs"]
pub(crate) mod history_read;
#[path = "native_import_contract.rs"]
pub(crate) mod import;
#[path = "native_item_contract.rs"]
pub(crate) mod item;
#[path = "native_layer_playhead_cut_contract.rs"]
pub(crate) mod layer_cut;
#[path = "native_layer_policy_contract.rs"]
pub(crate) mod layer_policy;
#[path = "native_object_component_contract.rs"]
pub(crate) mod object_component;
#[path = "native_object_edit_contract.rs"]
pub(crate) mod object_edit;
#[path = "native_object_rig_contract.rs"]
pub(crate) mod object_rig;
#[path = "native_property_edit_contract.rs"]
pub(crate) mod property_edit;
#[path = "native_property_read_contract.rs"]
pub(crate) mod property_read;
#[path = "native_property_track_contract.rs"]
pub(crate) mod property_track;
#[path = "native_vector_contract.rs"]
pub(crate) mod vector;
use diagnostics::diagnostics_result;

#[path = "native_request_schema.rs"]
pub(crate) mod request_schema;

const OPACITY_CURVE: [[f64; 2]; 5] = [
    [0.0, 0.0],
    [0.25, 0.156],
    [0.5, 0.5],
    [0.75, 0.844],
    [1.0, 1.0],
];

pub(crate) fn present_revision<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u64>, D::Error> {
    serde::Deserialize::deserialize(deserializer).map(Some)
}

fn exact<'a>(
    value: &'a Value,
    required: &[&str],
    optional: &[&str],
) -> Option<&'a Map<String, Value>> {
    let object = value.as_object()?;
    let allowed = required
        .iter()
        .chain(optional)
        .copied()
        .collect::<HashSet<_>>();
    (required.iter().all(|key| object.contains_key(*key))
        && object.keys().all(|key| allowed.contains(key.as_str())))
    .then_some(object)
}

fn revision(value: Option<&Value>) -> Option<u64> {
    value?
        .as_u64()
        .filter(|revision| *revision <= 9_007_199_254_740_991)
}

fn frame(value: Option<&Value>) -> Option<u64> {
    value?.as_u64().filter(|frame| *frame <= u32::MAX as u64)
}

/// Derived from the operation's declared transport branch (`ForbiddenRevisionRequest`).
#[cfg(test)]
pub(crate) fn forbids_expected_revision(operation: &str) -> bool {
    request_schema::expected_revision_policy(operation) == Some(false)
}

/// Retained semantic protections precede schema shapes. Unknown operations are
/// left to the existing registration diagnostic; a declared operation without a
/// schema branch fails closed rather than silently reaching its native owner.
pub(crate) fn validate_request(operation: &str, payload: &Value) -> bool {
    // Preserve semantic refusals and their independent negative tables before
    // applying generated shape constraints. Neither gate may bypass the other.
    if !retained_request_constraints(operation, payload) {
        return false;
    }
    match request_schema::payload(operation, payload) {
        Some(valid) => valid,
        None => crate::capabilities::native_catalog().capability_for_operation(operation).is_none(),
    }
}

// Preserve the established semantic/diagnostic precedence before byte admission.
pub(crate) fn retained_request_constraints(operation: &str, payload: &Value) -> bool {
    request_check(operation, payload).unwrap_or(true)
}

#[cfg(test)]
pub(crate) fn has_request_validator(operation: &str) -> bool {
    request_schema::declares(operation)
}

/// Operations whose request shape is owned by the declared transport schema alone. Their
/// hand-written validators are retired (CS1b, #2363): the schema branch decides exactly as the
/// old check did, pinned by `retired_request_equivalence` in `native_contract_tests.rs`.
/// Listing an operation here keeps the response-correlation gate (`validate_result`)
/// re-checking the payload against its schema; deleting a hand arm without listing it
/// would silently stop that.
const SCHEMA_OWNED_REQUESTS: [&str; 7] = [
    "command.document.object.layer.create",
    settings::symmetry::EDIT,
    custom_brush::EDIT,
    "job.export.svg.status",
    "job.export.svg.cancel",
    "job.export.media.status",
    "job.export.media.cancel",
];

/// Schema-owned requests that additionally rely on the literal integer rule of the payload
/// projection (`request_schema::LiteralType`): their retired validators read integers with
/// `as_u64`. Pinned by `perspective_requests_keep_*` in `native_request_schema_tests.rs`.
const SCHEMA_OWNED_INTEGER_REQUESTS: [&str; 2] = [perspective::READ, perspective::EDIT];

fn request_check(operation: &str, payload: &Value) -> Option<bool> {
    Some(match operation {
        op if SCHEMA_OWNED_REQUESTS.contains(&op) || SCHEMA_OWNED_INTEGER_REQUESTS.contains(&op) => {
            request_schema::payload(op, payload) == Some(true)
        }
        history_read::OP => history_read::request(payload),
        font::IMPORT | font::QUERY => font::request(operation, payload),
        brush::PUBLISH | brush::QUERY => brush::request(operation, payload),
        "query.document.object" => object::request(payload),
        "command.document.object.undo" | "command.document.object.redo" => {
            object::history_request(operation, payload)
        }
        text_read::OP => text_read::request(payload),
        metadata::OP => metadata::request(payload),
        property_read::OP => property_read::request(payload),
        "query.document.object.layer.timing" => object::timing_request(payload),
        "command.document.object.layer.visibility.set" => object::visibility_request(payload),
        "command.document.object.project.settings.edit" => settings::request(payload),
        composition::READ | composition::EDIT => composition::request(operation, payload),
        palette::READ | palette::EDIT => palette::request(operation, payload),
        guide::READ | guide::EDIT => guide::request(operation, payload),
        shadow::READ | shadow::EDIT => shadow::request(operation, payload),
        settings::symmetry::READ | settings::camera::READ | settings::camera::EDIT => settings::route_request(operation, payload),
        workspace::READ | workspace::EDIT => workspace::request(operation, payload),
        comments::READ | comments::EDIT => comments::request(operation, payload),
        custom_brush::READ => custom_brush::request(operation, payload),
        placement::OP => placement::request(payload),
        audio_track::OP => audio_track::request(payload),
        layer_policy::OP => layer_policy::request(payload),
        layer_cut::OP => layer_cut::request(payload),
        property_track::OP => property_track::request(payload),
        property_edit::OP => property_edit::request(payload),
        op if frame_edit::declares(op) => frame_edit::request(op, payload),
        op if object_component::owns(op) => object_component::request(op, payload),
        op if object_rig::admitted(op) => object_rig::request(op, payload),
        object_rig::ARCS_READ => request_schema::payload(operation, payload) == Some(true),
        op if object_edit::admitted(op) => object_edit::request(op, payload),
        op if item::owns(op) => item::request(op, payload),
        vector::VECTOR | vector::PARAMETRIC | vector::EFFECTS => {
            vector::request(operation, payload)
        }
        import::OP => import::request(payload),
        operation if export::owns(operation) => export::request(operation, payload),
        "query.diagnostics.recent" => request_schema::payload(operation, payload) == Some(true),
        "command.reproduction.opt_in"
        | "query.reproduction.status"
        | "query.reproduction.export" => request_schema::payload(operation, payload) == Some(true),
        "query.reproduction.replay" => exact(payload, &["bundle"], &[])
            .is_some_and(|value| value.get("bundle").is_some_and(reproduction::bundle)),
        "query.reproduction.report" => reproduction::report_request(payload),
        // Closed keys, types, IDs and bounds come from the request schema.
        "query.document.serialize" | "query.document.evaluate" => request_schema::payload(operation, payload) == Some(true),
        _ => return import::video_link::request_check(operation, payload),
    })
}

fn opacity_vector(value: Option<&Value>) -> bool {
    value.and_then(Value::as_array).is_some_and(|values| {
        values.len() == 1
            && values[0]
                .as_f64()
                .is_some_and(|opacity| (0.0..=100.0).contains(&opacity))
    })
}

fn zero_handle(value: Option<&Value>) -> bool {
    value.and_then(Value::as_array).is_some_and(|parts| {
        parts.len() == 2 && parts.iter().all(|part| part.as_f64() == Some(0.0))
    })
}

fn opacity_curve(value: Option<&Value>) -> bool {
    value.and_then(Value::as_array).is_some_and(|points| {
        points.len() == OPACITY_CURVE.len()
            && points.iter().zip(OPACITY_CURVE).all(|(point, expected)| {
                exact(point, &["x", "y"], &[]).is_some_and(|point| {
                    point.get("x").and_then(Value::as_f64) == Some(expected[0])
                        && point.get("y").and_then(Value::as_f64) == Some(expected[1])
                })
            })
    })
}

fn opacity_document(value: &Value) -> bool {
    let Some(document) = exact(
        value,
        &["format", "formatVersion", "totalFrames", "layers"],
        &[],
    ) else {
        return false;
    };
    let Some(total_frames) = frame(document.get("totalFrames")).filter(|frames| *frames > 0) else {
        return false;
    };
    if document.get("format").and_then(Value::as_str) != Some("nemo.native-opacity-document")
        || document.get("formatVersion").and_then(Value::as_u64) != Some(1)
    {
        return false;
    }
    let Some(layers) = document.get("layers").and_then(Value::as_array) else {
        return false;
    };
    if layers.is_empty() {
        return false;
    }
    let mut layer_ids = HashSet::with_capacity(layers.len());
    for layer in layers {
        let Some(layer) = exact(layer, &["layerUid"], &["motionStatic", "motion"]) else {
            return false;
        };
        let Some(layer_uid) = layer.get("layerUid").and_then(Value::as_str) else {
            return false;
        };
        if !bounded_identifier(layer_uid)
            || !layer_ids.insert(layer_uid)
            || (!layer.contains_key("motionStatic") && !layer.contains_key("motion"))
        {
            return false;
        }
        if let Some(motion) = layer.get("motionStatic") {
            let Some(motion) = exact(motion, &["opacity"], &[]) else {
                return false;
            };
            if !opacity_vector(motion.get("opacity")) {
                return false;
            }
        }
        if let Some(motion) = layer.get("motion") {
            let Some(motion) = exact(motion, &["opacity"], &[])
                .and_then(|motion| exact(&motion["opacity"], &["keys"], &[]))
            else {
                return false;
            };
            let Some(keys) = motion.get("keys").and_then(Value::as_array) else {
                return false;
            };
            if keys.is_empty() {
                return false;
            }
            let mut prior = None;
            for key in keys {
                let Some(key) = exact(key, &["frame", "v", "curvePoints", "hOut", "hIn"], &[])
                else {
                    return false;
                };
                let Some(frame) = frame(key.get("frame")).filter(|frame| *frame < total_frames)
                else {
                    return false;
                };
                if prior.is_some_and(|prior| frame <= prior)
                    || !opacity_vector(key.get("v"))
                    || !opacity_curve(key.get("curvePoints"))
                    || !zero_handle(key.get("hOut"))
                    || !zero_handle(key.get("hIn"))
                {
                    return false;
                }
                prior = Some(frame);
            }
        }
    }
    true
}

type ResultValidator = fn(&str, &str, &Value, &Value) -> bool;

pub(crate) fn validate_result(
    operation: &str,
    request_document_id: &str,
    payload: &Value,
    result: &Value,
) -> bool {
    if operation == history_read::OP {
        return history_read::result(payload, result);
    }
    // Request schemas are admitted at the actual original-byte ingress. Keep
    // this response-correlation gate's established semantic behavior instead
    // of reinterpreting standalone response checks with new request rules.
    if !retained_request_constraints(operation, payload) {
        return false;
    }
    match result_validator(operation) {
        Some(validator) => validator(operation, request_document_id, payload, result),
        // Fail closed (CS1/#2341): no validator passes only if pinned unchecked.
        None => MCP_RESULT_UNCHECKED.contains(&operation),
    }
}

/// Declared operations whose native result is forwarded without an adapter
/// shape check; pinned by test to exactly those lacking a result validator.
/// Add an entry only with the owning feature's sign-off; prefer a validator.
pub(crate) const MCP_RESULT_UNCHECKED: &[&str] = &[
    "command.document.apply",
    "query.document.opacity",
    "query.document.revision",
    "query.document.snapshot.acquire",
    "transaction.begin",
    "transaction.update",
    "transaction.commit",
    "transaction.cancel",
    "transaction.status",
    "history.undo",
    "history.redo",
    "job.export.png.begin",
    "job.export.png.status",
    "job.export.png.cancel",
    "job.export.svg.begin",
    "job.export.svg.status",
    "job.export.svg.cancel",
    "job.export.lottie.begin",
    "job.export.lottie.status",
    "job.export.lottie.cancel",
    "job.export.rive.begin",
    "job.export.rive.status",
    "job.export.rive.cancel",
    "job.export.media.begin",
    "job.export.media.status",
    "job.export.media.cancel",
];

#[cfg(test)]
pub(crate) fn has_result_validator(operation: &str) -> bool {
    operation == history_read::OP || result_validator(operation).is_some()
}

fn result_validator(operation: &str) -> Option<ResultValidator> {
    Some(match operation {
        font::IMPORT | font::QUERY => |o, _, p, r| font::result(o, p, r),
        property_read::OP => |_, d, p, r| property_read::result(d, p, r),
        composition::READ | composition::EDIT => |o, d, p, r| composition::result(o, d, p, r),
        palette::READ | palette::EDIT => |o, d, p, r| palette::result(o, d, p, r),
        comments::READ | comments::EDIT => |o, d, p, r| comments::result(o, d, p, r),
        custom_brush::READ | custom_brush::EDIT => |o, d, p, r| custom_brush::result(o, d, p, r),
        workspace::READ | workspace::EDIT => |o, d, p, r| workspace::result(o, d, p, r),
        perspective::READ | perspective::EDIT => |o, d, p, r| perspective::result(o, d, p, r),
        settings::symmetry::READ | settings::symmetry::EDIT | settings::camera::READ | settings::camera::EDIT => |o, d, p, r| settings::route_result(o, d, p, r),
        shadow::READ | shadow::EDIT => |o, d, p, r| shadow::result(o, d, p, r),
        guide::READ | guide::EDIT => |o, d, p, r| guide::result(o, d, p, r),
        op if brush::owns(op) => |o, _, p, r| brush::result(o, p, r),
        text_read::OP => |_, d, p, r| text_read::result(d, p, r),
        metadata::OP => |_, d, p, r| metadata::result(d, p, r),
        "query.document.object" => |_, d, p, r| object::result(d, p, r),
        "query.document.object.layer.timing" => |_, d, p, r| object::timing_result(d, p, r),
        property_edit::OP => |_, _, _, r| property_edit::result(r),
        property_track::OP => |_, _, _, r| property_track::result(r),
        layer_policy::OP => |_, _, p, r| layer_policy::result_for(p, r),
        layer_cut::OP => |_, _, _, r| layer_cut::result(r),
        op if frame_edit::declares(op) => |o, _, _, r| frame_edit::result_for_operation(o, r),
        op if object_component::owns(op) => |o, _, p, r| object_component::result_for(o, p, r),
        op if object_rig::admitted(op) => |o, _, _, r| object_rig::result(o, r),
        object_rig::ARCS_READ => |_, _, p, r| object_rig::arcs_result(p, r),
        op if object_edit::admitted(op) => |o, _, p, r| object_edit::result_for(o, p, r),
        op if item::owns(op) => |o, _, p, r| item::result(o, p, r),
        op if vector::owns(op) => |o, _, p, r| vector::result(o, p, r),
        placement::OP => |_, _, _, r| placement::result(r),
        audio_track::OP => |_, _, _, r| audio_track::result(r),
        "command.document.object.project.settings.edit" => |_, _, _, r| settings::result(r),
        "command.document.object.layer.create" => |_, _, _, r| object::create_result(r),
        import::OP => |_, _, _, r| import::result(r),
        "command.document.object.layer.visibility.set" => |_, _, _, r| object::visibility_result(r),
        "command.document.object.undo" | "command.document.object.redo" => {
            |_, _, _, r| object::history_result(r)
        }
        "query.diagnostics.recent" => |_, _, _, r| diagnostics_result(r),
        "query.reproduction.report" => |_, _, p, r| reproduction::report_result(p, r),
        op if op.starts_with("query.reproduction.") || op == "command.reproduction.opt_in" => {
            |o, _, _, r| reproduction::validate_result(o, r)
        }
        "query.document.serialize" | "query.document.evaluate" => document_read_result,
        _ => return import::video_link::result_validator(operation),
    })
}

fn document_read_result(
    operation: &str,
    request_document_id: &str,
    payload: &Value,
    result: &Value,
) -> bool {
    // Refuse rather than trust ingress: a payload that is not a selector with a literal
    // integer revision cannot be correlated, so the result is rejected as a contract error.
    let Some(selector) = payload.as_object() else {
        return false;
    };
    let Some(at_revision) = revision(selector.get("atRevision")) else {
        return false;
    };
    match operation {
        "query.document.serialize" => exact(
            result,
            &["atRevision", "documentSnapshotId", "document"],
            &[],
        )
        .is_some_and(|result| {
            revision(result.get("atRevision")) == Some(at_revision)
                && result
                    .get("documentSnapshotId")
                    .and_then(Value::as_str)
                    .is_some_and(bounded_identifier)
                && result.get("document").is_some_and(opacity_document)
        }),
        "query.document.evaluate" => exact(
            result,
            &[
                "documentSnapshotId",
                "documentId",
                "contentRevision",
                "contextId",
                "frame",
                "layers",
            ],
            &[],
        )
        .is_some_and(|result| {
            let mut ids = HashSet::new();
            result
                .get("documentSnapshotId")
                .and_then(Value::as_str)
                .is_some_and(bounded_identifier)
                && result.get("documentId").and_then(Value::as_str) == Some(request_document_id)
                && revision(result.get("contentRevision")) == Some(at_revision)
                && result.get("contextId") == selector.get("contextId")
                && result.get("frame") == selector.get("frame")
                && result
                    .get("layers")
                    .and_then(Value::as_array)
                    .is_some_and(|layers| {
                        layers.iter().all(|layer| {
                            exact(layer, &["layerUid", "value"], &[]).is_some_and(|layer| {
                                layer
                                    .get("layerUid")
                                    .and_then(Value::as_str)
                                    .is_some_and(|id| bounded_identifier(id) && ids.insert(id))
                                    && layer
                                        .get("value")
                                        .and_then(Value::as_f64)
                                        .is_some_and(|opacity| (0.0..=100.0).contains(&opacity))
                            })
                        })
                    })
        }),
        _ => false,
    }
}

#[cfg(test)]
#[path = "native_contract_tests.rs"]
mod tests;
