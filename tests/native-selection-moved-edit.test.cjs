'use strict';
// An edit made right after a drag, while the moved shapes are still being read back. The baseline moves the items themselves, so an arrow key, a colour,
// a gradient or a shape setting applies at once to what was dropped. Natively an arrow key is read again before it is written; the others use what the
// records say (their key, style, gradient ends), so they wait for the read. The engine here keys the held frame with the move, and carries the gradient.
const test = require('node:test'), assert = require('node:assert/strict');
const Intent = require('../src/js/adapters/select-canvas-intent.js');
const Overlay = require('../src/js/adapters/native-select-overlay.js');
const Gesture = require('../src/js/adapters/native-select-gesture.js');
const Transform = require('../src/js/adapters/native-selection-transform.js');
const Style = require('../src/js/adapters/native-selection-style.js');
const Steps = require('../src/js/adapters/native-selection-steps.js');
const Gradient = require('../src/js/adapters/native-fill-gradient.js');
const Parametric = require('../src/js/adapters/native-parametric-panel.js');
const TextProps = require('../src/js/adapters/native-text-props-panel.js');
const Skew = require('../src/js/adapters/native-select-skew.js');
const Paper = require('./helpers/native-import-paper.cjs');

const el = (tag) => ({ tag, attrs: {}, style: {}, children: [], setAttribute(k, v) { this.attrs[k] = String(v); }, appendChild(c) { this.children.push(c); c.parentNode = this; return c; },
  remove() { if (this.parentNode) this.parentNode.children = this.parentNode.children.filter((c) => c !== this); } });
const seg = (x, y) => ({ point: [x, y], handleIn: [0, 0], handleOut: [0, 0] });
const quad = (id, x0, y0, x1, y1, extra) => ({ stableTarget: { contextId: 'scene-root', layerUid: 'L', frameScope: { kind: 'authored', frame: 0 }, strokeId: id },
  closed: true, count: 4, role: 'plain', filled: true, bounds: [x0, y0, x1, y1], matrix: [1, 0, 0, 1, 0, 0], segments: [seg(x0, y0), seg(x1, y0), seg(x1, y1), seg(x0, y1)],
  style: { fill: '#112233', stroke: '#445566', width: 4, opacity: 1 }, ...extra });
const RAMP = () => ({ kind: 'linear', from: [20, 70], to: [120, 70], stops: [{ offset: 0, color: '#ff0000ff' }, { offset: 1, color: '#0000ffff' }] });
const tick = () => new Promise((done) => setTimeout(done, 0));
const settle = async () => { for (let i = 0; i < 12; i++) await tick(); };
const until = async (done) => { for (let i = 0; i < 200 && !done(); i++) await tick(); };

