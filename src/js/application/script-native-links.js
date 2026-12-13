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
 *   inFrame / outFrame = f      on a linked layer, one object.property.edit setValue of the offset of the edge its mode drives
 *                               (f minus the source's edge), as the baseline edge setter wrote it; an edge the mode does not drive
 *                               is left as is, as in the baseline
 * Refused at the call, with the adapter's own checks over the script's local rows (ops.parent.model = native-layer-parent.js create):
 * a non-layer, the layer itself, a folder parent, a parent or time-link cycle, a key-lock or link mode outside the native lists, a
 * playhead before frame 0. Each step names the value it was written against; the drain refuses it ('target-changed') when the
 * document holds another one by then (an offset step names the link source it was computed against). An unlinked layer's range has no
 * native write a script can reach (layer.range.drag is the timeline's bar gesture and layer.range.arrange only resets or aligns bars),
 * so assigning inFrame/outFrame there stays a typed unavailable.
 * The range and link a script reads back replay this run's own link writes over the pinned reads (view() below), the way the owner
 * applies them: a link keeps the layer's raw range and seeds its offsets from the current gap (or keeps them when the same source and
 * mode are already stored), an unlink freezes the resolved range, and an offset write moves the driven edge.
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

  // The rows this module serves: their declared operations, the ports.ops entry a write needs and the ports.reads port a read needs.
  var Q = 'query.document.object', O = 'command.document.object.';
  var ROUTES = Object.freeze([
    { rows: ['Layer.parent'], read: Q, write: O + 'layer.parent.set', entry: 'parent' },
    { rows: ['Layer.keyLock'], read: Q, write: O + 'layer.policy.edit', entry: 'keyLock' },
    { rows: ['Layer.linkTime', 'Layer.unlinkTime'], read: null, write: O + 'layer.timeLink.set', entry: 'timeLink' },
    { rows: ['Layer.timeLink'], read: Q + '.property.metadata', write: null, port: 'metadata' },
    // The resolved range is read; only a linked layer's driven edge can be written (its link offset).
    { rows: ['Layer.inFrame', 'Layer.outFrame'], read: Q + '.layer.timing', write: O + 'property.edit', entry: 'property', port: 'range' },
  ].map(function (r) { return Object.freeze(r); }));

  function install(Layer, ctx) {
    var S = ctx.S, fail = ctx.fail, log = [], pinnedSource = Object.create(null);
    // The link each layer had when the run started (the local rows change as the script writes).
    ctx.layers().forEach(function (l) {
      if (text(l.timeLinkUid)) pinnedSource[l.layerUid] = l.timeLinkUid;
    });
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
        if (next === null) delete l.parentLayerUid;
        else l.parentLayerUid = next;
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
        if (next === null) delete l.keyLock;
        else l.keyLock = next;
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
      log.push({ op: 'link', uid: uid, source: source, mode: mode });
      Object.keys(offsets).forEach(function (p) {
        ctx.queue.push({ kind: 'linkOffset', uid: uid, source: source, property: p, frame: frame, value: offsets[p] });
        log.push({ op: 'offset', uid: uid, edge: p === IN ? 'in' : 'out', value: offsets[p] });
      });
      l.timeLinkUid = source;
      return this;
    };
    Layer.prototype.unlinkTime = function () {
      var row = S + 'Layer.unlinkTime';
      ctx.entry(row, 'timeLink');
      var uid = this.layerUid, l = layerOf(uid);
      if (!text(l.timeLinkUid)) return this;
      var frame = playhead();
      ctx.queue.push({ kind: 'timeLink', uid: uid, source: null, mode: null, frame: frame, expect: l.timeLinkUid });
      log.push({ op: 'unlink', uid: uid });
      delete l.timeLinkUid;
      return this;
    };

    function range(row, uid, frame) {
      var real = ctx.layerFor(row, uid, 'range').layerUid;
      return ctx.pull(row, { kind: 'range', uid: real, frame: frame });
    }
    function sample(row, uid, property, frame) {
      var real = ctx.layerFor(row, uid, 'property').layerUid;
      return ctx.pull(row, { kind: 'sample', uid: real, prop: property, frame: frame })[0];
    }
    // The range and link model of this run at a frame: the pinned reads, with this run's link writes replayed over them in order.
    // edges(uid) -> {inPoint, outPoint}; linkOf(uid) -> {source, mode, in, out} | null. A layer the run has not touched, whose link
    // chain holds no touched layer, answers the owner's own resolution unchanged.
    function view(row, frame) {
      var raw = Object.create(null), link = Object.create(null), touched = Object.create(null), pending = Object.create(null);
      function linkOf(uid) {
        if (pending[uid]) throw ctx.unavailable(row, 'pending-layer');
        if (uid in link) return link[uid];
        var src = pinnedSource[uid];
        if (!text(src)) return null;
        var names = ctx.pull(row, { kind: 'rows', uid: ctx.layerFor(row, uid, 'metadata').layerUid });
        var hasIn = names.indexOf(IN) >= 0, hasOut = names.indexOf(OUT) >= 0;
        if (!hasIn && !hasOut) throw ctx.unavailable(row, 'time-link-mode-unread');
        link[uid] = { source: src, mode: hasIn && hasOut ? 'both' : hasIn ? 'in' : 'out', in: sample(row, uid, IN, frame), out: sample(row, uid, OUT, frame) };
        return link[uid];
      }
      function rawOf(uid) {
        if (uid in raw) return raw[uid];
        var r = range(row, uid, frame);
        return { inPoint: r.rawInPoint, outPoint: r.rawOutPoint };
      }
      function sourceOf(uid) {
        if (uid in link) return link[uid] ? link[uid].source : null;
        return pinnedSource[uid] || null;
      }
      function dirty(uid, depth) {
        if (touched[uid] || pending[uid]) return true;
        var src = sourceOf(uid);
        return depth < 64 && text(src) ? dirty(src, depth + 1) : false;
      }
      function edges(uid, depth) {
        depth = depth || 0;
        if (pending[uid]) throw ctx.unavailable(row, 'pending-layer');
        if (depth > 64) throw ctx.unavailable(row, 'time-link-chain');
        if (!dirty(uid, 0)) {
          var p = range(row, uid, frame);
          return { inPoint: p.inPoint, outPoint: p.outPoint };
        }
        var r = rawOf(uid), L = linkOf(uid);
        if (!L || !exists(L.source)) return { inPoint: r.inPoint, outPoint: r.outPoint };
        var s = edges(L.source, depth + 1);
        return { inPoint: L.mode !== 'out' ? s.inPoint + L.in : r.inPoint, outPoint: L.mode !== 'in' ? s.outPoint + L.out : r.outPoint };
      }
      log.forEach(function (e) {
        // A step on a layer the owner has not minted yet (or one removed since) cannot be modelled: reading through it is unavailable.
        if (!exists(e.uid) || layerOf(e.uid).pending || (e.source && (!exists(e.source) || layerOf(e.source).pending))) {
          pending[e.uid] = true;
          return;
        }
        if (e.op === 'link') {
          var was = linkOf(e.uid), before = edges(e.uid), s = edges(e.source);
          var keep = !!was && was.source === e.source && was.mode === e.mode;
          raw[e.uid] = rawOf(e.uid);
          link[e.uid] = { source: e.source, mode: e.mode, in: keep ? was.in : before.inPoint - s.inPoint, out: keep ? was.out : before.outPoint - s.outPoint };
        } else if (e.op === 'unlink') {
          raw[e.uid] = edges(e.uid);
          link[e.uid] = null;
        } else {
          var next = Object.assign({}, linkOf(e.uid));
          next[e.edge] = e.value;
          link[e.uid] = next;
        }
        touched[e.uid] = true;
      });
      return { edges: edges, linkOf: linkOf };
    }

    Object.defineProperty(Layer.prototype, 'timeLink', {
      get: function () {
        var row = S + 'Layer.timeLink';
        ctx.need(row);
        var uid = this.layerUid;
        if (!text(layerOf(uid).timeLinkUid)) return null;
        var L = view(row, ctx.here()).linkOf(uid);
        return { layer: exists(L.source) ? new Layer(L.source) : null, inOffset: L.in | 0, outOffset: L.out | 0, mode: L.mode };
      },
    });

    // The range at the playhead as the owner resolves it (an explicit range, a time link, or the full length), with this run's link
    // writes applied. Assigning an edge of a linked layer moves its link offset, as the baseline edge setter did.
    ['inFrame', 'outFrame'].forEach(function (name) {
      var row = S + 'Layer.' + name, edge = name === 'inFrame' ? 'in' : 'out';
      Object.defineProperty(Layer.prototype, name, {
        get: function () {
          ctx.need(row);
          var r = view(row, playhead()).edges(this.layerUid);
          return edge === 'in' ? r.inPoint : r.outPoint;
        },
        set: function (v) {
          ctx.need(row);
          var uid = this.layerUid, l = layerOf(uid);
          if (!text(l.timeLinkUid)) throw ctx.unavailable(row, 'no-native-layer-range-write');
          ctx.entry(row, 'property');
          var frame = playhead(), m = view(row, frame), L = m.linkOf(uid);
          // The baseline wrote only the offset of an edge the link mode drives; the other edge is left as is.
          if (edge === 'in' ? L.mode === 'out' : L.mode === 'in') return;
          if (!exists(L.source)) throw fail('the time link source of ' + JSON.stringify(l.name) + ' is not in this document');
          var s = m.edges(L.source), value = (v | 0) - (edge === 'in' ? s.inPoint : s.outPoint);
          ctx.queue.push({ kind: 'linkOffset', uid: uid, source: L.source, property: edge === 'in' ? IN : OUT, frame: frame, value: value });
          log.push({ op: 'offset', uid: uid, edge: edge, value: value });
        },
      });
    });
  }
  return Object.freeze({ ROUTES: ROUTES, install: install });
}));
