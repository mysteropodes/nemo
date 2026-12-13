/* Native script API (CS8-SDK #2354, first increment).
 * Owner: Ilya/Claude clean-slate session. Fixture: tests/script-native-api.test.cjs.
 * The public `nemo` vocabulary over a native document: every baseline sdk: row has one
 * route (ROUTES). Reads are synchronous over the run's pinned read model (detached
 * values, layers by layerUid); document writes are queued during the run and drained
 * afterwards, in order, through the ordinary UI's native entry points, so a script
 * reaches the same handler as the UI and never writes state.layers. A row that is not
 * bound here throws {code:'unavailable', row, reason} before any write is sent.
 * Blend, matte and effect rows (script-native-compositing.js) read the pinned rows and queue one compositing edit per write.
 * Structural and property writes (addLayer, Layer.remove/duplicate/splitAt/name/set/key/hold/clearKeys, markers.add/removeAt)
 * join the same queue. A handle on a layer the run has not created yet carries a provisional id; the drain learns the id the
 * owner minted from the read model and resolves later steps through it. Every step re-checks the pin, calls one native entry
 * (script-native-writes.js) and counts only what the read model then shows; the first refusal stops the drain.
 * Read rows (Layer.get/keys, isKeyframe, markers.list/next/prev, comp.beat/beats) read the same pin through ports.reads.{property,cells,
 * composition} (script-native-reads.js): values are detached, in frame units, from the pinned document and not from this script's own queued
 * writes; a read the pin cannot give throws a typed unavailable. Layer.strokes stays unavailable (the native reads carry no stroke colours).
 * Injected ports: info(), write.{visible,locked,shy}(index) -> Promise<boolean>, ops.{add,remove,duplicate,split,rename,
 * property,track,marker,compositing} -> Promise<{ok,applied,layerUid}> (a missing one makes its rows unavailable at the call),
 * effects.{types,defaults,paramNames,valueAt} (the effects panel's own tables), goToFrame(frame), frame(), activeIndex(), selection() -> indices, toast(message), history.{depth() -> Promise<pin + undoDepth>, group(before, after)}.
 * A run is one undo group (I33): commit brackets the drain with history.depth() and hands both reads to history.group; undoGroup(fn) runs fn
 * inline. Once a run has committed or been discarded a late write throws {code:'refused'} instead of queuing for a drain that is over.
 * Undeclared members throw instead of reading undefined. The script body still runs
 * in the page realm: common globals are shadowed as hygiene, which is not a sandbox
 * (the baseline runner had the same unsandboxed shape, recorded under I30).
 */
