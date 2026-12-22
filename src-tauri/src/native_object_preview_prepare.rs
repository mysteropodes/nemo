//! CPU-only preview admission. The existing host retains every mutable owner.
use crate::application_mcp::HeldEdit;
use crate::native_dispatch::NativeObjectHost;
use native_engine::{
    application::{
        prepare_ghost_underlay, prepare_object_motion_exposure_frame_for_control,
        prepare_object_motion_fallback_frame_for_control, ObjectMotionFrameControl,
    },
    desktop_viewport::{ObjectPreviewNavigation, ObjectPreviewView},
    history::NativeObjectHistory,
    object_frame_packet::ObjectFrameSelector,
    object_render_scene::{
        viewport_checker_quality_suffix, viewport_outline_quality_suffix, viewport_review_quality_suffix, viewport_shadow_guides_quality_suffix, viewport_solo_quality_suffix, GhostReceipt,
        GhostUnderlayRequest, ObjectBrushAdmission, ObjectCompositionWitness, ObjectPaintPlan, ViewportReviewRequest,
    },
    object_snapshot::ObjectSnapshot,
    scheduler::{EvaluationKey, OutputSpec},
};

// Never exported, cloned or detached from the existing preview owner.
pub(super) struct PreparedObjectPreview {
    pub(super) snapshot: ObjectSnapshot,
    pub(super) admission: ObjectBrushAdmission,
    pub(super) output: OutputSpec,
    pub(super) view: ObjectPreviewView,
    pub(super) navigation: ObjectPreviewNavigation,
    /// Viewport-only onion / Ghost All settings, part of the canonical quality identity of the frame, and the revision they show.
    pub(super) ghosts: Option<(GhostUnderlayRequest, ObjectSnapshot)>,
    /// #2373: screen px per composition px when the viewport paints the transparency checker; part of the quality identity.
    pub(super) checker_scale: Option<f64>,
    /// #2372: screen px per composition px when the viewport draws the Current frame outline; part of the quality identity.
    pub(super) outline_scale: Option<f64>,
    /// #2373: the Shadow guides switch is off in this viewport frame; part of the quality identity.
    pub(super) hide_shadow_guides: bool,
    /// #2371: the layers soloed in this viewport frame (sorted, unique); part of the quality identity. Empty when no layer is soloed.
    pub(super) solo_layers: Vec<String>,
    /// #2371: the Review view of this viewport frame and the screen px per composition px it outlines at; part of the quality
    /// identity. `None` when the request asked for none.
    pub(super) review: Option<(ViewportReviewRequest, f64)>,
}

/// The evaluation of a preview's frame and its scene admission, made on a worker thread before the main thread is asked for the
/// surface. Values only: it holds no owner, changes no owner, and is spent only by the exact source and frame it was made for.
pub(crate) struct ObjectPreviewAhead {
    frame: ObjectMotionFrameControl,
    /// Absent when that frame was refused: the presenting turn reports the refusal.
    admission: Option<ObjectBrushAdmission>,
    /// The transient document that frame belongs to, when a drag holds an edit.
    held: Option<HeldObjectEdit>,
    /// The revision whose ghosts the frame shows, when it is not the frame's own.
    over: Option<ObjectSnapshot>,
}

/// An edit held over the committed revision `over`: the document it would leave, or why it was refused there.
struct HeldObjectEdit {
    over: ObjectSnapshot,
    history: Result<NativeObjectHistory, String>,
}

