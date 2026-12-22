//! Typed scene item style (L07-I / F16, G03a), pure and I/O free.
//!
//! The one place that turns a stored object record into the fill / stroke / paint-order triple the scene
//! consumer draws (`object_scene_style_emit.rs`). It joins the L07-A paint kernel and the L07-B stroke kernel
//! to the typed record bodies of the document model:
//! * `closed-solid-fill-cubic-path`: one solid fill, no stroke, fill first (exactly what the compositor drew
//!   before this leaf);
//! * `editable-vector-path` (L01-D `VectorBody`): nullable solid fill, nullable solid stroke, width, cap,
//!   join, miter limit, dash array and offset, paint order and item opacity.
//!
//! Baseline rules reproduced (buildSceneJson, src/js/engine-bridge.js at fbe4b8a3):
//! * the stroke exists only when an authored stroke paint exists (`hasRealStroke`), and the stroke fields
//!   are read only then; width is `(strokeWidth || 1) * strokeScale` with `strokeScale == 1` in the native
//!   world-space scene, so an authored width of 0 draws at width 1 (`StrokeRules::scene_width`);
//! * the bridge folds the item opacity into every paint alpha (`cssColorToRgba(color, opacity)`); native
//!   paints stay unquantized straight float RGBA, so the folded alpha is the product `a * opacity` and the
//!   channels are never rewritten;
//! * `paintOrder` is stroke first only for the exact string `strokeFirst` (absent means fill first);
//! * cap, join, miter limit, dash and dash offset go through the L07-B engine stroke (`engine_stroke`),
//!   including the baked dash offset.
//!
//! Absent, `null` and explicit values stay distinct: an absent fill or stroke slot is refused, an explicit
//! `null` is "no paint", an explicit zero miter limit is a limit of zero. Nothing is defaulted or clamped
//! here; a record that cannot be drawn is a typed `StyleUnavailable`, never a flat or missing shape.
//! Stored vectorExt.fillGradient feeds the existing typed gradient kernel; missing extensions keep old style bytes.

use crate::evaluation::object_scene_style_kernels::object_scene_style_paint::{
    FillResolution, GradientInput, PaintOrder, PaintRules, ScenePaintError, SceneSolid, StopInput,
};
use crate::evaluation::object_scene_style_kernels::object_scene_style_stroke::{
    EngineStrokeItem, SceneStroke, StrokeError, BASELINE as STROKE_RULES,
};
use crate::object_document::{along_rgba, ObjectRecord, SolidFill, VectorBody, VECTOR_FAMILY};
use crate::evaluation::object_scene_style_kernels::object_scene_paint_pose::PaintPose;
use serde_json::Number;

/// The legacy record family (one closed cubic contour with a required solid fill).
pub(crate) const LEGACY_FAMILY: &str = "closed-solid-fill-cubic-path";

/// An authored stroke: its straight RGBA paint (opacity already folded) and the resolved stroke style.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ItemStroke {
    pub(crate) paint: SceneSolid,
    pub(crate) stroke: SceneStroke,
    /// #2372: the stored gradient along the path, its start and end paints (opacity folded as for `paint`); the emitter paints it.
    pub(crate) along: Option<[SceneSolid; 2]>,
}

/// Everything the scene consumer needs to draw one item besides its path.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SceneItemStyle {
    pub(crate) fill: FillResolution,
    pub(crate) stroke: Option<ItemStroke>,
    pub(crate) order: PaintOrder,
}

impl SceneItemStyle {
    /// The legacy family: one solid fill, nothing else, the baseline default order.
    pub(crate) fn solid_fill(solid: SceneSolid) -> Self {
        Self {
            fill: FillResolution::Solid(solid),
            stroke: None,
            order: PaintOrder::FillFirst,
        }
    }
}

/// Why a record has no drawable style. Nothing is published for the record when one is returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StyleUnavailable {
    UnknownFamily,
    MissingVectorBody,
    MissingFill,
    MissingStroke,
    NonSolidPaint,
    InconsistentStroke,
    InvalidOpacity,
    TransformUnavailable,
    GradientUnavailable,
    Paint(ScenePaintError),
    Stroke(StrokeError),
}