function harness(item, options = {}) {
  const paper = Paper.load(), body = el('body'), toasts = [], batches = [], edits = [], timers = [], waits = [], store = [item, quad('B', 150, 150, 190, 190)];
  let pin = { instanceId: 'i', documentId: 'd', lifecycleGeneration: 1, contentRevision: 1, documentSnapshotId: 's1', canvasW: 200, canvasH: 200, layers: [{ layerUid: 'L' }] };
  const h = { toasts, batches, edits, store, closed: false, broken: false };
  const next = () => { pin = { ...pin, contentRevision: pin.contentRevision + 1, documentSnapshotId: 's' + (pin.contentRevision + 1) }; return { status: 'applied' }; };
  const session = { info: () => pin, isActive: () => true, blocksLegacy: () => true, readPresentedObjectSession: () => ({ presentation: { ...pin, frame: 7 } }),
    async readPresentedStrokes(_selector, _pin, wanted) {
      if (h.closed) await new Promise((done) => waits.push(done));
      if (h.broken) throw new Error('unreadable');
      return { items: JSON.parse(JSON.stringify(store)).map(({ segments, ...rest }) => (wanted(rest) ? { ...rest, segments } : rest)) };
    } };
  const reshape = (step) => {
    const it = store.find((i) => i.stableTarget.strokeId === step.stableTarget.strokeId), m = step.matrix, at = (q) => [m[0] * q[0] + m[2] * q[1] + m[4], m[1] * q[0] + m[3] * q[1] + m[5]], g = it.style.fillGradient;
    it.segments = it.segments.map((q) => ({ ...q, point: at(q.point) })); it.bounds = [...at(it.bounds.slice(0, 2)), ...at(it.bounds.slice(2))];
    if (g) { g.from = at(g.from); g.to = at(g.to); }
    it.stableTarget = { ...it.stableTarget, frameScope: { kind: 'authored', frame: 7 } }; // the frame held the key of frame 0: the edit gives it its own
  };
  const root = h.root = { paper, Path: paper.Path, Point: paper.Point, Matrix: paper.Matrix,
    state: { tool: 'select', appMode: 'anim2d', currentFrame: 7, activeLayerIdx: 0, layers: [{ layerUid: 'L' }], selectedStrokeIndices: [], selRotAccum: 0 },
    selectedPaths: [], updateUI() {}, SMEngineBridge: { renderNow() {} }, showToast: (t) => toasts.push(t), requestAnimationFrame() {},
    setTimeout: (fn, ms) => { if (ms === 120) return setTimeout(fn, 0); timers.push(fn); return timers.length; }, clearTimeout: (id) => { timers[id - 1] = null; },
    document: { body, getElementById: () => ({ getBoundingClientRect: () => ({ left: 0, top: 0, width: 200, height: 200 }) }), createElementNS: (_n, tag) => el(tag), addEventListener() {}, removeEventListener() {} },
    NemoNativeObjectProject: { desktop: () => session, selectLayerUI: () => true },
    NemoNativeViewportUnderlay: { canvasMapping: { point: (e) => ({ x: e.clientX, y: e.clientY }), transform: () => [1, 0, 0, 1, 0, 0] } },
    NemoNativeObjectLabs: { desktop: () => ({ batchStrokes: async (layerUid, frame, steps) => {
      batches.push(JSON.parse(JSON.stringify({ frame, steps })));
      const n = batches.length;
      if (options.sending) await options.sending(n);
      if (options.refuse === n) return { status: 'invalid' };
      steps.forEach((s) => (s.reshape ? reshape(s.reshape) : Object.assign(store.find((i) => i.stableTarget.strokeId === s.restyle.stableTarget.strokeId).style, s.restyle.style)));
      if (n === (options.moves || 1) && !options.open) h.closed = true; // from the move on, every read waits for open()
      return next();
    } }) },
    NemoNativeObjectVector: { desktop: () => ({ setParametric: async (at, value) => { edits.push({ at, value }); return next(); }, convertParametric: async (at) => { edits.push({ at }); return next(); } }) },
    NemoNativeTextRead: { create: () => ({ readBlock: async () => ({ block: { text: 'a', size: 20 } }) }) },
    NemoNativeObjectTextLayout: { desktop: () => ({ editBlock: async (at, value) => { edits.push({ at, value }); next(); return { applied: true }; } }) },
    NemoSelectCanvasIntent: Intent, NemoNativeSelectOverlay: Overlay, NemoNativeSelectGesture: Gesture, NemoNativeSelectionTransform: Transform, NemoNativeSelectionStyle: Style,
    NemoNativeSelectionSteps: Steps, NemoNativeFillGradient: Gradient };
  Object.assign(h, {
    pick: async (id) => { root.selectedPaths = (await Intent.layerPaths(root, (i) => i.stableTarget.strokeId === id, false, 0)).paths; Overlay.show(root); return root.selectedPaths; },
    // What the release of a drag by (30, 15) does; the shapes it moved are then being read back until open().
    async drag() { await h.pick('A'); const end = h.move(30, 15); await until(() => waits.length); assert.equal(waits.length > 0, true, 'being read back'); return { end }; },
    move: (dx, dy) => Gesture.commitMatrix(root, root.selectedPaths, [1, 0, 0, 1, dx, dy], { pin }),
    open() { h.closed = false; waits.splice(0).forEach((done) => done()); },
    quiet: async () => { await settle(); timers.splice(0).filter(Boolean).forEach((fn) => fn()); await settle(); }, // the style edits commit when they stop
    ids: () => root.selectedPaths.map((p) => p.data.strokeId), gizmo: () => { const svg = body.children.filter((c) => c.tag === 'svg').pop(); return !!svg && svg.children.some((c) => c.tag === 'line'); },
    points: () => store[0].segments.map((q) => q.point) });
  return h;
}
const A = (extra) => quad('A', 20, 20, 120, 120, extra);
// The selection is the moved shape as native has it, and nobody was told anything.
const kept = (h) => { assert.deepEqual(h.ids(), ['A']); assert.deepEqual(h.toasts, []); assert.notEqual(Overlay.selectionContext(h.root), null); assert.equal(Overlay.settled(h.root), null); assert.equal(h.root.selectedPaths[0].data.nativeStableTarget.frameScope.frame, 7); };

