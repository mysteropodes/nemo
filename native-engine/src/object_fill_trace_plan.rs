//! Detached paint-bucket document transactions. Real tracing, recolour and same-colour
//! merge enter the existing immutable native revision/history owner as one candidate.
use crate::object_document::object_group_kernels::object_boolean_ops::plan::{
    check_scope, detach, finish, unchanged, BooleanPlan, PlanError,
};
use crate::object_document::object_group_kernels::object_boolean_ops::stack::{
    apply_stack, find_record, fresh_ids, hex8, stack_of, ResultStyle, Scope,
};
use crate::object_document::object_group_kernels::object_boolean_topology::{
    Bounds, FillFacts, MergeDecision,
};
use crate::object_document::object_group_kernels::object_fill_trace_ops::native::{
    self, NativeTrace,
};
use crate::object_document::object_group_kernels::object_fill_trace_ops::native_merge::{
    polygons, NativeProbe, NativeUnion,
};
use crate::object_document::object_group_kernels::object_fill_trace_ops::{
    find_fill_region, plan_fill_trace_commit, ChildFacts, CommitInput, FillTracePlan,
};
use crate::object_document::object_raster_asset_kernels::object_item_local_form::{mul, turn};
use crate::object_document::object_raster_asset_kernels::object_raster_asset_item::RasterItem;
use crate::object_document::{
    FillTrace, ObjectDocument, ObjectGeometry, ObjectPoint, ObjectRecord, ObjectSegment, Presence,
    SolidFill, VectorBody, VectorExt, VECTOR_FAMILY,
};
use serde_json::Number;

fn number(n: f64) -> Number {
    Number::from_f64(n).expect("admitted finite fill value")
}
fn point(p: [f64; 2]) -> ObjectPoint {
    ObjectPoint {
        x: number(p[0]),
        y: number(p[1]),
    }
}
fn body(opacity: f64) -> VectorBody {
    VectorBody {
        stroke: Presence::Present(None),
        has_real_stroke: false,
        stroke_width: Number::from(1),
        stroke_cap: "butt".to_string(),
        stroke_join: "miter".to_string(),
        miter_limit: Presence::Missing,
        dash_array: Presence::Missing,
        dash_offset: Presence::Missing,
        paint_order: Presence::Missing,
        opacity: number(opacity),
    }
}
pub(crate) fn fill_record(
    scope: &Scope,
    id: &str,
    hit: &crate::object_document::object_group_kernels::object_fill_trace_ops::TraceHit,
    click: [f64; 2],
    paint: &SolidFill,
    opacity: f64,
) -> ObjectRecord {
    ObjectRecord {
        schema_version: 1,
        family: VECTOR_FAMILY.to_string(),
        target: scope.target(id),
        geometry: ObjectGeometry {
            kind: "cubic-path".to_string(),
            closed: true,
            coordinate_space: "document-world".to_string(),
            handle_space: "relative".to_string(),
            segments: hit
                .ring
                .iter()
                .map(|s| ObjectSegment {
                    point: point(s.point),
                    handle_in: point(s.handle_in),
                    handle_out: point(s.handle_out),
                })
                .collect(),
        },
        fill: Presence::Present(Some(paint.clone())),
        effects: Presence::Missing,
        vector: Presence::Present(body(opacity)),
        vector_ext: Presence::Present(VectorExt {
            pressure: Presence::Missing,
            param_shape: Presence::Missing,
            box_angle: Presence::Missing,
            fill_gradient: Presence::Missing,
            bitmap_brush: Presence::Missing,
            brush_texture: Presence::Missing,
            shadow: Presence::Missing,
            is_fill_shape: Presence::Missing,
            linked_fill_id: Presence::Missing,
            is_linked_fill_companion: Presence::Missing,
            point_types: Presence::Missing,
            xform_anchor_key: Presence::Missing,
            xform_anchor_custom: Presence::Missing,
            stroke_gradient_along_path: Presence::Missing,
            review: Presence::Missing,
            is_mask: Presence::Missing,
            mask_mode: Presence::Missing,
            mask_feather: Presence::Missing,
            fill_trace: Presence::Present(
                FillTrace::stamp(click, hit.wall_ids.clone(), hit.gap_px).unwrap(),
            ),
        }),
    }
}

