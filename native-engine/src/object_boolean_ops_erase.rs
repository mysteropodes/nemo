//! The eraser bite as a document plan (`eraseAtPoint` of `src/js/tools.js` at fbe4b8a3,
//! G18, L02-I): the target's ring minus the footprint, replaced IN PLACE by its islands
//! (the first keeps the stroke id), or deleted when nothing is left. The decision half
//! (no fill, no area, outline redraw, vector-brush ink) is `plan_erase_polygons` of
//! `object_boolean_topology`; this file feeds it and writes the records.
use crate::object_document::object_group_kernels::object_boolean_ops::plan::number_of;
use crate::object_document::object_group_kernels::object_boolean_ops::plan::{
    box_angle, detach, finish, is_brush, opacity_of, outline_of, source_data, unchanged,
    BooleanPlan, PlanError,
};
use crate::object_document::object_group_kernels::object_boolean_ops::stack::{
    find_record, hex8, stack_of, ResultStyle, Scope,
};
use crate::object_document::object_group_kernels::object_boolean_ops::{
    dedupe_ring, erase_difference, flatten_polygons, fold_multi, guard_result,
    merge_hole_into_exterior, multi_area, plain_ring, ring_area, set_clockwise, BoolOp, Island,
    MultiPolygon, Point, MIN_LOOP_FRAC,
};
use crate::object_document::object_group_kernels::object_boolean_topology::{
    erase_stroke_info, plan_erase_polygons, DataValue, EraseOutcome, EraseTarget, StrokeIdAction,
    StrokeInfo,
};
use crate::object_document::object_group_kernels::object_boolean_topology::Polygon;
use crate::object_document::{ObjectDocument, ObjectRecord, SolidFill};
#[path = "object_boolean_ops_erase_geometry.rs"]
mod geometry;

/// The island as it is stored. The folding pairs up the two long sides of a strip thinner than its junction tolerance and
/// can leave fewer than three anchors of it: a sliver no larger than the folding's own noise limit is dropped (the
/// baseline kept one anchor there, which paints nothing), anything larger keeps its exact polygon.
fn stored_island(island: Island, polygon: &Polygon) -> Option<Island> {
    if island.segments.len() >= 3 {
        return Some(island);
    }
    let [left, top, right, bottom] = geometry::extent(&polygon.exterior);
    let noise = ((right - left) * (bottom - top) * MIN_LOOP_FRAC).max(1.0);
    if multi_area(std::slice::from_ref(polygon)) <= noise {
        return None;
    }
    let mut ring = polygon.exterior.clone();
    for hole in &polygon.holes {
        let mut hole = hole.clone();
        set_clockwise(&mut ring, true);
        set_clockwise(&mut hole, false);
        ring = merge_hole_into_exterior(&ring, &hole);
    }
    Some(Island {
        segments: plain_ring(&ring),
        ..island
    })
}

/// The target area minus the footprint. One ring is the module's usual eraser difference; several (an open stroke united
/// with its fill) are folded with the same plausibility guard.
fn bite(area: &MultiPolygon, footprint: &[Point]) -> Result<MultiPolygon, PlanError> {
    if let [only] = area.as_slice() {
        if only.holes.is_empty() {
            return erase_difference(&only.exterior, footprint).map_err(PlanError::Ops);
        }
    }
    let eraser = vec![Polygon {
        exterior: footprint.to_vec(),
        holes: Vec::new(),
    }];
    let result = fold_multi(BoolOp::Subtract, &[area.clone(), eraser]).map_err(PlanError::Ops)?;
    guard_result(multi_area(area), multi_area(&result), ring_area(footprint)).map_err(PlanError::Ops)?;
    Ok(result)
}

/// Nothing is left of the target: it leaves its frame, and its groups when no other frame draws it.
fn delete_target(
    document: &ObjectDocument,
    scope: &Scope,
    record: &ObjectRecord,
    index: usize,
    paint: SolidFill,
    revision: u64,
) -> Result<BooleanPlan, PlanError> {
    let stroke = record.target.stroke_id.as_str();
    let removed = vec![stroke.to_string()];
    let still_drawn = document.objects.iter().any(|other| {
        other.target.context_id == scope.context_id
            && other.target.layer_uid == scope.layer_uid
            && other.target.stroke_id == stroke
            && !scope.owns(&other.target)
    });
    let base = if still_drawn {
        document.clone()
    } else {
        detach(document.clone(), scope, &removed)?
    };
    let style = ResultStyle {
        source: record,
        fill: paint,
        opacity: opacity_of(record),
        outline: None,
        box_angle: box_angle(record),
        keep_source_stroke_style: false,
    };
    finish(
        base,
        scope,
        &removed,
        Some(index),
        &[],
        stroke,
        &style,
        revision,
    )
}