impl PreparedObjectPreview {
    /// The one canonical cache identity of this preview: view, navigation and the onion settings.
    pub(super) fn quality(&self) -> String {
        let base = self.navigation.quality(self.view);
        let base = match &self.ghosts {
            Some((ghosts, _)) => format!("{base}{}", ghosts.quality_suffix()),
            None => base,
        };
        let base = match self.checker_scale {
            Some(scale) => format!("{base}{}", viewport_checker_quality_suffix(scale)),
            None => base,
        };
        let base = match self.outline_scale {
            Some(scale) => format!("{base}{}", viewport_outline_quality_suffix(scale)),
            None => base,
        };
        let base = if self.hide_shadow_guides {
            format!("{base}{}", viewport_shadow_guides_quality_suffix())
        } else {
            base
        };
        let base = if self.solo_layers.is_empty() {
            base
        } else {
            format!("{base}{}", viewport_solo_quality_suffix(&self.solo_layers))
        };
        match &self.review {
            Some((review, scale)) => format!("{base}{}", viewport_review_quality_suffix(review, *scale)),
            None => base,
        }
    }

    /// Only a materialized native plan supplies resource versions. CPU admission
    /// alone is not a paint plan, scheduler key or presentation proof.
    pub(super) fn materialized_key(&self, plan: &ObjectPaintPlan) -> Result<EvaluationKey, String> {
        let packet = self.admission.packet();
        EvaluationKey::new(
            self.snapshot.snapshot_id(),
            packet.context_id(),
            packet.frame(),
            self.quality(),
            self.output.clone(),
            plan.scene_resource_versions()
                .map_err(|error| format!("preview scene resources: {error:?}"))?,
        )
        .map_err(|error| error.to_string())
    }
}

impl NativeObjectHost {
    pub(super) fn prepare_object_preview(
        &mut self,
        expected: &ObjectFrameSelector<'_>,
        output: OutputSpec,
        pending_proof_fallback: bool,
    ) -> Result<PreparedObjectPreview, String> {
        self.prepare_object_preview_view(
            expected,
            output,
            ObjectPreviewView::Canvas,
            pending_proof_fallback,
        )
    }

    pub(super) fn prepare_object_preview_view(
        &mut self,
        expected: &ObjectFrameSelector<'_>,
        output: OutputSpec,
        view: ObjectPreviewView,
        pending_proof_fallback: bool,
    ) -> Result<PreparedObjectPreview, String> {
        self.prepare_object_preview_navigation(
            expected,
            output,
            view,
            ObjectPreviewNavigation::default(),
            None,
            pending_proof_fallback,
            None,
        )
    }