impl StyleUnavailable {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::UnknownFamily => "record family has no admitted scene style",
            Self::MissingVectorBody => "vector record carries no vector body",
            Self::MissingFill => "record carries no fill slot",
            Self::MissingStroke => "vector body carries no stroke slot",
            Self::NonSolidPaint => "only solid paint has a scene representation",
            Self::InconsistentStroke => "hasRealStroke disagrees with the stroke slot",
            Self::GradientUnavailable => "stored gradient is unavailable",
            Self::TransformUnavailable => "gradient transform is unavailable",
            Self::InvalidOpacity => "item opacity must be finite and within 0..1",
            Self::Paint(error) => error.message(),
            Self::Stroke(error) => error.message(),
        }
    }
}

/// Resolve the style of one stored record, or say exactly why it has none.
pub(crate) fn style_of_record(record: &ObjectRecord) -> Result<SceneItemStyle, StyleUnavailable> {
    style_of_record_with_opacity(record, 1.0)
}

/// Fold the pinned raw layer factor into each paint before layer effects/composition.
/// This preserves the existing unquantized native paint convention; no geometry or source write.
pub(crate) fn style_of_record_with_opacity(
    record: &ObjectRecord,
    layer_opacity: f64,
) -> Result<SceneItemStyle, StyleUnavailable> {
    if !layer_opacity.is_finite() || layer_opacity < 0.0 {
        return Err(StyleUnavailable::InvalidOpacity);
    }
    match record.family.as_str() {
        LEGACY_FAMILY => {
            let fill = record.solid_fill().ok_or(StyleUnavailable::MissingFill)?;
            Ok(SceneItemStyle::solid_fill(solid_of(fill, layer_opacity)?))
        }
        VECTOR_FAMILY => vector_style(record, layer_opacity, Placement::at([0.0, 0.0])),
        _ => Err(StyleUnavailable::UnknownFamily),
    }
}

/// Where the layer's pose puts the item's paint coordinates: a raw Position offset, or the carried whole-layer chain.
#[derive(Clone, Copy)]
struct Placement<'a> {
    offset: [f64; 2],
    chain: Option<&'a PaintPose>,
}

impl<'a> Placement<'a> {
    fn at(offset: [f64; 2]) -> Self {
        Self {
            offset,
            chain: None,
        }
    }

    fn stroke_scale(&self) -> f64 {
        self.chain.map_or(1.0, PaintPose::stroke_scale)
    }

    fn dash_scale(&self) -> f64 {
        self.chain.map_or(1.0, PaintPose::dash_scale)
    }
}

fn vector_style(
    record: &ObjectRecord,
    layer_opacity: f64,
    placement: Placement<'_>,
) -> Result<SceneItemStyle, StyleUnavailable> {
    let body = record.vector().ok_or(StyleUnavailable::MissingVectorBody)?;
    let opacity = body
        .opacity
        .as_f64()
        .filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
        .ok_or(StyleUnavailable::InvalidOpacity)?
        * layer_opacity;
    let flat = match record.fill.value() {
        None => return Err(StyleUnavailable::MissingFill),
        Some(None) => None,
        Some(Some(paint)) => Some(solid_of(paint, opacity)?),
    };
    let stroke_paint = match body.stroke.value() {
        None => return Err(StyleUnavailable::MissingStroke),
        Some(paint) => paint.as_ref(),
    };
    if stroke_paint.is_some() != body.has_real_stroke() {
        return Err(StyleUnavailable::InconsistentStroke);
    }
    let stroke = match stroke_paint {
        None => None,
        Some(paint) => Some(ItemStroke {
            paint: solid_of(paint, opacity)?,
            stroke: stroke_of(body, placement.stroke_scale(), placement.dash_scale())?,
            along: along_of(record, opacity)?,
        }),
    };
    let order = PaintRules::BASELINE.paint_order(body.paint_order.value().map(String::as_str));
    let fill = if let Some(stored) = record.fill_gradient() {
        if !stored.valid() {
            return Err(StyleUnavailable::GradientUnavailable);
        }
        let from = place_gradient_point(&stored.from, placement)?;
        let to = place_gradient_point(&stored.to, placement)?;
        let stops: Vec<_> = stored
            .stops
            .iter()
            .map(|stop| StopInput {
                offset: stop.offset.as_f64().unwrap(),
                color: Some(stop.color.as_str()),
            })
            .collect();
        PaintRules::BASELINE
            .resolve_fill(
                Some(&GradientInput {
                    kind: &stored.kind,
                    from: Some(&from),
                    to: Some(&to),
                    stops: Some(&stops),
                }),
                flat,
                Some(opacity),
            )
            .map_err(StyleUnavailable::Paint)?
    } else {
        PaintRules::BASELINE
            .resolve_fill(None, flat, None)
            .map_err(StyleUnavailable::Paint)?
    };
    Ok(SceneItemStyle {
        fill,
        stroke,
        order,
    })
}

