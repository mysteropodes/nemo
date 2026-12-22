/* Native Select presentation (#2372): the selection outline, oriented box with its 8 handles and the hover box, drawn as a
 * disposable SVG over the canvas. A native object project builds no Paper items and the native renderer has no Select overlay
 * producer, so a successful pick was invisible. This mirrors subselect-bridge's draw(): position:fixed, pointer-events:none,
 * viewBox canvasW x canvasH, world points mapped through NemoNativeViewportUnderlay.canvasMapping. Presentation only: it reads
 * root.selectedPaths (transient, never-inserted Paper paths) and owns no document state and no writer. Baseline look (1065e9d8
 * engine-bridge buildTransformBoxItems / buildHoverBoxItems): blue [74,158,255] box 1px at 0.8 alpha, 8 white handles with a
 * blue 1.2px edge and a 3.5px half-size, hover box 1.5px at 0.86 alpha, all sizes in screen pixels. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeSelectOverlay = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var NS = 'http://www.w3.org/2000/svg', BLUE = 'rgb(74,158,255)', HANDLE = 3.5;
  var states = new WeakMap();
  function state(root) {
    var s = states.get(root);
    if (!s) {
      s = { svg: null, sel: null, hov: null, prev: null, sig: '', scheduled: false, busy: false, next: null, waiting: [] }; states.set(root, s);
      // A window resize moves the canvas rectangle; it is an event, not something to poll for (#2372 REV-7).
      if (typeof root.addEventListener === 'function') root.addEventListener('resize', function () { notify(root); });
    }
    return s;
  }
  // What the overlay maps through, or null when no native presentation is current. `ctx` is the pick context (tool, mode,
  // frame, layer, document revision): a part drawn under another context is stale and is dropped.
  function capture(root) {
    try {
      var I = root.NemoSelectCanvasIntent, M = root.NemoNativeViewportUnderlay && root.NemoNativeViewportUnderlay.canvasMapping;
      var shown = I && M && I.presentedState(root), el = shown && root.document.getElementById('drawing-canvas');
      if (!el) return null;
      var r = el.getBoundingClientRect();
      if (!(r.width > 0 && r.height > 0) || !(shown.pin.canvasW > 0) || !(shown.pin.canvasH > 0)) return null;
      return { ctx: I.pickContext(root), pin: shown.pin, bounds: { left: r.left, top: r.top, width: r.width, height: r.height },
        V: M.transform({ presentation: shown.presentation }, false) };
    } catch (_) { return null; }
  }
  function at(V, x, y) { return [V[0] * x + V[2] * y + V[4], V[1] * x + V[3] * y + V[5]]; }
  function node(root, tag, attrs) {
    var n = root.document.createElementNS(NS, tag);
    Object.keys(attrs).forEach(function (k) { n.setAttribute(k, attrs[k]); });
    return n;
  }
  function line(root, extra) {
    return Object.assign({ fill: 'none', 'vector-effect': 'non-scaling-stroke' }, extra);
  }
  // The selection's oriented box (tools.js orientedSelBox): the union of the paths' bounds, or, when every path carries the
  // same data.boxAngle, the tight box in the de-rotated space mapped back to world around the union's centre. A mixed
  // selection falls back to the axis-aligned union, as in the baseline. Returns the four world corners and the 8 handles.
  function orientedBox(root, paths) {
    var list = (paths || []).filter(function (p) { return p && p.bounds; });
    if (!list.length) return null;
    var union = function (rects) {
      return rects.reduce(function (u, r) {
        return u ? { left: Math.min(u.left, r.left), top: Math.min(u.top, r.top), right: Math.max(u.right, r.right), bottom: Math.max(u.bottom, r.bottom) } : { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
      }, null);
    };
    var b = union(list.map(function (p) { return p.bounds; }));
    var angle = (list[0].data && list[0].data.boxAngle) || 0;
    var pivot = { x: (b.left + b.right) / 2, y: (b.top + b.bottom) / 2 };
    var mixed = list.some(function (p) { return Math.abs(((p.data && p.data.boxAngle) || 0) - angle) > 0.01; });
    var Point = root.Point || (root.paper && root.paper.Point);
    if (angle && !mixed && Point && typeof list[0].clone === 'function') {
      b = union(list.map(function (p) {
        var c = p.clone({ insert: false }), r;
        c.rotate(-angle, new Point(pivot.x, pivot.y)); r = c.bounds; c.remove();
        return r;
      }));
    } else angle = 0;
    var rad = angle * Math.PI / 180, cos = Math.cos(rad), sin = Math.sin(rad);
    var pt = function (x, y) {
      var dx = x - pivot.x, dy = y - pivot.y;
      return angle ? [pivot.x + dx * cos - dy * sin, pivot.y + dx * sin + dy * cos] : [x, y];
    };
    var mx = (b.left + b.right) / 2, my = (b.top + b.bottom) / 2;
    var mid = pt(mx, my);
    return { center: { x: mid[0], y: mid[1] }, width: b.right - b.left, height: b.bottom - b.top, angle: angle,
      corners: [pt(b.left, b.top), pt(b.right, b.top), pt(b.right, b.bottom), pt(b.left, b.bottom)],
      handles: [pt(b.left, b.top), pt(mx, b.top), pt(b.right, b.top), pt(b.right, my), pt(b.right, b.bottom), pt(mx, b.bottom), pt(b.left, b.bottom), pt(b.left, my)] };
  }
  function outline(V, p) {
    var segs = p && p.segments;
    if (!segs || segs.length < 2) return '';
    var w = function (x, y) { return at(V, x, y).join(' '); }, start = segs[0].point, d = 'M ' + w(start.x, start.y);
    var curve = function (a, c) {
      d += ' C ' + w(a.point.x + a.handleOut.x, a.point.y + a.handleOut.y) + ' ' + w(c.point.x + c.handleIn.x, c.point.y + c.handleIn.y) + ' ' + w(c.point.x, c.point.y);
    };
    for (var i = 1; i < segs.length; i++) curve(segs[i - 1], segs[i]);
    if (p.closed) { curve(segs[segs.length - 1], segs[0]); d += ' Z'; }
    return d;
  }
  // The box of a selection carried by the world affine `m` (a turn of `turn` degrees), when it stays a rectangle along its own axes; null otherwise.
  function carried(box, m, turn) {
    var to = function (p) { return [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]; }, c = box.corners.map(to), mid = to([box.center.x, box.center.y]);
    var ex = c[1][0] - c[0][0], ey = c[1][1] - c[0][1], fx = c[3][0] - c[0][0], fy = c[3][1] - c[0][1], w = Math.hypot(ex, ey), h = Math.hypot(fx, fy);
    var angle = (box.angle || 0) + (turn || 0), rad = angle * Math.PI / 180;
    if (m[0] * m[3] - m[1] * m[2] <= 0 || Math.hypot(ex - w * Math.cos(rad), ey - w * Math.sin(rad)) > 1e-6 * (w + 1) || Math.abs(ex * fx + ey * fy) > 1e-6 * (w * h + 1)) return null;
    return { center: { x: mid[0], y: mid[1] }, width: w, height: h, angle: angle, corners: c, handles: box.handles.map(to) };
  }
  // The outlines of a selection of many items under a drag: drawn once and moved as one group, so the drawing keeps up with the pointer.
  function group(root, s, V, paths, m) {
    var key = V.join(), d = V[0] * V[3] - V[1] * V[2], g = s.lines;
    if (!g || g.paths !== paths || g.key !== key) {
      g = s.lines = { paths: paths, key: key, node: node(root, 'g', {}) };
      paths.forEach(function (p) { stroke(root, g.node, V, p); });
    }
    var mul = function (a, b) { return [a[0] * b[0] + a[2] * b[1], a[1] * b[0] + a[3] * b[1], a[0] * b[2] + a[2] * b[3], a[1] * b[2] + a[3] * b[3],
      a[0] * b[4] + a[2] * b[5] + a[4], a[1] * b[4] + a[3] * b[5] + a[5]]; };
    var back = [V[3] / d, -V[1] / d, -V[2] / d, V[0] / d, (V[2] * V[5] - V[3] * V[4]) / d, (V[1] * V[4] - V[0] * V[5]) / d];
    g.node.setAttribute('transform', 'matrix(' + mul(V, mul(m, back)).join(' ') + ')');
    return g.node;
  }
  function stroke(root, into, V, p) {
    var d = outline(V, p);
    if (d) into.appendChild(node(root, 'path', line(root, { d: d, stroke: BLUE, 'stroke-opacity': '0.8', 'stroke-width': '1' })));
  }
  function polygon(root, V, box, extra) {
    return node(root, 'polygon', line(root, Object.assign({ points: box.corners.map(function (c) { return at(V, c[0], c[1]).join(','); }).join(' ') }, extra)));
  }
  function remove(s) { if (s.svg) { s.svg.remove(); s.svg = null; } s.sig = ''; }
  // The pick context now. Unlike capture() it needs no readable presentation, so a selection's end (tool, frame, layer or revision
  // change) is told apart from the presentation merely being unreadable for a moment.
  function ctxNow(root) { try { return root.NemoSelectCanvasIntent.pickContext(root); } catch (_) { return null; } }
  // The single (re)draw. A part whose context no longer holds is dropped here, so show/hover/the watcher cannot disagree.
  // The native queue reports no presentation while any command is pending (the pick's own repaint, a hover read): that is
  // "cannot draw yet", never "selection ended" - the parts are kept, the svg is hidden and a bounded retry redraws it once readable.
  function refresh(root, force) {
    var s = state(root), c = capture(root), paths = root.selectedPaths, ctx = ctxNow(root), held = !!s.hold && sameScope(s.hold, ctx);
    if (s.sel && ((ctx !== s.sel.ctx && !held) || s.sel.paths !== paths || s.sel.count !== paths.length)) {
      // Kept for follow() only when the document revision alone moved under this very selection (an Undo/Redo restore or a commit).
      s.lost = s.sel.paths === paths && s.sel.count === paths.length && sameScope(s.sel.ctx, ctx) ? s.sel : null;
      s.sel = null; force = true;
      // The context the selection was drawn for ended (frame, layer, tool): an edit of it still waiting in the style panel commits now (RV6-STYLE).
      var style = root.NemoNativeSelectionStyle;
      if (style && typeof style.flush === 'function') style.flush(root);
    }
    if (s.hov && ctx !== s.hov.ctx) { s.hov = null; force = true; }
    if (s.prev && ctx !== s.prev.ctx && !held) { s.prev = null; force = true; }
    if (!s.sel && !s.hov && !s.prev) { remove(s); s.retry = 0; return; }
    if (!c) { if (!held && (force || s.retry >= 40)) remove(s); if (force) s.sig = ''; if ((s.retry = (s.retry || 0) + 1) <= 40) notify(root); return; }
    s.retry = 0;
    var sig = JSON.stringify([c.V, c.bounds, c.pin.canvasW, c.pin.canvasH]);
    if (!force && s.svg && sig === s.sig) return;
    // A carried selection keeps its outlines on the page (putting thousands of them back costs a frame or more): only the rest is drawn again.
    var kept = s.prev && s.prev.by && s.svg && sig === s.sig && s.lines && s.lines.paths === s.prev.paths && s.lines.node.parentNode === s.svg ? s.svg : null;
    if (kept) Array.from(kept.children).forEach(function (n) { if (n !== s.lines.node) n.remove(); });
    else remove(s);
    s.sig = sig;
    var svg = kept || node(root, 'svg', { viewBox: '0 0 ' + c.pin.canvasW + ' ' + c.pin.canvasH, preserveAspectRatio: 'none', 'aria-hidden': 'true' });
    Object.assign(svg.style, { position: 'fixed', pointerEvents: 'none', zIndex: '20', left: c.bounds.left + 'px', top: c.bounds.top + 'px', width: c.bounds.width + 'px', height: c.bounds.height + 'px' });
    if (s.hov) {
      var hover = orientedBox(root, [s.hov.path]);
      if (hover) svg.appendChild(polygon(root, c.V, hover, { stroke: BLUE, 'stroke-opacity': '0.86', 'stroke-width': '1.5' }));
    }
    var shown = s.prev && s.prev.paths ? s.prev.paths : s.sel && s.sel.paths;
    if (shown) {
      var by = s.prev && s.prev.paths && s.prev.by;
      if (by) { var g = group(root, s, c.V, shown, by); if (g.parentNode !== svg) svg.appendChild(g); } else shown.forEach(function (p) { stroke(root, svg, c.V, p); });
      var box = by ? s.prev.box : orientedBox(root, shown), r = HANDLE * c.pin.canvasW / c.bounds.width;
      if (box) {
        // The rotate ring (baseline buildTransformBoxItems): centred on the box, 36 screen px at most, 30% of the box otherwise.
        // Motion (#2520/#2525): the shape's box alone - its scale and rotate belong to its Motion properties, not to the geometry handles.
        // #2372: the ring turns about the pivot (the box centre unless a preset or an Alt+clicked point was chosen), where the crosshair sits.
        var motion = !!root.state && root.state.appMode === 'motion', pivot = !motion && root.NemoNativeSelectPivot ? root.NemoNativeSelectPivot.pointOf(root, box) : box.center, mid = at(c.V, pivot.x, pivot.y);
        if (!motion) svg.appendChild(node(root, 'circle', line(root, { cx: mid[0], cy: mid[1], stroke: BLUE, 'stroke-opacity': '0.63', 'stroke-width': '1',
          r: Math.min(36 * c.pin.canvasW / c.bounds.width, Math.max(box.width, box.height) * 0.3 * Math.hypot(c.V[0], c.V[1])) })));
        svg.appendChild(polygon(root, c.V, box, { stroke: BLUE, 'stroke-opacity': '0.8', 'stroke-width': '1' }));
        (motion ? [] : box.handles).forEach(function (h) {
          var p = at(c.V, h[0], h[1]);
          svg.appendChild(node(root, 'rect', line(root, { x: p[0] - r, y: p[1] - r, width: 2 * r, height: 2 * r, fill: '#ffffff', stroke: BLUE, 'stroke-width': '1.2' })));
        });
        if (!motion && root.NemoNativeSelectSkew) root.NemoNativeSelectSkew.draw(root, svg, c, box); // the skew zones' tick marks
        if (!motion && root.NemoNativeSelectPivot) root.NemoNativeSelectPivot.draw(root, svg, c, box); // the pivot crosshair
      }
    }
    // #2372 native-fill-gradient: the Fill row's gradient gizmo (line, end handles, stop diamonds) joins the selection's drawing.
    var gizmo = root.NemoNativeFillGradient;
    if (shown && gizmo && typeof gizmo.draw === 'function') gizmo.draw(root, svg, c, shown);
    var vertices = root.NemoNativeMotionVertices; // Motion: the dots of an element's open Path group
    if (shown && vertices && typeof vertices.draw === 'function') vertices.draw(root, svg, c, shown);
    var unified = root.NemoNativeMotionUnified; // Motion: the violet path of a multi-element selection
    if (shown && unified && typeof unified.draw === 'function') unified.draw(root, svg, c, shown);
    var arcs = root.NemoNativeTweenArcs; // #2358: the motion-arc handles of the selected strokes' tween span
    if (arcs && typeof arcs.draw === 'function') arcs.draw(root, svg, c, shown);
    if (s.prev && s.prev.lasso && s.prev.lasso.length > 1) { // the Alt lasso's freehand path, closed back to its start
      svg.appendChild(node(root, 'polygon', line(root, { points: s.prev.lasso.map(function (q) { return at(c.V, q[0], q[1]).join(','); }).join(' '), fill: 'rgba(74,158,255,0.08)', stroke: BLUE, 'stroke-opacity': '0.9', 'stroke-width': '1' })));
    }
    if (s.prev && s.prev.marquee) {
      var m = s.prev.marquee;
      svg.appendChild(polygon(root, c.V, { corners: [[m[0], m[1]], [m[2], m[1]], [m[2], m[3]], [m[0], m[3]]] }, { fill: 'rgba(74,158,255,0.08)', stroke: BLUE, 'stroke-opacity': '0.9', 'stroke-width': '1' }));
    }
    if (!kept) root.document.body.appendChild(svg);
    s.svg = svg;
  }
  // Something the overlay maps through may have changed (a new presentation or view from the viewport underlay, a UI repaint
  // after a tool, layer, frame or mode change, a window resize): redraw in place, or drop what no longer holds. Event driven
  // and one-shot: a single frame callback is queued only while something is drawn and is never re-armed, so an idle selection
  // costs no per-frame work (a presentation still unreadable re-arms it, at most 40 frames). The callback runs after the presenting call has returned.
  function notify(root) {
    var s = state(root);
    if (s.scheduled || (!s.svg && !s.sel && !s.hov && !s.prev) || !root.requestAnimationFrame) return;
    s.scheduled = true;
    root.requestAnimationFrame(function () { s.scheduled = false; refresh(root, false); });
  }
  // What a selection was made in: the pick context without the revision of its document - the tool, mode, frame, layer, entered symbol and document.
  function scopeOf(ctx) {
    var c = JSON.parse(ctx), pin = c[5] || [];
    return JSON.stringify(c.slice(0, 5).concat(pin[0] || null, pin[1] || null));
  }
  function sameScope(a, b) { try { return typeof a === 'string' && typeof b === 'string' && scopeOf(a) === scopeOf(b); } catch (_) { return false; } }
  // #2372: an Undo/Redo or a History jump restores the document under the held selection. The baseline rebound its selection to the restored
  // items (restoreLayersSnapshot -> SMSelectBridge.refreshAfterDocumentRestore), so the panels and the box showed the restored state. Here the
  // selection drawn for this same tool, mode, frame and layer is read again at the new revision: a dynamic shape's panel shows the restored
  // parameters and its box comes back; a record the move removed leaves the selection, and one the user changed meanwhile stands. Never rejects.
  async function follow(root) {
    var s = state(root), held = s.sel || s.lost, paths = root.selectedPaths, I = root.NemoSelectCanvasIntent, fresh = null;
    s.lost = null;
    if (!held || !I || typeof I.reread !== 'function' || !Array.isArray(paths) || !paths.length || held.paths !== paths || held.count !== paths.length || !sameScope(held.ctx, ctxNow(root))) return false;
    try { fresh = await I.reread(root, paths, false); } catch (_) { fresh = null; }
    if (root.selectedPaths !== paths) return false;
    root.selectedPaths = fresh && fresh.paths.length ? fresh.paths : [];
    if (root.state) root.state.selectedStrokeIndices = [];
    try { show(root); if (typeof root.updateUI === 'function') root.updateUI(); } catch (_) { /* the selection stands; its repaint is a nicety */ }
    return true;
  }
  // An edit of the drawn selection is on its way: the revision it makes, and a presentation unreadable meanwhile, leave the drawing in place
  // until the edit has settled (`on` false). A change of tool, frame, layer or selection still ends it.
  function hold(root, on) {
    var s = state(root);
    s.holds = Math.max(0, (s.holds || 0) + (on ? 1 : -1)); // a next drag may be sent before the last one is read back
    if (on) s.hold = ctxNow(root);
    else if (!s.holds) { s.hold = null; refresh(root, false); s.waiting.splice(0).forEach(function (done) { done(); }); }
  }
  // How many edits of the drawn selection are on their way.
  function holding(root) { return state(root).holds || 0; }
  // While an edit of the drawn selection is on its way or not read back yet, a promise of the end of that; null otherwise. The paths of a landed
  // selection are where they should be, but what their records say (key, style, gradient ends, shape settings) is from before the move: an edit
  // that uses it waits, then starts over.
  function settled(root) {
    var s = state(root);
    return s.holds ? new Promise(function (done) { s.waiting.push(done); }) : null;
  }
  // What an edit was made on: the selected ids, in the tool, frame, layer and document they were selected in.
  function mark(root) { return { ids: JSON.stringify((root.selectedPaths || []).map(function (p) { return p && p.data && p.data.strokeId; })), ctx: ctxNow(root) }; }
  // Runs `edit` on the selection as native has it: now, or once it has been read back. `lost` instead when another one took its place since `from`
  // (a mark taken when the user made the edit; now when left out).
  function whenRead(root, edit, lost, from) {
    var at = from || mark(root), wait = settled(root), now;
    if (wait) return wait.then(function () { return whenRead(root, edit, lost, at); });
    now = from && mark(root);
    return !from || (now.ids === at.ids && sameScope(now.ctx, at.ctx)) ? edit() : lost();
  }
  // The same for an edit that first has to wait for `before` (an earlier edit): it belongs to what is selected now, not to what is selected then.
  function after(root, before, edit, lost) {
    var at = mark(root), next = function () { return whenRead(root, edit, lost, at); };
    return before.then(next, next);
  }
  // Copies of `paths` moved by the world affine `m` (one, or a function of the path) and turned by `angle` degrees.
  function moved(root, paths, m, angle) {
    var Matrix = root.Matrix || root.paper.Matrix;
    return paths.map(function (p) {
      var own = typeof m === 'function' ? m(p) : m, c = p.clone({ insert: false });
      c.data = Object.assign({}, p.data, angle ? { boxAngle: ((p.data.boxAngle || 0) + angle) % 360 } : {});
      if (own) c.transform(new Matrix(own[0], own[1], own[2], own[3], own[4], own[5]));
      return c;
    });
  }
  // True when the world point `p` is inside the oriented selection box (its four corners, in order).
  function inBox(box, p) {
    var c = box.corners, sign = 0;
    for (var i = 0; i < 4; i++) {
      var a = c[i], b = c[(i + 1) % 4], cross = (b[0] - a[0]) * (p.y - a[1]) - (b[1] - a[1]) * (p.x - a[0]);
      if (Math.abs(cross) < 1e-9) continue;
      if (sign && (cross > 0) !== (sign > 0)) return false;
      sign = cross;
    }
    return true;
  }
  // The selection changed (applyPick): redraw from root.selectedPaths; an empty selection draws nothing. `landed`: the paths are the selection moved
  // here by its own commit, not yet read back. They are drawn and can be dragged again; the panels wait for the read (selectionContext).
  function show(root, landed) {
    var s = state(root), paths = root.selectedPaths, ctx = ctxNow(root);
    var still = !!s.holds && !!s.sel && s.sel.landed && s.sel.paths === paths; // the edit after it reads it back
    s.lost = null;
    s.sel = ctx !== null && Array.isArray(paths) && paths.length ? { paths: paths, count: paths.length, ctx: ctx, landed: landed === true || still } : null; // kept while the presentation is unreadable; refresh draws it when it is
    s.hov = null; if (landed) s.prev = s.lines = null; // the preview it takes over from
    if (root.NemoNativeSelectPivot) root.NemoNativeSelectPivot.restore(root); // the picked stroke's remembered pivot comes back
    refresh(root, true);
  }
  // The pick context the drawn selection (box, handles, ring) belongs to, or null when none is drawn for the current selection (#2372).
  function selectionContext(root) { var s = state(root); return s.sel && s.sel.landed ? null : grabContext(root); }
  // The same for a drag, which reads the selection again before it writes: a landed selection counts.
  function grabContext(root) { var s = state(root); return s.sel && s.sel.paths === root.selectedPaths && s.sel.count === (root.selectedPaths || []).length ? s.sel.ctx : null; }
  function clear(root) {
    var s = state(root); s.sel = null; s.hov = null; s.prev = null; s.next = null; remove(s);
    s.lost = null; // nothing is left for follow() to bring back
  }
  // A drag in flight (#2372): `spec` is { paths } (the transformed copies of the selection, drawn with their box and handles)
  // or { paths, by, box } (the selection as it is, the world affine it is carried by and the box it then has, see carried)
  // and/or { marquee: [x0, y0, x1, y1] } in world space; null ends it. Nothing here writes the document.
  function preview(root, spec) {
    var s = state(root), ctx = ctxNow(root), ends = !spec && !!s.sel && !!s.prev && !!s.prev.paths;
    s.prev = spec && ctx !== null ? { paths: spec.paths || null, by: spec.by || null, box: spec.box || null, marquee: spec.marquee || null, lasso: spec.lasso || null, ctx: ctx } : null;
    if (!s.prev || !s.prev.by) s.lines = null;
    if (ends) s.sig = ''; // the selection's own drawing takes its place, once the canvas can be read: no moment without a box
    refresh(root, !ends);
  }
  // Hover box of one picked path (null clears). A path already selected shows its selection box instead.
  function hover(root, path) {
    var s = state(root), sid = path && path.data && path.data.strokeId;
    if (!path && !s.hov) return;
    var c = capture(root);
    var held = sid && (root.selectedPaths || []).some(function (p) { return p && p.data && p.data.strokeId === sid; });
    var next = c && path && !held ? { path: path, ctx: c.ctx } : null;
    if (next && s.hov && sid && s.hov.path.data.strokeId === sid && s.hov.ctx === next.ctx) return;
    s.hov = next;
    try { refresh(root, true); } catch (e) { s.hov = null; remove(s); throw e; } // a failed draw must not leave a hover that suppresses the retry
  }
  // Pointer hover over the active layer's presented strokes. Picks are coalesced: one read at a time, the latest position wins,
  // and a read whose context changed before it returned is discarded.
  function hoverAt(root, e) {
    var s = state(root), I = root.NemoSelectCanvasIntent, st = root.state;
    if (e && !e.buttons && root.NemoNativeSelectSkew && st && st.tool === 'select' && st.appMode !== 'motion' && I && I.objectProject(root)) root.NemoNativeSelectSkew.hover(root, e); // handle cursors, hovered skew edge
    if (!e || e.buttons || !I || !st || st.tool !== 'select' || !I.objectProject(root)) { s.next = null; hover(root, null); return; }
    s.next = { x: e.clientX, y: e.clientY };
    if (s.busy) return;
    s.busy = true;
    (async function () {
      // A throw anywhere in a read (context, pick, redraw) must not leave busy set: that disabled hover for good (#2372 REV-7).
      try {
        while (s.next) {
          var job = s.next, ctx = I.pickContext(root), item;
          s.next = null;
          try { item = await I.pick(root, job.x, job.y); } catch (_) { item = undefined; }
          if (item !== undefined && !s.next && I.pickContext(root) === ctx) hover(root, item);
        }
      } catch (_) { s.next = null; } finally { s.busy = false; }
    }());
  }
  return Object.freeze({ show: show, clear: clear, hover: hover, hoverAt: hoverAt, preview: preview, boxOf: orientedBox, inBox: inBox, carried: carried, selectionContext: selectionContext, grabContext: grabContext, hold: hold, holding: holding, settled: settled, mark: mark, whenRead: whenRead, after: after, moved: moved, sameScope: sameScope, follow: follow, notify: notify, refresh: function (root) { refresh(root, false); } });
}));
