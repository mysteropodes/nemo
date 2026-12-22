'use strict';
// #2372 btn-ghost-select: "select the content of all keys" on a native object project. The real timeline.js selectGhostAll / clearGhostSelection, the real
// Select modules (select-canvas-intent, overlay, gesture, Transform nudge, Delete) and the real Labs / vector routes (contract-checked request bodies) run
// against a fake native owner that holds keyed records per layer and frame, answers the presented hit-test listing and the Ghost All ghosts view, and
// applies object.vector.batch requests (one revision and one history entry each). No legacy writer may be reached.
const test = require('node:test'), assert = require('node:assert/strict');
const fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const Intent = require('../src/js/adapters/select-canvas-intent.js');
const Overlay = require('../src/js/adapters/native-select-overlay.js');
const Gesture = require('../src/js/adapters/native-select-gesture.js');
const Transform = require('../src/js/adapters/native-selection-transform.js');
const Delete = require('../src/js/adapters/native-selection-delete.js');
const Align = require('../src/js/adapters/native-selection-align.js');
const Labs = require('../src/js/adapters/native-object-labs.js');
const Vector = require('../src/js/adapters/native-object-vector.js');
const Ghost = require('../src/js/adapters/native-ghost-select.js');
const Select = require('../src/js/adapters/i18n-native-select.js');
const Paper = require('./helpers/native-import-paper.cjs');

const TIMELINE = fs.readFileSync(path.join(__dirname, '..', 'src', 'js', 'timeline.js'), 'utf8');
const UNRESOLVED = 'Some items on other keys cannot be edited together on native projects yet.';
const SPANS = 'This edit is not available for a selection that spans several keys on native projects yet.';
const LAYER = 'native-layer:1:0';
const tick = () => new Promise((done) => setImmediate(done));
const settle = async () => { for (let i = 0; i < 30; i++) await tick(); };
function el(tag) {
  return { tag, attrs: {}, style: {}, children: [], classList: { set: new Set(), add(c) { this.set.add(c); }, remove(c) { this.set.delete(c); }, contains(c) { return this.set.has(c); } },
    setAttribute(k, v) { this.attrs[k] = String(v); }, appendChild(c) { this.children.push(c); c.parentNode = this; return c; },
    remove() { if (this.parentNode) this.parentNode.children = this.parentNode.children.filter((c) => c !== this); } };
}
const line = (id, frame, pts, extra) => ({ id, frame, closed: false, role: 'plain', segments: pts, style: { fill: null, stroke: '#000000ff', width: 2, opacity: 1 }, ...extra });
const box = (id, frame, x, y, extra) => ({ id, frame, closed: true, role: 'plain', segments: [[x, y], [x + 10, y], [x + 10, y + 10], [x, y + 10]], style: { fill: '#ff0000ff', stroke: null, width: 0, opacity: 1 }, ...extra });
// Keys 0, 4 and 8. Key 0 is presented. A ribbon "r" with its linked fill "rf" exists on keys 0 and 4 (a copy key keeps the ids); key 8 holds new open strokes.
function records() {
  return [line('a', 0, [[0, 0], [20, 0]]), box('r', 0, 40, 40, { role: 'ribbon' }), box('rf', 0, 41, 41, { role: 'fill', owner: 'r' }),
    line('a', 4, [[0, 5], [20, 5]]), box('r', 4, 50, 50, { role: 'ribbon' }), box('rf', 4, 51, 51, { role: 'fill', owner: 'r' }),
    line('k8a', 8, [[100, 100], [120, 110]]), line('k8b', 8, [[100, 130], [130, 130]])];
}