(function (root, factory) {
  var cjs = typeof module === 'object' && module.exports;
  var api = factory(cjs ? require('./script-native-drain.js') : root.NemoScriptNativeDrain, cjs ? require('./script-native-reads.js') : root.NemoScriptNativeReads,
    cjs ? require('./script-native-run.js') : root.NemoScriptNativeRun, cjs ? require('./script-native-compositing.js') : root.NemoScriptNativeCompositing);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoScriptNativeApi = api;
}(typeof globalThis === 'object' ? globalThis : this, function (Drain, Reads, Run, Compositing) {
  'use strict';
  var O = 'command.document.object.', Q = 'query.document.object';
  function op(read, write, bound) { var r = { kind: 'operation', bound: !!bound }; if (read) r.read = read; if (write) r.write = write; return r; }
  function present(note, bound) { return { kind: 'presentation', note: note, bound: !!bound }; }
  function host(note, bound) { return { kind: 'host', note: note, bound: !!bound }; }
  function gone(reason) { return { kind: 'unavailable', reason: reason, bound: false }; }
  var S = 'sdk:nemo-script.', P = 'sdk:nemo-plugin.';
  var table = {};
  function put(prefix, names, route) { names.forEach(function (n) { table[prefix + n] = route; }); }
  put(S, ['layers', 'layer', 'activeLayer'], op(Q, null, true));
  put(S, ['Layer.visible'], op(Q, O + 'layer.visibility.set', true));
  put(S, ['Layer.locked', 'Layer.shy'], op(Q, O + 'layer.policy.edit', true));
  put(S, ['Layer.name'], op(Q, O + 'layer.rename', true));
  put(S, ['Layer.color'], op(Q, O + 'layer.color.set', true));
  // Blend, matte and the effect stack (script-native-compositing.js): read from the pinned rows, written as one compositing edit per step.
  put(S, ['Layer.blendMode', 'Layer.matte', 'Layer.effects', 'Layer.addEffect', 'Effect.enabled', 'Effect.get', 'Effect.key', 'Effect.keys', 'Effect.params',
    'Effect.remove', 'Effect.set', 'Effect.type'], op(Q, O + 'layer.compositing.edit', true));
  put(S, ['comp.setWorkArea', 'comp.trimToWorkArea'], op(null, O + 'project.settings.edit', true));
  put(S, ['isKeyframe'], op(Q + '.layer.timing', null, true));
  put(S, ['addLayer'], op(null, O + 'layer.create', true));
  put(S, ['Layer.remove'], op(null, O + 'layer.delete', true));
  put(S, ['Layer.duplicate'], op(null, O + 'layer.duplicate', true));
  put(S, ['Layer.splitAt'], op(null, O + 'layer.cut', true));
  put(S, ['Layer.get', 'Layer.keys'], op(Q + '.property.read', null, true));
  // key sets the key (property.edit setKey), then shapes its curve through the track route when an ease is asked for.
  put(S, ['Layer.set', 'Layer.key', 'Layer.clearKeys'], op(null, O + 'property.edit', true));
  put(S, ['Layer.hold'], op(null, O + 'property.track.edit', true));
  put(S, ['comp.beat', 'comp.beats', 'markers.list', 'markers.next', 'markers.prev'], op(Q + '.project.composition.read', null, true));
  put(S, ['markers.add', 'markers.removeAt'], op(null, O + 'project.composition.edit', true));
  put(S, ['goToFrame'], present('viewport frame presentation; no document write', true));
  put(S, ['Layer.solo'], present('Solo view of the layer (a session view fact; the toggle asks the preview for one more frame, no document write)', true));
  put(S, ['selection.layers'], present('editor selection state', true));
  put(S, ['help', 'log', 'toast'], host('script console and editor toast', true));
  // The run is the undo group (script-native-groups.js), so the wrapper only runs its function inline, as the baseline returned it.
  put(S, ['undoGroup'], host('script run helper: the whole run is one undo group; fn runs inline and its value is returned', true));
  put(P, ['closeAll', 'openCount', 'setTitle'], host('plugin window management (SMPlugin); the iframe bridge reaches this same API through script-native-plugin.js', true));
  var reasons = {
    'no-native-layer-markers': ['Layer.addMarker', 'Layer.markers'],
    'no-native-time-remap': ['Layer.enableTimeRemap', 'Layer.disableTimeRemap'],
    'no-native-expressions': ['Layer.expression', 'Layer.setExpression'], 'no-native-layer-range': ['Layer.inFrame', 'Layer.outFrame'],
    'no-native-key-lock': ['Layer.keyLock'], 'no-native-time-link': ['Layer.linkTime', 'Layer.timeLink', 'Layer.unlinkTime'],
    'no-native-layer-merge': ['Layer.mergeWith'], 'no-native-motion-blur': ['Layer.motionBlur'], 'no-native-parenting': ['Layer.parent'],
    'no-native-selection-write': ['selection.clear', 'selection.setLayers', 'Layer.select'], 'no-native-stroke-selection': ['selection.strokes'],
    'no-native-stroke-profile': ['Layer.strokeProfile'], 'no-native-stroke-read': ['Layer.strokes'], 'no-native-pivot': ['addPivot'], 'no-native-camera': ['camera.keys'],
  };
  Object.keys(reasons).forEach(function (reason) { put(S, reasons[reason], gone(reason)); });
  var ROUTES = Object.freeze(Object.keys(table).sort().map(function (row) { return Object.freeze(Object.assign({ row: row }, table[row])); }));
  var byRow = Object.create(null); ROUTES.forEach(function (r) { byRow[r.row] = r; });
  var PIN = ['instanceId', 'documentId', 'lifecycleGeneration'];

  // A bound write row still needs its native entry (ports.ops[NEEDS]) to be present when the script calls it.
  var NEEDS = { addLayer: 'add', 'Layer.remove': 'remove', 'Layer.duplicate': 'duplicate', 'Layer.splitAt': 'split', 'Layer.name': 'rename',
    'Layer.color': 'color', 'comp.setWorkArea': 'workArea', 'comp.trimToWorkArea': 'trim',
    'Layer.set': 'property', 'Layer.key': 'property', 'Layer.clearKeys': 'property', 'Layer.hold': 'track', 'markers.add': 'marker', 'markers.removeAt': 'marker',
    'Layer.blendMode': 'compositing', 'Layer.matte': 'compositing', 'Layer.addEffect': 'compositing', 'Effect.enabled': 'compositing', 'Effect.key': 'compositing',
    'Effect.remove': 'compositing', 'Effect.set': 'compositing' };
  // A read row needs its port: ports.reads.property (get, keys), .cells (isKeyframe), .composition (markers, beats).
  var READS = { 'Layer.get': 'property', 'Layer.keys': 'property', isKeyframe: 'cells', 'comp.beat': 'composition', 'comp.beats': 'composition',
    'markers.list': 'composition', 'markers.next': 'composition', 'markers.prev': 'composition' };
  var PROPS = { position: 2, anchor: 2, scale: 2, rotation: 1, opacity: 1 };
  // The baseline ease names over the native curve presets; 'strong' has no native preset and is refused rather than approximated.
  var EASES = { linear: 'linear', smooth: 'ease', strong: null, easeIn: 'easeIn', easeOut: 'easeOut' };
  function unavailable(row, why) {
    var route = byRow[row], reason = why || (route && route.kind === 'unavailable' ? route.reason : 'not-yet-bound');
    var error = new Error('nemo: ' + row.replace(/^sdk:nemo-(script|plugin)\./, '') + ' is unavailable on a native document (' +
      (why || (route ? route.bound ? 'bound' : route.kind === 'unavailable' ? route.reason : 'not-yet-bound' : 'undeclared')) + ')');
    error.code = 'unavailable'; error.row = row; error.reason = reason;
    return error;
  }
  function need(row) { var route = byRow[row]; if (!route || !route.bound) throw unavailable(row); return route; }
  function fail(message) { var e = new Error('nemo: ' + message); e.code = 'refused'; return e; }
  // Every member a script can reach is declared; anything else throws rather than reading undefined.
  var INERT = { then: 1, toJSON: 1, constructor: 1, valueOf: 1, toString: 1 };
  function undeclared(label, key) {
    var e = new Error('nemo: ' + label + String(key) + ' is not part of the native script API'); e.code = 'unavailable'; e.reason = 'undeclared'; return e;
  }
  function guard(target, label) {
    if (typeof Proxy !== 'function') return target;
    return new Proxy(target, {
      get: function (t, key, receiver) {
        if (typeof key === 'symbol' || key in t || INERT[key]) return Reflect.get(t, key, receiver);
        throw undeclared(label, key);
      },
      set: function (t, key, value, receiver) {
        if (typeof key === 'symbol' || key in t) return Reflect.set(t, key, value, receiver);
        throw undeclared(label, key);
      },
    });
  }
  function detached(value) { return value === undefined ? undefined : JSON.parse(JSON.stringify(value)); }

  // One run: a pinned read model, a local model of the queued writes, and the queue. A structural write (add, duplicate,
  // split) hands the script a handle on a provisional layerUid; the drain maps it to the id the owner minted.
  // opts.cache is the pinned read cache of this run's rounds; opts.quiet is a collecting pass: reads that miss are recorded, and
  // goToFrame and toast stay local (script-native-reads.js).
  function createRun(ports, opts) {
    opts = opts || {};
    var start = ports.info(), quiet = !!opts.quiet, cache = opts.cache || null, reads = ports.reads || {}, shown = null;
    if (!start || !Array.isArray(start.layers)) throw fail('no native document is open');
    if (cache && !Reads.bind(cache, start, quiet)) throw fail('the document changed while the script was reading; run it again');
    var comp = null;
    try { if (typeof reads.composition === 'function') comp = Reads.detached(reads.composition()) || null; } catch (_) { comp = null; }
    var pin = {}; PIN.forEach(function (k) { pin[k] = start[k]; });
    var layers = detached(start.layers), overlay = Object.create(null), queue = [], log = [], ops = ports.ops || {}, wa = { inF: start.waIn, outF: start.waOut };
    var seen = Object.create(null), made = 0, learnt = Object.create(null), closed = false;
    // A run that has returned has committed (or discarded) its queue: a write made after it (a late callback, a resolved promise) is refused,
    // never queued for a drain that already happened. The next run reads the document as it is then.
    function finished() { return fail('this script run has finished; a write made after it returned is not applied'); }
    Object.defineProperty(queue, 'push', { value: function () { if (closed) throw finished(); return Array.prototype.push.apply(this, arguments); } });
    layers.forEach(function (l) { if (seen[l.layerUid]) throw fail('duplicate layer id ' + l.layerUid); seen[l.layerUid] = true; });
    function find(uid) {
      for (var i = 0; i < layers.length; i++) if (layers[i].layerUid === uid) return { layer: layers[i], index: i };
      throw fail('layer ' + uid + ' is not in this document');
    }
    function provisional() { do { made += 1; } while (seen['pending-' + made]); seen['pending-' + made] = true; return 'pending-' + made; }
    // The native entry a write row needs, or the typed refusal - before anything is queued.
    function entry(row, name) {
      need(row); if (closed) throw finished();
      if (typeof ops[name] !== 'function') throw unavailable(row, 'native-entry-absent');
      return ops[name];
    }
    function here() { return shown !== null ? shown : typeof ports.frame === 'function' ? ports.frame() : 0; }
    function go(f) { shown = f | 0; if (!quiet) ports.goToFrame(shown); }
    // A read row: its port must be present, the layer must be in this document and already exist natively.
    function layerFor(row, uid, port) {
      need(row);
      if (typeof reads[port] !== 'function') throw unavailable(row, 'native-entry-absent');
      var layer = find(uid).layer;
      if (layer.pending) throw unavailable(row, 'pending-layer');
      return layer;
    }
    function pull(row, desc) { return Reads.read(cache, desc, quiet, function (why) { return unavailable(row, why); }); }
    function composition(row) {
      need(row);
      if (typeof reads.composition !== 'function') throw unavailable(row, 'native-entry-absent');
      if (!comp) throw unavailable(row, 'composition-unavailable');
      return comp;
    }
    function adjacent(row, dir) {
      var list = Reads.markers(composition(row)).sort(function (a, b) { return a.frame - b.frame; }), at = here(), target = null;
      for (var i = 0; i < list.length; i++) {
        if (dir > 0 && list[i].frame > at) { target = list[i]; break; }
        if (dir < 0 && list[i].frame < at) target = list[i];
      }
      if (target) go(target.frame);
      return nemo.markers;
    }
    function flag(uid, key, value) {
      var own = overlay[uid] && Object.prototype.hasOwnProperty.call(overlay[uid], key);
      if (value === undefined) {
        if (own) return overlay[uid][key];
        var layer = find(uid).layer;
        return key === 'visible' ? layer.visible !== false : layer[key] === true;
      }
      var next = !!value;
      if (flag(uid, key) === next) return next;
      (overlay[uid] = overlay[uid] || {})[key] = next;
      var last = queue.length && queue[queue.length - 1];
      if (last && last.kind === 'flag' && last.uid === uid && last.key === key) queue.pop(); // A toggle back cancels the pending one.
      else queue.push({ kind: 'flag', uid: uid, key: key, value: next });
      return next;
    }
    function prop(row, p) {
      if (p === 'timeRemap') throw unavailable(row, 'no-native-time-remap');
      if (!Object.prototype.hasOwnProperty.call(PROPS, p)) throw fail('unknown property ' + JSON.stringify(p) + ' (expected: ' + Object.keys(PROPS).join(', ') + ')');
      return p;
    }
    function vector(p, value) {
      var v = Array.isArray(value) ? value.slice() : [value];
      if (v.length !== PROPS[p] || !v.every(function (n) { return typeof n === 'number' && isFinite(n); })) throw fail(p + ' takes ' + PROPS[p] + ' finite number(s)');
      return v;
    }
    function inside(frame) {
      var f = frame | 0;
      if (f < 0 || f >= start.totalFrames) throw fail('frame ' + frame + ' is outside the composition');
      return f;
    }
    function insertAfter(uid, name, extra) {
      var at = find(uid), copy = detached(at.layer), id = provisional();
      copy.layerUid = id; copy.name = name; copy.pending = true;
      ['visible', 'locked', 'shy'].forEach(function (k) { copy[k] = flag(uid, k); });
      layers.splice(at.index + 1, 0, Object.assign(copy, extra));
      return id;
    }
    function Layer(uid) { this.layerUid = uid; return guard(this, 'Layer.'); }
    Object.defineProperty(Layer.prototype, 'index', { get: function () { return find(this.layerUid).index; } });
    Object.defineProperty(Layer.prototype, 'name', {
      get: function () { need(S + 'layers'); var l = find(this.layerUid).layer; return l.name === undefined ? 'Layer ' + (find(this.layerUid).index + 1) : l.name; },
      set: function (v) {
        entry(S + 'Layer.name', 'rename');
        var uid = this.layerUid, l = find(uid).layer, next = String(v);
        if (l.name === next) return;
        l.name = next;
        var last = queue.length && queue[queue.length - 1];
        if (last && last.kind === 'rename' && last.uid === uid) last.name = next; else queue.push({ kind: 'rename', uid: uid, name: next });
      },
    });
    // The colour label (#rrggbb): read from the pinned model (or the value a queued write set), written as ONE layer.color.set at drain.
    Object.defineProperty(Layer.prototype, 'color', {
      get: function () { need(S + 'Layer.color'); var l = find(this.layerUid).layer; return typeof l.color === 'string' && l.color ? l.color : null; },
      set: function (v) {
        entry(S + 'Layer.color', 'color');
        var uid = this.layerUid, l = find(uid).layer, next = String(v).toLowerCase();
        if (!/^#[0-9a-f]{6}$/.test(next)) throw fail('a layer colour is #rrggbb, got ' + JSON.stringify(String(v)));
        if (l.color === next) return;
        l.color = next;
        var last = queue.length && queue[queue.length - 1];
        if (last && last.kind === 'color' && last.uid === uid) last.color = next; else queue.push({ kind: 'color', uid: uid, color: next });
      },
    });
    ['visible', 'locked', 'shy', 'solo'].forEach(function (key) {
      Object.defineProperty(Layer.prototype, key, {
        get: function () { need(S + 'Layer.' + key); return flag(this.layerUid, key); },
        set: function (v) { need(S + 'Layer.' + key); flag(this.layerUid, key, v); },
      });
    });
    Layer.prototype.remove = function () {
      entry(S + 'Layer.remove', 'remove');
      var uid = this.layerUid, at = find(uid);
      if (layers.length <= 1) throw fail('a document keeps at least one layer');
      layers.splice(at.index, 1); delete overlay[uid]; queue.push({ kind: 'remove', uid: uid });
    };
    Layer.prototype.duplicate = function () {
      entry(S + 'Layer.duplicate', 'duplicate');
      var uid = this.layerUid, id = insertAfter(uid, this.name + ' copy');
      queue.push({ kind: 'duplicate', uid: uid, made: id }); return new Layer(id);
    };
    // Returns the second half, as the baseline did; a missing frame cuts at the playhead.
    Layer.prototype.splitAt = function (frame) {
      entry(S + 'Layer.splitAt', 'split');
      var uid = this.layerUid, f = frame === undefined || frame === null ? null : inside(frame), id = insertAfter(uid, this.name + ' (2)');
      queue.push({ kind: 'split', uid: uid, made: id, frame: f }); return new Layer(id);
    };
    Layer.prototype.set = function (p, value) {
      entry(S + 'Layer.set', 'property'); prop(S + 'Layer.set', p);
      queue.push({ kind: 'prop', uid: find(this.layerUid).layer.layerUid, property: p, frame: here(), action: { kind: 'setValue', values: vector(p, value) } });
      return this;
    };
    Layer.prototype.key = function (p, frame, value, ease) {
      entry(S + 'Layer.key', 'property'); prop(S + 'Layer.key', p);
      var name = ease === undefined || ease === null ? 'smooth' : ease;
      if (!Object.prototype.hasOwnProperty.call(EASES, name)) throw fail('unknown ease ' + JSON.stringify(ease) + ' (expected: ' + Object.keys(EASES).join(', ') + ')');
      if (EASES[name] === null) throw unavailable(S + 'Layer.key', 'no-native-ease-' + name);
      entry(S + 'Layer.key', 'track');
      var uid = find(this.layerUid).layer.layerUid, f = frame | 0;
      queue.push({ kind: 'prop', uid: uid, property: p, frame: f, action: { kind: 'setKey', values: vector(p, value) } });
      queue.push({ kind: 'track', uid: uid, property: p, frame: f, preset: EASES[name] });
      return this;
    };
    Layer.prototype.hold = function (p, frame) {
      entry(S + 'Layer.hold', 'track'); prop(S + 'Layer.hold', p);
      queue.push({ kind: 'track', uid: find(this.layerUid).layer.layerUid, property: p, frame: frame | 0, preset: 'hold' });
      return this;
    };
    // The owner keeps the value the property had at the playhead as its static value (the baseline restored the older static one).
    Layer.prototype.clearKeys = function (p) {
      entry(S + 'Layer.clearKeys', 'property'); prop(S + 'Layer.clearKeys', p);
      queue.push({ kind: 'prop', uid: find(this.layerUid).layer.layerUid, property: p, frame: here(), action: { kind: 'setAnimated', animated: false } });
      return this;
    };
    // The values of the pinned document (not of this script's queued writes), detached, in frame units.
    Layer.prototype.get = function (p, frame) {
      var row = S + 'Layer.get'; need(row); prop(row, p);
      var uid = layerFor(row, this.layerUid, 'property').layerUid, f = frame === undefined || frame === null ? here() : frame;
      if (typeof f !== 'number' || !isFinite(f)) throw fail('frame ' + frame + ' is not a finite number');
      return pull(row, { kind: 'sample', uid: uid, prop: p, frame: f });
    };
    Layer.prototype.keys = function (p) {
      var row = S + 'Layer.keys'; need(row); prop(row, p);
      return pull(row, { kind: 'keys', uid: layerFor(row, this.layerUid, 'property').layerUid, prop: p });
    };
    Compositing.install(Layer, { S: S, find: find, queue: queue, entry: entry, need: need, fail: fail, unavailable: unavailable, here: here, guard: guard, effects: ports.effects });
    ROUTES.forEach(function (r) {
      var m = /^sdk:nemo-script\.Layer\.(\w+)$/.exec(r.row);
      if (m && !Object.prototype.hasOwnProperty.call(Layer.prototype, m[1]))
        Object.defineProperty(Layer.prototype, m[1], { get: function () { throw unavailable(r.row); }, set: function () { throw unavailable(r.row); } });
    });
    function handle(which) {
      if (typeof which === 'number' && Number.isInteger(which) && which >= 0 && which < layers.length) return new Layer(layers[which].layerUid);
      if (typeof which === 'string') for (var i = 0; i < layers.length; i++) if (layers[i].name === which || layers[i].layerUid === which) return new Layer(layers[i].layerUid);
      throw fail('no layer ' + JSON.stringify(which));
    }
    function stub(row) { return function () { throw unavailable(row); }; }
    function group(prefix, names) { var o = {}; names.forEach(function (n) { o[n] = stub(prefix + n); }); return o; }
    function addLayer(name) {
      entry(S + 'addLayer', 'add');
      var named = name !== undefined && name !== null && name !== '';
      if (named) entry(S + 'Layer.name', 'rename');
      var used = {}, n = 1; layers.forEach(function (l) { used[l.name] = true; });
      while (used['Layer ' + n]) n += 1;
      var id = provisional(); layers.push({ layerUid: id, name: 'Layer ' + n, visible: true, pending: true });
      queue.push({ kind: 'add', uid: id });
      var created = new Layer(id); if (named) created.name = String(name);
      return created;
    }
    function marker(row, action, frame, name) {
      entry(row, 'marker');
      var f = frame === undefined || frame === null ? here() : frame | 0;
      if (f < 0) throw fail('marker frame ' + frame + ' is before the composition');
      queue.push({ kind: 'marker', action: action, frame: f, name: name ? String(name) : '' });
      return nemo.markers;
    }
    var nemo = {
      get fps() { return start.fps; }, get width() { return start.canvasW; }, get height() { return start.canvasH; },
      get frameCount() { return start.totalFrames; }, get layerCount() { return layers.length; },
      layer: function (which) { need(S + 'layer'); return handle(which); },
      layers: function () { need(S + 'layers'); return layers.map(function (l) { return new Layer(l.layerUid); }); },
      activeLayer: function () {
        need(S + 'activeLayer');
        var i = typeof ports.activeIndex === 'function' ? ports.activeIndex() : ports.selection()[0];
        return handle(Number.isInteger(i) && i >= 0 && i < layers.length ? i : 0);
      },
      get frame() { return here(); },
      set frame(f) { need(S + 'goToFrame'); go(f); },
      goToFrame: function (f) { need(S + 'goToFrame'); go(f); return nemo; },
      toast: function (m) { need(S + 'toast'); if (!quiet) ports.toast(String(m)); log.push('toast'); return nemo; },
      // The cell the row covers at that frame (default: the playhead) is a keyframe.
      isKeyframe: function (which, frame) {
        var row = S + 'isKeyframe'; need(row);
        var uid = layerFor(row, which instanceof Layer ? which.layerUid : handle(which).layerUid, 'cells').layerUid;
        return Reads.isKey(pull(row, { kind: 'cells', uid: uid }), frame === undefined || frame === null ? here() : frame | 0);
      },
      log: function () { need(S + 'log'); return log.slice(); },
      help: function () {
        need(S + 'help');
        // Layer.name reads without an entry; every other write row is listed only while its native entry is present.
        return ROUTES.filter(function (r) { var n = r.row.slice(S.length); return r.bound && /^sdk:nemo-script\./.test(r.row) && (n === 'Layer.name' || !NEEDS[n] || typeof ops[NEEDS[n]] === 'function') &&
          (n !== 'Layer.addEffect' || !!(ports.effects && typeof ports.effects.defaults === 'function')) &&
          (!READS[n] || typeof reads[READS[n]] === 'function'); })
          .map(function (r) { return r.row.replace(/^sdk:nemo-script\./, ''); });
      },
      addLayer: addLayer,
      selection: guard(Object.assign(group(S + 'selection.', ['clear', 'setLayers', 'strokes']),
        { layers: function () { need(S + 'selection.layers'); return ports.selection().map(function (i) { return handle(i); }); } }), 'selection.'),
      comp: guard({
        get fps() { return start.fps; }, get frameCount() { return start.totalFrames; },
        // Work area in frames, like the baseline: any pair is taken (one project-settings edit at drain, the owner stores it as given).
        // The pair is tracked within the run, so a trimToWorkArea after a setWorkArea cuts to the area just set, as the live baseline state did.
        setWorkArea: function (inFrame, outFrame) {
          entry(S + 'comp.setWorkArea', 'workArea');
          var a = inFrame | 0, b = outFrame | 0;
          queue.push({ kind: 'workArea', inFrame: a, outFrame: b }); wa.inF = a; wa.outF = b; return nemo.comp;
        },
        // Keeps the work area only: what the pinned document already shows decides whether there is anything to cut.
        trimToWorkArea: function () {
          entry(S + 'comp.trimToWorkArea', 'trim');
          var from = Math.max(0, Math.floor(wa.inF || 0)), to = Math.min(start.totalFrames - 1, Math.floor(wa.outF != null ? wa.outF : start.totalFrames - 1));
          if (to > from && !(from === 0 && to === start.totalFrames - 1)) queue.push({ kind: 'trim' });
          return nemo.comp;
        },
        beat: function (frame) { return Reads.snap(composition(S + 'comp.beat'), start.fps, start.totalFrames, frame === undefined || frame === null ? here() : frame | 0); },
        beats: function () { return Reads.beats(composition(S + 'comp.beats'), start.fps, start.totalFrames); } }, 'comp.'),
      markers: guard(Object.assign(group(S + 'markers.', []), {
        list: function () { return Reads.markers(composition(S + 'markers.list')); },
        next: function () { return adjacent(S + 'markers.next', 1); }, prev: function () { return adjacent(S + 'markers.prev', -1); },
        add: function (frame, name) { return marker(S + 'markers.add', 'add', frame, name); },
        removeAt: function (frame) { return marker(S + 'markers.removeAt', 'remove', frame); } }), 'markers.'),
      camera: guard(group(S + 'camera.', ['keys']), 'camera.'),
      undoGroup: function (fn) { need(S + 'undoGroup'); if (typeof fn !== 'function') throw fail('undoGroup takes a function'); return fn(); },
    };
    nemo.addPivot = stub(S + 'addPivot');
    nemo = guard(nemo, '');
    // Drains the queue in order (script-native-drain.js): each step re-reads the pin, calls the same native entry the UI uses and counts
    // only what the native read model then shows; it stops at the first refusal.
    // With ports.history the drain is bracketed by two reads of the undo depth and the entries it added are ONE undo group (Drain.runGrouped).
    function commit() {
      var items = queue.splice(0);
      closed = true;
      return Drain.runGrouped(items, { ports: ports, pin: pin, ops: ops, keys: PIN, learned: function (from, to) { learnt[from] = to; } });
    }
    return { nemo: nemo, commit: commit, discard: function () { queue.splice(0); closed = true; }, log: function () { return log.slice(); },
      resolve: function (uid) { return learnt[uid] || uid; } };
  }
  return Object.freeze({ ROUTES: ROUTES, createRun: createRun, owns: Run.owns,
    runOnDesktop: function (root, source) { return Run.runOnDesktop(root, source, createRun); }, execute: function (ports, source) { return Run.execute(createRun, ports, source); } });
}));
