/* Project-setting reads that survive an artwork edit. The guide, composition, palette, shadow, perspective, symmetry, workspace, comments and
 * custom-brush controllers each re-read their setting after EVERY document revision: about a dozen native round trips per eraser cut, on the queue the
 * next cut waits for. An erase only rewrites strokes, so those answers cannot have changed: they are answered again from the last native reply, re-pinned
 * to the revision that asks. Nothing is guessed: a revision is known only when a successful erase receipt of this very client led to it from a revision
 * whose answer is held; any other revision (undo, a setting edit, another client, another document) starts empty and is read from native. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeProjectReadMemo = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var ERASE = 'command.document.object.boolean.erase', LIMIT = 96;
  var READS = ['guide', 'composition', 'palette', 'shadow', 'perspective', 'symmetry', 'workspace', 'comments', 'customBrushPreset'].map(function (name) {
    return 'query.document.object.project.' + name + '.read'; });
  function copy(value) { return JSON.parse(JSON.stringify(value)); }
  function create() {
    var owner = null, revisions = [], replies = new Map();
    function ownerOf(request) { return request.instanceId + '|' + request.documentId; }
    function knows(request, revision) { return owner === ownerOf(request) && revisions.indexOf(revision) >= 0; }
    function keyOf(request) {
      var rest = Object.assign({}, request.payload); delete rest.atRevision; delete rest.documentSnapshotId;
      return request.operation + '|' + JSON.stringify(rest);
    }
    function settled(request, response) { return !!response && response.ok === true && response.requestId === request.requestId && response.instanceId === request.instanceId && response.documentId === request.documentId; }
    function hold(request, response) {
      var revision = request.payload.atRevision;
      if (!settled(request, response) || response.contentRevision !== revision || !response.result) return;
      if (!knows(request, revision)) { owner = ownerOf(request); revisions = [revision]; replies.clear(); }
      if (replies.size < LIMIT) replies.set(keyOf(request), copy(response.result));
    }
    // The erase receipt names both ends of the step: the revision it was pinned to and the one it left.
    function advance(request, response) {
      if (settled(request, response) && revisions[revisions.length - 1] === request.expectedRevision && knows(request, request.expectedRevision) &&
          response.contentRevision > request.expectedRevision) revisions.push(response.contentRevision);
    }
    function recall(request) {
      var held = request.payload && knows(request, request.payload.atRevision) ? replies.get(keyOf(request)) : undefined;
      if (held === undefined) return null;
      var result = copy(held);
      result.atRevision = request.payload.atRevision;
      if (Object.prototype.hasOwnProperty.call(result, 'documentSnapshotId')) result.documentSnapshotId = request.payload.documentSnapshotId;
      return { apiVersion: 2, requestId: request.requestId, instanceId: request.instanceId, documentId: request.documentId, contentRevision: request.payload.atRevision, ok: true, result: result };
    }
    // `send(request)` is the ordinary native dispatch; its answer is returned untouched.
    function dispatch(request, send) {
      var read = READS.indexOf(request.operation) >= 0, held = read ? recall(request) : null;
      if (held) return Promise.resolve(held);
      var response = send(request);
      if (!read && request.operation !== ERASE) return response;
      return Promise.resolve(response).then(function (value) { (read ? hold : advance)(request, value); return value; });
    }
    return Object.freeze({ dispatch: dispatch });
  }
  return Object.freeze({ create: create, READS: Object.freeze(READS) });
}));
