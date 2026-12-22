/* What the user does to the layer list while a native document plays.
 *
 * At baseline Play and an eye / lock / shy / 3D click share one thread: the click changes the layer at once and playback goes on
 * (origin/main timeline.js toggleLayerVis, toggleLayerLock, toggleLayerShy, toggleShyMode; motion.js toggleLayer3D). A native edit
 * needs the presented frame and an idle project queue, and with late frames there is always a frame on its way. So the click takes
 * its turn: the play clock asks for no new frame, the frame on its way lands, the ordinary edit route runs once (one command, one undo
 * step), and the clock goes on at the new revision with the frames that time has passed dropped, as after any slow frame.
 *
 * UI state only: a WeakMap of waiting clicks per window. The edit routes keep every check they have; nothing is written here. */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativePlaybackInput = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  var LIMIT_MS = 10000, STEP_MS = 4, runs = new WeakMap();
  function delay(ms) { return new Promise(function (resolve) { setTimeout(resolve, ms); }); }
  function sessionOf(root) {
    try { return root.NemoNativeObjectProject.desktop(root); } catch (_) { return null; }
  }
  function sameDocument(a, b) {
    return !!a && !!b && ['instanceId', 'documentId', 'lifecycleGeneration'].every(function (key) { return a[key] === b[key]; });
  }
  // `scheduler` is the play clock (native-opacity-motion-surface.js createPlaybackScheduler). A click that still waits from before a
  // Stop holds the new clock too, and so does an edit made with playback stopped whose frame is not drawn yet. With neither, the clock is
  // free again well before the first frame it has to ask for.
  function begin(root, scheduler) {
    var run = runs.get(root) || { waiting: 0, line: Promise.resolve(), editing: false, entering: false, release: null };
    run.scheduler = scheduler;
    run.last = { watched: false }; // the stop of this playback, to come
    runs.set(root, run);
    if (run.waiting) run.release = scheduler.hold();
    else holdUntilShown(root, scheduler.hold());
  }
  function holdUntilShown(root, release) {
    var session = sessionOf(root), origin = session && session.info();
    if (!origin) release();
    else settled(root, session, origin).catch(function () {}).then(release);
  }
  // Playing, or stopped with the last frame still on its way.
  function active(root) {
    var run = runs.get(root);
    return !!run && (run.waiting > 0 || !!root.state && root.state.playing === true || landing(root, run));
  }
  // The stop presents its frame once more and the panels read it, so the document is at rest only when `settled` says so.
  function landing(root, run) {
    var last = run.last, session = last && !last.watched && sessionOf(root);
    if (!last || session === null) return false;
    if (!last.watched) {
      last.watched = true;
      settled(root, session, session.info()).catch(function () {}).then(function () { if (run.last === last) run.last = null; });
    }
    return true;
  }
  // Resolves true once the committed frame is on screen and the project queue is idle, false once the document is another one. Idle twice
  // in a row: a frame that has just landed wakes the panels one turn later, and what they read takes the queue again.
  async function settled(root, session, origin) {
    var idle = 0;
    for (var end = Date.now() + LIMIT_MS; Date.now() < end; await delay(STEP_MS)) {
      if (sessionOf(root) !== session || !session.isActive() || !sameDocument(origin, session.info())) return false;
      var shown = session.readPresentedObjectSession();
      idle = shown && shown.presentation.frame === root.state.currentFrame ? idle + 1 : 0;
      if (idle === 2) return true;
    }
    throw new Error('The played frame did not settle');
  }
  // Null when nothing plays and nothing waits: the caller goes on as usual. Otherwise a promise of what `run(session)` returns, called
  // once in click order; `run` reads the layer again, because an earlier click may have changed it.
  function edit(root, run) {
    var line = runs.get(root);
    if (!active(root) || line.entering) return null;
    var session = sessionOf(root), origin = session && session.info();
    if (!origin) return null;
    if (line.waiting++ === 0) line.release = line.scheduler.hold();
    var work = line.line.then(async function () {
      if (!await settled(root, session, origin)) return false;
      var result;
      line.editing = true;
      try {
        line.entering = true;
        try { result = run(session); } finally { line.entering = false; }
        return await result;
      } finally {
        // The edit's revision notice presents once more: the clock starts again after it.
        await settled(root, session, origin).catch(function () {});
        line.editing = false;
      }
    }).finally(function () {
      if (--line.waiting) return;
      line.release();
      line.release = null;
    });
    line.line = work.catch(function () {});
    return work;
  }
  // The same for an entry that takes a row (the active one by default). A click that waits keeps its layer, not its row: an edit before it
  // may move the rows, or the user the active one. `apply` gets the row the layer is on by then, -1 when it is gone.
  function editRow(root, index, apply) {
    var session = active(root) && sessionOf(root), info = session && session.info();
    var layer = info && info.layers[index == null ? root.state.activeLayerIdx : index];
    return edit(root, function (live) {
      return apply(live.info().layers.findIndex(function (row) { return !!layer && row.layerUid === layer.layerUid; }));
    });
  }
  // For a check made after such an edit: panels may read the new revision while it is being drawn, and the check needs the idle queue.
  function idle(root, value) {
    var session = active(root) && sessionOf(root);
    return session ? settled(root, session, session.info()).then(function () { return value; }) : value;
  }
  // A jump of the playhead asked while such an edit is on its way to the engine goes after it: the edit moves the revision under it.
  function move(root, go) {
    var line = runs.get(root);
    return line && line.editing ? line.line.then(go) : go();
  }
  return Object.freeze({ begin: begin, active: active, edit: edit, editRow: editRow, idle: idle, move: move });
}));
