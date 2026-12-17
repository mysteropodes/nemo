//! The camera pose on a frame for the project camera writer (`cameraAtFrame` of the baseline camera.js), through the one camera
//! kernel. A read-queries adapter: the writer (commands) hands it the stored keys as plain values, it consumes the evaluator, and
//! the evaluator stays the only implementation of the camera curve.
use crate::evaluation::property_camera_eval::{camera_at_frame, CameraKey};

/// One stored key as plain values (frame, x, y, w, rot, hOut, hIn, ease), absent members as `None`.
pub(super) struct StoredKey {
    pub(super) frame: f64,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) w: f64,
    pub(super) rot: Option<f64>,
    pub(super) h_out: Option<[f64; 2]>,
    pub(super) h_in: Option<[f64; 2]>,
    pub(super) ease: Option<[f64; 4]>,
}

/// `(x, y, w, rot)` of the camera on `frame`, or `None` when there is no key.
pub(super) fn pose_at(keys: &[StoredKey], frame: f64) -> Option<(f64, f64, f64, f64)> {
    let keys: Vec<CameraKey> = keys
        .iter()
        .map(|k| CameraKey { frame: k.frame, x: k.x, y: k.y, w: k.w, rot: k.rot, h_out: k.h_out, h_in: k.h_in, ease: k.ease })
        .collect();
    camera_at_frame(Some(&keys), frame).map(|pose| (pose.x, pose.y, pose.w, pose.rot))
}
