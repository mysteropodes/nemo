/* G44 (#2357): the JS lane of query.document.object.project.camera.read. The desktop admits only the aeScriptPage
 * selector it uses (the After Effects camera script, paged by UTF-8 byte cursor); settings and keyPage stay MCP-only.
 * contextId is scene-root or an entered component's id (that component's own camera, as the baseline exports it).
 * Pure validation: native owns the stored camera and builds the script. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeCameraContract = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var READ = 'query.document.object.project.camera.read';
  var SAFE = Number.MAX_SAFE_INTEGER;
  var has = function (value, key) { return Object.prototype.hasOwnProperty.call(value, key); };
  function fail() { throw new TypeError('Invalid native camera contract'); }
  function exact(value, required) {
    if (!value || typeof value !== 'object' || Array.isArray(value) ||
        ![Object.prototype, null].includes(Object.getPrototypeOf(value))) fail();
    var keys = Object.keys(value);
    if (keys.length !== required.length || required.some(function (key) { return !has(value, key); })) fail();
  }
  function integer(value, min, max) { if (!Number.isSafeInteger(value) || value < min || value > max) fail(); }
  function identifier(value) { if (typeof value !== 'string' || !/^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/.test(value)) fail(); }
  // A context is scene-root or a component symbol id (the engine's stored-id rule: non-blank, at most 255 bytes, no NUL).
  function context(value) { if (typeof value !== 'string' || !value.trim() || utf8(value) > 255 || value.indexOf('\0') >= 0) fail(); }
  function utf8(text) {
    var bytes = 0;
    for (var i = 0; i < text.length; i++) {
      var code = text.charCodeAt(i);
      if (code >= 0xD800 && code <= 0xDBFF) {
        var low = text.charCodeAt(++i);
        if (!(low >= 0xDC00 && low <= 0xDFFF)) fail();
        bytes += 4;
      } else if (code >= 0xDC00 && code <= 0xDFFF) fail();
      else bytes += code < 128 ? 1 : code < 2048 ? 2 : 3;
    }
    return bytes;
  }
  function payload(operation, value) {
    if (operation !== READ) fail();
    exact(value, ['atRevision', 'documentSnapshotId', 'contextId', 'selector']);
    integer(value.atRevision, 0, SAFE); identifier(value.documentSnapshotId); context(value.contextId);
    exact(value.selector, ['kind', 'cursor']);
    if (value.selector.kind !== 'aeScriptPage') fail();
    integer(value.selector.cursor, 0, SAFE);
  }
  function page(value) {
    if (value && value.kind === 'aeCameraScriptRefused') {
      exact(value, ['kind', 'reason']);
      if (value.reason !== 'noActiveCamera') fail();
      return;
    }
    exact(value, ['kind', 'keyCount', 'byteLength', 'cursor', 'text', 'nextCursor']);
    if (value.kind !== 'aeCameraScriptPage' || typeof value.text !== 'string' || !value.text) fail();
    integer(value.keyCount, 1, SAFE); integer(value.byteLength, 1, SAFE); integer(value.cursor, 0, SAFE);
    var end = value.cursor + utf8(value.text);
    if (!Number.isSafeInteger(end) || end > value.byteLength) fail();
    if (end < value.byteLength ? value.nextCursor !== end : value.nextCursor !== null) fail();
  }
  function result(operation, value) {
    if (operation !== READ) fail();
    exact(value, ['instanceId', 'documentId', 'atRevision', 'documentSnapshotId', 'contextId', 'result']);
    ['instanceId', 'documentId', 'documentSnapshotId'].forEach(function (key) { identifier(value[key]); });
    integer(value.atRevision, 0, SAFE); context(value.contextId);
    page(value.result);
  }
  function correlate(request, response) {
    if (typeof response.ok !== 'boolean') fail();
    integer(response.contentRevision, 0, SAFE);
    if (response.requestId !== request.requestId || response.instanceId !== request.instanceId) fail();
    var replaced = !response.ok && response.error && response.error.code === 'wrong_document';
    if (response.documentId !== request.documentId && !replaced) fail();
    if (!response.ok) return;
    result(request.operation, response.result);
    var p = request.payload, r = response.result;
    if (response.contentRevision !== p.atRevision || r.instanceId !== request.instanceId || r.documentId !== request.documentId ||
        r.atRevision !== p.atRevision || r.documentSnapshotId !== p.documentSnapshotId || r.contextId !== p.contextId) fail();
    if (r.result.kind === 'aeCameraScriptRefused' ? p.selector.cursor !== 0 : r.result.cursor !== p.selector.cursor) fail();
  }
  function admitted(operation) { return operation === READ; }
  // The script text is opaque content, never an identifier or resource reference.
  function paths(operation) { if (!admitted(operation)) return null; return { has: function (path) { return path === 'result.result.text'; } }; }
  function compose(base) {
    function pick(operation) { if (admitted(operation)) return api; if (!base) fail(); return base; }
    return Object.freeze({
      admitted: function (operation) { return admitted(operation) || !!base && base.admitted(operation); },
      requiresRevision: function (operation) { return admitted(operation) ? false : !!base && base.requiresRevision(operation); },
      requestByteLimit: function (operation) { return admitted(operation) ? 4096 : base && base.requestByteLimit ? base.requestByteLimit(operation) : 4096; },
      responseByteLimit: function (operation) { return admitted(operation) ? 4096 : base && base.responseByteLimit ? base.responseByteLimit(operation) : 4096; },
      payload: function (operation, value, envelope) { return pick(operation).payload(operation, value, envelope); },
      result: function (operation, value) { return pick(operation).result(operation, value); },
      correlate: function (request, response) { return pick(request.operation).correlate(request, response); },
      paths: function (operation) { return pick(operation).paths(operation); }
    });
  }
  var api = Object.freeze({ READ: READ, admitted: admitted, requiresRevision: function () { return false; },
    payload: payload, result: result, correlate: correlate, paths: paths, compose: compose, join: compose,
    requestByteLimit: function () { return 4096; }, responseByteLimit: function () { return 4096; } });
  return api;
}));