    /// Everything the presenting turn would evaluate from the document alone, a refused frame included: that turn reports
    /// it as if it had made it. `None` leaves all of it to that turn.
    pub(crate) fn evaluate_object_preview_ahead(
        &mut self,
        expected: &ObjectFrameSelector<'_>,
        held: Option<&HeldEdit>,
    ) -> Option<ObjectPreviewAhead> {
        if self.released.is_some()
            || self.preview.released
            || self.preview.blocked.is_some()
            || expected.content_revision != self.history.content_revision()
        {
            return None;
        }
        if let Some(held) = held {
            return self.evaluate_held_object_edit(expected, held).ok();
        }
        let snapshot = self.history.acquire_snapshot(expected.content_revision)?;
        let control = &self.preview.motion_control;
        let frame = control.evaluate_ahead(&self.history, &snapshot, expected)?;
        let admission = frame
            .ahead_packet()
            .and_then(|packet| ObjectBrushAdmission::prepare(packet, expected).ok());
        Some(ObjectPreviewAhead {
            frame,
            admission,
            held: None,
            over: None,
        })
    }
    pub(super) fn prepare_object_preview_navigation(
        &mut self,
        expected: &ObjectFrameSelector<'_>,
        output: OutputSpec,
        view: ObjectPreviewView,
        navigation: ObjectPreviewNavigation,
        ghosts: Option<GhostUnderlayRequest>,
        pending_proof_fallback: bool,
        ahead: Option<ObjectPreviewAhead>,
    ) -> Result<PreparedObjectPreview, String> {
        navigation.validate()?;
        if let Some(ghosts) = &ghosts {
            ghosts.validate().map_err(str::to_owned)?;
        }
        if self.released.is_some() || self.preview.released {
            return Err("native object host was released".into());
        }
        if let Some(error) = &self.preview.blocked {
            return Err(format!("native object preview requires cleanup: {error}"));
        }
        if expected.content_revision != self.history.content_revision() {
            return Err("native object preview revision is stale".into());
        }
        let snapshot = self
            .history
            .acquire_snapshot(expected.content_revision)
            .ok_or("native object preview snapshot is unavailable")?;
        // Validate the complete retained source before disturbing deferred work.
        let mut ghosts_of = snapshot.clone();
        let admission_ahead = ahead.and_then(|ahead| {
            self.preview.motion_control.adopt_ahead(ahead.frame);
            if let Some(over) = ahead.over {
                ghosts_of = over;
            }
            ahead.admission
        });
        let prepared = prepare_object_motion_exposure_frame_for_control(
            &self.history,
            &snapshot,
            expected,
            &mut self.preview.motion_control,
        );
        // The admission made ahead belongs to the frame made ahead: it stands only when that frame was the one admitted.
        let unused = self.preview.motion_control.retire_ahead();
        let admission_ahead = admission_ahead.filter(|_| prepared.is_ok() && !unused);
        let packet = match prepared {
            Ok(packet) => packet,
            Err(error) if pending_proof_fallback => {
                prepare_object_motion_fallback_frame_for_control(
                    &self.history,
                    &snapshot,
                    expected,
                    &self.preview.motion_control,
                )
                .map_err(|_| format!("preview selector: {error}"))?
            }
            Err(error) => return Err(format!("preview selector: {error}")),
        };
        let admission = match admission_ahead {
            Some(admission) => admission,
            None => ObjectBrushAdmission::prepare(&packet, expected)
                .map_err(|error| format!("preview scene admission: {error:?}"))?,
        };
        if output.kind() != "frame"
            || output.format() != "rgba8"
            || output.color_interpretation() != "srgb"
            || output.alpha_mode() != "straight"
        {
            return Err("native object preview output is unavailable".into());
        }
        Ok(PreparedObjectPreview {
            snapshot,
            admission,
            output,
            view,
            navigation,
            ghosts: ghosts.map(|ghosts| (ghosts, ghosts_of)),
            checker_scale: None,
            outline_scale: None,
            hide_shadow_guides: false,
            solo_layers: Vec::new(),
            review: None,
        })
    }
}

/// The viewport witness with its onion / Ghost All underlay attached and what the renderer will report about it. The
/// retained vector source of the presented frame is hit-test geometry and never contains ghosts.
pub(super) fn attach_ghosts(
    composition: ObjectCompositionWitness,
    ghosts: Option<&(GhostUnderlayRequest, ObjectSnapshot)>,
    frame: u32,
) -> Result<(ObjectCompositionWitness, Option<GhostReceipt>), String> {
    let Some((request, snapshot)) = ghosts else {
        return Ok((composition, None));
    };
    let underlay = prepare_ghost_underlay(snapshot, request, frame);
    let receipt = underlay.receipt();
    let composition = composition
        .with_ghost_underlay(underlay)
        .map_err(|e| format!("preview onion composition: {e:?}"))?;
    Ok((composition, Some(receipt)))
}

