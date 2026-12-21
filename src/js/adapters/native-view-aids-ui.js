/* Native view aids (#2373): Safety zones and Clip to canvas on a native OBJECT project, as pure view overlays; "Show transparency"
 * as a pure view flag of the native presentation request.
 * The buttons #btn-safety, #btn-clip and #btn-alphabg only flipped state.* and asked the legacy scene builder (engine-bridge.js)
 * to redraw; a native object project builds no legacy scene, so the button lit up and nothing changed. Safety and Clip are drawn
 * as two disposable SVGs over the canvas, mapped through the native presentation view (documentToComposition, like
 * native-select-overlay.js): they read the transient view flags only, send no engine command, never touch the document revision
 * and live in the DOM, so no export (native, a separate render path) can contain them.
 * Baseline look (1065e9d8 engine-bridge buildSafetyZoneItems / buildClipMaskItems): safety rectangles inset 5% (action, rgb
 * 255,210,0) and 10% (title, rgb 255,90,90) at 200/255 alpha and 1 screen px; four #232330 bands outside the artboard ("clip").
 * The alpha checker is NOT drawn here any more: an overlay could only tint the artwork too. It is the `alphaChecker` view flag of
 * the preview request (native-object-project-desktop.js reads state.previewAlphaBg), and the engine paints the baseline checker
 * behind the artwork in place of the document background, in the viewport only (an export never has it). The toggle therefore
 * only flips the flag, mirrors the button and asks the session for one more preview.
 * "Current frame outline" (#p-current-outline, #2372) is the same kind of flag (`currentOutline` of the preview request, read from
 * state.currentFrameOutline): the engine draws the presented frame's items as outlines in the viewport only, never in an export.
 * If the renderer refuses the request, the box is unchecked again and one toast says so.
 * "Shadow guides" (#btn-shadow-guides, #2373) is the inverse flag: state.showShadowGuides is true by default, and only when it is
 * false the preview request carries `hideShadowGuides` and the engine leaves the shadow-tagged items out of the viewport (an export
 * keeps its own exportIncludeShadowGuides rule). A refused hide switches the guides back on and says so once. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeViewAids = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var NS = 'http://www.w3.org/2000/svg';
  var FLAGS = { clip: 'canvasClip', safety: 'safetyZones', alpha: 'previewAlphaBg', outline: 'currentFrameOutline', shadow: 'showShadowGuides' };
  var CLIP_RGB = 'rgb(35,35,48)', CLIP_SPAN = 100000;
  var ACTION_RGB = 'rgb(255,210,0)', TITLE_RGB = 'rgb(255,90,90)', ZONE_OPACITY = String(200 / 255);
  var states = new WeakMap();
  function stateOf(root) {
    var s = states.get(root);
    if (!s) {
      s = { under: null, over: null, sig: '', scheduled: false }; states.set(root, s);
      if (typeof root.addEventListener === 'function') root.addEventListener('resize', function () { notify(root); });
    }
    return s;
  }
  function flags(root) {
    var st = root.state || {};
    return { clip: !!st.canvasClip, safety: !!st.safetyZones };
  }
  // The current native presentation and the canvas rectangle, or null when no native object project is presented.
  function capture(root) {
    try {
      var I = root.NemoSelectCanvasIntent, M = root.NemoNativeViewportUnderlay && root.NemoNativeViewportUnderlay.canvasMapping;
      var shown = I && M && I.presentedState(root), el = shown && root.document.getElementById('drawing-canvas');
      if (!el) return null;
      var r = el.getBoundingClientRect();
      if (!(r.width > 0 && r.height > 0) || !(shown.pin.canvasW > 0) || !(shown.pin.canvasH > 0)) return null;
      var a = root.document.getElementById('canvas-area'), ar = a && a.getBoundingClientRect();
      return { pin: shown.pin, canvas: el, bounds: { left: r.left, top: r.top, width: r.width, height: r.height },
        area: ar && ar.width > 0 && ar.height > 0 ? { left: ar.left, top: ar.top, width: ar.width, height: ar.height } : null,
        V: M.transform({ presentation: shown.presentation }, false) };
    } catch (_) { return null; }
  }
  function node(root, tag, attrs) {
    var n = root.document.createElementNS(NS, tag);
    Object.keys(attrs).forEach(function (k) { n.setAttribute(k, attrs[k]); });
    return n;
  }
  function at(V, x, y) { return [V[0] * x + V[2] * y + V[4], V[1] * x + V[3] * y + V[5]]; }
  function rect(V, x0, y0, x1, y1) { return [at(V, x0, y0), at(V, x1, y0), at(V, x1, y1), at(V, x0, y1)]; }
  function points(list) { return list.map(function (p) { return p.join(','); }).join(' '); }
  // `box` (CSS) defaults to the document box; another box keeps the same composition units through its viewBox.
  function surface(root, c, z, box) {
    var b = box || c.bounds, kx = c.pin.canvasW / c.bounds.width, ky = c.pin.canvasH / c.bounds.height;
    var view = [(b.left - c.bounds.left) * kx, (b.top - c.bounds.top) * ky, b.width * kx, b.height * ky];
    var svg = node(root, 'svg', { viewBox: view.join(' '), preserveAspectRatio: 'none', 'aria-hidden': 'true' });
    Object.assign(svg.style, { position: 'fixed', pointerEvents: 'none', zIndex: z, left: b.left + 'px', top: b.top + 'px',
      width: b.width + 'px', height: b.height + 'px' });
    return svg;
  }
  function clip(root, c) {
    var w = c.pin.canvasW, h = c.pin.canvasH, outer = rect([1, 0, 0, 1, 0, 0], -CLIP_SPAN, -CLIP_SPAN, CLIP_SPAN, CLIP_SPAN), inner = rect(c.V, 0, 0, w, h);
    var d = function (p) { return 'M ' + p.map(function (q) { return q.join(' '); }).join(' L ') + ' Z'; };
    return node(root, 'path', { d: d(outer) + ' ' + d(inner), 'fill-rule': 'evenodd', fill: CLIP_RGB, stroke: 'none' });
  }
  function safety(root, c) {
    var w = c.pin.canvasW, h = c.pin.canvasH;
    return [[0.05, ACTION_RGB], [0.10, TITLE_RGB]].map(function (z) {
      var mx = w * z[0], my = h * z[0];
      return node(root, 'polygon', { points: points(rect(c.V, mx, my, w - mx, h - my)), fill: 'none', stroke: z[1], 'stroke-opacity': ZONE_OPACITY,
        'stroke-width': '1', 'vector-effect': 'non-scaling-stroke' });
    });
  }
  function drop(s) {
    ['under', 'over'].forEach(function (k) { if (s[k]) { s[k].remove(); s[k] = null; } });
    s.sig = '';
  }
  // The single (re)draw from the view flags and the current presentation; nothing is drawn when neither holds.
  function refresh(root, force) {
    var s = stateOf(root), f = flags(root), c = (f.clip || f.safety) ? capture(root) : null;
    if (!c) { drop(s); return; }
    var sig = JSON.stringify([f, c.V, c.bounds, c.area, c.pin.canvasW, c.pin.canvasH]);
    if (!force && sig === s.sig && (s.under || s.over)) return;
    drop(s); s.sig = sig;
    if (f.clip) {
      // Baseline: the clip bands are scene items right above the artwork, under every piece of canvas chrome (the Labs floating
      // tool bar, zoom pills, frame info). A stacking layer of its own (appended to body, z 10) hid the part of that chrome lying
      // outside the page; seated right after the canvas with no z-index, the chrome that follows the canvas paints over it again.
      // The native surface shows artwork across the whole canvas area (baseline pasteboard), so the bands cover the area.
      var under = surface(root, c, 'auto', c.area), canvas = c.canvas, host = canvas && canvas.parentNode;
      under.appendChild(clip(root, c));
      if (host && typeof host.insertBefore === 'function') host.insertBefore(under, canvas.nextSibling || null);
      else root.document.body.appendChild(under);
      s.under = under;
    }
    if (f.safety) {
      var over = surface(root, c, '21');
      safety(root, c).forEach(function (n) { over.appendChild(n); });
      root.document.body.appendChild(over); s.over = over;
    }
  }
  // The presentation, view or canvas rectangle may have changed: redraw once on the next frame (one-shot, only while an aid is on).
  function notify(root) {
    var s = stateOf(root), f = flags(root);
    if (s.scheduled || !(f.clip || f.safety || s.under || s.over) || !root.requestAnimationFrame) return;
    s.scheduled = true;
    root.requestAnimationFrame(function () { s.scheduled = false; refresh(root, false); });
  }
  function objectProject(root) {
    var I = root.NemoSelectCanvasIntent;
    return !!(I && typeof I.objectProject === 'function' && I.objectProject(root));
  }
  // "Show transparency" is a flag of the next preview request: ask the native session for one more frame at the current playhead
  // (the same single call the Labs view filter makes). It is no command: no document revision, history or dirty state moves.
  function presentAgain(root, onRefused) {
    try {
      var P = root.NemoNativeObjectProject, session = P && typeof P.desktop === 'function' ? P.desktop(root) : null;
      if (session && typeof session.isActive === 'function' && session.isActive() && typeof session.renderPreview === 'function') {
        // A refusal is only observable on the presenting call (renderPreview swallows it into the generic notice).
        var strict = onRefused && typeof session.presentPreview === 'function';
        var shown = strict ? session.presentPreview(root.state.currentFrame, true) : session.renderPreview(root.state.currentFrame);
        if (shown && typeof shown.catch === 'function') shown.catch(function () { if (strict) onRefused(); });
      }
    } catch (_) { if (onRefused) onRefused(); }
  }
  // The renderer refused the outline request: the view flag goes back to off, the box is unchecked and the user hears it once.
  function outlineRefused(root, control) {
    root.state.currentFrameOutline = false;
    if (control && 'checked' in control) control.checked = false;
    if (typeof root.showToast === 'function') root.showToast('Current frame outline could not be shown.');
  }
  // The renderer refused to leave the guides out: the view flag goes back to shown, the button is lit again and the user hears it once.
  function shadowRefused(root, button) {
    root.state.showShadowGuides = true;
    if (button && button.classList) button.classList.add('active');
    if (typeof root.showToast === 'function') root.showToast('Shadow guides could not be hidden.');
  }
  // A button click on a native object project: flip the view flag, mirror the button and redraw (Safety, Clip) or present again
  // (alpha). Returns false when the legacy path owns the click (no native object project), so the caller keeps its own behaviour.
  function toggle(root, kind, button) {
    var key = FLAGS[kind];
    if (!key || !root.state || !objectProject(root)) return false;
    // A checkbox states the flag; a button flips it.
    root.state[key] = button && typeof button.checked === 'boolean' ? button.checked : !root.state[key];
    if (button && button.classList) button.classList.toggle('active', !!root.state[key]);
    if (kind === 'alpha') presentAgain(root);
    else if (kind === 'shadow') presentAgain(root, root.state[key] ? null : function () { shadowRefused(root, button); });
    else if (kind === 'outline') presentAgain(root, root.state[key] ? function () { outlineRefused(root, button); } : null);
    else refresh(root, true);
    return true;
  }
  return Object.freeze({
    toggle: toggle,
    notify: notify,
    refresh: function (root) { refresh(root, false); },
    // #2371: the Review view cycle (native-review-view.js) asks for its next preview the same way.
    presentAgain: presentAgain
  });
}));
