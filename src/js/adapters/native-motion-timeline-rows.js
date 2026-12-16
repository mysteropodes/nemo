/* Motion property rows in the timeline (Cyrill's mockup, 2026-12-16, step 2 of the property sub-rows).
 * Owner: Motion timeline UI. The open key tracks of a layer are already drawn as their own labelled rows under it
 * (native-layer-range-desktop.js refreshKeys, native-object-ui.js setKeyTimelineRows). This file adds what the mockup puts on
 * those rows and on the layer row, without a second writer:
 * - a twirl on every layer row: opening it selects the layer and opens the key track of every property the Motion panel lists
 *   for it (the panel's own Alt-click on each stopwatch); closing it hides that layer's tracks from the timeline only;
 * - on each property row: previous key / add-remove key / next key, the property's name and value as the panel shows them.
 *   Every write goes through the panel row's own controls (its stopwatch, its value field's change), so the panel stays the
 *   one owner of property edits, history and refusals; the previous/next arrows only move the playhead.
 * Several layers can be open at once, independent of the selection: the Motion panel lists the opened layers next to the
 * selected ones (native-motion-property-binding.js reads openLayers), so their rows and key tracks exist without selecting them.
 */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeMotionTimelineRows = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var states = new WeakMap();
  function state(root) { var s = states.get(root); if (!s) { s = { collapsed: new Map(), opened: new Map(), waiting: new Set(), busy: false, installed: false, scrubbing: null, generation: 0 }; states.set(root, s); } return s; }
  function collapsed(root, uid) { return state(root).collapsed.has(uid); }
  function word(root, key) { try { var v = root.SM && typeof root.SM.t === 'function' ? root.SM.t(key) : null; return typeof v === 'string' && v && v !== key ? v : key; } catch (_) { return key; } }
  // The panel's row key (native-motion-property-panel.js key/rowId): [contextId, layerUid, strokeId|null].
  function targetKey(t) { return JSON.stringify([t.contextId, t.layerUid, t.strokeId === undefined ? null : t.strokeId]); }
  function panelRows(doc) { var body = doc.getElementById && doc.getElementById('motion-props-body'); return body ? Array.prototype.slice.call(body.querySelectorAll('.motion-prop-row')) : []; }
  function panelRow(doc, target, property) {
    var k = targetKey(target);
    return panelRows(doc).find(function (r) { return r.dataset.property === property && r.dataset.targetKey === k; }) || null;
  }
  function layerRows(doc, uid) {
    return panelRows(doc).filter(function (r) { try { var k = JSON.parse(r.dataset.targetKey); return k[1] === uid && k[2] === null; } catch (_) { return false; } });
  }
  function doc0(root) { return root.document && root.document.getElementById ? root.document.getElementById('layer-list') : null; }
  function motion(root) { return !!root.state && root.state.appMode === 'motion'; }
  function refresh(root) { var R = root.NemoNativeLayerRangeDesktop; if (R && typeof R.refreshKeys === 'function') R.refreshKeys(root); }
  function frameWait(root) { return new Promise(function (resolve) { if (typeof root.requestAnimationFrame === 'function') root.requestAnimationFrame(function () { resolve(); }); else setTimeout(resolve, 16); }); }
  function click(root, node, init) {
    var Ctor = root.MouseEvent || (node.ownerDocument && node.ownerDocument.defaultView && node.ownerDocument.defaultView.MouseEvent);
    var event = Ctor ? new Ctor('click', Object.assign({ bubbles: true, cancelable: true }, init)) : Object.assign({ type: 'click' }, init);
    if (typeof node.dispatchEvent === 'function') node.dispatchEvent(event);
  }

  // Opening: let the panel list the layer, wait for its rows, then open the key track of each. One layer at a time: a layer
  // asked for meanwhile (several reopened after one write) waits its turn.
  async function expand(root, uid, quiet) {
    var s = state(root), doc = root.document; if (!motion(root)) return false;
    if (s.busy) { s.waiting.add(uid); return false; } s.busy = true;
    try {
      // The panel lists the opened layers next to the selection (native-motion-property-binding.js): ask it to read again.
      if (typeof root.updateUI === 'function') root.updateUI();
      var rows = [];
      for (var i = 0; i < 90 && !rows.length; i++) { await frameWait(root); rows = layerRows(doc, uid); }
      if (!rows.length) { if (!quiet && typeof root.showToast === 'function') root.showToast(word(root, 'The properties of this layer are not available right now.')); return false; }
      for (var r of rows) {
        var sw = r.querySelector('.motion-stopwatch'); if (!sw || !r.isConnected || r.dataset.property === 'order') continue; // Order has no key editor: its open track would refuse every key selection
        click(root, sw, { altKey: true, detail: 1 }); // the panel's own "open the key track" gesture; it never writes
        await frameWait(root);
      }
      return true;
    } finally {
      s.busy = false; refresh(root);
      var next = Array.from(s.waiting).find(function (u) { return s.opened.has(u); }); s.waiting.forEach(function (u) { if (!s.opened.has(u)) s.waiting.delete(u); });
      if (next) { s.waiting.delete(next); expand(root, next, true); }
    }
  }
  function tracksOf(value, uid) { return ((value && value.tracks) || []).filter(function (t) { return t.target.layerUid === uid; }).length; }
  function onTwirl(root, event) {
    var tw = event.target && event.target.closest ? event.target.closest('.ltwirl') : null, row = tw && tw.parentNode;
    if (!row || !row.classList || !row.classList.contains('native-object-layer') || !row.dataset.layerUid) return;
    event.preventDefault(); event.stopPropagation();
    if (!motion(root)) return;
    var uid = row.dataset.layerUid, s = state(root);
    if (tw.classList.contains('open')) { s.collapsed.set(uid, tracksOf(s.lastValue, uid)); s.opened.delete(uid); if (typeof root.updateUI === 'function') root.updateUI(); refresh(root); return; }
    s.collapsed.delete(uid); s.opened.set(uid, 0); expand(root, uid);
  }
  function install(root) {
    var s = state(root); if (s.installed || !root.document || typeof root.document.addEventListener !== 'function') return;
    s.installed = true;
    // Capture on document: the row's own name button and the layer drag never see a press on the twirl.
    root.document.addEventListener('click', function (event) { onTwirl(root, event); }, true);
    // A panel or window resize moves the columns: the next decorate places every box again.
    var moved = function () { s.generation++; if (s.relayout) return; s.relayout = true; frameWait(root).then(function () { s.relayout = false; refresh(root); }); };
    if (typeof root.addEventListener === 'function') root.addEventListener('resize', moved);
    // The layer panel's own resize handle and its Motion columns move the columns without a window resize.
    var list = root.document.getElementById && root.document.getElementById('layer-list');
    if (list && typeof root.ResizeObserver === 'function') new root.ResizeObserver(moved).observe(list);
    root.document.addEventListener('mousedown', function (event) { if (event.target && event.target.closest && event.target.closest('.native-object-layer>.ltwirl')) event.stopPropagation(); }, true);
    // Only the user's own gesture that opens a key drawer from the panel may show a folded layer again (see decorate):
    // Alt-click or double-click on a stopwatch, or Alt+Enter / Alt+Space on it (native-motion-property-value.js onSwKey).
    var touched = function (event) {
      if (!event.isTrusted) return;
      var opens = event.type === 'dblclick' || (event.altKey && (event.type === 'click' || event.key === 'Enter' || event.key === ' '));
      var t = event.target; if (!opens || !t || !t.closest || !t.closest('.motion-stopwatch')) return;
      var uid = null, inside = false;
      for (var n = t; n; n = n.parentNode) {
        if (uid === null && n.dataset && n.dataset.targetKey) { try { uid = JSON.parse(n.dataset.targetKey)[1]; } catch (_) { uid = null; } }
        if (n.id === 'motion-props-body') { inside = true; break; }
      }
      if (inside && uid !== null) s.touch = { uid: uid, at: Date.now() };
    };
    ['click', 'dblclick', 'keydown'].forEach(function (type) { root.document.addEventListener(type, touched, true); });
  }
  // A recent drawer-opening gesture of the user's own on this layer; it unfolds the layer once.
  function touchedFor(s, uid) { var ok = !!s.touch && Date.now() - s.touch.at < 3000 && s.touch.uid === uid; if (ok) s.touch = null; return ok; }

  // One property row's controls, mirrored from its panel row.
  function stop(event) { event.stopPropagation(); }
  function control(doc, cls, text, title) { var el = doc.createElement('span'); el.className = cls; el.textContent = text; if (title) el.title = title; return el; }
  // The value as read, at most three decimals (display only: the field keeps the full value and every write goes through it).
  function shown(text) { var n = Number(text); return text !== '' && Number.isFinite(n) ? String(Math.round(n * 1000) / 1000) : String(text); }
  function keyHere(sw) { var p = sw && sw.querySelector('path'); return !!p && p.getAttribute('fill') === 'currentColor'; }
  function nearest(track, frame, dir) {
    var list = (track.items || []).map(function (k) { return k.frame; }).filter(function (f) { return dir < 0 ? f < frame - 1e-6 : f > frame + 1e-6; });
    return list.length ? (dir < 0 ? Math.max.apply(null, list) : Math.min.apply(null, list)) : null;
  }
  // The panel field is found again on release: the panel may have repainted its rows during the drag.
  function scrub(root, track, index, out) {
    return function (event) {
      if (event.button !== undefined && event.button !== 0) return;
      event.preventDefault(); event.stopPropagation();
      var doc = root.document, field = function () { var r = panelRow(doc, track.target, track.property); return r ? r.querySelectorAll('input.motion-val')[index] || null : null; };
      var input = field(), start = input ? parseFloat(input.value) : NaN, x0 = event.clientX, moved = false, value = start, st = state(root), id = out.parentNode && out.parentNode.parentNode && out.parentNode.parentNode.parentNode;
      if (!Number.isFinite(start)) return;
      st.scrubbing = id || null; // the row being dragged is not rebuilt until release
      function move(e) { var step = e.shiftKey ? 0.1 : e.altKey ? 10 : 1, dx = e.clientX - x0; if (Math.abs(dx) > 2) moved = true; value = Math.round((start + dx * step) * 1000) / 1000; out.textContent = String(value); }
      function up() {
        doc.removeEventListener('mousemove', move, true); doc.removeEventListener('mouseup', up, true); st.scrubbing = null;
        var live = field();
        if (moved && value !== start) {
          // One commit on release through the panel field's own change (one native history entry).
          if (!live || live.disabled) { out.textContent = String(start); if (typeof root.showToast === 'function') root.showToast(word(root, 'The properties of this layer are not available right now.')); return; }
          live.value = String(value); live.dispatchEvent(new (root.Event || Event)('change', { bubbles: true }));
        } else if (!moved && live) { if (live.scrollIntoView) live.scrollIntoView({ block: 'nearest' }); live.focus(); if (live.select) live.select(); }
      }
      doc.addEventListener('mousemove', move, true); doc.addEventListener('mouseup', up, true);
    };
  }
  function build(root, line, track) {
    var doc = root.document, panel = panelRow(doc, track.target, track.property);
    var name = panel && panel.querySelector('.motion-prop-name'), sw = panel && panel.querySelector('.motion-stopwatch');
    var inputs = panel ? Array.prototype.slice.call(panel.querySelectorAll('input.motion-val')) : [];
    // Unchanged row (same track, name, values, key state, playhead, keys, layout): nothing to rebuild or measure (CLAUDE.md §5bis b).
    var sig = JSON.stringify([targetKey(track.target), track.property, name ? name.textContent : '', inputs.map(function (i) { return i.value; }),
      sw ? [sw.className, sw.title, keyHere(sw), sw.getAttribute('aria-disabled')] : null, root.state.currentFrame, (track.items || []).map(function (k) { return k.frame; }), state(root).generation]);
    if (line._tlSig === sig && line._tlBox && line._tlBox.parentNode === line) return;
    line._tlSig = sig;
    var box = control(doc, 'tl-prop', ''), nav = control(doc, 'tl-nav', '');
    var prev = control(doc, 'tl-prev', '◀', word(root, 'Previous key')), key = control(doc, 'tl-key', '◆', sw ? sw.title : ''), next = control(doc, 'tl-next', '▶', word(root, 'Next key'));
    key.classList.toggle('here', keyHere(sw)); key.classList.toggle('on', !!sw && sw.classList.contains('on')); key.classList.toggle('disabled', !sw || sw.getAttribute('aria-disabled') === 'true');
    [prev, next].forEach(function (arrow, i) {
      var target = nearest(track, root.state.currentFrame, i ? 1 : -1); arrow.classList.toggle('disabled', target === null);
      arrow.addEventListener('click', function (event) { stop(event); var f = nearest(track, root.state.currentFrame, i ? 1 : -1); if (f !== null && typeof root.goToFrame === 'function') root.goToFrame(Math.round(f)); });
    });
    // The panel stopwatch's keyboard path (detail 0) applies its one intent at once: animate, add the key here, or remove it.
    key.addEventListener('click', function (event) { stop(event); var live = panelRow(doc, track.target, track.property), s2 = live && live.querySelector('.motion-stopwatch'); if (s2) click(root, s2, { detail: 0 }); });
    nav.appendChild(prev); nav.appendChild(key); nav.appendChild(next); box.appendChild(nav);
    // The mockup's stopwatch before the name: lit while the property is animated; a click is a click on the panel stopwatch.
    var clock = control(doc, 'tl-clock', '', sw ? sw.title : ''); clock.classList.toggle('on', !!sw && sw.classList.contains('on'));
    clock.addEventListener('click', function (event) { stop(event); var live = panelRow(doc, track.target, track.property), s2 = live && live.querySelector('.motion-stopwatch'); if (s2) click(root, s2, { detail: 1 }); });
    box.appendChild(clock);
    box.appendChild(control(doc, 'tl-name', name ? name.textContent : track.property));
    var values = control(doc, 'tl-values', '');
    inputs.forEach(function (input, i) { var v = control(doc, 'tl-value', shown(input.value)); v.addEventListener('mousedown', scrub(root, track, i, v)); values.appendChild(v); });
    box.appendChild(values);
    ['mousedown', 'click', 'dblclick', 'contextmenu'].forEach(function (type) { box.addEventListener(type, stop); });
    line.textContent = ''; line.appendChild(box); line._tlBox = box; line.dataset.tlTrack = targetKey(track.target) + '|' + track.property;
    place(root, line, box);
  }
  // Cyrill's mockup: an open layer shows two lines above its property rows, its links (Parent, Matte, Path chips) and the
  // Transform group title. native-layer-range-desktop.js asks for them so both panels reserve the same lines (CLAUDE.md §11).
  function headLines(root) { return motion(root) ? [word(root, 'Links'), word(root, 'Transform')] : []; }
  // Cyrill's mockup: a property with an enabled expression is followed by its expression line. One list of lines per open layer,
  // used by the grid for its labels and lanes and by decorate for what each line shows, so both panels agree (CLAUDE.md §11).
  function hasExpr(root, track) { var r = motion(root) ? panelRow(root.document, track.target, track.property) : null; return !!r && !!r._nemoExprSource && !!r.querySelector('.motion-expr-btn.on'); }
  function entries(root, tracks) {
    var out = headLines(root).map(function (label, i) { return { head: i, label: label }; });
    tracks.forEach(function (t) { out.push({ track: t }); if (hasExpr(root, t)) out.push({ track: t, expr: true, label: word(root, 'Expression: {name}').replace('{name}', t.property) }); });
    return out;
  }
  function lanes(root, tracks, label) {
    var list = entries(root, tracks), at = new Map();
    list.forEach(function (e, i) { if (e.track && !e.expr) at.set(e.track, i); });
    return { labels: list.map(function (e) { return e.track && !e.expr ? label(e.track) : e.label; }), lane: function (t) { return at.get(t); } };
  }
  var BARE = ['folder', 'null', 'effect']; // no matte and no path on these (native-motion-layer-link-rows.js)
  function links(root, uid) {
    var P = root.NemoNativeLayerParent, A = null, C = null;
    try { A = P && typeof P.desktop === 'function' ? P.desktop(root) : null; } catch (_) { A = null; }
    var li = A ? A.indexOf(uid) : -1; if (li < 0) return null;
    if (root.state.activeSymbolId || root.state.activeCompositionId) return null; // inside a component the links are not the scene's: no chips
    try { C = root.NemoNativeObjectLayerCompositing ? root.NemoNativeObjectLayerCompositing.desktop(root) : null; } catch (_) { C = null; }
    var nameOf = function (u) { var at = u ? A.indexOf(u) : -1; return at < 0 ? null : A.nameOf(at); };
    var bare = BARE.indexOf(A.rowKind(li)) >= 0, mode = C && !bare ? C.matteOf(li) : 'none', src = C && mode !== 'none' ? C.sourceOf(li) : null;
    return { P: P, A: A, li: li, bare: bare, parent: nameOf(A.parentUidOf(li)), path: bare ? null : nameOf(A.followPathUidOf(li)),
      matte: mode === 'none' ? null : (nameOf(src) || (li + 1 < A.count() ? A.nameOf(li + 1) : '?')) };
  }
  // One chip: dashed and dim with its label when unset, filled with the linked layer's name when set (mockup .chip / .chip.on).
  function chip(root, kind, label, value, open, clear) {
    var doc = root.document, el = control(doc, 'tl-chip tl-chip-' + kind + (value ? ' on' : ''), value || label, label + (value ? ' : ' + value : ''));
    el.addEventListener('click', function (event) { stop(event); event.preventDefault(); open(el, event); });
    el.addEventListener('contextmenu', function (event) { stop(event); event.preventDefault(); if (value) clear(); });
    return el;
  }
  function buildHead(root, line, uid, kind) {
    // During playback a built line keeps its chips: links do not change while playing, and decorate runs on every tick.
    if (root.state.playing && line._tlSig && line._tlBox && line._tlBox.parentNode === line) return;
    var doc = root.document, L = kind === 0 ? links(root, uid) : null;
    var sig = JSON.stringify([uid, kind, L ? [L.parent, L.matte, L.path, L.bare] : null, state(root).generation]);
    if (line._tlSig === sig && line._tlBox && line._tlBox.parentNode === line) return;
    line._tlSig = sig;
    var box = control(doc, 'tl-prop tl-head' + (kind === 0 ? ' tl-links' : ' tl-group'), '');
    if (kind === 1) box.appendChild(control(doc, 'tl-name', word(root, 'Transform')));
    else if (L) {
      var changed = function () { if (typeof root.renderLayerList === 'function') root.renderLayerList(); if (typeof root.renderTimeline === 'function') root.renderTimeline(); };
      var menu = function (el, items) { if (typeof root.showContextMenu !== 'function') return; var r = el.getBoundingClientRect(); root.showContextMenu(r.left, r.bottom + 2, items); };
      var at = function () { return L.A.indexOf(uid); }; // re-resolved on use: the layer table can change while the row is shown
      var chips = control(doc, 'tl-chips', '');
      // Parent A: the layer row's own Parent cell menu and right-click clear (native-layer-parent.js cell).
      chips.appendChild(chip(root, 'parent', word(root, 'Parent'), L.parent, function (el) { if (at() >= 0) menu(el, L.P.parentMenuItems(root, L.A, at(), changed)); },
        function () { if (at() >= 0 && L.A.parentUidOf(at())) L.P.parentCleared(root, L.A, at(), changed); }));
      if (!L.bare) {
        // Matte: the Motion panel's Matte pill (native-motion-layer-link-rows.js matteMenu), built for this layer and clicked where the chip was.
        chips.appendChild(chip(root, 'matte', word(root, 'Matte'), L.matte, function (el, event) {
          var R = root.NemoNativeMotionLayerLinkRows, built = R && R.build(root, { contextId: 'scene-root', layerUid: uid });
          var pill = built && Array.prototype.slice.call(built.node.children).map(function (r) { return r.querySelector('.motion-parent-pill'); })[2];
          if (pill) click(root, pill, { clientX: event.clientX, clientY: event.clientY });
          if (built) built.dispose();
        }, function () {
          var C = root.NemoNativeObjectLayerCompositing && root.NemoNativeObjectLayerCompositing.desktop(root), i = at();
          if (C && i >= 0 && C.matteOf(i) !== 'none') C.setMatteMode(i, 'none').then(function () { if (typeof root.nativeCompositingRefresh === 'function') root.nativeCompositingRefresh(); },
            function (error) { if (typeof root.nativeCompositingRefused === 'function') root.nativeCompositingRefused(error); else if (typeof root.showToast === 'function') root.showToast('Native layer compositing command was refused.'); });
        }));
        // Path: the Follow Path picker and right-click clear of the same panel row.
        var none = function () {}; // the path edit already repaints the list and the grid (native-layer-parent.js)
        chips.appendChild(chip(root, 'path', word(root, 'Path'), L.path, function (el) { if (at() >= 0) menu(el, L.P.followPathMenuItems(root, L.A, at(), none)); },
          function () { if (at() >= 0 && L.A.followPathUidOf(at())) L.P.followPathSet(root, L.A, at(), null, none); }));
      }
      box.appendChild(chips);
    }
    ['mousedown', 'click', 'dblclick', 'contextmenu'].forEach(function (type) { box.addEventListener(type, stop); });
    line.textContent = ''; line.appendChild(box); line._tlBox = box; delete line.dataset.tlTrack;
    place(root, line, box);
  }
  // A grid text whose line is gone or now shows something else is removed (after a reset, a relayout or a close).
  function sweep(root) {
    var grid = root.document && root.document.getElementById && root.document.getElementById('frame-grid'); if (!grid) return;
    Array.prototype.forEach.call(grid.querySelectorAll('.tl-expr-code'), function (n) { var l = n._tlLine; if (!l || !l.isConnected || l._tlCode !== n || !l._tlBox || !l._tlBox.classList.contains('tl-expr')) n.parentNode.removeChild(n); });
  }
  var sources = new WeakMap(); // root -> Map(track key -> {revision, text, reading}): read again only after an edit (a new revision)
  function sourceText(root, track, panel) {
    var all = sources.get(root); if (!all) { all = new Map(); sources.set(root, all); }
    var k = targetKey(track.target) + '|' + track.property, got = all.get(k), reader = panel && panel._nemoExprSource, rev = null;
    try { rev = reader ? reader.revision() : null; } catch (_) { rev = null; }
    if (reader && rev !== null && (!got || got.revision !== rev) && !(got && got.reading === rev)) {
      got = got || { revision: null, text: '' }; got.reading = rev; all.set(k, got);
      Promise.resolve().then(function () { return reader.read(); }).then(function (src) {
        var text = src && typeof src.code === 'string' ? src.code : '', changed = text !== got.text;
        got.revision = rev; got.reading = null; got.text = text; if (changed) refresh(root); // one repaint only when the text changed
      }, function () { got.reading = null; }); // a refused read is tried again at the next decorate
    }
    return got ? got.text : '';
  }
  // The expression line: "= Expression : <name>" on the left, the expression's text on the grid row (mockup .exprline). A click on
  // either opens the panel's expression editor (its f(x) button), the only place the expression is edited.
  function buildExpr(root, line, track, uid, lane) {
    var doc = root.document, panel = panelRow(doc, track.target, track.property), name = panel && panel.querySelector('.motion-prop-name');
    var open = function (event) { stop(event); event.preventDefault(); var live = panelRow(doc, track.target, track.property), fx = live && live.querySelector('.motion-expr-btn'); if (fx) click(root, fx, { detail: 1 }); };
    var text = sourceText(root, track, panel).replace(/\s+/g, ' ').trim();
    var sig = JSON.stringify([targetKey(track.target), track.property, 'expr', name ? name.textContent : '', text, lane, state(root).generation]);
    if (line._tlSig === sig && line._tlBox && line._tlBox.parentNode === line && line._tlCode && line._tlCode.parentNode) return;
    line._tlSig = sig;
    var box = control(doc, 'tl-prop tl-expr', ''), label = control(doc, 'tl-name', '= ' + word(root, 'Expression: {name}').replace('{name}', name ? name.textContent : track.property));
    box.appendChild(label); box.addEventListener('click', open);
    ['mousedown', 'dblclick', 'contextmenu'].forEach(function (type) { box.addEventListener(type, stop); });
    line.textContent = ''; line.appendChild(box); line._tlBox = box; delete line.dataset.tlTrack;
    place(root, line, box);
    // The grid side: the text on the layer's frame row, at this line's lane (native-layer-range-desktop.js lays lane i at (i+1)*24).
    if (line._tlCode && line._tlCode.parentNode) line._tlCode.parentNode.removeChild(line._tlCode);
    var grid = doc.getElementById('frame-grid'), row = grid && Array.prototype.find.call(grid.querySelectorAll('.native-layer-range-row'), function (r) { return r.dataset.layerUid === uid; });
    if (!row) return;
    var code = control(doc, 'tl-expr-code', text, word(root, 'Edit expression')); code.style.top = ((lane + 1) * 24) + 'px';
    code.addEventListener('click', open); code.addEventListener('pointerdown', function (event) { event.preventDefault(); }); // no grid marquee (capture on #fg-wrap) from its mousedown ['mousedown', 'dblclick', 'contextmenu'].forEach(function (type) { code.addEventListener(type, stop); });
    code._tlLine = line; row.appendChild(code); line._tlCode = code;
  }
  // The row spans the whole layer row like the mockup: arrows under the switches, the name under the layer name, the value
  // from the 3D column on. The line sits inside the layer's name button, so the box is placed from the row's own geometry.
  function place(root, line, box) {
    // Measured once per layout generation (a resize bumps it); later rebuilds reuse the numbers without touching layout.
    var gen = state(root).generation, c = line._tlPlace;
    if (!c || c.gen !== gen) {
      var row = line.closest && line.closest('.native-object-layer'), pick = row && row.querySelector('.lnm');
      if (!row || !pick || typeof line.getBoundingClientRect !== 'function') return;
      var r = row.getBoundingClientRect(), l = line.getBoundingClientRect(), p = pick.getBoundingClientRect(), col = row.querySelector('.motion-col-3d');
      if (!(r.width > 0)) return;
      var cr = col && col.getBoundingClientRect(), at = cr && cr.width ? cr.left : r.right - 96;
      // The box covers the whole row (its own sunken background); the arrows sit under the eye and lock switches (the row's
      // second child, native-layer-list-presenter.js), the stopwatch and name are indented under the layer name.
      var eye = row.children[1], er = eye && eye.getBoundingClientRect ? eye.getBoundingClientRect() : null;
      c = line._tlPlace = { gen: gen, left: (r.left - l.left) + 'px', width: r.width + 'px', nav: Math.max(0, er && er.width ? er.left - r.left : 6) + 'px',
        clock: Math.max(0, p.left - r.left + 18) + 'px', name: Math.max(0, p.left - r.left + 36) + 'px', value: Math.max(0, at - r.left) + 'px' }; // values start at the 3D column
    }
    box.style.left = c.left; box.style.width = c.width;
    box.style.setProperty('--tl-nav-x', c.nav); box.style.setProperty('--tl-clock-x', c.clock);
    box.style.setProperty('--tl-name-x', c.name); box.style.setProperty('--tl-value-x', c.value);
  }
  // A stopwatch toggle or a value write repaints the panel and closes key tracks (pre-existing panel behaviour). A layer opened
  // with its twirl keeps all its properties open: its tracks are opened again (its twirl is the way to close them).
  function reopen(root, st, row, uid, count) {
    if (!st.opened.has(uid) || !motion(root)) return;
    // The most tracks this opened layer has shown: fewer now means a write's panel refresh closed some (several layers can lose
    // theirs at once). They are opened again once the refreshes settle; a row that never opens does not lower the mark, so no loop.
    var most = st.opened.get(uid); if (count > most) st.opened.set(uid, count);
    // One attempt per drop: the mark comes down to what is shown when the attempt starts, so a track the panel keeps hidden
    // (filter, search, collapsed panel, a drawer closed there) is not asked for again and again.
    if (count < most && !st.heal) st.heal = setTimeout(function () {
      st.heal = null; st.opened.forEach(function (m, u) { var now = tracksOf(st.lastValue, u); if (now < m) { st.opened.set(u, now); expand(root, u, true); } });
    }, 300);
  }
  // Called by the frame grid after every key refresh: marks the twirls and dresses the property rows the grid just laid out.
  function decorate(root, value, again) {
    install(root);
    // The panel repaints its values after a frame change on its own schedule: read them once more shortly after.
    var st = state(root); st.lastValue = value; st.reset = !value;
    // The grid resets before every redraw, and draws nothing when no track is open at all: only a reset that no redraw
    // follows in the same task means every track closed.
    // (A failed or not-yet-ready redraw also lands here; reopening is then a no-op: the panel reuses an open drawer.)
    if (!value) sweep(root);
    if (!value) setTimeout(function () { if (!st.reset || st.lastValue) return; var l = doc0(root); if (l) Array.prototype.forEach.call(l.querySelectorAll('.native-object-layer'), function (row) { reopen(root, st, row, row.dataset.layerUid, 0); }); }, 0);
    if (!again && !root.state.playing) { clearTimeout(st.later); st.later = setTimeout(function () { decorate(root, value, true); }, 250); }
    var doc = root.document, list = doc && doc.getElementById && doc.getElementById('layer-list'); if (!list) return;
    // A drawer the user opens from the panel for a layer whose twirl was closed shows it again.
    // A drawer that only comes back after a panel refresh does not: that reopened folded layers by themselves (Mac run 6).
    var reopened = false;
    st.collapsed.forEach(function (count, uid) { if (value && tracksOf(value, uid) > count && touchedFor(st, uid)) { st.collapsed.delete(uid); reopened = true; } else if (value) st.collapsed.set(uid, Math.min(count, tracksOf(value, uid))); });
    if (reopened) { Promise.resolve().then(function () { refresh(root); }); return; }
    var byLayer = new Map();
    ((value && value.tracks) || []).forEach(function (t) { if (collapsed(root, t.target.layerUid)) return; var g = byLayer.get(t.target.layerUid) || []; g.push(t); byLayer.set(t.target.layerUid, g); });
    Array.prototype.forEach.call(list.querySelectorAll('.native-object-layer'), function (row) {
      var uid = row.dataset.layerUid, tracks = byLayer.get(uid) || [], tw = row.querySelector('.ltwirl');
      if (value) reopen(root, st, row, uid, tracks.length); // a reset (null) is not a close
      if (tw) { tw.classList.toggle('open', tracks.length > 0); tw.title = word(root, tracks.length ? 'Hide properties' : 'Show properties'); }
      var pick = row.querySelector('.lnm'), lines = pick ? Array.prototype.slice.call(pick.children).slice(1) : [];
      var list = tracks.length ? entries(root, tracks) : [];
      // An expression switched on or off since the grid laid these lines out: lay them out again (once per change).
      if (list.length !== lines.length) {
        if (list.some(function (e) { return e.expr; }) || lines.some(function (l) { return !!l._tlCode; })) { var ask = uid + ':' + list.length; if (st.asked !== ask) { st.asked = ask; Promise.resolve().then(function () { refresh(root); }); } }
        // Until then (or for lines laid out without the head lines) the links and Transform lines come first, then one per track;
        // a line laid out for an expression switched off since keeps its text rather than taking the next property's controls.
        var head = Math.max(0, Math.min(headLines(root).length, lines.length - tracks.length)), rest = list.filter(function (e) { return !e.expr && (e.track || e.head < head); });
        list = lines.map(function (l) { return l._tlCode ? null : rest.shift(); });
      } else if (st.asked && st.asked.indexOf(uid + ':') === 0) st.asked = null; // laid out as asked: a later change may ask again
      lines.forEach(function (line, i) { var e = list[i]; if (!e || line === st.scrubbing) return; if (e.expr) buildExpr(root, line, e.track, uid, i); else if (e.track) build(root, line, e.track); else buildHead(root, line, uid, e.head); });
    });
    sweep(root);
  }
  // The layers opened with their twirl, for the Motion panel's scope (several open at once, independent of the selection).
  // The binding passes the layer table it reads: a layer no longer in it (deleted, another project or component) is forgotten.
  // A layer only hidden from the list (closed folder, shy) stays open.
  function openLayers(root, table) {
    var opened = state(root).opened;
    if (Array.isArray(table)) opened.forEach(function (m, u) { if (table.indexOf(u) < 0) opened.delete(u); });
    return Array.from(opened.keys());
  }
  return Object.freeze({ collapsed: collapsed, openLayers: openLayers, headLines: headLines, lanes: lanes, decorate: decorate, install: install, targetKey: targetKey });
}));
