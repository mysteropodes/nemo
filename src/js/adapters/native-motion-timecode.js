/* Cyrill's Motion timeline mockup: the big current-time readout at the right of the layer panel's button row (After Effects' time
 * display). It shows the playhead as timecode H:MM:SS:FF (frame index 0 = 0:00:00:00) or, after a Cmd/Ctrl-click, as the frame
 * number of the frame field; the choice is kept in localStorage. A click turns it into a field: a frame number (as in the frame
 * field) or a timecode (1:12, 0:00:01:12) moves the playhead. It owns no state of the document: it reads the playhead from
 * state.currentFrame and the rate from the FPS field, and moves the playhead only through the frame field's own change handler
 * (#tl-cf), the path that typing a frame there already takes. Repainted when the playhead flag's number changes. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else {
    root.NemoNativeMotionTimecode = api;
    var doc = root.document;
    if (doc && doc.readyState === 'loading') doc.addEventListener('DOMContentLoaded', function () { api.mount(root); });
    else if (doc) api.mount(root);
  }
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var KEY = 'nemo-timecode-mode';
  function pad(n) { return (n < 10 ? '0' : '') + n; }
  // The rate as a whole number of frames per second (the FF field counts frames inside a second).
  function rate(fps) { var r = Math.round(Number(fps)); return Number.isFinite(r) && r > 0 ? r : 24; }
  function format(frame, fps) {
    var r = rate(fps), f = Math.max(0, Math.floor(frame)), s = Math.floor(f / r), ff = f % r;
    return Math.floor(s / 3600) + ':' + pad(Math.floor(s / 60) % 60) + ':' + pad(s % 60) + ':' + pad(ff);
  }
  // Typed text -> frame index, or null. Digits alone are a frame number as the frame field shows it (1 = the first frame);
  // a timecode is read from the right: frames, seconds, minutes, hours (":", ";" or "." between them).
  function parse(text, fps) {
    var v = String(text).trim(); if (!v) return null;
    if (/^\d+$/.test(v)) return Number(v) - 1;
    if (!/^\d+([:;.]\d+){1,3}$/.test(v)) return null;
    var p = v.split(/[:;.]/).map(Number), ff = p.pop(), ss = p.pop() || 0, mm = p.pop() || 0, hh = p.pop() || 0, r = rate(fps);
    return ((hh * 60 + mm) * 60 + ss) * r + ff;
  }
  function mount(root) {
    var doc = root.document, row = doc && doc.getElementById && doc.getElementById('layer-ctrls');
    if (!row || doc.getElementById('motion-timecode')) return null;
    var store = function () { try { return root.localStorage || null; } catch (_) { return null; } };
    var mode = function () { var s = store(); try { return s && s.getItem(KEY) === 'frames' ? 'frames' : 'timecode'; } catch (_) { return 'timecode'; } };
    var fps = function () { var f = doc.getElementById('tl-fps'); return f ? f.value : 24; };
    var tr = function (k) { try { var v = root.SM && typeof root.SM.t === 'function' ? root.SM.t(k) : null; return typeof v === 'string' && v && v !== k ? v : k; } catch (_) { return k; } };
    var box = doc.createElement('div'), big = doc.createElement('b'), small = doc.createElement('small');
    box.id = 'motion-timecode'; box.setAttribute('role', 'button'); box.tabIndex = 0;
    box.appendChild(big); box.appendChild(small); row.appendChild(box);
    var editing = null;
    var queued = false;
    // Coalesced to one repaint per display frame, and none outside Motion where the readout is hidden (CLAUDE.md section 5bis).
    function later() { if (queued) return; queued = true; var run = function () { queued = false; paint(); }; if (typeof root.requestAnimationFrame === 'function') root.requestAnimationFrame(run); else run(); }
    function paint() {
      if (editing || !root.state || root.state.appMode !== 'motion') return;
      var frame = root.state && Number.isFinite(root.state.currentFrame) ? root.state.currentFrame : 0, tc = format(frame, fps());
      var frames = mode() === 'frames';
      big.textContent = frames ? String(frame + 1) : tc;
      var shownRate = Number(fps()); small.textContent = (frames ? tc + ' · ' : '') + (Number.isFinite(shownRate) && shownRate > 0 ? String(Math.round(shownRate * 1000) / 1000) : '24') + ' fps'; // the real rate (23.976), FF counts whole frames
      box.title = tr('Click: go to a frame or timecode. Cmd/Ctrl+click: show frames or timecode');
    }
    function go(frame) {
      var field = doc.getElementById('tl-cf'), total = Number(field && field.max) || Infinity;
      if (!field || frame === null || !Number.isFinite(frame)) return false;
      field.value = String(Math.max(1, Math.min(total, Math.round(frame) + 1)));
      field.dispatchEvent(new root.Event('change', { bubbles: true }));
      return true;
    }
    function edit() {
      if (editing) return;
      var input = doc.createElement('input'); input.className = 'motion-timecode-input'; input.spellcheck = false;
      input.value = big.textContent; editing = input; big.textContent = ''; big.appendChild(input);
      var done = false, finish = function (ok) {
        if (done) return; done = true; var value = input.value; editing = null; if (input.parentNode) input.parentNode.removeChild(input);
        if (ok) go(parse(value, fps()));
        paint();
      };
      input.addEventListener('keydown', function (e) { e.stopPropagation(); if (e.key === 'Enter') finish(true); else if (e.key === 'Escape') finish(false); });
      input.addEventListener('blur', function () { finish(true); });
      input.addEventListener('click', function (e) { e.stopPropagation(); });
      input.focus(); input.select();
    }
    box.addEventListener('click', function (e) {
      if (e.metaKey || e.ctrlKey) { var s = store(); try { if (s) s.setItem(KEY, mode() === 'frames' ? 'timecode' : 'frames'); } catch (_) {} paint(); return; }
      edit();
    });
    box.addEventListener('keydown', function (e) { if (e.target === box && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); edit(); } });
    box.addEventListener('mousedown', function (e) { e.stopPropagation(); });
    // The playhead flag's number is rewritten whenever the shown frame changes (native-object-ui.js, timeline.js).
    var flag = doc.getElementById('playhead-flag'), rateField = doc.getElementById('tl-fps');
    if (flag && typeof root.MutationObserver === 'function') new root.MutationObserver(later).observe(flag, { childList: true, characterData: true, subtree: true });
    if (rateField) rateField.addEventListener('change', later);
    paint();
    return Object.freeze({ paint: paint, element: box });
  }
  return Object.freeze({ format: format, parse: parse, mount: mount });
}));
