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
  var LIMIT_MS = 10000, STEP_MS = 4, QUIET_STEPS = 25, runs = new WeakMap();
  function delay(ms) { return new Promise(function (resolve) { setTimeout(resolve, ms); }); }
  function sessionOf(root) {
    try { return root.NemoNativeObjectProject.desktop(root); } catch (_) { return null; }
  }
  function sameDocument(a, b) {
    return !!a && !!b && ['instanceId', 'documentId', 'lifecycleGeneration'].every(function (key) { return a[key] === b[key]; });
  }
  // `scheduler` is the play clock (native-opacity-motion-surface.js createPlaybackScheduler). A click that still waits from before a
  // Stop holds the new clock too, and so does an edit made with playback stopped that is not over yet (`watch`) or whose frame is on its
  // way. With none, the clock runs from the start: a hold would let its time pass and drop the first frames, and a frame that could not
  // be drawn is not coming.
  function begin(root, scheduler) {
    var run = runOf(root);
    run.scheduler = scheduler;
    run.last = { watched: false }; // the stop of this playback, to come
    if (run.waiting) run.release = scheduler.hold();
    else if (run.watched || busy(sessionOf(root))) holdUntilShown(root, scheduler.hold(), run.watched);
  }
  function runOf(root) {
    var run = runs.get(root);
    if (!run) {
      run = { scheduler: null, waiting: 0, line: Promise.resolve(), editing: false, entering: false, release: null, last: null, watched: null };
      runs.set(root, run);
    }
    return run;
  }
  // `work` is an edit that still checks the presented frame after its command: a clock that starts meanwhile waits for it. Returns `work`.
  function watch(root, work) {
    var run = runOf(root), done = function () { if (run.watched === work) run.watched = null; };
    run.watched = work;
    work.then(done, done);
    return work;
  }
  function holdUntilShown(root, release, work) {
    var session = sessionOf(root), origin = session && session.info();
    if (!origin) release();
    else settled(root, session, origin).then(function () { return work; }).catch(function () {}).then(release);
  }
  // The committed frame at the playhead is on screen and the project queue is idle.
  function shows(root, session) {
    var shown = session && session.readPresentedObjectSession();
    return !!shown && shown.presentation.frame === root.state.currentFrame;
  }
  function busy(session) { return !!session && (!session.busy || session.busy()); }
  // Playing, or stopped with the last frame still on its way.
  function active(root) {
    var run = runs.get(root);
    return !!run && !!run.scheduler && (run.waiting > 0 || !!root.state && root.state.playing === true || landing(root, run));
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
  // in a row: a frame that has just landed wakes the panels one turn later, and what they read takes the queue again. A queue that stays
  // idle with no such frame has nothing on its way (the picture failed): there is nothing to wait for.
  async function settled(root, session, origin) {
    var idle = 0, quiet = 0;
    for (var end = Date.now() + LIMIT_MS; Date.now() < end; await delay(STEP_MS)) {
      if (sessionOf(root) !== session || !session.isActive() || !sameDocument(origin, session.info())) return false;
      idle = shows(root, session) ? idle + 1 : 0;
      if (idle === 2) return true;
      quiet = idle || busy(session) ? 0 : quiet + 1;
      if (quiet === QUIET_STEPS) break;
    }
    throw new Error('The played frame did not settle');
  }
  // Null when nothing plays and nothing waits: the caller goes on as usual. Otherwise a promise of what `run(session)` returns, called
  // once in click order, and rejected when it was not called; `run` reads the layer again, because an earlier click may have changed it.
  function edit(root, run) {
    var line = runs.get(root);
    if (!active(root) || line.entering) return null;
    var session = sessionOf(root), origin = session && session.info();
    if (!origin) return null;
    if (line.waiting++ === 0) line.release = line.scheduler.hold();
    var before = line.watched, work = line.line.then(async function () {
      await Promise.resolve(before).catch(function () {}); // one edit at a time, also after one made with playback stopped
      if (!await settled(root, session, origin)) throw Object.assign(new Error('Another document is open'), { code: 'stale_origin' });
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
  // For a check made after such an edit, or inside a watched one: panels may read the new revision while it is being drawn, or a view
  // change draw it again, and the check needs the idle queue.
  function idle(root, value) {
    var session = (active(root) || runOf(root).watched) && sessionOf(root);
    return session ? settled(root, session, session.info()).then(function () { return value; }) : value;
  }
  // A jump of the playhead asked while such an edit is on its way to the engine goes after it: the edit moves the revision under it.
  function move(root, go) {
    var line = runs.get(root);
    return line && line.editing ? line.line.then(go) : go();
  }
  return Object.freeze({ begin: begin, active: active, edit: edit, editRow: editRow, watch: watch, idle: idle, move: move });
}));
