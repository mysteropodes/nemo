/* Native Rounded corners / Ellipse arc / Star panels (#2372, insp-parametric). With ONE dynamic rectangle, ellipse or star selected on a native
 * object project, a panel field commits the shape's new parameters as ONE `object.parametric.set` (one revision, one history entry), the baseline
 * commitCornerEdit / commitArcEdit / commitStarEdit over `data.paramShape` (1065e9d8 timeline.js). The values the panel shows are the selection's
 * listed `paramShape` (kind and the members that kind owns); the engine rebuilds the baked geometry from them, so this module holds no document
 * state, reaches no Paper writer and has no fallback: an unavailable route, a stale selection or a refused edit is a notice and nothing is written.
 * A typed value commits on change (Enter / blur) and a scrub commits once at release, so a gesture is never one entry per keystroke or per tick.
 * "Rendre dynamique" (the baseline convertToDynamicEllipse, 1065e9d8 timeline.js) is ONE `object.parametric.convert` of the selected plain path:
 * the engine stores the ellipse intent, stamps the box from the path bounds and rebuilds the anchors under the same strokeId.
 * Edits are serialised: one waits for the commit before it and its re-read selection. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeParametricPanel = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var MEMBERS = { rect: ['tl', 'tr', 'br', 'bl'], ellipse: ['startAngle', 'sweep', 'innerRadius'], star: ['pointCount', 'innerRatio', 'cornerRadius'] };
  // The baseline builders read an absent member with these defaults (ps.tl||0, ps.sweep!==undefined?ps.sweep:359.9, ps.pointCount||5 ...).
  var DEFAULTS = { tl: 0, tr: 0, br: 0, bl: 0, startAngle: 0, sweep: 359.9, innerRadius: 0, pointCount: 5, innerRatio: 0.5, cornerRadius: 0 };
  var chains = new WeakMap();
  // A native-only sentence is its own SM.t key (rows in adapters/i18n-native-select.js); English without a table or row.
  function say(root, s, vars) { var v = s; try { var r = root.SM && typeof root.SM.t === 'function' ? root.SM.t(s) : null; if (typeof r === 'string' && r) v = r; } catch (_) { v = s; } Object.keys(vars || {}).forEach(function (k) { v = v.split('{' + k + '}').join(vars[k]); }); return v; }
  function notice(root, text, vars) { if (typeof root.showToast === 'function') try { root.showToast(say(root, text, vars)); } catch (_) {} }
  function vector(root) { var V = root.NemoNativeObjectVector; try { return V && typeof V.desktop === 'function' ? V.desktop(root) : null; } catch (_) { return null; } }
  // The one selected native path that carries a listed dynamic shape (null for anything else).
  function shape(root, path) {
    var p = path || (root.selectedPaths && root.selectedPaths.length === 1 ? root.selectedPaths[0] : null), d = p && p.data;
    return d && d.nativeStableTarget && d.paramShape && MEMBERS[d.paramShape.kind] ? p : null;
  }
  // True when `path` is such a selection on a native object project: the panel's fields then commit natively and never through a Paper item.
  function owns(root, path) { return !!shape(root, path) && !!vector(root); }
  // Applies the baseline clamps of one panel edit to a copy of the listed shape; the result names every member of its kind (the set body, no box).
  function next(listed, field, raw, linked) {
    var v = parseFloat(raw) || 0, body = { kind: listed.kind };
    MEMBERS[listed.kind].forEach(function (k) { body[k] = typeof listed[k] === 'number' && Number.isFinite(listed[k]) ? listed[k] : DEFAULTS[k]; });
    if (listed.kind === 'rect') {
      v = Math.max(0, v);
      if (linked) MEMBERS.rect.forEach(function (k) { body[k] = v; }); else body[field] = v;
    } else if (listed.kind === 'ellipse') body[field] = field === 'innerRadius' ? Math.max(0, Math.min(95, v)) / 100 : v;
    else if (field === 'pointCount') body.pointCount = Math.max(3, Math.round(v));
    else if (field === 'innerRatio') body.innerRatio = Math.max(0.05, Math.min(1, v / 100));
    else body.cornerRadius = Math.max(0, v);
    return MEMBERS[listed.kind].indexOf(field) < 0 ? null : body;
  }
  function refresh(root) {
    var O = root.NemoNativeSelectOverlay;
    if (O && typeof O.show === 'function') O.show(root);
    if (typeof root.updateUI === 'function') root.updateUI();
    if (root.SMEngineBridge && typeof root.SMEngineBridge.renderNow === 'function') root.SMEngineBridge.renderNow();
  }
  // The guards every commit shares: a live selection of the presented context, an authored scene-root target and a presented pin.
  // `inner` (optional) refuses after the selection check and before the target checks. Returns { I, p, V, t, pin } or a refusal { status }.
  function ready(root, p, inner) {
    var I = root.NemoSelectCanvasIntent, O = root.NemoNativeSelectOverlay, V = vector(root);
    if (!p || !V || !I) { notice(root, 'The shape settings are not available right now.'); return { status: 'unavailable' }; }
    // A selection that outlived a frame, layer, tool or revision change is dropped by the overlay: it is never edited.
    if (!(O && typeof O.selectionContext === 'function' && O.selectionContext(root) === I.pickContext(root))) {
      notice(root, 'The selection no longer applies here — select the shape again.');
      return { status: 'unavailable' };
    }
    var t = p.data.nativeStableTarget, shown = I.presentedState(root), refused = inner ? inner() : null;
    if (refused) return refused;
    if (!t || t.frameScope.kind !== 'authored' || I.heldId(root) !== 'scene-root' || t.contextId !== 'scene-root') {
      notice(root, 'Shape settings cannot be edited here yet.');
      return { status: 'unavailable' };
    }
    if (!shown) { notice(root, 'The shape settings are not available right now.'); return { status: 'unavailable' }; }
    return { I: I, p: p, V: V, t: t, pin: shown.pin };
  }
  // A selection that was just moved lists its key and its settings from before the move until it is read back: the edit waits for that.
  function whenRead(root, run) {
    var O = root.NemoNativeSelectOverlay;
    if (!O || typeof O.whenRead !== 'function') return run();
    return O.whenRead(root, run, function () { notice(root, 'The selection no longer applies here — select the shape again.'); return { status: 'unavailable' }; });
  }
  const where = (t) => ({ layerUid: t.layerUid, frame: t.frameScope.frame, strokeId: t.strokeId });
  function commit(root, field, raw, linked) { return whenRead(root, function () { return commitNow(root, field, raw, linked); }); }
  async function commitNow(root, field, raw, linked) {
    var p = shape(root), body = p && next(p.data.paramShape, field, raw, linked);
    var g = ready(root, p, function () { return body ? null : (notice(root, 'That setting does not belong to this shape.'), { status: 'invalid' }); });
    if (!g.V) return g;
    var result;
    try { result = await g.V.setParametric(where(g.t), body, { origin: g.pin }); } catch (_) { result = null; }
    if (!result || (result.status !== 'applied' && result.status !== 'noop')) {
      notice(root, result && result.status === 'stale' ? 'The shape could not be changed: the document moved on.' : 'The shape could not be changed.');
      refresh(root); // the panel shows the stored values again
      return { status: result ? result.status : 'unavailable' };
    }
    if (result.status === 'applied' && root.state) {
      if (field === 'pointCount') root.state.starPointCount = body.pointCount;
      else if (field === 'innerRatio') root.state.starInnerRatio = body.innerRatio;
    }
    await reselect(root, g.I, p);
    return { status: result.status };
  }
  // The selection is read again so the panel and the box show what the engine stored (the rebuilt geometry and the clamped values).
  async function reselect(root, I, p) {
    var fresh = null;
    try { fresh = await I.reread(root, [p], false); } catch (_) { fresh = null; }
    // The user may have picked something else while the commit ran: their selection stands.
    if (root.selectedPaths && root.selectedPaths[0] === p) {
      root.selectedPaths = fresh && fresh.paths.length ? fresh.paths : [];
      if (root.state) root.state.selectedStrokeIndices = [];
    }
    refresh(root);
  }
  // "Rendre dynamique" on the one selected plain native path; the engine refuses anything convertToDynamicEllipse would not be offered for.
  async function convertNow(root, path) {
    var d = path && path.data, p = d && d.nativeStableTarget && !d.paramShape ? path : null;
    var g = ready(root, p);
    if (!g.V) return g;
    var result;
    try { result = await g.V.convertParametric(where(g.t), { origin: g.pin }); } catch (_) { result = null; }
    if (!result || (result.status !== 'applied' && result.status !== 'noop')) {
      notice(root, result && result.status === 'stale' ? 'The shape could not be changed: the document moved on.' : 'The shape could not be changed.');
      refresh(root);
      return { status: result ? result.status : 'unavailable' };
    }
    await reselect(root, g.I, p);
    return { status: result.status };
  }
  // Serialised behind any panel edit still in flight, like edit().
  function convert(root, path) {
    var next = function () {
      var picked = !!root.selectedPaths && root.selectedPaths[0] === path; // the read back gives the same shape as a new path
      return whenRead(root, function () { return convertNow(root, picked ? root.selectedPaths[0] : path); });
    };
    var run = (chains.get(root) || Promise.resolve()).then(next, next);
    chains.set(root, run.then(function () {}, function () {}));
    return run.catch(function () { notice(root, 'The shape could not be changed.'); return { status: 'unavailable' }; });
  }
  // Commits one panel field of the selected dynamic shape: `field` is the member name, `raw` the field's text, `opts.linked` the corner link switch.
  function edit(root, field, raw, opts) {
    var run = (chains.get(root) || Promise.resolve()).then(function () { return commit(root, field, raw, !!(opts && opts.linked)); }, function () { return commit(root, field, raw, !!(opts && opts.linked)); });
    chains.set(root, run.then(function () {}, function () {}));
    return run.catch(function () { notice(root, 'The shape could not be changed.'); return { status: 'unavailable' }; });
  }
  return Object.freeze({ owns: owns, edit: edit, next: next, convert: convert });
}));
