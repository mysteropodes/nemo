'use strict';
// #2372 native-stroke-gradient-along: the right panel's "Gradient along path" row on a native object project. The checkbox and the two end swatches are
// each ONE engine restyle of the selection (strokeGradientAlongPath, an edit of its own); the listing carries the stored {from, to} back into the panel.
// The baseline (1065e9d8 timeline.js applyStrokeGradAlongToSelection) still runs on a legacy project. The real timeline.js code runs in a vm.
const test = require('node:test'), assert = require('node:assert/strict');
const fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const Steps = require('../src/js/adapters/native-selection-steps.js');
const Contract = require('../src/js/adapters/native-object-vector-contract.js');
const Subselect = require('../src/js/adapters/native-subselect-contract.js');
const Stroke = require('../src/js/adapters/native-object-vector-stroke.js');

const ALONG = { from: '#ff0000', to: '#0000ff' };
const path_ = (role, extra) => ({ data: Object.assign({ nativeRole: role, nativeStableTarget: { strokeId: role } }, extra) });

test('valid: the checkbox member is {from, to} or null, each swatch edit one colour, and each stands alone', () => {
  assert.deepEqual(Steps.valid({ strokeGradientAlongPath: ALONG }), { strokeGradientAlongPath: ALONG });
  assert.deepEqual(Steps.valid({ strokeGradientAlongPath: null }), { strokeGradientAlongPath: null });
  assert.deepEqual(Steps.valid({ strokeAlongFrom: '#00ff00' }), { strokeAlongFrom: '#00ff00' });
  assert.deepEqual(Steps.valid({ strokeAlongTo: '#0f0' }), { strokeAlongTo: '#0f0' });
  for (const bad of [{ strokeGradientAlongPath: { from: '#ff0000' } }, { strokeGradientAlongPath: { from: 'red', to: '#000' } }, { strokeGradientAlongPath: true },
    { strokeGradientAlongPath: { from: '#000', to: '#fff', x: 1 } }, { strokeAlongFrom: 'red' }, { strokeAlongTo: null }]) {
    assert.equal(Steps.valid(bad), null, JSON.stringify(bad));
  }
  for (const k of ['strokeGradientAlongPath', 'strokeAlongFrom', 'strokeAlongTo']) assert.equal(Steps.alone({ [k]: null }), k);
});

test('styleFor: a plain stroke or a shape takes the toggle; off and the swatches reach only a path with one stored; nothing else takes it', () => {
  const plain = path_('plain'), stored = path_('shape', { nativeStyle: { strokeGradientAlongPath: { from: '#111', to: '#222222' } } });
  assert.deepEqual(Steps.styleFor(plain, { strokeGradientAlongPath: ALONG }), { strokeGradientAlongPath: ALONG });
  assert.equal(Steps.styleFor(plain, { strokeGradientAlongPath: null }), null, 'nothing to clear');
  assert.deepEqual(Steps.styleFor(stored, { strokeGradientAlongPath: null }), { strokeGradientAlongPath: null });
  assert.equal(Steps.styleFor(plain, { strokeAlongFrom: '#00ff00' }), null, 'the baseline swatch handler skipped a path without one');
  assert.deepEqual(Steps.styleFor(stored, { strokeAlongFrom: '#00ff00' }), { strokeGradientAlongPath: { from: '#00ff00', to: '#222222' } });
  assert.deepEqual(Steps.styleFor(stored, { strokeAlongTo: '#00ffff' }), { strokeGradientAlongPath: { from: '#111', to: '#00ffff' } });
  for (const other of [path_('ribbon', { nativeRibbon: true }), path_('mask'), path_('raster'), path_('text'), path_('plain', { nativeBrush: 'bitmap' })]) {
    assert.equal(Steps.styleFor(other, { strokeGradientAlongPath: ALONG }), null, other.data.nativeRole);
  }
  const steps = Steps.restyleSteps([plain, path_('ribbon', { nativeRibbon: true }), stored], { strokeGradientAlongPath: ALONG });
  assert.deepEqual(steps.map((s) => s.restyle.stableTarget.strokeId), ['plain', 'shape']);
});

