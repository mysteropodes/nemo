/* #2358: the JS lane of query.document.object.tween.arcs, the motion-arc pairs native-tween-arcs.js draws. The desktop UI
 * sends every read through the public application adapter (native-application.js), which refuses an operation no lane
 * admits: without this lane the arc read never left the page, so the Select tool showed no arc. It rides the rig lane
 * (native-object-rig-contract.js compose), which carries tween.arc. Pure validation with the interface of the other lanes
 * (admitted, requiresRevision, payload, result, correlate, paths, byte limits, compose); it mirrors the transport declaration
 * (native-transport-v2/native-object-tween-arcs.json) and nemo-mcp arcs_result. A pinned read: no expectedRevision; the page
 * answers the request's own (atRevision, documentSnapshotId). */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeTweenArcsContract = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var READ = 'query.document.object.tween.arcs', MAX_FRAME = 4294967295, MAX_PAGE = 4, MAX_IDS = 128, MAX_CURSOR = 4096;
  var IDENTIFIER = /^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/;
  var has = function (value, key) { return Object.prototype.hasOwnProperty.call(value, key); };
  function fail(message) { throw new TypeError('Invalid native tween arc read: ' + message); }
  function bytes(text) { return typeof TextEncoder === 'function' ? new TextEncoder().encode(text).length : unescape(encodeURIComponent(text)).length; }
  function exact(value, keys, label) {
    if (!value || typeof value !== 'object' || Array.isArray(value) || [Object.prototype, null].indexOf(Object.getPrototypeOf(value)) < 0) fail(label + ' must be a plain object');
    if (Object.keys(value).length !== keys.length || !keys.every(function (key) { return has(value, key); })) fail(label + ' has missing or unknown fields');
    return value;
  }
  function integer(value, min, max, label) { if (!Number.isSafeInteger(value) || value < min || value > max) fail(label + ' is out of range'); }
  function text(value, max, label) { if (typeof value !== 'string' || !value.length || bytes(value) > max) fail(label + ' is not a bounded string'); }
  function point(value, label) {
    if (!Array.isArray(value) || value.length !== 2 || !value.every(function (v) { return typeof v === 'number' && Number.isFinite(v); })) fail(label + ' is not a finite point');
  }
  function payload(operation, value) {
    if (operation !== READ) fail('operation is not declared');
    exact(value, ['atRevision', 'documentSnapshotId', 'contextId', 'layerUid', 'frame', 'strokeIds', 'cursor'], 'payload');
    integer(value.atRevision, 0, Number.MAX_SAFE_INTEGER, 'atRevision');
    if (typeof value.documentSnapshotId !== 'string' || !IDENTIFIER.test(value.documentSnapshotId)) fail('documentSnapshotId is invalid');
    text(value.contextId, 128, 'contextId'); text(value.layerUid, 255, 'layerUid');
    integer(value.frame, 0, MAX_FRAME, 'frame'); integer(value.cursor, 0, MAX_CURSOR, 'cursor');
    if (!Array.isArray(value.strokeIds) || value.strokeIds.length > MAX_IDS) fail('strokeIds has an invalid length');
    value.strokeIds.forEach(function (id, i) { text(id, 255, 'strokeIds[' + i + ']'); });
  }
  // One page: at most four pairs; no span means no pairs; a next cursor only moves forward and stays below the total.
  function result(operation, value, request) {
    if (operation !== READ) fail('operation is not declared');
    exact(value, ['atRevision', 'documentSnapshotId', 'from', 'to', 'total', 'items', 'nextCursor'], 'result');
    integer(value.atRevision, 0, Number.MAX_SAFE_INTEGER, 'atRevision');
    if (typeof value.documentSnapshotId !== 'string' || !IDENTIFIER.test(value.documentSnapshotId)) fail('documentSnapshotId is invalid');
    integer(value.total, 0, Number.MAX_SAFE_INTEGER, 'total');
    if (value.from === null || value.to === null) {
      if (value.from !== null || value.to !== null || value.total !== 0) fail('a missing span carries pairs');
    } else {
      integer(value.from, 0, MAX_FRAME, 'from'); integer(value.to, 0, MAX_FRAME, 'to');
      if (!(value.from < value.to)) fail('the span is empty');
    }
    if (!Array.isArray(value.items) || value.items.length > MAX_PAGE) fail('items has an invalid length');
    value.items.forEach(function (item, i) {
      exact(item, ['matchIndex', 'aStrokeId', 'bStrokeId', 'a', 'b', 'out', 'in'], 'items[' + i + ']');
      integer(item.matchIndex, -MAX_CURSOR, MAX_CURSOR, 'matchIndex');
      if (typeof item.aStrokeId !== 'string' || typeof item.bStrokeId !== 'string') fail('a pair stroke id is not a string');
      ['a', 'b', 'out', 'in'].forEach(function (key) { point(item[key], key); });
    });
    var cursor = request ? request.cursor : 0;
    if (value.nextCursor !== null) {
      integer(value.nextCursor, 1, Number.MAX_SAFE_INTEGER, 'nextCursor');
      if (!(value.nextCursor > cursor && value.nextCursor < value.total)) fail('nextCursor does not move forward');
    }
  }
  function correlate(request, response) {
    if (response.requestId !== request.requestId || response.instanceId !== request.instanceId) fail('response owner mismatch');
    var replaced = !response.ok && response.error && response.error.code === 'wrong_document';
    if (response.documentId !== request.documentId && !replaced) fail('response document mismatch');
    if (!response.ok) return;
    var p = request.payload, r = response.result;
    result(READ, r, p);
    if (r.atRevision !== p.atRevision || r.documentSnapshotId !== p.documentSnapshotId || response.contentRevision !== p.atRevision) fail('pin mismatch');
  }
  function admitted(operation) { return operation === READ; }
  // Layer and stroke ids are authored identities, compared as text only (a data: or blob: prefix is no resource).
  var OPAQUE = Object.freeze({ has: function (at) {
    return at === 'payload.layerUid' || /^payload\.strokeIds\.\d+$/.test(at) || /^result\.items\.\d+\.[ab]StrokeId$/.test(at);
  } });
  function paths(operation) { return admitted(operation) ? OPAQUE : null; }
  function compose(base) {
    if (!base) return api;
    function pick(operation) { return admitted(operation) ? api : base; }
    return Object.freeze(Object.assign({}, base, {
      admitted: function (operation) { return admitted(operation) || base.admitted(operation); },
      requiresRevision: function (operation) { return !admitted(operation) && base.requiresRevision(operation); },
      requestByteLimit: function (operation) { return admitted(operation) ? 4096 : base.requestByteLimit ? base.requestByteLimit(operation) : 4096; },
      responseByteLimit: function (operation) { return admitted(operation) ? 4096 : base.responseByteLimit ? base.responseByteLimit(operation) : 4096; },
      payload: function (operation, value, envelope) { return pick(operation).payload(operation, value, envelope); },
      result: function (operation, value) { return pick(operation).result(operation, value); },
      correlate: function (request, response) { return pick(request.operation).correlate(request, response); },
      paths: function (operation) { return pick(operation).paths(operation); }
    }));
  }
  var api = Object.freeze({ READ: READ, admitted: admitted, requiresRevision: function () { return false; }, payload: payload, result: result,
    correlate: correlate, paths: paths, compose: compose, requestByteLimit: function () { return 4096; }, responseByteLimit: function () { return 4096; } });
  return api;
}));