/// The view-only aids of a viewport witness, in the order the canonical quality identity lists them: the transparency checker
/// (#2373) behind the artwork, then the Current frame outline (#2372). An export witness never goes through here.
pub(super) fn attach_view_aids(
    composition: ObjectCompositionWitness,
    canvas: (u32, u32),
    checker: Option<f64>,
    outline: Option<f64>,
    hide_shadow_guides: bool,
    solo_layers: &[String],
    review: Option<(&ViewportReviewRequest, f64)>,
) -> Result<ObjectCompositionWitness, String> {
    // `canvas` is the host's target: larger than the project canvas, it frames the canvas in the whole canvas area (the
    // baseline pasteboard). The view projection was read before, so it keeps the canvas' own extent.
    let composition = composition
        .with_viewport_frame(canvas)
        .map_err(|e| format!("preview frame: {e:?}"))?;
    let composition = match checker {
        Some(scale) => composition
            .with_viewport_checker(canvas, scale)
            .map_err(|e| format!("preview transparency checker: {e:?}"))?,
        None => composition,
    };
    let composition = match outline {
        Some(scale) => composition
            .with_viewport_outline(scale)
            .map_err(|e| format!("preview current frame outline: {e:?}"))?,
        None => composition,
    };
    let composition = if hide_shadow_guides {
        composition
            .with_viewport_hidden_shadow_guides()
            .map_err(|e| format!("preview hidden shadow guides: {e:?}"))?
    } else {
        composition
    };
    // #2371: the Solo view of the layers, then the Review view, last, as the quality identity lists them.
    let composition = composition
        .with_viewport_solo(solo_layers)
        .map_err(|e| format!("preview solo layers: {e:?}"))?;
    match review {
        Some((review, scale)) => composition
            .with_viewport_review(review, scale)
            .map_err(|e| format!("preview review view: {e:?}")),
        None => Ok(composition),
    }
}

impl NativeObjectHost {
    pub(crate) fn with_prepared_object_preview_for_view<T>(
        &mut self,
        expected: &ObjectFrameSelector<'_>,
        output: OutputSpec,
        view: ObjectPreviewView,
        pending_proof_fallback: bool,
        operation: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        self.with_prepared_object_preview_for_navigation(
            expected,
            output,
            view,
            ObjectPreviewNavigation::default(),
            None,
            pending_proof_fallback,
            None,
            operation,
        )
    }
    pub(crate) fn with_prepared_object_preview_for_navigation<T>(
        &mut self,
        expected: &ObjectFrameSelector<'_>,
        output: OutputSpec,
        view: ObjectPreviewView,
        navigation: ObjectPreviewNavigation,
        ghosts: Option<native_engine::object_render_scene::GhostUnderlayRequest>,
        pending_proof_fallback: bool,
        ahead: Option<ObjectPreviewAhead>,
        operation: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.preview.prepared.is_some() {
            return Err("native object preview preparation is already borrowed".into());
        }
        let prepared = self.prepare_object_preview_navigation(
            expected,
            output,
            view,
            navigation,
            ghosts,
            pending_proof_fallback,
            ahead,
        )?;
        self.preview.prepared = Some(prepared);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| operation(self)));
        self.preview.prepared = None;
        match result {
            Ok(result) => result,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }
}

/// The parts of the preview owner a held frame may use but not keep.
struct CommittedPreview {
    history: NativeObjectHistory,
    motion_control: ObjectMotionFrameControl,
    presented_vectors: Option<ObjectCompositionWitness>,
    presented_mesh_view: Option<native_engine::desktop_viewport::PresentationReceipt>,
}

