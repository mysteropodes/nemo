/* Select the content of all keys on a native object project (#2372, btn-ghost-select; baseline 1065e9d8 timeline.js selectGhostAll). The baseline turned
 * Ghost All on, switched to Select and selected the active layer's content of EVERY keyframe at once, so a move / scale / rotate / delete acted on all of
 * them together. Natively the selection is built from two existing reads at the presented revision: the presented layer's hit-test listing (the current
 * key: roles, linked fills, texture groups, record matrices) and the Ghost All ghosts view (every other key with content: each record's stored geometry
 * and stroke id). A record of another key is a transient never-inserted Paper path that names its own key (`nativeGhostFrame`, a stable target with that
 * authored frame); its role comes from the listing when the same stroke id is listed now (a copy key keeps its ids), an open path is a plain stroke,
 * and anything else (a closed record never listed now, a combined group, a texture stroke whose anchor is hidden) is shown but marked unresolved.
 * A transform (canvas drag, Transform fields, arrow keys, flip, align) and Delete of such a selection go out as ONE native `object.vector.batch`
 * (one revision, one undo entry) whose every step names the cell it edits; an unresolved record refuses the whole action before any write. Every
 * other Select action that sends a Labs vector batch (restyle, order, duplicate, group, smooth...) is refused by a guard on that route when its steps
 * do not each name a cell, so such a write never lands every record on the presented cell; an action that re-reads the presented frame first refuses
 * as stale. Actions on other routes are not covered by that guard. Not in Motion and not inside an entered component (typed notices). This module
 * holds no document state and has no fallback writer. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeGhostSelect = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var PINS = ['instanceId', 'documentId', 'lifecycleGeneration', 'contentRevision', 'documentSnapshotId'], MAX_STEPS = 64, MAX_BYTES = 60000, ID = [1, 0, 0, 1, 0, 0];
  var UNRESOLVED = 'Some items on other keys cannot be edited together on native projects yet.';
  var SPANS = 'This edit is not available for a selection that spans several keys on native projects yet.';
  function samePin(a, b) { return !!a && !!b && PINS.every(function (k) { return a[k] === b[k]; }); }
  // A native-only sentence is its own SM.t key (rows in adapters/i18n-native-select.js); English without a table or row.
  function say(root, s) { try { var r = root.SM && typeof root.SM.t === 'function' ? root.SM.t(s) : null; return typeof r === 'string' && r ? r : s; } catch (_) { return s; } }
  function notice(root, text) { if (typeof root.showToast === 'function') try { root.showToast(say(root, text)); } catch (_) { /* presentation only */ } }
  function intent(root) { return root.NemoSelectCanvasIntent || null; }
  function native(root) { var I = intent(root); try { return !!(I && I.objectProject(root)); } catch (_) { return false; } }
  function ghostOf(p) { return p && p.data && p.data.nativeGhostFrame !== undefined; }
  function holds(root, sel) { return (sel || []).some(ghostOf); }
  function keyOf(p) { return ghostOf(p) ? 'g|' + p.data.nativeGhostFrame + '|' + p.data.strokeId : 'c|' + p.data.strokeId; }
  function repaint(root) {
    var O = root.NemoNativeSelectOverlay;
    if (O && typeof O.show === 'function') O.show(root);
    if (typeof root.updateUI === 'function') root.updateUI();
    if (root.SMEngineBridge && typeof root.SMEngineBridge.renderNow === 'function') root.SMEngineBridge.renderNow();
  }
  // True while a multi-key selection is the one Select draws and acts on now (tool, frame, layer and revision unchanged since it was shown).
  function live(root) {
    var st = root.state, I = intent(root), O = root.NemoNativeSelectOverlay;
    if (!st || st.tool !== 'select' || !holds(root, root.selectedPaths) || !I || !O || typeof O.selectionContext !== 'function') return false;
    try { return O.selectionContext(root) === I.pickContext(root); } catch (_) { return false; }
  }
  // Why a multi-key selection cannot be built here, or null.
  function placeRefusal(root) {
    var st = root.state, I = intent(root);
    if (st && st.appMode === 'motion') return 'Selecting the content of all keys is not available in Motion on native projects yet.';
    if (I.heldId(root) !== 'scene-root') return 'Selecting the content of all keys is not available inside a component yet.';
    return null;
  }
  function apply(m, x, y, origin) { return [m[0] * x + m[2] * y + (origin ? m[4] : 0), m[1] * x + m[3] * y + (origin ? m[5] : 0)]; }
  // One ghost record (stored geometry: [x, y] or [x, y, inX, inY, outX, outY], handles relative) as a world-space Paper path under the layer pose P.
  function ghostPath(root, g, P) {
    var Path = root.Path || root.paper.Path;
    return new Path({ insert: false, closed: g.closed, segments: g.segments.map(function (s) {
      var h = s.length >= 6;
      return [apply(P, s[0], s[1], true), h ? apply(P, s[2], s[3], false) : [0, 0], h ? apply(P, s[4], s[5], false) : [0, 0]];
    }) });
  }
  // The whole multi-key content of the active layer at the presented revision, or { refusal } / null (a read that could not be made).
  async function read(root) {
    var I = intent(root), st = root.state, idx = st.activeLayerIdx, session = I.objectProject(root);
    var shown = I.presentedState(root) || await I.presentedSettled(root);
    if (!shown || !session || typeof session.readGhosts !== 'function') return null;
    var row = I.layerList(root, shown.pin)[idx];
    if (!row) return null;
    if (row.kind === 'component') return { refusal: root.SM && typeof root.SM.t === 'function' ? root.SM.t('hsGhostAllNotOnComponent') : 'Ghost All does not work on a component' };
    if (row.locked === true || row.visible === false) return { refusal: 'Show and unlock the layer to select the content of its keys.' };
    var layers, ghosts;
    try {
      layers = await I.layerPaths(root, null, false, idx);
      if (!layers) return null;
      ghosts = await session.readGhosts({ contextId: 'scene-root', frame: layers.frame, layerUid: layers.layerUid, onion: false, ghostAll: true, from: layers.frame,
        to: layers.frame, previousOpacity: 30, nextOpacity: 30, mode: 'tinted' }, layers.pin);
    } catch (_) { return null; }
    if (!ghosts || !samePin(ghosts.info, layers.pin)) return null;
    var listed = {}, P = Array.isArray(layers.layerMatrix) && layers.layerMatrix.length === 6 ? layers.layerMatrix.slice() : ID.slice();
    layers.items.forEach(function (item) { listed[item.stableTarget.strokeId] = item; });
    var fillOf = function (id) { var f = layers.items.find(function (i) { return i.role === 'fill' && i.owner === id; }); return f ? f.stableTarget.strokeId : null; };
    // The current key: the marquee's rule (a linked fill follows its ribbon, a texture dab its anchor).
    var current = layers.paths.filter(function (p) { return !(p.data.nativeRole === 'fill' && p.data.nativeOwner) && p.data.nativeBrush !== 'copy'; });
    var others = [], keys = 0;
    (ghosts.frames || []).forEach(function (frame) {
      if (!frame || frame.kind !== 'allKeys') return;
      var before = others.length;
      frame.paths.forEach(function (g) {
        var id = g.sourceId, known = listed[id], role = null;
        if (typeof id !== 'string' || !id || !Array.isArray(g.segments) || !g.segments.length) return;
        if (known && known.role === 'fill' && known.owner) return; // a linked fill goes with its ribbon
        // A texture dab goes with its anchor when the anchor is drawn on that key; a dab whose anchor is hidden there names nothing editable.
        if (known && known.brush === 'copy') { if (frame.paths.some(function (o) { var k = listed[o.sourceId]; return k && k.brush === 'anchor' && k.group === known.group; })) return; role = 'unresolved'; }
        if (!role) role = id.indexOf('ghost-combine:') === 0 ? 'unresolved' : known ? known.role : g.closed ? 'unresolved' : 'plain';
        var p = ghostPath(root, g, P), link = known && known.role === 'ribbon' ? fillOf(id) : null;
        p.strokeColor = [0, 0, 0]; p.strokeWidth = 1;
        p.data = { strokeId: id, nativeGhostFrame: frame.frame, nativeRole: role, nativeMatrix: P.slice(), nativeLayerIndex: idx, nativeLayerUid: layers.layerUid,
          nativeStyle: known ? known.style : null, nativeBrush: known ? known.brush : undefined, nativeGroup: known ? known.group : undefined,
          nativeStableTarget: { contextId: 'scene-root', layerUid: layers.layerUid, frameScope: { kind: 'authored', frame: frame.frame }, strokeId: id } };
        if (link) p.data.linkedFill = { data: { strokeId: link } };
        others.push(p);
      });
      if (others.length > before) keys++;
    });
    return { pin: layers.pin, frame: layers.frame, layerUid: layers.layerUid, current: current, others: others, keys: keys };
  }
  // The selection button (timeline.js selectGhostAll): true when it is this module's to answer (a native project), the selection following asynchronously.
  function handle(root) {
    if (!native(root)) return false;
    select(root).catch(function () { notice(root, 'Could not read the keys of this layer just now — try again.'); });
    return true;
  }
  async function select(root) {
    var st = root.state, why = placeRefusal(root);
    if (why) { notice(root, why); return 'refused'; }
    // Baseline: a component layer is refused before Ghost All changes (read() says the same once the presentation is readable).
    var I = intent(root), shown = I.presentedState(root), row = shown && I.layerList(root, shown.pin)[st.activeLayerIdx];
    if (row && row.kind === 'component') { notice(root, root.SM && typeof root.SM.t === 'function' ? root.SM.t('hsGhostAllNotOnComponent') : 'Ghost All does not work on a component'); return 'refused'; }
    // Baseline: the button turns Ghost All on itself (the ghosts are what is selected) and switches to Select.
    if (!st.ghostAllFrames) {
      st.ghostAllFrames = true;
      if (typeof root.renderOS === 'function') try { root.renderOS(); } catch (_) { /* presentation only */ }
      var b = root.document && typeof root.document.getElementById === 'function' ? root.document.getElementById('btn-ghost-all') : null;
      if (b && b.classList) b.classList.add('active');
    }
    if (st.tool !== 'select' && root.SM && typeof root.SM.setTool === 'function') root.SM.setTool('select');
    var r = await read(root);
    if (!r) { notice(root, 'Could not read the keys of this layer just now — try again.'); return 'unavailable'; }
    if (r.refusal) { notice(root, r.refusal); return 'refused'; }
    root.selectedPaths = r.current.concat(r.others);
    st.selectedStrokeIndices = [];
    root._layerActiveExplicit = false;
    repaint(root);
    var t = function (k, d) { var v = root.SM && typeof root.SM.t === 'function' ? root.SM.t(k) : null; return typeof v === 'string' && v !== k ? v : d; };
    if (typeof root.showToast === 'function') root.showToast(r.others.length + t('toastElementsOnSuffix', ' element(s) on ') + r.keys + t('toastKeyframeMoveTogetherSuffix', ' keyframe(s) — move/transform together'));
    return 'applied';
  }
  // Ghost All turned off (baseline clearGhostSelection): the records of the other keys leave the selection; the current key's stay selected.
  function clear(root) {
    if (!holds(root, root.selectedPaths)) return false;
    root.selectedPaths = root.selectedPaths.filter(function (p) { return !ghostOf(p); });
    if (root.state) root.state.selectedStrokeIndices = [];
    repaint(root);
    return true;
  }
  // Why an edit of the multi-key selection `sel` is refused before anything is read, or null.
  function editRefusal(root, sel) {
    return placeRefusal(root) || (sel.some(function (p) { return p.data.nativeRole === 'unresolved'; }) ? UNRESOLVED : null);
  }
  // The selection read again: every member of `sel` matched by key in a fresh read at the pin `pin` (null when the document moved on or one is gone).
  async function again(root, sel, pin) {
    var r = await read(root);
    if (!r || r.refusal || (pin && !samePin(r.pin, pin))) return null;
    var all = r.current.concat(r.others), byKey = {};
    all.forEach(function (p) { byKey[keyOf(p)] = p; });
    var fresh = sel.map(function (p) { return byKey[keyOf(p)] || null; });
    return fresh.every(Boolean) ? { read: r, paths: fresh } : null;
  }
  async function reselect(root, sel) {
    var keys = sel.map(keyOf), fresh = null;
    try { fresh = await again(root, sel, null); } catch (_) { fresh = null; }
    var now = root.selectedPaths || [];
    if (now.length !== keys.length || !now.every(function (p, at) { return p && p.data && keyOf(p) === keys[at]; })) return; // the user picked something else meanwhile
    root.selectedPaths = fresh ? fresh.paths : now.filter(function (p) { return !ghostOf(p); });
    if (root.state) root.state.selectedStrokeIndices = [];
  }
  function routeOf(root) { var L = root.NemoNativeObjectLabs; try { return L && typeof L.desktop === 'function' ? L.desktop(root) : null; } catch (_) { return null; } }
  // ONE batch of record-space transforms over every key of the selection (native-select-gesture.js commitMatrix delegates here for a multi-key selection).
  // `m` is a world affine or a function of the item (align / distribute); `o` as commitMatrix's. Resolves to 'applied' or the refusal (already said).
  async function commitMatrix(root, sel, m, o) {
    o = o || {};
    var I = intent(root), G = root.NemoNativeSelectGesture, gone = o.gone || 'The document changed during the drag — nothing was changed.';
    var why = editRefusal(root, sel);
    if (why) { notice(root, why); return 'refused'; }
    if (sel.length > MAX_STEPS) { notice(root, say(root, 'Too many items to transform at once ({max} at most).').split('{max}').join(MAX_STEPS)); return 'refused'; }
    var own = function (p) { return typeof m === 'function' ? m(p) : m; }, cur = sel.filter(function (p) { return !ghostOf(p); });
    var cannot = G && typeof G.unstorable === 'function' ? G.unstorable(root, cur, m) : null;
    if (cannot) { notice(root, cannot); return 'refused'; }
    if (o.stale && o.stale()) { notice(root, gone); return 'stale'; }
    var route = routeOf(root);
    if (!route || !I) { notice(root, 'Transforming is not available right now.'); return 'refused'; }
    var fresh = await again(root, sel, o.pin);
    if (!fresh) { notice(root, gone); return 'stale'; }
    var steps = [];
    try {
      fresh.paths.forEach(function (p, at) {
        var mm = own(sel[at]);
        if (mm) steps.push({ reshape: { stableTarget: p.data.nativeStableTarget, matrix: I.inRecordSpace(p.data.nativeMatrix, mm) }, frame: ghostOf(p) ? p.data.nativeGhostFrame : fresh.read.frame });
      });
    } catch (_) { notice(root, 'The transform could not be applied.'); return 'failed'; }
    if (!steps.length) return 'noop';
    if (JSON.stringify(steps).length > MAX_BYTES) { notice(root, 'Too much to transform at once — select fewer items.'); return 'refused'; }
    if (o.cancelled && o.cancelled()) return 'cancelled';
    if (o.release) o.release();
    var result;
    // #2371: a canvas drag takes over what another profile owns (select-bridge.js forkIfForeignOwner).
    var owner = o.reclaim ? { owner: 'reclaim' } : {};
    var options = Object.assign({ select: true }, owner);
    try {
      result = await route.batchStrokes(fresh.read.layerUid, fresh.read.frame, steps, options);
    } catch (_) {
      result = null;
    }
    if (!result || result.status !== 'applied') { notice(root, 'The transform could not be applied.'); return 'failed'; }
    await reselect(root, sel);
    return 'applied';
  }
  // ONE batch of deletes over every key of the selection (native-selection-delete.js delegates here): each record with its linked fill, in its own cell.
  async function remove(root, sel) {
    var why = editRefusal(root, sel), route = routeOf(root), I = intent(root);
    if (why) { notice(root, why); return 'refused'; }
    if (sel.length > MAX_STEPS / 2) { notice(root, say(root, 'Too many items to delete at once ({max} at most).').split('{max}').join(MAX_STEPS / 2)); return 'refused'; }
    if (!route || !I) { notice(root, 'Deleting is not available right now.'); return 'refused'; }
    var before = I.presentedState(root) || await I.presentedSettled(root), fresh = before && await again(root, sel, before.pin);
    if (!fresh) { notice(root, 'The document changed — nothing was deleted.'); return 'stale'; }
    var steps = [], seen = {};
    // The engine deletes the cell its stable target names; the step's `frame` repeats it only so the Labs route's guard (refuses) lets the batch through.
    var add = function (t, frame) {
      var k = t.frameScope.frame + '|' + t.strokeId;
      if (!seen[k]) { seen[k] = true; steps.push({ delete: t, frame: frame }); }
    };
    fresh.paths.forEach(function (p) {
      var t = p.data.nativeStableTarget, frame = ghostOf(p) ? p.data.nativeGhostFrame : fresh.read.frame, link = p.data.linkedFill && p.data.linkedFill.data && p.data.linkedFill.data.strokeId;
      add(t, frame);
      if (typeof link === 'string' && link && link !== t.strokeId) add(Object.assign({}, t, { strokeId: link }), frame);
    });
    if (steps.length > MAX_STEPS || JSON.stringify(steps).length > MAX_BYTES) { notice(root, 'Too much to delete at once — select fewer items.'); return 'refused'; }
    var result;
    try { result = await route.batchStrokes(fresh.read.layerUid, fresh.read.frame, steps, { select: true }); } catch (_) { result = null; }
    if (!result || result.status !== 'applied') { notice(root, 'The selection could not be deleted.'); return 'failed'; }
    root.selectedPaths = []; root.state.selectedStrokeIndices = [];
    repaint(root);
    return 'applied';
  }
  // The Labs batch route's guard (native-object-labs.js batchStrokes): while a multi-key selection is live, a batch whose steps do not each name the cell
  // they edit would land every record on the presented cell; it is refused with one stable sentence (said after the caller's own failure notice).
  function refuses(root, steps) {
    if (!live(root) || (Array.isArray(steps) && steps.length && steps.every(function (s) { return s && s.frame !== undefined; }))) return null;
    var later = typeof root.setTimeout === 'function' ? root.setTimeout.bind(root) : setTimeout;
    later(function () { notice(root, SPANS); }, 0);
    return Object.freeze({ status: 'unavailable', reason: 'multi_frame_selection' });
  }
  return Object.freeze({ handle: handle, select: select, clear: clear, holds: holds, live: live, commitMatrix: commitMatrix, remove: remove, refuses: refuses, read: read });
}));
