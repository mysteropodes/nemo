//! The project (scene-root) camera writer: the camera layer and its keys (`state.cameraLayerOn`, `state.cameraKeys`) as small
//! closed deltas through the sealed settings candidate. Behavior source: `src/js/camera.js` at 1065e9d8 (`initUI` toggle /
//! addKey, `setKey`, `removeKey`, the ease editor) and the camera row's delete (`ctxDeleteCameraLayer`).
//!
//! `ensureCameraLayer` is the camera button on a project without a usable camera: it turns the layer on and, when there is
//! no key, keys frame 0 with the full-canvas frame (`defaultRect`). `toggleKey` is the Add/Remove key button: a key on
//! the frame is removed, otherwise the camera as it is evaluated on that frame (the default frame without keys) is keyed.
//! `setCameraKey` upserts a key (a new one takes rotation 0, zero handles and the ease-in-out curve; the members a request
//! does not name keep their bytes), `removeCameraKey` drops one, `setCameraEase` writes the curve leaving it and
//! `deleteCameraLayer` turns the layer off with no key. A new key re-sorts the keys by frame as `sortKeys` does; other
//! edits keep the stored order. An edit that changes nothing publishes nothing. Components keep their own camera writer.
use crate::commands::object_fill_owner::project_settings::PreparedProjectSettings;
use crate::commands::ObjectFillOwner;
use crate::object_document::{object_deserialize, Presence, ProjectCameraKey, ProjectMetadata};
use crate::object_snapshot::ObjectSnapshot;
use crate::request_receipts::DispatchErrorCode as Error;
use serde::Deserialize;

#[cfg(feature = "evaluation")]
#[path = "object_project_camera_pose.rs"]
mod camera_pose;

/// The most keys one camera may hold through this writer.
const MAX_KEYS: usize = 4096;
/// `DEFAULT_EASE` of `camera.js` (the component camera writer keeps the same constant).
const DEFAULT_EASE: [f64; 4] = [0.42, 0.0, 0.58, 1.0];

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Action {
    EnsureCameraLayer {},
    ToggleKey {
        frame: u32,
    },
    SetCameraKey {
        frame: u32,
        #[serde(default)]
        x: Presence<f64>,
        #[serde(default)]
        y: Presence<f64>,
        #[serde(default)]
        w: Presence<f64>,
        #[serde(default)]
        rot: Presence<f64>,
        #[serde(default, rename = "hOut")]
        h_out: Presence<[f64; 2]>,
        #[serde(default, rename = "hIn")]
        h_in: Presence<[f64; 2]>,
        #[serde(default)]
        ease: Presence<[f64; 4]>,
    },
    RemoveCameraKey {
        frame: u32,
    },
    SetCameraEase {
        frame: u32,
        ease: [f64; 4],
    },
    DeleteCameraLayer {},
}
struct Payload {
    command: String,
    action: Action,
}
object_deserialize!(Payload {
    command: String,
    action: Action
});

fn finite(values: &[f64]) -> bool {
    values.iter().all(|v| v.is_finite())
}
fn ease_ok(ease: &[f64; 4]) -> bool {
    finite(ease) && (0.0..=1.0).contains(&ease[0]) && (0.0..=1.0).contains(&ease[2])
}
fn valid(action: &Action, total: u32) -> bool {
    match action {
        Action::EnsureCameraLayer {} | Action::DeleteCameraLayer {} => true,
        Action::ToggleKey { frame } | Action::RemoveCameraKey { frame } => *frame < total,
        Action::SetCameraEase { frame, ease } => *frame < total && ease_ok(ease),
        Action::SetCameraKey { frame, x, y, w, rot, h_out, h_in, ease } => {
            *frame < total
                && [x, y, w, rot].iter().all(|v| v.value().is_none_or(|v| v.is_finite()))
                && w.value().is_none_or(|w| *w > 0.0)
                && h_out.value().is_none_or(|v| finite(v))
                && h_in.value().is_none_or(|v| finite(v))
                && ease.value().is_none_or(ease_ok)
        }
    }
}

