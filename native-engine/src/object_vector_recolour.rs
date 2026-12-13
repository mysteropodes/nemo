//! #2372 PAL-REPLACE across frames (`object.vector.recolour`): the Palette's "Replace" with the scope "whole layer" or "selected
//! layers" (baseline palette-panel.js `replaceAcrossFrames`): on every stored frame of the listed layers of ONE context (the scene
//! root or a declared component), every colour equal to `from` becomes `to`, as one candidate, one revision and one undo entry.
//! The baseline rewrote four places of every stored stroke (`replaceInStrokeDict`): the fill, the stroke, the stroke a texture
//! anchor remembers (`preTextureStroke`) and the stops of a stored gradient; a text block's colour is the fill of its glyphs. Each
//! rewritten place counts once, so the receipt's `recoloured` is the count the baseline toasted. Held frames show their key, which
//! is stored once: nothing is keyed. Native rules kept from the other drawing edits: a locked layer (or one with an active path
//! effect) refuses the whole command with nothing written; a mask (its paint is never shown) and a bitmap brush anchor (its ink is
//! baked into its image) are left alone, as the frame-scope restyle leaves them. Colours compare as the panel lists them: lower case,
//! an opaque alpha byte dropped. Geometry is untouched, so no fill trace regenerates.
use crate::commands::object_fill_owner::vector_edit::{check_drawing_layer, is_vector_record};
use crate::commands::object_fill_owner::item_commands::{lists, store};
use crate::object_document::object_text_layout_kernels::object_text_layout_record::TextBlockRecord;
use crate::object_document::{object_deserialize, FrameScope, FrameScopeKind, ObjectDocument, ObjectTarget, SolidFill};
use crate::request_receipts::DispatchErrorCode;
use serde::Deserialize;
use serde_json::{Number, Value};

/// Every listed layer is one entry; a selection of layers never exceeds the batch bound.
pub(super) const MAX_LAYERS: usize = 64;

/// The wire member `recolour`: `{contextId, layerUids, from, to}`.
#[derive(Debug)]
pub(super) struct Recolour {
    context_id: String,
    layer_uids: Vec<String>,
    from: String,
    to: String,
}
object_deserialize!(Recolour { context_id: String, layer_uids: Vec<String>, from: String, to: String });

impl Recolour {
    /// The context the request edits, as a target the vector owner can route (the first listed layer).
    pub(super) fn anchor(&self) -> ObjectTarget {
        self.target(self.layer_uids.first().map_or("", String::as_str))
    }
    fn target(&self, layer: &str) -> ObjectTarget {
        ObjectTarget {
            context_id: self.context_id.clone(),
            frame_scope: FrameScope { kind: FrameScopeKind::Authored, frame: 0 },
            layer_uid: layer.to_string(),
            stroke_id: String::new(),
        }
    }
}

