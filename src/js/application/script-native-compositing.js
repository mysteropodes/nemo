/* Native script compositing rows (#2354): Layer.blendMode, Layer.matte, Layer.effects/addEffect and the Effect members.
 * Owner: Ilya/Claude clean-slate session. Fixture: tests/script-native-compositing.test.cjs.
 * Reads come from the run's pinned layer rows (blendMode, matteMode, effects), with this script's own queued writes applied
 * locally, as the baseline script read its own edits back (nemo-script.js @origin/main). Every write is queued as ONE
 * {kind:'compositing'} step and drained through ops.compositing (script-native-writes.js), which reaches the same native
 * entry as the blend/matte pickers and the effects panel (NemoNativeObjectLayerCompositing: one
 * command.document.object.layer.compositing.edit per step), inside the run's single undo group.
 * Semantics follow the baseline: blendMode defaults to 'normal', matte to 'none'; addEffect validates the type before
 * creating and creates it with the panel's own defaults; Effect handles are by index; the ease names and their curves are the
 * baseline's. Where the native contract is narrower than the baseline field write it is refused at the call, before anything
 * is sent: a blend or matte name outside the native lists, a parameter outside p1..p8, a non-finite value or one beyond the contract's
 * ±1e9, and a stack, or one effect's key tracks, beyond the adapter's bounds (32 effects, 3840 / 2048 bytes).
 * install(Layer, ctx) adds the members to the run's Layer; ctx = {S, find, queue, entry, need, fail, unavailable, here, guard, effects}.
 * ctx.effects is the run's ports.effects, the effects panel's own tables (effects-panel.js SMEffectKeys: types, defaults, paramNames, valueAt).
 */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoScriptNativeCompositing = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  // The native blend and matte vocabularies (adapters/native-object-layer-compositing.js BLEND / MATTE, the contract enums).
  var BLEND = ['normal', 'multiply', 'screen', 'overlay', 'darken', 'lighten', 'colorDodge', 'colorBurn', 'hardLight', 'softLight', 'difference', 'exclusion', 'hue', 'saturation', 'color', 'luminosity'];
  var MATTE = ['none', 'alpha', 'alphaInverted', 'luma', 'lumaInverted'];
  // The baseline script's ease curves (nemo-script.js EASES): an effect key stores its curve points, so every name is native.
  var EASES = {
    linear: [{ x: 0, y: 0 }, { x: 1, y: 1 }],
    smooth: [{ x: 0, y: 0 }, { x: 0.25, y: 0.156 }, { x: 0.5, y: 0.5 }, { x: 0.75, y: 0.844 }, { x: 1, y: 1 }],
    strong: [{ x: 0, y: 0 }, { x: 0.25, y: 0.09 }, { x: 0.5, y: 0.5 }, { x: 0.75, y: 0.91 }, { x: 1, y: 1 }],
    easeIn: [{ x: 0, y: 0 }, { x: 0.25, y: 0.25 }, { x: 0.5, y: 0.5 }, { x: 0.75, y: 0.91 }, { x: 1, y: 1 }],
    easeOut: [{ x: 0, y: 0 }, { x: 0.25, y: 0.09 }, { x: 0.5, y: 0.5 }, { x: 0.75, y: 0.75 }, { x: 1, y: 1 }],
  };
  function copy(v) { return v === undefined ? undefined : JSON.parse(JSON.stringify(v)); }
  function finite(v) { return typeof v === 'number' && isFinite(v); }

  // One effect change, applied to the script's local copy while it runs AND to the pinned stack when the step drains, so the
  // value a script reads back is the value the native edit writes. change: {enabled} | {param, value} | {key, frame, value, curve}.
  function applyEffectChange(effect, change) {
    if (Object.prototype.hasOwnProperty.call(change, 'enabled')) { effect.enabled = change.enabled === true; return effect; }
    if (Object.prototype.hasOwnProperty.call(change, 'param')) { effect[change.param] = change.value; return effect; }
    // The baseline key writer (effects-panel.js SMEffectKeys.setKey): a key at the frame takes the value and the curve.
    if (!effect.keys) effect.keys = {};
    if (!effect.keys[change.key] || !Array.isArray(effect.keys[change.key].keys)) effect.keys[change.key] = { keys: [] };
    var keys = effect.keys[change.key].keys, here = keys.filter(function (k) { return k.frame === change.frame; })[0];
    if (here) { here.v = [change.value]; here.curvePoints = copy(change.curve); }
    else {
      keys.push({ frame: change.frame, v: [change.value], curvePoints: copy(change.curve), hOut: [0, 0], hIn: [0, 0] });
      keys.sort(function (a, b) { return a.frame - b.frame; });
    }
    return effect;
  }

  function install(Layer, ctx) {
    var S = ctx.S, fail = ctx.fail, effects = ctx.effects || null;
    function layerOf(uid) { return ctx.find(uid).layer; }
    // The local stack of a layer: a row named oversize has no stack to read or edit (the adapter refuses it the same way).
    function stack(row, uid) {
      var l = layerOf(uid);
      if (l.effectsOversize === true) throw ctx.unavailable(row, 'effects-oversize');
      if (!Array.isArray(l.effects)) l.effects = [];
      return l.effects;
    }
    function push(uid, edit) {
      var last = ctx.queue.length && ctx.queue[ctx.queue.length - 1];
      // A second blend write of the same layer in a row replaces the pending one. Matte writes are kept step by step: None then a
      // mode clears the old source before the new pick, which a single merged pick would not.
      if (last && last.kind === 'compositing' && last.uid === uid && edit.kind === 'blend' && last.edit.kind === 'blend') last.edit = edit;
      else ctx.queue.push({ kind: 'compositing', uid: uid, edit: edit });
    }
    function named(row, list, what, v) {
      var name = String(v);
      if (list.indexOf(name) < 0) throw fail('unknown ' + what + ' ' + JSON.stringify(name) + ' (expected: ' + list.join(', ') + ')');
      return name;
    }
    Object.defineProperty(Layer.prototype, 'blendMode', {
      get: function () { ctx.need(S + 'Layer.blendMode'); var l = layerOf(this.layerUid); return typeof l.blendMode === 'string' && l.blendMode ? l.blendMode : 'normal'; },
      set: function (v) {
        var row = S + 'Layer.blendMode'; ctx.entry(row, 'compositing');
        var uid = this.layerUid, mode = named(row, BLEND, 'blend mode', v), l = layerOf(uid);
        if ((l.blendMode || 'normal') === mode) return;
        l.blendMode = mode; push(uid, { kind: 'blend', mode: mode });
      },
    });
    // 'none' removes the matte; another mode sets it (the native picker also freezes the adjacent layer as its source on the first pick).
    Object.defineProperty(Layer.prototype, 'matte', {
      get: function () { ctx.need(S + 'Layer.matte'); var l = layerOf(this.layerUid); return typeof l.matteMode === 'string' && l.matteMode ? l.matteMode : 'none'; },
      set: function (v) {
        var row = S + 'Layer.matte'; ctx.entry(row, 'compositing');
        var uid = this.layerUid, mode = named(row, MATTE, 'matte', v), l = layerOf(uid);
        if ((l.matteMode || 'none') === mode) return;
        if (mode === 'none') { delete l.matteMode; delete l.matteSourceLayerUid; delete l.mattesMore; } else l.matteMode = mode;
        push(uid, { kind: 'matte', mode: mode });
      },
    });

    function Effect(uid, i) { this._uid = uid; this._i = i; return ctx.guard(this, 'Effect.'); }
    Effect.prototype._e = function (row) {
      var fx = stack(row, this._uid)[this._i];
      if (!fx) throw fail('no effect at index ' + this._i);
      return fx;
    };
    // A resulting stack the native owner could not store is refused here, at the call, with the adapter's own bounds and measure
    // (ops.compositing.limits / .fault), so a run never stops half applied on a value the script could have been told about.
    function fits(op, next, at) {
      var why = op && typeof op.fault === 'function' ? op.fault(next, at) : null, lim = op && op.limits || {};
      if (why === 'effects_bound') throw fail('a layer holds at most ' + lim.MAX_EFFECTS + ' effects on a native document');
      if (why === 'effects_bytes') throw fail('the effect stack would exceed ' + lim.MAX_STACK_BYTES + ' bytes, the most a native layer stores');
      if (why === 'effect_keys_bytes') throw fail('the key tracks of this effect would exceed ' + lim.MAX_KEY_BYTES + ' bytes, the most a native effect stores');
      if (why) throw fail('the effect stack cannot be stored natively (' + why + ')');
    }
    // The step carries the effect it was written against (type and stack length); the drain refuses it if the stack moved meanwhile.
    function expect(list, at) { return { type: list[at].type, length: list.length }; }
    function change(self, row, delta) {
      var op = ctx.entry(row, 'compositing'), list = stack(row, self._uid), fx = self._e(row), next = copy(list);
      next[self._i] = applyEffectChange(copy(fx), delta);
      fits(op, next, self._i);
      push(self._uid, { kind: 'effect', at: self._i, change: copy(delta), expect: expect(list, self._i) });
      list[self._i] = next[self._i];
      return self;
    }
    Object.defineProperty(Effect.prototype, 'type', { get: function () { var row = S + 'Effect.type'; ctx.need(row); return this._e(row).type; } });
    Object.defineProperty(Effect.prototype, 'enabled', {
      get: function () { var row = S + 'Effect.enabled'; ctx.need(row); return !!this._e(row).enabled; },
      set: function (v) { var row = S + 'Effect.enabled'; ctx.entry(row, 'compositing'); if (!!this._e(row).enabled !== !!v) change(this, row, { enabled: !!v }); },
    });
    // The parameter keys of the effect's type (the panel's own table); [] without one, as the baseline answered.
    Effect.prototype.params = function () {
      var row = S + 'Effect.params'; ctx.need(row);
      var type = this._e(row).type;
      return effects && typeof effects.paramNames === 'function' ? effects.paramNames(type).slice() : [];
    };
    // The value at a frame (default: the playhead), keyed or static, through the panel's own getter.
    Effect.prototype.get = function (param, frame) {
      var row = S + 'Effect.get'; ctx.need(row);
      var fx = this._e(row), f = frame === undefined || frame === null ? ctx.here() : frame;
      return effects && typeof effects.valueAt === 'function' ? copy(effects.valueAt(copy(fx), param, f)) : copy(fx[param]);
    };
    function param(op, name, value) {
      var abs = op && op.limits && op.limits.PARAM_ABS;
      if (!/^p[1-8]$/.test(String(name))) throw fail('an effect parameter is p1..p8, got ' + JSON.stringify(String(name)));
      if (!finite(value)) throw fail('effect parameter ' + name + ' takes a finite number');
      if (abs && Math.abs(value) > abs) throw fail('effect parameter ' + name + ' takes a number within ±' + abs + ' on a native document');
    }
    Effect.prototype.set = function (name, value) {
      var row = S + 'Effect.set'; param(ctx.entry(row, 'compositing'), name, value);
      return change(this, row, { param: name, value: value });
    };
    Effect.prototype.key = function (name, frame, value, ease) {
      var row = S + 'Effect.key', op = ctx.entry(row, 'compositing');
      var e = ease === undefined || ease === null || ease === '' ? 'smooth' : ease;
      if (!Object.prototype.hasOwnProperty.call(EASES, e)) throw fail('unknown ease ' + JSON.stringify(ease) + ' (expected: ' + Object.keys(EASES).join(', ') + ')');
      param(op, name, value);
      var f = frame | 0;
      if (f < 0) throw fail('frame ' + frame + ' is before the composition');
      return change(this, row, { key: name, frame: f, value: value, curve: EASES[e] });
    };
    Effect.prototype.keys = function (name) {
      var row = S + 'Effect.keys'; ctx.need(row);
      var trk = (this._e(row).keys || {})[name];
      return trk && Array.isArray(trk.keys) ? trk.keys.map(function (k) { return { frame: k.frame, value: k.v[0] }; }) : [];
    };
    Effect.prototype.remove = function () {
      // Removing an index that holds no effect does nothing, as the baseline's splice did.
      var row = S + 'Effect.remove', list; ctx.entry(row, 'compositing');
      list = stack(row, this._uid);
      if (!list[this._i]) return;
      push(this._uid, { kind: 'removeEffect', at: this._i, expect: expect(list, this._i) });
      list.splice(this._i, 1);
    };
    Layer.prototype.effects = function () {
      var row = S + 'Layer.effects', uid = this.layerUid; ctx.need(row);
      return stack(row, uid).map(function (_e, i) { return new Effect(uid, i); });
    };
    // Validated BEFORE creating, then created with the panel's own defaults for its type (the baseline went through the panel's adder).
    Layer.prototype.addEffect = function (type) {
      var row = S + 'Layer.addEffect', uid = this.layerUid, op = ctx.entry(row, 'compositing');
      if (!effects || typeof effects.defaults !== 'function') throw ctx.unavailable(row, 'native-entry-absent');
      var valid = typeof effects.types === 'function' ? effects.types() : null, name = String(type);
      if (valid && valid.indexOf(name) < 0) throw fail('unknown effect type ' + JSON.stringify(name) + ' (expected: ' + valid.join(', ') + ')');
      var list = stack(row, uid), d = effects.defaults(name), effect = { type: name, enabled: true };
      for (var k = 0; k < 8; k++) effect['p' + (k + 1)] = d[k];
      fits(op, list.concat([effect]));
      list.push(effect);
      push(uid, { kind: 'addEffect', effect: copy(effect) });
      return new Effect(uid, list.length - 1);
    };
  }
  return Object.freeze({ install: install, applyEffectChange: applyEffectChange, BLEND: BLEND, MATTE: MATTE });
}));