test('an arrow key right after a drag moves the shape once, from where it was dropped, and keeps the selection', async () => {
  const h = harness(A()), { end } = await h.drag();
  const key = Transform.nudge(h.root, 1, 0); await settle();
  assert.deepEqual(h.ids(), ['A']); assert.deepEqual(h.toasts, []);
  h.open(); await end; assert.deepEqual(await key, { status: 'applied' }); await settle();
  assert.equal(h.batches.length, 2); assert.deepEqual(h.batches[1].steps[0].reshape.matrix, [1, 0, 0, 1, 1, 0]);
  assert.deepEqual(h.points(), [[51, 35], [151, 35], [151, 135], [51, 135]]); assert.equal(h.root.selectedPaths[0].bounds.x, 51); kept(h);
});
test('a typed X and a flip right after a drag start from where the shape was dropped', async () => {
  let h = harness(A()), { end } = await h.drag();
  const typed = Transform.edit(h.root, { field: 'x', value: 60, read: () => ({ bounds: h.root.selectedPaths[0].bounds, anchor: { x: 0, y: 0 } }) });
  h.open(); await end; await h.quiet(); assert.deepEqual(await typed, { status: 'applied' }); assert.equal(h.points()[0][0], 60);
  h = harness(A()); ({ end } = await h.drag());
  const flip = Transform.flip(h.root, 'h'); await settle(); h.open(); await end; assert.deepEqual(await flip, { status: 'applied' });
  assert.deepEqual(h.points()[0], [150, 35], 'about its own centre');
});
test('a colour and a width set right after a drag are ONE restyle of the moved shape, in the key it now has, and leave its place alone', async () => {
  const h = harness(A()), { end } = await h.drag();
  const fill = Style.apply(h.root, { fill: '#00ff00' }), width = Style.apply(h.root, { width: 9 }); await h.quiet();
  assert.equal(h.batches.length, 1, 'nothing is sent from what the shape was before the move'); assert.deepEqual(h.toasts, []); assert.deepEqual(h.ids(), ['A']);
  h.open(); await end; await h.quiet();
  assert.deepEqual([await fill, await width], [{ status: 'applied' }, { status: 'applied' }]);
  assert.equal(h.batches.length, 2); assert.deepEqual(Object.keys(h.batches[1].steps[0]), ['restyle']);
  assert.equal(h.batches[1].steps[0].restyle.stableTarget.frameScope.frame, 7); assert.equal(h.store[0].style.fill, '#00ff00'); assert.equal(h.store[0].style.width, 9);
  assert.deepEqual(h.points()[0], [50, 35]); kept(h);
});
test('a colour set while the drag is still being sent waits for it too', async () => {
  let sent = null; const h = harness(A(), { open: true, sending: (n) => (n === 1 ? new Promise((done) => { sent = done; }) : null) });
  await h.pick('A'); const end = h.move(30, 15); await until(() => sent);
  const fill = Style.apply(h.root, { fill: '#00ff00' }); await h.quiet();
  assert.equal(h.batches.length, 1); sent(); await end; await h.quiet();
  assert.deepEqual(await fill, { status: 'applied' }); assert.equal(h.batches[1].steps[0].restyle.stableTarget.frameScope.frame, 7); assert.deepEqual(h.points()[0], [50, 35]); kept(h);
});
test('a colour set right after a drag is not given to a shape picked meanwhile', async () => {
  const h = harness(A()), { end } = await h.drag();
  const fill = Style.apply(h.root, { fill: '#00ff00' }); h.closed = false; const picked = await h.pick('B'); h.open(); await end; await h.quiet();
  assert.equal((await fill).status, 'stale'); assert.equal(h.batches.length, 1); assert.equal(h.root.selectedPaths, picked); assert.deepEqual(h.toasts, ['The selection changed — nothing was restyled.']);
});
test('a gradient changed right after a drag keeps the ends the move gave it; its handles come back with the read', async () => {
  const h = harness(A({ style: { fill: '#ff0000ff', width: 4, opacity: 1, fillGradient: RAMP() } })), { end } = await h.drag();
  assert.equal(h.gizmo(), false, 'no handle where the shape was');
  const kind = Gradient.kind(h.root, 'radial'); await h.quiet(); assert.equal(h.batches.length, 1);
  h.open(); await end; await settle(); assert.equal(h.gizmo(), true); await h.quiet();
  assert.deepEqual(await kind, { status: 'applied' });
  const g = h.batches[1].steps[0].restyle.style.fillGradient; assert.deepEqual([g.kind, g.from, g.to], ['radial', [50, 85], [150, 85]]); kept(h);
  const plain = harness(A()), first = await plain.drag(), on = Gradient.toggle(plain.root, true); await plain.quiet();
  plain.open(); await first.end; await plain.quiet(); assert.deepEqual(await on, { status: 'applied' });
  const made = plain.batches[1].steps[0].restyle.style.fillGradient; assert.equal((made.from[0] + made.to[0]) / 2, 100, 'the default one is centred on the moved shape'); assert.equal(made.from[1], 85);
});
test('a shape setting, a conversion and a text setting right after a drag are written in the key the shape now has', async () => {
  const run = async (item, edit) => { const h = harness(item), { end } = await h.drag(), done = edit(h.root); await settle(); assert.deepEqual(h.edits, []); assert.deepEqual(h.toasts, []);
    h.open(); await end; const r = await done; await settle(); assert.equal(r.status, 'applied'); assert.equal(h.edits.length, 1); kept(h); return h.edits[0]; };
  assert.equal((await run(A({ paramShape: { kind: 'rect', tl: 0, tr: 0, br: 0, bl: 0 } }), (root) => Parametric.edit(root, 'tl', '5'))).at.frame, 7);
  assert.equal((await run(A(), (root) => Parametric.convert(root, root.selectedPaths[0]))).at.frame, 7);
  assert.equal((await run(A({ role: 'text' }), (root) => TextProps.edit(root, 'size', '30'))).at.frameScope.frame, 7);
});
test('two shape settings or two text settings queued right after a drag are not written to a shape picked meanwhile', async () => {
  for (const [extra, edit] of [[{ paramShape: { kind: 'rect', tl: 0, tr: 0, br: 0, bl: 0 } }, (root, n) => Parametric.edit(root, n ? 'tr' : 'tl', n ? '8' : '12')], [{ role: 'text' }, (root, n) => TextProps.edit(root, 'size', n ? '40' : '30')]]) {
    const h = harness(A(extra)); Object.assign(h.store[1], JSON.parse(JSON.stringify(extra)));
    const { end } = await h.drag(), done = [edit(h.root, 0), edit(h.root, 1)]; await settle();
    h.closed = false; const picked = await h.pick('B'); h.open(); await end;
    assert.deepEqual((await Promise.all(done)).map((r) => r.status), ['unavailable', 'unavailable']); assert.deepEqual(h.edits, [], 'nothing is written to B'); assert.equal(h.root.selectedPaths, picked); assert.equal(h.toasts.length, 2);
    await h.pick('A'); const both = [edit(h.root, 0), edit(h.root, 1)]; assert.deepEqual((await Promise.all(both)).map((r) => r.status), ['applied', 'applied'], 'both are written when nothing else is picked');
    assert.deepEqual(h.edits.map((e) => e.at.strokeId), ['A', 'A']);
  }
});
test('a second edit waiting for the first is not made on a shape picked, or a frame shown, meanwhile: arrow, X, flip and colour', async () => {
  const x = (root) => Transform.edit(root, { field: 'x', value: 60, read: () => ({ bounds: root.selectedPaths[0].bounds, anchor: { x: 0, y: 0 } }) });
  for (const edit of [(root) => Transform.nudge(root, 1, 0), (root) => Transform.flip(root, 'h'), x, (root) => Style.apply(root, { fill: '#00ff00' }), (root) => Style.applyRecolor(root, '#112233', '#00ff00')]) {
    let sent = null; const h = harness(A(), { open: true, sending: (n) => (n === 1 ? new Promise((done) => { sent = done; }) : null) }); await h.pick('A');
    const styled = /Style/.test(String(edit)), first = styled ? Style.apply(h.root, { width: 9 }) : Transform.nudge(h.root, 5, 0); if (styled) Style.flush(h.root); await until(() => sent);
    const second = edit(h.root), picked = await h.pick('B'); sent(); await first; await h.quiet();
    assert.equal((await second).status, 'stale'); assert.equal(h.batches.length, 1); assert.equal(h.root.selectedPaths, picked); assert.match(h.toasts[0], /^The selection changed — nothing was /);
  }
  let sent = null; const h = harness(A(), { open: true, sending: (n) => (n === 1 ? new Promise((done) => { sent = done; }) : null) }); await h.pick('A');
  const first = Transform.nudge(h.root, 5, 0); await until(() => sent); const second = Transform.nudge(h.root, 1, 0);
  h.root.state.currentFrame = 8; await h.pick('A'); sent(); await first; assert.equal((await second).status, 'stale'); assert.equal(h.batches.length, 1);
});
test('a colour dragged in the Selected Colors panel right after a drag is ONE restyle, as at any other time', async () => {
  const h = harness(A()), { end } = await h.drag(), colours = ['#112233', '#113333', '#114433', '#115533', '#116633', '#117733', '#118833'];
  const done = colours.slice(1).map((to, i) => Style.applyRecolor(h.root, colours[i], to)); await settle(); h.open(); await end; await h.quiet();
  assert.deepEqual((await Promise.all(done)).map((r) => r.status), Array(6).fill('applied')); assert.equal(h.batches.length, 2); assert.equal(h.store[0].style.fill, '#118833'); kept(h);
});
test('of two colour edits made before a drag, the second waits for the moved shape as well', async () => {
  const h = harness(A(), { moves: 2 }); await h.pick('A');
  const fill = Style.apply(h.root, { fill: '#00ff00' }), stroke = Style.applyRecolor(h.root, '#445566', '#0000ff'); await settle(); // two edits: the first is sent at once, the second when it stops
  assert.deepEqual(await fill, { status: 'applied' }); const end = h.move(30, 15); await until(() => h.closed); await settle();
  await h.quiet(); assert.equal(h.batches.length, 2); assert.deepEqual(h.ids(), ['A']);
  h.open(); await end; await h.quiet();
  assert.deepEqual(await stroke, { status: 'applied' }); assert.equal(h.batches[2].steps[0].restyle.stableTarget.frameScope.frame, 7); assert.equal(h.store[0].style.stroke, '#0000ff'); kept(h);
});
test('a move that could not be read back is read by the one after it, also when that one is refused; an edit waits until then', async () => {
  let sent = null; const h = harness(A(), { refuse: 2, sending: (n) => (n === 2 ? new Promise((done) => { sent = done; }) : null) }); await h.pick('A');
  const first = Transform.nudge(h.root, 30, 15); await until(() => h.closed); await settle();
  h.closed = false; const second = h.move(5, 0); await until(() => sent); assert.equal(Overlay.holding(h.root), 2);
  h.broken = true; h.open(); await first; assert.equal(Overlay.selectionContext(h.root), null, 'still not read back');
  const kind = Gradient.toggle(h.root, true); h.broken = false; sent(); assert.equal(await second, 'failed'); await h.quiet();
  assert.deepEqual(h.toasts.splice(0), ['The transform could not be applied.']); assert.equal(h.root.selectedPaths[0].bounds.x, 50);
  assert.deepEqual(await kind, { status: 'applied' }); assert.equal(h.batches[2].steps[0].restyle.stableTarget.frameScope.frame, 7); kept(h);
});
test('the pointer over a handle of a shape that was just dropped shows its cursor', async () => {
  const h = harness(A()), { end } = await h.drag(), canvas = { style: {}, dataset: {}, getBoundingClientRect: () => ({ left: 0, top: 0, width: 200, height: 200 }) };
  h.root.document.getElementById = () => canvas; Skew.hover(h.root, { clientX: 150, clientY: 135, buttons: 0, altKey: false });
  assert.match(canvas.style.cursor, /resize/); h.open(); await end;
});
