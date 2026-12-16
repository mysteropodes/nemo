/* Motion layer markers on a native object project: add, rename, retime (drag) and remove, on the scene rows AND on the rows of an
 * entered component.
 * Baseline (origin/main src/js/markers.js): the Motion row menu adds a marker at the playhead (motion.js:7489 addLayerMarker); each
 * drawn layer marker renames on double-click or "Renommer le repère…" (renameMarker: m.name = v), retimes by drag (startDrag: the frame
 * follows the pointer clamped into the timeline, the list is sorted on release, one undo step) and is removed by "Supprimer le repère"
 * (removeMarker). Inside a component enterSymbol swaps state.layers for the component's layers, so all of it works there unchanged.
 * Native: each gesture is ONE declared request, object.layer.marker.add or object.layer.marker.edit (one revision, one history entry).
 * At the scene root it goes through the layer-row writes of the pinned session (native-layer-row-writes.js); inside an entered
 * component the same body carries the held context id and goes through the component command route (session.runComponentCommand).
 * A marker is addressed by its layer, its frame and its occurrence among the layer's markers on that frame, as the owner's range read
 * lists them, and an edit is pinned to the revision of the read the marker was drawn from: an intervening edit (another client's, say)
 * may have shifted that address onto another marker, so a newer revision is a typed stale_revision refusal and the row repaints.
 * The adapter holds no document state and has no fallback writer: a missing route or row is a typed refusal.
 * Resolves {ok, applied, code?}. */
(function (root, factory) {
  var api = factory(root);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeLayerMarkerUi = api;
}(typeof globalThis === 'object' ? globalThis : this, function (root) {
  'use strict';
  var P = 'command.document.object.';
  function refused(code) { return Object.freeze({ ok: false, applied: false, code: code }); }
  function context(host) { var c = host && host.NemoNativeComponentContext; return c && typeof c.presented === 'function' ? c : null; }
  // The component the workspace holds ({contextId, ...}), or null at the scene root. A context that cannot answer is not the scene.
  function held(host) { var c = context(host); try { return c ? c.presented(host) : null; } catch (_) { return { contextId: null }; } }
  function session(host) { try { var project = host.NemoNativeObjectProject; return project ? project.desktop(host) : null; } catch (_) { return null; } }
  function scene(host) { var ui = host && host.NemoNativeLayerRowUi; try { return ui && typeof ui.native === 'function' ? ui.native(host) : null; } catch (_) { return null; } }
  function sceneRows(host) { var b = scene(host), info = b && b.session.isActive() ? b.session.info() : null; return info && Array.isArray(info.layers) ? info.layers : []; }
  function componentRows(host) { var c = context(host); return (c && c.layers(host)) || []; }
  function guarded(run) {
    return Promise.resolve().then(run).then(function (r) { return Object.freeze({ ok: true, applied: !!(r && r.applied === true) }); },
      function (e) { return refused(e && typeof e.code === 'string' ? e.code : 'unavailable'); });
  }
  // The component route: the rig command round trip over session.runComponentCommand with the shared contract.
  // `revision`, when given, is the revision the request must apply at (checked at execution against the current pin).
  function componentSend(host, operation, body, revision) {
    var s = session(host), Command = host.NemoNativeObjectRigCommand, Contract = host.NemoNativeObjectRigContract;
    if (!s || typeof s.runComponentCommand !== 'function' || !Command || !Contract) return Promise.resolve(refused('unavailable'));
    var tx = Command.create(Object.freeze({ info: s.info, isActive: s.isActive, requestId: s.requestId, runResourceCommand: s.runComponentCommand.bind(s) }), 'layer-marker', Contract, 4096);
    return guarded(function () {
      return tx.execute(P + operation, function (pin) {
        if (revision !== undefined && pin.contentRevision !== revision) throw Command.fault('stale_revision', 'The marker was drawn from an older revision');
        return body;
      });
    });
  }

  // "Add a marker on this layer" of row `index` (the entered component's own row inside a component, else the scene row) at `frame`.
  function add(host, index, frame, name) {
    var at = frame == null ? host.state.currentFrame : frame, text = typeof name === 'string' ? name : '';
    if (!Number.isSafeInteger(at) || at < 0) return Promise.resolve(refused('invalid_request'));
    var here = held(host);
    if (here) {
      var row = componentRows(host)[index];
      if (!here.contextId || !row) return Promise.resolve(refused('stale_selection'));
      var body = { command: 'object.layer.marker.add', contextId: here.contextId, layerUid: row.layerUid, frame: at };
      if (text) body.name = text;
      return componentSend(host, 'layer.marker.add', body);
    }
    var b = scene(host), layer = sceneRows(host)[index];
    if (!b || !layer) return Promise.resolve(refused('unavailable'));
    return b.writes.addMarker(layer.layerUid, at, text);
  }

  // One drawn marker: `marker` = {layerUid, contextId (null at the scene root), frame, occurrence, revision (of the read it was drawn
  // from)}; `change` = {name} (rename),
  // {newFrame} (drag release) or {remove: true}. The marker must still be on a row of the context it was drawn in.
  function edit(host, marker, change) {
    var c = change || {}, m = marker || {};
    if (typeof m.layerUid !== 'string' || !Number.isSafeInteger(m.frame) || m.frame < 0 || !Number.isSafeInteger(m.revision)) return Promise.resolve(refused('invalid_request'));
    var body = { command: 'object.layer.marker.edit', layerUid: m.layerUid, frame: m.frame, edit: c.remove === true ? 'remove' : 'update' };
    if (Number.isSafeInteger(m.occurrence) && m.occurrence > 0) body.occurrence = m.occurrence;
    if (c.remove !== true) {
      if (typeof c.name === 'string') body.name = c.name;
      if (Number.isSafeInteger(c.newFrame) && c.newFrame >= 0) body.newFrame = c.newFrame;
      if (!('name' in body) && !('newFrame' in body)) return Promise.resolve(refused('invalid_request'));
    }
    var here = held(host), inside = here ? here.contextId : null;
    if ((m.contextId || null) !== (inside || null)) return Promise.resolve(refused('stale_selection'));
    if (here) {
      if (!componentRows(host).some(function (row) { return row.layerUid === m.layerUid; })) return Promise.resolve(refused('stale_selection'));
      body.contextId = here.contextId;
      return componentSend(host, 'layer.marker.edit', body, m.revision);
    }
    var b = scene(host);
    if (!b || typeof b.writes.editMarker !== 'function') return Promise.resolve(refused('unavailable'));
    return b.writes.editMarker(body, m.revision);
  }
  return Object.freeze({ add: add, edit: edit });
}));
