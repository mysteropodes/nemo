//! F12 per-message budgets, never a clipboard or lifetime-retention owner.
//! Copy's existing data ceiling counts serialized records and complete order arrays.
//! Full envelopes additionally reserve 256 bytes per cell (4096 cells) plus 4096
//! header bytes. Per-cell fixed JSON is <128 bytes at two u32 maxima. The remaining
//! >=524288 bytes cover record separators: each admitted native record is >64
//! bytes, hence at most65536 separators under the4MiB data ceiling. The final
//! 4096 reserve covers bounded outer/source identities and command/result fields.
//! Complete bytes are ALWAYS checked too; these reserves are not a global lift.
use serde::Serialize;
pub(crate) const DATA_BYTES: usize = 4 * 1024 * 1024;
pub(crate) const MESSAGE_BYTES: usize = DATA_BYTES + 4096 * 256 + 4096;
pub(crate) fn owns(operation: &str) -> bool {
    matches!(
        operation,
        "command.document.object.frames.clipboard.copy"
            | "command.document.object.frames.clipboard.cut"
            | "command.document.object.frames.clipboard.paste"
    )
}
/// The most shapes one command names: everything the presented listing can select (`object_subselect_view`). The baseline edits any selection.
pub(crate) const MAX_SELECTION: usize = 16_384;
/// The commands that name every shape of a selection, each in one request, one revision and one undo entry; the replies name them again and
/// the shape clipboard (`object.clipboard.*`) carries its detached clip inline. Request and reply use the message budget above: 16,384 steps
/// of a move at up to 256 bytes each. Every other operation keeps 4096.
pub(crate) fn selects(operation: &str) -> bool {
    matches!(
        operation,
        "command.document.object.vector.edit"
            | "command.document.object.selection.delete"
            | "command.document.object.selection.duplicate"
            | "command.document.object.clipboard.copy"
            | "command.document.object.clipboard.cut"
            | "command.document.object.clipboard.paste"
            | "command.document.object.group.create"
            | "command.document.object.group.ungroup"
            | "command.document.object.group.combine"
            | "command.document.object.boolean.apply"
    )
}
pub(crate) fn request_limit(operation: &str) -> usize {
    if owns(operation) || selects(operation) {
        MESSAGE_BYTES
    } else {
        4096
    }
}
pub(crate) fn response_limit(operation: &str) -> usize {
    if matches!(
        operation,
        "command.document.object.frames.clipboard.copy"
            | "command.document.object.frames.clipboard.cut"
    ) || selects(operation)
    {
        MESSAGE_BYTES
    } else {
        4096
    }
}
pub(crate) fn charge(total: &mut usize, value: &impl Serialize) -> bool {
    let Ok(bytes) = serde_json::to_vec(value) else {
        return false;
    };
    let Some(next) = total
        .checked_add(bytes.len())
        .filter(|next| *next <= DATA_BYTES)
    else {
        return false;
    };
    *total = next;
    true
}
