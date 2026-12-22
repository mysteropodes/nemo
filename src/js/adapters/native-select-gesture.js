/* Native Select drag gestures (#2372): marquee, move, scale (8 handles) and rotate (ring) on a native object project. The press arrives
 * through select-canvas-intent (which owns the pointer capture and the click rule); this module decides what a drag over the presented
 * layer means, previews it as a disposable SVG (NemoNativeSelectOverlay.preview) and, on release, commits it as exactly ONE native
 * `object.vector.batch` of reshapes (the route the Labs sculpt and knife use), checked against the document pin read when the drag
 * began. A plain stroke is reshaped by its transformed geometry; a ribbon, a fill, a parametric shape and a texture anchor go as one
 * record-space matrix the engine applies (it rebuilds a ribbon from its centreline and re-syncs its linked fill, carries a texture
 * anchor's dabs and a gradient's end points, keeps a shape's box). It holds no document state and writes nothing while the pointer
 * moves: Escape (also between the release and the send), a lost capture, or a pin / frame / tool / layer / selection that no longer matches the press ends the gesture with no write (P25 / #1027). Baseline (1065e9d8 select-bridge onDown/onMove/onUp):
 * Alt+press inside the selection (baseline select-bridge onDown ~1186-1207) drags a COPY: the same move preview, and on release ONE duplicate at the drag
 * distance (native-select-alt-duplicate.js: one revision, the originals untouched, the clones selected); Alt on the press of an unselected item only moves it. An Alt+click without a drag leaves the copy in place (baseline: the clone is made at the press).
 * A selection may span layers (a marquee reads every visible unlocked layer, a Shift pick adds from another): its move / scale / rotate is still ONE
 * batch, each step naming its own layer. Shift on a corner scales proportionally, Alt scales from the box centre, Shift snaps a rotation to 15 degrees, Shift on the press extends
 * the selection. An image and a text block go in the same batch as a record-space matrix in their own frame (the listing's bounds and
 * matrix): the engine moves the image's stored centre, scales its size and turns its rotation (a mesh bound to it follows) and re-anchors
 * a text block and scales its size, fixed width and spacing as the baseline resize did. An image or a text block takes a move, a scale
 * along its own axes and a turn (#2267: the text block stores a rotation about its anchor); a mirror or a shear of either is stored as its
 * `flipX` / `flipY` / `skew` (A-image-text-flip-skew, owner ruling 2026-11-05: baseline images and text blocks flip and shear). A bitmap brush goes in
 * the same batch: the engine maps its anchor and bakes its companion image again.
 * Skew zones (native-select-skew.js): a drag from a zone flanking an edge midpoint shears the box about the opposite edge (baseline xform-skew), Ctrl
 * shears both axes. The pivot (native-select-pivot.js): a rotation turns about the selection's pivot (a preset point or an Alt+clicked custom point),
 * and Alt+press outside the selection's box places it (Alt over the crosshair grabs it, Shift snaps to a preset); no document write. The Alt lasso
 * (native-select-lasso.js): Alt+drag on empty canvas, with nothing selected, draws a freehand path and selects what it takes, through the marquee's path.
 * Not carried over: ruler snapping. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeSelectGesture = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var DIRS = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'], DRAG = 3, DRAGS = ['move', 'scale', 'rotate', 'skew'], MAX_STEPS = 16384, MAX_BYTES = 4800000; // everything one listing can select; under the 5246976-byte request budget of a selection
  var PINS = ['instanceId', 'documentId', 'lifecycleGeneration', 'contentRevision', 'documentSnapshotId'];
  // A mask (MASK-NATIVE-REST) is a record like any other: it takes the record-space matrix, keeps its mask tags and its listed mode.
  var MAPPED = ['plain', 'ribbon', 'fill', 'shape', 'brush', 'raster', 'text', 'mask'];
  function samePin(a, b) { return !!a && !!b && PINS.every(function (k) { return a[k] === b[k]; }); }
  // A native-only sentence is its own SM.t key (rows in adapters/i18n-native-select.js); {slots} are filled after the lookup; English without a table or row.
  function say(root, s, vars) { var v = s; try { var r = root.SM && typeof root.SM.t === 'function' ? root.SM.t(s) : null; if (typeof r === 'string' && r) v = r; } catch (_) { v = s; } Object.keys(vars || {}).forEach(function (k) { v = v.split('{' + k + '}').join(vars[k]); }); return v; }
  function notice(root, text, vars) { if (typeof root.showToast === 'function') try { root.showToast(say(root, text, vars)); } catch (_) {} }
  // The selection's items that have no native transform here, as labels (null when every one can be moved, scaled and rotated).
  function unsupported(paths, dup) {
    var found = [];
    paths.forEach(function (p) {
      // A bitmap brush is moved, scaled and turned by the engine, which re-bakes its image from the transformed anchor in the same revision (baseline
      // SMBitmapBrush.regenerate); a dab is moved with its anchor (selected for it) or, with no anchor left, as the plain record it is.
      var d = p.data || {}, label = MAPPED.indexOf(d.nativeRole) < 0 ? 'this item' : null;
      if (label && found.indexOf(label) < 0) found.push(label);
    });
    return found.length ? found.join(', ') : null;
  }
  // `m` is one world affine for every item, or (align / distribute, #2372) a function giving each item its own, or null to leave it out.
  function matrixFor(m, p) { return typeof m === 'function' ? m(p) : m; }
  // The transform an image or a text block cannot take, as a label (null when every one can: since A-image-text-flip-skew the record stores a move, a
  // scale along its own axes, a turn, a mirror and a shear, so only a transform that would flatten it is refused, and the engine refuses that too).
  function unstorable(root, paths, m) {
    var found = [];
    paths.forEach(function (p) {
      var role = p.data && p.data.nativeRole, own = matrixFor(m, p);
      if (!own || (role !== 'raster' && role !== 'text')) return;
      if (!own.every(Number.isFinite) || Math.abs(own[0] * own[3] - own[1] * own[2]) < 1e-12) found.push(role === 'text' ? 'text' : 'images');
    });
    var kinds = found.filter(function (l, i) { return found.indexOf(l) === i; });
    return !kinds.length ? null : kinds.length > 1 ? 'Flattening text and images is not available on native projects yet.' : kinds[0] === 'text' ? 'Flattening text is not available on native projects yet.' : 'Flattening images is not available on native projects yet.';
  }
  // Which handle of the oriented box a world point grabs: the rotate ring first (a band of 7 screen px), then the 8 scale handles
  // (9 px), as the baseline hitHandles did. `wpp` is world units per screen pixel.
  function hitHandle(box, p, wpp, pivot) {
    var ring = Math.min(36 * wpp, Math.max(box.width, box.height) * 0.3), c = pivot || box.center;
    if (Math.abs(Math.hypot(p.x - c.x, p.y - c.y) - ring) < 7 * wpp) return { type: 'rotate' };
    var best = null, bestD = 9 * wpp;
    box.handles.forEach(function (h, i) { var d = Math.hypot(p.x - h[0], p.y - h[1]); if (d < bestD) { bestD = d; best = { type: 'scale', dir: DIRS[i], index: i }; } });
    return best;
  }
  // The world affine [a b c d e f] of a drag from `g.start` to the world point `at` (baseline onMove rules).
  function matrixOf(g, at, shift, alt) {
    if (g.kind === 'move') {
      var dx = at.x - g.start.x, dy = at.y - g.start.y;
      if (shift && g.motion) { if (Math.abs(dx) >= Math.abs(dy)) dy = 0; else dx = 0; } // baseline #802: Shift locks the TOTAL displacement onto its nearer axis
      return [1, 0, 0, 1, dx, dy];
    }
    if (g.kind === 'rotate') {
      var c = g.pivot || g.box.center, delta = Math.atan2(at.y - c.y, at.x - c.x) * 180 / Math.PI - g.startAngle;
      if (shift) delta = Math.round(delta / 15) * 15;
      var r = delta * Math.PI / 180, cos = Math.cos(r), sin = Math.sin(r);
      g.angle = delta;
      return [cos, sin, -sin, cos, c.x - cos * c.x + sin * c.y, c.y - sin * c.x - cos * c.y];
    }
    // A handle drag scales along the box's OWN axes (`g.axis` degrees, 0 for an unturned box): the pointer and handle offsets are read in the
    // de-rotated frame and the world affine is R(axis) * diag(sx, sy) * R(-axis) about the anchor.
    var i = g.index, h = g.box.handles[i], dir = g.dir, sx = 1, sy = 1, th = (g.axis || 0) * Math.PI / 180, co = Math.cos(th), si = Math.sin(th);
    var anchor = alt ? [g.box.center.x, g.box.center.y] : g.box.handles[(i + 4) % 8], ax = anchor[0], ay = anchor[1];
    var odx = (h[0] - ax) * co + (h[1] - ay) * si, ody = -(h[0] - ax) * si + (h[1] - ay) * co;
    var cdx = (at.x - ax) * co + (at.y - ay) * si, cdy = -(at.x - ax) * si + (at.y - ay) * co;
    if (dir.length === 2) {
      sx = odx !== 0 ? cdx / odx : 1; sy = ody !== 0 ? cdy / ody : 1;
      if (shift) {
        var u = Math.hypot(odx, ody) !== 0 ? Math.hypot(cdx, cdy) / Math.hypot(odx, ody) : 1;
        sx = u * (sx < 0 ? -1 : 1); sy = u * (sy < 0 ? -1 : 1);
      }
    } else if (dir === 'n' || dir === 's') sy = ody !== 0 ? cdy / ody : 1;
    else sx = odx !== 0 ? cdx / odx : 1;
    if (Math.abs(sx) < 0.05) sx = sx < 0 ? -0.05 : 0.05;
    if (Math.abs(sy) < 0.05) sy = sy < 0 ? -0.05 : 0.05;
    var la = sx * co * co + sy * si * si, lb = (sx - sy) * co * si, ld = sx * si * si + sy * co * co;
    return [la, lb, lb, ld, ax - la * ax - lb * ay, ay - lb * ax - ld * ay];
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
  var identity = function (m) { return Math.abs(m[0] - 1) + Math.abs(m[1]) + Math.abs(m[2]) + Math.abs(m[3] - 1) + Math.abs(m[4]) + Math.abs(m[5]) < 1e-9; };
  function stands(root, sel) {
    var now = root.selectedPaths || [];
    return now.length === sel.length && now.every(function (p, at) { return p && p.data && p.data.strokeId === sel[at].data.strokeId; });
  }
  // True when the frame, layer, tool or document the edit was sent in (`ctx`) is not shown any more: its selection ends, as in the baseline.
  function left(root, sel, ctx) {
    var O = root.NemoNativeSelectOverlay;
    if (!O || typeof O.sameScope !== 'function' || O.sameScope(ctx, root.NemoSelectCanvasIntent.pickContext(root))) return false;
    if (stands(root, sel)) { root.selectedPaths = []; root.state.selectedStrokeIndices = []; }
    return true;
  }
  // The baseline moves the items themselves, so its box is in place, ready for the next drag, at the release. Reading a large selection back takes
  // a moment: until then the selection is the one that was sent, moved by the matrix the engine applied.
  function land(root, sel, m, angle) {
    var O = root.NemoNativeSelectOverlay;
    if (!O || typeof O.hold !== 'function') return;
    if (!stands(root, sel)) { O.preview(root, null); return; }
    root.selectedPaths = O.moved(root, sel, m, angle);
    O.show(root, true);
  }
  // The committed strokes as fresh presented paths (the old transient ones hold the geometry from before). A vector record's box angle comes
  // back from the engine's listing (the turn was stored in the same batch); an image or text block has no stored one, so it keeps the session's.
  async function reselect(root, sel, angle, ctx) {
    var I = root.NemoSelectCanvasIntent, O = root.NemoNativeSelectOverlay, angles = {}, fresh = null;
    sel.forEach(function (p) { angles[p.data.strokeId] = (p.data.boxAngle || 0) + (angle || 0); });
    for (var tries = 0; tries < 2 && !fresh; tries++) {
      if (tries) await new Promise(function (done) { (root.setTimeout || setTimeout)(done, 120); });
      try { fresh = await I.reread(root, sel, false); } catch (_) { fresh = null; }
    }
    if (!stands(root, sel) || left(root, sel, ctx)) return; // the user picked something else while the read waited: their selection stands
    if (!fresh && O && typeof O.holding === 'function' && O.holding(root) > 1) return; // a later edit of it is on its way: that one reads it back
    root.selectedPaths = fresh ? fresh.paths.map(function (p) { if (angles[p.data.strokeId] && (p.data.nativeRole === 'raster' || p.data.nativeRole === 'text')) p.data.boxAngle = angles[p.data.strokeId] % 360; return p; }) : [];
    root.state.selectedStrokeIndices = [];
    if (O && typeof O.hold === 'function') O.show(root);
  }
  // ONE native batch of reshapes for the whole selection `sel` (its items may sit on several layers: every step names its own layer), the world
  // affine `m` in each record's own space, against the document `o.pin` names. Used by the drag release and by the inspector's Transform fields
  // and the arrow-key nudge (#2372 insp-transform-fields). `o`: { pin, gone (the notice for a document that moved on), angle (degrees of a turn, for a box angle that has no stored form), stale()
  // (true when the document, frame, layer or selection moved on), cancelled() (Escape between the release and the send), release() (before the
  // send) }. `m` may be a function of the item (see matrixFor): the steps are then one per item that has a matrix. Resolves to 'applied', or to the refusal ('refused' / 'stale' / 'failed' / 'cancelled'); a refusal has already toasted.
  async function commitMatrix(root, sel, m, o) {
    o = o || {};
    var G = root.NemoNativeGhostSelect; if (G && G.holds(root, sel)) return G.commitMatrix(root, sel, m, o); // #2372: a selection spanning keys is one batch naming each cell
    var gone = o.gone || 'The document changed during the drag — nothing was changed.';
    var I = root.NemoSelectCanvasIntent, bad = unsupported(sel), ids = sel.map(function (p) { return p.data.strokeId; }), unread = sel.some(function (p) { return !Number.isInteger(p.data.nativeLayerIndex); });
    if (bad) { notice(root, 'Transforming this item is not available on native projects yet.'); return 'refused'; }
    if (!ids.length || unread) { notice(root, 'Select items to transform them.'); return 'refused'; }
    if (ids.length > MAX_STEPS) { notice(root, 'Too many items to transform at once ({max} at most).', { max: MAX_STEPS }); return 'refused'; }
    var cannot = unstorable(root, sel, m), route = root.NemoNativeObjectLabs && root.NemoNativeObjectLabs.desktop(root);
    if (cannot) { notice(root, cannot); return 'refused'; }
    if (o.stale && o.stale()) { notice(root, gone); return 'stale'; }
    if (!route) { notice(root, 'Transforming is not available right now.'); return 'refused'; }
    // The queue may still be draining the repaint of the pick that started this gesture: give the presentation a moment to become readable
    // again (the shared bounded wait, before the re-read which needs it and after it) rather than calling an unreadable document a changed one.
    var W = root.NemoNativePresentationWait;
    var settle = function () { return W ? W.await(root, { read: function () { return I.presentedState(root); }, tries: 10, ms: 40 }).then(function (r) { return r.value || null; }) : Promise.resolve(I.presentedState(root)); };
    await settle();
    var layers = await I.reread(root, sel, false), again = await settle();
    if (!layers || !layers.complete || !again || !samePin(again.pin, o.pin)) { notice(root, gone); return 'stale'; }
    var result, steps;
    try { steps = I.transformSteps(root, layers.paths, m); } catch (_) { steps = null; }
    if (steps && !steps.length) return 'noop'; // every item's matrix was null: nothing to write
    if (steps && JSON.stringify(steps).length > MAX_BYTES) { notice(root, 'Too much to transform at once — select fewer items.'); return 'refused'; }
    if (o.cancelled && o.cancelled()) return 'cancelled'; // Escape between the release and the send still cancels; once sent, the write is not cancellable (undo reverts it)
    if (o.release) o.release();
    // #2371 slice 2: a canvas drag takes over what another profile owns (select-bridge.js forkIfForeignOwner on move/scale/rotate/distort); the fields and the nudge do not.
    var owner = o.reclaim ? { owner: 'reclaim' } : {};
    var ctx = I.pickContext(root), O = root.NemoNativeSelectOverlay, hold = function (on) { if (O && typeof O.hold === 'function') O.hold(root, on); };
    hold(true);
    try { result = steps ? await route.batchStrokes(layers.layerUid, layers.frame, steps, Object.assign({ select: true, inherit: !!root.state && root.state.appMode === 'motion' }, owner)) : null; } catch (_) { result = null; } // Motion: the inherited key is edited in place
    if (!result || result.status !== 'applied') {
      if (O && typeof O.grabContext === 'function' && O.grabContext(root) && !O.selectionContext(root)) await reselect(root, sel, 0, ctx); // the move before it still has to be read back
      hold(false); notice(root, 'The transform could not be applied.');
      return 'failed';
    }
    try {
      if (left(root, sel, ctx)) return 'applied';
      land(root, sel, m, o.angle);
      if (o.landed) o.landed();
      await reselect(root, sel, o.angle, ctx);
    } finally { hold(false); }
    return 'applied';
  }
  // The batch commitMatrix would send for `m`, handed to `show` unsent, for the picture of a drag before its release. The records are read once, when
  // the drag starts; null when they are not the ones the drag began on (the release then says why). Records placed alike take the same matrix, so the
  // batch is made once, each step naming its matrix as `[n]`, and a move only makes the few matrices (native-held-edit.js).
  async function holdMatrix(root, sel, pin, show) {
    var I = root.NemoSelectCanvasIntent, G = root.NemoNativeGhostSelect, route = root.NemoNativeObjectLabs && root.NemoNativeObjectLabs.desktop(root);
    if (!route || sel.length > MAX_STEPS || (G && G.holds(root, sel))) return null;
    var layers = await I.reread(root, sel, false);
    if (!layers || !layers.complete || !samePin(layers.pin, pin)) return null;
    var spaces = [], known = new Map(), batch = null;
    var steps = layers.paths.map(function (p) {
      var key = JSON.stringify(p.data.nativeMatrix), at = known.get(key);
      if (at === undefined) { at = spaces.length; known.set(key, at); spaces.push({ matrix: p.data.nativeMatrix, steps: 0 }); }
      spaces[at].steps++;
      return { reshape: { stableTarget: p.data.nativeStableTarget, matrix: [at] } };
    });
    var bytes = JSON.stringify(steps).length;
    route.batchStrokes(layers.layerUid, layers.frame, steps, { select: true, inherit: !!root.state && root.state.appMode === 'motion', owner: 'reclaim',
      hold: function (operation, payload) { batch = { operation: operation, payload: payload }; } });
    return function (m) {
      var matrices = spaces.map(function (space) { return I.inRecordSpace(space.matrix, m); });
      var size = matrices.reduce(function (sum, matrix, at) { return sum + spaces[at].steps * JSON.stringify(matrix).length; }, bytes);
      if (batch && size <= MAX_BYTES) show(batch.operation, batch.payload, matrices); // larger, the release refuses it too
    };
  }
  // The picture a press is placed on: the presented one, or the committed one a cancelled drag is just putting back (native-held-edit.js).
  function pictureNow(root, I) {
    var shown = I.presentedState(root), H = root.NemoNativeHeldEdit, session = shown || !H ? null : I.objectProject(root), back = session && H.returning(session);
    return shown || (back ? { session: session, pin: session.info(), presentation: back } : null);
  }
  function begin(root, e, abort) {
    var I = root.NemoSelectCanvasIntent, O = root.NemoNativeSelectOverlay, st = root.state, shown = I && st && st.tool === 'select' && pictureNow(root, I), motion = !!st && st.appMode === 'motion'; // Motion (#2520/#2525): pick, marquee and the ELEMENT move only - no handles, no copy
    if (!shown) return null;
    var world = function (x, y) { return I.worldPoint(root, x, y, shown.pin, shown.presentation); };
    var Matrix = root.Matrix || root.paper.Matrix, origin = world(e.clientX, e.clientY), next = world(e.clientX + 1, e.clientY);
    var wpp = Math.hypot(next.x - origin.x, next.y - origin.y) || origin.perPixel;
    var g = { motion: motion, kind: null, active: false, cancelled: false, start: origin, shift: !!e.shiftKey, alt: !!e.altKey, dup: false, last: e, pin: shown.pin, frame: shown.presentation.frame,
      sel: [], box: null, angle: 0, ctx: null, matrix: [1, 0, 0, 1, 0, 0], previewed: false };
    var picked = null, pickDone = null;
    var current = (root.selectedPaths || []).filter(function (p) { return p && p.data && p.data.nativeStableTarget; });
    // The box, handles and ring exist only while the overlay draws them for THIS context: a selection that outlived a frame, layer or tool
    // change (nothing else clears root.selectedPaths on a native project) has invisible handles, so it is dropped rather than grabbed.
    if (current.length && !(O && typeof O.selectionContext === 'function' && (O.grabContext || O.selectionContext)(root) === I.pickContext(root))) {
      root.selectedPaths = []; if (st.selectedStrokeIndices) st.selectedStrokeIndices = []; current = [];
      if (O) O.show(root);
    }
    var box = O && current.length ? O.boxOf(root, current) : null, P = root.NemoNativeSelectPivot, S = root.NemoNativeSelectSkew, L = root.NemoNativeSelectLasso;
    var pivot = box && P ? P.pointOf(root, box) : null, grabbing = !motion && !!(g.alt && box && P && P.grabs(root, box, origin, wpp));
    var handle = !motion && box && !grabbing && (hitHandle(box, origin, wpp, pivot) || (S && S.hit(box, origin, wpp)));
    g.wpp = wpp;
    if (grabbing) {
      g.kind = 'pivot'; g.sel = current; g.box = box; g.ctx = I.pickContext(root); // Alt over the crosshair: it follows the pointer from the first move
    } else if (handle) {
      g.kind = handle.type; g.sel = current; g.box = box; g.dir = handle.dir; g.index = handle.index; g.ctx = I.pickContext(root);
      if (handle.type === 'skew') Object.assign(g, S.start(box, handle.edge), { edge: handle.edge });
      g.pivot = pivot;
      // The box's own axes. A dynamic shape keeps the world-axis resize its engine kernel (and the baseline) applies: it refuses a skewed one.
      g.axis = current.some(function (p) { return p.data.nativeRole === 'shape'; }) ? 0 : box.angle || 0;
      g.startAngle = Math.atan2(origin.y - (pivot || box.center).y, origin.x - (pivot || box.center).x) * 180 / Math.PI;
    } else if (g.alt && !motion && current.length && box && inBox(box, origin)) {
      // Alt+press inside the selection: the drag moves a copy of it (baseline), whatever lies under the pointer.
      g.kind = 'move'; g.dup = true; g.sel = current; g.ctx = I.pickContext(root);
    } else if (g.alt && !motion && current.length && box && P) {
      // Alt+press anywhere else with a selection (baseline :1209): the pivot goes there now and follows the pointer while it is held.
      g.kind = 'pivot'; g.sel = current; g.box = box; g.ctx = I.pickContext(root);
      P.place(root, origin, g.shift, box); if (O) O.show(root);
    } else {
      var H = root.NemoNativeHeldEdit, ready = H ? H.returned(I.objectProject(root)) : null;
      pickDone = (I.presentedState(root) || !ready ? I.pick(root, e.clientX, e.clientY) : ready.then(function () { return I.pick(root, e.clientX, e.clientY); })).then(function (item) {
        picked = { item: item }; // a member of a group brings its whole group to the drag (baseline membersOf), read before the drag starts
        return item && root.NemoNativeSelectGroup ? root.NemoNativeSelectGroup.members(root, item).then(function (m) { picked.members = m; }) : null;
      }, function () { picked = { item: undefined }; }).then(function () {
        if (g.active && !g.kind && !g.cancelled) { classify(); if (g.kind) update(); } // the drag outran the read: it starts now
      });
    }
    function listen(on) {
      var d = root.document;
      if (d && typeof d.addEventListener === 'function') d[on ? 'addEventListener' : 'removeEventListener']('keydown', onKey, true);
    }
    function onKey(k) {
      if (k.key !== 'Escape') return;
      if (g.active) { k.stopImmediatePropagation(); k.preventDefault(); }
      cancel(); if (abort) abort();
    }
    function cancel() {
      if (g.cancelled) return;
      g.cancelled = true; listen(false); letGo();
      if (g.previewed && O) O.preview(root, null);
    }
    // The drawing follows the pointer: each move shows the command the release would send (native-held-edit.js). Not for a copy: only its outline moves.
    function hold() {
      var H = root.NemoNativeHeldEdit, M = root.NemoNativeMotionElement;
      if (g.dup || !H || (g.motion && !(M && M.holdMove))) return;
      if (!g.held) {
        g.held = H.begin(root, I.objectProject(root));
        var show = function (operation, payload, matrices) { g.operation = operation; g.held.show(operation, payload, matrices); };
        (g.motion ? M.holdMove(root, g.sel, g.pin, show) : holdMatrix(root, g.sel, g.pin, show)).then(function (send) {
          g.send = send;
          if (send && !g.cancelled && DRAGS.indexOf(g.kind) >= 0) hold(); // the drag outran the read: it is shown now
        }, function () { /* the release reports a document that cannot be read */ });
        return;
      }
      if (!g.send) return;
      if (!identity(g.matrix)) g.send(g.matrix);
      else if (g.operation) g.held.show(g.operation, null);
    }
    function letGo() { if (g.held) g.held.cancel(); }
    // What the press means once the drag is real: a press on nothing drags a marquee, a press on an item moves it (selecting it first
    // unless it is already selected). A pick that could not be read ends the gesture with a notice.
    function classify() {
      if (g.kind || !picked) return;
      var item = picked.item, selected = root.selectedPaths || [];
      if (item === undefined) { g.kind = 'none'; notice(root, 'Could not read the canvas just now — try again.'); return; }
      if (item === null) {
        I.applyPick(root, null, g.shift); g.ctx = I.pickContext(root);
        g.kind = g.alt && !motion && root.NemoNativeSelectLasso ? 'lasso' : 'marquee'; // Alt+drag on empty canvas is a freehand lasso (baseline :1773)
        if (g.kind === 'lasso') g.poly = g.trail || [[g.start.x, g.start.y]];
        return;
      }
      var held = selected.some(function (p) { return p && p.data && p.data.strokeId === item.data.strokeId; });
      if (!held) { I.applyPick(root, item, g.shift); if (picked.members) root.NemoNativeSelectGroup.adopt(root, item, g.shift, picked.members); }
      // Motion: only a shape of the layer whose group was entered (double-click) is dragged as an element; any other press just selects it.
      var M = root.NemoNativeMotionElement;
      if (motion && !(M && M.isolated(root))) { g.kind = 'none'; return; }
      g.kind = 'move'; g.dup = g.alt && held && !motion; g.sel = (root.selectedPaths || []).filter(function (p) { return p && p.data && p.data.nativeStableTarget; }); g.ctx = I.pickContext(root);
    }
    // Many items: their drawing is carried as a whole. Items at different angles share an upright box, which a turn does not carry.
    function many(g) {
      if (g.sel.length <= 32 || g.motion || typeof O.carried !== 'function') return false;
      var turn = function (p) { return p.data.boxAngle || 0; };
      return g.kind !== 'rotate' || g.sel.every(function (p) { return Math.abs(turn(p) - turn(g.sel[0])) <= 0.01; });
    }
    // The drag's live preview: the selection's transformed copies (box, handles and ring follow) or the marquee rectangle.
    function update() {
      if (g.cancelled || !O) return;
      var at = world(g.last.clientX, g.last.clientY);
      if (g.kind === 'marquee') { g.rect = [Math.min(g.start.x, at.x), Math.min(g.start.y, at.y), Math.max(g.start.x, at.x), Math.max(g.start.y, at.y)]; O.preview(root, { marquee: g.rect }); g.previewed = true; return; }
      if (g.kind === 'lasso') {
        O.preview(root, { lasso: g.poly }); g.previewed = true; return; // g.poly is g.trail, extended by move()
      }
      if (DRAGS.indexOf(g.kind) < 0) return;
      var bad = unsupported(g.sel, g.dup);
      if (bad) { g.kind = 'none'; notice(root, 'Transforming this item is not available on native projects yet.'); return; }
      g.matrix = g.kind === 'skew' ? root.NemoNativeSelectSkew.matrix(g, at, !!g.last.ctrlKey) : matrixOf(g, at, !!g.last.shiftKey, !!g.last.altKey);
      var cannot = unstorable(root, g.sel, g.matrix);
      if (cannot) { g.kind = 'none'; letGo(); if (g.previewed) { O.preview(root, null); g.previewed = false; } notice(root, cannot); return; }
      var box = many(g) && O.carried(g.whole = g.whole || g.box || O.boxOf(root, g.sel), g.matrix, g.kind === 'rotate' ? g.angle : 0);
      O.preview(root, box ? { paths: g.sel, by: g.matrix, box: box } : { paths: O.moved(root, g.sel, g.matrix, g.kind === 'rotate' ? g.angle : 0) });
      g.previewed = true;
      hold();
    }
    // P25 (#1027): a move / scale / rotate whose document pin, frame, tool, layer or selection no longer matches the snapshot taken at the press
    // ends there, with a notice and no write (it was only ever a preview); the release then has nothing to commit.
    function ids(list) { return (list || []).filter(function (p) { return p && p.data && p.data.nativeStableTarget; }).map(function (p) { return p.data.strokeId; }).join('|'); }
    // The native queue reports no presentation while any command is pending (the pick's own repaint, a hover read): that is "cannot prove it
    // right now", not "it changed", so only a positive mismatch abandons. The pin, frame, tool, layer and revision are all in pickContext,
    // which reads no presentation; the release re-proves the pin before it writes (commitMatrix).
    function stale() {
      var now = I.presentedState(root);
      return (!!now && (!samePin(now.pin, g.pin) || now.presentation.frame !== g.frame)) || (!!g.ctx && I.pickContext(root) !== g.ctx) || ids(root.selectedPaths) !== ids(g.sel);
    }
    function abandon() {
      g.kind = 'none'; letGo();
      if (g.previewed && O) { O.preview(root, null); g.previewed = false; }
      notice(root, 'The document changed during the drag — nothing was changed.');
    }
    function move(ev) {
      if (g.cancelled) return;
      g.last = ev;
      if (g.kind === 'pivot') { // the pivot follows the pointer from the first move; Shift snaps it to the nearest of the 9 presets
        g.active = true; if (stale()) return abandon();
        root.NemoNativeSelectPivot.place(root, world(ev.clientX, ev.clientY), !!ev.shiftKey, g.box); if (O) O.show(root);
        return;
      }
      if (!g.active) {
        if (Math.hypot(ev.clientX - e.clientX, ev.clientY - e.clientY) <= DRAG) return;
        g.active = true; listen(true);
      }
      // An Alt drag whose pick has not been read yet may turn out to be a lasso: its path keeps every point from the first move, not only the last.
      if (g.alt && (!g.kind || g.kind === 'lasso') && root.NemoNativeSelectLasso) {
        g.trail = g.trail || [[g.start.x, g.start.y]];
        var more = root.NemoNativeSelectLasso.extend(g.trail, world(ev.clientX, ev.clientY), g.wpp); if (more) g.trail.push(more);
      }
      if (!g.kind) classify();
      if (DRAGS.indexOf(g.kind) >= 0 && stale()) return abandon();
      if (g.kind) update();
    }
    async function marqueeEnd() {
      if (I.pickContext(root) !== g.ctx || !g.rect) return;
      var found = await I.marquee(root, g.rect);
      if (!found) return notice(root, 'Could not read the canvas just now — try again.');
      if (I.pickContext(root) !== g.ctx) return;
      var held = g.shift ? (root.selectedPaths || []) : [];
      root.selectedPaths = held.concat(found.filter(function (p) { return !held.some(function (q) { return q.data.strokeId === p.data.strokeId; }); }));
      root.state.selectedStrokeIndices = [];
      if (O) O.show(root);
      if (typeof root.updateUI === 'function') root.updateUI();
    }
    async function lassoEnd() {
      if (I.pickContext(root) !== g.ctx) return;
      var found = await root.NemoNativeSelectLasso.select(root, g.poly);
      if (!found) return notice(root, 'Could not read the canvas just now — try again.');
      if (I.pickContext(root) !== g.ctx) return;
      var held = g.shift ? (root.selectedPaths || []) : [];
      root.selectedPaths = held.concat(found.filter(function (p) { return !held.some(function (q) { return q.data.strokeId === p.data.strokeId; }); }));
      root.state.selectedStrokeIndices = [];
      if (O) O.show(root);
      if (typeof root.updateUI === 'function') root.updateUI();
    }
    // The release commits through commitMatrix (shared with the inspector's Transform fields and the arrow-key nudge).
    function commit() {
      if (g.dup) {
        var D = root.NemoNativeSelectAltDuplicate;
        if (!D) { notice(root, 'Duplicating is not available right now.'); return Promise.resolve('refused'); }
        return D.commit(root, g.sel, g.matrix, { pin: g.pin, stale: stale, cancelled: function () { return g.cancelled; }, release: function () { listen(false); } });
      }
      if (g.motion) { // an ELEMENT move is a Motion edit of its Position (one object.property.edit), never a geometry batch
        var M = root.NemoNativeMotionElement;
        if (!M) { notice(root, 'Moving an element is not available right now.'); return Promise.resolve('refused'); }
        return M.commitMove(root, g.sel, g.matrix, { pin: g.pin, stale: stale, cancelled: function () { return g.cancelled; }, release: function () { listen(false); } });
      }
      return commitMatrix(root, g.sel, g.matrix, { pin: g.pin, stale: stale, cancelled: function () { return g.cancelled; }, release: function () { listen(false); }, angle: g.kind === 'rotate' ? g.angle : 0,
        reclaim: true, landed: function () { g.landed = true; } }); // the preview is down already: one up later is the next drag's
    }
    async function end(ev) {
      // A press that never became a drag ends here, except Alt+click inside the selection: the baseline cloned it in place at the press, so the copy stays (selected).
      // The pivot gesture ends by writing the pivot onto the picked records (one restyle batch), whether it was a click or a drag.
      if (g.kind === 'pivot' && !g.cancelled) {
        g.cancelled = true; listen(false);
        try { if (!stale()) await root.NemoNativeSelectPivot.persist(root, g.sel); } catch (_) { /* the pivot stays a session choice */ }
        if (O) O.show(root);
        if (typeof root.updateUI === 'function') root.updateUI();
        return;
      }
      if (g.cancelled || (!g.active && !(g.dup && g.kind === 'move'))) return cancel();
      g.last = ev;
      try {
        if (!g.kind && pickDone) { await pickDone; if (g.cancelled) return; classify(); }
        if (g.kind === 'marquee') { update(); await marqueeEnd(); }
        else if (g.kind === 'lasso') { update(); await lassoEnd(); }
        else if (DRAGS.indexOf(g.kind) >= 0) {
          if (g.active) update(); else g.matrix = [1, 0, 0, 1, 0, 0]; // below the drag threshold the copy sits exactly where the original is
          if (g.kind && (g.dup || !identity(g.matrix)) && !g.cancelled) await (g.held ? g.held.settle(commit()) : commit()); // a copy dragged back to where it started is still a copy
        }
      } catch (_) { notice(root, 'The transform could not be applied.'); }
      finally {
        listen(false); letGo();
        if (O) { O.show(root); if (!g.landed) O.preview(root, null); }
        g.cancelled = true;
        if (typeof root.updateUI === 'function') root.updateUI();
        if (root.SMEngineBridge && typeof root.SMEngineBridge.renderNow === 'function') root.SMEngineBridge.renderNow();
      }
    }
    return { move: move, end: end, cancel: cancel, owns: function () { return !!handle || g.kind === 'pivot'; },
      altClick: function (ev) {
        if (g.kind === 'pivot' && !g.cancelled && !g.active) { end(ev); return true; } // an Alt+click that placed the pivot writes it onto the picked records
        if (g.cancelled || !g.dup || g.kind !== 'move' || g.active) return false; end(ev); return true; } };
  }
  // The engine-off Paper Tool is a second entry into this same native gesture. Keep its event bridge here so the old monolith forwards Tool
  // callbacks without creating a parallel pointer-intent controller.
  function paperTool(root, phase, e, abort) {
    var g = root._nativePaperSelectGesture;
    if (phase === 'down') {
      if (!root.state || root.state.tool !== 'select') return false;
      try { g = begin(root, e, abort); } catch (_) { g = null; }
      root._nativePaperSelectGesture = g;
      if (!g) notice(root, 'Native Select gestures are unavailable.');
      return true;
    }
    if (!g) return false;
    if (phase === 'move') { try { g.move(e); } catch (_) {} return true; }
    root._nativePaperSelectGesture = null;
    if (phase === 'cancel') { try { g.cancel(); } catch (_) {} return true; }
    if (phase === 'up') { try { g.end(e); } catch (_) {} return true; }
    return false;
  }
  // Cmd/Ctrl+A (baseline 1065e9d8 timeline.js onKeyDown): every selectable item of the ACTIVE layer, Select and Direct Select only. A native object
  // project builds no Paper children, so the items come from the same presented listing the marquee reads (a texture dab and a linked fill companion
  // follow their anchor and are never their own selection) and commit through the marquee's path: the pick context is checked before and after the
  // read, the queue-pending window is waited out, and a locked / hidden layer or an unreadable canvas shows ONE notice and changes nothing. Returns
  // false when this is not a native object project (or another tool is active) so the legacy handler runs; otherwise a promise (true = handled).
  function selectAll(root) {
    var I = root && root.NemoSelectCanvasIntent, O = root && root.NemoNativeSelectOverlay, st = root && root.state;
    if (!I || !st || (st.tool !== 'select' && st.tool !== 'subselect') || !I.objectProject(root)) return false;
    var idx = st.activeLayerIdx, keep = function (item) { return !(item.role === 'fill' && item.owner) && item.brush !== 'copy'; };
    return (async function () {
      var ctx = I.pickContext(root), s = await I.presentedSettled(root);
      if (!s) { if (I.pickContext(root) === ctx) notice(root, 'Could not read the canvas just now — try again.'); return true; }
      var info = I.layerList(root, s.pin)[idx];
      if (!info || info.locked === true || info.visible === false) { notice(root, 'The active layer is locked or hidden — nothing was selected.'); return true; }
      var layers;
      try { layers = await I.layerPaths(root, keep, false, idx); } catch (_) { layers = null; }
      if (I.pickContext(root) !== ctx) return true; // the tool, frame, layer or revision moved on while reading: the key no longer means this
      if (!layers) { notice(root, 'Could not read the canvas just now — try again.'); return true; }
      if (root.NemoNativeSelectionStyle && typeof root.NemoNativeSelectionStyle.flush === 'function') root.NemoNativeSelectionStyle.flush(root);
      root.selectedPaths = layers.paths; root.state.selectedStrokeIndices = [];
      root._layerActiveExplicit = false; // a canvas selection, not a layer-row one (baseline clearSel)
      if (O) O.show(root);
      if (typeof root.updateUI === 'function') root.updateUI();
      if (root.SMEngineBridge && typeof root.SMEngineBridge.renderNow === 'function') root.SMEngineBridge.renderNow();
      return true;
    }());
  }
  function bind(root) { return Object.freeze({ begin: function (e, abort) { return begin(root, e, abort); }, selectAll: function () { return selectAll(root); }, hitHandle: hitHandle }); }
  return Object.freeze({ bind: bind, begin: begin, paperTool: paperTool, selectAll: selectAll, hitHandle: hitHandle, matrixOf: matrixOf, commitMatrix: commitMatrix, unsupported: unsupported, unstorable: unstorable });
}));