test('the vector contract admits the member alone on a restyle and in a record extension; the listing reads it back', () => {
  const target = { contextId: 'scene-root', frameScope: { kind: 'authored', frame: 0 }, layerUid: 'L1', strokeId: 's-a' };
  const batch = (style) => ({ command: 'object.vector.batch', ops: [{ op: 'restyle', stableTarget: target, style }] });
  const ok = (style) => { try { Contract.payload('command.document.object.vector.edit', batch(style)); return true; } catch (e) { assert.ok(e instanceof TypeError); return false; } };
  for (const good of [{ strokeGradientAlongPath: ALONG }, { strokeGradientAlongPath: null }, { strokeGradientAlongPath: { from: '#abc', to: '#aabbcc80' } }]) assert.equal(ok(good), true, JSON.stringify(good));
  for (const bad of [{ strokeGradientAlongPath: ALONG, stroke: '#000000' }, { strokeGradientAlongPath: { from: '#000' } }, { strokeGradientAlongPath: { from: 'red', to: '#000' } },
    { strokeGradientAlongPath: true }]) assert.equal(ok(bad), false, JSON.stringify(bad));
  const dict = { segments: [{ point: [0, 0], handleIn: [0, 0], handleOut: [0, 0] }, { point: [80, 0], handleIn: [0, 0], handleOut: [0, 0] }], closed: false,
    strokeColor: '#000000', hasRealStroke: true, strokeWidth: 4, strokeGradientAlongPath: { from: '#ff0000', to: '#0000ff' } };
  const mapped = Stroke.toRecord(dict, { layerUid: 'L1', frame: 0, strokeId: '' });
  assert.equal(mapped.ok, true, JSON.stringify(mapped));
  assert.deepEqual(mapped.record.vectorExt, { strokeGradientAlongPath: ALONG });
  assert.doesNotThrow(() => Contract.record(mapped.record, true));
  assert.deepEqual(Stroke.toDict(mapped.record).strokeGradientAlongPath, ALONG, 'the dictionary round trip keeps it');
  const bad = JSON.parse(JSON.stringify(mapped.record)); bad.vectorExt.strokeGradientAlongPath.to = 'blue';
  assert.throws(() => Contract.record(bad, true), TypeError);
  assert.equal(Stroke.toRecord(Object.assign({}, dict, { strokeGradientAlongPath: { from: 'red', to: '#000' } }), { layerUid: 'L1', frame: 0, strokeId: '' }).ok, false);
  // The listed style of a hit-test page (what the panel reads back).
  const t = { contextId: 'scene-root', layerUid: 'layer-a', frameScope: { kind: 'authored', frame: 0 }, strokeId: 's1' };
  const view = { kind: 'subselect', contextId: 'scene-root', layerUid: 'layer-a', frame: 0, workId: 'native-work-1', viewGeneration: 1, cursor: 0, hitTest: true };
  const item = { stableTarget: t, closed: false, count: 2, matrix: [1, 0, 0, 1, 0, 0], bounds: [0, 0, 10, 10], role: 'plain', filled: false };
  const page = (style) => ({ ...view, atRevision: 7, documentSnapshotId: 'native-object:document:7', total: 1, nextCursor: null, preview: false, items: [{ ...item, style }] });
  assert.doesNotThrow(() => Subselect.viewResult(page({ stroke: '#000000', strokeGradientAlongPath: ALONG })));
  for (const style of [{ strokeGradientAlongPath: { from: '#000' } }, { strokeGradientAlongPath: null }, { strokeGradientAlongPath: { from: '#000', to: '#fff', x: 1 } }]) {
    assert.throws(() => Subselect.viewResult(page(style)), undefined, JSON.stringify(style));
  }
});

// The real timeline.js handlers, cut out by their markers.
function timelineSlice(from, to) {
  const text = fs.readFileSync(path.join(__dirname, '..', 'src/js/timeline.js'), 'utf8'), a = text.indexOf(from), b = text.indexOf(to, a);
  assert.ok(a >= 0 && b > a, `${from} .. ${to}`);
  return text.slice(a, b);
}
function harness(native) {
  const nodes = new Map(), calls = [], applied = [];
  for (const id of ['p-strokegrad-along', 'p-strokegrad-from', 'p-strokegrad-from-c', 'p-strokegrad-to', 'p-strokegrad-to-c']) {
    nodes.set(id, { id, listeners: {}, style: {}, value: '#ff0000', checked: false, addEventListener(type, fn) { (this.listeners[type] = this.listeners[type] || []).push(fn); } });
  }
  const trap = (name) => () => { calls.push(name); };
  const root = { document: { getElementById: (id) => nodes.get(id) || null }, selectedPaths: [{ data: {} }], pushUndo: trap('pushUndo'),
    saveActiveLayerFrame: trap('saveActiveLayerFrame'), updateUI: trap('updateUI'), SMEngineBridge: { renderNow: trap('renderNow') },
    NemoNativeSelectionStyle: { native: () => native, apply: (_root, edit) => { applied.push(edit); return Promise.resolve({ status: 'applied' }); } } };
  root.window = root;
  vm.createContext(root);
  vm.runInContext(timelineSlice('function applyStrokeGradAlongToSelection(mutate', '// Figma-style color row'), root);
  return { root, nodes, calls, applied };
}

