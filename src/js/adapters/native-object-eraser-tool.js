/* Native Eraser (B-eraser-tool). On a native object project the Paper layer holds no live items, so eraser-bridge.js's eraseAtPoint bit nothing and the
 * pointer was swallowed in silence. This adapter drives the native owner instead, one pointer gesture at a time (tools.js @1065e9d8 eraser branches):
 *   press   pushUndo + ensureKeyframe, then the first bite is a circle of radius state.eraserSize/2 (the pen's pressure scales it, eraseRadiusFor)
 *   drag    the capsule swept from sample to sample (buildEraserCapsule), the stabilizer's moving average first (stabilizeErasePoint); the hit is the
 *           top-most item under the point - an exact hit before a max(8, radius)/zoom tolerance one (eraseAt) - resampled every eraserSize/4
 *   Alt     drag resizes the eraser (native-object-draw-resize.js with the eraser's own target); no write
 * To follow the pointer, each cut takes EVERY sample received since the last one (native-eraser-sweep.js plans one `object.boolean.erase` per record, through
 * the existing group intent: the engine subtracts, splits islands, keys a held cell), sends them as one queue action and repaints once. The first cut of a
 * gesture adds the undo entry and the next ones send `joinHistory`: ONE undo/redo step per drag, the baseline's single pushUndo. Hits are read from the
 * presented layer (NemoSelectCanvasIntent.layerPaths); after a cut only the records it touched are read again (`carry`). A change of document, frame, layer
 * or tool under the gesture (an undo, a scrub) ends it with no further write. There is no Paper/WASM writer to fall back to. */
