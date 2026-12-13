/* Native script layer-link rows (#2354): Layer.parent, Layer.keyLock, Layer.timeLink/linkTime/unlinkTime and the Layer.inFrame/outFrame reads.
 * Owner: Ilya/Claude clean-slate session. Fixture: tests/script-native-links.test.cjs.
 * Reads come from the run's pinned layer rows (parentLayerUid, keyLock, timeLinkUid) with this script's own queued writes applied
 * locally, as the baseline script read its own edits back (nemo-script.js @origin/main). The in/out range and the link's mode and
 * offsets are not layer-row fields: they are fetched over the run's pinned read cache (script-native-reads.js) - the range through
 * query.document.object.layer.timing (view 'range'), the offsets as raw samples of timeLinkInOffset/timeLinkOutOffset and the mode
 * from the Motion rows the owner lists for the layer (it lists the In offset unless the mode is 'out' and the Out offset unless it
 * is 'in'). Every write is ONE queued step drained through the same native entry the UI uses (script-native-writes.js):
 *   Layer.parent = l | null     object.layer.parent.set at the playhead (the owner keeps the world pose), the Parent A picker
 *   Layer.keyLock = m | null    object.layer.policy.edit flag keyLock, the "Lock keyframes on:" menu
 *   linkTime(l, {mode,...})     object.layer.timeLink.set at the playhead (the owner seeds the offsets from the current gap), then
 *                               one object.property.edit setValue per explicit inOffset / outOffset
 *   unlinkTime()                object.layer.timeLink.set with no source ("Time: None": the owner keeps the layer's range)
 * Refused at the call, with the adapter's own checks over the script's local rows (ops.parent.model = native-layer-parent.js create):
 * a non-layer, the layer itself, a folder parent, a parent or time-link cycle, a key-lock or link mode outside the native lists, a
 * playhead before frame 0. Each step names the value it was written against; the drain refuses it ('target-changed') when the
 * document holds another one by then. The in/out range has no native write a script can reach (layer.range.drag is the timeline's
 * bar gesture and layer.range.arrange only resets or aligns bars), so assigning inFrame/outFrame stays a typed unavailable.
 * install(Layer, ctx) adds the members to the run's Layer; ctx = {S, find, layers, queue, entry, need, fail, unavailable, here, pull, layerFor}.
 */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoScriptNativeLinks = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var IN = 'timeLinkInOffset', OUT = 'timeLinkOutOffset';
  function text(v) { return typeof v === 'string' && v.length > 0; }
  function own(o, k) { return Object.prototype.hasOwnProperty.call(o, k); }

  // The rows this module serves: their declared operations, the ports.ops entry a write needs and the ports.reads port a read needs.
  var Q = 'query.document.object', O = 'command.document.object.';
  var ROUTES = Object.freeze([
    { rows: ['Layer.parent'], read: Q, write: O + 'layer.parent.set', entry: 'parent' },
    { rows: ['Layer.keyLock'], read: Q, write: O + 'layer.policy.edit', entry: 'keyLock' },
    { rows: ['Layer.linkTime', 'Layer.unlinkTime'], read: null, write: O + 'layer.timeLink.set', entry: 'timeLink' },
    { rows: ['Layer.timeLink'], read: Q + '.property.metadata', write: null, port: 'metadata' },
    // The resolved range is read; no native write a script can reach sets an absolute edge.
    { rows: ['Layer.inFrame', 'Layer.outFrame'], read: Q + '.layer.timing', write: null, port: 'range' },
  ].map(function (r) { return Object.freeze(r); }));

  function install(Layer, ctx) {
    var S = ctx.S, fail = ctx.fail, written = Object.create(null);
    function layerOf(uid) { return ctx.find(uid).layer; }
    function indexOf(uid) { return ctx.find(uid).index; }
    function exists(uid) { return ctx.layers().some(function (l) { return l.layerUid === uid; }); }
    function other(v, what) {
      if (!(v instanceof Layer)) throw fail(what + ' takes a layer of this document');
      return ctx.find(v.layerUid).layer.layerUid;
    }
    // The playhead a parent or link step is evaluated at (the native edit takes a frame >= 0).
    function playhead() {
      var f = ctx.here();
      if (!Number.isInteger(f) || f < 0) throw fail('the playhead ' + f + ' is before the composition');
      return f;
    }
    // The adapter over the script's local rows, so a refusal here is the one the native picker would give.
    function model(op) { return typeof op.model === 'function' ? op.model(ctx.layers()) : null; }

    Object.defineProperty(Layer.prototype, 'parent', {
      get: function () {
        ctx.need(S + 'Layer.parent');
        var uid = layerOf(this.layerUid).parentLayerUid;
        return text(uid) && exists(uid) ? new Layer(uid) : null;
      },
      set: function (v) {
        var row = S + 'Layer.parent', op = ctx.entry(row, 'parent'), uid = this.layerUid, l = layerOf(uid);
        var next = v === null || v === undefined ? null : other(v, 'parent'), was = text(l.parentLayerUid) ? l.parentLayerUid : null;
        if (next === uid) throw fail('a layer cannot be its own parent');
        if (next !== null && layerOf(next).kind === 'folder') throw fail('a folder cannot be a parent on a native document');
        var m = next === null ? null : model(op);
        if (m && m.descendants(indexOf(uid)).has(indexOf(next))) throw fail('parenting ' + JSON.stringify(layerOf(next).name) + ' would create a cycle');
        var frame = playhead();
        if (was === next) return;
        if (next === null) delete l.parentLayerUid; else l.parentLayerUid = next;
        ctx.queue.push({ kind: 'parent', uid: uid, parent: next, frame: frame, expect: was });
      },
    });

    Object.defineProperty(Layer.prototype, 'keyLock', {
      get: function () {
        ctx.need(S + 'Layer.keyLock');
        var m = layerOf(this.layerUid).keyLock;
        return m === 'in' || m === 'out' || m === 'layer' ? m : null;
      },
      set: function (v) {
        var row = S + 'Layer.keyLock', op = ctx.entry(row, 'keyLock'), modes = op.modes || [], uid = this.layerUid, l = layerOf(uid);
        // A falsy value clears, as the baseline wrote `v || null`.
        var next = v ? v : null;
        if (next !== null && modes.indexOf(next) < 0) throw fail('keyLock takes ' + modes.join(', ') + ' or null');
        var was = this.keyLock;
        if (was === next) return;
        if (next === null) delete l.keyLock; else l.keyLock = next;
        ctx.queue.push({ kind: 'keyLock', uid: uid, mode: next, expect: was });
      },
    });

    // opts: {mode: 'both'|'in'|'out', inOffset, outOffset}. Without an offset the owner seeds it from the current gap, as the baseline did.
    Layer.prototype.linkTime = function (target, opts) {
      var row = S + 'Layer.linkTime', op = ctx.entry(row, 'timeLink'), uid = this.layerUid, l = layerOf(uid);
      if (!(target instanceof Layer) || target.layerUid === uid) throw fail('a layer cannot link its time to its own');
      var source = other(target, 'linkTime'), o = opts || {}, mode = o.mode || 'both', modes = op.modes || [];
      if (modes.indexOf(mode) < 0) throw fail('unknown time link mode ' + JSON.stringify(mode) + ' (expected: ' + modes.join(', ') + ')');
      var offsets = {};
      [['inOffset', IN], ['outOffset', OUT]].forEach(function (pair) {
        if (o[pair[0]] !== null && o[pair[0]] !== undefined) offsets[pair[1]] = o[pair[0]] | 0;
      });
      if (Object.keys(offsets).length) ctx.entry(row, 'property');
      var m = model(op);
      if (m && m.timeLinkWouldCycle(indexOf(uid), indexOf(source))) throw fail('linking the time of ' + JSON.stringify(l.name) + ' would create a cycle');
      var frame = playhead(), was = text(l.timeLinkUid) ? l.timeLinkUid : null;
      ctx.queue.push({ kind: 'timeLink', uid: uid, source: source, mode: mode, frame: frame, expect: was });
      Object.keys(offsets).forEach(function (p) { ctx.queue.push({ kind: 'prop', uid: uid, property: p, frame: frame, action: { kind: 'setValue', values: [offsets[p]] } }); });
      l.timeLinkUid = source;
      written[uid] = { mode: mode, frame: frame, offsets: offsets };
      return this;
    };
    Layer.prototype.unlinkTime = function () {
      var row = S + 'Layer.unlinkTime'; ctx.entry(row, 'timeLink');
      var uid = this.layerUid, l = layerOf(uid);
      if (!text(l.timeLinkUid)) return this;
      var frame = playhead();
      ctx.queue.push({ kind: 'timeLink', uid: uid, source: null, mode: null, frame: frame, expect: l.timeLinkUid });
      delete l.timeLinkUid; delete written[uid];
      return this;
    };

    // The resolved edges at a frame (the link and the layer's own range included), from the pinned read model.
    function range(row, uid, frame) {
      var real = ctx.layerFor(row, uid, 'range').layerUid;
      return ctx.pull(row, { kind: 'range', uid: real, frame: frame });
    }
    function sample(row, uid, property, frame) {
      var real = ctx.layerFor(row, uid, 'property').layerUid;
      return ctx.pull(row, { kind: 'sample', uid: real, prop: property, frame: frame })[0];
    }
    Object.defineProperty(Layer.prototype, 'timeLink', {
      get: function () {
        var row = S + 'Layer.timeLink'; ctx.need(row);
        var uid = this.layerUid, l = layerOf(uid), source = l.timeLinkUid;
        if (!text(source)) return null;
        var mine = written[uid], handle = exists(source) ? new Layer(source) : null, mode, inOff, outOff;
        if (mine) {
          // Linked by this run: the mode it asked for, its explicit offsets, and otherwise the gap the owner seeds them from.
          mode = mine.mode;
          var seed = !own(mine.offsets, IN) || !own(mine.offsets, OUT);
          var a = seed ? range(row, uid, mine.frame) : null, b = seed && handle ? range(row, source, mine.frame) : null;
          if (seed && !b) throw ctx.unavailable(row, 'time-link-source-missing');
          inOff = own(mine.offsets, IN) ? mine.offsets[IN] : a.inPoint - b.inPoint;
          outOff = own(mine.offsets, OUT) ? mine.offsets[OUT] : a.outPoint - b.outPoint;
        } else {
          var f = ctx.here(), names = ctx.pull(row, { kind: 'rows', uid: ctx.layerFor(row, uid, 'metadata').layerUid });
          var hasIn = names.indexOf(IN) >= 0, hasOut = names.indexOf(OUT) >= 0;
          if (!hasIn && !hasOut) throw ctx.unavailable(row, 'time-link-mode-unread');
          mode = hasIn && hasOut ? 'both' : hasIn ? 'in' : 'out';
          inOff = sample(row, uid, IN, f); outOff = sample(row, uid, OUT, f);
        }
        return { layer: handle, inOffset: inOff | 0, outOffset: outOff | 0, mode: mode };
      },
    });

    // Read only: the range at the playhead as the owner resolves it (an explicit range, a time link, or the full length).
    ['inFrame', 'outFrame'].forEach(function (name) {
      Object.defineProperty(Layer.prototype, name, {
        get: function () {
          var row = S + 'Layer.' + name; ctx.need(row);
          var r = range(row, this.layerUid, playhead());
          return name === 'inFrame' ? r.inPoint : r.outPoint;
        },
        set: function () { throw ctx.unavailable(S + 'Layer.' + name, 'no-native-layer-range-write'); },
      });
    });
  }
  return Object.freeze({ ROUTES: ROUTES, install: install });
}));
