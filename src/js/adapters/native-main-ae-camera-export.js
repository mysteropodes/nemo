/* After Effects camera (.jsx) script of a native project (#2357 G44). The stored camera and the script belong to
 * Project/Rust: the camera read's aeScriptPage selector answers the text the native kernel builds (byte-identical to
 * the baseline writer) for one pinned revision. This adapter only pages it in; the caller saves it exactly as the
 * baseline did. read() answers null while no native owner blocks, so the legacy writer runs exactly as before. Inside an
 * entered component the read names that component's context: the baseline exports the component's own camera there. */
(function (root, factory) {
  var api = factory(typeof module === 'object' && module.exports ? require('./native-camera-contract.js') : root.NemoNativeCameraContract);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeMainAeCameraExport = api;
}(typeof globalThis === 'object' ? globalThis : this, function (Contract) {
  'use strict';
  var PIN_FIELDS = ['instanceId', 'documentId', 'lifecycleGeneration', 'contentRevision', 'documentSnapshotId'];
  var UNAVAILABLE = 'After Effects camera export is not available for native projects yet.';
  var NO_ACTIVE_CAMERA = 'No active camera layer — nothing to export.'; // The baseline refusal (French there), keyed on its English sentence.
  // A native-only sentence is its own SM.t key (adapters/i18n-native-text.js); English without a table or row.
  function say(s) { try { var r = typeof SM === 'object' && SM && typeof SM.t === 'function' ? SM.t(s) : null; return typeof r === 'string' && r ? r : s; } catch (_) { return s; } }
  function refusal(error) { return { ok: false, unavailable: true, error: error }; }
  function fault(code) { var e = new Error('Native After Effects camera script is unavailable or unconfirmed'); e.code = code || 'unavailable'; return e; }
  function pin(info) { var r = {}; PIN_FIELDS.forEach(function (k) { r[k] = info[k]; }); return r; }
  function same(a, b) { return !!a && !!b && PIN_FIELDS.every(function (k) { return a[k] === b[k]; }); }
  function create(ports) {
    if (!Contract) throw new TypeError('Native camera contract is required');
    ['authority', 'currentSession'].forEach(function (key) {
      if (!ports || typeof ports[key] !== 'function') throw new TypeError('Native AE camera export requires ' + key);
    });
    async function pages(session, context, info, contextId) {
      var text = '', cursor = 0, keyCount = null, byteLength = null;
      for (;;) {
        var request = { apiVersion: 2, requestId: session.requestId('ae-camera-read'), instanceId: info.instanceId,
          documentId: info.documentId, operation: Contract.READ, payload: { atRevision: info.contentRevision,
            documentSnapshotId: info.documentSnapshotId, contextId: contextId, selector: { kind: 'aeScriptPage', cursor: cursor } } };
        Contract.payload(request.operation, request.payload);
        var reply = await context.dispatch(request);
        if (!reply || reply.apiVersion !== 2) throw fault();
        Contract.correlate(request, reply);
        if (!reply.ok) throw fault(reply.error && reply.error.code);
        var page = reply.result.result;
        if (page.kind === 'aeCameraScriptRefused') return { ok: false, error: say(NO_ACTIVE_CAMERA) };
        if (keyCount === null) { keyCount = page.keyCount; byteLength = page.byteLength; }
        if (page.keyCount !== keyCount || page.byteLength !== byteLength) throw fault();
        text += page.text;
        if (page.nextCursor === null) return { ok: true, script: text, keyCount: keyCount };
        cursor = page.nextCursor; // Strictly increasing (the contract checks it), so the chain ends.
      }
    }
    async function read() {
      if (!ports.authority()) return null;
      var session = ports.currentSession(), info = session && session.isActive() && session.info();
      if (!info || typeof session.runResourceQuery !== 'function' || typeof session.requestId !== 'function') return refusal(say(UNAVAILABLE));
      var pinned = pin(info);
      var answer = await session.runResourceQuery(async function (context) {
        var shown = context.readPresentedObjectSession();
        if (!shown || !shown.presentation || !same(shown.presentation, pinned)) return refusal(say(UNAVAILABLE));
        // The presented context: the scene (an unnamed context is the scene), or the entered component whose own camera
        // the baseline exports (enterSymbol swaps state.cameraKeys to sym.cameraKeys). The engine resolves the id.
        var contextId = shown.presentation.contextId === undefined ? 'scene-root' : shown.presentation.contextId;
        return pages(session, context, pinned, contextId);
      });
      if (ports.currentSession() !== session || !session.isActive() || !same(session.info(), pinned)) throw fault('stale_revision');
      return answer;
    }
    return Object.freeze({ read: read });
  }
  return Object.freeze({ create: create, NO_ACTIVE_CAMERA: NO_ACTIVE_CAMERA });
}));
