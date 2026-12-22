/* The picture of a drag before its release: the engine draws the presented frame as the unsent command would leave it,
 * so the drawing, its linked children, components and masks move with the pointer. Nothing here is an edit: the release
 * still sends its one command, and the held picture stays on screen until that revision (or, after a cancel or a refusal,
 * the committed picture) is presented. One request in flight, the newest value wins, at most one per screen refresh. */
(function (root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NemoNativeHeldEdit = api;
}(typeof globalThis === 'object' ? globalThis : this, function () {
  'use strict';
  const IDLE = Object.freeze({ show() {}, settle: (work) => Promise.resolve(work), cancel: () => Promise.resolve() });

  // One gesture over the picture the session presents now. A host without the route gets a gesture that shows nothing.
  function begin(win, session) {
    const port = session && session.heldPreview, of = port ? port.shown() : null;
    if (!of) return IDLE;
    const raf = (fn) => (typeof win.requestAnimationFrame === 'function' ? win.requestAnimationFrame(fn) : (win.setTimeout || setTimeout)(fn, 16));
    // `under`: the presentation a held picture covers now, null while the canvas shows what is committed.
    let wanted = null, last = '', scheduled = false, flight = null, under = null, over = false;

    function pump() {
      if (over || scheduled || flight || !wanted) return;
      scheduled = true;
      raf(() => {
        scheduled = false;
        if (over || flight || !wanted) return;
        const edit = wanted.edit;
        wanted = null;
        // A value the engine refuses leaves the last picture on screen; the release reports the refusal of its own command.
        flight = Promise.resolve().then(() => (edit ? hold(edit) : uncover())).catch(() => null).then(() => { flight = null; pump(); });
      });
    }
    function hold(edit) {
      under = port.shown() || under;
      return port.show(edit, of);
    }
    // Back to what is committed, unless a newer picture was presented since.
    function uncover() {
      const covered = under;
      under = null;
      return covered ? port.restore(covered) : null;
    }
    // The frame in flight lands first, so it cannot cover the picture that ends the gesture.
    async function finish() {
      if (flight) await flight;
      await uncover();
    }
    return Object.freeze({
      // `payload` is the command the release would send now; null when it would send nothing (the pointer is back at its start).
      show(operation, payload) {
        const text = JSON.stringify([operation, payload]);
        if (over || text === last || (!payload && !last)) return;
        last = text; wanted = { edit: payload ? { operation, payload } : null };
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
  return Object.freeze({ begin, IDLE });
}));
