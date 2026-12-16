//! Real frame-independent Motion holder sources. A raster's mesh holder uses
//! its persistent meshId (the baseline elementMotion key), never a frame-local
//! raster id. Reading a vertex offset does not include the mesh's rest sculpt.
use crate::object_document::{
    FrameScopeKind, ImageMesh, ImageMeshStore, ItemRecords, ObjectDocument, ObjectRecord,
    ObjectTarget, PropertyHolder, PropertyHolderTarget,
};

fn same_layer(item: &ObjectTarget, target: &PropertyHolderTarget) -> bool {
    item.context_id() == target.context_id()
        && item.layer_uid() == target.layer_uid()
        && item.scope_kind() == &FrameScopeKind::Authored
}

pub(super) fn mesh<'a>(
    items: Option<&ItemRecords>,
    meshes: Option<&'a ImageMeshStore>,
    target: &PropertyHolderTarget,
) -> Option<&'a ImageMesh> {
    let id = target.stroke_id()?;
    items?
        .raster_entries()
        .iter()
        .any(|r| same_layer(&r.target, target) && r.item.mesh_id() == Some(id))
        .then_some(())?;
    meshes?.get(id)
}

pub(super) fn item_target(items: Option<&ItemRecords>, target: &PropertyHolderTarget) -> bool {
    let Some(id) = target.stroke_id() else {
        return false;
    };
    items.is_some_and(|items| {
        items
            .targets()
            .any(|item| same_layer(item, target) && item.stroke_id() == id)
    })
}

fn path_vertices(records: &[ObjectRecord], target: &PropertyHolderTarget) -> Option<usize> {
    records
        .iter()
        .filter(|r| {
            same_layer(r.target(), target) && Some(r.target().stroke_id()) == target.stroke_id()
        })
        .map(|r| r.vector_ext.value().and_then(|e|e.pressure.value()).and_then(|p|p.center_segments.value()).filter(|c|c.len()>=2).map_or(r.geometry.segments.len(),|c|c.len()))
        .max()
}

/// The public target has no kind discriminator. Never reinterpret a real
/// path/text/other raster as a mesh merely because its ID matches a mesh key.
pub(super) fn ambiguous(
    items: Option<&ItemRecords>,
    meshes: Option<&ImageMeshStore>,
    records: &[ObjectRecord],
    target: &PropertyHolderTarget,
    retained_mesh: bool,
) -> bool {
    let bound = mesh(items, meshes, target).is_some();
    if !bound && !retained_mesh {
        return false;
    }
    let Some(id) = target.stroke_id() else {
        return false;
    };
    path_vertices(records, target).is_some()
        || items.is_some_and(|items| {
            items
                .text_entries()
                .iter()
                .any(|r| same_layer(&r.target, target) && r.target.stroke_id() == id)
                || items.raster_entries().iter().any(|r| {
                    same_layer(&r.target, target)
                        && r.target.stroke_id() == id
                        && (!bound || r.item.mesh_id() != Some(id))
                })
        })
}

impl PropertyHolder {
    pub(crate) fn has_retained_mesh_source(&self) -> bool {
        self.mesh_source.value().is_some_and(|source| {
            !source.mesh_id.is_empty() && self.target.stroke_id() == Some(source.mesh_id.as_str())
        })
    }

    /// Establish provenance only for an exact legacy holder retained in the admitted source.
    /// The caller publishes this change with the binding transition in one detached candidate.
    pub(crate) fn retain_bound_mesh_source(&mut self, document: &ObjectDocument) -> bool {
        if !self.mesh_source.missing()
            || !document
                .property_holders()
                .unwrap_or(&[])
                .iter()
                .any(|holder| holder == &*self)
            || Self::bound_mesh(document, self.target()).is_none()
        {
            return false;
        }
        self.mesh_source = crate::object_document::Presence::Present(
            crate::object_document::properties::MeshSource {
                mesh_id: self
                    .target
                    .stroke_id()
                    .expect("actual bound mesh")
                    .to_owned(),
            },
        );
        true
    }

    /// Destination-only duplication remaps this marker with the separately remapped target.
    pub(crate) fn remap_mesh_source(&mut self, pairs: &[(String, String)]) {
        if !self.has_retained_mesh_source() {
            return;
        }
        if let crate::object_document::Presence::Present(source) = &mut self.mesh_source {
            if let Some((_, new)) = pairs.iter().find(|(old, _)| old == &source.mesh_id) {
                source.mesh_id = new.clone();
            }
        }
    }