test('timeline: on native the checkbox and the swatches are each one engine restyle, no Paper writer; a legacy project keeps the baseline path', async () => {
  const n = harness(true), along = n.nodes.get('p-strokegrad-along'), fromC = n.nodes.get('p-strokegrad-from-c'), toC = n.nodes.get('p-strokegrad-to-c');
  fromC.value = '#112233'; toC.value = '#445566';
  along.checked = true; along.listeners.change[0].call(along);
  along.checked = false; along.listeners.change[0].call(along);
  fromC.value = '#00ff00'; fromC.listeners.input[0].call(fromC);
  toC.value = '#00ffff'; toC.listeners.input[0].call(toC);
  assert.deepEqual(JSON.parse(JSON.stringify(n.applied)), [{ strokeGradientAlongPath: { from: '#112233', to: '#445566' } }, { strokeGradientAlongPath: null }, { strokeAlongFrom: '#00ff00' }, { strokeAlongTo: '#00ffff' }]);
  assert.deepEqual(JSON.parse(JSON.stringify(n.root.selectedPaths[0].data)), {}, 'the presented path is never written');
  assert.equal(n.nodes.get('p-strokegrad-from').style.background, '#00ff00', 'the swatch shows the colour sent');
  await new Promise((done) => setImmediate(done));
  assert.deepEqual(n.calls, ['updateUI', 'updateUI', 'updateUI', 'updateUI'], 'only the panel read-back: no pushUndo, frame save or render');
  const legacy = harness(false), lAlong = legacy.nodes.get('p-strokegrad-along');
  legacy.nodes.get('p-strokegrad-from-c').value = '#010203';
  lAlong.checked = true; lAlong.listeners.change[0].call(lAlong);
  assert.deepEqual(legacy.applied, []);
  assert.deepEqual(legacy.calls, ['pushUndo', 'saveActiveLayerFrame', 'updateUI', 'renderNow']);
  assert.deepEqual(JSON.parse(JSON.stringify(legacy.root.selectedPaths[0].data)), { strokeGradientAlongPath: { from: '#010203', to: '#ff0000' } });
});

test('timeline: the panel view of a listed native item carries its stored stroke gradient to the checkbox reflect', () => {
  const ctx = { window: null, Color: function Color(c) { this.c = c; } };
  ctx.window = ctx;
  ctx.NemoNativeSelectionStyle = { shown: (p) => Object.assign({ role: p.data.nativeRole }, p.data.nativeStyle) };
  vm.createContext(ctx);
  vm.runInContext(timelineSlice('function nativeStyleView(p){', '// #2372 INSP-READBACK'), ctx);
  const view = ctx.nativeStyleView({ id: 1, data: { nativeRole: 'plain', nativeStyle: { stroke: '#000000', width: 2, strokeGradientAlongPath: ALONG } } });
  assert.deepEqual(JSON.parse(JSON.stringify(view.data.strokeGradientAlongPath)), ALONG);
  assert.equal(ctx.nativeStyleView({ id: 2, data: { nativeRole: 'plain', nativeStyle: { stroke: '#000000' } } }).data.strokeGradientAlongPath, undefined);
  const reflect = timelineSlice("var sgCk=document.getElementById('p-strokegrad-along');", '// A native image or unfilled stroke');
  assert.match(reflect, /ref\.data&&ref\.data\.strokeGradientAlongPath/, 'the reflect reads the view the native item is shown through');
});

