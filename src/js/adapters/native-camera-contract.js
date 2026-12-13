/* G44 (#2357): the JS lane of query.document.object.project.camera.read and command.document.object.project.camera.edit.
 * The read admits the aeScriptPage selector (the After Effects camera script, paged by UTF-8 byte cursor; contextId is
 * scene-root or an entered component's id, that component's own camera as the baseline exports it) and, for the scene, the
 * keyPage selector the camera panel reads; settings stays MCP-only. The edit is the closed scene camera writer (camera layer
 * and keys) with the shared project-settings receipt. Pure validation: native owns the stored camera and builds the script. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeCameraContract = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var READ = 'query.document.object.project.camera.read';
  var EDIT = 'command.document.object.project.camera.edit';
  var MAX_FRAME = 4294967295;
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
  function finite(value) { if (typeof value !== 'number' || !Number.isFinite(value)) fail(); }
  function numbers(value, length) { if (!Array.isArray(value) || value.length !== length) fail(); value.forEach(finite); }
  function ease(value) { numbers(value, 4); if (value[0] < 0 || value[0] > 1 || value[2] < 0 || value[2] > 1) fail(); }
  function loose(value, required, optional) {
    if (!value || typeof value !== 'object' || Array.isArray(value) || ![Object.prototype, null].includes(Object.getPrototypeOf(value))) fail();
    var allowed = required.concat(optional);
    if (required.some(function (key) { return !has(value, key); }) || Object.keys(value).some(function (key) { return allowed.indexOf(key) < 0; })) fail();
  }
  // The closed kinds of the scene camera writer; a frame is a whole frame (the engine checks it against the timeline).
  function action(value) {
    var kind = value && value.kind;
    if (kind === 'ensureCameraLayer' || kind === 'deleteCameraLayer') exact(value, ['kind']);
    else if (kind === 'toggleKey' || kind === 'removeCameraKey') { exact(value, ['kind', 'frame']); integer(value.frame, 0, MAX_FRAME); }
    else if (kind === 'setCameraEase') { exact(value, ['kind', 'frame', 'ease']); integer(value.frame, 0, MAX_FRAME); ease(value.ease); }
    else if (kind === 'setCameraKey') {
      loose(value, ['kind', 'frame'], ['x', 'y', 'w', 'rot', 'hOut', 'hIn', 'ease']); integer(value.frame, 0, MAX_FRAME);
      ['x', 'y', 'rot'].forEach(function (key) { if (has(value, key)) finite(value[key]); });
      if (has(value, 'w')) { finite(value.w); if (value.w <= 0) fail(); }
      if (has(value, 'hOut')) numbers(value.hOut, 2);
      if (has(value, 'hIn')) numbers(value.hIn, 2);
      if (has(value, 'ease')) ease(value.ease);
    } else fail();
    return Object.freeze(Object.assign({}, value));
  }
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
    if (operation === EDIT) {
      exact(value, ['command', 'action']);
      if (value.command !== 'object.project.camera.edit') fail();
      action(value.action);
      return;
    }
    if (operation !== READ) fail();
    exact(value, ['atRevision', 'documentSnapshotId', 'contextId', 'selector']);
    integer(value.atRevision, 0, SAFE); identifier(value.documentSnapshotId); context(value.contextId);
    if (value.selector && value.selector.kind === 'keyPage') {
      exact(value.selector, ['kind', 'cursor', 'limit']);
      if (value.contextId !== 'scene-root') fail();
      integer(value.selector.cursor, 0, SAFE); integer(value.selector.limit, 1, 16);
      return;
    }
    exact(value.selector, ['kind', 'cursor']);
    if (value.selector.kind !== 'aeScriptPage') fail();
    integer(value.selector.cursor, 0, SAFE);
  }
  function key(value, ordinal) {
    loose(value, ['ordinal', 'frame', 'x', 'y', 'w'], ['rot', 'hOut', 'hIn', 'ease']);
    if (value.ordinal !== ordinal) fail();
    ['frame', 'x', 'y', 'w'].forEach(function (k) { finite(value[k]); });
    if (has(value, 'rot')) finite(value.rot);
    if (has(value, 'hOut')) numbers(value.hOut, 2);
    if (has(value, 'hIn')) numbers(value.hIn, 2);
    if (has(value, 'ease')) numbers(value.ease, 4);
  }
  function keyPage(value, selector) {
    exact(value, ['kind', 'keysPresent', 'keyCount', 'cursor', 'items', 'nextCursor']);
    if (value.kind !== 'cameraKeyPage' || typeof value.keysPresent !== 'boolean' || !Array.isArray(value.items)) fail();
    integer(value.keyCount, 0, SAFE); integer(value.cursor, 0, SAFE);
    if (!value.keysPresent && value.keyCount !== 0) fail();
    var end = value.cursor + value.items.length;
    if (value.cursor !== selector.cursor || value.items.length > selector.limit || end > value.keyCount) fail();
    value.items.forEach(function (item, at) { key(item, value.cursor + at + 1); });
    if (end < value.keyCount ? !value.items.length || value.nextCursor !== end : value.nextCursor !== null) fail();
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
    if (operation === EDIT) {
      exact(value, ['applied', 'historyEntriesAdded']);
      if (typeof value.applied !== 'boolean' || value.historyEntriesAdded !== (value.applied ? 1 : 0)) fail();
      return;
    }
    if (operation !== READ) fail();
    exact(value, ['instanceId', 'documentId', 'atRevision', 'documentSnapshotId', 'contextId', 'result']);
    ['instanceId', 'documentId', 'documentSnapshotId'].forEach(function (key) { identifier(value[key]); });
    integer(value.atRevision, 0, SAFE); context(value.contextId);
    if (value.result && value.result.kind === 'cameraKeyPage') { if (value.contextId !== 'scene-root') fail(); return; }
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
    if (request.operation === EDIT) {
      if (response.contentRevision !== request.expectedRevision + (response.result.applied ? 1 : 0)) fail();
      return;
    }
    var p = request.payload, r = response.result;
    if (response.contentRevision !== p.atRevision || r.instanceId !== request.instanceId || r.documentId !== request.documentId ||
        r.atRevision !== p.atRevision || r.documentSnapshotId !== p.documentSnapshotId || r.contextId !== p.contextId) fail();
    if (p.selector.kind === 'keyPage') { if (r.result.kind !== 'cameraKeyPage') fail(); keyPage(r.result, p.selector); return; }
    if (r.result.kind === 'cameraKeyPage') fail();
    if (r.result.kind === 'aeCameraScriptRefused' ? p.selector.cursor !== 0 : r.result.cursor !== p.selector.cursor) fail();
  }
  function admitted(operation) { return operation === READ || operation === EDIT; }
  // The script text is opaque content, never an identifier or resource reference.
  function paths(operation) { if (!admitted(operation)) return null; return { has: function (path) { return path === 'result.result.text'; } }; }
  function compose(base) {
    function pick(operation) { if (admitted(operation)) return api; if (!base) fail(); return base; }
    return Object.freeze({
      admitted: function (operation) { return admitted(operation) || !!base && base.admitted(operation); },
      requiresRevision: function (operation) { return admitted(operation) ? operation === EDIT : !!base && base.requiresRevision(operation); },
      requestByteLimit: function (operation) { return admitted(operation) ? 4096 : base && base.requestByteLimit ? base.requestByteLimit(operation) : 4096; },
      responseByteLimit: function (operation) { return admitted(operation) ? 4096 : base && base.responseByteLimit ? base.responseByteLimit(operation) : 4096; },
      payload: function (operation, value, envelope) { return pick(operation).payload(operation, value, envelope); },
      result: function (operation, value) { return pick(operation).result(operation, value); },
      correlate: function (request, response) { return pick(request.operation).correlate(request, response); },
      paths: function (operation) { return pick(operation).paths(operation); }
    });
  }
  var api = Object.freeze({ READ: READ, EDIT: EDIT, action: action, admitted: admitted,
    requiresRevision: function (operation) { return operation === EDIT; },
    payload: payload, result: result, correlate: correlate, paths: paths, compose: compose, join: compose,
    requestByteLimit: function () { return 4096; }, responseByteLimit: function () { return 4096; } });
  return api;
}));
