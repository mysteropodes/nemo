//! Layer lifecycle operations are single transactions in the existing object
//! history (F07, L02-F): one successful delete / duplicate / rename / reorder
//! is one undo entry and one monotonic revision; a plan that changes nothing
//! leaves presence, bytes, undo and redo untouched.
use crate::commands::PreparedLayerLifecycle;
use crate::history::object_history::{NativeObjectHistory, ObjectHistoryEntry};
use crate::request_receipts::DispatchErrorCode;
use crate::transaction::CompactResult;

const OP_LAYER_DELETE: &str = "command.document.object.layer.delete";
const OP_LAYER_DUPLICATE: &str = "command.document.object.layer.duplicate";
const OP_LAYER_RENAME: &str = "command.document.object.layer.rename";
const OP_LAYER_COLOR: &str = "command.document.object.layer.color.set";
const OP_LAYER_REORDER: &str = "command.document.object.layer.reorder";
const OP_LAYER_PARENT: &str = "command.document.object.layer.parent.set";
const OP_LAYER_TIME_LINK: &str = "command.document.object.layer.timeLink.set";
const OP_LAYER_FOLLOW_PATH: &str = "command.document.object.layer.followPath.set";
const OP_LAYER_FOLDER_REPARENT: &str = "command.document.object.layer.folder.reparent";
const OP_LAYER_RANGE_ARRANGE: &str = "command.document.object.layer.range.arrange";
const OP_LAYER_MARKER_ADD: &str = "command.document.object.layer.marker.add";
const OP_LAYER_MARKER_EDIT: &str = "command.document.object.layer.marker.edit";

