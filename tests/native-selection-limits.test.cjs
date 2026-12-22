'use strict';
// The baseline edits any selection: select-all, then move, delete, reorder or restyle it. A native selection is ONE request, one revision and one
// undo entry however many strokes it names, up to everything one listing can select (16384). The real Select adapters read the selection and the real
// vector adapter, contract and SDK carry the batch; only the presented listing and the native owner are doubles.
const test = require('node:test'), assert = require('node:assert/strict');
const Intent = require('../src/js/adapters/select-canvas-intent.js');
const Gesture = require('../src/js/adapters/native-select-gesture.js');
const Delete = require('../src/js/adapters/native-selection-delete.js');
const Order = require('../src/js/adapters/native-selection-order.js');
const Style = require('../src/js/adapters/native-selection-style.js');
const Steps = require('../src/js/adapters/native-selection-steps.js');
const Vector = require('../src/js/adapters/native-object-vector.js');
const SDK = require('../src/js/adapters/native-application.js');
const Paper = require('./helpers/native-import-paper.cjs');
const { createFixture } = require('./native-object-vector-support.cjs');
const overlayStub = require('./helpers/native-selection-overlay-stub.cjs');

const seg = (x, y) => ({ point: [x, y], handleIn: [0, 0], handleOut: [0, 0] });
const item = (id, x, y, extra) => ({ stableTarget: { contextId: 'scene-root', layerUid: 'L', frameScope: { kind: 'authored', frame: 0 }, strokeId: id }, closed: false, count: 2, role: 'plain',
  bounds: [x, y, x + 1, y + 1], matrix: [1, 0, 0, 1, 0, 0], segments: [seg(x, y), seg(x + 1, y + 1)], style: { fill: null, stroke: '#445566', width: 4, opacity: 1 }, ...extra });
const strokes = (n) => Array.from({ length: n }, (_, i) => item('native-stroke:' + i + ':0', i % 100, Math.floor(i / 100)));

async function harness(items) {
  const paper = Paper.load(), toasts = [], timers = [], fixture = createFixture({ sdk: SDK });
  items.forEach((i) => fixture.owner.records.set(i.stableTarget.strokeId, {}));
  const vector = Vector.create(fixture.session), pin = () => ({ instanceId: 'instance-A', documentId: 'document-A', lifecycleGeneration: 3, contentRevision: fixture.state.revision,
    documentSnapshotId: 'snapshot-' + fixture.state.revision, canvasW: 200, canvasH: 200, layers: [{ layerUid: 'L' }] });
  const shown = pin();
  const session = { info: () => shown, isActive: () => true, blocksLegacy: () => true, readPresentedObjectSession: () => ({ presentation: { ...shown, frame: 0 } }),
    async readPresentedStrokes(_selector, _pin, wanted) { return { items: items.map((i) => { const { segments, ...rest } = i; return wanted(rest) ? { ...rest, segments } : rest; }) }; } };
  const root = { paper, Path: paper.Path, Point: paper.Point, Matrix: paper.Matrix, state: { tool: 'select', appMode: 'anim2d', currentFrame: 0, activeLayerIdx: 0, layers: [{ layerUid: 'L' }], selectedStrokeIndices: [] },
    selectedPaths: [], updateUI() {}, SMEngineBridge: { renderNow() {} }, showToast: (t) => toasts.push(t), setTimeout: (fn) => { timers.push(fn); return timers.length; }, clearTimeout() {},
    NemoNativeObjectProject: { desktop: () => session }, NemoNativeObjectLabs: { desktop: () => vector },
    NemoSelectCanvasIntent: Intent, NemoNativeSelectionSteps: Steps, NemoNativeSelectOverlay: overlayStub(Intent) };
  root.selectedPaths = (await Intent.layerPaths(root, () => true, false, 0)).paths;
  root.NemoNativeSelectOverlay.show(root);
  return { root, toasts, timers, shown, sent: fixture.owner.log.received, ids: items.map((i) => i.stableTarget.strokeId) };
}
const EDITS = {
  reshape: (h) => Gesture.commitMatrix(h.root, h.root.selectedPaths, [1, 0, 0, 1, 12.5, -3.25], { pin: h.shown }),
  delete: (h) => Delete.removeSelection(h.root),
  order: (h) => Order.order(h.root, 'front'),
  restyle: async (h) => { const out = Style.apply(h.root, { stroke: '#112233ff' }); h.timers.splice(0).forEach((fn) => fn()); return (await out).status; },
};

for (const [op, edit] of Object.entries(EDITS)) {
  test(op + ' of 5000 selected strokes is one request naming each of them in order', async () => {
    const h = await harness(strokes(5000));
    assert.equal(await edit(h), 'applied', h.toasts.join('|'));
    assert.deepEqual(h.toasts, []);
    assert.equal(h.sent.length, 1);
    const ops = h.sent[0].payload.ops;
    assert.equal(ops.length, 5000);
    assert.ok(ops.every((step) => step.op === op));
    assert.deepEqual(ops.map((step) => step.stableTarget.strokeId), h.ids);
  });
  test(op + ' of more strokes than one listing holds is refused with one notice and sends nothing', async () => {
    const h = await harness(strokes(1));
    h.root.selectedPaths = Array.from({ length: 16385 }, () => h.root.selectedPaths[0]);
    h.root.NemoNativeSelectOverlay.show(h.root);
    assert.match(await edit(h), /refused|too_large/);
    assert.equal(h.toasts.length, 1); assert.match(h.toasts[0], /^Too many items to .* at once \(16384 at most\)\.$/);
    assert.equal(h.sent.length, 0);
  });
}

test('deleting 100 brush strokes names their 100 linked fills in the same request', async () => {
  const pairs = Array.from({ length: 100 }, (_, i) => [item('fill-' + i, i, 0, { role: 'fill', owner: 'ribbon-' + i }), item('ribbon-' + i, i, 0, { role: 'ribbon' })]).flat();
  const h = await harness(pairs);
  h.root.selectedPaths = h.root.selectedPaths.filter((p) => p.data.nativeRole === 'ribbon');
  assert.equal(await Delete.removeSelection(h.root), 'applied', h.toasts.join('|'));
  assert.equal(h.sent.length, 1);
  assert.deepEqual(h.sent[0].payload.ops.map((step) => step.stableTarget.strokeId), Array.from({ length: 100 }, (_, i) => ['ribbon-' + i, 'fill-' + i]).flat());
});
