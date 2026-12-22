/* The picture of a drag before its release: the engine draws the presented frame as the unsent command would leave it,
 * so the drawing, its linked children, components and masks move with the pointer. Nothing here is an edit: the release
 * still sends its one command, and the held picture stays on screen until that revision (or, after a cancel or a refusal,
 * the committed picture) is presented. One request in flight, the newest value wins, at most one per screen refresh, and after each one a
 * pause as long as it took; the last value is always sent. */
(function (root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeHeldEdit = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  const IDLE = Object.freeze({ show() {}, settle: (work) => Promise.resolve(work), cancel: () => Promise.resolve() });
  const MAX_REST = 250;
  const MAX_COMMAND = 65000; // under the 65536 bytes the engine takes for a held command that is not over a selection
  let selections = 0;
  const endings = new WeakMap(); // session -> the gesture that is putting the committed picture back: { of, done }

  // The committed picture that is on its way back after a cancelled gesture, null otherwise. The project queue hides the presentation until
  // it lands, yet the document, the frame and the view are the ones on screen: a new press may be placed on it.
  function returning(session) {
    const end = session && endings.get(session);
    return end && session.heldPreview.stands(end.of) ? session.heldPreview.shown() : null;
  }
  const returned = (session) => { const end = session && endings.get(session); return end ? end.done : Promise.resolve(); };

  // One gesture over the picture the session presents now. A host without the route gets a gesture that shows nothing.
  function begin(win, session) {
    const port = session && session.heldPreview, of = port ? port.shown() : null;
    if (!of) return IDLE;
    const raf = (fn) => (typeof win.requestAnimationFrame === 'function' ? win.requestAnimationFrame(fn) : later(fn, 16));
    const later = (fn, ms) => (win.setTimeout || setTimeout)(fn, ms);
    const clock = () => (win.performance && typeof win.performance.now === 'function' ? win.performance.now() : Date.now());
    // `covered`: a held picture may be on the canvas. `rest`: until when the page keeps the time the last one took for itself.
    let wanted = null, last = '', scheduled = false, flight = null, covered = false, rest = 0, over = false;
    // The steps of a held selection the engine keeps: sent once, then each move sends the matrices alone.
    const key = 'selection-' + (++selections);
    // `refused`: steps no picture has come of yet. When the engine does not have those either, they are not sent a third time (`undrawn`).
    let kept = null, refused = null, undrawn = null;
    let before = returned(session); // the gesture before this one shows its last picture first, or it would land over this one's

    function pump() {
      if (over || scheduled || flight || !wanted) return;
      scheduled = true;
      const wait = rest - clock();
      if (wait > 0) later(() => raf(turn), wait); else raf(turn);
    }
    function turn() {
      scheduled = false;
      if (over || flight || !wanted) return;
      const edit = wanted.edit;
      wanted = null;
      // A value the engine refuses leaves the last picture on screen; the release reports the refusal of its own command.
      flight = Promise.resolve().then(() => (edit ? hold(edit) : uncover())).catch(() => null).then(() => { flight = null; pump(); });
    }
    // Composing takes the thread that also refreshes the page: half of the time at most, whatever the document costs.
    async function hold(edit) {
      if (before) {
        await before;
        before = null;
        if (over) return null;
      }
      if (!port.stands(of)) return uncover();
      const sent = clock();
      covered = true;
      try { await send(edit); } finally { const now = clock(); rest = now + Math.min(now - sent, MAX_REST); }
      // The playhead moved while it was drawn: the picture is of a frame that is no longer shown, and no other move may come.
      return port.stands(of) ? null : uncover();
    }
    async function send(edit) {
      if (!edit.matrices) return port.show(edit, of);
      const request = (whole) => Object.assign({ operation: edit.operation, selection: { key, matrices: edit.matrices } }, whole ? { payload: edit.payload } : {});
      if (undrawn === edit.payload) return null;
      if (kept === edit.payload) {
        try { return drawn(await port.show(request(false), of)); } catch (error) { if (!error || error.code !== 'held_selection_missing') throw error; }
        kept = null; // another preview ended it, or they never came to be kept
        if (refused === edit.payload) { undrawn = edit.payload; return null; }
      }
      // The engine keeps the steps before it draws them: a picture it refuses is no reason to send them again.
      try {
        const shown = drawn(await port.show(request(true), of));
        if (shown) kept = edit.payload;
        return shown;
      } catch (error) {
        kept = refused = edit.payload;
        throw error;
      }
    }
    function drawn(shown) {
      if (shown) refused = null;
      return shown;
    }
    // Back to what is committed. The engine forgets the selection with it.
    function uncover() {
      if (!covered) return null;
      covered = false;
      kept = null;
      return port.restore(of);
    }
    // The frame in flight lands first, so it cannot cover the picture that ends the gesture.
    function finish() {
      const end = { of, done: null };
      end.done = Promise.resolve(flight).then(uncover).catch(() => null).then(() => { if (endings.get(session) === end) endings.delete(session); });
      endings.set(session, end);
      return end.done;
    }
    return Object.freeze({
      // `payload` is the command the release would send now; null when it would send nothing (the pointer is back at its start). Over a
      // selection it is the same object for the whole drag, its steps naming by `matrix: [n]` one of the `matrices` of this move.
      show(operation, payload, matrices) {
        const text = JSON.stringify([operation, payload && matrices ? matrices : payload]);
        if (over || text === last || (!payload && !last) || (!matrices && text.length > MAX_COMMAND)) return;
        last = text; wanted = { edit: payload ? Object.assign({ operation, payload }, matrices ? { matrices } : {}) : null };
        pump();
      },
      // The release: `work` is its command. The held picture stays until the command's own revision is presented.
      settle(work) {
        over = true; wanted = null;
        return Promise.resolve(work).then((value) => finish().then(() => value), (error) => finish().then(() => { throw error; }));
      },
      cancel() {
        if (over) return Promise.resolve();
        over = true; wanted = null;
        return finish();
      },
    });
  }
  return Object.freeze({ begin, returning, returned, IDLE });
}));
