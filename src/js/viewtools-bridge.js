// ---- C7 CUTOVER: Hand/Zoom/Eyedropper tools on the Rust engine ----
// Same capture-phase interception architecture as every other bridge.
// These three are lightweight on purpose — Hand/Zoom only ever touch the
// viewport (view.center/view.zoom), never Paper's own scene graph, and
// Eyedropper only READS colors off whatever's hit-tested and writes them
// into state + a handful of color-picker DOM elements. None of them needed
// their own suspend()/renderWithOverlayItem live-preview machinery the way
// Draw/Shapes do, since there's no in-progress geometry to keep off
// Paper's scene graph during a drag — panning IS the "drag", and it only
// ever mutates the viewport, which engine-bridge.js's own tick() already
// diffs and re-renders on its own.
//
// Loaded BEFORE draw-bridge.js/etc. in index.html (matches tools.js's own
// onMouseDown, which checks `state.tool==='hand'||state.spaceDown` as its
// very FIRST, unconditional check, ahead of every other tool branch) so
// that holding Space to pan mid-drag with another tool active is checked
// first here too, rather than being swallowed by a later bridge's own
// stopImmediatePropagation for whatever tool happens to be active.
(function () {
  var panning = false, nativeNavigation = null, nativeStart = null, nativeMoved = false;
  // Zoom-tool drag state: a click alone still zooms one fixed step (old
  // behavior), but a click-DRAG now ramps the zoom continuously while
  // holding the point under the INITIAL click fixed on screen — the same
  // "drag right to zoom in, drag left to zoom out, anchored where you
  // grabbed" convention as Photoshop/Illustrator's zoom tool. `anchorWorld`
  // is computed once at pointerdown and never re-read from the current
  // (moving) cursor position, which is what makes the anchor point hold
  // still throughout the whole drag instead of chasing the cursor.
  var zooming = false, zoomStartX = 0, zoomStartZoom = 1, zoomAnchorWorld = null, zoomMoved = false;
  // Rotate-tool/Alt-drag state: angle-based, not horizontal-distance-based
  // like zoom — dragging in a circular motion around the stage center is
  // the natural gesture for rotation (Animate's Rotate Stage tool, Photoshop's
  // Rotate View tool), so what's tracked is the ANGLE from the pivot to the
  // cursor at drag-start vs. the current angle; the difference is added to
  // whatever state.canvasRotation already was, so a rotate gesture never
  // "snaps" the stage to a new absolute angle at drag-start.
  var rotating = false, rotateStartAngle = 0, rotateStartRotation = 0;
  // Eyedropper hover cursor (feedback #80, "la souris doit prendre l'apparence
  // de la pipette et la croix... quand elle hover un élément que l'on peut
  // pipetter") — plain 'crosshair' otherwise, this dropper+cross glyph only
  // while actually over something pick() would hit. Same black-outline-then-
  // white-fill SVG convention as ROTATE_CURSOR (select-bridge.js) for
  // legibility on any canvas background.
  var EYEDROP_CURSOR = "url(\"data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='22' height='22' viewBox='0 0 22 22'><path d='M14.5 2.5 19.5 7.5 8 19 3 19 3 14Z' fill='none' stroke='black' stroke-width='2.6' stroke-linejoin='round'/><path d='M14.5 2.5 19.5 7.5 8 19 3 19 3 14Z' fill='white' stroke='none'/><line x1='11.5' y1='5.5' x2='16.5' y2='10.5' stroke='black' stroke-width='2.2'/></svg>\") 3 19, crosshair";
  var pickHover = false;

  function engineOn() { return window.SMEngineBridge && window.SMEngineBridge.isEnabled() && !state.playing; }
  function shouldPan() { return engineOn() && (state.tool === 'hand' || state.spaceDown); }
  function shouldZoom() { return engineOn() && state.tool === 'zoom'; }
  function shouldPick() { return engineOn() && state.tool === 'eyedropper'; }
  // The zoom tool already owns Alt for its own "click = zoom out" modifier
  // (see onDown below) — the global Alt-drag-to-rotate shortcut deliberately
  // excludes it so the two don't fight over the same key while zoom is
  // selected. The brushes (draw/fillbrush) own Alt+drag too: it's their
  // resize-with-visual-circle gesture (draw-bridge.js, feedback #24), the
  // standard brush shortcut in every drawing app. Every other tool gets
  // Alt+drag as a temporary rotate, exactly like Space is a temporary Hand
  // regardless of the active tool.
  // 'fill' added: Alt+drag on the paint-bucket tool draws a temporary
  // closing stroke (fill-bridge.js) — without this exclusion, this
  // capture-phase handler (registered before fill-bridge.js's own) stole
  // every Alt+drag as a canvas rotate before the fill tool ever saw it.
  // 'eraser' added (2026-07, live feedback: "alt+glisser fait tourner le
  // canvas pas la taille de la gomme") — eraser-bridge.js got the exact
  // same Alt+drag resize gesture as draw/fillbrush right after this list
  // was last touched, but was never added here, so this handler (also
  // capture-phase, also registered first) kept stealing the gesture
  // before eraser-bridge.js ever saw it. Same fix as 'fill' above, same
  // root cause.
  // 'select' added (2026-07, "alt+glisser le point d'ancrage fait tourner
  // le canvas") — select-bridge.js's Alt+drag now has its own meaning
  // (relocate the rotate/scale anchor and keep it following the pointer),
  // same recurring root cause as 'fill'/'eraser' above: this handler is
  // capture-phase AND registered before select-bridge.js in index.html, so
  // it stole the gesture regardless of what select-bridge.js's own onDown
  // did with the SAME pointerdown/pointermove events.
  function shouldRotate() { return engineOn() && !nativeOwned() && (state.tool === 'rotate' || (state.altDown && ['zoom', 'draw', 'fillbrush', 'fill', 'eraser', 'select'].indexOf(state.tool) < 0 && !state.spaceDown)); }

  // Native object projects (#2371): the Rotate tool (and the Alt-drag shortcut
  // where Alt has no other native meaning) drives the native session's view
  // rotation, the baseline state.canvasRotation gesture above: the angle swept
  // around the artboard centre on screen is added to the rotation the gesture
  // started from, Shift snaps to 15 degrees. It is a view-only navigation token
  // (native-object-open-exposure.js): no document revision, no undo entry, no
  // legacy view write, never in an export.
  // Baseline shouldRotate() (above) rotates on Alt-drag for every tool except
  // zoom/draw/fillbrush/fill/eraser/select (their own Alt gestures) and hand/Space
  // (pan wins). Native follows it for the tools whose native adapters have no Alt
  // gesture at pointer-down. Left out on purpose: subselect, pen and rig, whose
  // native adapters give Alt-at-press a meaning the baseline can never reach (the
  // baseline rotates first), and fsselect, a legacy Paper tool.
  var NATIVE_ALT_ROTATE_TOOLS = ['eyedropper', 'line', 'rect', 'ellipse', 'star', 'speechbubble', 'text', 'comment'];
  var nativeRotate = null;
  function nativeSession() {
    var project = window.NemoNativeObjectProject;
    return project && typeof project.desktop === 'function' && project.desktop(window);
  }
  function nativeRotateBegin(e) {
    var session = nativeSession();
    if (!session || typeof session.isActive !== 'function' || !session.isActive() || typeof session.beginViewportNavigation !== 'function') return null;
    try { return session.beginViewportNavigation('rotate', { x: e.clientX, y: e.clientY }) || null; }
    catch (error) { if (typeof showToast === 'function') showToast(error.message); return null; }
  }
  function nativeRotateDrag(e) {
    var session = nativeSession(), token = nativeRotate && nativeRotate.token;
    if (!token || !session || typeof session.updateViewportNavigation !== 'function') return;
    Promise.resolve().then(function () { return session.updateViewportNavigation(token, { x: e.clientX, y: e.clientY }, e.shiftKey === true); })
      .catch(function (error) { if (typeof showToast === 'function') showToast(error.message); });
  }
  function nativeOwned() {
    var session = nativeSession();
    return !!(session && typeof session.blocksLegacy === 'function' && session.blocksLegacy());
  }
  function nativeWantsRotate() {
    if (state.spaceDown) return false;
    return state.tool === 'rotate' || (!!state.altDown && NATIVE_ALT_ROTATE_TOOLS.indexOf(state.tool) >= 0);
  }

  function canvasLocal(clientX, clientY) {
    var r = document.getElementById('drawing-canvas').getBoundingClientRect();
    return new Point(clientX - r.left, clientY - r.top);
  }
  // Stage pivot in CLIENT (screen) coordinates — the artboard center,
  // projected through Paper's current view then offset by the canvas's own
  // position on the page. This is what the rotate gesture visually spins
  // around; recomputed fresh each read since pan/zoom can change between
  // drag-start and drag-move.
  function pivotClient() {
    var local = view.projectToView(new Point(state.canvasW / 2, state.canvasH / 2));
    var r = document.getElementById('drawing-canvas').getBoundingClientRect();
    return { x: r.left + local.x, y: r.top + local.y };
  }
  function angleFromPivot(clientX, clientY) {
    var p = pivotClient();
    return Math.atan2(clientY - p.y, clientX - p.x);
  }
  // Sets zoom to `newZoom` then shifts view.center so `anchorWorld` (a world-
  // space point, captured once at drag-start) still projects to the same
  // canvas-local pixel it was at originally — same before/after-viewToProject
  // trick the wheel handler (tools.js) already uses, factored out here so
  // both the wheel and this drag-to-zoom share identical zoom-to-point math.
  function recenterOn(anchorWorld, localPt, newZoom) {
    view.zoom = Math.max(0.05, Math.min(20, newZoom));
    var nowWorld = view.viewToProject(localPt);
    view.center = view.center.add(anchorWorld.subtract(nowWorld));
  }

  // Mirrors tools.js's own eyedropper DOM updates for the stroke/fill color
  // pickers (swatch value, well background, on/off checkbox for fill).
  function setColorUI(kind, css) {
    if (kind === 'stroke') {
      state.strokeColor = css;
      // .dataset.hex8 alongside .value: the native <input type=color> would
      // otherwise silently truncate an alpha-bearing hex to 6 digits, and
      // every other reader of this input prefers dataset.hex8 for exactly
      // that reason (see color-picker.js's own comment on this).
      ['color-stroke', 'pm-stroke-c'].forEach(function (id) { setHex8Input(document.getElementById(id), css); });
      ['stroke-well', 'pm-stroke'].forEach(function (id) { var el = document.getElementById(id); if (el) el.style.background = css; });
    } else {
      state.fillColor = css; state.fillEnabled = true;
      ['color-fill', 'pm-fill-c'].forEach(function (id) { setHex8Input(document.getElementById(id), css); });
      var pmFill = document.getElementById('pm-fill'); if (pmFill) pmFill.style.background = css;
      var fillWell = document.getElementById('fill-well'); if (fillWell) { fillWell.style.background = css; fillWell.classList.remove('none'); }
      var onCb = document.getElementById('p-fill-on'); if (onCb) onCb.checked = true;
    }
  }

  // Shared by pick() (click, commits the values) and the hover check in
  // onMove (read-only, just needs to know whether there's anything HERE).
  function hitPickable(clientX, clientY) {
    var w = window.SMEngineBridge.screenToWorld(clientX, clientY);
    var pt = new Point(w[0], w[1]);
    var layer = userLayers[state.activeLayerIdx];
    var hit = layer.hitTest(pt, { stroke: true, fill: true, tolerance: 8 / view.zoom });
    return (hit && hit.item instanceof Path) ? hit.item : null;
  }

  var NATIVE_PICK_PORTS = {
    setColor: setColorUI,
    setBrushSize: function (w) { state.brushSize = w; var sw = document.getElementById('p-sw'); if (sw) sw.value = Math.round(w); },
    selectPreset: function (key) { if (window.BrushPresetPicker) window.BrushPresetPicker.selectPreset(key); },
    toast: function (text) { if (typeof showToast === 'function') showToast(text); }
  };
  function nativePick(e) {
    var A = window.NemoNativeEyedropper;
    if (A) A.pickAt(window, NATIVE_PICK_PORTS, e.clientX, e.clientY);
    else NATIVE_PICK_PORTS.toast('Nothing to pick here');
  }

  function pick(e) {
    var hitEp = hitPickable(e.clientX, e.clientY);
    if (!hitEp) return;
    var layer = userLayers[state.activeLayerIdx];
    // A textured stroke's visible ink is its DABS (applyBrushTexture,
    // tools.js) — the real anchor is invisible (opacity 0, or strokeColor
    // nulled) and carries data.brushTexturePreset alone; a dab has no such
    // stamp. Without resolving through the anchor first, clicking the
    // (overwhelmingly likely) visible dab found nothing to restore the
    // preset from — see the brushTexturePreset pick below. resolveBrushAnchor
    // is the shared global (tools.js) also used by select-bridge.js, not a
    // local copy — keeps the sibling-lookup logic in one place.
    var ep = resolveBrushAnchor(hitEp, layer) || hitEp;
    var isVB = !!(ep.data && ep.data.isVectorBrush);
    if (isVB && ep.fillColor) {
      setColorUI('stroke', ep.fillColor.toCSS(true));
    } else {
      if (ep.strokeColor) setColorUI('stroke', ep.strokeColor.toCSS(true));
      if (ep.fillColor) setColorUI('fill', ep.fillColor.toCSS(true));
    }
    // A vector-brush ribbon (isVectorBrush) is a filled outline shape, not
    // a real Paper stroke — its visible "width" lives in data.widthProfile
    // (per-segment, from buildWidthProfile at draw time), not
    // ep.strokeWidth (0/unset for these). Falling through to the plain
    // strokeWidth branch below picked up nothing for a VB stroke, so
    // drawing right after only matched by accident.
    if (isVB && ep.data.widthProfile && ep.data.widthProfile.length) {
      var avgW = ep.data.widthProfile.reduce(function (sum, p) { return sum + p.width; }, 0) / ep.data.widthProfile.length;
      state.brushSize = avgW;
      var swVB = document.getElementById('p-sw'); if (swVB) swVB.value = Math.round(avgW);
    } else if (ep.strokeWidth) {
      state.brushSize = ep.strokeWidth;
      var sw = document.getElementById('p-sw'); if (sw) sw.value = Math.round(ep.strokeWidth);
    }
    // Brush preset (feedback #80/#90, "récupérer... la brush preset quand y
    // en a une") — a texture-camouflaged anchor's OWN strokeColor/strokeWidth
    // are nulled/repurposed (see applyBrushTexture, tools.js), which is
    // exactly why the color/width picks above already special-case
    // isVectorBrush — same reasoning applies to the preset: pick up
    // data.brushTexturePreset when the hit item carries one, and reset to
    // 'none' when it doesn't, so the eyedropper copies the WHOLE style
    // rather than leaving a stale preset from a previous pick silently
    // applied to the next stroke. selectPreset (not setBrushPreset+
    // paintButton separately) is the canonical combined call — it already
    // does both internally, see brush-preset-picker.js.
    if (window.BrushPresetPicker) window.BrushPresetPicker.selectPreset((ep.data && ep.data.brushTexturePreset) || 'none');
    showToast('Color picked');
  }

  function onDown(e) {
    if(!state.playing&&(state.tool==='hand'||state.spaceDown||state.tool==='zoom')&&typeof nativeViewportNavigation==='function'){
      var native=nativeViewportNavigation(state.tool==='zoom'&&!state.spaceDown?'begin-zoom':'begin-pan',e);
      if(native){e.stopImmediatePropagation();e.preventDefault();nativeNavigation=native;nativeStart={x:e.clientX,y:e.clientY};nativeMoved=false;state.isPanning=state.tool!=='zoom'||state.spaceDown;return;}
    }
    if (!state.playing && nativeWantsRotate() && nativeOwned()) {
      e.stopImmediatePropagation();
      e.preventDefault();
      nativeRotate = { token: nativeRotateBegin(e) };
      return;
    }
    if (!state.playing && !state.spaceDown && state.tool === 'eyedropper' && nativeOwned()) {
      // #2372: a native object project holds no Paper items; the pick reads the engine's hit-test listing (adapters/native-eyedropper.js), read-only.
      e.stopImmediatePropagation();
      e.preventDefault();
      nativePick(e);
      return;
    }
    if (shouldPan()) {
      e.stopImmediatePropagation();
      e.preventDefault();
      panning = true;
      state.isPanning = true;
      window.SMEngineBridge.suspend();
      return;
    }
    if (shouldRotate()) {
      e.stopImmediatePropagation();
      e.preventDefault();
      rotating = true;
      rotateStartAngle = angleFromPivot(e.clientX, e.clientY);
      rotateStartRotation = state.canvasRotation || 0;
      return;
    }
    if (shouldZoom()) {
      e.stopImmediatePropagation();
      e.preventDefault();
      zooming = true;
      zoomMoved = false;
      zoomStartX = e.clientX;
      zoomStartZoom = view.zoom;
      zoomAnchorWorld = view.viewToProject(canvasLocal(e.clientX, e.clientY));
      return;
    }
    if (shouldPick()) {
      e.stopImmediatePropagation();
      e.preventDefault();
      pick(e);
      window.SMEngineBridge.renderNow();
      return;
    }
  }
  function onMove(e) {
    if(nativeNavigation){e.stopImmediatePropagation();e.preventDefault();
      if(!nativeNavigation.token)return;
      var delta=e.clientX-nativeStart.x;if(Math.abs(delta)>2)nativeMoved=true;
      if(nativeNavigation.token.kind==='pan')nativeViewportNavigation('drag',e,nativeNavigation.token);
      else if(nativeMoved)nativeViewportNavigation('drag',e,nativeNavigation.token,Math.pow(2,delta/120));
      return;
    }
    if (nativeRotate) { e.stopImmediatePropagation(); e.preventDefault(); nativeRotateDrag(e); return; }
    if (rotating) {
      e.stopImmediatePropagation();
      e.preventDefault();
      var angleNow = angleFromPivot(e.clientX, e.clientY);
      var newRotation = rotateStartRotation + (angleNow - rotateStartAngle);
      // Shift held: snap to 15° increments, matching every classic 2D-anim
      // app's canvas-rotate gesture (TVPaint/Animate) — makes it trivial to
      // return to a clean 0°/45°/90° angle instead of eyeballing it.
      if (e.shiftKey) {
        var snapStep = Math.PI / 12;
        newRotation = Math.round(newRotation / snapStep) * snapStep;
      }
      state.canvasRotation = newRotation;
      // viewport-only: rotating the stage changes no scene item (overlay
      // handle sizes depend on zoom, not rotation) — reuse the scene JSON
      // instead of a full rebuild per pointermove (see renderNow's comment)
      window.SMEngineBridge.renderNow(true);
      return;
    }
    if (zooming) {
      e.stopImmediatePropagation();
      e.preventDefault();
      var dx = e.clientX - zoomStartX;
      if (Math.abs(dx) > 2) zoomMoved = true;
      if (!zoomMoved) return;
      // Exponential ramp (not linear) so it feels like a continuous zoom
      // gesture rather than a ruler — every ~120px of drag roughly doubles/
      // halves zoom, independent of the zoom level you started from.
      var newZoom = zoomStartZoom * Math.pow(2, dx / 120);
      recenterOn(zoomAnchorWorld, canvasLocal(e.clientX, e.clientY), newZoom);
      updZoom(); renderArcs();
      window.SMEngineBridge.renderNow();
      return;
    }
    if (!panning) {
      // Eyedropper hover cursor (feedback #80) — passive, no
      // stopImmediatePropagation/preventDefault: this isn't a gesture, just
      // a read-only "is there anything under the cursor right now" check so
      // the cursor can hint whether a click would actually pick something.
      if (shouldPick() && !nativeOwned()) { // native: the listing read is async, so no per-move hover hint
        var hovering = !!hitPickable(e.clientX, e.clientY);
        if (hovering !== pickHover) {
          pickHover = hovering;
          var canvasEl2 = document.getElementById('drawing-canvas');
          if (canvasEl2) canvasEl2.style.cursor = hovering ? EYEDROP_CURSOR : 'crosshair';
        }
      }
      return;
    }
    e.stopImmediatePropagation();
    e.preventDefault();
    var dx2 = e.movementX || 0, dy2 = e.movementY || 0;
    view.center = view.center.subtract(new Point(dx2, dy2).divide(view.zoom));
    // viewport-only: panning changes no scene item — same reuse as rotate
    window.SMEngineBridge.renderNow(true);
  }
  function onUp(e) {
    if(nativeNavigation){e.stopImmediatePropagation();e.preventDefault();
      if(e.type!=='pointercancel'&&nativeNavigation.token&&nativeNavigation.token.kind==='zoom'&&!nativeMoved)nativeViewportNavigation('drag',e,nativeNavigation.token,e.altKey ? 0.8 : 1.25);
      nativeNavigation=null;nativeStart=null;state.isPanning=false;return;
    }
    if (nativeRotate) { e.stopImmediatePropagation(); e.preventDefault(); nativeRotate = null; return; }
    if (rotating) {
      e.stopImmediatePropagation();
      e.preventDefault();
      rotating = false;
      window.SMEngineBridge.renderNow();
      return;
    }
    if (zooming) {
      e.stopImmediatePropagation();
      e.preventDefault();
      // A plain click (never dragged past the threshold) still zooms one
      // fixed step, same gesture as before — but now correctly anchored on
      // the clicked point instead of always re-centering on view.center.
      if (!zoomMoved) {
        var factor = e.altKey ? 0.8 : 1.25;
        recenterOn(zoomAnchorWorld, canvasLocal(e.clientX, e.clientY), view.zoom * factor);
        updZoom(); renderArcs();
        window.SMEngineBridge.renderNow();
      }
      zooming = false;
      return;
    }
    if (!panning) return;
    e.stopImmediatePropagation();
    e.preventDefault();
    panning = false;
    state.isPanning = false;
    window.SMEngineBridge.renderNow();
    window.SMEngineBridge.resume();
  }

  function init() {
    var target = document.getElementById('canvas-area') || document.getElementById('drawing-canvas');
    target.addEventListener('pointerdown', onDown, { capture: true });
    target.addEventListener('pointermove', onMove, { capture: true });
    target.addEventListener('pointerup', onUp, { capture: true });
    target.addEventListener('pointercancel', onUp, { capture: true });
    window.addEventListener('blur',function(){nativeRotate=null;nativeNavigation=null;nativeStart=null;state.isPanning=false;});
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', init);
  else init();
})();
