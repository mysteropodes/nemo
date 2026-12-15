//! Native Lottie writer over pinned paint plans (#2357 G43, increment 1).
//!
//! Mirrors the baseline frame-baked Bodymovin converter (`lottieBuild`, `lottiePathLayer`,
//! `lottieShapeValue`, `lottieHexToRGBA` and `lottieBmCode` in `src/js/export.js` @1065e9d8): a
//! background solid, then, layer by layer from the back, one shape layer per stroke slot and
//! contiguous frame run whose path is keyed on every frame of the run; the array is first-on-top.
//! Paint and width come from the run's first stroke, as the baseline reads `first`.
//!
//! Each plan is one frame of the range, all pinned to one snapshot. A path is the geometry the
//! compositor draws (`ObjectPaintCommand::path`), so motion and poses are the evaluated ones; an
//! open path's first handle-in and last handle-out do not reach the drawn path and are emitted as
//! zero, which no player draws. A stored camera bakes into every anchor and handle of the frame,
//! as `lottieCamMatrix` does (the camera matrix of the frame, its linear part for handles). Dropped
//! as the baseline drops them: rasters (bitmap-brush ink included), video frames, masks (never paint
//! commands) and zero-opacity strokes. As
//! `getEffectiveStrokesRendered` returns them, a placed component is its inner strokes on the host
//! layer under camera then symMatrix, and a duplicator its copies (factored opacity, hue-turned
//! paints). A text block is the baseline's vector text: each painted contour a closed fill-only shape
//! in the block colour (`buildGlyphPaths`), and a v1 closed solid fill the dict of a fill-only path. A
//! layer's own opacity is not written: the baseline writes every layer at full opacity (`ks.o` 100)
//! and each shape at its stroke's own opacity. A seeded brush-texture anchor's dabs are written as
//! the dabs the baseline stores for it: each a fill-only shape at the dab opacity, its colour through
//! the hex Paper stores (`toCSS(true)`) and its outline through the three-decimal rounding `serP`
//! stores (`_r3`), right after the anchor's own slot.
//!
//! Like `lottieBuild`, the writer never refuses a frame over its content (#2357 parity): a drawn path with several
//! subpaths writes one `sh` per subpath, a dab no closed contour admits writes its drawn segments, a combined group's
//! island styled with a stroke or gradient writes the dict `applyCombinesToStrokes` makes, text on a transparent layer
//! writes at its glyph opacity, and a record the baseline could not store (another family) is skipped.
use crate::object_render_scene::object_scene_producer_text::fill_rgba;
use crate::object_render_scene::{viewport_checker::review_ghost::exported_entries, ObjectPaintPlan, PaintEntry};
use kurbo::BezPath;
use serde_json::{json, Number, Value};

/// The range and the document facts the baseline reads from `state`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LottieSpec {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) fps: Number,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) background: String,
    /// `state.exportIncludeShadowGuides` (off by default): without it, `lottieBuild` filters out every
    /// Shadow Brush construction stroke (`sd.channelTag === 'shadow'`).
    pub(crate) include_shadow_guides: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LottieExportError {
    /// `start > end`, or the plans are not exactly one per frame of the range.
    InvalidRange,
    /// The plan at this position is not pinned to its frame of the range.
    WrongFrame { index: usize },
    /// The plans are not pinned to one snapshot.
    MixedSnapshot,
    /// The stored camera of a frame could not be read.
    CameraUnavailable { frame: u32 },
    Unsupported {
        source_object_index: usize,
        reason: &'static str,
    },
    /// A coordinate or paint value is not a finite number.
    NonFinite,
}

/// The vector record family the exporter admits (the export layer reads record fields, not document types).
const VECTOR_FAMILY: &str = "editable-vector-path";
const LEGACY_FAMILY: &str = "closed-solid-fill-cubic-path";

/// One stroke shown on one frame: its keyed path value and its paint, as `lottiePathLayer` reads them.
pub(crate) struct Shown {
    /// One path value per subpath of the drawn path (one for every stroke the baseline stores).
    shape: Vec<Value>,
    /// `st` colour, width, line cap and line join, present exactly for `hasRealStroke`.
    stroke: Option<(Value, f64, u32, u32)>,
    /// `fl` colour, present exactly when the stroke has a fill.
    fill: Option<Value>,
    opacity: f64,
    /// #2372: the piece groups of a stroke gradient along the path, present exactly when `lottiePathLayer` takes that branch.
    along: Option<Vec<Value>>,
}

