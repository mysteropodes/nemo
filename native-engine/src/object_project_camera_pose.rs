//! The camera pose on a frame for the project camera writer (`cameraAtFrame` of the baseline camera.js), read from the stored keys
//! of the edited snapshot through the one camera kernel. A read-queries adapter: the writer (commands) consumes it, it consumes the
//! evaluator, and the evaluator stays the only implementation of the camera curve.
use crate::evaluation::property_camera_eval::{camera_at_frame, CameraKey};
use crate::object_document::ProjectCameraKey;

/// `(x, y, w, rot)` of the camera on `frame`, or `None` when there is no key.
pub(super) fn pose_at(keys: &[ProjectCameraKey], frame: f64) -> Option<(f64, f64, f64, f64)> {
    let keys: Vec<CameraKey> = keys
        .iter()
        .map(|k| CameraKey {
            frame: k.frame,
            x: k.x,
            y: k.y,
            w: k.w,
            rot: k.rot.value().copied(),
            h_out: k.h_out.value().copied(),
            h_in: k.h_in.value().copied(),
            ease: k.ease.value().copied(),
        })
        .collect();
    camera_at_frame(Some(&keys), frame).map(|pose| (pose.x, pose.y, pose.w, pose.rot))
}