/// Only the existing admitted root-vector Position port is applied here; the packet already fences holders.
pub(crate) fn style_of_record_at_frame(
    record: &ObjectRecord,
    factor: f64,
    packet: &crate::object_frame_packet::ObjectFramePacket,
) -> Result<SceneItemStyle, StyleUnavailable> {
    style_of_record_posed(record, factor, packet, &PaintPose::default())
}

/// The style of a record whose layer went through the common vector batch: the batch's carried pose scales the stroke
/// width and, once the pose is more than a translation, moves the gradient endpoints through the same chain as the path.
/// A pose the batch did not carry is the raw Position-only behavior above.
pub(crate) fn style_of_record_posed(
    record: &ObjectRecord,
    factor: f64,
    packet: &crate::object_frame_packet::ObjectFramePacket,
    pose: &PaintPose,
) -> Result<SceneItemStyle, StyleUnavailable> {
    if !factor.is_finite() || factor < 0.0 {
        return Err(StyleUnavailable::InvalidOpacity);
    }
    let chain = pose.carried().then_some(pose);
    if record.family != VECTOR_FAMILY {
        return style_of_record_with_opacity(record, factor);
    }
    if record.fill_gradient().is_none() {
        let placement = Placement {
            offset: [0.0, 0.0],
            chain,
        };
        return vector_style(record, factor, placement);
    }
    if pose.moves_gradient() || pose.is_pinned() {
        let placement = Placement {
            offset: [0.0, 0.0],
            chain,
        };
        return vector_style(record, factor, placement);
    }
    let target = crate::object_document::PropertyHolderTarget {
        context_id: record.target.context_id.clone(),
        layer_uid: record.target.layer_uid.clone(),
        stroke_id: crate::object_document::Presence::Missing,
    };
    let mut offset = [0.0, 0.0];
    let index = crate::object_frame_packet::SnapshotIndex::of(packet.snapshot());
    if index
        .holders(packet.snapshot().document(), &target)
        .any(|holder| holder.properties().iter().any(|p| p.property() == "position"))
    {
        let values = crate::object_frame_packet::sample_property_raw(
            packet.snapshot(),
            &target,
            "position",
            f64::from(packet.frame()),
        )
        .map_err(|_| StyleUnavailable::TransformUnavailable)?;
        let [x, y] = values.as_slice() else {
            return Err(StyleUnavailable::TransformUnavailable);
        };
        offset = [*x, *y];
    }
    vector_style(record, factor, Placement { offset, chain })
}
fn place_gradient_point(
    point: &[Number; 2],
    placement: Placement<'_>,
) -> Result<[f64; 2], StyleUnavailable> {
    use crate::evaluation::motion_parent_chain::{
        motion_mat_from_values, transform_segments, Segment,
    };
    let source = [point[0].as_f64().unwrap(), point[1].as_f64().unwrap()];
    let result = match placement.chain.filter(|pose| pose.moves_gradient()) {
        Some(pose) => pose.gradient_point(source),
        None => {
            let Some(mat) = motion_mat_from_values(placement.offset, [0., 0.], 0., [100., 100.], 100.)
            else {
                return Ok(source);
            };
            let segment = Segment {
                point: source,
                handle_in: None,
                handle_out: None,
            };
            transform_segments(&[segment], [0., 0.], &mat)
                .first()
                .ok_or(StyleUnavailable::TransformUnavailable)?
                .point
        }
    };
    if !result
        .iter()
        .all(|v| v.is_finite() && (*v as f32).is_finite())
    {
        return Err(StyleUnavailable::TransformUnavailable);
    }
    Ok(result)
}

