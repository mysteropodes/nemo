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
    repaint: async (holds) => { if (!holds(r.shown)) return null; calls.push('render'); r.shown = Object.freeze(Object.assign({}, r.shown)); r.screen = 'committed ' + r.shown.contentRevision; return r.shown; },
  });
  r.now = 0; r.timers = [];
  const win = { requestAnimationFrame: (fn) => frames.push(fn), performance: { now: () => r.now }, setTimeout: (fn, ms) => r.timers.push({ fn, ms }) };
  r.port = Object.assign({}, port);
  r.drag = Held.begin(win, { heldPreview: r.port });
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
test('a held selection sends its steps again when the engine no longer has them, and a refused value is not sent twice', async () => {
  const r = rig(), steps = { ops: [{ matrix: [0] }] }; let refuse = null;
  const sent = [];
  r.port.show = async (edit) => { sent.push(edit); if (refuse) { const error = Object.assign(new Error('no'), { code: refuse }); refuse = null; throw error; } return {}; };
  const move = async (x) => { r.drag.show('vector', steps, [[1, 0, 0, 1, x, 0]]); await r.refresh(); };
  await move(1); await move(2);
  assert.deepEqual(sent.map((e) => [!!e.payload, e.selection.matrices[0][4]]), [[true, 1], [false, 2]]);
  refuse = 'held_selection_missing'; await move(3);
  assert.deepEqual(sent.slice(2).map((e) => [!!e.payload, e.selection.matrices[0][4]]), [[false, 3], [true, 3]]);
  refuse = 'unavailable'; await move(4); await move(5);
  assert.deepEqual(sent.slice(4).map((e) => [!!e.payload, e.selection.matrices[0][4]]), [[false, 4], [false, 5]]);
  assert.equal(new Set(sent.map((e) => e.selection.key)).size, 1);
});
test('steps whose first picture is refused are sent once, and not at all once the engine does not keep them', async () => {
  const r = rig(), steps = { ops: [{ matrix: [0] }] }, sent = []; let answers = [];
  r.port.show = async (edit) => { sent.push(!!edit.payload); const code = answers.shift(); if (code) throw Object.assign(new Error('no'), { code }); return {}; };
  let x = 0;
  const moves = async (codes, of = steps) => { answers = codes.slice(); sent.length = 0; for (let i = 0; i < codes.length; i++) { r.drag.show('vector', of, [[1, 0, 0, 1, ++x, 0]]); await r.refresh(); await r.refresh(); } return sent.slice(); };
  assert.deepEqual(await moves(['unavailable', 'unavailable', 'unavailable', '', '']), [true, false, false, false, false], 'the steps go once, whatever the engine says of each picture');
  // A picture was drawn since, so an engine without the steps has lost them to another preview: they are sent again.
  assert.deepEqual(await moves(['held_selection_missing', '']), [false, true, false]);
  const other = { ops: [{ matrix: [0] }, { matrix: ['x'] }] };
  assert.deepEqual(await moves(['invalid_request', 'held_selection_missing', '', ''], other), [true, false], 'steps it cannot keep are given up');
});
test('a command the engine would refuse for its size is not sent', async () => {
  const r = rig();
  r.move('v'.repeat(70000)); await r.refresh();
  assert.deepEqual(r.calls, []);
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
test('a component entered while a held picture is drawn: the picture of the scene is taken back', async () => {
  const r = rig();
  r.move(1); await r.refresh();
  r.shown = Object.freeze(Object.assign({}, presented(4), { contextId: 'component' })); // the component is presented, then the held picture lands
  await r.land();
  assert.deepEqual([r.calls.at(-1), r.screen], ['render', 'committed 4']);
  const sent = r.calls.length;
  r.move(2); await r.refresh();
  assert.equal(r.calls.length, sent, 'and nothing of the scene is held over the component');
});
test('after each picture the page keeps the time it took, and the last value is still drawn', async () => {
  const r = rig();
  r.move(1); await r.refresh();
  r.now = 60; await r.land();
  r.now = 70; r.move(2); r.move(3); await r.refresh();
  assert.equal(r.calls.length, 1, 'nothing is sent during the pause');
  assert.deepEqual(r.timers.map((t) => t.ms), [50], 'one timer, for what is left of it');
  r.now = 120; r.timers.splice(0).forEach((t) => t.fn()); await r.refresh();
  assert.deepEqual(r.calls.map((c) => c.heldEdit.payload.v), [1, 3], 'the last value, with no further move');
  r.now = 5120; await r.land();
  r.move(4); assert.equal(r.timers[0].ms, 250, 'a very slow picture does not stop the drag for as long');
  await r.drag.cancel();
  r.timers.splice(0).forEach((t) => t.fn()); await r.refresh();
  assert.deepEqual([r.calls.length, r.screen], [3, 'committed 4'], 'a pause that ends after the gesture sends nothing');
});

// The real session over an engine that draws its preview requests one by one, in the order they reach it; `land` ends the oldest.
const Project = require('../src/js/adapters/native-object-project.js');
async function session() {
  const waiting = [], r = { screen: '', drawn: [], frame: 0 };
  let installed = false, auto = true, work = 0;
  const info = () => ({ apiVersion: 2, instanceId: 'instance', documentId: 'document', lifecycleGeneration: 1, documentSnapshotId: 's0', contentRevision: 0, canvasW: 320, canvasH: 180, fps: 24,
    totalFrames: 21, documentDigest: 'a'.repeat(64), byteCount: 1000, layers: [{ layerUid: 'drawing' }], reference: null, undoDepth: 0, redoDepth: 0 });
  async function invoke(command, args) {
    const request = args ? JSON.parse(args.requestJson) : null;
    if (command === 'nemo_native_object_client_status') return { ...info(), available: installed };
    if (command === 'nemo_native_object_bootstrap') { installed = true; return { ...info(), requestId: request.requestId, resourceCount: 0, viewportAvailable: false }; }
    if (command === 'nemo_native_object_reference') return { ...info(), requestId: request.requestId };
    if (command !== 'nemo_native_object_preview') throw new Error(command);
    return new Promise((resolve) => {
      const id = ++work;
      waiting.push(() => { r.screen = (request.heldEdit ? 'held ' : 'committed ') + request.frame; r.drawn.push(r.screen); resolve({ status: 'presented', workId: 'w' + id, viewGeneration: id }); });
      if (auto) waiting.shift()();
    });
  }
  const mapping = () => ({ cssBounds: { x: 0, y: 0, width: 320, height: 180 }, physicalExtent: { width: 320, height: 180 }, compositionExtent: { width: 320, height: 180 }, reportedDpr: 1 });
  r.native = Project.create({ invoke, mapping, frame: () => r.frame });
  await r.native.openPath('/p.json'); await r.native.presentPreview(0);
  auto = false;
  const idle = () => new Promise((resolve) => setImmediate(resolve));
  r.land = async (n) => { for (let i = 0; i < n; i++) { assert.ok(waiting.length, 'a preview is in flight'); waiting.shift()(); await idle(); } };
  r.rest = async () => { await idle(); while (waiting.length) await r.land(1); };
  r.waiting = waiting; r.idle = idle;
  r.drag = Held.begin({ requestAnimationFrame: (fn) => setImmediate(fn), performance: { now: () => 0 } }, r.native);
  r.move = async (v) => { r.drag.show(OP, { v }); await idle(); await idle(); };
  return r;
}
test('a frame step in flight when the next move leaves: the held picture lands over it and the cancel shows the new frame', async () => {
  const r = await session();
  await r.move(1); await r.land(1);
  r.frame = 1; const step = r.native.presentPreview(1); await r.idle();
  await r.move(2);
  assert.equal(r.waiting.length, 2, 'the step, then the held picture of the frame it leaves');
  await r.land(1); await step;
  assert.equal(r.native.readPresentedObjectSession().presentation.frame, 1);
  const over = r.drag.cancel();
  await r.rest(); await over;
  assert.deepEqual(r.drawn.slice(-3), ['committed 1', 'held 0', 'committed 1']);
});
test('a repaint of the same revision in flight when the next move leaves does not count as the end of the held picture', async () => {
  const r = await session();
  await r.move(1); await r.land(1);
  const paint = r.native.renderPreview(0); await r.idle();
  await r.move(2);
  assert.equal(r.waiting.length, 2);
  await r.land(1); await paint;
  const over = r.drag.cancel();
  await r.rest(); await over;
  assert.deepEqual(r.drawn.slice(-3), ['committed 0', 'held 0', 'committed 0']);
});
test('a cancel right after a frame step waits its turn in the queue and shows the frame of the step', async () => {
  const r = await session();
  await r.move(1);
  r.frame = 1; const step = r.native.presentPreview(1); await r.idle();
  const over = r.drag.cancel();
  await r.rest(); await step; await over;
  assert.equal(r.screen, 'committed 1');
  assert.equal(r.native.readPresentedObjectSession().presentation.frame, 1);
});
test('a held picture that lands over a new frame is taken back although no other move or release follows', async () => {
  const r = await session();
  r.frame = 1; const step = r.native.presentPreview(1); await r.idle();
  await r.move(1);
  await r.rest(); await step; await r.rest();
  assert.equal(r.screen, 'committed 1');
  const drawn = r.drawn.length;
  await r.move(2); await r.rest();
  assert.equal(r.drawn.length, drawn, 'and nothing more is held over it');
});
