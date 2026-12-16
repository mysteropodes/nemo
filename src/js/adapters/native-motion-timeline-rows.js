/* Motion property rows in the timeline (Cyrill's mockup, 2026-12-16, step 2 of the property sub-rows).
 * Owner: Motion timeline UI. The open key tracks of a layer are already drawn as their own labelled rows under it
 * (native-layer-range-desktop.js refreshKeys, native-object-ui.js setKeyTimelineRows). This file adds what the mockup puts on
 * those rows and on the layer row, without a second writer:
 * - a twirl on every layer row: opening it selects the layer and opens the key track of every property the Motion panel lists
 *   for it (the panel's own Alt-click on each stopwatch); closing it hides that layer's tracks from the timeline only;
 * - on each property row: previous key / add-remove key / next key, the property's name and value as the panel shows them.
 *   Every write goes through the panel row's own controls (its stopwatch, its value field's change), so the panel stays the
 *   one owner of property edits, history and refusals; the previous/next arrows only move the playhead.
 * Limits: the panel lists the selected layer only, so opening a layer selects it; one layer's tracks are open at a time.
 */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeMotionTimelineRows = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var states = new WeakMap();
  function state(root) { var s = states.get(root); if (!s) { s = { collapsed: new Map(), opened: new Map(), busy: false, installed: false, scrubbing: null, generation: 0 }; states.set(root, s); } return s; }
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

  // Opening: select the layer, wait for the panel to list it, then open the key track of each of its rows.
  async function expand(root, row, uid) {
    var s = state(root), doc = root.document; if (s.busy || !motion(root)) return false; s.busy = true;
    try {
      if (!row.classList.contains('sel')) { var pick = row.querySelector('.lnm'); if (pick) pick.click(); }
      var rows = [];
      for (var i = 0; i < 90 && !rows.length; i++) { await frameWait(root); rows = layerRows(doc, uid); }
      if (!rows.length) { if (typeof root.showToast === 'function') root.showToast(word(root, 'The properties of this layer are not available right now.')); return false; }
      for (var r of rows) {
        var sw = r.querySelector('.motion-stopwatch'); if (!sw || !r.isConnected) continue;
        click(root, sw, { altKey: true, detail: 1 }); // the panel's own "open the key track" gesture; it never writes
        await frameWait(root);
      }
      return true;
    } finally { s.busy = false; refresh(root); }
  }
  function tracksOf(value, uid) { return ((value && value.tracks) || []).filter(function (t) { return t.target.layerUid === uid; }).length; }
  function onTwirl(root, event) {
    var tw = event.target && event.target.closest ? event.target.closest('.ltwirl') : null, row = tw && tw.parentNode;
    if (!row || !row.classList || !row.classList.contains('native-object-layer') || !row.dataset.layerUid) return;
    event.preventDefault(); event.stopPropagation();
    if (!motion(root)) return;
    var uid = row.dataset.layerUid, s = state(root);
    if (tw.classList.contains('open')) { s.collapsed.set(uid, tracksOf(s.lastValue, uid)); s.opened.delete(uid); refresh(root); return; }
    s.collapsed.delete(uid); s.opened.set(uid, 0); expand(root, row, uid);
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
  }

  // One property row's controls, mirrored from its panel row.
  function stop(event) { event.stopPropagation(); }
  function control(doc, cls, text, title) { var el = doc.createElement('span'); el.className = cls; el.textContent = text; if (title) el.title = title; return el; }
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
    box.appendChild(control(doc, 'tl-name', name ? name.textContent : track.property));
    var values = control(doc, 'tl-values', '');
    inputs.forEach(function (input, i) { var v = control(doc, 'tl-value', input.value); v.addEventListener('mousedown', scrub(root, track, i, v)); values.appendChild(v); });
    box.appendChild(values);
    ['mousedown', 'click', 'dblclick', 'contextmenu'].forEach(function (type) { box.addEventListener(type, stop); });
    line.textContent = ''; line.appendChild(box); line._tlBox = box; line.dataset.tlTrack = targetKey(track.target) + '|' + track.property;
    place(root, line, box);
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
      c = line._tlPlace = { gen: gen, left: (r.left + 6 - l.left) + 'px', width: Math.max(0, r.width - 12) + 'px',
        name: Math.max(0, p.left - r.left - 6 + 14) + 'px', value: Math.max(0, at - r.left - 6) + 'px' }; // values start at the 3D column
    }
    box.style.left = c.left; box.style.width = c.width;
    box.style.setProperty('--tl-name-x', c.name); box.style.setProperty('--tl-value-x', c.value);
  }
  // A stopwatch toggle repaints the panel and closes every key track at once (pre-existing panel behaviour); a layer opened
  // with its twirl is opened again then. One track closed at a time (the panel's own drawer close) is left closed, and a
  // layer that is no longer the selected one is forgotten (the panel lists the selected layer only).
  function reopen(root, st, row, uid, count) {
    if (!st.opened.has(uid) || !motion(root)) return;
    if (!row.classList.contains('sel')) { st.opened.delete(uid); return; }
    var before = st.opened.get(uid); st.opened.set(uid, count);
    if (count === 0 && before >= 2 && !st.busy) expand(root, row, uid);
  }
  // Called by the frame grid after every key refresh: marks the twirls and dresses the property rows the grid just laid out.
  function decorate(root, value, again) {
    install(root);
    // The panel repaints its values after a frame change on its own schedule: read them once more shortly after.
    var st = state(root); st.lastValue = value; st.reset = !value;
    // The grid resets before every redraw, and draws nothing when no track is open at all: only a reset that no redraw
    // follows in the same task means every track closed.
    // (A failed or not-yet-ready redraw also lands here; reopening is then a no-op: the panel reuses an open drawer.)
    if (!value) setTimeout(function () { if (!st.reset || st.lastValue) return; var l = doc0(root); if (l) Array.prototype.forEach.call(l.querySelectorAll('.native-object-layer'), function (row) { reopen(root, st, row, row.dataset.layerUid, 0); }); }, 0);
    if (!again && !root.state.playing) { clearTimeout(st.later); st.later = setTimeout(function () { decorate(root, value, true); }, 250); }
    var doc = root.document, list = doc && doc.getElementById && doc.getElementById('layer-list'); if (!list) return;
    // A drawer opened from the panel for a layer whose twirl was closed shows it again.
    var reopened = false;
    st.collapsed.forEach(function (count, uid) { if (value && tracksOf(value, uid) > count) { st.collapsed.delete(uid); reopened = true; } else if (value) st.collapsed.set(uid, Math.min(count, tracksOf(value, uid))); });
    if (reopened) { Promise.resolve().then(function () { refresh(root); }); return; }
    var byLayer = new Map();
    ((value && value.tracks) || []).forEach(function (t) { if (collapsed(root, t.target.layerUid)) return; var g = byLayer.get(t.target.layerUid) || []; g.push(t); byLayer.set(t.target.layerUid, g); });
    Array.prototype.forEach.call(list.querySelectorAll('.native-object-layer'), function (row) {
      var uid = row.dataset.layerUid, tracks = byLayer.get(uid) || [], tw = row.querySelector('.ltwirl');
      if (value) reopen(root, st, row, uid, tracks.length); // a reset (null) is not a close
      if (tw) { tw.classList.toggle('open', tracks.length > 0); tw.title = word(root, tracks.length ? 'Hide properties' : 'Show properties'); }
      var pick = row.querySelector('.lnm'), lines = pick ? Array.prototype.slice.call(pick.children).slice(1) : [];
      lines.forEach(function (line, i) { if (tracks[i] && line !== st.scrubbing) build(root, line, tracks[i]); });
    });
  }
  return Object.freeze({ collapsed: collapsed, decorate: decorate, install: install, targetKey: targetKey });
}));
