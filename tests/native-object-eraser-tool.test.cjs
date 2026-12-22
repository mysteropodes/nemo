'use strict';
// B-eraser-tool: the native Eraser adapter. Real: the adapter, the group intent, the edit contract and the common v2 SDK (so every
// request and receipt is validated, including the joinHistory disposition) and the shared presentation wait. Simulated: the DOM, the
// presented layer read (hit geometry) and the owner's replies. No installed-app claim.
const test = require('node:test'), assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const { createHarness } = require('./native-object-edit-harness.cjs');
const Eraser = require('../src/js/adapters/native-object-eraser-tool.js');
const Group = require('../src/js/adapters/native-object-group-intent.js');
const Contract = require('../src/js/adapters/native-object-edit-contract.js');
const Wait = require('../src/js/adapters/native-presentation-wait.js');
const ROOT = path.resolve(__dirname, '..');

class El {
  constructor(tag) { this.tag = tag; this.attributes = {}; this.style = {}; this.children = []; this.captured = new Set(); this.listeners = {}; }
  setAttribute(k, v) { this.attributes[k] = String(v); } appendChild(c) { this.children.push(c); c.parent = this; return c; }
  get firstChild() { return this.children[0] || null; } remove() { if (this.parent) this.parent.children.splice(this.parent.children.indexOf(this), 1); this.parent = null; }
  setPointerCapture(id) { this.captured.add(id); } releasePointerCapture(id) { this.captured.delete(id); }
  addEventListener(k, fn, o) { (this.listeners[k] = this.listeners[k] || []).push({ fn, capture: !!(o && o.capture) }); }
}
class Pt { constructor(x, y) { this.x = x; this.y = y; } }
// A rectangular "path": hitTest answers by its bounds grown by the tolerance, as Paper's hitTest does for a filled shape.
function shape(id, x0, y0, x1, y1, extra = {}) {
  return { data: { strokeId: id, nativeMatrix: [1, 0, 0, 1, 0, 0], nativeRole: 'shape', ...extra },
    hitTest(at, o) { const t = o.tolerance || 0; return at.x >= x0 - t && at.x <= x1 + t && at.y >= y0 - t && at.y <= y1 + t ? { item: this } : null; } };
}
async function fixture(options = {}) {
  const shown = { frame: null, asked: [] }; // the frame native presents, when it is not simply the current one
  const log = [], reads = [], toasts = [], batches = [], carries = [];
  const h = createHarness({ strokes: {}, sessionStyle: true, step: (request) => {
    log.push(structuredClone(request));
    const why = options.refuse && options.refuse(request, log.length); if (why) return { error: { code: typeof why === 'string' ? why : 'unavailable', message: 'refused' } };
    const applied = options.applied ? options.applied(request, log.length) : true;
    return { applied, result: { applied, historyEntriesAdded: applied ? (request.payload.joinHistory === true ? 0 : 1) : 0 } };
  } });
  const flags = { locked: false, visible: true, facts: {}, pin: {} };
  const canvas = new El('canvas'), area = new El('div'), body = new El('body');
  canvas.getBoundingClientRect = () => ({ left: 0, top: 0, width: 640, height: 360 });
  const fields = { 'p-erasersize': { value: '14' } };
  const doc = { body, documentElement: { clientWidth: 1000, clientHeight: 800, classList: { contains: () => true } },
    getElementById: (id) => ({ 'drawing-canvas': canvas, 'canvas-area': area }[id] || fields[id] || null), createElementNS: (ns, tag) => new El(tag) };
  const session = { blocksLegacy: () => true, isActive: () => true, requestId: (l) => h.ports.requestId(l),
    info: () => ({ ...h.ports.pin(), canvasW: 640, canvasH: 360, lifecycleGeneration: 1, ...flags.pin,
      layers: root.state.layers.map(({ layerUid }) => ({ layerUid, locked: flags.locked, visible: flags.visible, ...flags.facts })) }),
    readPresentedObjectSession(why) { if (options.busy && options.busy()) { if (why) why('queue-pending'); return null; } const pin = session.info(); return { ...pin, presentation: { ...pin, owner: 'native', status: 'presented', frame: shown.frame ?? root.state.currentFrame } }; },
    async renderPreview(frame) { shown.asked.push(frame); shown.frame = frame; } };
  const world = options.shapes || [shape('s1', 100, 100, 300, 200)];
  const root = { document: doc, Point: Pt, state: { tool: 'eraser', appMode: 'anim2d', playing: false, currentFrame: 0, activeLayerIdx: 0, eraserSize: 14, stabilizer: 0, pressureMin: 5, pressureMax: 170,
      layers: [{ layerUid: 'layer-a' }] },
    showToast: (t) => toasts.push(t), setTimeout, Date,
    NemoNativeObjectProject: { desktop: () => session }, NemoNativeObjectVectorStroke: require('../src/js/adapters/native-object-vector-stroke.js'), NemoNativePresentationWait: Wait, NemoNativeObjectGroupIntent: Group, NemoNativeObjectEditContract: Contract,
    NemoNativeObjectComponentIntent: { portsFromSession: () => ({ ...h.ports, readDeclared: () => true, batch: async (run) => { batches.push(log.length); if (options.gate) await options.gate(batches.length); return run((q) => h.ports.submit(q, h.ports.pin())); } }) },
    NemoSelectCanvasIntent: { async layerPaths(r, wanted, centres, idx, carry) {
      if (options.unreadable && options.unreadable()) return null;
      reads.push(idx); carries.push(carry); const paths = typeof world === 'function' ? world() : world;
      return { layerUid: root.state.layers[idx].layerUid, frame: shown.frame ?? root.state.currentFrame, paths: paths.filter((p) => wanted({ role: p.data.nativeRole || 'shape' }, p.bounds || [-1e9, -1e9, 1e9, 1e9])) }; } } };
  root.window = root;
  const mapping = { point: (e) => ({ x: e.clientX, y: e.clientY }), transform: () => [1, 0, 0, 1, 0, 0], matchesView: () => true };
  const tool = Eraser.create(root, { mapping });
  const ev = (x, y, extra = {}) => ({ pointerId: 1, isPrimary: true, button: 0, clientX: x, clientY: y, target: area, stopped: false, prevented: false,
    stopImmediatePropagation() { this.stopped = true; }, preventDefault() { this.prevented = true; }, ...extra });
  return { tool, root, h, shown, log, toasts, reads, batches, carries, flags, area, canvas, body, fields, session, ev,
    async send(kind, x, y, extra) { const e = ev(x, y, extra); const handled = tool.handle(kind, e); await tool.whenSettled(); await new Promise(setImmediate); return { handled, e }; } };
}
const bbox = (points) => ({ x0: Math.min(...points.map((p) => p[0])), x1: Math.max(...points.map((p) => p[0])), y0: Math.min(...points.map((p) => p[1])), y1: Math.max(...points.map((p) => p[1])) });