#[path = "native_vector_export_lottie_shapes.rs"]
pub(crate) mod shapes;
#[path = "native_vector_export_lottie_along.rs"]
pub(crate) mod along;
use shapes::{blend_code, combine_result, dab_shape, float, identity_ks, number, path_items, rgb, shape_value};


/// `lottiePathLayer` for one slot run: the path keyed per frame, then stroke, fill and the identity transform.
fn path_layer(
    name: String,
    run: &[&Shown],
    start: u32,
    bm: u32,
) -> Result<Value, LottieExportError> {
    let first = run[0];
    // `first.strokeGradientAlongPath && first.hasRealStroke`: the static piece layer of the run's first frame.
    if let Some(groups) = &first.along {
        return Ok(along::layer(name, groups, start, run.len() as u32, bm));
    }
    let opacity = number(first.opacity * 100.0)?;
    let shapes = run.iter().map(|shown| &shown.shape).collect::<Vec<_>>();
    let mut items = path_items(&shapes, start);
    if let Some((colour, width, cap, join)) = &first.stroke {
        // `first.strokeWidth || 2`.
        let width = if *width == 0.0 {
            json!(2)
        } else {
            number(*width)?
        };
        items.push(json!({"ty":"st","c":{"a":0,"k":colour},"o":{"a":0,"k":opacity},"w":{"a":0,"k":width},"lc":cap,"lj":join}));
    }
    if let Some(colour) = &first.fill {
        items.push(json!({"ty":"fl","c":{"a":0,"k":colour},"o":{"a":0,"k":opacity}}));
    }
    items.push(json!({"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"k":100}}));
    Ok(
        json!({"ddd":0,"ty":4,"nm":name,"sr":1,"ks":identity_ks(),"ao":0,"shapes":[{"ty":"gr","it":items}],
        "ip":start,"op":start + run.len() as u32,"st":0,"bm":bm}),
    )
}

/// One drawn stroke dict as `lottieBuild` shows it, or `None` when its filter drops it. A macro, not a
/// function: the record type belongs to the evaluation layer, which this export layer may read but not name.
macro_rules! shown_of {
    ($record:expr, $path:expr, $index:expr, $camera:expr, $shadows:expr) => {{
        let (record, path, index, camera): (_, &BezPath, usize, _) = ($record, $path, $index, $camera);
        let shown: Result<Option<Shown>, LottieExportError> = 'shown: {
                // A v1 closed solid fill is the dict of a fill-only path: its fill, no stroke, opacity one.
                // One the codec would not admit (no solid fill) has no paint to write and is skipped, as is
                // any other record family: the baseline stores no such dict, and the export writes what it
                // can represent.
                if record.family == LEGACY_FAMILY {
                    let Some(p) = record.solid_fill() else { break 'shown Ok(None) };
                    break 'shown Ok(Some(Shown {
                        shape: shape_value(path, camera)?,
                        stroke: None,
                        fill: Some(rgb(&p.r, &p.g, &p.b)?),
                        opacity: 1.0,
                        along: None,
                    }));
                }
                if record.family != VECTOR_FAMILY {
                    break 'shown Ok(None);
                }
                // `state.exportIncludeShadowGuides || sd.channelTag !== 'shadow'`.
                let shadow = record
                    .vector_ext
                    .value()
                    .and_then(|e| e.shadow.value())
                    .is_some_and(|s| s.channel_tag == "shadow");
                if shadow && !$shadows {
                    break 'shown Ok(None);
                }
                let body = record.vector().ok_or(LottieExportError::Unsupported {
                    source_object_index: index,
                    reason: "vector body missing",
                })?;
                // `sd.opacity !== 0`: a fully transparent stroke is not exported.
                let opacity = float(&body.opacity)?;
                if opacity == 0.0 {
                    break 'shown Ok(None);
                }
                let stroke = if body.has_real_stroke {
                    // A missing stroke colour is `lottieHexToRGBA(undefined)`: white.
                    let colour = match body.stroke.value().and_then(|paint| paint.as_ref()) {
                        Some(paint) => rgb(&paint.r, &paint.g, &paint.b)?,
                        None => json!([1, 1, 1, 1]),
                    };
                    let cap = match body.stroke_cap.as_str() {
                        "round" => 2,
                        "square" => 3,
                        _ => 1,
                    };
                    let join = match body.stroke_join.as_str() {
                        "round" => 2,
                        "bevel" => 3,
                        _ => 1,
                    };
                    Some((colour, float(&body.stroke_width)?, cap, join))
                } else {
                    None
                };
                let fill = match record.solid_fill() {
                    Some(paint) => Some(rgb(&paint.r, &paint.g, &paint.b)?),
                    None => None,
                };
                // #2372: the gradient's pieces come from the drawn path itself (no camera), as the baseline's did.
                let ends = record
                    .vector_ext
                    .value()
                    .and_then(|e| e.stroke_gradient_along_path.value())
                    .and_then(|a| a.lottie_rgb());
                let along = match (&stroke, ends) {
                    (Some((_, width, cap, _)), Some(ends)) => along::groups(path, ends, *width, *cap, opacity)?,
                    _ => None,
                };
                Ok(Some(Shown {
                    shape: shape_value(path, camera)?,
                    stroke,
                    fill,
                    opacity,
                    along,
                }))
        };
        shown
    }};
}

