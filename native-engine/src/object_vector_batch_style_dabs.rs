//! #2372 (A-bitmap-brush-edit): what a restyle or a transform of a brush anchor does to the pieces it derives its look from.
//! - A texture anchor whose dabs are STORED records (an imported project, a tween frame) paints those and the engine does not stamp it
//!   again. Baseline `regenerateBrushTexture` removes the old dabs and stamps new ones from the anchor after a width, a stroke colour or a
//!   preset edit; here the stored copies are deleted in the same revision and the anchor (seeded, as `applyBrushTexture` seeds a stamp)
//!   paints its dabs natively from its preset, so the one kernel (`brush_dab_stamp`) is the only stamper.
//! - A bitmap brush anchor keeps its look in a baked companion image; the edit changes the anchor's spec (`size`, `color`, `opacity`) and
//!   the batch re-bakes the image from it (`object_vector_batch_rebake.rs`; baseline `setBrushSize` writes `bitmapBrushSpec.size` then
//!   `SMBitmapBrush.regenerate`).
use crate::commands::object_fill_owner::vector_edit::batch_ops::detail;
use crate::commands::object_fill_owner::vector_edit::batch_ops::style::num;
use crate::commands::object_fill_owner::vector_edit::batch_ops::BatchOp;
use crate::object_document::{
    FrameScope, ObjectDocument, ObjectRecord, ObjectTarget, Presence, RasterEntry, SolidFill, TextEntry,
};
use crate::request_receipts::DispatchErrorCode;
use serde_json::Number;
use std::collections::{HashMap, HashSet};

/// What ties a record to its companions: the linked-fill id a ribbon shares with its fill, or the brush group an anchor shares with its dabs.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Tie<'a> {
    Fill(&'a str),
    Group(&'a str),
}
fn ties(record: &ObjectRecord) -> impl Iterator<Item = Tie<'_>> {
    let ext = record.vector_ext.value();
    let fill = ext.and_then(|e| e.linked_fill_id.value()).map(|id| Tie::Fill(id));
    let group = ext
        .and_then(|e| e.brush_texture.value())
        .and_then(|t| t.brush_group_id.value())
        .map(|id| Tie::Group(id));
    fill.into_iter().chain(group)
}

/// The records and items of the cells a batch names, found by their target, and each record's companions: a selection of thousands of strokes
/// then reads the document once, not once per step.
pub(in crate::commands::object_fill_owner::vector_edit) struct Cells<'a> {
    pub(in crate::commands::object_fill_owner::vector_edit::batch_ops) source: &'a ObjectDocument,
    at: HashMap<&'a ObjectTarget, usize>,
    tied: HashMap<(&'a FrameScope, &'a str, Tie<'a>), Vec<usize>>,
    rasters: HashMap<&'a ObjectTarget, &'a RasterEntry>,
    texts: HashMap<&'a ObjectTarget, &'a TextEntry>,
}
impl<'a> Cells<'a> {
    pub(in crate::commands::object_fill_owner::vector_edit) fn of<'n>(
        source: &'a ObjectDocument,
        named: impl Iterator<Item = &'n ObjectTarget>,
    ) -> Self {
        let cells: HashSet<(&FrameScope, &str, &str)> = named
            .map(|t| (&t.frame_scope, t.layer_uid.as_str(), t.context_id.as_str()))
            .collect();
        let frames: HashSet<u32> = cells.iter().map(|(scope, ..)| scope.frame).collect();
        // A document has many more cells than a gesture: the frame alone turns almost every record away.
        let only = frames.iter().next().copied().filter(|_| frames.len() == 1);
        let holds = |t: &ObjectTarget| {
            only.map_or_else(|| frames.contains(&t.frame_scope.frame), |f| f == t.frame_scope.frame)
                && cells.contains(&(&t.frame_scope, t.layer_uid.as_str(), t.context_id.as_str()))
        };
        let (mut at, mut tied) = (HashMap::new(), HashMap::<_, Vec<usize>>::new());
        for (index, record) in source.objects.iter().enumerate().filter(|(_, r)| holds(&r.target)) {
            at.entry(&record.target).or_insert(index);
            for tie in ties(record) {
                let key = (&record.target.frame_scope, record.target.layer_uid.as_str(), tie);
                tied.entry(key).or_default().push(index);
            }
        }
        let items = source.item_records();
        let rasters = items.into_iter().flat_map(|i| i.raster_entries()).filter(|e| holds(&e.target));
        let texts = items.into_iter().flat_map(|i| i.text_entries()).filter(|e| holds(&e.target));
        Self {
            source,
            at,
            tied,
            rasters: rasters.map(|e| (&e.target, e)).collect(),
            texts: texts.map(|e| (&e.target, e)).collect(),
        }
    }
    pub(in crate::commands::object_fill_owner::vector_edit) fn get(&self, target: &ObjectTarget) -> Option<&'a ObjectRecord> {
        self.at.get(target).map(|&index| &self.source.objects[index])
    }
    pub(in crate::commands::object_fill_owner::vector_edit::batch_ops) fn raster(&self, target: &ObjectTarget) -> Option<&'a RasterEntry> {
        self.rasters.get(target).copied()
    }
    pub(in crate::commands::object_fill_owner::vector_edit::batch_ops) fn text(&self, target: &ObjectTarget) -> Option<&'a TextEntry> {
        self.texts.get(target).copied()
    }
    /// The other records of `record`'s cell that share its linked fill or its brush group, in the document's order.
    pub(in crate::commands::object_fill_owner::vector_edit::batch_ops) fn kin(&self, record: &ObjectRecord) -> Vec<&'a ObjectRecord> {
        let mut found: Vec<usize> = ties(record)
            .filter_map(|tie| self.tied.get(&(&record.target.frame_scope, record.target.layer_uid.as_str(), tie)))
            .flatten()
            .copied()
            .collect();
        found.sort_unstable();
        found.dedup();
        found
            .into_iter()
            .map(|index| &self.source.objects[index])
            .filter(|r| r.target.context_id == record.target.context_id && r.target != record.target)
            .collect()
    }
}
/// The texture group a record belongs to and whether it is one of its stored dabs.
fn group(record: &ObjectRecord) -> Option<(&str, bool)> {
    let t = record.vector_ext.value()?.brush_texture.value()?;
    Some((
        t.brush_group_id.value()?.as_str(),
        t.is_brush_texture_copy.value() == Some(&true),
    ))
}

