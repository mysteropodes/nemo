/* Receipt half of the L01-J native vector contract (native-object-vector-contract.js): the shape of a vector edit result and its
 * correlation with the request it answers (owner, document, revision, operation and the strokes it names). Pure validation over the
 * helpers the contract hands in; no state, no transport, no document writer. Mirrors nemo-mcp native_vector_contract.rs `result`.
 * #2372 adds `object.vector.recolour`, whose receipt names the first listed layer and counts the replaced colours (`recoloured`). */
(function (root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeObjectVectorReceipt = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  // h: the contract's own helpers and constants ({ OPS, VECTOR, exact, plain, oneOf, opaque, fail, has }).
  function create(h) {
    const { OPS, VECTOR, exact, plain, oneOf, opaque, fail, has } = h;
    function result(operation, value) {
      if (!OPS.has(operation)) fail('native vector operation is not declared');
      const edit = operation === VECTOR;
      const many = edit && plain(value) && (value.operation === 'createMany' || value.operation === 'batch');
      exact(value, edit ? ['applied', 'historyEntriesAdded', 'operation', 'strokeId'].concat(many ? ['strokeIds'] : []) : ['applied', 'historyEntriesAdded'], value.operation === 'batch' ? ['skippedSteps'] : value.operation === 'recolour' ? ['recoloured'] : [], 'vector edit result');
      if (typeof value.applied !== 'boolean' || value.historyEntriesAdded !== (value.applied ? 1 : 0)) fail('invalid vector edit disposition');
      if (edit) { oneOf(value.operation, ['create', 'createMany', 'replace', 'delete', 'mask.edit', 'batch', 'recolour'], 'result.operation'); opaque(value.strokeId, 'result.strokeId'); }
      // #2372 recolour: the count of replaced colours is its receipt's own member (0 exactly when nothing was replaced and no revision was made).
      if (value.operation === 'recolour' && !(Number.isSafeInteger(value.recoloured) && value.recoloured >= 0 && (value.recoloured > 0) === value.applied)) fail('result.recoloured must count the replaced colours');
      if (many) {
        if (!Array.isArray(value.strokeIds) || value.strokeIds.length < (value.operation === 'batch' ? 1 : 2)) fail('result.strokeIds must list every created stroke');
        value.strokeIds.forEach((id, at) => opaque(id, `result.strokeIds[${at}]`)); if (has(value, 'skippedSteps') && !(Number.isSafeInteger(value.skippedSteps) && value.skippedSteps >= 1 && value.skippedSteps < value.strokeIds.length)) fail('result.skippedSteps must count some, not all, steps');
      }
    }
    function correlate(request, response) {
      // Native refusals report the actual owner; no successful or unrelated reply gains this exception.
      if (OPS.has(request.operation) && response.ok === false && response.error && response.error.code === 'wrong_instance') return;
      if (response.instanceId !== request.instanceId) fail('vector response owner mismatch');
      const replaced = response.ok === false && response.error && response.error.code === 'wrong_document';
      if (response.documentId !== request.documentId && !replaced) fail('vector response document mismatch');
      if (!response.ok) return;
      if (response.contentRevision !== request.expectedRevision + (response.result.applied ? 1 : 0)) fail('vector receipt revision mismatch');
      if (request.operation !== VECTOR) return;
      const command = request.payload.command, ran = command.slice('object.vector.'.length);
      if (response.result.operation !== ran) fail('vector receipt operation mismatch');
      const stroke = response.result.strokeId;
      // A create reports the id the owner allocated; replace and delete report the stable target they named.
      const allocation = 'native-stroke:' + (request.expectedRevision + 1) + ':';
      const allocated = (id) => typeof id === 'string' && id.startsWith(allocation) && /^(0|[1-9][0-9]*)$/.test(id.slice(allocation.length));
      if (command === 'object.vector.batch') {
        // One id per step, in order: allocated for a create, the named target for a replace or delete.
        const ids = response.result.strokeIds, ops = request.payload.ops; if (has(response.result, 'skippedSteps') && request.payload.skipUnavailable !== true) fail('vector receipt skipped steps of an atomic batch');
        if (!(ids.length === ops.length && ids[0] === stroke && ops.every((op, at) => (['create', 'copy', 'clone'].includes(op.op) ? allocated(ids[at])
          : ids[at] === (op.op === 'replace' ? op.record.target.strokeId : op.stableTarget.strokeId))))) fail('vector receipt stroke mismatch');
        return;
      }
      // #2372 recolour: the receipt names the first listed layer.
      if (command === 'object.vector.recolour') { if (stroke !== request.payload.recolour.layerUids[0]) fail('vector receipt layer mismatch'); return; }
      if (command === 'object.vector.createMany') {
        const ids = response.result.strokeIds;
        if (!(response.result.applied === true && ids.length === request.payload.records.length && ids[0] === stroke &&
          ids.every(allocated) && new Set(ids).size === ids.length)) fail('vector receipt stroke mismatch');
        return;
      }
      if (command === 'object.vector.create' ? !(response.result.applied === true && allocated(stroke))
        : stroke !== (command === 'object.vector.replace' ? request.payload.record.target.strokeId : request.payload.stableTarget.strokeId)) fail('vector receipt stroke mismatch');
    }
    return Object.freeze({ result, correlate });
  }
  return Object.freeze({ create });
}));
