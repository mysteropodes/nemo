'use strict';
// #2358 desktop regression: on the installed app, two drawn keys, a native tween, the Select tool on the stroke - and no motion
// arc at all. The fake-DOM unit test (native-tween-arcs.test.cjs) stubbed the session, so it missed both real-wiring causes:
// (1) the desktop routes every read through the public application adapter (native-application.js), which refused
//     `query.document.object.tween.arcs` as "operation is not admitted" before it left the page, and the adapter swallowed it;
// (2) the Select overlay hands draw() its new SVG before attaching it, and paint() skipped an unattached SVG, so any redraw of
//     the selection (a hover, a resize, a re-presented canvas) dropped the arcs.
// Here the real session (native-object-project.js runResourceQuery), the real application adapter, the real Select intent and
// overlay, the real tween modules and the real arcs adapter run together; only the Tauri boundary and the page are fakes.
const test = require('node:test'), assert = require('node:assert/strict');
const R = '../src/js/adapters/';
const SDK = require(R + 'native-application.js'), Project = require(R + 'native-object-project.js');
const Intent = require(R + 'select-canvas-intent.js'), Overlay = require(R + 'native-select-overlay.js');
const Arcs = require(R + 'native-tween-arcs.js'), Tween = require(R + 'native-object-tween.js'), TweenUI = require(R + 'native-object-tween-ui.js');
const Paper = require('./helpers/native-import-paper.cjs');

const turns = async (n = 20) => { for (let i = 0; i < n; i++) await new Promise((r) => setImmediate(r)); };
// A page whose elements are connected only while their parent chain reaches the body, as in a browser.
function page() {
  const body = { tag: 'body', children: [], isConnected: true, appendChild(c) { c.parentNode = this; this.children.push(c); return c; } };
  const el = (tag) => ({ tag, attrs: {}, style: {}, children: [], parentNode: null,
    get isConnected() { return !!this.parentNode && this.parentNode.isConnected; },
    setAttribute(k, v) { this.attrs[k] = String(v); },
    appendChild(c) { c.parentNode = this; this.children.push(c); return c; },
    remove() { if (this.parentNode) this.parentNode.children = this.parentNode.children.filter((c) => c !== this); this.parentNode = null; } });
  return { body, el };
}
const ITEM = { matchIndex: 0, aStrokeId: 's1', bStrokeId: 's1', a: [50, 50], b: [150, 50], out: [83, 50], in: [117, 50] };
async function desktop(options = {}) {
  const documentId = 'doc', reads = [];
  const info = () => ({ apiVersion: 2, instanceId: 'instance', documentId, contentRevision: 0, documentSnapshotId: 'native-object:doc:0', lifecycleGeneration: 1,
    documentDigest: 'a'.repeat(64), byteCount: 100, canvasW: 200, canvasH: 200, fps: 24, totalFrames: 12, layers: [{ layerUid: 'L0' }], reference: null });
  // The Tauri side of nemo_native_dispatch: what the native host answers for the arc read (dispatch_tween_arcs).
  const boundary = async (r) => {
    reads.push(r);
    if (options.refuse) return { apiVersion: 2, requestId: r.requestId, instanceId: r.instanceId, documentId, contentRevision: 0, ok: false, error: { code: 'stale_revision', message: 'Object read pins are invalid or stale.' } };
    return { apiVersion: 2, requestId: r.requestId, instanceId: r.instanceId, documentId, contentRevision: 0, ok: true,
      result: { atRevision: 0, documentSnapshotId: r.payload.documentSnapshotId, from: 0, to: 4, total: 1, items: [ITEM], nextCursor: null } };
  };
  const sdk = SDK.createNativeApplicationAdapter('ui', { dispatch: boundary });
  let installed = false;
  const session = Project.create({ dispatchApplication: (r) => sdk.dispatch(r), mapping: () => ({ cssBounds: { width: 100, height: 100 }, physicalExtent: { width: 100, height: 100 } }),
    invoke: async (command, args) => {
      if (command === 'nemo_native_object_client_status') return { ...info(), available: installed };
      const r = JSON.parse(args.requestJson);
      if (command === 'nemo_native_object_bootstrap') { installed = true; return { ...info(), requestId: r.requestId, resourceCount: 0, viewportAvailable: false }; }
      if (command === 'nemo_native_object_reference' && r.action.kind === 'inspect') return { ...info(), requestId: r.requestId };
      if (command === 'nemo_native_object_preview') return { status: 'presented', workId: 'work', viewGeneration: 1 };
      throw new Error(command);
    } });
  await session.openPath('/fake-project');
  const paper = Paper.load(), { body, el } = page(), frames = [], listeners = {}, warnings = [];
  const rect = { left: 0, top: 0, width: 200, height: 200 };
  const root = { paper, Path: paper.Path, Point: paper.Point, selectedPaths: [], updateUI() {}, SMEngineBridge: { renderNow() {} },
    state: { tool: 'select', appMode: 'anim2d', currentFrame: 0, activeLayerIdx: 0, layers: [{ layerUid: 'L0' }], selectedStrokeIndices: [] },
    document: { body, getElementById: () => ({ getBoundingClientRect: () => rect }), createElementNS: (_ns, tag) => el(tag) },
    requestAnimationFrame: (fn) => frames.push(fn),
    addEventListener(type, fn) { (listeners[type] = listeners[type] || []).push(fn); }, removeEventListener() {},
    console: { warn: (...args) => warnings.push(args.join(' ')) },
    NemoNativeObjectProject: { desktop: () => session }, NemoNativeViewportUnderlay: { canvasMapping: { transform: () => [1, 0, 0, 1, 0, 0] } },
    NemoSelectCanvasIntent: Intent, NemoNativeSelectOverlay: Overlay, NemoNativeTweenArcs: Arcs, NemoNativeObjectTween: Tween, NemoNativeTweenUI: TweenUI };
  Arcs.install(root);
  const stroke = (strokeId, pts) => { const p = new paper.Path({ insert: false, segments: pts }); p.data = { strokeId }; return p; };
  const svg = () => body.children.filter((c) => c.tag === 'svg');
  const arcs = () => { const s = svg(); return s.length === 1 ? s[0].children.find((c) => c.tag === 'g') : undefined; };
  const tick = () => frames.splice(0).forEach((fn) => fn());
  return { root, session, reads, warnings, stroke, svg, arcs, tick };
}

