// ---- TIMELINE MARKERS (2026-07-25) ----
// After Effects' two marker scopes, which Nemo had neither of:
//   - COMP markers  (state.markers)      — on the ruler strip, project-wide
//   - LAYER markers (ld.markers)         — on that layer's own bar row
// Both are {frame, name, color}. They are annotations only: nothing reads
// them at render time, so they can never desync from the drawing — which is
// also why they live outside the frame data rather than on a frame object.
//
// Why a separate file: markers are additive chrome over the existing grid
// (absolutely positioned overlays anchored to frame*FC), with no hook into
// the stroke/keyframe pipelines at all. Keeping them out of timeline.js's
// already-long render path means the "which reader did I forget" family of
// bug (CLAUDE.md §1) simply doesn't apply here — nothing else consumes them.
(function () {
  var DEFAULT_COLOR = '#e8b64c';
  var MARKER_HEX = /^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/;
  function native() { return !!(window.__TAURI__ && window.__TAURI__.core); }
  // Inside an entered component the markers are the component's own (sym.markers); the scene keeps the composition controller.
  function owner() { var s = window.NemoNativeComponentState; return s && s.active() ? s : window.NemoNativeCompositionController; }
  function projection() { var c = owner(); return c && c.read(); }
  function unavailable() { if (window.showToast) showToast('Native markers are unavailable.'); }
  // The timeline the markers live on: an entered native component's own length (the owner clamps there), else the composition's.
  function frames() {
    var c = window.NemoNativeComponentContext, here = null;
    try { here = native() && c && typeof c.presented === 'function' ? c.presented(window) : null; } catch (_) { here = null; }
    return here && Number.isSafeInteger(here.totalFrames) && here.totalFrames > 0 ? here.totalFrames : state.totalFrames;
  }
  function intent(action, origin) {
    var c = owner();
    if (!c || !origin) { unavailable(); return null; }
    c.edit(action, origin); return true;
  }
  function ordinal(m, origin) { return origin && origin.composition.markers.indexOf(m) >= 0 ? m.ordinal : null; }

  function compMarkers() {
    if (native()) { var p = projection(); return p ? p.composition.markers : []; }
    if (!state.markers) state.markers = [];
    return state.markers;
  }
  function layerMarkers(ld) {
    if (native()) return []; // Layer-marker authoring has no admitted native owner yet.
    if (!ld.markers) ld.markers = [];
    return ld.markers;
  }
  function markerAt(list, frame) {
    for (var i = 0; i < list.length; i++) if (list[i].frame === frame) return list[i];
    return null;
  }
  function sortMarkers(list) { list.sort(function (a, b) { return a.frame - b.frame; }); }

  // ---- model ----------------------------------------------------------
  function addCompMarker(frame, name, origin) {
    if (native()) {
      origin = arguments.length > 2 ? origin : projection();
      frame = Math.max(0, Math.min(state.totalFrames - 1, frame == null ? state.currentFrame : frame));
      return intent({ kind: 'addMarker', frame: frame, name: name || '', color: DEFAULT_COLOR }, origin);
    }
    var list = compMarkers();
    frame = Math.max(0, Math.min(state.totalFrames - 1, frame == null ? state.currentFrame : frame));
    if (markerAt(list, frame)) return null; // one per frame, like AE
    if (window.pushUndo) pushUndo();
    var m = { frame: frame, name: name || '', color: DEFAULT_COLOR };
    list.push(m); sortMarkers(list);
    refresh();
    return m;
  }
  // Native: ONE object.layer.marker.add (native-layer-marker-ui.js): through the layer-row writes of the pinned project at the scene root,
  // through the component route with the held context id inside an entered component, where li indexes the component's own rows as the
  // baseline's swapped state.layers did. The owner clamps the frame, keeps one marker per frame and colours it; the row repaints from
  // the range read once the edit reconciles. No bound row = unavailable.
  function nativeAddLayerMarker(li, frame, name) {
    var ui = window.NemoNativeLayerMarkerUi;
    if (!ui) { unavailable(); return; }
    ui.add(window, li, frame, name || '').then(function (r) { if (!r || r.ok === false) unavailable(); }).catch(unavailable);
  }
  // A drawn native layer marker renamed, dragged or removed: ONE object.layer.marker.edit (native-layer-marker-ui.js), pinned to the
  // revision of the range read the marker was drawn from. A dropped marker stays at its new frame (`_moved`) while that read is still
  // the one shown; a refusal (a stale read among them) is the notice and a repaint from the current read.
  var _moved = null;
  function nativeEditLayerMarker(m, change) {
    var ui = window.NemoNativeLayerMarkerUi;
    var failed = function () { if (_moved && _moved.target === m.target) _moved = null; unavailable(); render(); };
    if (!ui) { failed(); return; }
    if (Number.isSafeInteger(change.newFrame)) _moved = { target: m.target, to: change.newFrame };
    ui.edit(window, m.target, change).then(function (r) { if (!r || r.ok === false) failed(); }).catch(failed);
  }
  function addLayerMarker(li, frame, name) {
    if (native()) { nativeAddLayerMarker(li, frame, name); return null; }
    var ld = state.layers[li]; if (!ld) return null;
    var list = layerMarkers(ld);
    frame = Math.max(0, Math.min(state.totalFrames - 1, frame == null ? state.currentFrame : frame));
    if (markerAt(list, frame)) return null;
    if (window.pushUndo) pushUndo();
    var m = { frame: frame, name: name || '', color: ld.color || DEFAULT_COLOR };
    list.push(m); sortMarkers(list);
    refresh();
    return m;
  }
  function removeMarker(list, m, origin) {
    if (m.target) { nativeEditLayerMarker(m, { remove: true }); return; }
    if (native()) { var index = ordinal(m, origin); if (index) intent({ kind: 'removeMarker', ordinal: index }, origin); else unavailable(); return; }
    var i = list.indexOf(m);
    if (i < 0) return;
    if (window.pushUndo) pushUndo();
    list.splice(i, 1);
    refresh();
  }
  function renameMarker(list, m, origin) {
    if (native() && !m.target && !ordinal(m, origin)) { unavailable(); return; }
    var v = prompt('Nom du repère', m.name || '');
    if (v === null) return;
    if (m.target) { nativeEditLayerMarker(m, { name: v }); return; }
    if (native()) { intent({ kind: 'updateMarker', ordinal: m.ordinal, name: v }, origin); return; }
    if (window.pushUndo) pushUndo();
    m.name = v;
    refresh();
  }
  // Jump to the next/previous marker from the playhead — the reason markers
  // earn their keep on a long timeline. Comp markers only: layer markers
  // belong to one layer, so "next marker" would be ambiguous across a
  // selection.
  function gotoAdjacent(dir) {
    var list = compMarkers().slice();
    sortMarkers(list);
    var target = null;
    for (var i = 0; i < list.length; i++) {
      if (dir > 0 && list[i].frame > state.currentFrame) { target = list[i]; break; }
      if (dir < 0 && list[i].frame < state.currentFrame) target = list[i]; // keep the last one before
    }
    if (!target) { if (window.showToast) showToast(dir > 0 ? SM.t('toastNoMarkerAfter') : SM.t('toastNoMarkerBefore')); return; }
    if (window.goToFrame) goToFrame(target.frame);
    else { state.currentFrame = target.frame; if (window.loadFrame) loadFrame(target.frame); }
  }

  function refresh() {
    render();
    if (window.renderTimeline) renderTimeline();
  }

  // ---- rendering ------------------------------------------------------
  // One pass, called from renderTimeline (so it survives every rebuild) and
  // after any mutation. Overlays are re-created rather than diffed: there
  // are a handful of markers at most, and a rebuild keeps this immune to the
  // stale-DOM issues a diff would introduce across grid re-renders.
  function render() {
    var barsRow = document.getElementById('bars-row');
    if (!barsRow) return;
    Array.prototype.slice.call(document.querySelectorAll('.tl-marker')).forEach(function (el) { el.remove(); });

    // Markers sitting past the end of the CURRENT timeline are skipped rather
    // than clamped (2026-08-16): shrinking the project length leaves marker
    // data alone on purpose — same contract as the frames array, which is
    // never truncated either — but a marker at frame 90 on a 30-frame timeline
    // was still being placed at 90*FC, drawing three ruler-widths past the
    // end. Clamping the DATA instead would pile every out-of-range marker onto
    // the last frame and silently merge them; skipping the OVERLAY keeps each
    // marker exactly where the user put it, ready to reappear if the timeline
    // grows back.
    function inRange(m) { return m.frame >= 0 && m.frame < state.totalFrames; }
    compMarkers().filter(inRange).forEach(function (m) { barsRow.appendChild(buildEl(m, compMarkers(), null)); });

    // Layer markers ride their own row in the grid, so they scroll with it
    // and land exactly on the layer they annotate.
    if (native()) {
      var total = frames(); // the entered component's own length inside one
      nativeLayerMarkers(function (m) { return m.frame >= 0 && m.frame < total; });
      return;
    }
    state.layers.forEach(function (ld, li) {
      if (!ld.markers || !ld.markers.length) return;
      var row = document.querySelector('#frame-grid .frow[data-layer="' + li + '"]');
      if (!row) return;
      if (getComputedStyle(row).position === 'static') row.style.position = 'relative';
      ld.markers.filter(inRange).forEach(function (m) { row.appendChild(buildEl(m, ld.markers, li)); });
    });
  }

  // Native layer markers: the pinned range read of each native bar row (native-layer-range-desktop.js `row.nativeRange`,
  // `range.markers` = {frame, name?, color?}) on that same row, as the baseline draws ld.markers, each in its stored colour. The rows of
  // an entered component carry the same read of the component's own layers (native-component-grid.js), as the baseline's swapped
  // state.layers did. The read leaves out the colour layer.marker.add stores (the layer's label, or DEFAULT_COLOR), so an absent colour
  // is the label of the pin the read was taken at; a relabel since or an imported colour is printed, and null (none stored) is DEFAULT_COLOR.
  // Each drawn marker keeps its address (layer, context, frame, occurrence on that frame in read order) for rename, drag and remove.
  function nativeLayerMarkers(inRange) {
    var grid = document.getElementById('frame-grid');
    if (!grid || typeof grid.querySelectorAll !== 'function') return;
    var rows = ['.native-layer-range-row', '.native-component-row'].reduce(function (all, sel) { return all.concat(Array.prototype.slice.call(grid.querySelectorAll(sel))); }, []);
    rows.forEach(function (row) {
      var v = row.nativeRange, range = v && v.range, li = Number(row.dataset && row.dataset.layer);
      if (!range || !Array.isArray(range.markers) || !range.markers.length || !Number.isInteger(li)) return;
      var layer = v.pin && Array.isArray(v.pin.layers) ? v.pin.layers[li] : null;
      if (!layer || layer.layerUid !== row.dataset.layerUid) return;
      var label = typeof layer.color === 'string' && MARKER_HEX.test(layer.color) ? layer.color : DEFAULT_COLOR;
      var seen = {};
      range.markers.forEach(function (m) {
        var occurrence = seen[m.frame] || 0; seen[m.frame] = occurrence + 1;
        if (!inRange(m)) return;
        var color = m.color === undefined ? label : typeof m.color === 'string' && MARKER_HEX.test(m.color) ? m.color : DEFAULT_COLOR;
        var revision = Number.isSafeInteger(v.revision) ? v.revision : v.pin.contentRevision;
        var target = { layerUid: layer.layerUid, contextId: v.contextId || null, frame: m.frame, occurrence: occurrence, revision: revision };
        var moved = _moved && _moved.target, at = m.frame;
        if (moved && moved.layerUid === target.layerUid && moved.contextId === target.contextId && moved.frame === m.frame &&
          moved.occurrence === occurrence && moved.revision === revision) at = _moved.to; // dropped, the fresh read not yet in
        row.appendChild(buildEl({ frame: at, name: m.name || '', color: color, target: target }, null, li));
      });
    });
  }

  function buildEl(m, list, li) {
    var origin = native() ? projection() : null;
    var el = document.createElement('div');
    el.className = 'tl-marker' + (li == null ? ' tl-marker-comp' : ' tl-marker-layer');
    el.style.left = (m.frame * FC) + 'px';
    el.style.setProperty('--marker-color', m.color || DEFAULT_COLOR);
    el.title = (m.name ? m.name + ' — ' : '') + 'frame ' + (m.frame + 1) +
      '\nGlisser pour déplacer · double-clic pour renommer · clic droit pour supprimer';
    if (m.name) {
      var lab = document.createElement('span');
      lab.className = 'tl-marker-label';
      lab.textContent = m.name;
      el.appendChild(lab);
    }
    el.addEventListener('mousedown', function (e) {
      if (e.button !== 0) return;
      e.stopPropagation(); e.preventDefault();
      startDrag(m, list, e, origin);
    });
    el.addEventListener('dblclick', function (e) { e.stopPropagation(); e.preventDefault(); renameMarker(list, m, origin); });
    el.addEventListener('contextmenu', function (e) {
      e.preventDefault(); e.stopPropagation();
      if (!window.showContextMenu) { removeMarker(list, m, origin); return; }
      window.showContextMenu(e.clientX, e.clientY, [
        { label: 'Renommer le repère…', action: function () { renameMarker(list, m, origin); } },
        { label: 'Aller à ce repère', action: function () { if (window.goToFrame) goToFrame(m.frame); } },
        { sep: true },
        { label: 'Supprimer le repère', action: function () { removeMarker(list, m, origin); } },
      ]);
    });
    return el;
  }

  // Drag to retime a marker. One undo step for the whole drag (taken at
  // mousedown), same convention as the layer bars' own drag.
  var _drag = null;
  function startDrag(m, list, e, origin) {
    if (m.target) {
      _drag = { m: m, startX: e.clientX, orig: m.frame, frame: m.frame, layer: true, element: e.currentTarget };
      return;
    }
    if (native()) {
      if (!ordinal(m, origin)) { unavailable(); return; }
      _drag = { m: m, startX: e.clientX, orig: m.frame, frame: m.frame, origin: origin, element: e.currentTarget };
      return;
    }
    if (window.pushUndo) pushUndo();
    _drag = { m: m, list: list, startX: e.clientX, orig: m.frame };
  }
  document.addEventListener('mousemove', function (e) {
    if (!_drag) return;
    var dx = Math.round((e.clientX - _drag.startX) / FC);
    var nf = Math.max(0, Math.min((_drag.layer ? frames() : state.totalFrames) - 1, _drag.orig + dx));
    if (_drag.origin || _drag.layer) {
      _drag.frame = nf;
      if (_drag.element) _drag.element.style.left = (nf * FC) + 'px';
      return;
    }
    if (nf === _drag.m.frame) return;
    _drag.m.frame = nf;
    render();
  });
  document.addEventListener('mouseup', function () {
    if (!_drag) return;
    if (_drag.layer) {
      var moved = _drag; _drag = null;
      if (moved.frame !== moved.orig) nativeEditLayerMarker(moved.m, { newFrame: moved.frame });
      render(); return;
    }
    if (_drag.origin) {
      var drag = _drag; _drag = null;
      if (drag.frame !== drag.orig) intent({ kind: 'updateMarker', ordinal: drag.m.ordinal, frame: drag.frame }, drag.origin);
      render(); return;
    }
    sortMarkers(_drag.list);
    _drag = null;
    render();
  });

  // ---- entry points ---------------------------------------------------
  // The ruler's own context menu is where "add a marker here" belongs — it
  // is the strip the marker will appear on, and the click already carries
  // the frame.
  function frameFromEvent(e) {
    var wrap = document.getElementById('fg-wrap');
    var grid = document.getElementById('frame-grid');
    if (!wrap || !grid) return state.currentFrame;
    var x = e.clientX - grid.getBoundingClientRect().left;
    return Math.max(0, Math.min(state.totalFrames - 1, Math.floor(x / FC)));
  }
  function initRulerMenu() {
    var bars = document.getElementById('bars-row');
    var hdr = document.getElementById('frame-hdr');
    [bars, hdr].forEach(function (el) {
      if (!el) return;
      el.addEventListener('contextmenu', function (e) {
        if (e.target.closest('.tl-marker, .wa-handle, .onion-marker')) return; // their own menus
        if (!window.showContextMenu) return;
        e.preventDefault(); e.stopPropagation();
        var f = frameFromEvent(e), origin = native() ? projection() : null;
        window.showContextMenu(e.clientX, e.clientY, [
          { label: 'Ajouter un repère ici (frame ' + (f + 1) + ')', action: function () { addCompMarker(f, '', origin); } },
          { label: 'Ajouter un repère nommé…', action: function () {
            var v = prompt('Nom du repère', '');
            if (v !== null) addCompMarker(f, v, origin);
          } },
          { sep: true },
          { label: 'Repère suivant  (Maj+→)', action: function () { gotoAdjacent(1); } },
          { label: 'Repère précédent  (Maj+←)', action: function () { gotoAdjacent(-1); } },
          { sep: true },
          { label: 'Grille BPM…', action: function () { if (window.SMBpm) { if (origin && origin.context) SMBpm.openSettings(); else SMBpm.openSettings(origin); } } },
          { label: 'Réduire la composition à la zone de travail', action: function () { if (window.SM && SM.trimToWorkArea) SM.trimToWorkArea(); } },
          { sep: true },
          { label: 'Supprimer tous les repères', disabled: !compMarkers().length, action: function () {
            if (native()) { intent({ kind: 'clearMarkers' }, origin); return; }
            if (window.pushUndo) pushUndo();
            state.markers = [];
            refresh();
          } },
        ]);
      }, true);
    });
  }

  function initKeys() {
    document.addEventListener('keydown', function (e) {
      if (e.target && /input|textarea|select/i.test(e.target.tagName)) return;
      if (e.metaKey || e.ctrlKey) return;
      // `*` — AE's own "add marker at the playhead" key.
      if (e.key === '*') {
        e.preventDefault();
        var m = addCompMarker(state.currentFrame, '');
        if (!m && window.showToast) showToast(SM.t('toastMarkerAlreadyExistsOnFrame'));
        return;
      }
      if (e.shiftKey && (e.key === 'ArrowRight' || e.key === 'ArrowLeft')) {
        // Only when there ARE comp markers — Shift+Arrow is a common
        // shortcut elsewhere, and silently stealing it when the feature is
        // unused would be worse than not having it.
        if (!compMarkers().length) return;
        e.preventDefault();
        gotoAdjacent(e.key === 'ArrowRight' ? 1 : -1);
      }
    });
  }

  function init() { initRulerMenu(); initKeys(); render(); }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', init); else init();

  window.SMMarkers = {
    render: render,
    addCompMarker: addCompMarker,
    addLayerMarker: addLayerMarker,
    gotoAdjacent: gotoAdjacent,
    compMarkers: compMarkers,
    layerMarkers: layerMarkers,
  };
})();
