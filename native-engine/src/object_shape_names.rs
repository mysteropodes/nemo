//! Custom element names of one layer: the baseline `ld.shapeNames` (`src/js/shapes-panel.js`
//! `commitShapeRename`, `src/js/motion.js` `elementLabel`), keyed by the element's stable
//! stroke id. A stored name wins over the automatic "Shape N" / "Stroke N" / "Image N" label;
//! an element without one keeps the automatic label.
//!
//! The table is layer metadata, like the group table: it never changes geometry or paint.
//! As in the baseline, an entry outlives the element it names (deleting a shape leaves its
//! name behind, inert), so the codec admits names of ids the layer no longer holds. The
//! codec does require a JSON object of non-empty ids to non-empty names without control
//! characters, the bounds the rename command also enforces on its own input.
use crate::object_document::{FrameScopeKind, ObjectDocument, Presence};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A stroke id the rename command accepts (the group payload bound).
pub(crate) const MAX_SHAPE_ID_BYTES: usize = 128;
/// A name the rename command accepts (the group name bound).
pub(crate) const MAX_SHAPE_NAME_BYTES: usize = 256;

/// `strokeId -> name`, in id order on the wire.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(crate) struct ShapeNames(BTreeMap<String, String>);

/// Non-empty, bounded text without a control character.
pub(crate) fn shape_text_ok(text: &str, limit: usize) -> bool {
    !text.is_empty() && text.len() <= limit && !text.chars().any(char::is_control)
}

impl<'de> Deserialize<'de> for ShapeNames {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // A map decoder refuses an array, a scalar or null. The members are read as pairs so a
        // repeated id is refused instead of silently keeping the last one.
        let raw: Vec<(String, String)> = deserializer.deserialize_map(PairsVisitor)?;
        let mut names = BTreeMap::new();
        for (id, name) in raw {
            if !shape_text_ok(&id, MAX_SHAPE_ID_BYTES) {
                return Err(serde::de::Error::custom("shapeNames: invalid stroke id"));
            }
            if !shape_text_ok(&name, MAX_SHAPE_NAME_BYTES) {
                return Err(serde::de::Error::custom("shapeNames: invalid name"));
            }
            if names.insert(id, name).is_some() {
                return Err(serde::de::Error::custom("shapeNames: duplicate stroke id"));
            }
        }
        Ok(Self(names))
    }
}

struct PairsVisitor;
impl<'de> serde::de::Visitor<'de> for PairsVisitor {
    type Value = Vec<(String, String)>;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an object of stroke ids to names")
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut out = Vec::new();
        while let Some(pair) = map.next_entry::<String, String>()? {
            out.push(pair);
        }
        Ok(out)
    }
}

impl ShapeNames {
    /// The stored name of an element, if any.
    pub(crate) fn get(&self, stroke_id: &str) -> Option<&str> {
        self.0.get(stroke_id).map(String::as_str)
    }
}

/// Why a shape rename cannot be planned. The owner maps each one to a receipt code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ShapeRenameError {
    UnknownLayer,
    /// The layer is locked (or a duplicator's source), as a group rename refuses it.
    Locked,
    /// Neither a vector record nor a raster or text item of the layer and context has this id.
    UnknownElement,
}

impl ObjectDocument {
    /// The stored name of one element of a layer.
    pub(crate) fn shape_name(&self, layer_uid: &str, stroke_id: &str) -> Option<&str> {
        self.layers
            .iter()
            .find(|layer| layer.layer_uid == layer_uid)
            .and_then(|layer| layer.shape_names.value())
            .and_then(|names| names.get(stroke_id))
    }

    /// `commitShapeRename`: store `name` for the element. The second value is `false` when the
    /// element already had exactly this name (nothing to publish). The caller has bounded the text.
    pub(crate) fn with_shape_name(
        &self,
        layer_uid: &str,
        context_id: &str,
        stroke_id: &str,
        name: &str,
    ) -> Result<(ObjectDocument, bool), ShapeRenameError> {
        let index = self
            .layers
            .iter()
            .position(|layer| layer.layer_uid == layer_uid)
            .ok_or(ShapeRenameError::UnknownLayer)?;
        if self.layer_is_locked(layer_uid) {
            return Err(ShapeRenameError::Locked);
        }
        let owns = |target: &crate::object_document::ObjectTarget| {
            target.context_id == context_id
                && target.layer_uid == layer_uid
                && target.stroke_id == stroke_id
        };
        let vector = self.objects.iter().any(|record| {
            owns(&record.target) && record.target.frame_scope.kind == FrameScopeKind::Authored
        });
        let item = self
            .items
            .value()
            .is_some_and(|items| items.targets().any(owns));
        if !vector && !item {
            return Err(ShapeRenameError::UnknownElement);
        }
        if self.shape_name(layer_uid, stroke_id) == Some(name) {
            return Ok((self.clone(), false));
        }
        let mut next = self.clone();
        let layer = &mut next.layers[index];
        let mut names = layer.shape_names.value().cloned().unwrap_or_default();
        names.0.insert(stroke_id.to_string(), name.to_string());
        layer.shape_names = Presence::Present(names);
        Ok((next, true))
    }
}
