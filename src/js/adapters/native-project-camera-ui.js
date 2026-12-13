/* The project camera of a native project (#2804 parity slice: camera key). Baseline src/js/camera.js at 1065e9d8: the camera button
 * on a project without a camera layer turns the layer on and keys frame 0 with the whole canvas, then switches to the camera tool,
 * whose panel shows the key count and the Add/Remove key button for the current frame. Natively the stored camera is the engine's:
 * the button sends ensureCameraLayer and the panel button sends toggleKey (command.document.object.project.camera.edit, one revision
 * and one undo entry each, through the shared command round trip), and the panel reads the stored keys of the presented revision
 * (query.document.object.project.camera.read, keyPage). The camera tool of a native project is the stored-camera view
 * (native-object-project-desktop.js), so the panel shows while that view is on. Nothing is written to state.cameraKeys or
 * state.cameraLayerOn, there is no legacy fallback, and a refusal shows a notice and changes nothing. Inside an entered component
 * the scene camera is not the one shown, so these actions refuse there. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeProjectCameraUI = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var PIN = ['instanceId', 'documentId', 'lifecycleGeneration', 'contentRevision', 'documentSnapshotId'];
  var REFUSED = 'The key edit was refused.';
  var states = new WeakMap();

  function session(root) {
    try { var project = root.NemoNativeObjectProject; return project && typeof project.desktop === 'function' ? project.desktop(root) : null; } catch (_) { return null; }
  }
  function local(root) {
    var s = states.get(root);
    if (!s) { s = { pending: false, keys: null, loading: null }; states.set(root, s); }
    return s;
  }
  function pinKey(info) { return info ? PIN.map(function (key) { return String(info[key]); }).join('|') : null; }
  function notice(root) { try { if (typeof root.showToast === 'function') root.showToast(root.SM.t(REFUSED)); } catch (_) { /* presentation only */ } }
  function presented(owner) {
    try { var shown = owner && owner.readPresentedObjectSession(); return shown && shown.presentation || null; } catch (_) { return null; }
  }
  // The scene is presented (an entered component presents its own context id).
  function atScene(presentation) { return !!presentation && (presentation.contextId === undefined || presentation.contextId === 'scene-root'); }
  function diagnostic(root, code) {
    try { var desktop = root.NemoNativeObjectProjectDesktop; if (desktop) desktop.openDiagnostic(root, 'camera-control', code); } catch (_) { /* observation only */ }
  }
  function repaint(root) {
    try { var desktop = root.NemoNativeObjectProjectDesktop; if (desktop) desktop.renderCameraViewLock(root); } catch (_) { /* presentation only */ }
  }

  /** One camera edit: validated, sent once through the shared command round trip, reconciled. Never throws. */
  function edit(root, action) {
    var s = local(root), Contract = root.NemoNativeCameraContract, Command = root.NemoNativeObjectVectorCommand, owner = session(root), intent;
    if (s.pending || !Contract || !Command || !owner || typeof owner.runResourceCommand !== 'function' || !atScene(presented(owner))) {
      notice(root); return Promise.resolve(Object.freeze({ status: 'unavailable', applied: null }));
    }
    try { intent = Contract.action(action); } catch (_) {
      notice(root); return Promise.resolve(Object.freeze({ status: 'refused', applied: null, code: 'invalid_request' }));
    }
    s.pending = true;
    var tx = Command.create(Object.freeze({ info: owner.info, isActive: owner.isActive, requestId: owner.requestId,
      runResourceCommand: owner.runResourceCommand.bind(owner) }), 'camera-edit', Object.freeze({
      payload: Contract.payload, result: Contract.result, correlate: Contract.correlate,
      requestByteLimit: function () { return 4096; },
      bytes: function (text) { return typeof TextEncoder === 'function' ? new TextEncoder().encode(text).length : text.length; } }));
    var sent;
    try { sent = tx.execute(Contract.EDIT, function () { return { command: 'object.project.camera.edit', action: intent }; }); } catch (error) { sent = Promise.reject(error); }
    return Promise.resolve(sent).then(function (receipt) {
      return Object.freeze({ status: receipt.applied ? 'applied' : 'unchanged', applied: receipt.applied });
    }, function (error) {
      notice(root);
      return Object.freeze({ status: 'refused', applied: null, code: error && typeof error.code === 'string' ? error.code : 'unavailable' });
    }).then(function (done) { s.pending = false; s.keys = null; repaint(root); return done; });
  }

  /** The camera button on a project without a usable camera: create it, then show it (the baseline switched to the camera tool). */
  function createLayer(root) {
    return edit(root, { kind: 'ensureCameraLayer' }).then(function (done) {
      var owner = session(root);
      if (done.applied) {
        root.state.cameraView = true;
        try { owner.renderPreview(root.state.currentFrame); } catch (_) { /* the next paint presents it */ }
        repaint(root);
        diagnostic(root, 'selected-stored-camera');
      } else if (done.status !== 'unchanged') diagnostic(root, 'native-refused');
      return done;
    });
  }
  /** The panel's Add/Remove key button: a key on the current frame goes, otherwise the camera there is keyed. */
  function toggleKey(root) {
    var frame = root.state && root.state.currentFrame;
    return edit(root, { kind: 'toggleKey', frame: frame });
  }

  /** The stored keys of the presented revision (null while unread or unreadable); one paged read per revision. */
  function readKeys(root, info) {
    var s = local(root), owner = session(root), Contract = root.NemoNativeCameraContract, key = pinKey(info);
    if (s.keys && s.keys.key === key) return Promise.resolve(s.keys.items);
    if (s.loading && s.loading.key === key) return s.loading.promise;
    if (!owner || typeof owner.runResourceQuery !== 'function' || !Contract) return Promise.resolve(null);
    var promise = Promise.resolve().then(function () {
      return owner.runResourceQuery(async function (context) {
        var items = [], cursor = 0;
        for (;;) {
          var request = { apiVersion: 2, requestId: owner.requestId('camera-keys'), instanceId: info.instanceId, documentId: info.documentId,
            operation: Contract.READ, payload: { atRevision: info.contentRevision, documentSnapshotId: info.documentSnapshotId,
              contextId: 'scene-root', selector: { kind: 'keyPage', cursor: cursor, limit: 16 } } };
          Contract.payload(request.operation, request.payload);
          var reply = await context.dispatch(request);
          if (!reply || reply.apiVersion !== 2) throw new Error('Native camera keys are uncorrelated');
          Contract.correlate(request, reply);
          if (!reply.ok) throw new Error('Native camera keys are unavailable');
          var page = reply.result.result;
          items = items.concat(page.items);
          if (page.nextCursor === null) return items;
          cursor = page.nextCursor; // Strictly increasing (the contract checks it).
        }
      });
    }).then(function (items) {
      if (s.loading && s.loading.key === key) s.loading = null;
      s.keys = { key: key, items: Object.freeze(items.map(function (item) { return Object.freeze({ frame: item.frame }); })) };
      return s.keys.items;
    }, function () { if (s.loading && s.loading.key === key) s.loading = null; return null; });
    s.loading = { key: key, promise: promise };
    return promise;
  }

  /** The camera panel (#camera-sec) of a native project: shown while the stored-camera view is on, from the stored keys. */
  function renderPanel(root) {
    var doc = root.document, sec = doc && doc.getElementById('camera-sec');
    if (!sec) return false;
    var owner = session(root), presentation = presented(owner), info = null;
    try { info = owner && owner.isActive() ? owner.info() : null; } catch (_) { info = null; }
    var show = !!(info && atScene(presentation) && presentation.view && presentation.view.cameraAvailable === true && root.state.cameraView === true);
    sec.style.display = show ? '' : 'none';
    if (!show) return true;
    var s = local(root), key = pinKey(info), keys = s.keys && s.keys.key === key ? s.keys.items : null;
    var add = doc.getElementById('btn-cam-addkey'), text = doc.getElementById('cam-key-info'), ease = doc.getElementById('btn-cam-ease-edit');
    // The ease editor edits a live key object of state.cameraKeys; natively it has no route yet.
    if (ease) ease.disabled = true;
    if (!keys) {
      if (add) add.disabled = true;
      readKeys(root, info).then(function (items) { if (items) renderPanel(root); });
      return true;
    }
    var frame = root.state.currentFrame, onKey = keys.some(function (k) { return k.frame === frame; });
    if (add) { add.disabled = s.pending; add.textContent = root.SM.t(onKey ? 'camKeyRemove' : 'camKeyAdd').replace('{n}', frame + 1); }
    if (text) text.textContent = root.SM.t(keys.length === 1 ? 'camKeyCountOne' : 'camKeyCountOther').replace('{n}', keys.length);
    return true;
  }

  return Object.freeze({ edit: edit, createLayer: createLayer, toggleKey: toggleKey, readKeys: readKeys, renderPanel: renderPanel });
}));