fn recolor(
    document: &ObjectDocument,
    index: usize,
    paint: &SolidFill,
    opacity: f64,
    remove: bool,
) -> BooleanPlan {
    let original = &document.objects[index];
    let same = original.solid_fill().is_some_and(|p| {
        [&p.r, &p.g, &p.b, &p.a]
            .iter()
            .zip([&paint.r, &paint.g, &paint.b, &paint.a])
            .all(|(a, b)| a.as_f64() == b.as_f64())
    }) && original
        .vector()
        .map_or(opacity == 1.0, |v| v.opacity.as_f64() == Some(opacity))
        && original.fill_gradient().is_none();
    if !remove && same {
        return unchanged(document);
    }
    let mut work = document.clone();
    let r = &mut work.objects[index];
    // Promote the legacy fill-only DTO when it needs the nullable fill/opacity
    // fields. Identity, geometry, group membership and effects stay unchanged.
    if r.family != VECTOR_FAMILY {
        r.family = VECTOR_FAMILY.to_string();
        r.vector = Presence::Present(body(opacity));
    }
    r.fill = Presence::Present(if remove { None } else { Some(paint.clone()) });
    if let Presence::Present(v) = &mut r.vector {
        v.opacity = number(opacity);
    }
    if let Presence::Present(ext) = &mut r.vector_ext {
        ext.fill_gradient = Presence::Missing;
        if ext.pressure.missing()
            && ext.param_shape.missing()
            && ext.box_angle.missing()
            && ext.fill_trace.missing()
            && ext.xform_anchor_key.missing()
            && ext.xform_anchor_custom.missing()
        {
            r.vector_ext = Presence::Missing;
        }
    }
    BooleanPlan {
        document: work,
        changed: true,
        created: Vec::new(),
        removed: Vec::new(),
    }
}

