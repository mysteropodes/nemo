/* #2371: the Curve editor (Graph Editor, #btn-mgraph / Shift+F3) on a native project. Baseline: motion-graph.js (@1065e9d8), whose
 * public object routes here while a native project is open. Same overlay in #fg-wrap over the hidden #frame-grid, same drawing, the same
 * value/speed modes and frozen range; the keys come from the native key read the timeline draws (NemoNativeLayerRangeDesktop.keyTracks)
 * and every committed gesture is ONE native write through the installed key owner (NemoNativeMotionKeyEdit.current(document).run):
 *  - a key dragged vertically: its value, as one key paste at its own frame ({kind:'write'}; handles, lock and tint stay);
 *  - a key dragged horizontally: ONE `shift` of that key alone (the selection is restored around it);
 *  - an ease waypoint dragged: the key's whole curve, as the same one-key paste.
 * One history entry per gesture; a click with no move writes nothing. The drag previews on a private copy of the keys; the engine's
 * read after the write is what stays on screen. This module holds only UI state (on/off, mode, frozen range, height, the drag). */
(function (root, factory) {
  const node = typeof module === 'object' && module.exports;
  const api = factory(node ? require('./native-motion-graph-model.js') : root.NemoNativeMotionGraphModel);
  if (node) module.exports = api;
  else root.NemoNativeMotionGraph = api;
}(typeof globalThis === 'object' ? globalThis : this, function (Model) {
  'use strict';
  const HDR_OFFSET = 42, PAD_T = 26, PAD_B = 22, MIN_H = 180, MAX_H = 900, HANDLE_R = 4, RH_INSET = 10, AXIS_PX = 3;
  const COLORS = { 'position.0': '#4fa3ff', 'position.1': '#7ee081', 'anchor.0': '#b48ead', 'anchor.1': '#d0a3c8', 'scale.0': '#ffb86c', 'scale.1': '#ff9f43', 'rotation.0': '#ff6b81', 'opacity.0': '#c9d1d9' };
  const DIM_SUFFIX = { position: ['X', 'Y'], anchor: ['X', 'Y'], scale: ['W', 'H'], rotation: [''], opacity: [''] };
  const EMPTY = 'Open the keys of a property to draw its curve here.';
  const UNAVAILABLE = 'The curve editor cannot write these keys right now.';
  const states = new WeakMap();
  function st(root) {
    let s = states.get(root);
    if (!s) { s = { on: false, mode: 'value', fit: null, height: null, drag: null, rhDrag: null, el: null, rh: null, model: [], busy: false, queued: false, listening: false }; states.set(root, s); }
    return s;
  }
  // True on a native object project (the predicate the inspector's unavailable marks use).
  function active(root) { try { const U = root && root.NemoNativeInspectorUnavailable; return !!U && U.active(root) === true; } catch (_) { return false; } }
  function tr(root, key) { let v; try { v = root.SM && typeof root.SM.t === 'function' ? root.SM.t(key) : undefined; } catch (_) { v = undefined; } return typeof v === 'string' && v ? v : key; }
  function toast(root, key) { try { if (typeof root.showToast === 'function') root.showToast(tr(root, key)); } catch (_) { /* a notice must not break the gesture */ } }
  function fc(root) { return root.FC || 30; }
  function xFor(root, f) { return f * fc(root) + fc(root) / 2; }
  function host(root) { return root.document.getElementById('fg-wrap'); }
  function readView(root) { const R = root.NemoNativeLayerRangeDesktop; try { return R && typeof R.keyTracks === 'function' ? R.keyTracks(root) : null; } catch (_) { return null; } }
  function owner(root) { const K = root.NemoNativeMotionKeyEdit; try { return K && typeof K.current === 'function' ? K.current(root.document) : null; } catch (_) { return null; } }
  function height(root, s) {
    if (s.height) return Math.max(MIN_H, Math.min(MAX_H, s.height));
    const w = host(root);
    return Math.max(MIN_H, w ? w.clientHeight - HDR_OFFSET : 0);
  }
  // The baseline element ids, so the stylesheet and the Motion marquee exclusion apply; an element the legacy editor made is reused.
  function ensureEl(root, s) {
    const doc = root.document, w = host(root);
    if (!w) return null;
    if (!s.el || !s.el.parentNode) {
      s.el = doc.getElementById('motion-graph');
      if (!s.el) { s.el = doc.createElement('div'); s.el.id = 'motion-graph'; s.el.addEventListener('contextmenu', (e) => { e.preventDefault(); e.stopPropagation(); }); w.appendChild(s.el); }
    }
    if (!s.rh || !s.rh.parentNode) {
      s.rh = doc.getElementById('motion-graph-resize');
      if (!s.rh) { s.rh = doc.createElement('div'); s.rh.id = 'motion-graph-resize'; s.rh.style.cssText = 'position:absolute;left:0;height:7px;cursor:ns-resize;z-index:50;display:none;'; w.appendChild(s.rh); }
      s.rh.title = tr(root, 'hsGraphResize');
      s.rh.addEventListener('mousedown', (e) => { if (!active(root) || !s.on) return; s.rhDrag = { y: e.clientY, h: height(root, s) }; e.preventDefault(); e.stopPropagation(); });
    }
    return s.el;
  }
  function hide(s) { if (s.el) s.el.style.display = 'none'; if (s.rh) s.rh.style.display = 'none'; }

  function render(root) {
    const s = st(root);
    if (!s.on || !active(root)) { hide(s); return; }
    const el = ensureEl(root, s);
    if (!el) return;
    // A drag previews on its own copy; a pending write keeps the last curves until the engine's read is back.
    if (!s.drag) { const view = readView(root); if (view) s.model = Model.curves(view); else if (!s.busy) s.model = []; }
    paint(root, s, el);
  }
  function paint(root, s, el) {
    const W = Math.max(0, (root.state.totalFrames || 0) * fc(root)), H = height(root, s);
    el.style.display = 'block'; el.style.top = HDR_OFFSET + 'px'; el.style.width = W + 'px'; el.style.height = H + 'px';
    s.rh.style.display = 'block'; s.rh.style.top = (HDR_OFFSET + H - RH_INSET) + 'px'; s.rh.style.width = W + 'px';
    const all = s.model.map((t) => { t.raw = Model.sample(t, s.mode); return t; });
    const rg = Model.rangeOf(all.map((t) => t.raw), s.fit), innerH = H - PAD_T - PAD_B;
    const yFor = (v) => PAD_T + innerH - ((v - rg.min) / (rg.max - rg.min)) * innerH;
    s.rg = rg; s.innerH = innerH;
    let svg = '<svg width="' + W + '" height="' + H + '" style="display:block">';
    for (let g = 0; g <= 4; g++) {
      const vv = rg.min + (rg.max - rg.min) * (g / 4), yy = yFor(vv);
      svg += '<line x1="0" y1="' + yy + '" x2="' + W + '" y2="' + yy + '" stroke="var(--border)" stroke-width="1" opacity="0.5"/>';
      svg += '<text x="4" y="' + (yy - 3) + '" font-size="9" fill="var(--text-dim)">' + (Math.round(vv * 10) / 10) + '</text>';
    }
    const px = xFor(root, root.state.currentFrame);
    svg += '<line x1="' + px + '" y1="0" x2="' + px + '" y2="' + H + '" stroke="var(--accent)" stroke-width="1" opacity="0.8"/>';
    all.forEach((t, ti) => {
      const col = COLORS[t.prop + '.' + t.dim] || '#8ab4f8';
      if (t.raw.length) svg += '<path d="' + t.raw.map((p, i) => (i ? 'L' : 'M') + xFor(root, p[0]).toFixed(1) + ' ' + yFor(p[1]).toFixed(1)).join(' ') + '" fill="none" stroke="' + col + '" stroke-width="1.8" stroke-linejoin="round"/>';
      if (s.mode !== 'value') return;
      t.keys.forEach((k, ki) => {
        const sel = k.selected === true;
        svg += '<circle class="mg-key" data-t="' + ti + '" data-k="' + ki + '" cx="' + xFor(root, k.frame).toFixed(1) + '" cy="' + yFor(k.v[t.dim]).toFixed(1) +
          '" r="' + (sel ? HANDLE_R + 1.5 : HANDLE_R) + '" fill="' + (sel ? '#fff' : col) + '" stroke="' + col + '" stroke-width="2"/>';
      });
      for (let i = 0; i < t.keys.length - 1; i++) {
        const a = t.keys[i], b = t.keys[i + 1], cps = a.curvePoints || [];
        if (a.hold) continue;
        for (let w = 1; w < cps.length - 1; w++) {
          const cx = xFor(root, a.frame + (b.frame - a.frame) * cps[w].x), cy = yFor(a.v[t.dim] + (b.v[t.dim] - a.v[t.dim]) * cps[w].y);
          svg += '<circle class="mg-ease" data-t="' + ti + '" data-s="' + i + '" data-w="' + w + '" cx="' + cx.toFixed(1) + '" cy="' + cy.toFixed(1) +
            '" r="3" fill="var(--panel)" stroke="' + col + '" stroke-width="1.5" opacity="0.9"/>';
        }
      }
    });
    svg += '</svg>';
    const M = root.SMMotion;
    const legend = all.map((t) => {
      const col = COLORS[t.prop + '.' + t.dim] || '#8ab4f8', suf = (DIM_SUFFIX[t.prop] || [''])[t.dim] || '';
      const nm = M && typeof M.propLabel === 'function' ? M.propLabel(t.prop) : t.prop;
      return '<span style="color:' + col + ';margin-right:12px">&#9632;&nbsp;' + nm + (suf ? '&nbsp;' + suf : '') + '</span>';
    }).join('') || '<span style="margin-right:12px">' + tr(root, EMPTY) + '</span>';
    const w = host(root);
    el.innerHTML = svg + '<div class="mg-legend" style="left:' + ((w ? w.scrollLeft : 0) + 8) + 'px">' + legend +
      '<span style="color:var(--text-dim);margin-left:6px">' + tr(root, s.mode === 'speed' ? 'mgraphModeSpeed' : 'mgraphModeValue') + (s.fit ? ' · ' + tr(root, 'mgraphFrozen') : '') + '</span></div>';
    s.svg = el.querySelector('svg');
  }
  function schedule(root) {
    const s = st(root);
    if (s.queued) return;
    s.queued = true;
    const run = () => { s.queued = false; render(root); };
    if (typeof root.requestAnimationFrame === 'function') root.requestAnimationFrame(run); else run();
  }

  // ---- interaction ----
  function localPt(s, e) { const r = s.svg.getBoundingClientRect(); return { x: e.clientX - r.left, y: e.clientY - r.top }; }
  function onDown(root, e) {
    const s = st(root), tgt = e.target;
    if (!s.on || s.busy || !active(root) || !tgt || !tgt.classList || !s.el || !s.el.contains(tgt)) return;
    const isKey = tgt.classList.contains('mg-key'), isEase = tgt.classList.contains('mg-ease');
    if (!isKey && !isEase) return;
    e.preventDefault(); e.stopPropagation();
    const t = s.model[+tgt.dataset.t];
    if (!t) return;
    if (isEase) {
      const a = t.keys[+tgt.dataset.s];
      if (a && Array.isArray(a.curvePoints)) s.drag = { kind: 'ease', t, seg: +tgt.dataset.s, wi: +tgt.dataset.w, from: a.curvePoints, start: localPt(s, e) };
      return;
    }
    const k = t.keys[+tgt.dataset.k], view = readView(root);
    if (!k || !view) { toast(root, UNAVAILABLE); return; }
    // The shared key selection, as the baseline: a click selects the key, Shift adds it; an already selected key keeps the selection.
    const addr = Model.address(t.track, k.frame), cur = Model.selectedAddresses(view);
    const already = cur.some((a) => Model.sameKey(a, addr));
    const next = already ? cur : e.shiftKey ? cur.concat([addr]) : [addr];
    if (!already && view.selectKeys(next) !== true) { toast(root, 'The key selection was not accepted.'); return; }
    if (!already && !e.shiftKey) s.model.forEach((m) => m.keys.forEach((o) => { o.selected = false; }));
    t.keys.forEach((o) => { if (o.frame === k.frame) o.selected = true; });
    s.drag = { kind: 'key', t, key: k, addr, selection: next, startFrame: k.frame, startV: k.v[t.dim], start: localPt(s, e), axis: null };
    paint(root, s, s.el);
  }
  function onMove(root, e) {
    const s = st(root);
    if (s.rhDrag) { s.height = Math.max(MIN_H, Math.min(MAX_H, s.rhDrag.h + (e.clientY - s.rhDrag.y))); schedule(root); return; }
    const d = s.drag;
    if (!d) return;
    const p = localPt(s, e), perPx = (s.rg.max - s.rg.min) / s.innerH;
    if (d.kind === 'key') {
      const dx = p.x - d.start.x, dy = p.y - d.start.y;
      // One write per gesture: the first move past 3 px decides whether it edits the value or the time of the key.
      if (!d.axis) { if (Math.max(Math.abs(dx), Math.abs(dy)) < AXIS_PX) return; d.axis = Math.abs(dx) > Math.abs(dy) ? 'time' : 'value'; }
      const k = d.key, keys = d.t.keys;
      if (d.axis === 'value') k.v[d.t.dim] = d.startV - dy * perPx;
      else { k.frame = Model.timeTarget(keys, k, d.startFrame + Math.round(dx / fc(root)), root.state.totalFrames); keys.sort((a, b) => a.frame - b.frame); }
    } else {
      const keys = d.t.keys, a = keys[d.seg], b = keys[d.seg + 1], dim = d.t.dim;
      const va = a.v[dim], vb = b.v[dim], span = (b.frame - a.frame) * fc(root);
      const nx = (p.x - xFor(root, a.frame)) / (span || 1), vy = s.rg.min + (s.innerH - (p.y - PAD_T)) * perPx;
      a.curvePoints = Model.moveWaypoint(d.from, d.wi, nx, Math.abs(vb - va) > 1e-9 ? (vy - va) / (vb - va) : d.from[d.wi].y);
    }
    schedule(root);
  }
  async function onUp(root) {
    const s = st(root);
    if (s.rhDrag) { s.rhDrag = null; return; }
    const d = s.drag;
    if (!d) return;
    s.drag = null;
    let action = null, after = null;
    if (d.kind === 'ease') {
      const a = d.t.keys[d.seg];
      if (JSON.stringify(a.curvePoints) !== JSON.stringify(d.from)) action = { kind: 'write', packet: Model.writePacket(d.t.track, a, a.v, a.curvePoints), frame: a.frame };
    } else if (d.axis === 'value' && d.key.v[d.t.dim] !== d.startV) {
      action = { kind: 'write', packet: Model.writePacket(d.t.track, d.key, d.key.v), frame: d.startFrame };
    } else if (d.axis === 'time' && d.key.frame !== d.startFrame) {
      action = { kind: 'shift', delta: d.key.frame - d.startFrame };
      after = d.selection.map((a) => (Model.sameKey(a, d.addr) ? Model.address(d.t.track, d.key.frame) : a));
    }
    if (!action) { render(root); return; }
    await commit(root, s, action, after ? d.addr : null, after);
  }
  // Runs one native write; a shift moves the grabbed key alone, then the selection it was part of comes back around its new frame.
  async function commit(root, s, action, only, after) {
    const own = owner(root);
    s.busy = true;
    let result = null;
    try {
      if (own && only) { const view = readView(root); if (!view || view.selectKeys([only]) !== true) throw new Error('selection'); }
      result = own ? await own.run(action) : null;
      if (result === true && after) { const view = readView(root); if (view) view.selectKeys(after); }
    } catch (_) { result = null; }
    finally { s.busy = false; }
    if (result === null) toast(root, UNAVAILABLE);
    render(root);
    return result;
  }

  function listen(root) {
    const s = st(root), doc = root.document;
    if (s.listening || !doc || typeof doc.addEventListener !== 'function') return;
    s.listening = true;
    doc.addEventListener('mousedown', (e) => onDown(root, e), true);
    doc.addEventListener('mousemove', (e) => onMove(root, e));
    doc.addEventListener('mouseup', () => { onUp(root); });
    doc.addEventListener('scroll', (e) => {
      if (!s.on || !e.target || e.target.id !== 'fg-wrap' || !s.el) return;
      const lg = s.el.querySelector('.mg-legend');
      if (lg) lg.style.left = (e.target.scrollLeft + 8) + 'px';
    }, true);
    if (typeof root.addEventListener === 'function') root.addEventListener('resize', () => { if (s.on) render(root); });
  }
  function toggle(root, on) {
    const s = st(root);
    s.on = on === undefined ? !s.on : !!on;
    if (!s.on) s.drag = null;
    listen(root);
    const grid = root.document.getElementById('frame-grid'), btn = root.document.getElementById('btn-mgraph');
    if (grid) grid.style.visibility = s.on ? 'hidden' : '';
    if (btn) btn.classList.toggle('on', s.on);
    render(root);
    return s.on;
  }
  function setMode(root, m) { const s = st(root); s.mode = m === 'speed' ? 'speed' : 'value'; s.fit = null; render(root); }
  function freezeRange(root) { const s = st(root); if (s.fit) s.fit = null; else if (s.rg) s.fit = { min: s.rg.min, max: s.rg.max }; render(root); }
  // The timeline repainted its keys (a write landed, a key row opened or closed, the selection changed): redraw from the new read.
  function keysChanged(root) { const s = states.get(root); if (s && s.on && !s.drag) schedule(root); }
  return Object.freeze({
    active, toggle, render, setMode, freezeRange, keysChanged,
    isOn: (root) => st(root).on, mode: (root) => st(root).mode, isFrozen: (root) => !!st(root).fit,
    _test: { onDown, onMove, onUp, state: st }
  });
}));
