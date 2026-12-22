/* Geometry of one eraser sweep. Pure: no document, no presentation, no writer.
 *   capsule / inRecord   the stadium swept between two samples, and the same ring in a record's own space
 *   union(parts)         several swept capsules as ONE ring when their union is one ring without a hole (null otherwise): the engine subtracts one simple
 *                        ring per command, and A minus (c1 u c2) is (A minus c1) minus c2, so one command cuts what several did
 *   plan(input)          every sample waiting since the last cut -> which records to cut and with which ring, one command per record. The hit rule is the
 *                        baseline's (eraseAt: the top-most item under the point, exact before tolerance), judged against what this same sweep already cut
 *                        away. A plan takes as many samples as it can join in one ring per record (not a loop that closes, nor a record left and met
 *                        again): the next plan, on the re-read layer, goes on from there, so no part of the path is ever dropped. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeEraserSweep = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var EPS = 1e-7, SEGMENTS = 32, RING = 150; // a ring of 150 points stays under the 4096-byte command limit
  function round(n) { return Math.round(n * 1000) / 1000; }
  function rounded(points) { return points.map(function (p) { return [round(p[0]), round(p[1])]; }); }
  // buildEraserCapsule: the stadium swept from `a` to `b` at `radius` (a circle for the first sample or a sweep under half a unit), flattened within 0.25.
  function swept(a, b, radius) {
    var r = Math.max(radius, 0.1), k = 2 * Math.max(2, Math.min(20, Math.ceil(Math.PI / (4 * Math.acos(Math.max(0, 1 - 0.25 / Math.max(r, 0.3)))))));
    var sweep = a && Math.hypot(b[0] - a[0], b[1] - a[1]) >= 0.5, out = [], i, t;
    if (!sweep) { for (i = 0; i < 2 * k; i++) { t = Math.PI * i / k; out.push([b[0] + r * Math.cos(t), b[1] + r * Math.sin(t)]); } return out; }
    var angle = Math.atan2(b[1] - a[1], b[0] - a[0]);
    for (i = 0; i <= k; i++) { t = angle - Math.PI / 2 + Math.PI * i / k; out.push([b[0] + r * Math.cos(t), b[1] + r * Math.sin(t)]); }
    for (i = 0; i <= k; i++) { t = angle + Math.PI / 2 + Math.PI * i / k; out.push([a[0] + r * Math.cos(t), a[1] + r * Math.sin(t)]); }
    return out;
  }
  function capsule(a, b, radius) { return rounded(swept(a, b, radius)); }
  // The same polygon in a record's own space: the listed record-to-world matrix [a b c d e f] inverted (null when it is singular or not finite).
  function inRecord(points, m) {
    var det = m[0] * m[3] - m[1] * m[2];
    if (!Number.isFinite(det) || Math.abs(det) < 1e-9) return null;
    return points.map(function (p) { var x = p[0] - m[4], y = p[1] - m[5]; return [round((m[3] * x - m[2] * y) / det), round((-m[1] * x + m[0] * y) / det)]; });
  }
  function box(points) {
    return points.reduce(function (b, p) { return [Math.min(b[0], p[0]), Math.min(b[1], p[1]), Math.max(b[2], p[0]), Math.max(b[3], p[1])]; }, [Infinity, Infinity, -Infinity, -Infinity]);
  }
  function apart(a, b) { return a[2] < b[0] || b[2] < a[0] || a[3] < b[1] || b[3] < a[1]; }
  // The edges of a ring as [ax, ay, ux, uy]: a start and a unit direction. Kept beside the ring: a plan asks for the same few many times.
  var known = typeof WeakMap === 'function' ? new WeakMap() : null;
  function edges(ring) {
    var out = known && known.get(ring);
    if (out) return out;
    out = [];
    ring.forEach(function (a, i) {
      var b = ring[(i + 1) % ring.length], dx = b[0] - a[0], dy = b[1] - a[1], length = Math.sqrt(dx * dx + dy * dy);
      if (length >= EPS) out.push([a[0], a[1], dx / length, dy / length]);
    });
    if (known) known.set(ring, out);
    return out;
  }
  // Signed distance of `p` to the line of the edge a->b, positive on the inner side of a counter-clockwise ring.
  function side(a, b, p) { return ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])) / Math.hypot(b[0] - a[0], b[1] - a[1]); }
  function inside(ring, p) {
    for (var i = 0, all = edges(ring); i < all.length; i++) { var e = all[i]; if (e[2] * (p[1] - e[1]) - e[3] * (p[0] - e[0]) < -EPS) return false; }
    return true;
  }
  // The part [t0, t1] of the segment p->q strictly inside the convex `ring`, or null. An edge the two share is dropped by the later part only (`later`).
  function covered(p, q, ring, later) {
    var t0 = 0, t1 = 1;
    for (var i = 0, all = edges(ring); i < all.length; i++) {
      var e = all[i], dp = e[2] * (p[1] - e[1]) - e[3] * (p[0] - e[0]), dq = e[2] * (q[1] - e[1]) - e[3] * (q[0] - e[0]);
      if (Math.abs(dp) <= EPS && Math.abs(dq) <= EPS) { if (later && (q[0] - p[0]) * e[2] + (q[1] - p[1]) * e[3] > 0) continue; return null; }
      if (dp <= EPS && dq <= EPS) return null;
      if (dp < 0) t0 = Math.max(t0, dp / (dp - dq)); else if (dq < 0) t1 = Math.min(t1, dp / (dp - dq));
      if (t1 - t0 < 1e-9) return null;
    }
    return [t0, t1];
  }
  function area(ring) { return ring.reduce(function (sum, p, i) { var q = ring[(i + 1) % ring.length]; return sum + p[0] * q[1] - q[0] * p[1]; }, 0) / 2; }
  // The outline of the union: every edge piece no other part covers, stitched end to start. More than one loop is a hole or two islands: null.
  function union(parts) {
    if (parts.length === 1) return parts[0];
    var boxes = parts.map(box), pieces = [];
    parts.forEach(function (ring, n) {
      ring.forEach(function (p, i) {
        var q = ring[(i + 1) % ring.length], own = box([p, q]), cuts = [], at = 0;
        if (Math.hypot(q[0] - p[0], q[1] - p[1]) < EPS) return;
        parts.forEach(function (other, m) { if (m === n || apart(own, boxes[m])) return; var c = covered(p, q, other, m < n); if (c) cuts.push(c); });
        cuts.sort(function (a, b) { return a[0] - b[0]; }); cuts.push([1, 1]);
        cuts.forEach(function (c) {
          if (c[0] - at > 1e-9) { var s = at, e = c[0]; pieces.push([[p[0] + (q[0] - p[0]) * s, p[1] + (q[1] - p[1]) * s], [p[0] + (q[0] - p[0]) * e, p[1] + (q[1] - p[1]) * e]]); }
          at = Math.max(at, c[1]);
        });
      });
    });
    if (!pieces.length) return null;
    var out = [], piece = pieces.shift(), start = piece[0];
    for (;;) {
      out.push(piece[0]);
      var end = piece[1], best = -1, near = 1e-4;
      if (!pieces.length) { if (Math.hypot(end[0] - start[0], end[1] - start[1]) > near) return null; break; }
      pieces.forEach(function (other, i) { var d = Math.hypot(other[0][0] - end[0], other[0][1] - end[1]); if (d < near) { near = d; best = i; } });
      if (best < 0) return null;
      piece = pieces.splice(best, 1)[0];
    }
    // A point on the straight side of two joined capsules says nothing; without it the cut adds no needless anchor to the record.
    out = out.filter(function (p, i) { var a = out[(i || out.length) - 1], b = out[(i + 1) % out.length]; return Math.hypot(b[0] - a[0], b[1] - a[1]) < EPS || Math.abs(side(a, b, p)) > 1e-5; });
    var least = Math.max.apply(null, parts.map(area));
    return out.length >= 3 && area(out) >= least - 1e-3 ? out : null;
  }
  // input: points [{ p, r }] in world units, `from` the previous sample (or null), `size` the nominal eraser size, `tolerance(r)`, `paths` bottom first
  // (each with data.strokeId and hitTest), `at(p)` a hit-test point. Returns { used, last, cuts: [{ path, ring, parts }] }: `parts` are the capsules the
  // ring joins, in the order they were drawn, for a caller that has to send them in smaller pieces.
  function plan(input) {
    var bites = {}, order = [], last = input.from, widest = 0, n = 0, ends = [];
    function gone(id, p) { return !!bites[id] && bites[id].some(function (part) { return inside(part, p); }); }
    // Outside its painted bounds a record cannot answer: the hit test itself is the costly part.
    function near(path, p, reach) {
      var b = path.strokeBounds || path.bounds, far = reach + 1;
      return !b || !Number.isFinite(b.width) || p[0] >= b.x - far && p[0] <= b.x + b.width + far && p[1] >= b.y - far && p[1] <= b.y + b.height + far;
    }
    function exact(path, p) { return near(path, p, 0) && !gone(path.data.strokeId, p) && !!path.hitTest(input.at(p), { fill: true, stroke: true, tolerance: 0 }); }
    // Near a record this sweep already cut, the stale outline cannot answer a tolerance test: what is left of it within reach does.
    function reaches(path, p, tolerance) {
      if (!near(path, p, tolerance)) return false;
      if (!bites[path.data.strokeId]) return !!path.hitTest(input.at(p), { fill: true, stroke: true, tolerance: tolerance });
      if (!path.hitTest(input.at(p), { fill: true, stroke: true, tolerance: tolerance })) return false;
      for (var ringAt = 1; ringAt <= 4; ringAt++) for (var i = 0; i < 16; i++) {
        var d = tolerance * ringAt / 4, t = Math.PI * i / 8; if (exact(path, [p[0] + d * Math.cos(t), p[1] + d * Math.sin(t)])) return true; }
      return false;
    }
    function hitAt(p, tolerance) {
      var i;
      for (i = input.paths.length - 1; i >= 0; i--) if (exact(input.paths[i], p)) return input.paths[i];
      for (i = input.paths.length - 1; i >= 0; i--) if (reaches(input.paths[i], p, tolerance)) return input.paths[i];
      return null;
    }
    for (; n < input.points.length && n < SEGMENTS; n++) {
      var to = input.points[n].p, r = input.points[n].r, gap = last ? Math.hypot(to[0] - last[0], to[1] - last[1]) : 0;
      // A sample that moved less than half a unit is the same disc again: it waits for the next one, unless it is the last or presses harder.
      if (n && gap < 0.5 && r <= widest && n < input.points.length - 1) continue;
      var part = swept(last, to, r), steps = last ? Math.min(40, Math.max(1, Math.ceil(gap / Math.max(1, input.size / 4)))) : 1, hits = {};
      for (var i = 1; i <= steps; i++) {
        var hit = hitAt(last ? [last[0] + (to[0] - last[0]) * i / steps, last[1] + (to[1] - last[1]) * i / steps] : to, input.tolerance(r));
        if (hit) hits[hit.data.strokeId] = hit;
      }
      Object.keys(hits).forEach(function (id) { if (!bites[id]) { bites[id] = []; order.push(hits[id]); } bites[id].push(part); });
      last = to; widest = r;
      // The samples a plan may end at: where the sweep then stands and how many capsules each record had by then.
      ends.push({ used: n + 1, last: last, counts: order.map(function (path) { return bites[path.data.strokeId].length; }) });
    }
    // One ring per record over the first samples up to `end`, or null when a record's capsules do not make one that fits a command.
    function rings(end) {
      var out = [];
      for (var k = 0; k < end.counts.length; k++) {
        var parts = bites[order[k].data.strokeId].slice(0, end.counts[k]), ring = union(parts);
        if (!ring || parts.length > 1 && ring.length > RING) return null;
        out.push({ path: order[k], ring: rounded(ring), parts: parts });
      }
      return out;
    }
    if (!ends.length) return { used: n, last: last, cuts: [] };
    // Joining costs more with every capsule, so all of them are tried at once; when that fails, the longest start that works is looked for by halves.
    var cuts = rings(ends[ends.length - 1]), used = n, low = 0, high = ends.length - 1;
    if (!cuts) {
      cuts = rings(ends[0]) || [];
      while (high - low > 1) { var middle = low + high >> 1, some = rings(ends[middle]); if (some) { low = middle; cuts = some; } else high = middle; }
      used = ends[low].used; last = ends[low].last;
    }
    return { used: used, last: last, cuts: cuts };
  }
  // Some of a cut's `parts` as one ring, or null when they do not make one.
  function join(parts) { var ring = union(parts); return ring && rounded(ring); }
  return Object.freeze({ capsule: capsule, join: join, inRecord: inRecord, union: union, plan: plan, area: area, swept: swept });
}));
