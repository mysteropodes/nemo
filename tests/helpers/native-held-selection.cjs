'use strict';
// The engine's side of a held selection (`HeldSelections` in native_object_preview_route.rs): the steps are kept from the request that carries them, and
// every request is completed with its matrices, so a test compares the whole command the engine evaluates.
module.exports = function heldSelections() {
  let kept = null;
  return {
    forget() { kept = null; },
    complete(edit) {
      const over = edit.selection;
      if (!over) return edit;
      if (edit.payload) kept = { key: over.key, payload: JSON.parse(JSON.stringify(edit.payload)) };
      if (!kept || kept.key !== over.key) throw Object.assign(new Error('the held selection must be sent again'), { code: 'held_selection_missing' });
      const payload = JSON.parse(JSON.stringify(kept.payload));
      (payload.ops || payload.steps).forEach((step) => { const at = step.reshape || step; at.matrix = over.matrices[at.matrix[0]]; });
      return { operation: edit.operation, payload };
    },
  };
};
