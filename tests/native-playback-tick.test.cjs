'use strict';
// The UI side of a native playback frame: full paint once, then the playhead only (baseline updatePlayhead), full again after Stop.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');
const { extractFunction } = require('./fixtures/lib/sandbox.cjs');
const Tick = require('../src/js/adapters/native-playback-tick.js');
const surface = require('../src/js/adapters/native-opacity-motion-surface.js');
const app = fs.readFileSync(path.join(__dirname, '../src/js/app.js'), 'utf8');
const timeline = fs.readFileSync(path.join(__dirname, '../src/js/timeline.js'), 'utf8');

function cell() {
  const names = new Set();
  return { cur: () => names.has('cur'), classList: { add: n => names.add(n), remove: n => names.delete(n) } };
}
function host(options = {}) {
  const rows = [0, 1].map(() => {
    const nativeCells = Array.from({ length: 6 }, cell);
    nativeCells[0].classList.add('cur');
    return { nativeCells, nativeCellFrame: 0 };
  });
  rows.push({ nativeCells: null, nativeCellFrame: undefined }); // a Motion lane has no cells
  const label = { textContent: 'Frame 1 / 6', children: [] };
  const nodes = {
    'frame-hdr': { querySelector: () => options.strip === false ? null : label, children: [options.strip === false ? label : { children: [label] }] },
    'frame-grid': { querySelectorAll: () => rows },
    'tl-cf': { value: 1 }, 'info-frame': { textContent: '1' }, playhead: { style: {} }, 'playhead-flag': { textContent: '1' }
  };
  const notified = [];
  const root = { state: { playing: false, currentFrame: 0, totalFrames: 6 }, playheadLeftPx: f => f * 14,
    document: { activeElement: null, getElementById: id => nodes[id] || null },
    NemoNativeSelectOverlay: { notify: () => notified.push('select') }, NemoNativeViewAids: { notify: () => notified.push('aids') } };
  return { root, rows, nodes, label, notified };
}
const marked = row => row.nativeCells.map((c, i) => c.cur() ? i : -1).filter(i => i >= 0);

test('outside a play run the caller keeps the full paint', () => {
  const h = host();
  assert.equal(Tick.paint(h.root), false);
  h.root.state.playing = true;
  assert.equal(Tick.paint(h.root), false, 'a run nobody began is never painted lightly');
});

for (const strip of [true, false]) test(`the first frame of a run is painted in full, the next ones move the playhead only (strip ${strip})`, () => {
  const h = host({ strip });
  Tick.begin(h.root);
  h.root.state.playing = true;
  h.root.state.currentFrame = 1;
  assert.equal(Tick.paint(h.root), false);
  h.root.state.currentFrame = 3;
  assert.equal(Tick.paint(h.root), true);
  assert.deepEqual(marked(h.rows[0]), [3]);
  assert.deepEqual(marked(h.rows[1]), [3]);
  assert.equal(h.rows[0].nativeCellFrame, 3, 'the next full paint continues from the moved mark');
  assert.equal(h.label.textContent, 'Frame 4 / 6');
  assert.equal(h.nodes['tl-cf'].value, 4);
  assert.equal(h.nodes['info-frame'].textContent, 4);
  assert.equal(h.nodes['playhead-flag'].textContent, 4);
  assert.equal(h.nodes.playhead.style.left, '42px');
  assert.deepEqual(h.notified, ['select', 'aids']);
  h.root.state.playing = false;
  assert.equal(Tick.paint(h.root), false, 'Stop is followed by the full paint');
  Tick.begin(h.root);
  h.root.state.playing = true;
  assert.equal(Tick.paint(h.root), false, 'a new run starts with a full paint again');
});

