//! Original independent anchors and their actual painted companions; no authority or resources.
use crate::object_document::object_group_kernels::object_selection_edit_plan::SelectionError;
use crate::object_document::{
    FrameScopeKind, ItemRecords, ObjectDocument, ObjectRecord, ObjectTarget, Presence, RasterEntry,
    VECTOR_FAMILY,
};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub(crate) struct CompoundSelection {
    pub(crate) anchors: Vec<ObjectRecord>,
    pub(crate) records: Vec<ObjectRecord>,
    pub(crate) rasters: Vec<RasterEntry>,
}
pub(crate) fn is_companion(record: &ObjectRecord) -> bool {
    record
        .vector_ext
        .value()
        .and_then(|x| x.is_linked_fill_companion.value())
        == Some(&true)
}
pub(crate) fn same_cell(a: &ObjectTarget, b: &ObjectTarget) -> bool {
    a.context_id == b.context_id && a.layer_uid == b.layer_uid && a.frame_scope == b.frame_scope
}
/// One id inside one cell. A selection can hold every stroke of a drawing, so each lookup below goes through [`CellIndex`].
type CellKey<'d> = (&'d str, &'d str, bool, u32, &'d str);
fn key<'d>(target: &'d ObjectTarget, id: &'d str) -> CellKey<'d> {
    (
        &target.context_id,
        &target.layer_uid,
        target.frame_scope.kind == FrameScopeKind::Authored,
        target.frame_scope.frame,
        id,
    )
}
struct CellIndex<'d> {
    /// The first record of an id in its cell.
    strokes: HashMap<CellKey<'d>, &'d ObjectRecord>,
    links: HashMap<CellKey<'d>, Vec<&'d ObjectRecord>>,
    brushes: HashMap<CellKey<'d>, usize>,
    rasters: HashMap<CellKey<'d>, Vec<&'d RasterEntry>>,
}
impl<'d> CellIndex<'d> {
    fn new(document: &'d ObjectDocument) -> Self {
        let mut index = Self {
            strokes: HashMap::with_capacity(document.objects.len()),
            links: HashMap::new(),
            brushes: HashMap::new(),
            rasters: HashMap::new(),
        };
        for record in &document.objects {
            let target = &record.target;
            index
                .strokes
                .entry(key(target, &target.stroke_id))
                .or_insert(record);
            let Some(ext) = record.vector_ext.value() else {
                continue;
            };
            if let Some(link) = ext.linked_fill_id.value() {
                index
                    .links
                    .entry(key(target, link))
                    .or_default()
                    .push(record);
            }
            if let Some(brush) = ext.bitmap_brush.value() {
                *index
                    .brushes
                    .entry(key(target, &brush.brush_group_id))
                    .or_default() += 1;
            }
        }
        for raster in raster_entries(document) {
            if let Some(group) = raster.item.brush_group_id() {
                index
                    .rasters
                    .entry(key(&raster.target, group))
                    .or_default()
                    .push(raster);
            }
        }
        index
    }
}
pub(crate) fn resolve(
    document: &ObjectDocument,
    context: &str,
    layer: &str,
    frame: u32,
    selected_ids: &[String],
) -> Result<CompoundSelection, SelectionError> {
    resolve_in(
        &CellIndex::new(document),
        context,
        layer,
        frame,
        selected_ids,
    )
}
fn resolve_in(
    index: &CellIndex<'_>,
    context: &str,
    layer: &str,
    frame: u32,
    selected_ids: &[String],
) -> Result<CompoundSelection, SelectionError> {
    let mut out = CompoundSelection {
        anchors: vec![],
        records: vec![],
        rasters: vec![],
    };
    let mut selected = HashSet::new();
    for id in selected_ids {
        if !selected.insert(id) {
            return Err(SelectionError::ClipMismatch);
        }
        let anchor = *index
            .strokes
            .get(&(context, layer, true, frame, id.as_str()))
            .ok_or_else(|| SelectionError::UnknownStroke(id.clone()))?;
        if is_companion(anchor) {
            return Err(SelectionError::ClipMismatch);
        }
        out.anchors.push(anchor.clone());
        if let Some(ext) = anchor.vector_ext.value() {
            if let Some(link) = ext.linked_fill_id.value() {
                if link.is_empty()
                    || link.len() > 128
                    || link.chars().any(char::is_control)
                    || anchor.family != VECTOR_FAMILY
                    || !ext.bitmap_brush.missing()
                    || ext
                        .pressure
                        .value()
                        .and_then(|p| p.center_segments.value())
                        .is_none_or(|p| p.len() < 2)
                {
                    return Err(SelectionError::ClipMismatch);
                }
                let related = index
                    .links
                    .get(&key(&anchor.target, link))
                    .map_or(&[][..], Vec::as_slice);
                if related.len() != 2 {
                    return Err(SelectionError::ClipMismatch);
                }
                let companions: Vec<_> =
                    related.iter().copied().filter(|r| is_companion(r)).collect();
                if companions.len() != 1 {
                    return Err(SelectionError::ClipMismatch);
                }
                let companion = companions[0];
                let x = companion
                    .vector_ext
                    .value()
                    .ok_or(SelectionError::ClipMismatch)?;
                if companion.family != VECTOR_FAMILY
                    || !x.pressure.missing()
                    || !x.bitmap_brush.missing()
                    || companion.solid_fill().is_none()
                {
                    return Err(SelectionError::ClipMismatch);
                }
                out.records.push(companion.clone());
            }
            if let Some(brush) = ext.bitmap_brush.value() {
                let group = key(&anchor.target, &brush.brush_group_id);
                let rasters = index.rasters.get(&group).map_or(&[][..], Vec::as_slice);
                if index.brushes.get(&group) != Some(&1) || rasters.len() != 1 || !ext.linked_fill_id.missing() {
                    return Err(SelectionError::ClipMismatch);
                }
                let raster = rasters[0];
                if raster.item.is_bitmap_brush() != Some(true)
                    || raster.item.is_brush_texture_copy() != Some(true)
                    || raster.item.mesh_id().is_some()
                {
                    return Err(SelectionError::ClipMismatch);
                }
                out.rasters.push(raster.clone());
            }
        }
        out.records.push(anchor.clone());
    }
    Ok(out)
}
/// Validate actual primary relationships without rejecting ordinary imported raster passthrough tags.
pub(crate) fn validate_document(document: &ObjectDocument) -> Result<(), SelectionError> {
    if let Some(set) = document.component_set() {
        for component in &set.components {
            let mut view = document.clone();
            view.objects = component.objects.clone();
            view.layers = component.layers.clone();
            view.items = Presence::Missing;
            view.composition_order = Presence::Missing;
            view.component_tables = Presence::Missing;
            validate_document(&view)?;
        }
    }
    let index = CellIndex::new(document);
    for record in &document.objects {
        let Some(ext) = record.vector_ext.value() else {
            continue;
        };
        if is_companion(record) {
            let link = ext
                .linked_fill_id
                .value()
                .ok_or(SelectionError::ClipMismatch)?;
            let primaries = index
                .links
                .get(&key(&record.target, link))
                .map_or(0, |all| all.iter().filter(|r| !is_companion(r)).count());
            if primaries != 1 {
                return Err(SelectionError::ClipMismatch);
            }
        } else if !ext.linked_fill_id.missing() || !ext.bitmap_brush.missing() {
            if record.target.frame_scope.kind != FrameScopeKind::Authored {
                return Err(SelectionError::ClipMismatch);
            }
            resolve_in(
                &index,
                &record.target.context_id,
                &record.target.layer_uid,
                record.target.frame_scope.frame,
                &[record.target.stroke_id.clone()],
            )?;
        }
    }
    Ok(())
}
pub(crate) fn raster_entries(document: &ObjectDocument) -> &[RasterEntry] {
    document
        .items
        .value()
        .map_or(&[], |items| items.raster_entries())
}
pub(crate) fn append_rasters(document: &mut ObjectDocument, entries: Vec<RasterEntry>) {
    if entries.is_empty() {
        return;
    }
    if document.items.missing() {
        document.items = Presence::Present(ItemRecords {
            raster: Presence::Missing,
            text: Presence::Missing,
        });
    }
    if let Presence::Present(items) = &mut document.items {
        if items.raster.missing() {
            items.raster = Presence::Present(vec![]);
        }
        if let Presence::Present(rasters) = &mut items.raster {
            rasters.extend(entries);
        }
    }
}
pub(crate) fn remove_rasters(document: &mut ObjectDocument, targets: &[ObjectTarget]) {
    if let Presence::Present(items) = &mut document.items {
        if let Presence::Present(rasters) = &mut items.raster {
            let gone: HashSet<CellKey<'_>> =
                targets.iter().map(|t| key(t, &t.stroke_id)).collect();
            rasters.retain(|r| !gone.contains(&key(&r.target, &r.target.stroke_id)));
            if rasters.is_empty() {
                items.raster = Presence::Missing;
            }
        }
        if items.raster.missing() && items.text.missing() {
            document.items = Presence::Missing;
        }
    }
}