/// A layer's own opacity is never written: `lottieBuild` gives every layer `ks.o` 100 and each shape the
/// stroke dict's own opacity, which no layer factor reaches.
fn push(out: &mut [Vec<Shown>], layer: usize, shown: Shown) -> Result<(), LottieExportError> {
    out.get_mut(layer)
        .ok_or(LottieExportError::InvalidRange)?
        .push(shown);
    Ok(())
}

/// The layer factor a text block's scene opacity carries (the join's `item_opacity`): its layer's opacity, or
/// one for a 3D layer's own block, which ignores its 2D Motion opacity. `None` when it cannot be read.
pub(crate) fn text_layer_factor(
    plan: &ObjectPaintPlan,
    text: &crate::object_render_scene::text_scene::TextSource,
) -> Option<f64> {
    let layer = plan.packet().source_layers().get(text.layer_index)?;
    if !text.placed && layer.three_d.value() == Some(&true) {
        return Some(1.0);
    }
    plan.packet().layer_opacity(text.layer_index).ok()
}

/// Every layer's shown strokes on one frame, in paint order.
fn shown_by_layer(
    plan: &ObjectPaintPlan,
    layers: usize,
    shadows: bool,
) -> Result<Vec<Vec<Shown>>, LottieExportError> {
    let frame = plan.packet().frame();
    let camera = plan
        .packet()
        .stored_camera_matrix()
        .map_err(|_| LottieExportError::CameraUnavailable { frame })?;
    let mut out: Vec<Vec<Shown>> = (0..layers).map(|_| Vec::new()).collect();
    for entry in exported_entries(plan) {
        let command = match entry {
            PaintEntry::Contour(command) => command,
            // `lottieBuild` drops rasters (and with them bitmap-brush companions).
            PaintEntry::Raster(_) => continue,
            // Native text is the baseline's vector text: `buildGlyphPaths` makes each painted contour a
            // closed path filled with the block colour, no stroke, at its own opacity, in painted order.
            PaintEntry::Text(text) => {
                let [r, g, b, _] = fill_rgba(text.item.color(), 1.0).map_err(|_| {
                    LottieExportError::Unsupported {
                        source_object_index: text.source_index,
                        reason: "text colour has no Lottie representation",
                    }
                })?;
                let channel = |c: u8| number(f64::from(c) / 255.0);
                let host = text_layer_factor(plan, text);
                for (contour, _) in text.item.painted() {
                    // `sd.opacity !== 0`; a placed or animated glyph carries its own factor.
                    let opacity =
                        shapes::glyph_opacity(contour.opacity, contour.stage_opacity, host);
                    if opacity == 0.0 {
                        continue;
                    }
                    let shown = Shown {
                        shape: shape_value(contour.contour.path(), camera)?,
                        stroke: None,
                        fill: Some(Value::Array(vec![channel(r)?, channel(g)?, channel(b)?, json!(1)])),
                        opacity,
                        along: None,
                    };
                    push(&mut out, text.layer_index, shown)?;
                }
                continue;
            }
            // `getEffectiveStrokesRendered`: a placed component's `symbolId`-branch dicts on its host, and
            // `applyLayerDuplicator`'s copies on theirs, drawn like any stroke.
            PaintEntry::Component(component) => {
                let host = component.host_layer_index;
                if let Some(shown) = shown_of!(&component.record, &component.path, host, camera, shadows)? {
                    push(&mut out, host, shown)?;
                }
                continue;
            }
            PaintEntry::Duplicator(copy) => {
                let host = copy.layer_index;
                if let Some(shown) = shown_of!(&copy.record, &copy.path, copy.source_index, camera, shadows)? {
                    push(&mut out, host, shown)?;
                }
                continue;
            }
            PaintEntry::Dab(dab) => {
                // `sd.opacity !== 0`, as for any stroke.
                if dab.opacity == 0.0 {
                    continue;
                }
                let hex = |c: f64| number((c.clamp(0.0, 1.0) * 255.0).round() / 255.0);
                let shown = match (dab.svg_rgba, &dab.combine) {
                    // A combined island styled with a stroke or a gradient is the dict `applyCombinesToStrokes` writes
                    // from its style source's dict (the stored fill colour, a gradient's included).
                    (None, Some(_)) => {
                        let record = plan.packet().source_objects().get(dab.source_index);
                        let Some(record) = record else { continue };
                        let source = shown_of!(record, &dab.path, dab.source_index, camera, true)?;
                        let Some(source) = source else { continue };
                        combine_result(source, shape_value(&dab.path, camera)?, dab.opacity)
                    }
                    // A brush-texture dab always carries the finite solid colour it was stamped with.
                    (None, None) => return Err(LottieExportError::NonFinite),
                    (Some([r, g, b, _]), _) => Shown {
                        shape: dab_shape(dab.svg_contour.as_ref(), &dab.path, dab.closed, camera)?,
                        stroke: None,
                        fill: Some(Value::Array(vec![hex(r)?, hex(g)?, hex(b)?, json!(1)])),
                        opacity: dab.opacity,
                        along: None,
                    },
                };
                out.get_mut(dab.layer_index)
                    .ok_or(LottieExportError::InvalidRange)?
                    .push(shown);
                continue;
            }
            // A video frame is never a stroke dict (the baseline draws it beside the strokes), so
            // `lottieBuild` writes nothing for it.
            PaintEntry::Video(_) => continue,
            #[cfg(all(feature = "application", feature = "project_media_codec"))]
            // A bitmap brush's ink is its raster companions, which `lottieBuild` filters (`!sd.isRaster`);
            // its vector anchor is written as its own contour.
            PaintEntry::Brush(_) => continue,
        };
        let source = command.source();
        let layer = source.source_layer_index();
        if let Some(shown) = shown_of!(source.record(), command.path(), source.source_object_index(), camera, shadows)? {
            push(&mut out, layer, shown)?;
        }
    }
    Ok(out)
}

