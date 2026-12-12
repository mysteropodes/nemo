//! The frames of one Rive range, read one paint plan at a time (#2357 G44 job join). A host that may
//! read only a bounded number of frames per owner borrow keeps this between its calls: it holds the
//! shown strokes of each frame, the layer names and brush inputs of the range and the pinned snapshot
//! (for the camera poses), never a paint plan or a render scene.
use crate::export_job::native_vector_export::native_vector_export_rive::{
    plan_lanes, strokes_by_layer, RiveExportError, RivePlan, RiveSpec, Stroke,
};
use crate::object_render_scene::ObjectPaintPlan;
use crate::revision::ObjectSnapshot;
use std::collections::HashMap;

/// `brush_wobble_inputs`: the preset's nib size, scatter and spacing.
pub(crate) type Wobble = (Option<f64>, Option<f64>, Option<f64>);

/// `plan` is frame `index` of the range and pinned to the snapshot of `first`.
pub(super) fn check(
    first: &ObjectPaintPlan,
    plan: &ObjectPaintPlan,
    spec: &RiveSpec,
    index: usize,
) -> Result<(), RiveExportError> {
    if plan.packet().frame() != spec.start + index as u32 {
        return Err(RiveExportError::WrongFrame { index });
    }
    if plan.packet().snapshot().snapshot_id() != first.packet().snapshot().snapshot_id() {
        return Err(RiveExportError::MixedSnapshot);
    }
    Ok(())
}

pub(crate) struct RiveFrames {
    spec: RiveSpec,
    snapshot: Option<ObjectSnapshot>,
    names: Vec<String>,
    wobble: HashMap<String, Option<Wobble>>,
    frames: Vec<Vec<Vec<Stroke>>>,
}

impl RiveFrames {
    pub(crate) fn new(spec: RiveSpec) -> Self {
        Self {
            spec,
            snapshot: None,
            names: Vec::new(),
            wobble: HashMap::new(),
            frames: Vec::new(),
        }
    }

    /// How many frames of the range have been pushed.
    pub(crate) fn read(&self) -> usize {
        self.frames.len()
    }

    pub(crate) fn spec(&self) -> &RiveSpec {
        &self.spec
    }

    /// The next frame of the range, in order, pinned to the first plan's snapshot.
    pub(crate) fn push(&mut self, plan: &ObjectPaintPlan) -> Result<(), RiveExportError> {
        let (spec, index) = (&self.spec, self.frames.len());
        if spec.start > spec.end || index as u64 > u64::from(spec.end - spec.start) {
            return Err(RiveExportError::InvalidRange);
        }
        if plan.packet().frame() != spec.start + index as u32 {
            return Err(RiveExportError::WrongFrame { index });
        }
        let packet = plan.packet();
        match &self.snapshot {
            Some(pinned) if pinned.snapshot_id() != packet.snapshot().snapshot_id() => {
                return Err(RiveExportError::MixedSnapshot)
            }
            Some(_) => {}
            None => {
                self.snapshot = Some(packet.snapshot().clone());
                self.names = packet
                    .source_layers()
                    .iter()
                    .map(|layer| {
                        layer
                            .name
                            .value()
                            .map_or("undefined".to_string(), |n| n.clone())
                    })
                    .collect();
            }
        }
        let shown = strokes_by_layer(plan, self.names.len())?;
        // The presets are the pinned project's, so any frame's packet answers as the first one does.
        for key in shown.iter().flatten().filter_map(|s| s.texture.as_ref()) {
            if !self.wobble.contains_key(key) {
                self.wobble
                    .insert(key.clone(), packet.brush_wobble_inputs(key));
            }
        }
        self.frames.push(shown);
        Ok(())
    }

    /// The whole range as the baseline plans it; every frame of the range must have been pushed.
    pub(crate) fn finish(self) -> Result<RivePlan, RiveExportError> {
        let spec = &self.spec;
        let snapshot = match &self.snapshot {
            Some(snapshot)
                if spec.start <= spec.end
                    && self.frames.len() as u64 == u64::from(spec.end - spec.start) + 1 =>
            {
                snapshot
            }
            _ => return Err(RiveExportError::InvalidRange),
        };
        let poses = (spec.start..=spec.end)
            .map(|f| {
                snapshot
                    .sampled_camera_pose(f64::from(f))
                    .map(|pose| pose.map(|p| [p.x, p.y, p.w, p.rot]))
                    .map_err(|_| RiveExportError::CameraUnavailable { frame: f })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let camera = poses
            .iter()
            .all(Option::is_some)
            .then(|| poses.into_iter().flatten().collect());
        plan_lanes(&self.frames, &self.names, camera, &self.wobble, spec)
    }
}
