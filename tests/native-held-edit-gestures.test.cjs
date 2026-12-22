'use strict';
// The Motion boxes (native-motion-canvas.js, native-motion-multi.js) over the real session (native-object-project.js), its queue and its view
// checks: the engine double draws its previews one by one and only when `land` lets it, as on a document that takes long to draw. A drag that
// passes its starting point again, or that begins right after Escape, has the committed picture come back through the queue under it.
const test = require('node:test'), assert = require('node:assert/strict');
const Project = require('../src/js/adapters/native-object-project.js'), Underlay = require('../src/js/adapters/native-viewport-underlay.js');
const BOXES = { 'native-motion-canvas': ['A'], 'native-motion-multi': ['A', 'B'] };
const VALUES = { position: [0, 0], anchor: [0, 0], rotation: [0], scale: [100, 100] };
const idle = async () => { for (let i = 0; i < 4; i++) await new Promise((resolve) => setImmediate(resolve)); };

async function open(box) {
  const layers = BOXES[box].map((layerUid) => ({ layerUid, visible: true, locked: false })), waiting = [], refused = [], drawn = [], edits = [], toasts = [], notices = [], frames = [], listeners = [];
  let installed = false, auto = true, work = 0;
  const info = () => ({ apiVersion: 2, instanceId: 'instance', documentId: 'document', lifecycleGeneration: 1, documentSnapshotId: 's0', contentRevision: 0, canvasW: 320, canvasH: 180, fps: 24,
    totalFrames: 21, documentDigest: 'a'.repeat(64), byteCount: 1000, layers, reference: null, undoDepth: 0, redoDepth: 0 });
  async function invoke(command, args) {
    const request = args ? JSON.parse(args.requestJson) : null;
    if (command === 'nemo_native_object_client_status') return { ...info(), available: installed };
    if (command === 'nemo_native_object_bootstrap') { installed = true; return { ...info(), requestId: request.requestId, resourceCount: 0, viewportAvailable: false }; }
    if (command === 'nemo_native_object_reference') return { ...info(), requestId: request.requestId };
    assert.equal(command, 'nemo_native_object_preview');
    return new Promise((resolve, reject) => {
      const id = ++work;
      if (!auto) refused.push(() => { waiting.shift(); reject(new Error('could not draw')); });
      waiting.push(() => { refused.shift(); drawn.push(request.heldEdit ? 'held' : 'committed'); resolve({ status: 'presented', workId: 'w' + id, viewGeneration: id }); });
      if (auto) waiting.shift()();
    });
  }
  const mapping = () => ({ cssBounds: { x: 0, y: 0, width: 320, height: 180 }, physicalExtent: { width: 320, height: 180 }, compositionExtent: { width: 320, height: 180 }, reportedDpr: 1 });
  const native = Project.create({ invoke, mapping, frame: () => 0, notice: (m) => notices.push(m) });
  await native.openPath('/p.json'); await native.presentPreview(0);
  auto = false; drawn.length = 0;
  const write = async (payload, pin, current) => { assert.equal(current(), true); edits.push(payload); return { ok: true, result: { applied: true, historyEntriesAdded: 1 } }; };
  const session = Object.assign({}, native, { readSubscriptionGeneration: () => 1, editProperty: write, editPropertyBatch: write,
    readProperty: async ({ view }) => (view.kind === 'layerBounds' ? { bounds: [100, 50, 200, 120], parentAffine: [1, 0, 0, 1, 0, 0] } : view.kind === 'rawSample' ? { value: VALUES[view.property] } : { items: [], nextOffset: null }) });
  const node = () => ({ style: {}, children: [], setAttribute() {}, appendChild(c) { c.parentNode = this; this.children.push(c); this.firstChild = this.children[0]; },
    removeChild(c) { this.children.splice(this.children.indexOf(c), 1); this.firstChild = this.children[0]; } });
  const canvas = {};
  const win = { state: { appMode: 'motion', tool: 'select', currentFrame: 0, activeLayerIdx: 0, playing: false, activeSymbolId: null }, _layerSel: layers.map((_, i) => i),
    showToast: (m) => toasts.push(m), requestAnimationFrame: (fn) => frames.push(fn), performance: { now: () => 0 }, setTimeout,
    document: { body: node(), createElementNS: node, addEventListener: (type, fn) => listeners.push([type, fn]), getElementById: () => ({ contains: (t) => t === canvas }) },
    NemoNativeObjectProject: { desktop: () => session }, NemoNativeHeldEdit: require('../src/js/adapters/native-held-edit.js'),
    NemoNativePresentationWait: require('../src/js/adapters/native-presentation-wait.js'), NemoNativeObjectWidgetUI: require('../src/js/adapters/native-object-widget-ui.js'),
    NemoNativeViewportUnderlay: { canvasMapping: Object.assign({}, Underlay.canvasMapping, { bounds: () => ({ left: 0, top: 0, width: 320, height: 180 }), point: (e) => ({ x: e.clientX, y: e.clientY }), screen: (p) => p }) } };
  const control = require('../src/js/adapters/' + box + '.js').create(win);
  control.install(); await control.refresh();
  const r = { drawn, edits, toasts, notices, session, control, waiting, idle };
  r.fire = (type, x, y, extra) => listeners.filter((l) => l[0] === type).forEach((l) => l[1](Object.assign({ target: canvas, button: 0, pointerId: 1, clientX: x, clientY: y, stopImmediatePropagation() {}, preventDefault() {} }, extra)));
  r.fail = async () => { assert.ok(refused.length, 'a picture is being drawn'); refused.shift()(); await idle(); };
  // One screen refresh for the pictures alone: the per-frame refresh of the box, which would take the new presentation up, comes late here.
  r.pictures = async () => { frames.splice(0).forEach((fn) => fn()); await idle(); };
  r.land = async () => { assert.ok(waiting.length, 'a picture is being drawn'); waiting.shift()(); await idle(); };
  r.rest = async () => { for (let i = 0; i < 8; i++) { await r.pictures(); while (waiting.length) await r.land(); } };
  r.moved = () => edits.map((e) => (e.edits || [e]).map((one) => one.action.values));
  return r;
}
// A drag that has shown its first picture, then went back over its starting pixel: the committed picture is on its way.
async function backAtStart(r) {
  r.fire('pointerdown', 150, 80); r.fire('pointermove', 170, 90); await r.pictures(); await r.land();
  r.fire('pointermove', 150, 80); await r.pictures();
  assert.equal(r.session.readPresentedObjectSession(), null, 'the queue hides the presentation while the committed picture comes back');
}
for (const box of Object.keys(BOXES)) {
  const both = (values) => BOXES[box].map(() => values);
  test(box + ': a drag that passes its starting point again goes on, and its release writes once', async () => {
    const r = await open(box), was = r.session.readPresentedObjectSession().presentation;
    await backAtStart(r); await r.land();
    assert.notEqual(r.session.readPresentedObjectSession().presentation, was, 'the same picture, presented again');
    r.fire('pointermove', 180, 100); assert.equal(r.control.dragging(), true);
    r.fire('pointerup', 180, 100); await r.rest();
    assert.deepEqual(r.moved(), [both([30, 20])]);
    assert.deepEqual(r.toasts, []);
  });
  test(box + ': a release while the committed picture is on its way, or just after it, writes too', async () => {
    const during = await open(box);
    await backAtStart(during);
    await during.control.refresh(); // the box looks at the document while the queue is busy
    during.fire('pointermove', 160, 85); during.fire('pointerup', 160, 85); await during.idle(); await during.rest(); await new Promise((resolve) => setTimeout(resolve, 90));
    assert.deepEqual(during.moved(), [both([10, 5])]);
    const after = await open(box);
    await backAtStart(after); after.fire('pointermove', 160, 85); await after.land();
    after.fire('pointerup', 160, 85); await after.rest();
    assert.deepEqual(after.moved(), [both([10, 5])]);
  });
  test(box + ': a press right after Escape starts a drag, and its picture is not covered by the one that comes back', async () => {
    const r = await open(box);
    r.fire('pointerdown', 150, 80); r.fire('pointermove', 170, 90); await r.pictures();
    r.fire('keydown', 0, 0, { key: 'Escape' }); r.fire('pointerup', 170, 90); await r.idle();
    r.fire('pointerdown', 150, 80); r.fire('pointermove', 165, 80); await r.pictures();
    await r.land(); // the first drag's last picture
    r.fire('pointermove', 175, 80); assert.equal(r.control.dragging(), true);
    await r.rest();
    assert.deepEqual(r.drawn, ['held', 'committed', 'held', 'held'], 'the pictures of the new drag come last');
    r.fire('pointerup', 175, 80); await r.rest();
    assert.deepEqual(r.moved(), [both([25, 0])]);
    const quick = await open(box);
    quick.fire('pointerdown', 150, 80); quick.fire('pointermove', 170, 90); await quick.pictures(); await quick.land();
    quick.fire('keydown', 0, 0, { key: 'Escape' }); quick.fire('pointerup', 170, 90); await quick.idle();
    assert.equal(quick.session.readPresentedObjectSession(), null, 'the committed picture is on its way');
    quick.fire('pointerdown', 150, 80); quick.fire('pointermove', 165, 80); assert.equal(quick.control.dragging(), true);
    quick.fire('pointerup', 165, 80); await quick.rest(); await new Promise((resolve) => setTimeout(resolve, 90));
    assert.deepEqual(quick.moved(), [both([15, 0])]);
  });
  test(box + ': a committed picture that cannot be drawn after a release is said, and the next drag works', async (t) => {
    const lost = [], take = (error) => lost.push(error);
    process.on('unhandledRejection', take);
    t.after(() => process.removeListener('unhandledRejection', take));
    const r = await open(box);
    r.fire('pointerdown', 150, 80); r.fire('pointermove', 170, 90); await r.pictures(); await r.land();
    r.fire('pointermove', 150, 80); r.fire('pointerup', 150, 80); await r.idle();
    await r.fail();
    assert.equal(r.notices.length, 1); assert.match(r.notices[0], /could not draw/);
    const again = r.session.presentPreview(0); await r.idle(); await r.land(); await again; await r.rest();
    r.fire('pointerdown', 150, 80); r.fire('pointermove', 165, 80); r.fire('pointerup', 165, 80); await r.rest();
    assert.deepEqual(r.moved(), [both([15, 0])]);
    assert.deepEqual(lost, []);
  });
  test(box + ': another frame still ends the drag', async () => {
    const r = await open(box);
    r.fire('pointerdown', 150, 80); r.fire('pointermove', 170, 90);
    const step = r.session.presentPreview(1); await r.idle(); await r.land(); await step;
    r.fire('pointermove', 180, 90); assert.equal(r.control.dragging(), false);
    r.fire('pointerup', 180, 90); await r.rest();
    assert.deepEqual(r.edits, []);
  });
}