(function (root, factory) {
  var node = typeof module === 'object' && module.exports;
  var api = factory(node ? require('./native-object-draw-resize.js') : root.NemoNativeDrawResize, node ? require('./native-eraser-sweep.js') : root.NemoNativeEraserSweep);
  if (node) module.exports = api; else root.NemoNativeObjectEraserTool = api;
}(typeof globalThis === 'object' ? globalThis : this, function (Resize, Sweep) {
  'use strict';
  var SVG = 'http://www.w3.org/2000/svg', PINS = ['instanceId', 'documentId', 'lifecycleGeneration', 'contentRevision', 'documentSnapshotId'];
  var RING = { fill: 'rgba(255,255,255,0.122)', stroke: 'rgba(74,158,255,0.902)' }; // engine-bridge buildEraserCursorItems
  var VECTOR = { plain: 1, ribbon: 1, fill: 1, shape: 1, brush: 1, mask: 1 };
  // eraser-bridge.js @1065e9d8 has no mode check: it bites in Animation 2D and in Motion (the hit's presented matrix carries the layer's Motion into the record's own space, feedback #135).
  var MODES = { anim2d: 1, motion: 1 };
  function same(a, b) { return !!a && !!b && PINS.every(function (k) { return a[k] === b[k]; }); }
  function fail(message) { throw new Error(message); }
  function consume(e) { if (e && e.stopImmediatePropagation) e.stopImmediatePropagation(); if (e && e.preventDefault) e.preventDefault(); }
  function create(root, ports) {
    var Mapping = ports.mapping, drag = null, chain = null, warm = null, ring = null, last = null, retired = false, lastToast = 0, lastPressure = null, settled = Promise.resolve({ status: 'idle' });
    function session() { return root.NemoNativeObjectProject && root.NemoNativeObjectProject.desktop(root); }
    function nativeMode() { try { var s = session(); return !!s && s.blocksLegacy(); } catch (_) { return true; } }
    function notice(text) { if (typeof root.showToast === 'function') root.showToast(text); }
    // eraser-bridge.js shows nothing twice within 1.5 s for the same refusal (canEditActiveLayer); so do the typed refusals here.
    function once(text) { var now = Date.now(); if (now - lastToast > 1500) { lastToast = now; notice(text); } }
    function stage(e) { var d = root.document; return e.target === d.getElementById('drawing-canvas') || e.target === d.getElementById('canvas-area'); }
    function contextId() { var c = root.NemoNativeComponentContext; return c ? c.contextId(root) : 'scene-root'; }
    function bounds(info) {
      var d = root.document, el = d.getElementById('drawing-canvas'), r = el && el.getBoundingClientRect(), html = d.documentElement;
      if (!r || ![r.left, r.top, r.width, r.height, info.canvasW, info.canvasH].every(Number.isFinite) || r.width <= 0 || r.height <= 0 || info.canvasW <= 0 || info.canvasH <= 0) fail('Native canvas presentation is unavailable.');
      if (html && html.classList && !html.classList.contains('nemo-native-underlay')) fail('Native canvas presentation is unavailable.');
      return { left: r.left, top: r.top, width: r.width, height: r.height };
    }
    // CSS pixels per document unit as presented (the baseline's view.zoom); null when the presentation is not uniform.
    function scaleOf(t) {
      var m = Mapping.transform({ presentation: t.presentation }, false), kx = t.bounds.width / t.pin.canvasW, ky = t.bounds.height / t.pin.canvasH;
      var a = m[0] * kx, b = m[1] * ky, c = m[2] * kx, d = m[3] * ky, det = a * d - b * c, scale = Math.sqrt(det);
      return det > 0 && Number.isFinite(scale) && Math.abs(a - d) <= scale / 1024 && Math.abs(b + c) <= scale / 1024 ? scale : null;
    }
    // The presented canvas, or null (with `onRefusal(reason)`) when it cannot be proven right now.
    function view(onRefusal) {
      var s = session(), pin = s && s.isActive() && s.info(), shown = pin && s.readPresentedObjectSession(onRefusal), st = root.state;
      if (!pin || !shown || !same(pin, shown) || !shown.presentation || shown.presentation.owner !== 'native' || shown.presentation.status !== 'presented' ||
          !Mapping.matchesView(root, shown.presentation) || !MODES[st.appMode] || st.playing) return null;
      var v = { s: s, pin: pin, presentation: shown.presentation }; v.bounds = bounds(pin); v.scale = scaleOf(v);
      if (!(v.scale > 0)) fail('Native canvas presentation is unavailable.');
      return v;
    }
    var sizer = Resize ? Resize.create(root, { Mapping: Mapping, session: session, bounds: bounds, scale: scaleOf, notice: notice, consume: consume, target: {
      key: 'eraserSize', field: 'p-erasersize', fill: RING.fill, stroke: RING.stroke, unavailable: 'Native eraser resize is unavailable.',
      size: function (start, x0, x) { return Math.max(2, start + (x - x0) * 0.5); }, toast: function (v) { return 'Taille de la gomme : ' + Math.round(v) + 'px'; } } }) : null;
    // eraseRadiusFor: the nominal radius, scaled by a pen's pressure (held across the gesture so a lift-off sample reads as the last pressure).
    function radiusFor(e) {
      var st = root.state, base = st.eraserSize / 2, p = null, force = root._stylus;
      if (e.pointerType === 'pen') p = typeof e.pressure === 'number' && e.pressure > 0 ? Math.min(1, e.pressure) : lastPressure;
      if (p == null && force && force.force > 0 && Date.now() - force.forceT < 250) p = force.force;
      if (p == null) return base;
      lastPressure = p;
      return base * (st.pressureMin / 100 + (st.pressureMax / 100 - st.pressureMin / 100) * p);
    }
    function showRing(v, e, radius) {
      var d = root.document, circle;
      if (!ring) {
        ring = d.createElementNS(SVG, 'svg'); circle = d.createElementNS(SVG, 'circle');
        ring.setAttribute('aria-hidden', 'true'); circle.setAttribute('fill', RING.fill); circle.setAttribute('stroke', RING.stroke); circle.setAttribute('stroke-width', '1');
        ring.appendChild(circle); d.body.appendChild(ring);
      }
      circle = ring.firstChild;
      Object.assign(ring.style, { position: 'fixed', pointerEvents: 'none', zIndex: '20', left: v.bounds.left + 'px', top: v.bounds.top + 'px', width: v.bounds.width + 'px', height: v.bounds.height + 'px' });
      ring.setAttribute('viewBox', '0 0 ' + v.bounds.width + ' ' + v.bounds.height);
      circle.setAttribute('cx', e.clientX - v.bounds.left); circle.setAttribute('cy', e.clientY - v.bounds.top); circle.setAttribute('r', radius * v.scale);
    }
    function hideRing() { if (ring) { ring.remove(); ring = null; } }
    function hover(e) { try { var v = view(); if (v) { last = v; showRing(v, e, radiusFor(e)); warmUp(v); } else if (last) showRing(last, e, radiusFor(e)); } catch (_) { /* a missing presentation shows no ring */ } }
    // tools.js editRefusalReason @1065e9d8, in its order (a component and a duplicator force-lock their layer, so they are said before "locked"), then the cases only native has.
    function refusal(layer, row) {
      var Stroke = root.NemoNativeObjectVectorStroke, st = root.state;
      if (row.symbolId || layer.kind === 'component') return 'Calque composant — double-clique dessus pour entrer dedans et dessiner';
      if (layer.hasDuplicator === true && !row._dupEditSource) return 'Calque duplicateur — « Modifier la forme source » (panneau Duplicator) pour éditer';
      if (layer.pathFxOversize === true || Stroke && typeof Stroke.hasActive === 'function' && Stroke.hasActive(layer.pathFx)) return 'Effets de tracé actifs — désactive-les (panneau Effets) pour redessiner dessus';
      if (layer.locked === true) return 'Calque verrouillé — déverrouille-le (cadenas) pour dessiner dessus';
      if (layer.visible === false) return 'Calque masqué — affiche-le pour y effacer';
      if (layer.threeD === true || row.threeD) return 'La gomme n’efface pas encore sur un calque 3D.';
      if ((layer.kind === 'video' || row.nativeVideo) && !st.maskMode) return 'Calque vidéo — dessine sur un calque normal au-dessus, ou active Masque pour masquer directement cette vidéo';
      if (layer.kind === 'montage' || row.montageId) return 'Calque montage — son contenu s’édite dans le StoryBoard';
      return null;
    }
    // The press needs no presentation: the first bite waits for one (`ready`), so a press right after the previous gesture's last bite is not lost.
    function open(e) {
      var s = session(), pin = s && s.isActive() && s.info(), st = root.state, row = st.layers && st.layers[st.activeLayerIdx], c = root.NemoNativeComponentContext;
      if (st.spaceDown || st.isPanning) return null;
      if (!pin) fail('La gomme est indisponible.');
      if (!MODES[st.appMode] || st.playing) fail('La gomme n\u2019est disponible qu\u2019en Animation 2D et en Motion, hors lecture.');
      var layer = row && (c && c.layerRows(root) || pin.layers).filter(function (l) { return l.layerUid === row.layerUid; })[0];
      if (!layer) fail('S\u00e9lectionne un calque de dessin.');
      var why = refusal(layer, row); if (why) fail(why);
      return { session: s, pointer: e.pointerId, layerIdx: st.activeLayerIdx, layerUid: layer.layerUid, context: contextId(), frame: st.currentFrame, id: null, rev: null, queue: [], points: [],
        stab: [], last: null, joined: false, misses: 0, cancelled: false, running: false, ended: false };
    }
    function holds(t) {
      var s = session(), st = root.state;
      return !retired && !t.cancelled && s === t.session && s.isActive() && s.blocksLegacy() && st.tool === 'eraser' && st.currentFrame === t.frame && st.activeLayerIdx === t.layerIdx && contextId() === t.context;
    }
    function cancel() { if (sizer) sizer.cancel(); if (drag) { var t = drag; drag = null; t.cancelled = true; t.queue.length = t.points.length = 0; release(t); } return { status: 'cancelled' }; }
    function release(t) { try { var el = root.document.getElementById('canvas-area') || root.document.getElementById('drawing-canvas'); if (el.releasePointerCapture) el.releasePointerCapture(t.pointer); } catch (_) { /* already released */ } }
    // stabilizeErasePoint: a moving average of the last 3 / 6 / 10 samples for Low / Medium / High (the higher modeler levels act as High).
    function stabilize(t, p) {
      var level = Math.min(3, root.state.stabilizer || 0);
      if (!level) { t.stab.length = 0; return p; }
      t.stab.push(p); while (t.stab.length > (level === 1 ? 3 : level === 2 ? 6 : 10)) t.stab.shift();
      return [t.stab.reduce(function (a, q) { return a + q[0]; }, 0) / t.stab.length, t.stab.reduce(function (a, q) { return a + q[1]; }, 0) / t.stab.length];
    }
    // The erases of one plan, one after the other in one queue action: the pin moves with each receipt and the project is reconciled once.
    async function commit(t, layers, cuts) {
      var Group = root.NemoNativeObjectGroupIntent, Component = root.NemoNativeObjectComponentIntent, Contract = root.NemoNativeObjectEditContract;
      if (!Group || !Component || !Contract || typeof Component.portsFromSession !== 'function') fail('Native erase is unavailable.');
      var base = Component.portsFromSession(t.session), rev = t.rev;
      await base.batch(async function (submit) {
        var made = Group.createGroupIntent({ requestId: base.requestId, submit: submit, declared: function (op) { return Contract.admitted(op) && base.readDeclared() === true; },
          pin: function () { var pin = base.pin(); return pin && Object.assign({}, pin, { contentRevision: Math.max(pin.contentRevision, rev) }); } });
        for (var k = 0; k < cuts.length && !t.cancelled; k++) {
          var data = cuts[k].path.data, points = data.nativeMatrix ? Sweep.inRecord(cuts[k].ring, data.nativeMatrix) : cuts[k].ring;
          if (!points) continue;
          var input = { layerUid: layers.layerUid, contextId: t.context, frame: layers.frame, strokeId: data.strokeId, footprint: points };
          if (t.joined) input.joinHistory = true;
          var out = await made.booleanErase(input);
          if (out.ok && out.applied) { t.joined = true; follow(data.strokeId, rev, out.revision); rev = out.revision; }
          else if (!out.ok) outcome(t, out);
        }
      });
      t.rev = rev;
    }
    // The erases since the layer was last read, without a gap: the next read names them, so native lists again only the records they cut.
    function follow(strokeId, before, after) {
      if (!chain || chain.to !== before) { chain = null; return; }
      if (chain.strokeIds.indexOf(strokeId) < 0) chain.strokeIds.push(strokeId);
      chain.to = after;
    }
    async function readLayer(id, revision, layerIdx, wanted) {
      var frame = root.state.currentFrame, carry = chain && chain.id === id && chain.layerIdx === layerIdx && chain.frame === frame && chain.to === revision && chain.strokeIds.length ?
        { revision: chain.from, strokeIds: chain.strokeIds.slice() } : undefined;
      var layers = await root.NemoSelectCanvasIntent.layerPaths(root, wanted, false, layerIdx, carry);
      chain = layers ? { id: id, layerIdx: layerIdx, frame: frame, from: revision, to: revision, strokeIds: [] } : null;
      return layers;
    }
    function idOf(pin) { return pin.instanceId + '|' + pin.documentId + '|' + pin.lifecycleGeneration; }
    // The layer is listed while the pointer hovers (once per presentation), so the press does not wait for it.
    function warmUp(v) {
      var st = root.state, row = st.layers && st.layers[st.activeLayerIdx], key = row && [idOf(v.pin), v.pin.contentRevision, v.presentation.workId, v.presentation.viewGeneration, st.currentFrame, row.layerUid].join('|');
      if (!key || drag || warm && (warm.key === key || !warm.done)) return;
      var mine = warm = { key: key, done: false };
      mine.read = readLayer(idOf(v.pin), v.pin.contentRevision, st.activeLayerIdx, function () { return false; }).catch(function () { return null; }).then(function () { mine.done = true; });
    }
    // Caught up with the pointer: what the last cut changed is listed now, for the next sample (or press) and for the panels that follow the document.
    function prime(t) {
      ready(t).then(function (v) { return v && holds(t) && v.pin.contentRevision === t.rev ? readLayer(t.id, t.rev, t.layerIdx, function () { return false; }) : null; }).catch(function () { /* the next cut reads for itself */ });
    }
    // The gesture's own writes move the revision on: the presented canvas is the next one only once the session has caught up with the last bite.
    async function ready(t) {
      var W = root.NemoNativePresentationWait, read = function (why) {
        try { var v = view(why); return v && t.rev !== null && v.pin.contentRevision < t.rev ? null : v; } catch (_) { return null; } };
      if (!W) return read();
      var r = await W.await(root, { read: read, ready: function (v) { return !!v; }, holds: function () { return holds(t); }, notice: 'Le canevas est occupé — la gomme s’est arrêtée.' }, { tries: 128, ms: 8 });
      return r.ready ? r.value : null;
    }
    // One cut: every sample received so far, planned on the layer as it is now, committed as one action.
    async function cut(t) {
      var v = await ready(t);
      // An undo, a scrub or another edit ended the gesture: the document is not the one the last cut left. No further write.
      if (!v || !holds(t) || t.id && (t.id !== idOf(v.pin) || v.pin.contentRevision !== t.rev)) { t.cancelled = true; return; }
      t.id = idOf(v.pin); t.rev = v.pin.contentRevision; last = v;
      if (warm && !warm.done) await warm.read;
      t.queue.splice(0).forEach(function (sample) {
        var w = Mapping.point({ clientX: sample.x, clientY: sample.y }, { bounds: v.bounds, canvasW: v.pin.canvasW, canvasH: v.pin.canvasH, presentation: v.presentation });
        t.points.push({ p: stabilize(t, [w.x, w.y]), r: sample.r });
      });
      var reach = function (r) { return Math.max(8, r) / v.scale; }, box = [Infinity, Infinity, -Infinity, -Infinity];
      t.points.concat(t.last ? [{ p: t.last, r: t.points[0].r }] : []).forEach(function (s) {
        var far = s.r + reach(s.r); box = [Math.min(box[0], s.p[0] - far), Math.min(box[1], s.p[1] - far), Math.max(box[2], s.p[0] + far), Math.max(box[3], s.p[1] + far)]; });
      var layers = await readLayer(t.id, t.rev, t.layerIdx, function (item, b) {
        return !!VECTOR[item.role] && b[0] <= box[2] && b[2] >= box[0] && b[1] <= box[3] && b[3] >= box[1]; });
      if (!holds(t)) return;
      // Not readable this instant (another read holds the queue): the samples wait and are cut on the next round, never dropped.
      if (!layers) { if (++t.misses > 40) { t.cancelled = true; once('Le canevas est occupé — la gomme s’est arrêtée.'); } else await pause(8); return; }
      t.misses = 0;
      var Point = root.Point || root.paper.Point;
      var plan = Sweep.plan({ points: t.points, from: t.last, size: root.state.eraserSize, tolerance: reach, paths: layers.paths, at: function (p) { return new Point(p[0], p[1]); } });
      t.points.splice(0, plan.used); t.last = plan.last;
      if (plan.cuts.length) { await commit(t, layers, plan.cuts); await caughtUp(t); }
    }
    function pause(ms) { return new Promise(function (done) { (root.setTimeout || setTimeout)(done, ms); }); }
    // The next bite is pinned to the revision the last one produced: wait (bounded) for the session to report it.
    async function caughtUp(t) {
      for (var i = 0; i < 40; i++) {
        var pin = t.session.info();
        if (pin && pin.contentRevision >= t.rev) return;
        await pause(5);
      }
    }
    // A foreign change ends the gesture; a refusal of one shape (curved beyond the owner's limits, animated, too large) is said once and the sweep goes on.
    function outcome(t, out) {
      if (['stale_revision', 'wrong_document', 'wrong_instance', 'cancelled_before_dispatch', 'stale_selection'].indexOf(out.code) >= 0) { t.cancelled = true; return; }
      if (out.indeterminate) { t.cancelled = true; notice('La gomme n’a pas pu confirmer la dernière coupe.'); return; }
      once(out.code === 'request_too_large' ? 'La gomme est trop grande pour cette forme.' : 'La gomme ne peut pas couper cette forme.');
    }
    async function run(t, before) {
      t.running = true;
      try { await before; while ((t.queue.length || t.points.length) && !t.cancelled) await cut(t); if (t.joined) prime(t); }
      catch (error) { t.cancelled = true; once(error && error.message || 'La gomme est indisponible.'); }
      finally { t.running = false; }
      return { status: t.cancelled ? 'cancelled' : 'done' };
    }
    function push(t, e) {
      var events = typeof e.getCoalescedEvents === 'function' ? e.getCoalescedEvents() : null;
      (events && events.length ? events : [e]).forEach(function (s) { t.queue.push({ x: s.clientX, y: s.clientY, r: radiusFor(s) }); });
      if (!t.running) { var before = settled; settled = run(t, before); }
    }
    function handle(kind, e) {
      if (retired) return false;
      if (root.state.tool !== 'eraser') { hideRing(); if (drag) cancel(); return false; }
      if (!nativeMode()) return false;
      if (sizer && sizer.active()) return sizer.handle(kind, e);
      if (drag) {
        consume(e);
        if (e.pointerId !== drag.pointer) return true;
        if (kind === 'cancel') { cancel(); return true; }
        if (!holds(drag)) { cancel(); return true; }
        if (kind === 'move') { hover(e); push(drag, e); }
        if (kind === 'up') { var t = drag; drag = null; release(t); t.ended = true; }
        return true;
      }
      if (!stage(e)) return true;
      consume(e);
      if (kind === 'move') { hover(e); return true; }
      if (kind !== 'down' || e.button !== 0 || e.isPrimary === false || !Number.isSafeInteger(e.pointerId)) return true;
      if (e.altKey && sizer) return sizer.begin(e);
      try {
        lastPressure = null; drag = open(e);
        if (!drag) return true;
        var el = root.document.getElementById('canvas-area') || root.document.getElementById('drawing-canvas');
        if (el.setPointerCapture) try { el.setPointerCapture(e.pointerId); } catch (_) { /* a replayed press has no pointer left */ }
        hover(e); push(drag, e);
      } catch (error) { cancel(); notice(error.message || 'La gomme est indisponible.'); }
      return true;
    }
    return Object.freeze({ handle: handle, cancel: cancel, whenSettled: function () { return settled; }, isDragging: function () { return !!drag; }, ringElement: function () { return ring; },
      dispose: function () { retired = true; cancel(); hideRing(); } });
  }
  return Object.freeze({ create: create, capsule: Sweep.capsule, inRecord: Sweep.inRecord });
}));