impl NativeObjectHistory {
    pub(crate) fn prepare_layer_delete_json(
        &self,
        bytes: &[u8],
    ) -> Result<PreparedLayerLifecycle, DispatchErrorCode> {
        self.owner.prepare_layer_delete_json(bytes)
    }
    pub(crate) fn prepare_layer_duplicate_json(
        &self,
        bytes: &[u8],
    ) -> Result<PreparedLayerLifecycle, DispatchErrorCode> {
        self.owner.prepare_layer_duplicate_json(bytes)
    }
    pub(crate) fn prepare_layer_rename_json(
        &self,
        bytes: &[u8],
    ) -> Result<PreparedLayerLifecycle, DispatchErrorCode> {
        self.owner.prepare_layer_rename_json(bytes)
    }
    pub(crate) fn prepare_layer_color_json(
        &self,
        bytes: &[u8],
    ) -> Result<PreparedLayerLifecycle, DispatchErrorCode> {
        self.owner.prepare_layer_color_json(bytes)
    }
    pub(crate) fn prepare_layer_reorder_json(
        &self,
        bytes: &[u8],
    ) -> Result<PreparedLayerLifecycle, DispatchErrorCode> {
        self.owner.prepare_layer_reorder_json(bytes)
    }
    pub(crate) fn prepare_layer_parent_json(
        &self,
        bytes: &[u8],
    ) -> Result<PreparedLayerLifecycle, DispatchErrorCode> {
        self.owner.prepare_layer_parent_json(bytes)
    }
    pub(crate) fn prepare_layer_time_link_json(
        &self,
        bytes: &[u8],
    ) -> Result<PreparedLayerLifecycle, DispatchErrorCode> {
        self.owner.prepare_layer_time_link_json(bytes)
    }
    pub(crate) fn prepare_layer_follow_path_json(
        &self,
        bytes: &[u8],
    ) -> Result<PreparedLayerLifecycle, DispatchErrorCode> {
        self.owner.prepare_layer_follow_path_json(bytes)
    }
    pub(crate) fn commit_layer_lifecycle(
        &mut self,
        candidate: PreparedLayerLifecycle,
    ) -> Result<u64, DispatchErrorCode> {
        let before_revision = self.content_revision();
        let after_revision = self.owner.commit_layer_lifecycle(candidate)?;
        if after_revision != before_revision {
            self.undo.push(ObjectHistoryEntry {
                before_revision,
                after_revision,
            });
            self.redo.clear();
        }
        Ok(after_revision)
    }
    /// Operations the staged dispatcher routes here.
    pub(crate) fn layer_lifecycle_operation(operation: &str) -> bool {
        matches!(
            operation,
            OP_LAYER_DELETE
                | OP_LAYER_DUPLICATE
                | OP_LAYER_RENAME
                | OP_LAYER_COLOR
                | OP_LAYER_REORDER
                | OP_LAYER_PARENT
                | OP_LAYER_TIME_LINK
                | OP_LAYER_FOLLOW_PATH
                | OP_LAYER_FOLDER_REPARENT
                | OP_LAYER_RANGE_ARRANGE
                | OP_LAYER_MARKER_ADD
                | OP_LAYER_MARKER_EDIT
        )
    }
    /// Prepare and commit one lifecycle operation for the dispatcher, which has
    /// already checked the envelope, owner pins, cancellation, revision and
    /// request replay. A duplicate reports the identity it minted.
    pub(crate) fn dispatch_layer_lifecycle(
        &mut self,
        operation: &str,
        payload: &serde_json::Value,
    ) -> Result<CompactResult, (DispatchErrorCode, &'static str)> {
        let bytes = serde_json::to_vec(payload).map_err(|_| {
            (
                DispatchErrorCode::InvalidRequest,
                "Layer lifecycle payload is invalid.",
            )
        })?;
        let prepared = match operation {
            OP_LAYER_DELETE => self.prepare_layer_delete_json(&bytes),
            OP_LAYER_DUPLICATE => self.prepare_layer_duplicate_json(&bytes),
            OP_LAYER_RENAME => self.prepare_layer_rename_json(&bytes),
            OP_LAYER_COLOR => self.prepare_layer_color_json(&bytes),
            OP_LAYER_REORDER => self.prepare_layer_reorder_json(&bytes),
            OP_LAYER_PARENT => self.prepare_layer_parent_json(&bytes),
            OP_LAYER_TIME_LINK => self.prepare_layer_time_link_json(&bytes),
            OP_LAYER_FOLLOW_PATH => self.prepare_layer_follow_path_json(&bytes),
            OP_LAYER_FOLDER_REPARENT => self.owner.prepare_layer_folder_reparent_json(&bytes),
            OP_LAYER_RANGE_ARRANGE => self.owner.prepare_layer_range_arrange_json(&bytes),
            OP_LAYER_MARKER_ADD => self.owner.prepare_layer_marker_add_json(&bytes),
            OP_LAYER_MARKER_EDIT => self.owner.prepare_layer_marker_edit_json(&bytes),
            _ => Err(DispatchErrorCode::InvalidRequest),
        };
        let candidate = prepared.map_err(|code| {
            (
                code,
                "Layer lifecycle payload is invalid or target is absent.",
            )
        })?;
        let created = candidate.created().map(str::to_owned);
        let before = self.content_revision();
        let after = self
            .commit_layer_lifecycle(candidate)
            .map_err(|code| (code, "Layer lifecycle could not commit."))?;
        Ok(match created {
            Some(layer_uid) if after != before => CompactResult::LayerCreated { layer_uid },
            _ => CompactResult::Command {
                applied: after != before,
                history_entries_added: u64::from(after != before),
            },
        })
    }
}

#[cfg(test)]
#[path = "../tests/object_layer_delete_items.rs"]
mod object_layer_delete_items;
#[cfg(test)]
#[path = "../tests/object_layer_delete_components.rs"]
mod object_layer_delete_components;
#[cfg(test)]
#[path = "../tests/object_layer_delete_context_tables.rs"]
mod object_layer_delete_context_tables;
#[cfg(test)]
#[path = "../tests/object_layer_color_set.rs"]
mod object_layer_color_set;
#[cfg(test)]
#[path = "../tests/object_layer_baseline_policy.rs"]
mod object_layer_baseline_policy;
#[cfg(test)]
#[path = "../tests/object_layer_range_arrange.rs"]
mod object_layer_range_arrange;
#[cfg(test)]
#[path = "../tests/object_layer_marker_add.rs"]
mod object_layer_marker_add;
#[cfg(test)]
#[path = "../tests/object_layer_kind_create.rs"]
mod object_layer_kind_create;
#[cfg(all(test, feature = "export_job"))]
#[path = "../tests/object_layer_kind_render.rs"]
mod object_layer_kind_render;
#[cfg(test)]
#[path = "../tests/object_layer_folder_membership.rs"]
mod object_layer_folder_membership;