function harness({ store = records(), keys = [0, 4, 8], frame = 0, native = true, appMode = 'anim2d', held = 'scene-root', row = {} } = {}) {
  const paper = Paper.load(), body = el('body'), toasts = [], sent = [], timers = [], legacy = [], nodes = { 'btn-ghost-all': el('button') };
  const pin = { instanceId: 'i', documentId: 'd', lifecycleGeneration: 1, contentRevision: 1, documentSnapshotId: 's1', canvasW: 400, canvasH: 400,
    layers: [Object.assign({ layerUid: LAYER, name: 'Ink' }, row)] };
  const history = { entries: 0 };
  const exposure = (f) => keys.filter((k) => k <= f).pop();
  const target = (r, k) => ({ contextId: 'scene-root', layerUid: LAYER, frameScope: { kind: 'authored', frame: k }, strokeId: r.id });
  const listed = (r) => {
    const xs = r.segments.map((s) => s[0]), ys = r.segments.map((s) => s[1]);
    return { stableTarget: target(r, r.frame), closed: r.closed, count: r.segments.length, role: r.role, owner: r.owner, brush: r.brush, group: r.group, style: r.style,
      bounds: [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)], matrix: [1, 0, 0, 1, 0, 0] };
  };
  const session = {
    info: () => pin, isActive: () => true, blocksLegacy: () => native, requestId: (label) => label + '-' + (sent.length + 1),
    readPresentedObjectSession: () => ({ presentation: { ...pin, frame: root.state.currentFrame } }),
    async readPresentedStrokes(selector, _pin, wanted) {
      const k = exposure(selector.frame);
      return { items: store.filter((r) => r.frame === k).map((r) => { const item = listed(r); return wanted(item) ? { ...item, segments: r.segments.map((s) => ({ point: s, handleIn: [0, 0], handleOut: [0, 0] })) } : item; }) };
    },
    async readGhosts(selector, p) {
      assert.deepEqual(Object.keys(selector).sort(), ['contextId', 'frame', 'from', 'ghostAll', 'layerUid', 'mode', 'nextOpacity', 'onion', 'previousOpacity', 'to'].sort());
      assert.equal(selector.ghostAll, true); assert.equal(selector.onion, false);
      const frames = keys.filter((k) => k !== selector.frame && store.some((r) => r.frame === k)).map((k) => ({ frame: k, kind: 'allKeys', opacity: 0.3, translation: [0, 0],
        paths: store.filter((r) => r.frame === k && !r.hidden).map((r) => ({ sourceId: r.id, closed: r.closed, segments: r.segments.map((s) => s.slice()) })) }));
      return { info: { ...p }, layerUid: selector.layerUid, frames };
    },
    runResourceCommand: (action) => action({
      async dispatch(request) {
        sent.push(JSON.parse(JSON.stringify(request)));
        const ops = request.payload.ops;
        ops.forEach((op) => {
          const t = op.stableTarget, at = op.frame === undefined ? t.frameScope.frame : op.frame;
          if (at !== t.frameScope.frame && !keys.includes(at)) { // a copy key at the held cell
            keys.push(at); keys.sort((x, y) => x - y);
            store.filter((r) => r.frame === t.frameScope.frame).forEach((r) => store.push({ ...JSON.parse(JSON.stringify(r)), frame: at }));
          }
          const hit = store.find((r) => r.frame === at && r.id === t.strokeId);
          assert.ok(hit, 'the step names a record of its own cell: ' + at + '/' + t.strokeId);
          if (op.op === 'delete') { store.splice(store.indexOf(hit), 1); return; }
          assert.equal(op.op, 'reshape');
          const m = op.matrix, mapped = (r) => { r.segments = r.segments.map(([x, y]) => [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]); };
          mapped(hit);
          store.filter((r) => r.frame === at && r.owner === hit.id).forEach(mapped); // the engine re-syncs a ribbon's linked fill
        });
        pin.contentRevision += 1; pin.documentSnapshotId = 's' + pin.contentRevision; history.entries += 1;
        const ids = ops.map((op) => op.stableTarget.strokeId);
        return { apiVersion: 2, requestId: request.requestId, instanceId: pin.instanceId, documentId: pin.documentId, contentRevision: pin.contentRevision, ok: true,
          result: { applied: true, historyEntriesAdded: 1, operation: 'batch', strokeId: ids[0], strokeIds: ids } };
      },
      async reconcile() {},
    }),
  };
  const throwing = (name) => () => { legacy.push(name); throw new Error(name + ' reached'); };
  const root = {
    paper, Path: paper.Path, Point: paper.Point, Matrix: paper.Matrix, console,
    state: { tool: 'brush', appMode, currentFrame: frame, activeLayerIdx: 0, ghostAllFrames: false, selectedStrokeIndices: [], selRotAccum: 0, xformAnchorKey: 'mc' },
    selectedPaths: [], updateUI() {}, SMEngineBridge: { renderNow() {} }, showToast: (t) => toasts.push(t), renderOS() {},
    SM: { t: (k) => k, setTool: (t) => { root.state.tool = t; } },
    setTimeout: (fn) => { timers.push(fn); return timers.length; }, clearTimeout: (id) => { timers[id - 1] = null; },
    document: { body, getElementById: (id) => nodes[id] || (id === 'drawing-canvas' ? { getBoundingClientRect: () => ({ left: 0, top: 0, width: 400, height: 400 }) } : null),
      createElementNS: (_n, tag) => el(tag), addEventListener() {}, removeEventListener() {} },
    requestAnimationFrame: () => {}, pushUndo: throwing('pushUndo'), desP: throwing('desP'), saveActiveLayerFrame: throwing('saveActiveLayerFrame'),
    NemoNativeObjectProject: { desktop: () => session, selectLayerUI: () => true },
    NemoNativeComponentContext: { contextId: () => held, layers: () => null },
    NemoNativeViewportUnderlay: { canvasMapping: { point: (e) => ({ x: e.clientX, y: e.clientY }), transform: () => [1, 0, 0, 1, 0, 0] } },
    NemoSelectCanvasIntent: Intent, NemoNativeSelectOverlay: Overlay, NemoNativeSelectGesture: Gesture, NemoNativeSelectionTransform: Transform,
    NemoNativeSelectionDelete: Delete, NemoNativeObjectLabs: Labs, NemoNativeObjectVector: Vector, NemoNativeGhostSelect: Ghost };
  root.window = root;
  // The real timeline.js selectGhostAll and clearGhostSelection, in a sandbox standing in for the globals they read.
  const src = TIMELINE.slice(TIMELINE.indexOf('var _ghostProxyActive=false;'), TIMELINE.indexOf('// Held frame (2026-09 QA sweep)'));
  const sandbox = { window: root, state: root.state, document: root.document, showToast: root.showToast, SM: root.SM, userLayers: [{ children: [] }], pushUndo: root.pushUndo,
    desP: root.desP, saveActiveLayerFrame: root.saveActiveLayerFrame, renderOS: throwing('renderOS'), renderArcs: throwing('renderArcs'), updateUI: () => {},
    loadFrame: throwing('loadFrame'), clearSel: throwing('clearSel'), Path: function () {}, isSelectablePathChild: () => true, getSI: () => 0 };
  Object.defineProperty(sandbox, 'selectedPaths', { get: () => root.selectedPaths, set: (v) => { root.selectedPaths = v; } });
  vm.createContext(sandbox);
  vm.runInContext(src + '\nthis.selectGhostAll=selectGhostAll;this.clearGhostSelection=clearGhostSelection;', sandbox);
  return {
    root, toasts, sent, store, keys, legacy, history, timers, pin, nodes, sandbox,
    async select() { sandbox.selectGhostAll(); await settle(); },
    keysOf: () => root.selectedPaths.map((p) => (p.data.nativeGhostFrame === undefined ? 'c' : p.data.nativeGhostFrame) + ':' + p.data.strokeId),
    at: (id, f) => store.find((r) => r.id === id && r.frame === f),
    fire: async () => { timers.splice(0).filter(Boolean).forEach((fn) => fn()); await settle(); },
  };
}