test('the camera button and its key label follow every played frame', () => {
  const Camera = require('../src/js/adapters/native-project-camera-ui.js'), Desktop = require('../src/js/adapters/native-object-project-desktop.js');
  const h = host(), { root } = h, presentation = { contextId: 'scene-root', view: { cameraAvailable: true } };
  const pin = { instanceId: 'i', documentId: 'd', lifecycleGeneration: 1, contentRevision: 0, documentSnapshotId: 's' };
  const node = () => ({ style: {}, textContent: '', disabled: false, setAttribute() {}, addEventListener() {} });
  Object.assign(h.nodes, { 'btn-camera': node(), 'camera-sec': node(), 'btn-cam-addkey': node(), 'cam-key-info': node(), 'btn-cam-ease-edit': node() });
  const session = { isActive: () => true, blocksLegacy: () => true, info: () => pin, requestId: () => 'r',
    readPresentedObjectSession: () => ({ presentation }), runResourceQuery: async () => [{ frame: 0 }, { frame: 3 }] };
  root.NemoNativeObjectProject = { desktop: () => session };
  root.NemoNativeObjectProjectDesktop = Desktop; root.NemoNativeProjectCameraUI = Camera; root.NemoNativeCameraContract = {};
  root.SM = { t: key => (key === 'camKeyRemove' ? 'Remove key {n}' : key === 'camKeyAdd' ? 'Add key {n}' : key) };
  root.SMCamera = { renderNativeViewLock: () => Desktop.renderCameraViewLock(root) };
  root.state.cameraView = true;
  Desktop.bindCameraUI(root, {});
  return Camera.readKeys(root, pin).then(() => {
    Tick.begin(root); root.state.playing = true; Tick.paint(root);
    const labels = [2, 3, 4].map(frame => { root.state.currentFrame = frame; assert.equal(Tick.paint(root), true); return h.nodes['btn-cam-addkey'].textContent; });
    assert.deepEqual(labels, ['Add key 3', 'Remove key 4', 'Add key 5']);
    assert.equal(h.nodes['btn-camera'].hidden, false);
  });
});

test('a frame number being typed is left alone', () => {
  const h = host();
  Tick.begin(h.root); h.root.state.playing = true; Tick.paint(h.root);
  h.root.document.activeElement = h.nodes['tl-cf']; h.nodes['tl-cf'].value = '12';
  h.root.state.currentFrame = 2;
  assert.equal(Tick.paint(h.root), true);
  assert.equal(h.nodes['tl-cf'].value, '12');
});

test('an entered component paints its own playhead', () => {
  const h = host(), painted = [];
  h.root.NemoNativeComponentContext = { paint: (root, frameOnly) => { painted.push([root.state.currentFrame, frameOnly]); return true; } };
  Tick.begin(h.root); h.root.state.playing = true; Tick.paint(h.root);
  h.root.state.currentFrame = 2;
  assert.equal(Tick.paint(h.root), true);
  assert.deepEqual(painted, [[2, true]]);
  assert.deepEqual(marked(h.rows[0]), [0], 'the hidden scene grid is not touched');
});

test('goToFrame repaints the whole UI once per play run and once per scrub', async () => {
  const h = host(), full = [];
  const identity = { instanceId: 'i', documentId: 'd', contentRevision: 0 };
  const controller = { blocksLegacy: () => true, isActive: () => true, identity: () => ({ ...identity }),
    presentPreview: async frame => ({ owner: 'native', status: 'presented', frame, ...identity, lifecycleGeneration: 1, viewGeneration: 1, workId: 'w' }) };
  h.root.NemoNativeOpacityCutover = controller;
  h.root.NemoNativePlaybackTick = Tick;
  const sandbox = { window: h.root, state: h.root.state, document: h.root.document, NemoNativeOpacityMotionSurface: surface,
    updateUI: frameOnly => full.push([h.root.state.currentFrame, frameOnly]), showToast() {} };
  vm.createContext(sandbox);
  vm.runInContext('var _nativeFrameNavigator=null;\n' + extractFunction(app, 'goToFrame'), sandbox);
  assert.equal(await sandbox.goToFrame(1), true);
  Tick.begin(h.root); h.root.state.playing = true;
  for (const frame of [2, 3, 4]) assert.equal(await sandbox.goToFrame(frame), true);
  assert.deepEqual(full, [[1, true], [2, true]]);
  assert.equal(h.nodes['info-frame'].textContent, 5);
  h.root.state.playing = false;
  assert.equal(await sandbox.goToFrame(4), true);
  assert.deepEqual(full.at(-1), [4, true]);
  assert.match(extractFunction(timeline, 'startNativePlay'), /NemoNativePlaybackTick\.begin\(window\)/);
});
