/*
 * Ease-influence boxes beside a selected native Motion key (baseline motion.js buildKeyEaseBox / keyEaseInfluence /
 * setSelectedEaseInfluence). Each selected key gets an "in" box on its left (the influence of the segment that ends on it) and an
 * "out" box on its right (the influence of the segment that starts on it). They stay invisible until the key or the box is hovered,
 * like the baseline's hover-revealed boxes. Dragging the number (ui.js `.scrub`, one commit on release) or typing it sets that
 * side's influence on EVERY selected key, through the same single `object.property.track.edit {kind:'influence'}` the key drawer's
 * "Incoming/Outgoing influence" buttons send. This module reads the key view and writes nothing itself.
 */
(function (root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  if (root) root.NemoNativeMotionKeyEaseBox = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  const MARGIN = 0.02; // baseline EASE_INFLUENCE_MARGIN
  const ROOM_PX = 46; // baseline minGapPx: a box is hidden when the neighbouring key is closer than this on screen
  function pct(amount) { return Math.round(Math.max(0, Math.min(1, amount)) * 100); }
  // Baseline easeOutPercent / easeInPercent: null when the key carries no curve (no box, as in the baseline).
  function outPercent(key) {
    const pts = key && key.curvePoints;
    if (!Array.isArray(pts) || pts.length < 2) return null;
    const p = pts[1];
    return p ? pct((p.x - MARGIN) / (0.5 - 2 * MARGIN)) : 0;
  }
  function inPercent(previous) {
    const pts = previous && previous.curvePoints;
    if (!Array.isArray(pts) || pts.length < 2) return null;
    const p = pts[pts.length - 2];
    return p ? pct((1 - p.x - MARGIN) / (0.5 - 2 * MARGIN)) : 0;
  }
  // The two values of one key in its track: {in, out}, each null where the baseline shows no box.
  function influences(track, frame, fc) {
    const keys = (track.items || []).slice().sort((a, b) => a.frame - b.frame);
    const i = keys.findIndex((k) => k.frame === frame);
    if (i < 0) return { in: null, out: null };
    const prev = keys[i - 1], next = keys[i + 1];
    const roomIn = !prev || (frame - prev.frame) * fc >= ROOM_PX, roomOut = !next || (next.frame - frame) * fc >= ROOM_PX;
    return {
      in: prev && roomIn ? inPercent(prev) : null,
      out: next && roomOut ? outPercent(keys[i]) : null,
    };
  }
  function clamp(value) { const n = Number(value); return Number.isFinite(n) ? Math.max(0, Math.min(100, n)) : null; }
  function box(doc, side, value, edit) {
    const label = doc.createElement('label');
    label.className = 'motion-key-ease-box ' + side;
    // The baseline's own titles (motion.js buildKeyEaseBox), French literals there too.
    label.title = side === 'in' ? 'Lissage entrant — glisser ou saisir une influence (0–100 %)' : 'Lissage sortant — glisser ou saisir une influence (0–100 %)';
    const marker = doc.createElement('span');
    marker.className = 'motion-key-ease-marker';
    marker.textContent = side === 'in' ? '◀' : '▶';
    const input = doc.createElement('input');
    input.type = 'number';
    input.className = 'scrub motion-key-ease-input';
    input.min = '0'; input.max = '100'; input.dataset.step = '1'; input.dataset.nativeScrub = 'commit';
    input.value = String(value);
    input.setAttribute('aria-label', side === 'in' ? 'Incoming influence percent' : 'Outgoing influence percent');
    // The press must not reach the grid (marquee) or the key (selection/drag); ui.js's document scrub still sees it.
    ['mousedown', 'click', 'dblclick', 'contextmenu'].forEach((type) => input.addEventListener(type, (e) => e.stopPropagation()));
    label.addEventListener('mousedown', (e) => e.stopPropagation());
    // The grid marquee listens to mousedown in CAPTURE on #fg-wrap, before this box. Cancelling the pointerdown suppresses
    // that mousedown; an unfocused input is already cancelled by ui.js, which starts its scrub from the same event.
    label.addEventListener('pointerdown', (e) => { if (e.target !== input || doc.activeElement === input) e.preventDefault(); });
    input.addEventListener('keydown', (e) => { e.stopPropagation(); if (e.key === 'Escape') { input.value = String(value); input.blur(); } });
    input.addEventListener('pointerdown', () => {
      label.classList.add('dragging');
      const done = () => { label.classList.remove('dragging'); doc.removeEventListener('pointerup', done); doc.removeEventListener('pointercancel', done); };
      doc.addEventListener('pointerup', done); doc.addEventListener('pointercancel', done);
    });
    input.addEventListener('change', () => {
      label.classList.remove('dragging');
      const v = clamp(input.value);
      if (v === null) { input.value = String(value); return; }
      input.value = String(v);
      if (v !== value) edit({ kind: 'influence', side, percent: v });
    });
    if (side === 'in') { label.appendChild(input); label.appendChild(marker); } else { label.appendChild(marker); label.appendChild(input); }
    return label;
  }
  // ctx: {doc, nodes: key buttons ([data-key-track][data-frame][data-selected]), tracks: the key view's tracks,
  //       identity(track) -> the same string as node.dataset.keyTrack, fc: pixels per frame, edit(action)}
  // Removes the previous boxes (`previous`) and returns the new ones; the caller removes them when its keys are cleared.
  function draw(ctx, previous) {
    const prev = previous || [];
    const attached = prev.length > 0 && prev.every((n) => n.parentNode);
    // Never replace a box the user is typing in or scrubbing: refreshes come on every frame and playback tick.
    if (attached && ctx && ctx.doc && prev.some((n) => n.classList.contains('dragging') || n.contains(ctx.doc.activeElement))) return prev;
    const plan = [];
    if (ctx && ctx.doc && Array.isArray(ctx.nodes) && Array.isArray(ctx.tracks) && typeof ctx.edit === 'function') {
      const byId = new Map(ctx.tracks.map((t) => [ctx.identity(t), t]));
      // One key owns the boxes, as in the baseline (isPrimarySelectedKey falls back to the last selected key);
      // the edit itself applies to every selected key.
      const chosen = ctx.nodes.filter((n) => n.parentNode && n.dataset.selected === 'true').slice(-1);
      chosen.forEach((node) => {
        const track = byId.get(node.dataset.keyTrack), frame = Number(node.dataset.frame);
        if (track && Number.isFinite(frame)) plan.push({ node, values: influences(track, frame, ctx.fc) });
      });
    }
    const sig = JSON.stringify(plan.map((p) => [p.node.dataset.keyTrack, p.node.dataset.frame, p.node.style.left, p.node.style.top, p.values.in, p.values.out]));
    if (attached && prev.sig === sig && prev.anchors && prev.anchors.every((n, i) => plan[i] && plan[i].node === n)) return prev;
    prev.forEach((n) => { if (n.parentNode) n.parentNode.removeChild(n); });
    const out = [];
    plan.forEach(({ node, values }) => {
      let anchor = node;
      ['in', 'out'].forEach((side) => {
        if (values[side] === null) return;
        const el = box(ctx.doc, side, values[side], ctx.edit);
        el.style.left = node.style.left; el.style.top = node.style.top;
        anchor.after(el); anchor = el; out.push(el);
      });
    });
    out.sig = sig; out.anchors = plan.map((p) => p.node);
    return out;
  }
  return Object.freeze({ draw, influences, outPercent, inPercent });
}));