test('the real selectGhostAll on native turns Ghost All on, switches to Select and selects every key\'s content from the native reads, no legacy writer', async () => {
  const h = harness();
  await h.select();
  assert.equal(h.root.state.ghostAllFrames, true, 'Ghost All self-enables (baseline)');
  assert.ok(h.nodes['btn-ghost-all'].classList.contains('active'));
  assert.equal(h.root.state.tool, 'select');
  assert.deepEqual(h.keysOf(), ['c:a', 'c:r', '4:a', '4:r', '8:k8a', '8:k8b'], 'a linked fill follows its ribbon on every key; the current key is not repeated');
  const ghost = h.root.selectedPaths.find((p) => p.data.nativeGhostFrame === 4 && p.data.strokeId === 'r');
  assert.deepEqual(ghost.data.nativeStableTarget, { contextId: 'scene-root', layerUid: LAYER, frameScope: { kind: 'authored', frame: 4 }, strokeId: 'r' });
  assert.equal(ghost.data.nativeRole, 'ribbon', 'the role comes from the listing of the same id');
  assert.deepEqual(ghost.data.linkedFill, { data: { strokeId: 'rf' } });
  assert.equal(h.root.selectedPaths.find((p) => p.data.strokeId === 'k8a').data.nativeRole, 'plain', 'an open path is a plain stroke');
  assert.deepEqual([ghost.bounds.x, ghost.bounds.y, ghost.bounds.width], [50, 50, 10], 'drawn where the key holds it');
  assert.deepEqual(h.toasts, ['4 element(s) on 2 keyframe(s) — move/transform together'], 'the baseline count toast (its i18n keys; English when the table lacks them)');
  assert.deepEqual(h.legacy, []);
  assert.deepEqual(h.sent, [], 'selecting writes nothing');
  assert.equal(h.root.NemoNativeSelectOverlay.selectionContext(h.root), Intent.pickContext(h.root), 'the overlay draws it');
});