test('the press bites a circle of eraserSize/2 on the top-most hit and the request is the declared closed erase', async () => {
  const f = await fixture();
  const down = await f.send('down', 150, 150);
  assert.equal(down.handled, true); assert.equal(down.e.stopped, true, 'the press is consumed');
  assert.equal(f.log.length, 1);
  const r = f.log[0];
  assert.equal(r.operation, 'command.document.object.boolean.erase');
  assert.deepEqual(Object.keys(r.payload).sort(), ['command', 'contextId', 'footprint', 'frame', 'layerUid', 'strokeId']);
  assert.deepEqual([r.payload.layerUid, r.payload.contextId, r.payload.frame, r.payload.strokeId], ['layer-a', 'scene-root', 0, 's1']);
  const b = bbox(r.payload.footprint);
  assert.ok(Math.abs(b.x0 - 143) < 0.01 && Math.abs(b.x1 - 157) < 0.01 && Math.abs(b.y0 - 143) < 0.01 && Math.abs(b.y1 - 157) < 0.01, JSON.stringify(b));
  assert.ok(r.payload.footprint.length >= 8 && r.payload.footprint.length <= 96);
  assert.equal(r.payload.joinHistory, undefined, 'the first bite adds the gesture\'s entry');
});

test('a drag bites the swept capsule from the previous sample and every bite after the first joins the gesture entry: one undo step', async () => {
  const f = await fixture();
  await f.send('down', 120, 150); await f.send('move', 160, 150); await f.send('move', 200, 150); await f.send('up', 200, 150);
  assert.equal(f.log.length, 3);
  assert.deepEqual(f.log.map((r) => r.payload.joinHistory), [undefined, true, true]);
  const second = bbox(f.log[1].payload.footprint);
  assert.ok(Math.abs(second.x0 - 113) < 0.01 && Math.abs(second.x1 - 167) < 0.01 && Math.abs(second.y0 - 143) < 0.01 && Math.abs(second.y1 - 157) < 0.01, 'capsule 120..160 at radius 7: ' + JSON.stringify(second));
  assert.deepEqual(f.log.map((r) => r.expectedRevision), [7, 8, 9], 'a revision per bite, each pinned to the last');
  const entries = f.log.map((r) => (r.payload.joinHistory === true ? 0 : 1)).reduce((a, n) => a + n, 0);
  assert.equal(entries, 1, 'the whole drag is a single history entry');
});

test('a bite that changes nothing does not join, and a miss sends nothing', async () => {
  const f = await fixture({ applied: (request, n) => n > 1 });
  await f.send('down', 150, 150); await f.send('move', 160, 150); await f.send('move', 170, 150);
  assert.deepEqual(f.log.map((r) => r.payload.joinHistory), [undefined, undefined, true], 'the entry only exists once a bite applied');
  const miss = await fixture();
  await miss.send('down', 500, 300); await miss.send('move', 520, 300);
  assert.equal(miss.log.length, 0, 'nothing under the pointer: no request, no revision');
});

