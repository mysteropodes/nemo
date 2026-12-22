'use strict';
// The live picture of a drag (native-held-edit.js) and the session port under it (native-object-open-exposure.js `heldPreview`): coalescing,
// the picture held until the released edit is presented, and the committed picture back after a cancel or a refusal.
const test = require('node:test'), assert = require('node:assert/strict');
const Held = require('../src/js/adapters/native-held-edit.js'), Exposure = require('../src/js/adapters/native-object-open-exposure.js');

const OP = 'command.document.object.property.edit';
const presented = (revision, frame) => Object.freeze({ instanceId: 'i', documentId: 'd', contentRevision: revision, documentSnapshotId: 's' + revision, lifecycleGeneration: 1, contextId: 'scene-root', frame: frame || 0 });
const settle = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };

// The real session port over a native double: `screen` is what the canvas shows, `calls` the preview requests in order.
function rig(options) {
  const o = options || {}, frames = [], calls = [], waiting = [];
  const r = { shown: presented(4), screen: 'committed 4', calls, waiting };
  const port = Exposure.heldPreview({
    shown: () => r.shown,
    frameRequest: (frame) => ({ contentRevision: r.shown.contentRevision, frame, viewport: {} }),
    readView: () => ({ mode: 'canvas', navigation: { zoom: 1, pan: [0, 0] }, displayFilter: 'none' }),
    surface: (request) => Object.assign({}, request, { surface: true }),
    invoke: (request) => new Promise((resolve, reject) => {
      calls.push(request);
      waiting.push(() => { if (o.refuse) reject(new Error('refused')); else { r.screen = 'held ' + request.heldEdit.payload.v; resolve({ status: 'presented' }); } });
    }),
    render: async () => { calls.push('render'); r.shown = presented(r.shown.contentRevision); r.screen = 'committed ' + r.shown.contentRevision; },
  });
  const win = { requestAnimationFrame: (fn) => frames.push(fn) };
  r.drag = Held.begin(win, { heldPreview: port });
  r.move = (v) => r.drag.show(OP, v === null ? null : { v });
  r.refresh = async () => { frames.splice(0).forEach((fn) => fn()); await settle(); };
  r.land = async () => { waiting.splice(0).forEach((fn) => fn()); await settle(); };
  r.frames = frames;
  return r;
}

test('moves coalesce: one request in flight, one per screen refresh, the newest value wins', async () => {
  const r = rig();
  r.move(1); r.move(2); r.move(3);
  assert.equal(r.frames.length, 1, 'three moves ask for one refresh');
  await r.refresh();
  assert.deepEqual(r.calls.map((c) => c.heldEdit), [{ operation: OP, payload: { v: 3 } }]);
  assert.equal(r.calls[0].surface, true, 'the request frames the canvas like every preview');
  r.move(4); r.move(5);
  await r.refresh();
  assert.equal(r.calls.length, 1, 'nothing is sent while a frame is in flight');
  await r.land(); await r.refresh();
  assert.deepEqual(r.calls.map((c) => c.heldEdit.payload.v), [3, 5]);
  await r.land();
  r.move(5); await r.refresh();
  assert.equal(r.calls.length, 2, 'an unchanged value is not drawn again');
  assert.equal(r.screen, 'held 5');
  assert.equal(r.shown.contentRevision, 4, 'the presentation that proves the gesture is untouched');
});
test('the held picture stays through the release until the edit is presented, with no committed repaint in between', async () => {
  const r = rig();
  r.move(1); await r.refresh(); await r.land();
  r.move(2); // not drawn yet when the button goes up: the release's own command shows it
  let done; const work = new Promise((resolve) => { done = resolve; });
  const over = r.drag.settle(work);
  await r.refresh();
  assert.deepEqual([r.calls.length, r.screen], [1, 'held 1'], 'the last held picture stays, a late value is dropped');
  r.shown = presented(5); r.screen = 'committed 5';
  done(true);
  assert.equal(await over, true);
  assert.deepEqual([r.calls.length, r.screen], [1, 'committed 5'], 'no jump back to the old revision');
  r.move(9); await r.refresh();
  assert.equal(r.calls.length, 1, 'a finished gesture draws nothing');
});
test('a cancel waits for the frame in flight, then shows the committed picture', async () => {
  const r = rig();
  r.move(1); await r.refresh();
  const over = r.drag.cancel();
  await settle();
  assert.equal(r.calls.includes('render'), false, 'the held frame could still land over it');
  await r.land(); await over;
  assert.deepEqual([r.calls.at(-1), r.screen], ['render', 'committed 4']);
  const quiet = rig(); await quiet.drag.cancel();
  assert.deepEqual(quiet.calls, [], 'a press that never moved repaints nothing');
});
test('a release that writes nothing, or is refused, goes back to the committed picture', async () => {
  const r = rig();
  r.move(1); await r.refresh(); await r.land();
  await r.drag.settle(Promise.resolve(false));
  assert.equal(r.screen, 'committed 4');
  const f = rig();
  f.move(1); await f.refresh(); await f.land();
  await assert.rejects(f.drag.settle(Promise.reject(new Error('refused'))), /refused/);
  assert.equal(f.screen, 'committed 4');
});
test('the pointer back at its start shows the committed picture and the drag goes on', async () => {
  const r = rig();
  r.move(1); await r.refresh(); await r.land();
  r.move(null); await r.refresh();
  assert.equal(r.screen, 'committed 4');
  r.move(2); await r.refresh(); await r.land();
  assert.equal(r.screen, 'held 2', 'the repaint of the same revision does not end the gesture');
});
test('a value the engine refuses keeps the last picture and the next value is still drawn', async () => {
  const r = rig({ refuse: true });
  r.move(1); await r.refresh(); await r.land();
  r.move(2); await r.refresh();
  assert.equal(r.calls.length, 2);
  assert.equal(r.screen, 'committed 4');
});
test('nothing is held over another revision or frame, or on a host without the route', async () => {
  const r = rig();
  r.shown = presented(5);
  r.move(1); await r.refresh();
  assert.deepEqual(r.calls, []);
  const frame = rig(); frame.shown = presented(4, 7);
  frame.move(1); await frame.refresh();
  assert.deepEqual(frame.calls, []);
  assert.equal(Held.begin({}, {}), Held.IDLE);
  assert.equal(await Held.IDLE.settle(Promise.resolve(3)), 3);
});