impl NativeObjectHost {
    /// What the current revision becomes under `operation` while a drag holds it, with the picture of its frame evaluated. Made
    /// on the worker thread, or by the presenting turn when the worker's is not over the revision that turn finds. It keeps only
    /// the timeouts it met. A refusal is an evaluation too: the presenting turn reports it and does not ask again.
    fn evaluate_held_object_edit(
        &mut self,
        expected: &ObjectFrameSelector<'_>,
        held: &HeldEdit,
    ) -> Result<ObjectPreviewAhead, String> {
        let over = self
            .history
            .acquire_snapshot(self.history.content_revision())
            .ok_or("native object preview snapshot is unavailable")?;
        if over.content_revision() != expected.content_revision
            || over.snapshot_id() != expected.document_snapshot_id
        {
            return Err("held edit revision is stale".into());
        }
        let evaluated = held.over(&self.history).and_then(|mut history| {
            let frame = self.preview.motion_control.evaluate_held(
                &over,
                &mut history,
                expected.context_id,
                expected.scope_kind.clone(),
                expected.frame,
            )?;
            Ok((frame, history))
        });
        let (frame, history) = match evaluated {
            Ok(evaluated) => evaluated,
            Err(refused) => {
                return Ok(ObjectPreviewAhead {
                    frame: ObjectMotionFrameControl::default(),
                    admission: None,
                    held: Some(HeldObjectEdit { over, history: Err(refused) }),
                    over: None,
                })
            }
        };
        let snapshot = history
            .acquire_snapshot(history.content_revision())
            .ok_or("held edit snapshot is unavailable")?;
        let admission = frame.ahead_packet().and_then(|packet| {
            ObjectBrushAdmission::prepare(packet, &held_selector(&snapshot, expected)).ok()
        });
        Ok(ObjectPreviewAhead {
            frame,
            admission,
            held: Some(HeldObjectEdit { over, history: Ok(history) }),
            over: None,
        })
    }

    /// Present an edit a drag holds. The owner stands on the transient document for this one synchronous `present` only, inside
    /// the caller's native and revision locks: no other client, export, save or history read can meet it. The committed document,
    /// its Motion effects and its hit-test geometry are back before this returns, on success, refusal and unwind alike.
    pub(crate) fn with_held_object_edit<T>(
        &mut self,
        expected: &ObjectFrameSelector<'_>,
        held: &HeldEdit,
        ahead: Option<ObjectPreviewAhead>,
        present: impl FnOnce(
            &mut Self,
            &ObjectFrameSelector<'_>,
            Option<ObjectPreviewAhead>,
        ) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.preview.prepared.is_some() {
            return Err("native object preview preparation is already borrowed".into());
        }
        let current = self
            .history
            .acquire_snapshot(self.history.content_revision())
            .ok_or("native object preview snapshot is unavailable")?;
        let stands = |ahead: &ObjectPreviewAhead| {
            ahead.held.as_ref().is_some_and(|held| {
                held.over.snapshot_id() == current.snapshot_id()
                    && std::ptr::eq(held.over.document(), current.document())
                    && current.snapshot_id() == expected.document_snapshot_id
            })
        };
        let mut ahead = match ahead.filter(stands) {
            Some(ahead) => ahead,
            None => self.evaluate_held_object_edit(expected, held)?,
        };
        let HeldObjectEdit { over, history } = ahead.held.take().ok_or("held edit is missing")?;
        let history = history?;
        ahead.over = Some(over);
        let snapshot = history
            .acquire_snapshot(history.content_revision())
            .ok_or("held edit snapshot is unavailable")?;
        let selector = held_selector(&snapshot, expected);
        let committed = CommittedPreview {
            history: std::mem::replace(&mut self.history, history),
            motion_control: std::mem::take(&mut self.preview.motion_control),
            presented_vectors: self.preview.presented_vectors.take(),
            presented_mesh_view: self.preview.presented_mesh_view.take(),
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            present(self, &selector, Some(ahead))
        }));
        self.history = committed.history;
        self.preview.motion_control = committed.motion_control;
        self.preview.presented_vectors = committed.presented_vectors;
        self.preview.presented_mesh_view = committed.presented_mesh_view;
        // A surface that was not ready leaves no work behind: the next move, or the release, presents again.
        let settled = if self.preview.blocked.is_none() {
            self.preview.cancel_pending()
        } else {
            Ok(())
        };
        match result {
            Ok(result) => settled.and(result),
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }
}

/// `expected` on the transient document of a held edit.
fn held_selector<'a>(
    held: &'a ObjectSnapshot,
    expected: &ObjectFrameSelector<'a>,
) -> ObjectFrameSelector<'a> {
    ObjectFrameSelector {
        content_revision: held.content_revision(),
        document_snapshot_id: held.snapshot_id(),
        ..expected.clone()
    }
}