test('an exact hit wins over a tolerance hit on another item; a near miss is caught within max(8, radius) of the pointer', async () => {
  const f = await fixture({ shapes: [shape('under', 100, 100, 200, 200), shape('near', 205, 100, 260, 200)] });
  await f.send('down', 198, 150);
  assert.equal(f.log[0].payload.strokeId, 'under', 'the shape squarely under the cursor, not the closer-edged neighbour');
  const g = await fixture({ shapes: [shape('only', 100, 100, 200, 200)] });
  await g.send('down', 206, 150);
  assert.equal(g.log[0].payload.strokeId, 'only', '6 px off its edge, inside the 8 px tolerance');
  const far = await fixture({ shapes: [shape('only', 100, 100, 200, 200)] });
  await far.send('down', 215, 150);
  assert.equal(far.log.length, 0);
});

test('an undo or any other edit under the gesture ends it with no further write', async () => {
  const f = await fixture();
  await f.send('down', 120, 150); await f.send('move', 140, 150);
  assert.equal(f.log.length, 2);
  f.h.state.revision += 1; // the document moved on (an undo, another edit)
  await f.send('move', 160, 150); await f.send('move', 180, 150); await f.send('up', 180, 150);
  assert.equal(f.log.length, 2, 'zero revisions after the change');
  assert.equal(f.tool.isDragging(), false);
});

test('scrubbing to another frame mid-gesture ends it, and a tool switch hides the ring', async () => {
  const f = await fixture();
  await f.send('down', 120, 150);
  f.root.state.currentFrame = 3;
  await f.send('move', 140, 150);
  assert.equal(f.log.length, 1);
  const g = await fixture();
  await g.send('move', 120, 150);
  assert.ok(g.tool.ringElement(), 'hover shows the ring');
  g.root.state.tool = 'draw';
  const handled = await g.send('move', 125, 150);
  assert.equal(handled.handled, false); assert.equal(g.tool.ringElement(), null);
});

test('a locked or hidden layer is refused out loud with the baseline wording and nothing is sent', async () => {
  const f = await fixture();
  f.flags.locked = true;
  await f.send('down', 150, 150);
  assert.deepEqual(f.toasts, ['Calque verrouillé — déverrouille-le (cadenas) pour dessiner dessus']);
  const g = await fixture();
  g.flags.visible = false;
  await g.send('down', 150, 150);
  assert.equal(g.toasts.length, 1);
  assert.equal(f.log.length + g.log.length, 0);
});

test('the hover ring follows the pointer at the eraser radius, with no press and no write', async () => {
  const f = await fixture();
  const move = await f.send('move', 300, 120);
  assert.equal(move.handled, true);
  const ring = f.tool.ringElement(), circle = ring.firstChild;
  assert.deepEqual([circle.attributes.cx, circle.attributes.cy, circle.attributes.r], ['300', '120', '7']);
  f.root.state.eraserSize = 40;
  await f.send('move', 310, 120);
  assert.equal(f.tool.ringElement().firstChild.attributes.r, '20');
  assert.equal(f.log.length, 0);
});

test('Alt+drag resizes the eraser (0.5 per pixel, floor 2) with the baseline toast and writes nothing', async () => {
  const f = await fixture();
  await f.send('down', 100, 100, { altKey: true });
  await f.send('move', 160, 100, { altKey: true });
  assert.equal(f.root.state.eraserSize, 44);
  assert.equal(f.fields['p-erasersize'].value, 44);
  await f.send('move', -400, 100, { altKey: true });
  assert.equal(f.root.state.eraserSize, 2);
  await f.send('up', -400, 100, { altKey: true });
  assert.equal(f.toasts[f.toasts.length - 1], 'Taille de la gomme : 2px');
  assert.equal(f.log.length, 0);
});

test('a refused shape is said once and the sweep goes on; a stale revision ends the gesture', async () => {
  const f = await fixture({ refuse: (request, n) => n === 1 });
  await f.send('down', 120, 150); await f.send('move', 140, 150); await f.send('move', 160, 150);
  assert.deepEqual(f.toasts, ['La gomme ne peut pas couper cette forme.'], 'one notice for a run of refusals');
  assert.equal(f.log.length, 3);
  const g = await fixture({ refuse: () => true });
  g.h.state.revision = 7;
  await g.send('down', 120, 150); await g.send('move', 140, 150); await g.send('move', 160, 150); await g.send('move', 180, 150);
  assert.equal(g.toasts.length, 1, 'repeated refusals inside 1.5 s are one notice');
});

