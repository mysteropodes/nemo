/* The UI side of one native playback frame. The baseline's play loop repaints the playhead and nothing else
 * (origin/main timeline.js startPlay -> _advanceToFrame -> updatePlayhead); a full updateUI for every played frame re-checks
 * the rows, the inspector and the property panels, which is time the next frame does not have (CLAUDE.md 5bis b).
 *
 * The first frame of a run still gets the full paint, so whatever hides or freezes while playing sees `state.playing`.
 * Every later frame moves the playhead line and flag, the frame readouts, the header caption, the current-cell mark and the camera
 * button and panel.
 * stopPlay ends with the full paint, as at baseline. Document-free: it writes no state, it only follows the committed frame. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativePlaybackTick = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var runs = new WeakMap();
  // The next turns of a playing window, in the order asked. The work a presentation queues and the request for the next late frame both go
  // through here, so the first always runs before the second. A message is neither clamped to 4 ms when nested nor slowed like a timer.
  var channels = new WeakMap();
  function turn(root, fn) {
    if (typeof root.MessageChannel !== 'function') { setTimeout(fn, 0); return; }
    var line = channels.get(root);
    if (!line) {
      var channel = new root.MessageChannel();
      line = { port: channel.port2, waiting: [] };
      channel.port1.onmessage = function () { line.waiting.shift()(); };
      channels.set(root, line);
    }
    line.waiting.push(fn);
    line.port.postMessage(null);
  }
  function byId(root, id) { return root.document.getElementById(id); }
  function begin(root) { runs.set(root, { painted: false }); }

  // The scene grid keeps each row's cells and the marked frame on the row itself (native-component-grid.js paintScene);
  // the mark moves through the same two fields, so the next full paint continues from it.
  function moveCells(grid, frame) {
    Array.prototype.forEach.call(grid.querySelectorAll('.native-layer-range-row'), function (row) {
      var cells = row.nativeCells;
      if (!cells || row.nativeCellFrame === frame) return;
      if (cells[row.nativeCellFrame]) cells[row.nativeCellFrame].classList.remove('cur');
      if (cells[frame]) cells[frame].classList.add('cur');
      row.nativeCellFrame = frame;
    });
  }
  function moveCaption(header, frame, total) {
    var label = header.querySelector('.native-frame-selection-caption') || header.children[0];
    if (label && !label.children.length) label.textContent = 'Frame ' + (frame + 1) + ' / ' + total;
  }
  function moveHead(root, frame) {
    var field = byId(root, 'tl-cf'), readout = byId(root, 'info-frame');
    var head = byId(root, 'playhead'), flag = byId(root, 'playhead-flag');
    if (field && root.document.activeElement !== field) field.value = frame + 1;
    if (readout) readout.textContent = frame + 1;
    if (head && typeof root.playheadLeftPx === 'function') head.style.left = root.playheadLeftPx(frame) + 'px';
    if (flag) flag.textContent = frame + 1;
  }
  // Overlays drawn over the canvas re-check their own context when the frame changes; both are one-shot and idle when nothing is drawn.
  function notifyOverlays(root) {
    [root.NemoNativeSelectOverlay, root.NemoNativeViewAids].forEach(function (overlay) {
      if (overlay && typeof overlay.notify === 'function') overlay.notify(root);
    });
  }

  // True when this frame needed only the playhead; false when the caller owes the full paint.
  function paint(root) {
    var state = root.state, run = runs.get(root);
    if (!state || state.playing !== true || !run) return false;
    if (!run.painted) { run.painted = true; return false; }
    var header = byId(root, 'frame-hdr'), grid = byId(root, 'frame-grid');
    if (!header || !grid) return false;
    // The baseline's updatePlayhead starts with the camera: its button and its "key at this frame" panel follow every frame.
    if (root.SMCamera && typeof root.SMCamera.renderNativeViewLock === 'function') root.SMCamera.renderNativeViewLock();
    // An entered component owns its own grid and caption; its frame-only paint already moves just the playhead.
    var entered = root.NemoNativeComponentContext;
    if (!(entered && entered.paint(root, true))) {
      moveCells(grid, state.currentFrame);
      moveCaption(header, state.currentFrame, state.totalFrames);
      moveHead(root, state.currentFrame);
    }
    notifyOverlays(root);
    return true;
  }
  return Object.freeze({ begin: begin, paint: paint, turn: turn });
}));
