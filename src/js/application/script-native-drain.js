/* Native script write drain (CS8-SDK #2354, second increment).
 * Owner: Ilya/Claude clean-slate session. Fixture: tests/script-native-api.test.cjs.
 * Drains the queue of one script run, in order, after the script succeeded. run(items, { ports, pin, ops, keys }) resolves
 * { ok, applied, pending[, error] }. Each step: re-read the pin (a replaced or closed document stops the drain), resolve its layer by
 * id (through the ids the drain has learned for layers the run created), call ONE native entry, then count the step only when the
 * native read model shows its effect. An entry's own answer is never proof. The first refusal stops the drain; nothing is retried.
 * Expression, Null (addPivot) and selection steps (script-native-rows.js) go through ops.expression, ops.kind, ops.select and ops.clear;
 * layer marker and Time Remap steps (script-native-rows.js too) through ops.layerMarker and ops.timeRemap.
 * Errors: document-replaced, layer-gone, effect-moved, target-changed (a parent, key-lock, time-link or link-offset step whose layer holds
 * another value or link than the one the script wrote against), write-refused, write-unconfirmed, write-indeterminate (the owner's model moved after a failed answer and
 * does not show the step's effect).
 */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoScriptNativeDrain = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  function run(items, ctx) {
    var ports = ctx.ports, pin = ctx.pin, ops = ctx.ops, PIN = ctx.keys, applied = 0, alias = Object.create(null), SKIP = {};
    function real(uid) { return alias[uid] || uid; }
    function samePin(info) { return !!info && PIN.every(function (k) { return info[k] === pin[k]; }); }
    function locate(info, uid) {
      for (var j = 0; j < info.layers.length; j++) if (info.layers[j].layerUid === real(uid)) return { row: info.layers[j], index: j };
      return null;
    }
    function flagOf(row, key) { return key === 'visible' ? row.visible !== false : row[key] === true; }
    // The one new layer a structural write added, or null when the model does not show exactly one.
    function added(before, after) {
      if (!samePin(after) || after.layers.length !== before.layers.length + 1) return null;
      var known = {}; before.layers.forEach(function (l) { known[l.layerUid] = true; });
      var fresh = after.layers.filter(function (l) { return !known[l.layerUid]; });
      return fresh.length === 1 ? fresh[0].layerUid : null;
    }
    // Calls the entry; the entry's own answer is never proof: verify(after, answer) decides. A refusal or a rejection that left the read model
    // untouched is 'write-refused'. One after which the model DID move (a transport that failed after the owner committed) is reconciled
    // against the model: the effect is there and counted, or the step is 'write-indeterminate' - it is never retried and never called refused.
    var now0 = null;
    function perform(call, verify) {
      function settle(r, failed) {
        var after = ports.info();
        if (!failed) return after ? verify(after, r || {}) : 'write-unconfirmed';
        if (!after || !samePin(after) || after.contentRevision === now0.contentRevision) return 'write-refused';
        return verify(after, {}) === undefined ? undefined : 'write-indeterminate';
      }
      return Promise.resolve().then(call).then(function (r) { return settle(r, r === false || !!(r && r.ok === false)); },
        function () { return settle(null, true); });
    }
    function minted(it, now, r, after, index) {
      var uid = added(now, after);
      if (!uid || (r.layerUid && r.layerUid !== uid) || (index !== undefined && after.layers[index].layerUid !== uid)) return 'write-unconfirmed';
      alias[it.made || it.uid] = uid; if (typeof ctx.learned === 'function') ctx.learned(it.made || it.uid, uid);
    }
    // An edit that leaves no trace in the layer rows is confirmed by the revision the owner then reports.
    function revised(now) {
      return function (after, r) {
        if (!samePin(after)) return 'write-unconfirmed';
        if (r.applied !== true) return after.contentRevision === now.contentRevision ? SKIP : 'write-unconfirmed';
        return after.contentRevision > now.contentRevision ? undefined : 'write-unconfirmed';
      };
    }
    var handlers = {
      flag: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        if (flagOf(at.row, it.key) === it.value) return SKIP;
        return perform(function () { return ports.write[it.key](at.index); }, function (after) {
          var r = locate(after, it.uid);
          return samePin(after) && r && flagOf(r.row, it.key) === it.value ? undefined : 'write-unconfirmed';
        });
      },
      add: function (it, now) { return perform(function () { return ops.add(); }, function (after, r) { return minted({ uid: it.uid }, now, r, after); }); },
      remove: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        return perform(function () { return ops.remove(at.row.layerUid); }, function (after) {
          return samePin(after) && after.layers.length === now.layers.length - 1 && !locate(after, it.uid) ? undefined : 'write-unconfirmed';
        });
      },
      duplicate: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        return perform(function () { return ops.duplicate(at.row.layerUid); }, function (after, r) { return minted(it, now, r, after); });
      },
      split: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        return perform(function () { return ops.split(at.index, it.frame); }, function (after, r) { return minted(it, now, r, after, at.index + 1); });
      },
      rename: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        if (at.row.name === it.name) return SKIP;
        return perform(function () { return ops.rename(at.row.layerUid, it.name); }, function (after) {
          var r = locate(after, it.uid);
          return samePin(after) && r && r.row.name === it.name ? undefined : 'write-unconfirmed';
        });
      },
      color: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        if (String(at.row.color || '').toLowerCase() === it.color) return SKIP;
        return perform(function () { return ops.color(at.row.layerUid, it.color); }, function (after) {
          var r = locate(after, it.uid);
          return samePin(after) && r && String(r.row.color || '').toLowerCase() === it.color ? undefined : 'write-unconfirmed';
        });
      },
      workArea: function (it, now) {
        return perform(function () { return ops.workArea({ inFrame: it.inFrame, outFrame: it.outFrame }); }, revised(now));
      },
      trim: function (it, now) {
        return perform(function () { return ops.trim(); }, revised(now));
      },
      prop: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        return perform(function () { return ops.property({ layerUid: at.row.layerUid, property: it.property, frame: it.frame, action: it.action }); }, revised(now));
      },
      track: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        return perform(function () { return ops.track({ layerUid: at.row.layerUid, property: it.property, frame: it.frame, preset: it.preset }); }, revised(now));
      },
      // A blend, matte or effect-stack step: ONE native compositing edit, confirmed by the revision the owner then reports.
      compositing: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        // An effect step names the effect it was written against: a stack that moved since then is not edited at a stale index.
        var x = it.edit.expect, st = Array.isArray(at.row.effects) ? at.row.effects : [];
        if (x && at.row.effectsOversize !== true && (st.length !== x.length || !st[it.edit.at] || st[it.edit.at].type !== x.type)) return 'effect-moved';
        return perform(function () { return ops.compositing(at.row.layerUid, it.edit); }, revised(now));
      },
      // A parent, key-lock or time-link step: the layer must still hold the value the script wrote against, then ONE native edit,
      // confirmed by the row the owner then shows (and, for a time link whose mode the rows do not carry, by the revision).
      parent: function (it, now) {
        var at = locate(now, it.uid), to = it.parent === null ? null : real(it.parent);
        if (!at || (to !== null && !locate(now, to))) return 'layer-gone';
        var held = at.row.parentLayerUid || null;
        if (held === to) return SKIP;
        if (held !== (it.expect === null ? null : real(it.expect))) return 'target-changed';
        return perform(function () { return ops.parent(at.row.layerUid, to, it.frame); }, function (after) {
          var r = locate(after, it.uid);
          return samePin(after) && r && (r.row.parentLayerUid || null) === to ? undefined : 'write-unconfirmed';
        });
      },
      keyLock: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        var held = at.row.keyLock || null;
        if (held === it.mode) return SKIP;
        if (held !== it.expect) return 'target-changed';
        return perform(function () { return ops.keyLock(at.row.layerUid, it.mode); }, function (after) {
          var r = locate(after, it.uid);
          return samePin(after) && r && (r.row.keyLock || null) === it.mode ? undefined : 'write-unconfirmed';
        });
      },
      timeLink: function (it, now) {
        var at = locate(now, it.uid), to = it.source === null ? null : real(it.source);
        if (!at || (to !== null && !locate(now, to))) return 'layer-gone';
        var held = at.row.timeLinkUid || null;
        if (to === null && held === null) return SKIP;
        if (held !== (it.expect === null ? null : real(it.expect))) return 'target-changed';
        var confirm = revised(now);
        return perform(function () { return ops.timeLink(at.row.layerUid, to, it.mode, it.frame); }, function (after, r) {
          var row = locate(after, it.uid);
          return samePin(after) && row && (row.row.timeLinkUid || null) === to ? confirm(after, r) : 'write-unconfirmed';
        });
      },
      // A link offset (linkTime's explicit offsets, an edge assigned on a linked layer): ONE property edit, refused when the layer no
      // longer follows the source the value was computed against.
      linkOffset: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        if ((at.row.timeLinkUid || null) !== real(it.source)) return 'target-changed';
        return perform(function () {
          return ops.property({ layerUid: at.row.layerUid, property: it.property, frame: it.frame, action: { kind: 'setValue', values: [it.value] } });
        }, revised(now));
      },
      // An expression intent (code, enabled, remove): ONE property edit without a frame, confirmed by the revision.
      expression: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        return perform(function () { return ops.expression({ layerUid: at.row.layerUid, property: it.property, action: it.action }); }, revised(now));
      },
      // addPivot: ONE layer.kind.create (kind null) that appends exactly one layer and parents the adopted layers to it.
      kind: function (it, now) {
        var kids = it.children.map(real);
        if (kids.some(function (u) { return !locate(now, u); })) return 'layer-gone';
        return perform(function () { return ops.kind({ name: it.name, children: kids, frame: it.frame }); }, function (after, r) {
          var why = minted({ uid: it.uid }, now, r, after);
          if (why) return why;
          return kids.every(function (u) { var c = locate(after, u); return c && c.row.parentLayerUid === real(it.uid); }) ? undefined : 'write-unconfirmed';
        });
      },
      // A layer row click: no revision; confirmed by the editor's active layer and selection (that layer alone).
      select: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        function shown() { var sel = ports.selection(); return ports.activeIndex() === at.index && sel.length === 1 && sel[0] === at.index; }
        if (shown()) return SKIP;
        return perform(function () { return ops.select(at.row.layerUid); }, function (after) { return samePin(after) && shown() ? undefined : 'write-unconfirmed'; });
      },
      // selection.clear: the active row's click at drain time; no revision. Confirmed by that row alone and an empty canvas pick.
      clear: function (it, now) {
        var i = ports.activeIndex(), row = Number.isInteger(i) && now.layers[i];
        if (!row) return 'layer-gone';
        function shown() { var sel = ports.selection(); return ports.activeIndex() === i && sel.length === 1 && sel[0] === i && (typeof ports.picked !== 'function' || ports.picked() === 0); }
        return perform(function () { return ops.clear(row.layerUid); }, function (after) { return samePin(after) && shown() ? undefined : 'write-unconfirmed'; });
      },
      marker: function (it, now) {
        return perform(function () { return ops.marker({ action: it.action, frame: it.frame, name: it.name }); }, revised(now));
      },
      // Layer.addMarker: ONE layer.marker.add; a marker already at that frame is the owner's unchanged no-op (skipped, nothing counted).
      layerMarker: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        return perform(function () { return ops.layerMarker(at.row.layerUid, it.frame, it.name); }, revised(now));
      },
      // Layer.enable/disableTimeRemap: ONE component.instance.set timeRemap; an already remapped (or plain) instance is unchanged.
      timeRemap: function (it, now) {
        var at = locate(now, it.uid);
        if (!at) return 'layer-gone';
        return perform(function () { return ops.timeRemap(at.row.layerUid, it.on, it.frame); }, revised(now));
      },
    };
    function stop(i, error) { return { ok: false, applied: applied, pending: items.length - i, error: error }; }
    function step(i) {
      if (i >= items.length) return Promise.resolve({ ok: true, applied: applied, pending: 0 });
      var now = ports.info();
      if (!now || PIN.some(function (k) { return now[k] !== pin[k]; })) return Promise.resolve(stop(i, 'document-replaced'));
      now0 = now;
      return Promise.resolve(handlers[items[i].kind](items[i], now)).then(function (result) {
        if (result === SKIP) return step(i + 1);
        if (typeof result === 'string') return stop(i, result);
        applied += 1; return step(i + 1);
      });
    }
    return step(0);
  }
  // I33: a run is ONE undo group. The undo depth is read before and after the drain (ctx.ports.history.depth) and both reads go to
  // history.group, which records the entries the drain added (script-native-groups.js). A partial drain groups what it did: no rollback, as the
  // baseline kept its edits. An unreadable history never blocks the drain.
  function runGrouped(items, ctx) {
    var h = ctx.ports.history, before = null;
    if (!items.length || !h || typeof h.depth !== 'function' || typeof h.group !== 'function') return run(items, ctx);
    return Promise.resolve().then(function () { return h.depth(); }).then(function (b) { before = b; }, function () { before = null; })
      .then(function () { return run(items, ctx); })
      .then(function (result) {
        if (!before) return result;
        return Promise.resolve().then(function () { return h.depth(); }).then(function (after) { if (after) h.group(before, after); }, function () {})
          .then(function () { return result; });
      });
  }
  return Object.freeze({ run: run, runGrouped: runGrouped });
}));