/// Fold item/layer opacity into the alpha. One keeps the original numbers untouched.
/// Baseline cssColorToRgba clamps positive overshoot after multiplying alpha; native keeps float channels.
fn solid_of(fill: &SolidFill, opacity: f64) -> Result<SceneSolid, StyleUnavailable> {
    if fill.kind != "solid" {
        return Err(StyleUnavailable::NonSolidPaint);
    }
    let solid = SceneSolid::from_fill(fill).map_err(StyleUnavailable::Paint)?;
    if opacity == 1.0 {
        return Ok(solid);
    }
    let unrepresentable = StyleUnavailable::Paint(ScenePaintError::UnrepresentableStraightRgba);
    let alpha = fill.a.as_f64().ok_or(unrepresentable)?;
    let folded = Number::from_f64((alpha * opacity).min(1.0)).ok_or(unrepresentable)?;
    SceneSolid::from_fill(&SolidFill {
        kind: fill.kind.clone(),
        r: fill.r.clone(),
        g: fill.g.clone(),
        b: fill.b.clone(),
        a: folded,
    })
    .map_err(StyleUnavailable::Paint)
}

/// #2372: the record's stroke gradient along the path as two paints, the item opacity folded into each alpha (`cssColorToRgba(c, op)`).
fn along_of(record: &ObjectRecord, opacity: f64) -> Result<Option<[SceneSolid; 2]>, StyleUnavailable> {
    let Some(along) = record.vector_ext.value().and_then(|e| e.stroke_gradient_along_path.value()) else {
        return Ok(None);
    };
    let paint = |text: &str| {
        let [r, g, b, a] = along_rgba(text).ok_or(StyleUnavailable::GradientUnavailable)?;
        let number = |v: f64| Number::from_f64(v).ok_or(StyleUnavailable::GradientUnavailable);
        let fill = SolidFill { kind: "solid".into(), r: number(r)?, g: number(g)?, b: number(b)?, a: number(a)? };
        solid_of(&fill, opacity)
    };
    Ok(Some([paint(&along.from)?, paint(&along.to)?]))
}

/// The L07-B composition of `scene_stroke`, minus the css color the native paint replaces.
fn stroke_of(body: &VectorBody, stroke_scale: f64, dash_scale: f64) -> Result<SceneStroke, StyleUnavailable> {
    let width = body
        .stroke_width
        .as_f64()
        .ok_or(StyleUnavailable::Stroke(StrokeError::NonFiniteWidth))?;
    let mut dash = None;
    if let Some(entries) = body.dash_array.value() {
        let mut pattern = Vec::with_capacity(entries.len());
        for entry in entries {
            pattern.push(
                entry
                    .as_f64()
                    .map(|length| length * dash_scale)
                    .ok_or(StyleUnavailable::Stroke(StrokeError::NonFiniteDashEntry))?,
            );
        }
        // The bridge sends `dashPattern`/`dashOffset` only for a non-empty `dashArray`.
        if !pattern.is_empty() {
            dash = Some(pattern);
        }
    }
    let item = EngineStrokeItem {
        width: Some(STROKE_RULES.scene_width(Some(width), false, stroke_scale)),
        cap: Some(body.stroke_cap.clone()),
        join: Some(body.stroke_join.clone()),
        miter_limit: body.miter_limit.value().and_then(Number::as_f64),
        dash_offset: if dash.is_some() {
            body.dash_offset.value().and_then(Number::as_f64).map(|offset| offset * dash_scale)
        } else {
            None
        },
        dash_pattern: dash,
    };
    STROKE_RULES
        .engine_stroke(&item)
        .map_err(StyleUnavailable::Stroke)
}

#[cfg(test)]
#[path = "../tests/object_scene_style_item_controls.rs"]
mod controls;
#[cfg(test)]
#[path = "../tests/object_scene_style_item.rs"]
mod tests;