/// One element of the cell's stack. A layer may hold raster items (an image, a bitmap-brush companion) and text blocks
/// beside its vector records; the order plan lists them all. The baseline fill walls only paths (`fillCollectWalls`) and
/// matches only filled paths, but `fillInsertIndexFor` places the fill above the topmost Raster whose bounds hold the click.
pub(crate) enum Child<'a> {
    Record(&'a ObjectRecord),
    /// A raster item's Paper `bounds` (its turned, mirrored and sheared rect); a text block has no layout here: `None`.
    Item(Option<Bounds>),
}
pub(crate) fn child_of<'a>(
    document: &'a ObjectDocument,
    scope: &Scope,
    id: &str,
) -> Result<Child<'a>, PlanError> {
    if let Some(i) = find_record(document, scope, id) {
        return Ok(Child::Record(&document.objects[i]));
    }
    let items = document.items.value();
    let owned = |t: &crate::object_document::ObjectTarget| scope.owns(t) && t.stroke_id == id;
    if let Some(entry) = items
        .into_iter()
        .flat_map(|i| i.raster_entries())
        .find(|e| owned(&e.target))
    {
        return Ok(Child::Item(Some(raster_bounds(&entry.item))));
    }
    if items
        .into_iter()
        .flat_map(|i| i.text_entries())
        .any(|e| owned(&e.target))
    {
        return Ok(Child::Item(None));
    }
    Err(PlanError::FillUnavailable)
}
fn raster_bounds(item: &RasterItem) -> Bounds {
    let ((cx, cy), (w, h)) = (item.center(), item.size());
    let lin = mul(turn(item.rotation()), item.local_form().linear());
    let corners: Vec<[f64; 2]> = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
        .iter()
        .map(|(u, v)| {
            [
                cx + lin[0] * u * w + lin[2] * v * h,
                cy + lin[1] * u * w + lin[3] * v * h,
            ]
        })
        .collect();
    Bounds::of_points(&corners)
}
/// Paper `Rectangle.contains(point)`: edges included.
fn holds(b: &Bounds, p: [f64; 2]) -> bool {
    p[0] >= b.x && p[1] >= b.y && p[0] <= b.x + b.width && p[1] <= b.y + b.height
}
fn companion(r: &ObjectRecord) -> bool {
    r.vector_ext
        .value()
        .is_some_and(|e| e.is_linked_fill_companion.value() == Some(&true))
}
/// A brush-texture dab (G16): the baseline fill and merge kernels skip `isBrushTextureCopy`.
fn dab(r: &ObjectRecord) -> bool {
    r.vector_ext
        .value()
        .and_then(|e| e.brush_texture.value())
        .is_some_and(|t| t.is_brush_texture_copy.value() == Some(&true))
}
pub(crate) fn plan_trace(
    document: &ObjectDocument,
    scope: &Scope,
    click: [f64; 2],
    paint: &SolidFill,
    opacity: f64,
    remove: bool,
    revision: u64,
    reference: Option<&[&ObjectRecord]>,
) -> Result<BooleanPlan, PlanError> {
    check_scope(document, scope)?;
    let ids = stack_of(document, scope);
    let stack: Vec<Child> = ids
        .iter()
        .map(|id| child_of(document, scope, id))
        .collect::<Result<_, _>>()?;
    let records: Vec<&ObjectRecord> = stack
        .iter()
        .filter_map(|c| match c {
            Child::Record(r) => Some(*r),
            Child::Item(_) => None,
        })
        .collect();
    let fallback = records
        .iter()
        .rev()
        .find(|r| r.solid_fill().is_some() && native::contains(&native::ring(r), click))
        .and_then(|r| find_record(document, scope, &r.target.stroke_id));
    if remove {
        return Ok(fallback.map_or_else(
            || unchanged(document),
            |i| recolor(document, i, paint, opacity, true),
        ));
    }
    let mut tracer = NativeTrace::new(document, scope, click, None, None)
        .and_then(|tracer| tracer.with_walls(reference.into_iter().flatten().copied()))
        .map_err(|_| PlanError::FillUnavailable)?;
    let hit = find_fill_region(&mut tracer, None).map_err(|_| PlanError::FillUnavailable)?;
    // U36 reference fill: walls from other layers are not this layer's to regenerate against, so the fill keeps
    // its seed and gap but no wall ids, and a miss recolors nothing (the baseline only toasts).
    let hit = hit.map(|mut hit| {
        if reference.is_some() {
            hit.wall_ids.clear();
        }
        hit
    });
    let Some(hit) = hit else {
        if reference.is_some() {
            return Ok(unchanged(document));
        }
        return Ok(fallback.map_or_else(
            || unchanged(document),
            |i| recolor(document, i, paint, opacity, false),
        ));
    };
    let rings: Vec<_> = stack
        .iter()
        .map(|c| match c {
            Child::Record(r) => native::ring(r),
            Child::Item(_) => Vec::new(),
        })
        .collect();
    let children: Vec<_> = stack
        .iter()
        .zip(&rings)
        .map(|(c, ring)| match c {
            Child::Record(r) => ChildFacts {
                filled_shape: r.solid_fill().is_some(),
                // fillFindExistingMatch skips `isLinkedFillCompanion || isBrushTextureCopy` children.
                excluded: companion(r) || dab(r),
                bounds: native::bounds(ring),
                area: native::area(ring),
                // fillInsertIndexFor tests `c.fillColor && c.contains(pt)`: an unfilled outline never covers the click.
                covers_click: (r.solid_fill().is_some() || r.fill_gradient().is_some())
                    && native::contains(ring, click),
            },
            Child::Item(b) => ChildFacts {
                filled_shape: false,
                excluded: false,
                bounds: b.unwrap_or(Bounds::EMPTY),
                area: b.map_or(0.0, |b| b.width * b.height),
                covers_click: b.is_some_and(|b| holds(&b, click)),
            },
        })
        .collect();
    let facts: Vec<_> = stack
        .iter()
        .map(|c| match c {
            Child::Item(_) => FillFacts::default(),
            Child::Record(r) => FillFacts {
                is_path: true,
                closed: r.geometry.closed,
                fill_hex8: r.solid_fill().map(hex8),
                stroked: r.vector().is_some_and(|v| v.solid_stroke().is_some()),
                is_vector_brush: r.is_pressure_ribbon(),
                is_linked_fill_companion: companion(r),
                is_brush_texture_copy: dab(r),
                is_revision_ghost: r.is_revision_ghost(),
                is_fill_shape: r
                    .vector_ext
                    .value()
                    .is_some_and(|e| e.is_fill_shape.value() == Some(&true)),
                stroke_id: Some(r.target.stroke_id.clone()),
                fill_walls: r
                    .vector_ext
                    .value()
                    .and_then(|e| e.fill_trace.value())
                    .and_then(|t| t.walls.value())
                    .cloned(),
                ..FillFacts::default()
            },
        })
        .collect();
    let at = crate::object_document::object_group_kernels::object_fill_trace_ops::fill_insert_index(
        &children,
    );
    let mut all_rings = rings.clone();
    all_rings.insert(at, hit.ring.clone());
    let mut stroked: Vec<_> = facts.iter().map(|f| f.stroked).collect();
    stroked.insert(at, false);
    let mut closed: Vec<_> = stack
        .iter()
        .map(|c| matches!(c, Child::Record(r) if r.geometry.closed))
        .collect();
    closed.insert(at, true);
    let mut probe = NativeProbe {
        rings: all_rings.clone(),
        stroked,
        closed,
        new_index: at,
    };
    let mut union = NativeUnion {
        rings: all_rings,
        result: polygons(&hit.ring),
    };
    let plan = plan_fill_trace_commit(
        &CommitInput {
            click,
            hit: Some(&hit),
            fill_hex8: &hex8(paint),
            bounds: native::bounds(&hit.ring),
            children: &children,
            facts: &facts,
            allow_fill_shape_absorb: false,
        },
        &mut probe,
        &mut union,
    )
    .map_err(|_| PlanError::FillUnavailable)?;
    let (at, merge) = match plan {
        FillTracePlan::NoRegion => return Ok(unchanged(document)),
        FillTracePlan::Recolor { child } => {
            return Ok(recolor(
                document,
                find_record(document, scope, &ids[child]).unwrap(),
                paint,
                opacity,
                false,
            ))
        }
        FillTracePlan::Place {
            insert_at, merge, ..
        } => (insert_at, merge),
    };
    if let Some(m) = &merge {
        if matches!(m.decision, MergeDecision::KeepExisting(_)) {
            return Ok(unchanged(document));
        }
    }
    let id = fresh_ids(document, revision, 1)
        .ok_or(PlanError::FillUnavailable)?
        .remove(0);
    let mut new = fill_record(scope, &id, &hit, click, paint, opacity);
    let mut stack = ids.clone();
    stack.insert(at, id.clone());
    let mut work = document.clone();
    apply_stack(&mut work, scope, &stack, &[], vec![new.clone()])
        .map_err(|_| PlanError::FillUnavailable)?;
    if let Some(m) = merge {
        if let MergeDecision::Unite(_) = m.decision {
            let removed: Vec<String> = std::iter::once(id.clone())
                .chain(m.absorbed.iter().map(|&i| stack[i].clone()))
                .collect();
            let mut tags = new
                .vector_ext
                .value()
                .unwrap()
                .fill_trace
                .value()
                .unwrap()
                .clone();
            let mut seeds = tags.points();
            let mut walls = tags.walls.value().cloned().unwrap_or_default();
            let mut gap = hit.gap_px as f64;
            for &i in &m.absorbed {
                if let Some(t) = work.objects[find_record(&work, scope, &stack[i]).unwrap()]
                    .vector_ext
                    .value()
                    .and_then(|e| e.fill_trace.value())
                {
                    seeds.extend(t.points());
                    if let Some(ids) = t.walls.value() {
                        for id in ids {
                            if !walls.contains(id) {
                                walls.push(id.clone());
                            }
                        }
                    }
                    gap = gap.max(t.gap_px.value().and_then(Number::as_f64).unwrap_or(0.0));
                }
            }
            tags.seeds = Presence::Present(
                seeds
                    .into_iter()
                    .map(|p| [number(p[0]), number(p[1])])
                    .collect(),
            );
            tags.walls = if walls.is_empty() {
                Presence::Missing
            } else {
                Presence::Present(walls)
            };
            tags.gap_px = Presence::Present(number(if gap == 0.0 { 24.0 } else { gap }));
            if let Presence::Present(ext) = &mut new.vector_ext {
                ext.fill_trace = Presence::Present(tags);
            }
            let islands = union.islands().map_err(|_| PlanError::FillUnavailable)?;
            let top = m
                .absorbed
                .iter()
                .copied()
                .chain(std::iter::once(at))
                .max()
                .unwrap();
            let below = m
                .absorbed
                .iter()
                .copied()
                .chain(std::iter::once(at))
                .filter(|&i| i < top)
                .count();
            work = detach(work, scope, &removed).map_err(|_| PlanError::FillUnavailable)?;
            let style = ResultStyle {
                source: &new,
                fill: paint.clone(),
                opacity: number(opacity),
                outline: None,
                box_angle: None,
                keep_source_stroke_style: false,
            };
            return finish(
                work,
                scope,
                &removed,
                Some(top - below),
                &islands,
                &id,
                &style,
                revision,
            )
            .map_err(|_| PlanError::FillUnavailable);
        }
    }
    Ok(BooleanPlan {
        document: work,
        changed: true,
        created: vec![id],
        removed: Vec::new(),
    })
}