test('an arrow-key nudge moves the content of every key as ONE native batch naming each cell, then the multi-key selection is read again', async () => {
  const h = harness();
  await h.select();
  await Transform.nudge(h.root, 3, 0, { repeat: false });
  await settle();
  assert.equal(h.sent.length, 1, 'one request');
  assert.equal(h.history.entries, 1, 'one undo step');
  const ops = h.sent[0].payload.ops;
  assert.equal(h.sent[0].payload.command, 'object.vector.batch');
  assert.deepEqual(ops.map((o) => [o.op, o.stableTarget.frameScope.frame, o.frame, o.stableTarget.strokeId]),
    [['reshape', 0, 0, 'a'], ['reshape', 0, 0, 'r'], ['reshape', 4, 4, 'a'], ['reshape', 4, 4, 'r'], ['reshape', 8, 8, 'k8a'], ['reshape', 8, 8, 'k8b']]);
  ops.forEach((o) => assert.deepEqual(o.matrix, [1, 0, 0, 1, 3, 0]));
  assert.deepEqual(h.at('a', 4).segments, [[3, 5], [23, 5]]);
  assert.deepEqual(h.at('k8b', 8).segments, [[103, 130], [133, 130]]);
  assert.deepEqual(h.at('rf', 4).segments[0], [54, 51], 'the linked fill went with its ribbon (named once)');
  assert.deepEqual(h.keysOf(), ['c:a', 'c:r', '4:a', '4:r', '8:k8a', '8:k8b'], 'the selection still spans the keys');
  assert.equal(h.root.selectedPaths.find((p) => p.data.strokeId === 'k8a').bounds.x, 103, 'read again at the new geometry');
  assert.deepEqual(h.legacy, []);
  // A second press is a second batch and a second undo step.
  await Transform.nudge(h.root, 0, -2, { repeat: false }); await settle();
  assert.equal(h.history.entries, 2);
  assert.deepEqual(h.at('a', 8), undefined);
  assert.deepEqual(h.at('k8a', 8).segments[0], [103, 98]);
});

test('a canvas drag of a handle scales every key in one batch (the real gesture route delegates to the multi-key commit)', async () => {
  const h = harness();
  await h.select();
  const sel = h.root.selectedPaths.slice(), shown = Intent.presentedState(h.root);
  const status = await Gesture.commitMatrix(h.root, sel, [2, 0, 0, 2, 0, 0], { pin: shown.pin, stale: () => false });
  assert.equal(status, 'applied');
  assert.equal(h.sent.length, 1);
  assert.deepEqual(h.at('k8a', 8).segments, [[200, 200], [240, 220]]);
  assert.deepEqual(h.at('a', 0).segments, [[0, 0], [40, 0]]);
});

test('Align on a selection spanning keys moves each copy-key twin by its OWN delta (a copied key keeps the stroke ids)', async () => {
  const h = harness();
  await h.select();
  assert.ok(h.keysOf().includes('c:a') && h.keysOf().includes('4:a'), 'stroke "a" is selected on key 0 and on its copy, key 4');
  const status = await Align.align(h.root, 'top');
  assert.equal(status, 'applied');
  assert.equal(h.sent.length, 1, 'one request');
  assert.equal(h.history.entries, 1, 'one undo step');
  assert.deepEqual(h.at('a', 0).segments, [[0, 0], [20, 0]], 'the current "a" is already at the top and stays');
  assert.deepEqual(h.at('a', 4).segments, [[0, 0], [20, 0]], 'its twin on key 4 moves up by its own 5');
  assert.deepEqual(h.at('r', 0).segments[0], [40, 0]);
  assert.deepEqual(h.at('r', 4).segments[0], [50, 0], 'the ribbon twins move by 40 and 50, not one shared delta');
  assert.deepEqual(h.at('k8b', 8).segments, [[100, 0], [130, 0]]);
  const ops = h.sent[0].payload.ops.map((o) => [o.frame, o.stableTarget.strokeId, o.matrix[5]]);
  assert.deepEqual(ops, [[0, 'r', -40], [4, 'a', -5], [4, 'r', -50], [8, 'k8a', -100], [8, 'k8b', -130]]);
  assert.deepEqual(h.legacy, []);
});

