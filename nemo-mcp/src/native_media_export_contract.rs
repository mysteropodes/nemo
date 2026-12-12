//! L09-K native SVG, Lottie, Rive and media export jobs: closed request payloads. Shape only: the one native owner
//! repeats every rule on the pinned snapshot and stays the only authority. The result is the shared
//! `JobReceipt`, which (like the PNG job) is bounded by the common response check and the v2 schema.
use super::{bounded_identifier, exact, frame};
use serde_json::Value;

pub(crate) const SVG_BEGIN: &str = "job.export.svg.begin";
pub(crate) const MEDIA_BEGIN: &str = "job.export.media.begin";
pub(crate) const LOTTIE_BEGIN: &str = "job.export.lottie.begin";
pub(crate) const RIVE_BEGIN: &str = "job.export.rive.begin";
const CONTROLS: [&str; 8] = [
    "job.export.svg.status",
    "job.export.svg.cancel",
    "job.export.lottie.status",
    "job.export.lottie.cancel",
    "job.export.rive.status",
    "job.export.rive.cancel",
    "job.export.media.status",
    "job.export.media.cancel",
];
/// MAX_OBJECT_EXPORT_FRAMES: frames of one host job.
const MAX_JOB_FRAMES: usize = 32;
/// MAX_OBJECT_LOTTIE_FRAMES: frames of one Lottie job (one file, so no receipt bound applies).
const MAX_LOTTIE_FRAMES: u64 = 1200;
/// MAX_OBJECT_RIVE_FRAMES: frames of one Rive job (no file, so no receipt bound applies).
const MAX_RIVE_FRAMES: u64 = 1200;
/// One receipt lists at most this many frame names (a response is at most 4096 bytes).
const MAX_SEQUENCE_FRAMES: u64 = 120;
/// The Solo set bound of the desktop preview and export requests.
const MAX_SOLO_LAYERS: usize = 512;
/// The object export OutputSpec bound.
const MAX_DIMENSION: u64 = 4096;

pub(crate) fn owns(operation: &str) -> bool {
    [SVG_BEGIN, MEDIA_BEGIN, LOTTIE_BEGIN, RIVE_BEGIN].contains(&operation) || CONTROLS.contains(&operation)
}

fn id(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_str)
        .is_some_and(bounded_identifier)
}

/// The Solo view of the layers: at most 512 bounded ids, strictly ascending (so unique).
fn solo_layers(value: Option<&Value>) -> bool {
    value.is_none_or(|list| {
        list.as_array().is_some_and(|ids| {
            ids.len() <= MAX_SOLO_LAYERS
                && ids.iter().all(|entry| id(Some(entry)))
                && ids
                    .windows(2)
                    .all(|pair| pair[0].as_str() < pair[1].as_str())
        })
    })
}

fn scene_root(value: Option<&Value>) -> bool {
    value.and_then(Value::as_str) == Some("scene-root")
}

fn svg_begin(payload: &Value) -> bool {
    let members = ["documentSnapshotId", "contextId", "outputHandle", "frames"];
    exact(payload, &members, &["soloLayers"]).is_some_and(|m| {
        solo_layers(m.get("soloLayers"))
            && id(m.get("documentSnapshotId"))
            && scene_root(m.get("contextId"))
            && id(m.get("outputHandle"))
            && m.get("frames")
                .and_then(Value::as_array)
                .is_some_and(|frames| {
                    (1..=MAX_JOB_FRAMES).contains(&frames.len())
                        && frames
                            .iter()
                            .map(|value| frame(Some(value)))
                            .collect::<Option<Vec<u64>>>()
                            .is_some_and(|all| all.windows(2).all(|pair| pair[0] < pair[1]))
                })
    })
}

/// One file for the inclusive range `start..=end`: both bounds named, at most 1200 frames.
fn lottie_begin(payload: &Value) -> bool {
    range_begin(payload, &["includeShadowGuides"], MAX_LOTTIE_FRAMES)
        && payload
            .get("includeShadowGuides")
            .is_none_or(Value::is_boolean)
}

/// One Rive Editor animation for the inclusive range: the same closed range, no option. The editor
/// endpoint is the host's; `outputHandle` is an opaque handle, never an address the job dials.
fn rive_begin(payload: &Value) -> bool {
    range_begin(payload, &[], MAX_RIVE_FRAMES)
}