pub(super) fn plan_erase(
    document: &ObjectDocument,
    scope: &Scope,
    stroke: &str,
    footprint: &[Point],
    revision: u64,
) -> Result<BooleanPlan, PlanError> {
    let at = find_record(document, scope, stroke)
        .ok_or_else(|| PlanError::UnknownStroke(stroke.to_string()))?;
    let record = &document.objects[at];
    let brush = is_brush(record);
    let outline = if brush { None } else { outline_of(record) };
    let paint: Option<SolidFill> = match record.solid_fill() {
        Some(fill) => Some(fill.clone()),
        None if !brush => outline.as_ref().map(|o| o.paint.clone()),
        None => None,
    };
    let Some(paint) = paint else {
        return Ok(unchanged(document));
    };
    // A closed record (or a ribbon, always closed) is bitten as its own flattened ring; an open one as its stroke
    // expanded to an area, united with its fill (baseline: ribbon / closed-clone machinery for an open path).
    let area: MultiPolygon = if record.geometry.closed || brush {
        vec![Polygon {
            exterior: geometry::closed_ring(record),
            holes: Vec::new(),
        }]
    } else {
        match geometry::open_area(record, outline.as_ref(), record.solid_fill().is_some())? {
            Some(area) => area,
            None => return Ok(unchanged(document)),
        }
    };
    // A footprint that does not meet the target cannot change it: nothing is rewritten (the baseline eraser only bites
    // what its own hit test found).
    if !area.iter().any(|polygon| geometry::meets(&polygon.exterior, footprint)) {
        return Ok(unchanged(document));
    }
    let stack = stack_of(document, scope);
    let index = stack
        .iter()
        .position(|id| id == stroke)
        .ok_or(PlanError::Internal("target missing from its frame stack"))?;
    // A leftover with no area under the footprint: the baseline removes the target before it inserts what is left of it, nothing.
    if area.iter().all(|polygon| dedupe_ring(&polygon.exterior).len() < 3) {
        return delete_target(document, scope, record, index, paint, revision);
    }
    let polygons = bite(&area, footprint)?;
    let data = source_data(record);
    let info = outline.as_ref().map(|o| StrokeInfo {
        color: hex8(&o.paint),
        width: number_of(&o.width),
        cap: o.cap.clone(),
        join: o.join.clone(),
    });
    let target = EraseTarget {
        index,
        layer_len: stack.len(),
        fill: Some(hex8(&paint)),
        opacity: number_of(&opacity_of(record)),
        stroke: erase_stroke_info(brush, info),
        data: Some(&data),
    };
    let decision = plan_erase_polygons(&target, &polygons).map_err(PlanError::Topology)?;
    match decision.outcome {
        EraseOutcome::Unchanged => Ok(unchanged(document)),
        EraseOutcome::DeleteTarget => delete_target(document, scope, record, index, paint, revision),
        EraseOutcome::Replace(insert) => {
            // The baseline bite ran through the pinned WASM `erase_at_point`, whose rings come back closed with
            // their first point repeated: `_eraseDegenerateSelfLoops` keeps that whole-area revisit and so never
            // reaches `simplify(2.5)` (as `tween_ghost_geometry` notes for the same provider). Refitting here
            // turned a straight rectangle into a puffy curve on the first bite, which later bites then pierced
            // instead of cutting.
            let islands = flatten_polygons(&polygons, true).map_err(PlanError::Topology)?;
            if islands.len() != insert.islands.len() {
                return Err(PlanError::Internal(
                    "island count differs from the topology plan",
                ));
            }
            let drawn = polygons.iter().filter(|polygon| polygon.exterior.len() >= 3);
            let islands: Vec<Island> = islands
                .into_iter()
                .zip(drawn)
                .filter_map(|(island, polygon)| stored_island(island, polygon))
                .collect();
            if islands.is_empty() {
                return delete_target(document, scope, record, index, paint, revision);
            }
            let first = insert
                .islands
                .first()
                .map(|placed| &placed.carry.stroke_id)
                .ok_or(PlanError::Internal("replace plan without island"))?;
            let kept_id = match first {
                StrokeIdAction::Carry(DataValue::Text(id)) => id.clone(),
                _ => {
                    return Err(PlanError::Internal(
                        "first island does not carry the stroke id",
                    ))
                }
            };
            let style = ResultStyle {
                source: record,
                fill: paint,
                opacity: opacity_of(record),
                outline: if brush { None } else { outline },
                box_angle: box_angle(record),
                keep_source_stroke_style: false,
            };
            let removed = vec![stroke.to_string()];
            finish(
                document.clone(),
                scope,
                &removed,
                Some(index),
                &islands,
                &kept_id,
                &style,
                revision,
            )
        }
    }
}