test('what the pointer drew while a cut was in flight is cut whole by the next one: nothing of the path is skipped, one queue action, one entry', async () => {
  let open; const held = new Promise((done) => { open = done; });
  const f = await fixture({ shapes: [shape('s1', 100, 100, 300, 200), shape('s2', 310, 100, 500, 200)], gate: (n) => (n === 1 ? held : null) });
  f.tool.handle('down', f.ev(120, 110)); await new Promise((done) => setTimeout(done, 20));
  assert.deepEqual([f.batches.length, f.log.length], [1, 0], 'the first cut is on its way');
  const path = []; for (let i = 1; i <= 30; i++) path.push([120 + i * 12, 130 + Math.round(25 * Math.sin(i / 4))]);
  path.forEach(([x, y]) => f.tool.handle('move', f.ev(x, y)));
  open(); f.tool.handle('up', f.ev(...path.at(-1))); await f.tool.whenSettled();
  const inside = (ring, p) => ring.reduce((c, a, i) => { const b = ring[(i + 1) % ring.length]; return (a[1] > p[1]) !== (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] ? !c : c; }, false);
  const rings = (id) => f.log.filter((r) => r.payload.strokeId === id).map((r) => r.payload.footprint);
  let last = [120, 110];
  for (const p of path) {
    for (let k = 0; k <= 20; k++) {
      const at = [last[0] + (p[0] - last[0]) * k / 20, last[1] + (p[1] - last[1]) * k / 20], id = at[0] <= 300 ? 's1' : at[0] >= 310 && at[0] <= 500 ? 's2' : null;
      if (id) assert.ok(rings(id).some((ring) => inside(ring, at)), 'swept but not erased: ' + id + ' ' + at);
    }
    last = p;
  }
  assert.ok(f.batches.length <= 4, 'thirty moves, a handful of queue actions: ' + f.batches.length);
  assert.ok(f.log.length <= 6, 'one command per record and cut: ' + f.log.length);
  assert.deepEqual(f.log.map((r) => r.payload.joinHistory === true), f.log.map((_, i) => i > 0), 'one undo entry for the gesture');
  assert.deepEqual(f.log.map((r) => r.expectedRevision), f.log.map((_, i) => 7 + i), 'every command pinned to the revision the one before it left');
  assert.ok(f.log.every((r) => JSON.stringify(r).length <= 4096));
});

// A gesture whose first cut is held in the queue: the samples of `path` wait behind it until `open()`.
async function held(options, path = Array.from({ length: 16 }, (_, i) => [110 + i * 12, 150])) {
  let open; const gate = new Promise((done) => { open = done; });
  const f = await fixture({ ...options, gate: (n) => (n === 1 ? gate : null) });
  f.tool.handle('down', f.ev(...path[0])); await new Promise((done) => setTimeout(done, 20));
  assert.equal(f.batches.length, 1, 'the first cut is on its way');
  path.slice(1).forEach((at) => f.tool.handle('move', f.ev(...at)));
  return { f, open, last: path.at(-1) };
}
const covers = (request, x, y) => { const b = bbox(request.payload.footprint); return b.x0 <= x && x <= b.x1 && b.y0 <= y && y <= b.y1; };

test('a joined cut the owner refuses is sent again in smaller pieces, on every island it made: only the refused spot is lost, nothing is said', async () => {
  const alive = new Set(['s1']), applied = [];
  const { f, open, last } = await held({ refuse(request) {
    if (!alive.has(request.payload.strokeId)) return 'not_found';
    if (covers(request, 200, 150)) return true;
    applied.push(request); alive.add('native-stroke:' + (request.expectedRevision + 1) + ':0'); return false; } });
  f.tool.handle('up', f.ev(...last)); open(); await f.tool.whenSettled();
  for (let x = 110; x <= 290; x += 2) if (x < 176 || x > 224) assert.ok(applied.some((r) => r.payload.strokeId === 's1' && covers(r, x, 150)), 'not erased at ' + x);
  assert.ok(applied.some((r) => r.payload.strokeId.startsWith('native-stroke:')), 'the pieces the first ones split off are cut too');
  assert.deepEqual(f.toasts, []);
  assert.deepEqual(applied.map((r) => r.payload.joinHistory === true), applied.map((_, i) => i > 0), 'still one undo entry');
});

test('a sweep refused in every piece is said once, after a bounded number of tries', async () => {
  const { f, open, last } = await held({ refuse: () => true });
  open(); await f.tool.whenSettled();
  assert.deepEqual(f.toasts, ['La gomme ne peut pas couper cette forme.']);
  const first = f.log.length; assert.ok(first <= 1 + 16, String(first));
  await f.send('move', last[0] + 5, last[1]); await f.send('up', last[0] + 5, last[1]);
  assert.ok(f.log.length <= first + 4, 'and fewer once it is known');
});

test('an edit that came in while the first cut waited is not taken for one of the gesture\'s own erases', async () => {
  const { f, open, last } = await held({});
  f.h.state.revision += 1;
  f.tool.handle('up', f.ev(...last)); open(); await f.tool.whenSettled();
  assert.ok(f.carries.length >= 2);
  assert.ok(f.carries.every((c) => c === undefined), 'the layer is listed in full: ' + JSON.stringify(f.carries));
});