/// A new key as `setKey` makes it: rotation 0, zero handles, the default ease, unless the request names them.
fn new_key(frame: u32, x: f64, y: f64, w: f64, rot: f64) -> ProjectCameraKey {
    ProjectCameraKey {
        frame: f64::from(frame),
        x,
        y,
        w,
        rot: Presence::Present(rot),
        h_out: Presence::Present([0.0, 0.0]),
        h_in: Presence::Present([0.0, 0.0]),
        ease: Presence::Present(DEFAULT_EASE),
    }
}
/// `defaultRect`: the whole canvas.
fn default_key(metadata: &ProjectMetadata, frame: u32) -> ProjectCameraKey {
    let (w, h) = metadata.canvas_dimensions();
    new_key(frame, f64::from(w) / 2.0, f64::from(h) / 2.0, f64::from(w), 0.0)
}
/// `setKey` of a missing key: push, then the stable frame sort of `sortKeys`.
fn insert(keys: &mut Vec<ProjectCameraKey>, key: ProjectCameraKey) -> Result<(), Error> {
    if keys.len() >= MAX_KEYS {
        return Err(Error::InvalidRequest);
    }
    keys.push(key);
    keys.sort_by(|a, b| a.frame.total_cmp(&b.frame));
    Ok(())
}
fn at(keys: &[ProjectCameraKey], frame: u32) -> Option<usize> {
    keys.iter().position(|k| k.frame == f64::from(frame))
}
/// The camera evaluated on `frame` (`cameraAtFrame`), through the one camera kernel (a read-queries adapter).
#[cfg(feature = "evaluation")]
fn evaluated(keys: &[ProjectCameraKey], frame: u32) -> Result<Option<(f64, f64, f64, f64)>, Error> {
    let stored: Vec<camera_pose::StoredKey> = keys
        .iter()
        .map(|k| camera_pose::StoredKey {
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
    let pose = camera_pose::pose_at(&stored, f64::from(frame));
    if pose.is_some_and(|(x, y, w, rot)| ![x, y, w, rot].iter().all(|v| v.is_finite())) {
        return Err(Error::Unavailable);
    }
    Ok(pose)
}
/// Without the camera kernel only a camera with no key can be keyed (the default frame needs no evaluation).
#[cfg(not(feature = "evaluation"))]
fn evaluated(keys: &[ProjectCameraKey], _frame: u32) -> Result<Option<(f64, f64, f64, f64)>, Error> {
    if keys.is_empty() { Ok(None) } else { Err(Error::Unavailable) }
}

fn change(before: &ProjectMetadata, action: Action) -> Result<ProjectMetadata, Error> {
    let stored = before.camera_keys();
    let layer_on = before.camera_layer_on();
    let mut keys: Vec<ProjectCameraKey> = stored.map(<[_]>::to_vec).unwrap_or_default();
    let mut on = layer_on;
    match action {
        Action::EnsureCameraLayer {} => {
            // A camera layer with keys is already usable. An on layer whose last key was removed is not: the native button keys it
            // again (the baseline kept the camera panel open there, so its Add key button did the same).
            if layer_on == Some(true) && !keys.is_empty() {
                return Ok(before.clone());
            }
            on = Some(true);
            if keys.is_empty() {
                keys.push(default_key(before, 0));
            }
        }
        Action::DeleteCameraLayer {} => {
            if layer_on != Some(true) && keys.is_empty() {
                return Ok(before.clone()); // Already no camera layer: the stored presence stays as it is.
            }
            on = Some(false);
            keys.clear();
        }
        Action::ToggleKey { frame } => match at(&keys, frame) {
            Some(found) => {
                keys.remove(found);
            }
            None => {
                let key = match evaluated(&keys, frame)? {
                    Some((x, y, w, rot)) => new_key(frame, x, y, w, rot),
                    None => default_key(before, frame),
                };
                insert(&mut keys, key)?;
            }
        },
        Action::SetCameraKey { frame, x, y, w, rot, h_out, h_in, ease } => match at(&keys, frame) {
            Some(found) => {
                let key = &mut keys[found];
                if let Some(v) = x.value() { key.x = *v; }
                if let Some(v) = y.value() { key.y = *v; }
                if let Some(v) = w.value() { key.w = *v; }
                if let Some(v) = rot.value() { key.rot = Presence::Present(*v); }
                if let Some(v) = h_out.value() { key.h_out = Presence::Present(*v); }
                if let Some(v) = h_in.value() { key.h_in = Presence::Present(*v); }
                if let Some(v) = ease.value() { key.ease = Presence::Present(*v); }
            }
            None => {
                let (Some(x), Some(y), Some(w)) = (x.value(), y.value(), w.value()) else {
                    return Err(Error::InvalidRequest);
                };
                let mut key = new_key(frame, *x, *y, *w, rot.value().copied().unwrap_or(0.0));
                if let Some(v) = h_out.value() { key.h_out = Presence::Present(*v); }
                if let Some(v) = h_in.value() { key.h_in = Presence::Present(*v); }
                if let Some(v) = ease.value() { key.ease = Presence::Present(*v); }
                insert(&mut keys, key)?;
            }
        },
        Action::RemoveCameraKey { frame } => {
            keys.remove(at(&keys, frame).ok_or(Error::NotFound)?);
        }
        Action::SetCameraEase { frame, ease } => {
            let found = at(&keys, frame).ok_or(Error::NotFound)?;
            keys[found].ease = Presence::Present(ease);
        }
    }
    // A key list that was never stored and stays empty is still not stored.
    let keys = if stored.is_none() && keys.is_empty() { None } else { Some(keys) };
    before.clone().with_camera(keys, on).map_err(|_| Error::InvalidRequest)
}

impl ObjectFillOwner {
    pub(crate) fn prepare_camera_delta_json(
        &self,
        bytes: &[u8],
    ) -> Result<PreparedProjectSettings, Error> {
        #[cfg(not(all(feature = "history", feature = "project_media_codec")))]
        {
            let _ = bytes;
            return Err(Error::Unavailable);
        }
        #[cfg(all(feature = "history", feature = "project_media_codec"))]
        {
            if bytes.len() > 4096 {
                return Err(Error::InvalidRequest);
            }
            let shape: serde_json::Value =
                serde_json::from_slice(bytes).map_err(|_| Error::InvalidRequest)?;
            if !shape
                .get("action")
                .is_some_and(serde_json::Value::is_object)
            {
                return Err(Error::InvalidRequest);
            }
            let payload: Payload =
                serde_json::from_slice(bytes).map_err(|_| Error::InvalidRequest)?;
            let origin = self.current_snapshot();
            let total = origin.document().total_frames;
            if payload.command != "object.project.camera.edit" || !valid(&payload.action, total) {
                return Err(Error::InvalidRequest);
            }
            let project = origin.project().ok_or(Error::Unavailable)?;
            let before = project.project();
            let metadata = change(before, payload.action)?;
            let changed = &metadata != before;
            if changed {
                ObjectSnapshot::check_candidate_saveable(&project.with_metadata(metadata.clone()))?;
            }
            Ok(PreparedProjectSettings {
                origin,
                metadata,
                document: None,
                changed,
            })
        }
    }
}