/// True when the stored dab `copy` has its anchor (a record of its group that is not a dab) in the same cell.
pub(in crate::commands::object_fill_owner::vector_edit::batch_ops) fn has_anchor(
    cells: &Cells<'_>,
    copy: &ObjectRecord,
) -> bool {
    let Some((id, _)) = group(copy) else {
        return false;
    };
    cells.kin(copy).into_iter().any(|r| group(r) == Some((id, false)))
}

/// The stored dabs of `anchor`'s group in its cell.
pub(in crate::commands::object_fill_owner::vector_edit::batch_ops) fn copies(cells: &Cells<'_>, anchor: &ObjectRecord) -> Vec<ObjectTarget> {
    let Some((id, false)) = group(anchor) else {
        return Vec::new();
    };
    cells
        .kin(anchor)
        .into_iter()
        .filter(|r| group(r) == Some((id, true)))
        .map(|r| r.target.clone())
        .collect()
}

/// Make `record` an anchor the engine stamps itself: it needs its preset (a group nothing can re-derive keeps its dabs) and a seed, which is
/// derived from the stroke and its group so a replay stamps the same dabs. False when the anchor cannot be re-stamped.
pub(super) fn seed(record: &mut ObjectRecord) -> bool {
    let id = record.target.stroke_id.clone();
    let Some(texture) = record
        .vector_ext
        .value_mut()
        .and_then(|e| e.brush_texture.value_mut())
    else {
        return false;
    };
    let (Some(preset), Some(group)) = (
        texture.brush_texture_preset.value().cloned(),
        texture.brush_group_id.value().cloned(),
    ) else {
        return false;
    };
    if texture.stroke_seed.missing() {
        texture.stroke_seed =
            Presence::Present(Number::from(detail::hash(&[&id, &preset, &group])));
    }
    true
}

/// A texture anchor with no fill keeps its item opacity at 0 (the camouflage); the opacity named is the one it remembers (`preTextureOpacity`).
pub(super) fn remember_opacity(record: &mut ObjectRecord, opacity: f64) -> Result<(), DispatchErrorCode> {
    if let Some(texture) = record
        .vector_ext
        .value_mut()
        .and_then(|e| e.brush_texture.value_mut())
    {
        texture.pre_texture_opacity = Presence::Present(num(opacity)?);
    }
    Ok(())
}

/// A texture anchor whose own stroke is hidden by a fill remembers it for the strip; a new stroke colour is that memory.
pub(super) fn remember_stroke(record: &mut ObjectRecord, paint: &SolidFill) {
    if let (Some(texture), Some(hex)) = (
        record
            .vector_ext
            .value_mut()
            .and_then(|e| e.brush_texture.value_mut()),
        detail::hex8(paint),
    ) {
        texture.pre_texture_stroke = Presence::Present(Some(hex));
    }
}

/// The spec members a restyle edits on a bitmap anchor: the dab size (the Width field), the ink (the stroke colour, whose alpha byte is part
/// of it) and the stamp opacity (the Opacity field of an anchor with no fill of its own, which would otherwise un-hide the camouflaged
/// outline). A filled anchor also remembers the ink as the stroke it hides.
pub(super) fn bitmap_style(
    record: &mut ObjectRecord,
    width: Option<f64>,
    ink: Option<&SolidFill>,
    opacity: Option<f64>,
    filled: bool,
) -> Result<(), DispatchErrorCode> {
    let Some(fields) = record
        .vector_ext
        .value_mut()
        .and_then(|e| e.bitmap_brush.value_mut())
    else {
        return Ok(());
    };
    if let Some(width) = width {
        fields.bitmap_brush_spec.size = num(width)?;
    }
    if let Some(hex) = ink.and_then(detail::hex8) {
        fields.bitmap_brush_spec.color = hex.clone();
        if filled {
            fields.pre_texture_stroke = Presence::Present(Some(hex));
        }
    }
    if let Some(opacity) = opacity {
        fields.bitmap_brush_spec.opacity = num(opacity)?;
    }
    Ok(())
}

/// A step of the expanded batch that names only its op and the record or target it works on.
pub(in crate::commands::object_fill_owner::vector_edit::batch_ops) fn step(
    op: &str,
    record: Presence<ObjectRecord>,
    stable_target: Presence<ObjectTarget>,
) -> BatchOp {
    BatchOp {
        op: op.into(),
        record,
        stable_target,
        placement: Presence::Missing,
        keyframe: Presence::Missing,
        from_step: Presence::Missing,
        frame: Presence::Missing,
        geometry: Presence::Missing,
        offset: Presence::Missing,
        center: Presence::Missing,
        matrix: Presence::Missing,
        style: Presence::Missing,
    }
}