test('a gesture that waits behind another cuts the layer it was drawn on, wherever that layer is now, and nothing once it is gone', async () => {
  const layers = (...ids) => ids.map((id) => ({ layerUid: id })), cut = (f) => f.log.map((r) => r.payload.layerUid + ' ' + (r.payload.joinHistory ? 'joined' : 'new'));
  for (const [why, now, active, want] of [
    ['the layer below is deleted', ['b', 'c'], 0, ['b new', 'b new']],
    ['a layer is added below', ['a', 'new', 'b', 'c'], 2, ['b new', 'b new']],
    ['its own layer is deleted', ['a', 'c'], 1, ['b new']],
  ]) {
    let open; const gate = new Promise((done) => { open = done; });
    const f = await fixture({ gate: (n) => (n === 1 ? gate : null) });
    f.root.state.layers = layers('a', 'b', 'c'); f.root.state.activeLayerIdx = 1;
    f.tool.handle('down', f.ev(110, 150)); f.tool.handle('up', f.ev(110, 150));
    await new Promise((done) => setTimeout(done, 20)); assert.equal(f.batches.length, 1);
    f.tool.handle('down', f.ev(200, 150)); f.tool.handle('up', f.ev(200, 150));
    // The first cut lands, then the other edit, then the second gesture has its turn.
    const read = f.session.readPresentedObjectSession; let free = false;
    f.session.readPresentedObjectSession = (no) => (f.log.length && !free ? null : read(no));
    open(); await new Promise((done) => setTimeout(done, 30));
    assert.deepEqual(cut(f), ['b new']);
    f.root.state.layers = layers(...now); f.root.state.activeLayerIdx = active; f.h.state.revision += 1; free = true;
    await f.tool.whenSettled();
    assert.deepEqual(cut(f), want, why); assert.deepEqual(f.toasts, [], why);
  }
});

test('a project opened in place of the one that was drawn on never receives a waiting cut', async () => {
  for (const other of [{ documentId: 'other' }, { lifecycleGeneration: 2 }]) {
    let busy = true;
    const f = await fixture({ busy: () => busy });
    f.tool.handle('down', f.ev(150, 150)); f.tool.handle('up', f.ev(150, 150));
    await new Promise((done) => setTimeout(done, 20));
    f.flags.pin = other; busy = false; await f.tool.whenSettled();
    assert.equal(f.log.length, 0, JSON.stringify(other));
    const { f: g, open, last } = await held({});
    g.tool.handle('up', g.ev(...last)); g.flags.pin = other; open(); await g.tool.whenSettled();
    assert.equal(g.log.length, 0, 'nor one that had its place in the queue');
  }
});

test('an undo that slips in before a joined cut ends the gesture: no try after try, nothing said', async () => {
  let open; const gate = new Promise((done) => { open = done; });
  const f = await fixture({ gate: (n) => (n === 2 ? gate : null), refuse: (request) => request.payload.joinHistory === true });
  await f.send('down', 110, 150);
  for (let x = 120; x <= 280; x += 10) f.tool.handle('move', f.ev(x, 150));
  await new Promise((done) => setTimeout(done, 30)); assert.equal(f.batches.length, 2);
  f.h.state.revision += 1; f.tool.handle('up', f.ev(280, 150)); open(); await f.tool.whenSettled();
  assert.equal(f.log.length, 1); assert.deepEqual(f.toasts, []);
});

// The UI undo and redo as the app publishes them, over the eraser of `f`: what reaches the project is logged.
function historyOf(f) {
  const Operations = require('../src/js/application/native-opacity-operations.js'), Surface = require('../src/js/adapters/native-opacity-legacy-surface.js'); let cutover;
  f.session.historyFromUi = async (action) => { f.log.push(action); return 'done'; };
  Object.assign(f.root, { NemoNativeEraserToolController: f.tool, __TAURI__: { core: { invoke() {} } }, SM: { importJSON() {} } });
  const surface = { installGuard() {}, wrap() { return () => {}; }, publish(_, published) { cutover = published; return () => {}; } };
  const ports = { surface, objectProject: () => f.session, pendingEdit: Surface.desktopPorts(f.root, {}).pendingEdit };
  Operations.create({ blocksLegacy: () => false }, ports, {}, { create: () => ({}) }, { create: () => ({}) }).install();
  return cutover;
}

test('an undo asked for after the release runs once the waiting cuts are made, and at once when there are none', async () => {
  const { f, open, last } = await held({}), cutover = historyOf(f);
  assert.equal(f.tool.pending(), null, 'the pointer is still down: nothing to wait for');
  f.tool.handle('up', f.ev(...last));
  const undone = cutover.historyFromUi('undo');
  f.tool.handle('down', f.ev(150, 180)); f.tool.handle('up', f.ev(150, 180)); // drawn after the undo was asked for: cut after it
  open(); assert.equal(await undone, 'done'); await f.tool.whenSettled();
  const at = f.log.indexOf('undo');
  assert.ok(at >= 2 && f.log.slice(1, at).every((r) => r.payload.joinHistory === true), 'every cut of the gesture first');
  assert.deepEqual(f.log.slice(at + 1).map((r) => [r.payload.joinHistory, covers(r, 150, 180)]), [[undefined, true]]);
  assert.equal(f.tool.pending(), null);
  const now = cutover.historyFromUi('undo'); assert.equal(f.log.at(-1), 'undo'); await now;
});

