/* Native script rows (#2354, third to fifth increments): Layer.expression/setExpression, Layer.markers/addMarker, Layer.enableTimeRemap/
 * disableTimeRemap, addPivot, Layer.select, selection.setLayers and selection.clear, camera.keys, plus the typed reasons of the rows
 * that keep no native route.
 * Owner: Ilya/Claude clean-slate session. Fixture: tests/script-native-rows.test.cjs.
 * Reads come from the run's pinned read cache (script-native-reads.js) with this script's own queued writes applied locally, as the
 * baseline script read its own edits back (nemo-script.js @origin/main). Every write is queued and drained in order through the same
 * native entry the UI uses (script-native-writes.js), inside the run's single undo group:
 *   expression(p)          query.document.object.property.read expressionSource (and expressionState at the playhead for the error),
 *                          the reads of the Motion expression editor
 *   setExpression(p,c,e)   object.property.edit setExpression then setExpressionEnabled (the editor's code box and checkbox; a new
 *                          native expression starts disabled, the baseline stored enabled !== false), or removeExpression for ''/null
 *   markers()              query.document.object.layer.timing view 'range' (the layer's stored markers, as the range bar snaps to them)
 *   addMarker(f, name)     object.layer.marker.add (the baseline addLayerMarker; read back by markers() before the drain)
 *   enable/disableTimeRemap object.component.instance.set timeRemap (the instance playback write; component layers only)
 *   addPivot(name)         object.layer.kind.create kind null (the + menu's Null layer): it adopts the selected layers at the playhead
 *   select(), setLayers()  NemoNativeObjectProject.selectLayerUI, the layer row click. The baseline setLayers stored the list, then
 *                          called setActiveLayer(first), which reset _layerSel to that one layer: only the first layer ends selected
 *   selection.clear()      the same row click on the active layer at drain (ops.clear): the canvas stroke pick goes and the panel stops
 *                          showing the layer as an explicit row choice, as the baseline clearSel did; the list keeps the active row,
 *                          which is what the baseline's selection.layers() read back after it emptied _layerSel
 *   camera.keys()          query.document.object.project.camera.read keyPage (the camera panel's read), every page
 * Refused at the call, local model and queue untouched: an unknown property, an expression the native request cannot carry
 * (ops.expression.check, the transport adapter's own request validation) and a Null name or adoption list the kind contract refuses
 * (ops.kind.check). An empty layer selection has no native entry (the native list always keeps its active layer selected).
 * install(Layer, ctx) adds the Layer members and returns {selection, addPivot, camera};
 * ctx = {S, find, layers, queue, entry, need, fail, unavailable, here, pull, layerFor, prop, guard, handle, provisional, start, ports}.
 */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoScriptNativeRows = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var Q = 'query.document.object', O = 'command.document.object.';
  // The rows this module serves: declared operations, the ports.ops entry a write needs and the ports.reads port a read needs.
  // A `note` row is a presentation (an editor selection fact, no document write).
  var ROUTES = Object.freeze([
    { rows: ['Layer.expression'], read: Q + '.property.read', write: null, port: 'property' },
    { rows: ['Layer.setExpression'], read: null, write: O + 'property.edit', entry: 'expression' },
    { rows: ['Layer.markers'], read: Q + '.layer.timing', write: null, port: 'range' },
    { rows: ['addPivot'], read: null, write: O + 'layer.kind.create', entry: 'kind' },
    { rows: ['Layer.select', 'selection.setLayers'], note: 'editor layer selection (the layer row click); no document write', entry: 'select' },
    { rows: ['selection.clear'], note: 'editor selection: the active layer row click empties the canvas stroke pick; no document write', entry: 'clear' },
    { rows: ['camera.keys'], read: Q + '.project.camera.read', write: null, port: 'camera' },
    { rows: ['Layer.addMarker'], read: null, write: O + 'layer.marker.add', entry: 'layerMarker' },
    { rows: ['Layer.enableTimeRemap', 'Layer.disableTimeRemap'], read: null, write: O + 'component.instance.set', entry: 'timeRemap' },
  ].map(function (r) { return Object.freeze(r); }));
  // The rows without a native route, by reason.
  var UNAVAILABLE = Object.freeze({
    'no-native-layer-merge': ['Layer.mergeWith'], 'no-native-motion-blur': ['Layer.motionBlur'],
    // The selected paths are presented contours: no source point count (path effects add points) and no ribbon width profile.
    'no-native-stroke-selection': ['selection.strokes'],
    'no-native-stroke-profile': ['Layer.strokeProfile'], 'no-native-stroke-read': ['Layer.strokes'],
  });
  // The baseline evaluator's error texts (motion.js lastError) for the native diagnostics, through the app's own keys.
  var DIAG = { mustReturnNumber: ['exprErrorMustReturnNumber', 'The expression must return a number.'],
    mustReturnNumberOrXY: ['exprErrorMustReturnNumberOrXY', 'The expression must return a number or an [x, y] array.'],
    tooDeep: ['exprErrorTooDeep', 'Too many layer references chained together (do two layers point at each other?) — the value without the expression is used.'],
    timeout: ['exprErrorTimeout', 'This expression ran for too long and was switched off — check its loops.'] };

  function install(Layer, ctx) {
    var S = ctx.S, fail = ctx.fail, ports = ctx.ports, exprs = Object.create(null), marks = Object.create(null), picked = null, active = null;
    function utf8(t) { return typeof TextEncoder === 'function' ? new TextEncoder().encode(t).length : unescape(encodeURIComponent(t)).length; }
    function word(key, fallback) {
      var t = null;
      try { t = typeof ports.translate === 'function' ? ports.translate(key) : null; } catch (_) { t = null; }
      return typeof t === 'string' && t && t !== key ? t : fallback;
    }
    function errorText(d) {
      if (!d) return null;
      if (DIAG[d.kind]) return word(DIAG[d.kind][0], DIAG[d.kind][1]);
      return (d.kind === 'syntax' ? word('exprErrorSyntaxPrefix', 'Syntax error: ') : '') + String(d.message || '');
    }
    function exists(uid) { return ctx.layers().some(function (l) { return l.layerUid === uid; }); }
    function playhead() {
      var f = ctx.here();
      if (!Number.isInteger(f) || f < 0) throw fail('the playhead ' + f + ' is before the composition');
      return f;
    }

    // {code, enabled, error} or null: this run's own write, else the pinned source (and its diagnostic at the playhead).
    Layer.prototype.expression = function (p) {
      var row = S + 'Layer.expression'; ctx.need(row); ctx.prop(row, p);
      var uid = ctx.find(this.layerUid).layer.layerUid, key = uid + '\n' + p;
      if (key in exprs) return exprs[key] ? { code: exprs[key].code, enabled: exprs[key].enabled, error: null } : null;
      var real = ctx.layerFor(row, uid, 'property').layerUid, src = ctx.pull(row, { kind: 'expression', uid: real, prop: p });
      if (!src) return null;
      var d = ctx.pull(row, { kind: 'exprState', uid: real, prop: p, frame: ctx.here() });
      return { code: src.code, enabled: src.enabled, error: errorText(d) };
    };
    // '' or null removes, as the baseline deleted; otherwise the code then the enabled state the baseline stored (enabled !== false).
    Layer.prototype.setExpression = function (p, code, enabled) {
      var row = S + 'Layer.setExpression', op = ctx.entry(row, 'expression');
      ctx.prop(row, p);
      if (typeof op.check !== 'function') throw ctx.unavailable(row, 'native-entry-absent');
      var uid = ctx.find(this.layerUid).layer.layerUid, key = uid + '\n' + p;
      if (code === null || code === undefined || code === '') {
        ctx.queue.push({ kind: 'expression', uid: uid, property: p, action: { kind: 'removeExpression' } });
        exprs[key] = null;
        return this;
      }
      var text = String(code), on = enabled !== false, set = { kind: 'setExpression', code: text };
      try { op.check({ layerUid: uid, property: p, action: set }); }
      catch (e) { throw fail('the expression of ' + p + ' is too long for a native document (one edit request holds at most 4096 bytes)'); }
      ctx.queue.push({ kind: 'expression', uid: uid, property: p, action: set });
      ctx.queue.push({ kind: 'expression', uid: uid, property: p, action: { kind: 'setExpressionEnabled', enabled: on } });
      exprs[key] = { code: text, enabled: on };
      return this;
    };
    // The layer's markers ({frame, name, color}) as the range read gives them: in frame order, only those inside the composition, names
    // cut at 32 characters, and the stored colour (null without one, as the baseline `m.color || null`). The read leaves out a colour
    // equal to the layer's label at the run's pin (or the default without one), so that label is the colour. A list the read may have
    // cut short is refused (read-markers-truncated) rather than returned shortened.
    // The colour layer.marker.add stores on a layer: its label, or the baseline DEFAULT_COLOR without one (ld.color || DEFAULT_COLOR).
    function markerColor(layer) { return layer && typeof layer.color === 'string' && layer.color ? layer.color : '#e8b64c'; }
    Layer.prototype.markers = function () {
      var row = S + 'Layer.markers'; ctx.need(row);
      var uid = ctx.find(this.layerUid).layer.layerUid, real = ctx.layerFor(row, uid, 'range').layerUid;
      var pinned = ctx.start.layers.filter(function (l) { return l.layerUid === real; })[0], label = markerColor(pinned);
      var list = ctx.pull(row, { kind: 'layerMarkers', uid: real, frame: playhead() }).map(function (m) {
        return { frame: m.frame, name: m.name || '', color: m.color === undefined ? label : m.color || null };
      });
      // This run's own markers, as the baseline read its addMarker back: one per frame, a stored one at that frame kept.
      (marks[uid] || []).forEach(function (m) {
        if (!list.some(function (x) { return x.frame === m.frame; })) list.push({ frame: m.frame, name: Array.from(m.name).slice(0, 32).join(''), color: m.color });
      });
      return list.sort(function (a, b) { return a.frame - b.frame; });
    };
    // The baseline addLayerMarker (markers.js): the frame (the playhead when absent, `frame | 0`) clamped into the composition, the name
    // as given or '', and nothing added where the layer already has a marker. One layer.marker.add; the owner keeps one marker per frame
    // (an existing one makes the step an unchanged no-op) and colours the marker with the layer's label, as the baseline did.
    Layer.prototype.addMarker = function (frame, name) {
      var row = S + 'Layer.addMarker'; ctx.entry(row, 'layerMarker');
      var layer = ctx.find(this.layerUid).layer, uid = layer.layerUid, last = Math.max(0, ctx.start.totalFrames - 1);
      var color = markerColor(layer); // the colour the owner will store: the label as this run has it when the marker is queued
      var f = Math.max(0, Math.min(last, frame === null || frame === undefined ? playhead() : frame | 0)), text = String(name || '');
      if (utf8(text) > 1024) throw fail('a layer marker name holds at most 1024 bytes in a native document');
      ctx.queue.push({ kind: 'layerMarker', uid: uid, frame: f, name: text });
      var mine = marks[uid] || (marks[uid] = []);
      if (!mine.some(function (m) { return m.frame === f; })) mine.push({ frame: f, name: text, color: color });
      return this;
    };
    // Time Remap on a component layer, as the baseline enableTimeRemap: two linear keys from the instance's first frame at the layer's
    // in point to its last at the out point (resolved at the playhead), nothing when already remapped. Other layers are refused, as the
    // baseline script refused them; disableTimeRemap removes the track and, as the baseline, does nothing on a layer that is not one.
    function remap(layer, row, on) {
      ctx.entry(row, 'timeRemap');
      var l = ctx.find(layer.layerUid).layer;
      if (l.pending) throw ctx.unavailable(row, 'pending-layer');
      if (l.kind !== 'component') { if (on) throw fail('Time Remap applies to component layers only'); return layer; }
      ctx.queue.push(on ? { kind: 'timeRemap', uid: l.layerUid, on: true, frame: playhead() } : { kind: 'timeRemap', uid: l.layerUid, on: false });
      return layer;
    }
    Layer.prototype.enableTimeRemap = function () { return remap(this, S + 'Layer.enableTimeRemap', true); };
    Layer.prototype.disableTimeRemap = function () { return remap(this, S + 'Layer.disableTimeRemap', false); };

    function pick(uid) {
      ctx.queue.push({ kind: 'select', uid: uid });
      picked = [uid]; active = uid;
    }
    Layer.prototype.select = function () {
      var row = S + 'Layer.select'; ctx.entry(row, 'select');
      pick(ctx.find(this.layerUid).layer.layerUid);
      return this;
    };
    var selection = ctx.guard({
      // The script's own pick once it set one, else the editor's selection (the active layer when it is empty, as the baseline read it).
      layers: function () {
        ctx.need(S + 'selection.layers');
        if (picked && picked.length) return picked.filter(exists).map(function (uid) { return new Layer(uid); });
        // After clear() the baseline read [activeLayerIdx]: the layer this run last picked, else the editor's active layer.
        if (picked && active && exists(active)) return [new Layer(active)];
        var sel = picked ? [] : ports.selection();
        if (!sel.length && typeof ports.activeIndex === 'function') sel = [ports.activeIndex()];
        return sel.filter(function (i) { return Number.isInteger(i) && i >= 0 && i < ctx.layers().length; }).map(function (i) { return ctx.handle(i); });
      },
      setLayers: function (list) {
        var row = S + 'selection.setLayers'; ctx.entry(row, 'select');
        if (list !== null && list !== undefined && !Array.isArray(list)) throw fail('setLayers takes an array of layers');
        var uids = (list || []).map(function (l) {
          if (!(l instanceof Layer)) throw fail('setLayers takes layers of this document');
          return ctx.find(l.layerUid).layer.layerUid;
        });
        // The baseline emptied _layerSel for []; the native list always keeps its active layer selected.
        if (!uids.length) throw ctx.unavailable(row, 'no-native-selection-clear');
        pick(uids[0]);
        return selection;
      },
      // The baseline emptied _layerSel (so addPivot then adopts nothing) and the canvas pick; the row stays the active layer.
      clear: function () {
        ctx.entry(S + 'selection.clear', 'clear');
        ctx.queue.push({ kind: 'clear' });
        picked = [];
        return selection;
      },
      strokes: function () { throw ctx.unavailable(S + 'selection.strokes'); },
    }, 'selection.');

    // A Null named after the first free "Layer N" (or the given name) that adopts the selected layers at the playhead, as the baseline
    // addNullLayer did over _layerSel; one layer.kind.create carries the name, so there is no separate rename.
    function addPivot(name) {
      var row = S + 'addPivot', op = ctx.entry(row, 'kind'), frame = playhead(), layers = ctx.layers();
      if (typeof op.check !== 'function') throw ctx.unavailable(row, 'native-entry-absent');
      var from = picked || ports.selection().map(function (i) { var l = ctx.start.layers[i]; return l && l.layerUid; });
      var children = from.filter(function (uid, k) { return typeof uid === 'string' && exists(uid) && from.indexOf(uid) === k; });
      var used = {}, n = 1;
      layers.forEach(function (l) { used[l.name] = true; });
      while (used['Layer ' + n]) n += 1;
      // Any falsy name keeps the default, as the baseline's `if (name)` did (addPivot(0) is "Null N", not "0").
      var label = name ? String(name) : 'Null ' + n;
      try { op.check({ name: label, children: children, frame: frame }); }
      catch (e) { throw fail('a Null layer cannot be created natively with this name or this many selected layers (' + String(e && e.message || e) + ')'); }
      var id = ctx.provisional();
      layers.push({ layerUid: id, name: label, visible: true, pending: true, kind: 'null' });
      children.forEach(function (uid) { ctx.find(uid).layer.parentLayerUid = id; });
      ctx.queue.push({ kind: 'kind', uid: id, name: label, children: children, frame: frame });
      // The baseline then selected the new Null alone (activateUL, _layerSel = [idx]); without the row-click entry the selection stays.
      var canPick = true;
      try { ctx.entry(S + 'Layer.select', 'select'); } catch (_) { canPick = false; }
      if (canPick) pick(id);
      return new Layer(id);
    }
    // The stored scene camera keys as the baseline listed state.cameraKeys ({frame, x, y, zoom, rot}). A key stores its width (w) and no
    // zoom, so zoom reads undefined as it did in the baseline; rot is the stored roll. Inside an entered component the baseline read that
    // component's own camera, which this scene read is not: the port refuses there (read-component-entered).
    var camera = ctx.guard({
      keys: function () {
        var row = S + 'camera.keys'; ctx.need(row);
        if (!ports.reads || typeof ports.reads.camera !== 'function') throw ctx.unavailable(row, 'native-entry-absent');
        return ctx.pull(row, { kind: 'cameraKeys' }).map(function (k) { return { frame: k.frame, x: k.x, y: k.y, zoom: undefined, rot: k.rot }; });
      },
    }, 'camera.');
    return { selection: selection, addPivot: addPivot, camera: camera };
  }
  return Object.freeze({ ROUTES: ROUTES, UNAVAILABLE: UNAVAILABLE, install: install });
}));