/// `#rrggbb[aa]` as the panel keys it (lower case, `ff` alpha dropped); `None` for anything else.
fn key(hex: &str) -> Option<String> {
    let digits = hex.strip_prefix('#').filter(|d| [6, 8].contains(&d.len()) && d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let lower = digits.to_ascii_lowercase();
    Some(format!("#{}", lower.strip_suffix("ff").filter(|d| d.len() == 6).unwrap_or(&lower)))
}
fn paint_key(paint: &SolidFill) -> Option<String> {
    let byte = |n: &Number| n.as_f64().filter(|v| v.is_finite()).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    key(&format!("#{:02x}{:02x}{:02x}{:02x}", byte(&paint.r)?, byte(&paint.g)?, byte(&paint.b)?, byte(&paint.a)?))
}
/// The stored solid paint of `#rrggbb[aa]` (channels 0..1, alpha 1 when omitted); an exact integer stays an integer.
fn solid(hex: &str) -> Option<SolidFill> {
    let digits = hex.strip_prefix('#')?;
    let channel = |at: usize| -> Option<Number> {
        let v = match digits.get(at..at + 2) {
            Some(pair) => f64::from(u8::from_str_radix(pair, 16).ok()?) / 255.0,
            None => 1.0,
        };
        if v.fract() == 0.0 { Some(Number::from(v as i64)) } else { Number::from_f64(v) }
    };
    Some(SolidFill { kind: "solid".into(), r: channel(0)?, g: channel(2)?, b: channel(4)?, a: channel(6)? })
}

/// The recoloured document (a clone of `base`) and how many colours changed; `base` is the scene or a component's view of it.
pub(super) fn apply(base: &ObjectDocument, request: &Recolour) -> Result<(ObjectDocument, u32), DispatchErrorCode> {
    use DispatchErrorCode::InvalidRequest;
    let layers = &request.layer_uids;
    let distinct = layers.iter().enumerate().all(|(at, uid)| !uid.is_empty() && !layers[..at].contains(uid));
    let (Some(from), Some(to)) = (key(&request.from), key(&request.to)) else {
        return Err(InvalidRequest);
    };
    if request.context_id.is_empty() || !(1..=MAX_LAYERS).contains(&layers.len()) || !distinct {
        return Err(InvalidRequest);
    }
    // Every listed layer must exist and take drawing edits before anything is written.
    for uid in layers {
        check_drawing_layer(base, &request.target(uid))?;
    }
    // The same colour twice (as the panel keys it) replaces nothing: no revision.
    if from == to {
        return Ok((base.clone(), 0));
    }
    let (paint, mut count) = (solid(&request.to).ok_or(InvalidRequest)?, 0u32);
    let mut document = base.clone();
    let listed = |t: &ObjectTarget| t.frame_scope.kind == FrameScopeKind::Authored && t.context_id == request.context_id && layers.contains(&t.layer_uid);
    let to_text = request.to.to_ascii_lowercase();
    let swap = |text: &mut String| -> u32 {
        let hit = key(text).as_deref() == Some(from.as_str());
        if hit {
            text.clone_from(&to_text);
        }
        u32::from(hit)
    };
    for record in document.objects.iter_mut().filter(|r| is_vector_record(r) && listed(&r.target) && !r.is_mask()) {
        let bitmap = record.vector_ext.value().is_some_and(|ext| !ext.bitmap_brush.missing());
        if bitmap {
            continue;
        }
        let mut hits = 0u32;
        if let Some(Some(fill)) = record.fill.value_mut() {
            if paint_key(fill).as_deref() == Some(from.as_str()) {
                (*fill, hits) = (paint.clone(), hits + 1);
            }
        }
        if let Some(body) = record.vector.value_mut() {
            if let (true, Some(Some(stroke))) = (body.has_real_stroke, body.stroke.value_mut()) {
                if paint_key(stroke).as_deref() == Some(from.as_str()) {
                    (*stroke, hits) = (paint.clone(), hits + 1);
                }
            }
        }
        if let Some(ext) = record.vector_ext.value_mut() {
            if let Some(Some(remembered)) = ext.brush_texture.value_mut().and_then(|t| t.pre_texture_stroke.value_mut()) {
                hits += swap(remembered);
            }
            if let Some(gradient) = ext.fill_gradient.value_mut() {
                hits += gradient.stops.iter_mut().map(|stop| swap(&mut stop.color)).sum::<u32>();
            }
        }
        count += hits;
    }
    // A text block is inked by its `color` (the fill of the baseline's glyph paths).
    let (raster, mut text) = lists(&document);
    let mut texts = 0u32;
    for entry in text.iter_mut().filter(|e| listed(&e.target)) {
        let Value::Object(mut members) = serde_json::to_value(&entry.block).map_err(|_| DispatchErrorCode::Internal)? else {
            return Err(DispatchErrorCode::Internal);
        };
        let Some(Value::String(mut color)) = members.get("color").cloned() else {
            continue;
        };
        if swap(&mut color) == 1 {
            count += 1;
            members.insert("color".into(), Value::String(color));
            entry.block = TextBlockRecord::decode(&Value::Object(members).to_string()).map_err(|_| InvalidRequest)?;
            texts += 1;
        }
    }
    if texts > 0 {
        store(&mut document, raster, text);
    }
    Ok((document, count))
}