test('a redo asked for while the artist\'s own frame is presented again does not overtake an undo that is waiting', async () => {
  const { f, open, last } = await held({}), cutover = historyOf(f);
  f.tool.handle('up', f.ev(...last)); f.root.state.currentFrame = 3; f.shown.frame = 3;
  const present = f.session.renderPreview; let redone;
  f.session.renderPreview = async (frame) => { if (frame === 3) { redone = cutover.historyFromUi('redo'); await new Promise((done) => setTimeout(done, 10)); } return present(frame); };
  const undone = cutover.historyFromUi('undo');
  open(); await undone; await redone;
  assert.deepEqual(f.log.filter((r) => typeof r === 'string'), ['undo', 'redo']);
});

test('an undo that waited does not reach a project opened meanwhile', async () => {
  const { f, open, last } = await held({}), cutover = historyOf(f);
  f.tool.handle('up', f.ev(...last));
  const undone = cutover.historyFromUi('undo');
  f.flags.pin = { documentId: 'other' }; open();
  assert.deepEqual(await undone, { status: 'cancelled' }); assert.deepEqual(f.log, []);
});

test('an undo waits only so long: a layer read that never answers, or several gestures behind it, do not hold it', async () => {
  const f = await fixture(), cutover = historyOf(f);
  f.root.NemoSelectCanvasIntent.layerPaths = () => new Promise(() => {});
  for (const x of [120, 160, 200]) { f.tool.handle('down', f.ev(x, 150)); f.tool.handle('up', f.ev(x, 150)); }
  assert.ok(f.tool.pending());
  const at = Date.now();
  assert.equal(await cutover.historyFromUi('undo'), 'done');
  assert.ok(Date.now() - at >= 1500 && Date.now() - at < 4500, String(Date.now() - at));
});

test('what was drawn before the release is cut even when the tool, the layer or the frame changes right after it, or the pointer is cancelled', async () => {
  const whole = (f, why) => { for (let x = 110; x <= 290; x += 5) assert.ok(f.log.some((r) => r.payload.frame === 0 && covers(r, x, 150)), why + ': not erased at ' + x); };
  for (const [why, leave] of [
    ['tool', (f) => { f.root.state.tool = 'draw'; f.tool.handle('move', f.ev(400, 20)); }],
    ['layer', (f) => { f.root.state.activeLayerIdx = 1; }],
    ['size', (f) => { f.root.state.eraserSize = 2; }],
  ]) {
    const { f, open, last } = await held({});
    f.tool.handle('up', f.ev(...last)); leave(f); open(); await f.tool.whenSettled();
    whole(f, why); assert.deepEqual(f.toasts, []);
  }
  const cancelled = await held({});
  cancelled.f.tool.handle('cancel', cancelled.f.ev(...cancelled.last)); cancelled.open(); await cancelled.f.tool.whenSettled();
  whole(cancelled.f, 'pointer cancel');
  const { f, open, last } = await held({});
  f.tool.handle('up', f.ev(...last)); f.root.state.currentFrame = 3; f.shown.frame = 3; open(); await f.tool.whenSettled();
  whole(f, 'frame');
  assert.deepEqual([f.shown.asked[0], f.shown.asked.at(-1)], [0, 3], 'the frame of the gesture is presented for its last cut, then the artist\'s own again');
});

test('a layer that cannot be read for a while loses nothing while the pointer is down, and is given up only some time after the release', async () => {
  let blind = false;
  const f = await fixture({ unreadable: () => blind });
  await f.send('down', 110, 150);
  blind = true;
  for (let x = 120; x <= 200; x += 10) f.tool.handle('move', f.ev(x, 150));
  await new Promise((done) => setTimeout(done, 900));
  assert.equal(f.tool.isDragging(), true); assert.deepEqual(f.toasts, []);
  blind = false; f.tool.handle('move', f.ev(210, 150)); f.tool.handle('up', f.ev(210, 150)); await f.tool.whenSettled();
  for (let x = 110; x <= 210; x += 5) assert.ok(f.log.some((r) => covers(r, x, 150)), 'not erased at ' + x);
  const g = await fixture({ unreadable: () => true }), at = Date.now();
  g.tool.handle('down', g.ev(110, 150)); g.tool.handle('up', g.ev(110, 150)); await g.tool.whenSettled();
  assert.ok(Date.now() - at >= 1500 && Date.now() - at < 6000, 'a bounded wait');
  assert.deepEqual(g.toasts, ['Le canevas est occupé — la gomme s’est arrêtée.']);
});

test('after a cut the layer is read again with the records it cut, and a layer that cannot be read yet loses no sample', async () => {
  let blind = 0;
  const f = await fixture({ unreadable: () => blind-- > 0 });
  await f.send('down', 120, 150);
  await new Promise((done) => setTimeout(done, 30));
  assert.deepEqual(f.carries.at(-1), { revision: 7, strokeIds: ['s1'] }, 'the read after the cut names it');
  blind = 3; await f.send('move', 160, 150);
  assert.equal(f.log.length, 2, 'waited for, then cut');
  const b = bbox(f.log[1].payload.footprint);
  assert.ok(b.x0 < 114 && b.x1 > 166, 'the whole sweep: ' + JSON.stringify(b));
});