/// A pinned snapshot, the scene root, an output handle and `start <= end` within `max` frames.
fn range_begin(payload: &Value, optional: &[&str], max: u64) -> bool {
    let members = ["documentSnapshotId", "contextId", "outputHandle", "range"];
    exact(payload, &members, optional).is_some_and(|m| {
        let bounds = exact(&payload["range"], &["start", "end"], &[])
            .and_then(|range| Some((frame(range.get("start"))?, frame(range.get("end"))?)));
        id(m.get("documentSnapshotId"))
            && scene_root(m.get("contextId"))
            && id(m.get("outputHandle"))
            && bounds.is_some_and(|(start, end)| start <= end && end - start < max)
    })
}

/// Absent members mean the project work area; both present: `start <= end`; a still names its frame.
fn range(value: &Value, kind: &str) -> bool {
    let Some(m) = exact(value, &[], &["start", "end"]) else {
        return false;
    };
    let bound = |key: &str| match m.get(key) {
        None => Some(None),
        Some(found) => frame(Some(found)).map(Some),
    };
    let (Some(start), Some(end)) = (bound("start"), bound("end")) else {
        return false;
    };
    if let (Some(first), Some(last)) = (start, end) {
        if last < first || (kind == "sequence" && last - first + 1 > MAX_SEQUENCE_FRAMES) {
            return false;
        }
    }
    kind != "still" || matches!((start, end), (Some(first), Some(last)) if first == last)
}

fn output_spec(value: &Value) -> bool {
    let members = [
        "kind",
        "format",
        "width",
        "height",
        "colorInterpretation",
        "alphaMode",
    ];
    exact(value, &members, &[]).is_some_and(|m| {
        [
            ("kind", "frame"),
            ("format", "rgba8"),
            ("colorInterpretation", "srgb"),
            ("alphaMode", "straight"),
        ]
        .iter()
        .all(|(key, expected)| m.get(*key).and_then(Value::as_str) == Some(*expected))
            && ["width", "height"].iter().all(|key| {
                m.get(*key)
                    .and_then(Value::as_u64)
                    .is_some_and(|size| (1..=MAX_DIMENSION).contains(&size))
            })
    })
}

/// `fps || project fps` and `MP4_QUALITY_QV[quality || 'high'] || '65'`: 0 and "" fall back natively.
fn video(value: &Value) -> bool {
    exact(value, &[], &["fps", "quality"]).is_some_and(|m| {
        m.get("fps").is_none_or(|fps| {
            fps.as_f64()
                .is_some_and(|rate| rate.is_finite() && rate >= 0.0)
        }) && m.get("quality").is_none_or(|quality| {
            quality.as_str().is_some_and(|word| {
                word.len() <= 32
                    && word
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            })
        })
    })
}

fn media_begin(payload: &Value) -> bool {
    let required = [
        "documentSnapshotId",
        "contextId",
        "outputHandle",
        "output",
        "range",
    ];
    exact(payload, &required, &["outputSpec", "video", "soloLayers"]).is_some_and(|m| {
        let Some(output) = exact(&payload["output"], &["kind", "frameFormat"], &[]) else {
            return false;
        };
        let (Some(kind), Some(format)) = (
            output.get("kind").and_then(Value::as_str),
            output.get("frameFormat").and_then(Value::as_str),
        ) else {
            return false;
        };
        solo_layers(m.get("soloLayers"))
            && id(m.get("documentSnapshotId"))
            && scene_root(m.get("contextId"))
            && id(m.get("outputHandle"))
            && matches!(kind, "still" | "sequence" | "video")
            && matches!(format, "png" | "svg")
            && !(kind == "video" && format != "png")
            && range(&payload["range"], kind)
            && (format == "png") == m.contains_key("outputSpec")
            && m.get("outputSpec").is_none_or(output_spec)
            && m.get("video").is_none_or(|v| kind == "video" && video(v))
    })
}

pub(crate) fn request(operation: &str, payload: &Value) -> bool {
    match operation {
        SVG_BEGIN => svg_begin(payload),
        MEDIA_BEGIN => media_begin(payload),
        LOTTIE_BEGIN => lottie_begin(payload),
        RIVE_BEGIN => rive_begin(payload),
        // Status and cancel name only the job: owned by the declared transport schema alone.
        _ => super::request_schema::payload(operation, payload) == Some(true),
    }
}

#[cfg(test)]
#[path = "native_media_export_contract_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "native_media_export_contract_rive_tests.rs"]
mod rive_tests;
