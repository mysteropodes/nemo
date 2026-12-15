//! Component Time Remap on and off (#2354): `enableTimeRemap` / `disableTimeRemap` of `src/js/motion.js` (origin/main) for a
//! component instance layer, the writers behind the script rows `Layer.enableTimeRemap()` / `Layer.disableTimeRemap()`
//! (`src/js/nemo-script.js`), as the `timeRemap` member of the instance edit. Declared as a private child of
//! `object_component_instance_set.rs`.
//!
//! Baseline enable: refused (a toast, nothing written) when the layer is already remapped; otherwise the instance stores two
//! linear keys, internal frame 0 at the layer's in point and the component's last frame (`max(0, totalFrames - 1)`) at
//! `max(in + 1, out)`, so turning it on changes nothing on screen. The in and out points are the layer's clamped resolved
//! edges (`layerInPoint` / `layerOutPoint`), read here by the immutable range evaluator at the outer frame the playhead is on
//! (`atFrame`, required with an enable). The two keys are `VideoTiming::enabled_track`, the same seed the video placement uses.
//! Baseline disable: `delete ld.timeRemap` when the layer holds one, nothing otherwise.
use crate::commands::object_fill_owner::component_owner::object_component_convert_support::SetupError;
use crate::object_document::object_component_record_kernels::object_component_records::{
    ComponentInstance, SCENE_CONTEXT,
};
use crate::object_document::placement_offset::VideoTiming;
use crate::object_document::{ObjectDocument, Presence, RangeEvaluator};
use serde_json::Number;

fn unavailable() -> SetupError {
    SetupError::RemapUnavailable(
        "component-time-remap: the layer's in and out points cannot be resolved exactly at this frame.",
    )
}

/// Writes the wanted Time Remap state onto `next` (the instance record being edited). `None` leaves it alone.
pub(crate) fn apply_time_remap(
    document: &ObjectDocument,
    layer_uid: &str,
    next: &mut ComponentInstance,
    wanted: Option<bool>,
    frame: Option<u32>,
) -> Result<(), SetupError> {
    match wanted {
        None => Ok(()),
        Some(false) => {
            if next.time_remap().is_some() {
                next.time_remap = Presence::Missing;
            }
            Ok(())
        }
        Some(true) if next.time_remap().is_some() => Ok(()),
        Some(true) => {
            let frame = frame.ok_or(SetupError::PlaybackInvalid)?;
            let total = document
                .component_set()
                .and_then(|set| {
                    set.components
                        .iter()
                        .find(|c| c.symbol_id() == next.symbol_id)
                })
                .ok_or_else(|| SetupError::UnknownComponent(next.symbol_id.clone()))?
                .total_frames();
            let range = RangeEvaluator::for_document(document, SCENE_CONTEXT, frame)
                .and_then(|evaluator| evaluator.resolve(layer_uid, true))
                .map_err(|_| unavailable())?;
            let number = |value: f64| Number::from_f64(value).ok_or_else(unavailable);
            let last = Number::from(total.max(1) - 1);
            let track = VideoTiming::enabled_track(
                &number(range.in_point)?,
                &number(range.out_point)?,
                &last,
            )
            .ok_or_else(unavailable)?;
            next.time_remap = Presence::Present(Some(track));
            Ok(())
        }
    }
}