test('a busy native queue is waited out instead of dropping the bite', async () => {
  let busy = true;
  const f = await fixture({ busy: () => busy });
  f.tool.handle('down', f.ev(150, 150));
  await new Promise((r) => setTimeout(r, 90));
  assert.equal(f.log.length, 0);
  busy = false;
  await f.tool.whenSettled();
  assert.equal(f.log.length, 1);
});

test('the capsule is the swept stadium, a circle for the first sample, and maps into a record\'s own space', () => {
  const circle = Eraser.capsule(null, [10, 10], 5), b = bbox(circle);
  assert.ok(Math.abs(b.x0 - 5) < 1e-6 && Math.abs(b.x1 - 15) < 1e-6 && circle.length % 2 === 0);
  const cap = Eraser.capsule([0, 0], [40, 0], 5), c = bbox(cap);
  assert.ok(Math.abs(c.x0 + 5) < 1e-6 && Math.abs(c.x1 - 45) < 1e-6 && Math.abs(c.y0 + 5) < 1e-6 && Math.abs(c.y1 - 5) < 1e-6);
  assert.deepEqual(Eraser.capsule([0, 0], [0.2, 0], 5).length, circle.length, 'a sweep under half a unit is a circle');
  const moved = Eraser.inRecord([[10, 20], [30, 40], [50, 20]], [2, 0, 0, 2, 4, 6]);
  assert.deepEqual(moved, [[3, 7], [13, 17], [23, 7]]);
  assert.equal(Eraser.inRecord([[0, 0]], [0, 0, 0, 0, 0, 0]), null);
});

test('the stabilizer averages the last samples and a pen\'s pressure scales the radius', async () => {
  const f = await fixture({ shapes: [shape('wide', -1000, -1000, 1000, 1000)] });
  f.root.state.stabilizer = 1;
  await f.send('down', 100, 100); await f.send('move', 130, 100);
  const centre = (r) => { const b = bbox(r.payload.footprint); return (b.x0 + b.x1) / 2; };
  assert.ok(Math.abs(centre(f.log[0]) - 100) < 0.5);
  assert.ok(Math.abs(centre(f.log[1]) - 107.5) < 0.5, 'capsule from 100 to the 2-sample average 115');
  const g = await fixture({ shapes: [shape('wide', -1000, -1000, 1000, 1000)] });
  await g.send('down', 100, 100, { pointerType: 'pen', pressure: 0.5 });
  const b = bbox(g.log[0].payload.footprint);
  assert.ok(Math.abs((b.x1 - b.x0) / 2 - 7 * (0.05 + (1.7 - 0.05) * 0.5)) < 0.05, 'radius 7 x (lo + (hi - lo) x pressure)');
});

test('eraser-bridge.js hands every native pointer event to the adapter and refuses out loud without it', () => {
  const src = fs.readFileSync(path.join(ROOT, 'src/js/eraser-bridge.js'), 'utf8');
  const handlers = {}, toasts = [];
  const area = { addEventListener(type, fn) { handlers[type] = fn; } };
  const calls = [];
  const context = { state: { tool: 'eraser', layers: [{ locked: false }], activeLayerIdx: 0, playing: false, eraserSize: 14 }, document: { readyState: 'complete', addEventListener() {}, getElementById: () => area },
    showToast: (t) => toasts.push(t), NemoNativeViewportUnderlay: { canvasMapping: {} },
    NemoNativeObjectProject: { desktop: () => ({ blocksLegacy: () => true }) }, SMEngineBridge: { isEnabled: () => true, nativeEditGuard: { allow: () => false }, suspend() { throw new Error('legacy suspended'); } } };
  context.window = context; vm.createContext(context);
  vm.runInContext(src, context);
  const event = (extra) => ({ target: area, pointerId: 1, stopImmediatePropagation() { this.stopped = true; }, preventDefault() {}, ...extra });
  const press = event({ type: 'pointerdown' });
  handlers.pointerdown(press);
  assert.equal(press.stopped, true, 'consumed');
  assert.deepEqual(toasts, ['La gomme n’est pas disponible sur ce projet pour le moment.']);
  context.NemoNativeObjectEraserTool = { create: () => ({ handle: (kind) => { calls.push(kind); return true; } }) };
  handlers.pointermove(event({ type: 'pointermove' })); handlers.pointerup(event({ type: 'pointerup' })); handlers.pointercancel(event({ type: 'pointercancel' }));
  handlers.pointerdown(event({ type: 'pointerdown' }));
  assert.deepEqual(calls, ['move', 'up', 'cancel', 'down']);
});