test('Delete removes the selection from every key as ONE batch, each record with its linked fill in its own cell', async () => {
  const h = harness();
  await h.select();
  const e = { key: 'Delete', target: {}, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, stopImmediatePropagation() {} };
  assert.equal(await Delete.key(h.root, e), 'applied');
  assert.equal(h.sent.length, 1);
  assert.equal(h.history.entries, 1);
  assert.deepEqual(h.sent[0].payload.ops.map((o) => [o.op, o.stableTarget.frameScope.frame, o.stableTarget.strokeId]),
    [['delete', 0, 'a'], ['delete', 0, 'r'], ['delete', 0, 'rf'], ['delete', 4, 'a'], ['delete', 4, 'r'], ['delete', 4, 'rf'], ['delete', 8, 'k8a'], ['delete', 8, 'k8b']]);
  assert.deepEqual(h.store, [], 'nothing left on any key');
  assert.deepEqual(h.root.selectedPaths, []);
  assert.deepEqual(h.legacy, []);
});

test('a closed record never listed on the current key is shown but unresolved: transform and Delete refuse before any write', async () => {
  const store = records().concat([box('mystery', 8, 200, 200)]);
  const h = harness({ store });
  await h.select();
  assert.equal(h.root.selectedPaths.find((p) => p.data.strokeId === 'mystery').data.nativeRole, 'unresolved');
  h.toasts.length = 0;
  assert.equal((await Transform.nudge(h.root, 1, 0, {})).status, 'refused');
  const e = { key: 'Backspace', target: {}, defaultPrevented: false, preventDefault() {}, stopImmediatePropagation() {} };
  assert.equal(await Delete.key(h.root, e), 'refused');
  assert.deepEqual(h.toasts, [UNRESOLVED, UNRESOLVED]);
  assert.deepEqual(h.sent, [], 'nothing half applied');
  // A texture dab whose anchor is hidden on its key names nothing editable either.
  const tex = records().concat([box('anc', 0, 300, 300, { role: 'brush', brush: 'anchor', group: 'g1' }), box('dab', 0, 301, 301, { role: 'brush', brush: 'copy', group: 'g1' }),
    box('anc', 4, 300, 300, { role: 'brush', brush: 'anchor', group: 'g1', hidden: true }), box('dab', 4, 301, 301, { role: 'brush', brush: 'copy', group: 'g1' })]);
  const t = harness({ store: tex });
  await t.select();
  assert.equal(t.root.selectedPaths.find((p) => p.data.nativeGhostFrame === 4 && p.data.strokeId === 'dab').data.nativeRole, 'unresolved');
  assert.ok(!t.keysOf().includes('c:dab'), 'on the current key a dab follows its anchor');
});

test('while the multi-key selection is live, a Labs batch that does not name each cell (restyle, order, smooth...) is refused with one sentence', async () => {
  const h = harness();
  await h.select();
  const route = Labs.desktop(h.root), sel = h.root.selectedPaths;
  const steps = sel.map((p) => ({ restyle: { stableTarget: p.data.nativeStableTarget, style: { opacity: 0.5 } } }));
  const out = await route.batchStrokes(LAYER, 0, steps, { skipUnavailable: true, select: true });
  assert.deepEqual(out, { status: 'unavailable', reason: 'multi_frame_selection' });
  assert.deepEqual(h.sent, []);
  h.toasts.length = 0; await h.fire();
  assert.deepEqual(h.toasts, [SPANS], 'said after the caller\'s own failure notice');
  // Once the selection is no longer live (another tool), the route is the ordinary one again.
  h.root.state.tool = 'brush';
  const ok = await route.batchStrokes(LAYER, 0, [{ reshape: { stableTarget: sel[0].data.nativeStableTarget, matrix: [1, 0, 0, 1, 1, 0] } }], { select: true });
  assert.equal(ok.status, 'applied');
  assert.equal(h.sent.length, 1);
});