test('a stroke selected with the Select tool shows its motion arc: the read crosses the real desktop session and adapter', async () => {
  const h = await desktop();
  Intent.applyPick(h.root, h.stroke('s1', [[40, 40], [60, 60]]), false);
  await turns();
  h.tick();
  assert.equal(h.reads.length, 1, 'the arc read reached the native boundary: ' + h.warnings.join(' | '));
  assert.deepEqual(h.reads[0].payload, { atRevision: 0, documentSnapshotId: 'native-object:doc:0', contextId: 'scene-root', layerUid: 'L0', frame: 0, strokeIds: ['s1'], cursor: 0 });
  assert.equal(h.reads[0].expectedRevision, undefined);
  const g = h.arcs();
  assert.ok(g, 'the arcs are drawn in the live overlay');
  assert.deepEqual(g.children.map((x) => x.tag), ['polyline', 'circle', 'circle', 'line', 'circle', 'line', 'circle']);
  assert.equal(g.children[0].attrs.points.split(' ')[0], '50,50');
  assert.deepEqual(h.warnings, []);
});

test('the arcs survive a redraw of the selection, and a refused read is reported instead of staying silent', async () => {
  const h = await desktop();
  Intent.applyPick(h.root, h.stroke('s1', [[40, 40], [60, 60]]), false);
  await turns();
  h.tick();
  assert.ok(h.arcs(), 'drawn after the read');
  // Hovering another stroke redraws the whole selection overlay into a new SVG; the answer is reused, not read again.
  Overlay.hover(h.root, h.stroke('s2', [[100, 100], [120, 120]]));
  assert.equal(h.svg().length, 1);
  assert.ok(h.arcs(), 'still drawn after the overlay redraw');
  assert.equal(h.reads.length, 1);
  const refused = await desktop({ refuse: true });
  Intent.applyPick(refused.root, refused.stroke('s1', [[40, 40], [60, 60]]), false);
  await turns();
  assert.equal(refused.reads.length, 1);
  assert.equal(refused.arcs(), undefined);
  assert.equal(refused.warnings.length, 1);
  assert.match(refused.warnings[0], /arc read failed \(refused: stale_revision\)/);
});

test('the arc read lane admits the declared pinned read only and refuses answers the transport declaration forbids', () => {
  const Lane = require(R + 'native-tween-arcs-contract.js');
  const payload = { atRevision: 3, documentSnapshotId: 'native-object:doc:3', contextId: 'scene-root', layerUid: 'L0', frame: 2, strokeIds: ['s1'], cursor: 0 };
  const request = { apiVersion: 2, requestId: 'r', instanceId: 'i', documentId: 'doc', operation: Lane.READ, payload };
  assert.doesNotThrow(() => SDK.validateRequest(request));
  assert.throws(() => SDK.validateRequest({ ...request, expectedRevision: 3 }), /expectedRevision/);
  assert.throws(() => SDK.validateRequest({ ...request, payload: { ...payload, extra: 1 } }), TypeError);
  assert.throws(() => SDK.validateRequest({ ...request, payload: { ...payload, strokeIds: Array(129).fill('s') } }), TypeError);
  const page = { atRevision: 3, documentSnapshotId: 'native-object:doc:3', from: 0, to: 4, total: 1, items: [ITEM], nextCursor: null };
  const reply = (result) => ({ apiVersion: 2, requestId: 'r', instanceId: 'i', documentId: 'doc', contentRevision: 3, ok: true, result });
  assert.doesNotThrow(() => Lane.correlate(request, reply(page)));
  assert.doesNotThrow(() => Lane.correlate(request, reply({ ...page, from: null, to: null, total: 0, items: [] })));
  for (const bad of [{ atRevision: 2 }, { items: Array(5).fill(ITEM), total: 5 }, { nextCursor: 1 }, { from: 4, to: 4 }, { from: null, to: null },
    { items: [{ ...ITEM, in: [1, NaN] }] }, { items: [{ ...ITEM, extra: 1 }] }]) {
    assert.throws(() => Lane.correlate(request, reply({ ...page, ...bad })), TypeError, JSON.stringify(bad));
  }
});