/// The whole range as one Lottie document (`lottieBuild(start, end)`).
pub(crate) fn build_lottie(
    plans: &[ObjectPaintPlan],
    spec: &LottieSpec,
) -> Result<Value, LottieExportError> {
    if spec.start > spec.end || plans.len() as u64 != u64::from(spec.end - spec.start) + 1 {
        return Err(LottieExportError::InvalidRange);
    }
    let pinned = plans[0].packet().snapshot().snapshot_id();
    for (index, plan) in plans.iter().enumerate() {
        if plan.packet().frame() != spec.start + index as u32 {
            return Err(LottieExportError::WrongFrame { index });
        }
        if plan.packet().snapshot().snapshot_id() != pinned {
            return Err(LottieExportError::MixedSnapshot);
        }
    }
    let mut frames = LottieFrames::new(spec.clone());
    for plan in plans {
        frames.push(plan)?;
    }
    frames.finish()
}

/// The range read one plan at a time. `push` keeps only what the document is written from (each
/// shown stroke's path value and paint, and the layers' names and blend codes), so the caller can
/// drop every plan, and the render scene it holds, as soon as it is pushed.
pub(crate) struct LottieFrames {
    spec: LottieSpec,
    pinned: Option<String>,
    /// Blend code and name of every source layer, read from the first plan.
    layers: Vec<(u32, String)>,
    frames: Vec<Vec<Vec<Shown>>>,
}

