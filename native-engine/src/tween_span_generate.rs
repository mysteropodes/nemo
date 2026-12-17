//! Plan one span; emit geometry and authored stacking before a single owner publication.
use crate::object_document::{
    tween::{TweenOptions, TweenSpan},
    ObjectDocument, ObjectRecord, Presence,
};
use crate::object_snapshot::tween_read::tween_easing;
use crate::request_receipts::DispatchErrorCode;
use crate::tween_kernels::*;
struct PreparedPair {
    spec: PairSpec,
    geometry: PreparedInterpolation,
    id: String,
    controls: ([f64; 2], [f64; 2]),
    texture: Option<PairTexture>,
    widths: Option<(Vec<f64>, Vec<f64>)>,
    backdrop: PairBackdrop,
    bitmap: Option<PairBitmap>,
    emitted_dabs: usize,
}
/// The pairing of one span, as the generator makes it: the tweenable records of both keys (no dab, backdrop or revision ghost;
/// a span's manual strokes restrict the A side only) and the matcher's pair plan over them.
pub(super) struct SpanMatch {
    pub(super) original_a: Vec<ObjectRecord>,
    pub(super) original_b: Vec<ObjectRecord>,
    pub(super) a: Vec<ObjectRecord>,
    pub(super) b: Vec<ObjectRecord>,
    pub(super) specs: Vec<PairSpec>,
    pub(super) un_a: Vec<usize>,
    pub(super) un_b: Vec<usize>,
}
pub(super) fn span_match(
    doc: &ObjectDocument,
    layer: &str,
    from: u32,
    to: u32,
    settings: Option<&TweenSpan>,
) -> R<SpanMatch> {
    let original_a = frame_records(doc, layer, from);
    let original_b = frame_records(doc, layer, to);
    let tweenable = |records: &[ObjectRecord]| -> Vec<ObjectRecord> {
        records
            .iter()
            .filter(|r| !is_dab(r) && !is_backdrop(r) && !r.is_revision_ghost())
            .cloned()
            .collect()
    };
    let mut a = tweenable(&original_a);
    let b = tweenable(&original_b);
    let manual = settings.and_then(|s| s.manual_strokes.value());
    a.retain(|r| manual.is_none_or(|ids| ids.contains(&r.target.stroke_id)));
    limits::require(a.len().max(b.len()), limits::STROKES_PER_FRAME)?;
    let (specs, un_a, un_b) = pair_plan(&a, &b, settings.map_or(&[], |s| s.overrides.as_slice()))?;
    Ok(SpanMatch {
        original_a,
        original_b,
        a,
        b,
        specs,
        un_a,
        un_b,
    })
}
/// Baseline renderArcs anchor: the centre of the bounds of a key stroke's own segments as an open path (buildTP).
pub(super) fn arc_anchor(record: &ObjectRecord) -> Option<[f64; 2]> {
    let segments = stroke(record).segments;
    let first = segments.first()?;
    if segments.len() == 1 {
        return first
            .point
            .iter()
            .all(|v| v.is_finite())
            .then_some(first.point);
    }
    let mut path = kurbo::BezPath::new();
    path.move_to((first.point[0], first.point[1]));
    for pair in segments.windows(2) {
        let (p, q) = (&pair[0], &pair[1]);
        path.curve_to(
            (p.point[0] + p.handle_out[0], p.point[1] + p.handle_out[1]),
            (q.point[0] + q.handle_in[0], q.point[1] + q.handle_in[1]),
            (q.point[0], q.point[1]),
        );
    }
    let bounds = kurbo::Shape::bounding_box(&path);
    let center = [(bounds.x0 + bounds.x1) / 2., (bounds.y0 + bounds.y1) / 2.];
    center.iter().all(|v| v.is_finite()).then_some(center)
}
pub(super) fn generate_span(
    doc: &mut ObjectDocument,
    layer: &str,
    from: u32,
    to: u32,
    options: &TweenOptions,
    settings: Option<&TweenSpan>,
    custom: Option<&crate::object_document::ProjectPresetCatalog>,
    bakes: &mut Vec<BitmapTweenBake>,
) -> R<()> {
    let manual = settings.and_then(|s| s.manual_strokes.value());
    let held = held_entries(doc, layer, from, manual);
    let SpanMatch {
        original_a,
        original_b,
        mut a,
        mut b,
        specs,
        un_a,
        un_b,
    } = span_match(doc, layer, from, to, settings)?;
    if a.is_empty() && b.is_empty() && specs.is_empty() {
        return Ok(());
    }
    let pending: Vec<_> = specs
        .iter()
        .map(|p| p.a_data.target.stroke_id.clone())
        .collect();
    for (i, &idx) in un_a.iter().enumerate() {
        if pending.contains(&a[idx].target.stroke_id) {
            a[idx].target.stroke_id = format!("twc_{from}_a{i}");
        }
    }
    for (i, &idx) in un_b.iter().enumerate() {
        if pending.contains(&b[idx].target.stroke_id) {
            b[idx].target.stroke_id = format!("twc_{to}_b{i}");
        }
    }
    let persist_a: Vec<_> = specs
        .iter()
        .map(|p| p.a_data.clone())
        .chain(held.iter().filter_map(|r| match r {
            Held::Object(r) => Some(r.clone()),
            _ => None,
        }))
        .collect();
    let persist_b: Vec<_> = specs.iter().map(|p| p.b_data.clone()).collect();
    let plans_a: Vec<_> = un_a
        .iter()
        .map(|&i| vanish_plan(&a[i], &persist_a))
        .collect::<R<_>>()?;
    let plans_b: Vec<_> = un_b
        .iter()
        .map(|&i| vanish_plan(&b[i], &persist_b))
        .collect::<R<_>>()?;
    let centroid = |s: &[SegOut]| {
        let p = s.iter().fold([0., 0.], |mut p, s| {
            p[0] += s.point[0];
            p[1] += s.point[1];
            p
        });
        [p[0] / s.len() as f64, p[1] / s.len() as f64]
    };
    // Resample every pair first: an open stroke that moves rigidly tells the
    // symmetric closed shapes it carries (a hand on its arm) which way they turned.
    let mut sampled = vec![];
    let mut turns: Vec<([Vec<[f64; 2]>; 2], f64)> = vec![];
    for spec in &specs {
        let sa = stroke(&spec.a_data);
        let sb = stroke(&spec.b_data);
        let n = (poly_length(&sa).max(poly_length(&sb)) / 8.)
            .round()
            .min(150.)
            .max(options.resample_points as f64) as usize;
        let vb = sa.is_vector_brush && sb.is_vector_brush;
        let (ra, mut rb) = resample_pair(&sa, &sb, n, vb);
        let closed = !vb && sa.closed && sb.closed;
        // A closed shape with a lobe has one possible turn; it settles here.
        let (mut settled, mut source) = (!closed, None);
        if closed {
            let aligned = align_pair_with(&ra, &rb, true);
            if let Some((best, turn)) = closed_turn(&ra, &aligned) {
                (rb, settled, source) = (best, true, Some(turn));
            }
        } else {
            rb = align_pair_with(&ra, &rb, true);
            source = rigid_turn(&ra, &rb);
        }
        if let Some(turn) = source {
            let points = |r: &ResampledOut| r.segments.iter().map(|s| s.point).collect();
            turns.push(([points(&ra), points(&rb)], turn));
        }
        sampled.push((sa, sb, vb, ra, rb, closed && !settled, closed && settled));
    }
    let mut pairs = vec![];
    for (spec, (sa, sb, vb, ra, rb, closed, lobed)) in specs.into_iter().zip(sampled) {
        // A closed shape whose edge lies within its own width of a rigid limb, in both
        // keys, is carried by it: it takes the limb's turn.
        let carried = closed.then(|| {
            let gap = |shape: &[SegOut], limb: &[[f64; 2]]| {
                let c = centroid(shape);
                let far = |p: &[f64; 2]| (p[0] - c[0]).hypot(p[1] - c[1]);
                let reach = 3. * shape.iter().map(|s| far(&s.point)).fold(0., f64::max);
                let gap = limb.iter().map(far).fold(f64::MAX, f64::min);
                (gap <= reach).then_some(gap)
            };
            turns
                .iter()
                .filter_map(|(limb, turn)| {
                    let (near, then) = (gap(&ra.segments, &limb[0])?, gap(&rb.segments, &limb[1])?);
                    Some((near + then, *turn))
                })
                .min_by(|x, y| x.0.total_cmp(&y.0))
                .map(|x| x.1)
        });
        let rb = match carried {
            None => rb,
            Some(hint) => align_pair_toward(&ra, &rb, Some(hint.unwrap_or(0.))),
        };
        // A carried shape pivots where its limb does, further out than its own size.
        let reach = if carried.flatten().is_some() { 8. } else { 3.5 };
        let handles = doc
            .tween_motion_arc_handles(
                layer,
                from.into(),
                to.into(),
                spec.mi,
                centroid(&ra.segments),
                centroid(&rb.segments),
            )
            .map_err(|_| DispatchErrorCode::InvalidRequest)?;
        let geometry = PreparedInterpolation::new(
            ra.segments,
            rb.segments,
            !vb && sa.closed,
            !vb && sb.closed,
            (!vb).then_some((sa.segments.len(), sb.segments.len())),
        )
        .ok_or(DispatchErrorCode::InvalidRequest)?
        .with_known_turn_if(lobed)
        .with_pivot_arc_within(reach);
        let id = if spec.a_piece {
            spec.b_data.target.stroke_id.clone()
        } else {
            spec.a_data.target.stroke_id.clone()
        };
        if !spec.a_piece {
            a[spec.a].target.stroke_id = id.clone();
        }
        if !spec.b_piece {
            b[spec.b].target.stroke_id = id.clone();
        }
        let texture = PairTexture::new(&spec.a_data, &spec.b_data, from, spec.mi, custom);
        pairs.push(PreparedPair {
            emitted_dabs: 0,
            bitmap: PairBitmap::new(&spec.a_data, &spec.b_data, from, spec.mi),
            backdrop: PairBackdrop::new(&spec.a_data, &spec.b_data, &original_a, &original_b),
            texture,
            widths: ra.widths.zip(rb.widths),
            spec,
            geometry,
            id,
            controls: (handles.out, handles.incoming),
        });
    }
    // Dab records keep their endpoint identity and authored order outside matching.
    for (frame, original, matched) in [(from, &original_a, &a), (to, &original_b, &b)] {
        let mut stamped = original.clone();
        let candidates: Vec<_> = original
            .iter()
            .filter(|r| {
                !is_dab(r)
                    && !is_backdrop(r)
                    && !r.is_revision_ghost()
                    && (frame == to || manual.is_none_or(|ids| ids.contains(&r.target.stroke_id)))
            })
            .collect();
        for r in &mut stamped {
            if let Some(i) = candidates
                .iter()
                .position(|old| old.target.stroke_id == r.target.stroke_id)
            {
                r.target.stroke_id = matched[i].target.stroke_id.clone();
            }
        }
        stamp_frame(doc, layer, frame, original, &stamped)?;
    }
    let index = doc
        .layers
        .iter()
        .position(|l| l.layer_uid == layer)
        .ok_or(DispatchErrorCode::NotFound)?;
    let timing = doc.layers[index]
        .timing
        .value()
        .ok_or(DispatchErrorCode::Unavailable)?
        .clone();
    let mut frames = vec![];
    let easing = settings
        .and_then(|s| s.easing.value())
        .filter(|p| !p.is_empty())
        .unwrap_or(&options.easing);
    let mut faded_counts_a = vec![0usize; a.len()];
    let mut faded_counts_b = vec![0usize; b.len()];
    for frame in from + 1..to {
        if options.skip_manual && timing.exposure(frame).2 {
            continue;
        }
        if options.step > 1 && (frame - from) % options.step != 0 {
            replace_frame(doc, layer, frame, vec![])?;
            continue;
        }
        let t = (frame - from) as f64 / (to - from) as f64;
        let et = tween_easing(easing, t);
        let mut out: Vec<(f64, ObjectRecord)> = vec![];
        let mut bitmap_items = vec![];
        for p in &mut pairs {
            let segs = p
                .geometry
                .evaluate(et, Some(p.controls))
                .ok_or(DispatchErrorCode::InvalidRequest)?;
            let mut record =
                interpolate_record(&p.spec.a_data, &p.spec.b_data, &segs, et, &p.id, frame)?;
            if let Some((a, b)) = &p.widths {
                interpolate_pressure(&mut record, &segs, a, b, et)?;
            }
            let ar = p.spec.a as f64 / a.len().saturating_sub(1).max(1) as f64;
            let br = p.spec.b as f64 / b.len().saturating_sub(1).max(1) as f64;
            let rank = ar + (br - ar) * et;
            if let Some(backdrop) = p.backdrop.emit(&record, et)? {
                out.push((rank - 1e-4, backdrop));
            }
            if let Some(texture) = &p.texture {
                let dabs = texture.emit(&mut record, et)?;
                p.emitted_dabs += dabs.len();
                limits::require(p.emitted_dabs, limits::DABS_PER_PAIR)?;
                out.extend(dabs.into_iter().map(|r| (rank + 1e-4, r)));
            }
            if let Some(bitmap) = &p.bitmap {
                if let Some((raster, bake)) = bitmap.emit(&mut record, et)? {
                    bitmap_items.push((rank + 1e-4, Held::Raster(raster)));
                    limits::require(bakes.len() + 1, limits::BAKES_PER_COMMAND)?;
                    bakes.push(bake);
                }
            }
            out.push((rank, record));
        }
        for (indices, plans, source, keep) in
            [(&un_a, &plans_a, &a, 1. - et), (&un_b, &plans_b, &b, et)]
        {
            for (&i, plan) in indices.iter().zip(plans) {
                let original = if std::ptr::eq(source, &a) {
                    &original_a
                } else {
                    &original_b
                };
                if matches!(plan, VanishPlan::Fade) {
                    let rank = i as f64 / source.len().saturating_sub(1).max(1) as f64;
                    let dabs = faded_dabs(original, &source[i], keep, frame)?;
                    let counts = if std::ptr::eq(source, &a) {
                        &mut faded_counts_a
                    } else {
                        &mut faded_counts_b
                    };
                    counts[i] += dabs.len();
                    limits::require(counts[i], limits::DABS_PER_PAIR)?;
                    out.extend(dabs.into_iter().map(|r| (rank + 1e-4, r)));
                }
                if let Some(record) = vanish(&source[i], plan, keep, frame)? {
                    let mul = if matches!(plan, VanishPlan::Fade) {
                        keep
                    } else {
                        1.
                    };
                    if let Some(backdrop) = vanish_backdrop(&source[i], &record, original, mul)? {
                        out.push((
                            i as f64 / source.len().saturating_sub(1).max(1) as f64 - 1e-4,
                            backdrop,
                        ));
                    }
                    out.push((
                        i as f64 / source.len().saturating_sub(1).max(1) as f64,
                        record,
                    ));
                }
            }
        }
        let mut out: Vec<(f64, Held)> = out
            .into_iter()
            .map(|(rank, r)| (rank, Held::Object(r)))
            .collect();
        out.extend(bitmap_items);
        for (i, r) in held.iter().enumerate() {
            out.push((
                i as f64 / held.len().saturating_sub(1).max(1) as f64,
                r.at(frame),
            ));
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        replace_mixed(doc, layer, frame, out.into_iter().map(|(_, r)| r).collect())?;
        frames.push(frame);
    }
    doc.layers[index].timing = Presence::Present(
        timing
            .tween_samples(from, to, &frames, options.skip_manual, doc.total_frames)
            .map_err(|_| DispatchErrorCode::InvalidRequest)?,
    );
    Ok(())
}