test('typed refusals: Motion, an entered component, a component layer, a locked layer; a legacy project keeps the baseline path', async () => {
  const motion = harness({ appMode: 'motion' });
  await motion.select();
  assert.deepEqual(motion.toasts, ['Selecting the content of all keys is not available in Motion on native projects yet.']);
  assert.equal(motion.root.state.ghostAllFrames, false);
  const inside = harness({ held: 'component:7' });
  await inside.select();
  assert.deepEqual(inside.toasts, ['Selecting the content of all keys is not available inside a component yet.']);
  const comp = harness({ row: { kind: 'component', componentId: 'c1' } });
  await comp.select();
  assert.deepEqual(comp.toasts, ['hsGhostAllNotOnComponent'], 'the baseline sentence');
  assert.equal(comp.root.state.ghostAllFrames, false, 'refused before Ghost All changes, as the baseline');
  const locked = harness({ row: { locked: true } });
  await locked.select();
  assert.deepEqual(locked.toasts, ['Show and unlock the layer to select the content of its keys.']);
  for (const h of [motion, inside, comp, locked]) { assert.deepEqual(h.root.selectedPaths, []); assert.deepEqual(h.sent, []); assert.deepEqual(h.legacy, []); }
  const legacy = harness({ native: false });
  assert.equal(Ghost.handle(legacy.root), false);
  legacy.root.state.layers = [{ symbolId: null, frames: [{}, { isKeyframe: true, strokes: [{}] }] }];
  assert.throws(() => legacy.sandbox.selectGhostAll(), /renderOS reached/, 'the baseline path starts');
});

test('turning Ghost All off (the real clearGhostSelection) drops the other keys from the selection and keeps the current key\'s', async () => {
  const h = harness();
  await h.select();
  h.sandbox.clearGhostSelection();
  assert.deepEqual(h.keysOf(), ['c:a', 'c:r']);
  assert.deepEqual(h.legacy, []);
});

test('on a held frame the current content is keyed with a copy and the key it inherits from moves too, still one batch', async () => {
  const h = harness({ frame: 2 });
  await h.select();
  assert.deepEqual(h.keysOf(), ['c:a', 'c:r', '0:a', '0:r', '4:a', '4:r', '8:k8a', '8:k8b'], 'the held frame shows key 0, which is also one of the keys');
  await Transform.nudge(h.root, 1, 1, {}); await settle();
  assert.equal(h.sent.length, 1);
  assert.equal(h.sent[0].payload.keyframe, 'copy', 'Animation 2D keys the held cell with a copy (baseline ensureKeyframe)');
  assert.deepEqual(h.at('a', 2).segments[0], [1, 1]);
  assert.deepEqual(h.at('a', 0).segments[0], [1, 1]);
  assert.deepEqual(h.at('a', 4).segments[0], [1, 6]);
});

test('a document that moved on after the selection writes nothing', async () => {
  const h = harness();
  await h.select();
  const sel = h.root.selectedPaths.slice(), shown = Intent.presentedState(h.root);
  h.at('k8b', 8).frame = 9; // the record left its key
  h.toasts.length = 0;
  assert.equal(await Ghost.commitMatrix(h.root, sel, [1, 0, 0, 1, 1, 0], { pin: shown.pin }), 'stale');
  assert.deepEqual(h.sent, []);
  assert.equal(h.toasts.length, 1);
  // Too many items is refused before any read.
  const many = Array.from({ length: 16385 }, (_, i) => ({ data: { strokeId: 'x' + i, nativeGhostFrame: 4, nativeRole: 'plain' } }));
  assert.equal(await Ghost.commitMatrix(h.root, many, [1, 0, 0, 1, 1, 0], {}), 'refused');
  assert.deepEqual(h.sent, []);
});

test('the new sentences have French, Japanese and Spanish rows', () => {
  for (const s of [UNRESOLVED, SPANS, 'Selecting the content of all keys is not available in Motion on native projects yet.', 'Selecting the content of all keys is not available inside a component yet.',
    'Could not read the keys of this layer just now — try again.', 'Show and unlock the layer to select the content of its keys.']) {
    for (const lang of ['fr', 'ja', 'es']) assert.ok(Select[lang][s] && Select[lang][s] !== s, lang + ': ' + s);
  }
  assert.match(Select.fr[UNRESOLVED], /clés/);
  // Through the module's own say(): a table that has the row answers it.
  const toasts = [];
  const root = { SM: { t: (k) => Select.fr[k] || k }, showToast: (t) => toasts.push(t), state: { appMode: 'motion' }, NemoSelectCanvasIntent: { objectProject: () => ({}) } };
  Ghost.select(root);
  assert.deepEqual(toasts, [Select.fr['Selecting the content of all keys is not available in Motion on native projects yet.']]);
});