// R-lane-a-fixes: the baseline eraser-bridge has no mode check (feedback #135 maps the point through the layer's Motion), so Motion bites like Animation 2D.
// The hit's presented matrix carries the layer's Motion (position, rotation, scale) into the record's own space, whatever the mode.
test('Motion mode erases too: the footprint reaches the record through the hit\'s presented matrix, one revision and one undo entry per gesture', async () => {
  // The layer is moved by (+40, -20) and turned a quarter: world = M * local, so the footprint is sent as M^-1 * world.
  const matrix = [0, 1, -1, 0, 40, -20];
  const f = await fixture({ shapes: [shape('s1', 100, 100, 300, 200, { nativeMatrix: matrix })] });
  f.root.state.appMode = 'motion';
  await f.send('down', 150, 150);
  assert.equal(f.log.length, 1, f.toasts.join('|'));
  assert.deepEqual([f.log[0].payload.layerUid, f.log[0].payload.frame, f.log[0].payload.strokeId], ['layer-a', 0, 's1']);
  const b = bbox(f.log[0].payload.footprint);
  // world (150, 150) -> local (x, y): x' = -y + 40, y' = x - 20  =>  y = 40 - 150 = -110, x = 150 + 20 = 170
  assert.ok(Math.abs((b.x0 + b.x1) / 2 - 170) < 0.01 && Math.abs((b.y0 + b.y1) / 2 + 110) < 0.01, JSON.stringify(b));
  await f.send('move', 160, 150);
  assert.equal(f.log.length, 2);
  assert.equal(f.log[1].payload.joinHistory, true, 'the rest of the drag continues the gesture entry');
  await f.send('up', 160, 150);
  assert.equal(f.toasts.length, 0);
});

test('Motion mode: Alt+drag resizes the eraser, the hover ring follows, and storyboard or playback stay refused', async () => {
  const f = await fixture();
  f.root.state.appMode = 'motion';
  await f.send('down', 100, 100, { altKey: true });
  await f.send('move', 160, 100, { altKey: true });
  await f.send('up', 160, 100, { altKey: true });
  assert.equal(f.root.state.eraserSize, 44);
  assert.equal(f.log.length, 0);
  await f.send('move', 200, 120);
  assert.ok(f.tool.ringElement(), 'the ring is drawn in Motion');
  const g = await fixture();
  g.root.state.appMode = 'storyboard';
  await g.send('down', 150, 150);
  assert.equal(g.log.length, 0);
  assert.deepEqual(g.toasts, ['La gomme n’est disponible qu’en Animation 2D et en Motion, hors lecture.']);
});

test('the refusals follow the baseline editRefusalReason: component, duplicator, path effects, locked, then video and montage, each with its wording', async () => {
  const cases = [
    [{ kind: 'component' }, 'Calque composant — double-clique dessus pour entrer dedans et dessiner'],
    [{ hasDuplicator: true }, 'Calque duplicateur — « Modifier la forme source » (panneau Duplicator) pour éditer'],
    [{ pathFx: [{ type: 'zigzag', enabled: true }] }, 'Effets de tracé actifs — désactive-les (panneau Effets) pour redessiner dessus'],
    [{ pathFxOversize: true }, 'Effets de tracé actifs — désactive-les (panneau Effets) pour redessiner dessus'],
    [{ kind: 'video' }, 'Calque vidéo — dessine sur un calque normal au-dessus, ou active Masque pour masquer directement cette vidéo'],
    [{ kind: 'montage' }, 'Calque montage — son contenu s’édite dans le StoryBoard'],
  ];
  for (const [facts, want] of cases) {
    const f = await fixture();
    f.flags.facts = facts;
    await f.send('down', 150, 150);
    assert.deepEqual(f.toasts, [want], JSON.stringify(facts));
    assert.equal(f.log.length, 0);
    // a duplicator and a component force-lock their layer: said before the lock, which would be the useless half of the truth
    const g = await fixture();
    g.flags.facts = facts;
    g.flags.locked = true;
    await g.send('down', 150, 150);
    const first = facts.kind === 'video' || facts.kind === 'montage' ? 'Calque verrouillé — déverrouille-le (cadenas) pour dessiner dessus' : want;
    assert.deepEqual(g.toasts, [first], 'locked + ' + JSON.stringify(facts));
  }
  const disabled = await fixture();
  disabled.flags.facts = { pathFx: [{ type: 'zigzag', enabled: false }] };
  await disabled.send('down', 150, 150);
  assert.equal(disabled.log.length, 1, 'a disabled path effect does not refuse');
  const edit = await fixture();
  edit.flags.facts = { hasDuplicator: true };
  edit.root.state.layers[0]._dupEditSource = true;
  await edit.send('down', 150, 150);
  assert.equal(edit.log.length, 1, 'while the duplicator\'s source is being edited the eraser works');
  const mask = await fixture();
  mask.flags.facts = { kind: 'video' };
  mask.root.state.maskMode = true;
  await mask.send('down', 150, 150);
  assert.equal(mask.log.length, 1, 'Mask mode may erase on a video layer');
});
