/* Motion-arc handles of a native tween (#2358). The baseline drew them in renderArcs (tweens.js) for the Select tool: for the
 * span of the two consecutive drawn keys around the playhead, every matched pair whose stroke is selected gets a dashed arc
 * from its A anchor to its B anchor, two endpoint dots and an out / in handle on a thin connector; dragging a handle
 * (select-bridge mode 'arc') moved it and the drop regenerated the tween as one undo entry. Here the pairs, anchors and handles
 * come from the native read `query.document.object.tween.arcs` (the generator's own matcher), the drawing joins the native
 * Select overlay's SVG (native-select-overlay.js calls draw()), the drag is a local preview only, and the drop is ONE native
 * `tween.arc` command through NemoNativeTweenUI.arc. No document state, mirror or Paper writer lives here. Sizes are screen
 * pixels (the baseline's 1/zoom), mapped through the presented canvas transform, so canvas rotation and zoom follow. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else { root.NemoNativeTweenArcs = api; api.install(root); }
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var NS = 'http://www.w3.org/2000/svg', READ = 'query.document.object.tween.arcs';
  var COLORS = ['#ff6b6b', '#4ecdc4', '#ffe66d', '#a29bfe', '#fd79a8', '#00cec9'];
  var HIT = 14, MAX_IDS = 128, MAX_PAGES = 64;
  var states = new WeakMap();
  function state(root) {
    var s = states.get(root);
    if (!s) { s = { key: null, data: null, svg: null, c: null, group: null, handles: [], drag: null, installed: false }; states.set(root, s); }
    return s;
  }
  function at(V, x, y) { return [V[0] * x + V[2] * y + V[4], V[1] * x + V[3] * y + V[5]]; }
  function back(V, x, y) {
    var det = V[0] * V[3] - V[1] * V[2], dx = x - V[4], dy = y - V[5];
    return det ? [(V[3] * dx - V[2] * dy) / det, (V[0] * dy - V[1] * dx) / det] : null;
  }
  function node(root, tag, attrs) {
    var n = root.document.createElementNS(NS, tag);
    Object.keys(attrs).forEach(function (k) { n.setAttribute(k, attrs[k]); });
    return n;
  }
  // What the baseline renderArcs needed, or null: Select tool, the native tween owner, the scene root (an entered
  // component has no native arc route yet), and the active layer's selected stroke ids at the playhead.
  function scope(root, shown) {
    try {
      var st = root.state, ui = root.NemoNativeTweenUI, tween = root.NemoNativeObjectTween && root.NemoNativeObjectTween.desktop(root);
      if (!st || st.tool !== 'select' || !ui || !ui.active(root) || !tween) return null;
      var context = root.NemoNativeComponentContext;
      if (context && typeof context.contextId === 'function' && context.contextId(root) !== 'scene-root') return null;
      var index = st.activeLayerIdx, uid = tween.layerUid(index), row = st.layers && st.layers[index];
      if (typeof uid !== 'string' || !uid || !row || row.layerUid !== uid || !Number.isSafeInteger(st.currentFrame)) return null;
      var ids = [];
      (shown || []).forEach(function (p) {
        var id = p && p.data && p.data.strokeId;
        if (typeof id === 'string' && id && id.length <= 255 && ids.indexOf(id) < 0) ids.push(id);
      });
      return ids.length ? { layer: index, layerUid: uid, frame: st.currentFrame, ids: ids.slice(0, MAX_IDS) } : null;
    } catch (_) { return null; }
  }
  // Every page of the read for one target, pinned to one revision: {from, to, items}, or null when no native session is
  // presented. A refused, uncorrelated or malformed answer rejects with its reason, which draw() reports.
  function fetch(root, t) {
    var P = root.NemoNativeObjectProject, session = P && P.desktop(root), info = session && session.isActive() && session.info();
    if (!info || typeof session.runResourceQuery !== 'function' || typeof session.requestId !== 'function') return Promise.resolve(null);
    var failed = function (reason) { throw new Error(reason); };
    return session.runResourceQuery(async function (context) {
      var items = [], cursor = 0;
      for (var page = 0; page < MAX_PAGES; page++) {
        var request = { apiVersion: 2, requestId: session.requestId('tween-arcs'), instanceId: info.instanceId, documentId: info.documentId,
          operation: READ, payload: { atRevision: info.contentRevision, documentSnapshotId: info.documentSnapshotId, contextId: 'scene-root',
            layerUid: t.layerUid, frame: t.frame, strokeIds: t.ids, cursor: cursor } };
        var reply = await context.dispatch(request), r = reply && reply.ok === true && reply.requestId === request.requestId && reply.result;
        if (!r) failed(reply && reply.ok === false && reply.error ? 'refused: ' + reply.error.code : 'uncorrelated answer');
        if (r.atRevision !== info.contentRevision || !Array.isArray(r.items)) failed('answer not at the pinned revision');
        if (r.from === null) return { from: null, to: null, items: [] };
        items = items.concat(r.items);
        if (r.nextCursor === null) return { from: r.from, to: r.to, items: items };
        if (!(r.nextCursor > cursor)) failed('page cursor did not advance');
        cursor = r.nextCursor;
      }
      failed('page budget exceeded');
    });
  }
  // A failed read draws no arc, as before, but is never silent: the reason goes to the console once until it changes
  // (#2358: the desktop transport refused the read before it left the page, and nothing said so).
  function report(root, s, error) {
    var reason = String((error && error.message) || error);
    if (s.reported === reason) return;
    s.reported = reason;
    try { if (root.console) root.console.warn('Nemo motion arcs: the arc read failed (' + reason + ')'); } catch (_) { /* reporting never breaks drawing */ }
  }
  // The baseline renderArcs drawing, item by item (a multi-pair selection draws all of them white and faint).
  function paint(root, s) {
    if (s.group) { s.group.remove(); s.group = null; }
    s.handles = [];
    var data = s.data, svg = s.svg, c = s.c;
    // The Select overlay calls draw() on its fresh SVG BEFORE attaching it to the page (native-select-overlay.js refresh), so a
    // connected-only test here dropped the arcs on every redraw of the selection (a hover, a resize, a new presentation).
    if (!data || !data.items.length || !svg || !c) return;
    var V = c.V, k = c.pin.canvasW / c.bounds.width, multi = data.items.length > 1, g = node(root, 'g', {});
    data.items.forEach(function (item, di) {
      var col = multi ? '#ffffff' : COLORS[di % COLORS.length], pts = [];
      for (var i = 0; i <= 24; i++) {
        var t = i / 24, u = 1 - t, w = [u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t];
        pts.push(at(V, w[0] * item.a[0] + w[1] * item.out[0] + w[2] * item.in[0] + w[3] * item.b[0],
          w[0] * item.a[1] + w[1] * item.out[1] + w[2] * item.in[1] + w[3] * item.b[1]).join(','));
      }
      g.appendChild(node(root, 'polyline', { points: pts.join(' '), fill: 'none', stroke: col, 'stroke-opacity': multi ? 0.3 : 0.6,
        'stroke-width': (multi ? 1 : 2) * k, 'stroke-dasharray': 6 * k + ' ' + 4 * k }));
      [item.a, item.b].forEach(function (p) {
        var q = at(V, p[0], p[1]);
        g.appendChild(node(root, 'circle', { cx: q[0], cy: q[1], r: (multi ? 2.5 : 4) * k, fill: col, opacity: multi ? 0.45 : 0.8 }));
      });
      [['out', item.a], ['in', item.b]].forEach(function (pair) {
        var end = at(V, pair[1][0], pair[1][1]), h = at(V, item[pair[0]][0], item[pair[0]][1]);
        g.appendChild(node(root, 'line', { x1: end[0], y1: end[1], x2: h[0], y2: h[1], stroke: col, 'stroke-opacity': multi ? 0.25 : 0.5,
          'stroke-width': (multi ? 0.8 : 1) * k }));
        g.appendChild(node(root, 'circle', { cx: h[0], cy: h[1], r: (multi ? 3 : 6) * k, fill: '#ffffff', 'fill-opacity': multi ? 0.5 : 0.95,
          stroke: col, 'stroke-width': (multi ? 1 : 2) * k }));
        s.handles.push({ which: pair[0], item: item, at: h });
      });
    });
    svg.appendChild(g); s.group = g;
  }
  // Called by native-select-overlay.js for every (re)draw of the selection, with its fresh SVG and canvas mapping `c`.
  function draw(root, svg, c, shown) {
    var s = state(root);
    s.svg = svg; s.c = c;
    if (s.drag) { paint(root, s); return; }
    var t = scope(root, shown);
    if (!t) { s.key = null; s.data = null; paint(root, s); return; }
    var key = JSON.stringify([c.ctx, t.layerUid, t.frame, t.ids]);
    if (key === s.key) { paint(root, s); return; }
    s.key = key; s.data = null; s.target = t; paint(root, s);
    fetch(root, t).catch(function (error) { report(root, s, error); return null; }).then(function (data) {
      if (data) s.reported = null;
      if (s.key !== key || s.drag) return;
      s.data = data && data.from !== null ? { from: data.from, to: data.to, items: data.items } : null;
      paint(root, s);
      // The overlay dropped the SVG this read was asked for (the native queue hid the presentation while the read was pending):
      // ask it for one redraw, which paints the answer into its new SVG.
      var overlay = root.NemoNativeSelectOverlay;
      if (s.data && !(s.svg && s.svg.isConnected) && overlay && typeof overlay.notify === 'function') overlay.notify(root);
    });
  }
  function viewBoxPoint(s, e) {
    var c = s.c;
    return [(e.clientX - c.bounds.left) * c.pin.canvasW / c.bounds.width, (e.clientY - c.bounds.top) * c.pin.canvasH / c.bounds.height];
  }
  // Grab: the first handle within 14 screen px (baseline hitTestArc), before any other Select gesture sees the press.
  function down(root, e) {
    var s = state(root);
    if (e.button !== 0 || s.drag || !s.handles.length || !s.group || !s.group.isConnected || !root.state || root.state.tool !== 'select') return;
    var p = viewBoxPoint(s, e), tol = HIT * s.c.pin.canvasW / s.c.bounds.width;
    var hit = s.handles.find(function (h) { return Math.hypot(h.at[0] - p[0], h.at[1] - p[1]) < tol; });
    if (!hit) return;
    e.preventDefault(); e.stopImmediatePropagation();
    var items = s.data.items.map(function (item) { return Object.assign({}, item); });
    s.drag = { pointerId: e.pointerId, which: hit.which, index: s.data.items.indexOf(hit.item), base: s.data, moved: false, world: null };
    s.data = { from: s.drag.base.from, to: s.drag.base.to, items: items };
    var move = function (ev) {
      if (ev.pointerId !== s.drag.pointerId) return;
      ev.preventDefault(); ev.stopImmediatePropagation();
      var q = viewBoxPoint(s, ev), world = back(s.c.V, q[0], q[1]);
      if (!world) return;
      s.drag.moved = true; s.drag.world = world;
      s.data.items[s.drag.index][s.drag.which] = world;
      paint(root, s);
    };
    var up = function (ev) {
      if (ev.pointerId !== s.drag.pointerId) return;
      ev.preventDefault(); ev.stopImmediatePropagation();
      root.removeEventListener('pointermove', move, true);
      root.removeEventListener('pointerup', up, true);
      root.removeEventListener('pointercancel', up, true);
      finish(root, s, ev.type === 'pointerup');
    };
    root.addEventListener('pointermove', move, true);
    root.addEventListener('pointerup', up, true);
    root.addEventListener('pointercancel', up, true);
  }
  // Drop: the handle's offset from its anchor (the A anchor for out, B for in: baseline setArcHandle) as one native command.
  // A press without a move, or a cancelled pointer, writes nothing.
  function finish(root, s, commit) {
    var drag = s.drag, t = s.target;
    s.drag = null;
    if (!commit || !drag.moved || !t) { s.data = drag.base; paint(root, s); return null; }
    var item = drag.base.items[drag.index], anchor = drag.which === 'out' ? item.a : item.b;
    var key = s.key = null, sent = root.NemoNativeTweenUI.arc(root, { layer: t.layer, from: drag.base.from, to: drag.base.to,
      matchIndex: item.matchIndex, which: drag.which, offset: [drag.world[0] - anchor[0], drag.world[1] - anchor[1]] });
    // A refused or unconfirmed drop leaves the stored arc: the handle goes back to where the read put it.
    return Promise.resolve(sent).then(function (result) {
      if (!(result && result.status === 'applied') && s.key === key && !s.drag) { s.data = drag.base; paint(root, s); }
      return result;
    });
  }
  function install(root) {
    var s = state(root);
    if (s.installed || !root.document || typeof root.addEventListener !== 'function') return;
    s.installed = true;
    // Capture on the window: it runs before the Select tool's own canvas listeners, whatever their registration order.
    root.addEventListener('pointerdown', function (e) { down(root, e); }, true);
  }
  return Object.freeze({ draw: draw, install: install, READ: READ });
}));