// The real restyle commit (native-selection-style.js over select-canvas-intent.js and the overlay), against a listing and a batch route that apply the
// engine's own rule: a plain stroke takes the stored gradient, a ribbon is never sent one.
function commitHarness(items) {
  const Intent = require('../src/js/adapters/select-canvas-intent.js'), Style = require('../src/js/adapters/native-selection-style.js');
  const Paper = require('./helpers/native-import-paper.cjs'), overlayStub = require('./helpers/native-selection-overlay-stub.cjs');
  const paper = Paper.load(), toasts = [], batches = [], timers = [];
  const pin = { instanceId: 'i', documentId: 'd', lifecycleGeneration: 1, contentRevision: 1, documentSnapshotId: 's1', canvasW: 400, canvasH: 400, layers: [{ layerUid: 'L' }] };
  const store = items.map((i) => JSON.parse(JSON.stringify(i)));
  const session = { info: () => pin, isActive: () => true, blocksLegacy: () => true, readPresentedObjectSession: () => ({ presentation: { ...pin, frame: 0 } }),
    async readPresentedStrokes(_selector, _pin, wanted) { return { items: store.map((item) => { const { segments, ...rest } = item; return wanted(rest) ? { ...rest, segments } : rest; }) }; } };
  const mapped = { ...Intent, worldPoint: (_root, x, y) => ({ x, y, perPixel: 1 }) };
  const root = { paper, Path: paper.Path, CompoundPath: paper.CompoundPath || function CompoundPath() {}, Point: paper.Point, Matrix: paper.Matrix,
    state: { tool: 'select', appMode: 'anim2d', currentFrame: 0, activeLayerIdx: 0, layers: [{ layerUid: 'L' }], selectedStrokeIndices: [] },
    selectedPaths: [], showToast: (t) => toasts.push(t), setTimeout: (fn) => { timers.push(fn); return timers.length; }, clearTimeout: (id) => { timers[id - 1] = null; },
    updateUI() {}, SMEngineBridge: { renderNow() {} }, SM: { t: (key) => `t:${key}` },
    NemoNativeObjectProject: { desktop: () => session, selectLayerUI: () => true },
    NemoNativeObjectLabs: { desktop: () => ({ batchStrokes: async (layerUid, frame, steps) => {
      batches.push({ layerUid, frame, steps: JSON.parse(JSON.stringify(steps)) });
      for (const step of steps) store.find((i) => i.stableTarget.strokeId === step.restyle.stableTarget.strokeId).style.strokeGradientAlongPath = step.restyle.style.strokeGradientAlongPath;
      return { status: 'applied' };
    } }) },
    NemoSelectCanvasIntent: mapped, NemoNativeSelectionSteps: Steps, NemoNativeSelectionStyle: Style };
  root.NemoNativeSelectOverlay = overlayStub(mapped);
  root.window = root;
  return { root, toasts, batches, store, Style,
    async select(list) { const layers = await Intent.layerPaths(root, (item) => list.includes(item.stableTarget.strokeId), false, 0); root.selectedPaths = layers.paths; root.NemoNativeSelectOverlay.show(root); },
    async tick(edit) {
      const done = Style.apply(root, edit);
      for (let i = 0; i < 8; i++) { await new Promise((r) => setTimeout(r, 0)); timers.splice(0).filter(Boolean).forEach((fn) => fn()); }
      return done;
    } };
}
const seg = (x, y) => ({ point: [x, y], handleIn: [0, 0], handleOut: [0, 0] });
const listed = (id, role, style) => ({ stableTarget: { contextId: 'scene-root', layerUid: 'L', frameScope: { kind: 'authored', frame: 0 }, strokeId: id },
  closed: role === 'ribbon', count: 4, role, filled: role === 'ribbon', bounds: [0, 0, 80, 20], matrix: [1, 0, 0, 1, 0, 0],
  segments: [seg(0, 0), seg(80, 0), seg(80, 20), seg(0, 20)], style });
const RIBBON = (id) => listed(id, 'ribbon', { fill: '#101010', width: 8, opacity: 1 });
const PLAIN = (id) => listed(id, 'plain', { stroke: '#445566', width: 4, opacity: 1 });

test('a brush stroke (pressure ribbon) selected alone: switching the gradient on sends nothing and SAYS why, as one translated notice', async () => {
  const h = commitHarness([RIBBON('R1'), RIBBON('R2')]);
  await h.select(['R1', 'R2']);
  assert.equal(h.root.selectedPaths.length, 2);
  const result = await h.tick({ strokeGradientAlongPath: ALONG });
  assert.equal(result.status, 'noop');
  assert.deepEqual(h.batches, [], 'the engine is never sent a gradient for a ribbon');
  assert.deepEqual(h.toasts, ['t:Gradient along path has no effect on a brush stroke: it is a filled shape, not an outline.']);
  // Switching it off over a ribbon has nothing to clear: no notice (the baseline delete was a no-op too).
  h.toasts.length = 0;
  assert.equal((await h.tick({ strokeGradientAlongPath: null })).status, 'noop');
  assert.deepEqual(h.toasts, []);
});

test('a mixed selection: the plain stroke takes the gradient through the real vector contract, the ribbon is skipped without a notice', async () => {
  const h = commitHarness([PLAIN('P'), RIBBON('R')]);
  await h.select(['P', 'R']);
  assert.equal((await h.tick({ strokeGradientAlongPath: ALONG })).status, 'applied');
  assert.equal(h.batches.length, 1);
  assert.deepEqual(h.batches[0].steps.map((s) => [s.restyle.stableTarget.strokeId, s.restyle.style]), [['P', { strokeGradientAlongPath: ALONG }]]);
  assert.doesNotThrow(() => Contract.payload(Contract.VECTOR, { command: 'object.vector.batch',
    ops: h.batches[0].steps.map((s) => ({ op: 'restyle', stableTarget: s.restyle.stableTarget, style: s.restyle.style, frame: h.batches[0].frame })) }));
  assert.deepEqual(h.toasts, []);
  assert.equal(Steps.alongOnBrushOnly([path_('plain', { nativeBrush: 'texture' })], { strokeGradientAlongPath: ALONG }), true, 'a texture or bitmap brush stroke is a brush stroke too');
  assert.equal(Steps.alongOnBrushOnly([path_('mask')], { strokeGradientAlongPath: ALONG }), false, 'a mask alone is not a brush stroke');
});
