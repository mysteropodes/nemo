'use strict';
// Mac trial of 7d8d0e32 on a native object project: in Animation 2D a click on a timeline row did not move the playhead and a drag on it
// moved the layer's keys. The baseline row there is frame cells (origin/main timeline.js #frame-grid mousedown: stopPlay, setActiveLayer,
// goToFrame(fi)); the native row is covered by the layer bar, whose body press started a range drag in every mode.
// The REAL layer-inout handlers, range owner and project session run in the fixture of native-layer-range-desktop.test.cjs, and the playhead
// moves through the REAL native frame navigator (native-opacity-motion-surface.js createFrameNavigator, the one app.js goToFrame uses on a
// native project) over that session. Only native I/O and the DOM are modeled.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const Surface = require('../src/js/adapters/native-opacity-motion-surface.js');

const fixture = fs.readFileSync(path.join(__dirname, 'native-layer-range-desktop.test.cjs'), 'utf8');
const begin = fixture.indexOf('// BEGIN REUSABLE REAL RANGE FIXTURE'), end = fixture.indexOf('// END REUSABLE REAL RANGE FIXTURE', begin);
assert.ok(begin >= 0 && end > begin);
const { harness, turn } = require('node:vm').compileFunction(fixture.slice(begin, end) + '\nreturn {harness,turn};', ['require', '__dirname'])(require, __dirname);

// The app.js goToFrame of a native project: the real navigator, with the project session as the presenting controller.
async function bench(mode) {
  const h = await harness(), root = h.root, failed = [];
  root.state.appMode = mode;
  const controller = { isActive: () => h.s.isActive(), identity: () => h.s.info(), presentPreview: (frame) => h.s.presentPreview(frame) };
  const navigator = Surface.createFrameNavigator({ frame: () => root.state.currentFrame, total: () => root.state.totalFrames,
    commit: (frame) => { root.state.currentFrame = frame; }, paint: () => {}, syncInput: () => {}, fail: () => failed.push(true), controller: () => controller });
  const jumps = [];
  root.goToFrame = (frame) => { const done = navigator.navigate(controller, frame); jumps.push(done); return done; };
  root.stopPlay = () => { root.stopped = (root.stopped || 0) + 1; root.state.playing = false; };
  for (const row of h.rows()) row.getBoundingClientRect = () => ({ left: 20 });
  const settle = async () => { await Promise.all(jumps); await turn(); await turn(); };
  return { h, root, failed, jumps, settle };
}
const press = (node, x, extra) => node.fire('mousedown', Object.assign({ clientX: x, button: 0 }, extra));

test('Animation 2D: a click on the bar body of a native row moves the playhead to the pressed frame and writes nothing', async () => {
  const b = await bench('anim2d'), h = b.h;
  assert.equal(b.root.state.currentFrame, 2);
  press(h.bar(0), 95); await b.settle(); // (95 - 20) / FC 10 -> frame 7
  assert.deepEqual(await Promise.all(b.jumps), [true]);
  assert.equal(b.root.state.currentFrame, 7); assert.equal(h.s.readPresentedObjectSession().presentation.frame, 7);
  assert.equal(h.commands().length, 0); assert.equal(h.s.info().contentRevision, 0); assert.equal(h.legacy(), 0); assert.deepEqual(b.root.notices, []); assert.equal(b.failed.length, 0);
});

test('Animation 2D: dragging from the bar body commits no range drag (the keys stay), and the release leaves no gesture behind', async () => {
  const b = await bench('anim2d'), h = b.h;
  press(h.bar(0), 55); h.move(95); h.move(125); h.up(125); await b.settle(); await h.settle();
  assert.equal(h.commands().length, 0); assert.equal(h.s.info().contentRevision, 0); assert.equal(b.root.state.currentFrame, 3); assert.equal(h.legacy(), 0);
  // The next press is a fresh one: nothing was left armed.
  press(h.bar(0), 25); await b.settle(); assert.equal(b.root.state.currentFrame, 0); assert.deepEqual(b.root.notices, []);
});

test('Animation 2D: a press on another layer activates it, a press while playing stops playback, the frame is clamped to the timeline', async () => {
  const b = await bench('anim2d'), h = b.h;
  b.root.state.playing = true;
  press(h.bar(1), 9999); await b.settle();
  assert.equal(b.root.stopped, 1); assert.equal(b.root.state.activeLayerIdx, 1); assert.equal(b.root.state.currentFrame, 11);
  press(h.bar(1), -500); await b.settle(); assert.equal(b.root.state.currentFrame, 0); assert.equal(h.commands().length, 0);
});

test('Animation 2D: a press on the row outside the bar moves the playhead too and starts no marquee', async () => {
  const b = await bench('anim2d'), h = b.h, row = h.rows()[0];
  press(row, 65); await b.settle();
  assert.equal(b.root.state.currentFrame, 4); assert.equal(h.doc.body.querySelector('.layer-inout-marquee-rect'), null); assert.equal(h.commands().length, 0);
});

test('Animation 2D: a press on an edge handle is a cell press too (the baseline row has no trim handles): it navigates and trims nothing', async () => {
  for (const [side, x, frame] of [['left', 22, 0], ['right', 135, 11]]) {
    const b = await bench('anim2d'), h = b.h;
    press(h.bar(0).querySelector('.layer-inout-handle.' + side), x); h.move(x + 40); h.move(x - 40); h.up(x - 40); await b.settle(); await h.settle();
    assert.equal(b.root.state.currentFrame, frame); assert.equal(b.jumps.length, 1);
    assert.equal(h.commands().length, 0); assert.equal(h.s.info().contentRevision, 0); assert.equal(h.legacy(), 0); assert.deepEqual(b.root.notices, []);
    assert.deepEqual(b.root.SMLayerInOut.getBarSelection(), []);
  }
});

test('Motion: an edge handle keeps its trim drag; no playhead move is added', async () => {
  const b = await bench('motion'), h = b.h;
  press(h.bar(0).querySelector('.layer-inout-handle.right'), 100); h.move(120); h.up(120); await h.settle();
  assert.equal(h.commands().length, 1); assert.equal(h.commands()[0].q.payload.part, 'out'); assert.deepEqual(h.commands()[0].q.payload.samples, [2]);
  assert.equal(b.jumps.length, 0); assert.equal(b.root.state.currentFrame, 2);
});

test('Animation 2D: the modifier selection keeps its bar gesture; a refused move is reported', async () => {
  const c = await bench('anim2d');
  press(c.h.bar(0), 95, { shiftKey: true }); await c.settle();
  assert.equal(c.jumps.length, 0); assert.deepEqual(c.root.SMLayerInOut.getBarSelection(), [{ li: 0, part: 'both' }]);
  const d = await bench('anim2d'); d.root.goToFrame = () => Promise.reject(new Error('refused'));
  press(d.h.bar(0), 95); await turn(); await turn();
  assert.deepEqual(d.root.notices, ['The playhead could not move to this frame.']); assert.equal(d.root.state.currentFrame, 2);
});

test('Motion: the bar body keeps its range drag and its plain click; no playhead move is added', async () => {
  const b = await bench('motion'), h = b.h;
  press(h.bar(0), 100); h.move(130); h.up(130); await h.settle();
  assert.equal(h.commands().length, 1); assert.deepEqual(h.commands()[0].q.payload.samples, [3]); assert.equal(b.jumps.length, 0); assert.equal(b.root.state.currentFrame, 2);
});
