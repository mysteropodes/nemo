/* #2371: the model of the Curve editor (Graph Editor) on a native project, as pure functions over the native key read.
 * Baseline: motion-graph.js tracks / sampleCurve / speedOf / rangeOf / onMove and motion.js rawValueAtFrame (@1065e9d8).
 * The read is the property key tracks the timeline draws ({tracks:[{target, property, items:[{frame, selected, v, hold, curvePoints,
 * hIn, hOut}]}]}); every curve is evaluated here exactly as the baseline evaluates its own keys, with the same curve kernel
 * (animation/curve.js) and the same default curve the engine stores. Nothing here reads or writes the document. */
(function (root, factory) {
  const node = typeof module === 'object' && module.exports;
  const api = factory(node ? require('../animation/curve.js') : root.SMAnimationCurve);
  if (node) module.exports = api;
  else root.NemoNativeMotionGraphModel = api;
}(typeof globalThis === 'object' ? globalThis : this, function (Curve) {
  'use strict';
  // The curve a key without authored points eases with (motion.js DEFAULT_CURVE, the engine's default_curve).
  const DEFAULT_CURVE = Object.freeze([{ x: 0, y: 0 }, { x: 0.25, y: 0.156 }, { x: 0.5, y: 0.5 }, { x: 0.75, y: 0.844 }, { x: 1, y: 1 }]);
  const clone = (v) => JSON.parse(JSON.stringify(v));
  const at = (v, dim) => (Array.isArray(v) ? v[dim] : v);
  const SKIPPED = ['timeRemap', 'order']; // other owners, never on the baseline graph either (it reads ld.motion only)

  /* The plotted curves: one entry per dimension of each drawable track. Baseline rule: with keys selected, only the properties
   * that hold a selected key; otherwise every track the timeline shows (natively: the open key rows). The keys are a private copy,
   * shared by the dimensions of one track, so a drag can preview on them without touching the read. */
  function curves(view) {
    const out = [];
    const tracks = ((view && view.tracks) || []).filter((t) => t && !t.remap && !SKIPPED.includes(t.property) && Array.isArray(t.items) &&
      t.items.length && t.items.every((k) => Array.isArray(k.v) && k.v.length === t.items[0].v.length && k.v.every(Number.isFinite)));
    const anySelected = tracks.some((t) => t.items.some((k) => k.selected));
    tracks.forEach((track) => {
      if (anySelected && !track.items.some((k) => k.selected)) return;
      const keys = clone(track.items).sort((a, b) => a.frame - b.frame);
      for (let dim = 0; dim < keys[0].v.length; dim++) out.push({ track, prop: track.property, dim, keys });
    });
    return out;
  }
  // Left key of the segment holding `frame` (callers clamp outside the keyed range first).
  function segmentIndex(keys, frame) {
    let lo = 0, hi = keys.length - 2;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      if (frame < keys[mid].frame) hi = mid - 1;
      else if (frame >= keys[mid + 1].frame) lo = mid + 1;
      else return mid;
    }
    return Math.max(0, Math.min(keys.length - 2, lo));
  }
  /* The raw (keyed) value of a track at `frame`: motion.js rawValueAtFrame, including the spatial bezier of Position. */
  function valueAt(keys, prop, frame) {
    if (frame <= keys[0].frame) return keys[0].v.slice();
    const last = keys[keys.length - 1];
    if (frame >= last.frame) return last.v.slice();
    const a = keys[segmentIndex(keys, frame)], b = keys[segmentIndex(keys, frame) + 1];
    if (a.hold) return a.v.slice();
    const y = Curve.evalCurvePoints(a.curvePoints || DEFAULT_CURVE, (frame - a.frame) / (b.frame - a.frame));
    if (prop === 'position' && ((a.hOut && (a.hOut[0] || a.hOut[1])) || (b.hIn && (b.hIn[0] || b.hIn[1])))) {
      const ho = a.hOut || [0, 0], hi = b.hIn || [0, 0], u = 1 - y;
      const p1x = a.v[0] + ho[0], p1y = a.v[1] + ho[1], p2x = b.v[0] + hi[0], p2y = b.v[1] + hi[1];
      return [u * u * u * a.v[0] + 3 * u * u * y * p1x + 3 * u * y * y * p2x + y * y * y * b.v[0],
        u * u * u * a.v[1] + 3 * u * u * y * p1y + 3 * u * y * y * p2y + y * y * y * b.v[1]];
    }
    return a.v.map((va, d) => va + (b.v[d] - va) * y);
  }
  /* Speed = |dv/dframe|, plotted at the midpoint of each frame pair (baseline speedOf). */
  function speedOf(pts) {
    const sp = [];
    for (let i = 1; i < pts.length; i++) sp.push([(pts[i][0] + pts[i - 1][0]) / 2, Math.abs(pts[i][1] - pts[i - 1][1])]);
    return sp;
  }
  /* One sample per frame between the first and the last key (baseline sampleCurve for a keyed property), in `mode` 'value' | 'speed'. */
  function sample(entry, mode) {
    const keys = entry.keys, f0 = keys[0].frame;
    let f1 = keys[keys.length - 1].frame;
    if (f1 <= f0) f1 = f0 + 1;
    const pts = [];
    for (let f = f0; f <= f1; f++) pts.push([f, at(valueAt(keys, entry.prop, f), entry.dim)]);
    return mode === 'speed' ? speedOf(pts) : pts;
  }
  /* The vertical range: the frozen one, else every plotted sample padded by 12 % (baseline rangeOf). */
  function rangeOf(samples, fit) {
    if (fit) return fit;
    let min = Infinity, max = -Infinity;
    samples.forEach((pts) => (pts || []).forEach((p) => { if (p[1] < min) min = p[1]; if (p[1] > max) max = p[1]; }));
    if (!isFinite(min) || !isFinite(max)) { min = 0; max = 1; }
    if (Math.abs(max - min) < 1e-6) { min -= 1; max += 1; }
    const pad = (max - min) * 0.12;
    return { min: min - pad, max: max + pad };
  }
  /* Where a dragged key lands in time: `wanted`, unless it leaves 0..total-1 or lands on another key of the track; then it stays put
   * (baseline: refused rather than clamped, so a drag never merges two keys). */
  function timeTarget(keys, key, wanted, total) {
    if (!Number.isFinite(wanted) || wanted < 0 || wanted > total - 1) return key.frame;
    return keys.some((o) => o !== key && o.frame === wanted) ? key.frame : wanted;
  }
  /* A dragged ease waypoint (baseline onMove 'ease'): `nx` the new segment fraction, `ny` the value fraction; x stays ordered between
   * its neighbours (0.02 apart), y is kept to -1..2, and the point's manual tangent is dropped. Returns a new array. */
  function moveWaypoint(cps, wi, nx, ny) {
    const out = clone(cps), lo = out[wi - 1].x + 0.02, hi = out[wi + 1].x - 0.02;
    out[wi].x = Math.max(lo, Math.min(hi, nx));
    out[wi].y = Math.max(-1, Math.min(2, Number.isFinite(ny) ? ny : out[wi].y));
    delete out[wi].tx; delete out[wi].ty;
    return out;
  }
  /* The one-key packet of the write route (the key paste at the key's own frame): the key's values and curve; hold is repeated when set,
   * because the paste would otherwise clear it. A key with no authored curve keeps none in the packet (the engine then stores the
   * default curve, which is what such a key already eased with). */
  function writePacket(track, key, values, curvePoints) {
    const out = { dt: 0, v: values.slice() };
    if (key.hold === true) out.hold = true;
    const cps = curvePoints || key.curvePoints;
    if (Array.isArray(cps) && cps.length) out.curvePoints = clone(cps);
    return { tracks: [{ target: clone(track.target), property: track.property, keys: [out] }], count: 1 };
  }
  function address(track, frame) { return { target: { kind: 'property', target: track.target, property: track.property }, frame }; }
  const addressKey = (a) => JSON.stringify([a.target.target.contextId, a.target.target.layerUid, a.target.target.strokeId === undefined ? null : a.target.target.strokeId, a.target.property, a.frame]);
  function sameKey(a, b) { return addressKey(a) === addressKey(b); }
  function selectedAddresses(view) {
    const out = [];
    ((view && view.tracks) || []).forEach((t) => t.items.forEach((k) => { if (k.selected) out.push(address(t, k.frame)); }));
    return out;
  }
  return Object.freeze({ DEFAULT_CURVE, curves, valueAt, sample, speedOf, rangeOf, timeTarget, moveWaypoint, writePacket, address, sameKey, selectedAddresses });
}));