    /// Locate an existing validated holder, never a target-only fabricated mesh source.
    pub(crate) fn retained_mesh_source<'a>(
        document: &'a ObjectDocument,
        target: &PropertyHolderTarget,
    ) -> Option<&'a Self> {
        let holder = document
            .property_holders()?
            .iter()
            .find(|holder| holder.target() == target && holder.has_retained_mesh_source())?;
        let layers = if target.context_id() == "scene-root" {
            document.layers()
        } else {
            document
                .component_set()?
                .component(target.context_id())?
                .layers()
        };
        if !layers
            .iter()
            .any(|layer| layer.layer_uid() == target.layer_uid())
            || Self::target_ambiguous(document, target)
        {
            return None;
        }
        Some(holder)
    }

    pub(crate) fn mesh_is_unbound(
        document: &ObjectDocument,
        target: &PropertyHolderTarget,
    ) -> bool {
        Self::retained_mesh_source(document, target).is_some()
            && mesh(document.items.value(), document.image_meshes(), target).is_none()
    }

    pub(crate) fn target_ambiguous(
        document: &ObjectDocument,
        target: &PropertyHolderTarget,
    ) -> bool {
        Self::target_ambiguous_with(document, target, None)
    }
    fn target_ambiguous_with(
        document: &ObjectDocument,
        target: &PropertyHolderTarget,
        retained: Option<bool>,
    ) -> bool {
        let records = document
            .component_set()
            .and_then(|set| set.component(target.context_id()))
            .map_or(document.objects(), |c| c.objects());
        ambiguous(
            document.items.value(),
            document.image_meshes(),
            records,
            target,
            retained.unwrap_or_else(|| {
                document
                    .property_holders()
                    .unwrap_or(&[])
                    .iter()
                    .any(|holder| holder.target() == target && holder.has_retained_mesh_source())
            }),
        )
    }
    pub(crate) fn vertex_index(property: &str) -> Option<usize> {
        crate::object_document::properties::catalog::vertex_index(property)
    }
    pub(crate) fn bound_mesh<'a>(
        document: &'a ObjectDocument,
        target: &PropertyHolderTarget,
    ) -> Option<&'a ImageMesh> {
        if Self::target_ambiguous(document, target) {
            return None;
        }
        mesh(document.items.value(), document.image_meshes(), target)
    }
    pub(crate) fn item_target_exists(
        document: &ObjectDocument,
        target: &PropertyHolderTarget,
    ) -> bool {
        item_target(document.items.value(), target)
            || Self::bound_mesh(document, target).is_some()
            || Self::retained_mesh_source(document, target).is_some()
    }
    pub(crate) fn vertex_count(
        document: &ObjectDocument,
        target: &PropertyHolderTarget,
    ) -> Option<usize> {
        if Self::target_ambiguous(document, target) {
            return None;
        }
        if let Some(mesh) = Self::bound_mesh(document, target) {
            return Some(mesh.verts.len());
        }
        let records = document
            .component_set()
            .and_then(|set| set.component(target.context_id()))
            .map_or(document.objects(), |c| c.objects());
        path_vertices(records, target)
    }
    /// Stored tracks survive a topology shrink. New selectors cannot invent a
    /// vertex. A retained unbound mesh exposes only its existing authored vertex metadata;
    /// its values and geometry remain unavailable through the consumer's unbound guard.
    pub(crate) fn metadata_in_document(
        &self,
        document: &ObjectDocument,
        property: &str,
    ) -> Option<crate::object_document::PropertyMetadata> {
        self.metadata_with_retained(document, property, None)
    }
    /// `retained`, when given, is whether any holder of this target retains a mesh source, read from an index of this
    /// same document instead of a scan of every holder.
    pub(crate) fn metadata_with_retained(
        &self,
        document: &ObjectDocument,
        property: &str,
        retained: Option<bool>,
    ) -> Option<crate::object_document::PropertyMetadata> {
        if Self::target_ambiguous_with(document, self.target(), retained) {
            return None;
        }
        let mut metadata = self.metadata(property).or_else(|| {
            crate::object_document::exposed_metadata(
                document.component_set(),
                self.target(),
                property,
            )
        })?;
        if let Some(index) = crate::object_document::properties::catalog::vertex_index(property) {
            let retained = Self::retained_mesh_source(document, self.target());
            match Self::vertex_count(document, self.target()) {
                Some(count)
                    if index < count
                        || self.properties().iter().any(|r| r.property() == property) => {}
                None if retained.is_some_and(|holder| {
                    holder
                        .properties()
                        .iter()
                        .any(|record| record.property() == property)
                }) => {}
                _ => return None,
            }
            metadata.unit =
                if retained.is_some() || Self::bound_mesh(document, self.target()).is_some() {
                    "%"
                } else {
                    "px"
                };
        }
        Some(metadata)
    }
}

pub(super) fn has_vertex_source(
    items: Option<&ItemRecords>,
    meshes: Option<&ImageMeshStore>,
    records: &[ObjectRecord],
    target: &PropertyHolderTarget,
) -> bool {
    mesh(items, meshes, target).is_some() || path_vertices(records, target).is_some()
}