impl LottieFrames {
    pub(crate) fn new(spec: LottieSpec) -> Self {
        Self {
            spec,
            pinned: None,
            layers: Vec::new(),
            frames: Vec::new(),
        }
    }

    /// How many frames of the range have been pushed.
    pub(crate) fn read(&self) -> usize {
        self.frames.len()
    }

    pub(crate) fn spec(&self) -> &LottieSpec {
        &self.spec
    }

    /// The next frame of the range, in order, pinned to the first plan's snapshot.
    pub(crate) fn push(&mut self, plan: &ObjectPaintPlan) -> Result<(), LottieExportError> {
        let (spec, index) = (&self.spec, self.frames.len());
        if spec.start > spec.end || index as u64 > u64::from(spec.end - spec.start) {
            return Err(LottieExportError::InvalidRange);
        }
        if plan.packet().frame() != spec.start + index as u32 {
            return Err(LottieExportError::WrongFrame { index });
        }
        let snapshot = plan.packet().snapshot().snapshot_id();
        match &self.pinned {
            Some(pinned) if pinned.as_str() != snapshot => {
                return Err(LottieExportError::MixedSnapshot)
            }
            Some(_) => {}
            None => {
                self.pinned = Some(snapshot.to_owned());
                self.layers = plan
                    .packet()
                    .source_layers()
                    .iter()
                    .map(|layer| {
                        let mode = layer.blend_mode.value().and_then(|mode| mode.as_deref());
                        let name = layer.name.value().map_or("undefined", String::as_str);
                        (blend_code(mode), name.to_owned())
                    })
                    .collect();
            }
        }
        let shown = shown_by_layer(plan, self.layers.len(), self.spec.include_shadow_guides)?;
        self.frames.push(shown);
        Ok(())
    }

    /// The whole range as one Lottie document; every frame of the range must have been pushed.
    pub(crate) fn finish(self) -> Result<Value, LottieExportError> {
        let Self {
            spec,
            layers,
            frames,
            ..
        } = self;
        if spec.start > spec.end || frames.len() as u64 != u64::from(spec.end - spec.start) + 1 {
            return Err(LottieExportError::InvalidRange);
        }
        let mut ind = 1u32;
        let mut out = vec![
            json!({"ddd":0,"ty":1,"nm":"Background","sr":1,"sc":spec.background,"sw":spec.width,"sh":spec.height,
            "ks":identity_ks(),"ao":0,"ip":spec.start,"op":spec.end + 1,"st":0,"bm":0,"ind":ind}),
        ];
        ind += 1;
        for (li, (bm, name)) in layers.iter().enumerate().rev() {
            let bm = *bm;
            let slots = frames
                .iter()
                .map(|frame| frame[li].len())
                .max()
                .unwrap_or(0);
            for slot in 0..slots {
                // Contiguous frames where this slot exists, each one Lottie layer.
                let mut run: Vec<&Shown> = Vec::new();
                let mut run_start = spec.start;
                for (k, frame) in frames.iter().enumerate() {
                    match frame[li].get(slot) {
                        Some(shown) => {
                            if run.is_empty() {
                                run_start = spec.start + k as u32;
                            }
                            run.push(shown);
                        }
                        None if !run.is_empty() => {
                            let mut layer =
                                path_layer(format!("{name} / shape{slot}"), &run, run_start, bm)?;
                            layer["ind"] = json!(ind);
                            ind += 1;
                            out.push(layer);
                            run.clear();
                        }
                        None => {}
                    }
                }
                if !run.is_empty() {
                    let mut layer = path_layer(format!("{name} / shape{slot}"), &run, run_start, bm)?;
                    layer["ind"] = json!(ind);
                    ind += 1;
                    out.push(layer);
                }
            }
        }
        out.reverse();
        Ok(
            json!({"v":"5.9.0","fr":spec.fps,"ip":spec.start,"op":spec.end + 1,"w":spec.width,"h":spec.height,
            "nm":"Nemo Export","ddd":0,"assets":[],"layers":out}),
        )
    }
}

#[cfg(test)]
#[path = "../tests/native_vector_export_lottie.rs"]
mod tests;
