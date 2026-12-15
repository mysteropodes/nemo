'use strict';
// #2358: the motion-arc handles of a native tween. The baseline renderArcs (tweens.js) drew, for the Select tool and the span of
// the drawn keys around the playhead, a dashed arc, two endpoint dots and an out / in handle per matched pair of a selected
// stroke; the select-bridge 'arc' drag moved a handle and the drop regenerated the tween as one undo entry. Natively the pairs
// come from the read query.document.object.tween.arcs, the drawing joins the Select overlay's SVG in screen pixels through
// the presented canvas transform, and the drop is ONE tween.arc command with the handle's offset from its anchor.
const test = require('node:test');
const assert = require('node:assert/strict');
const Arcs = require('../src/js/adapters/native-tween-arcs.js');

function element(tag) {
  const el = { tag, attrs: {}, children: [], parent: null, isConnected: true,
    setAttribute(k, v) { this.attrs[k] = String(v); },
    appendChild(child) { child.parent = this; child.isConnected = this.isConnected; this.children.push(child); return child; },
    remove() { if (this.parent) this.parent.children.splice(this.parent.children.indexOf(this), 1); this.isConnected = false; } };
  return el;
}
const ITEM = { matchIndex: -1, aStrokeId: 'a1', bStrokeId: 'b1', a: [100, 100], b: [400, 100], out: [200, 100], in: [300, 100] };
// V: world -> viewBox; here a 90 degree canvas rotation about the origin plus a shift (x' = -y + 600, y' = x).
const V = [0, 1, -1, 0, 600, 0];
function harness(options = {}) {
  const listeners = {}, requests = [], arcs = [];
  const state = Object.assign({ tool: 'select', activeLayerIdx: 1, currentFrame: 2, layers: [{ layerUid: 'L0' }, { layerUid: 'L1' }] }, options.state);
  const info = { instanceId: 'i', documentId: 'd', contentRevision: 7, documentSnapshotId: 'snap-7' };
  const pages = options.pages || [{ atRevision: 7, documentSnapshotId: 'snap-7', from: 0, to: 4, total: 1, items: [ITEM], nextCursor: null }];
  let n = 0;
  const session = { isActive: () => true, info: () => info, requestId: (p) => p + '-' + (++n),
    runResourceQuery: (action) => action({ dispatch: async (request) => { requests.push(request);
      return { apiVersion: 2, ok: true, requestId: request.requestId, result: pages[requests.length - 1] }; } }) };
  const root = {
    state, document: { createElementNS: (ns, tag) => element(tag) },
    addEventListener(type, fn, capture) { (listeners[type] = listeners[type] || []).push({ fn, capture }); },
    removeEventListener(type, fn) { listeners[type] = (listeners[type] || []).filter((l) => l.fn !== fn); },
    NemoNativeObjectProject: { desktop: () => session },
    NemoNativeObjectTween: { desktop: () => ({ layerUid: (i) => state.layers[i].layerUid }) },
    NemoNativeComponentContext: { contextId: () => options.contextId || 'scene-root' },
    NemoNativeTweenUI: { active: () => options.native !== false, arc: (r, edit) => { arcs.push(edit); return Promise.resolve({ status: options.arcStatus || 'applied' }); } },
  };
  Arcs.install(root);
  const svg = element('svg');
  // The canvas is shown at half size: 1 screen px = 2 viewBox units, so every baseline 1/zoom size doubles here.
  const c = { ctx: 'ctx-7', pin: { canvasW: 1000, canvasH: 600 }, bounds: { left: 10, top: 20, width: 500, height: 300 }, V };
  const shown = (options.ids || ['a1']).map((strokeId) => ({ data: { strokeId } }));
  const fire = (type, e) => {
    const event = Object.assign({ button: 0, pointerId: 1, stopped: false, prevented: false, type,
      preventDefault() { this.prevented = true; }, stopImmediatePropagation() { this.stopped = true; } }, e);
    (listeners[type] || []).slice().forEach((l) => l.fn(event));
    return event;
  };
  // Screen point of a world point: world -> viewBox (V) -> screen.
  const screen = (x, y) => { const v = [V[0] * x + V[2] * y + V[4], V[1] * x + V[3] * y + V[5]]; return { clientX: 10 + v[0] / 2, clientY: 20 + v[1] / 2 }; };
  return { root, svg, c, shown, requests, arcs, fire, screen, listeners };
}
const settle = () => new Promise((r) => setImmediate(r));
const group = (h) => h.svg.children.find((x) => x.tag === 'g');

test('the read asks for the selected strokes at the playhead on the active scene layer, pinned to the presented revision', async () => {
  const h = harness({ ids: ['a1', 'x', 'a1'] });
  Arcs.draw(h.root, h.svg, h.c, h.shown);
  await settle();
  assert.equal(h.requests.length, 1);
  assert.deepEqual(h.requests[0].operation, 'query.document.object.tween.arcs');
  assert.deepEqual(h.requests[0].payload, { atRevision: 7, documentSnapshotId: 'snap-7', contextId: 'scene-root', layerUid: 'L1', frame: 2, strokeIds: ['a1', 'x'], cursor: 0 });
  assert.equal(h.requests[0].expectedRevision, undefined);
  // A redraw for the same context reuses the answer; a new context (revision, frame, tool) reads again.
  Arcs.draw(h.root, h.svg, h.c, h.shown);
  await settle();
  assert.equal(h.requests.length, 1);
});

test('one pair draws the baseline renderArcs look in screen pixels, through the rotated canvas transform', async () => {
  const h = harness();
  Arcs.draw(h.root, h.svg, h.c, h.shown);
  await settle();
  const g = group(h);
  assert.deepEqual(g.children.map((x) => x.tag), ['polyline', 'circle', 'circle', 'line', 'circle', 'line', 'circle']);
  const [arc, dotA, dotB, outLine, outHandle, , inHandle] = g.children;
  assert.equal(arc.attrs.stroke, '#ff6b6b');
  assert.equal(arc.attrs['stroke-opacity'], '0.6');
  assert.equal(arc.attrs['stroke-width'], '4');
  assert.equal(arc.attrs['stroke-dasharray'], '12 8');
  assert.equal(arc.attrs.points.split(' ').length, 25);
  assert.equal(arc.attrs.points.split(' ')[0], '500,100'); // world (100, 100) under V
  assert.deepEqual([dotA.attrs.cx, dotA.attrs.cy, dotA.attrs.r, dotA.attrs.opacity], ['500', '100', '8', '0.8']);
  assert.deepEqual([dotB.attrs.cx, dotB.attrs.cy], ['500', '400']);
  assert.deepEqual([outLine.attrs.x2, outLine.attrs.y2, outLine.attrs['stroke-width'], outLine.attrs['stroke-opacity']], ['500', '200', '2', '0.5']);
  assert.deepEqual([outHandle.attrs.cx, outHandle.attrs.cy, outHandle.attrs.r, outHandle.attrs['fill-opacity'], outHandle.attrs['stroke-width']], ['500', '200', '12', '0.95', '4']);
  assert.deepEqual([inHandle.attrs.cx, inHandle.attrs.cy], ['500', '300']);
});

test('several pairs draw white and faint, and every page of the read is collected', async () => {
  const second = Object.assign({}, ITEM, { matchIndex: 0, aStrokeId: 'a2' });
  const h = harness({ ids: ['a1', 'a2'], pages: [
    { atRevision: 7, documentSnapshotId: 'snap-7', from: 0, to: 4, total: 2, items: [ITEM], nextCursor: 1 },
    { atRevision: 7, documentSnapshotId: 'snap-7', from: 0, to: 4, total: 2, items: [second], nextCursor: null }] });
  Arcs.draw(h.root, h.svg, h.c, h.shown);
  await settle();
  assert.deepEqual(h.requests.map((r) => r.payload.cursor), [0, 1]);
  const g = group(h);
  assert.equal(g.children.length, 14);
  assert.equal(g.children[0].attrs.stroke, '#ffffff');
  assert.equal(g.children[0].attrs['stroke-opacity'], '0.3');
  assert.equal(g.children[4].attrs.r, '6');
});

test('nothing is read or drawn off the Select tool, off the native owner, inside a component, or with no selection', async () => {
  for (const options of [{ state: { tool: 'pen' } }, { native: false }, { contextId: 'native-component:1:0' }, { ids: [] }]) {
    const h = harness(options);
    Arcs.draw(h.root, h.svg, h.c, h.shown);
    await settle();
    assert.equal(h.requests.length, 0, JSON.stringify(options));
    assert.equal(group(h), undefined);
  }
});

test('a handle drag previews locally and the drop sends ONE arc command with the offset from its anchor', async () => {
  const h = harness();
  Arcs.draw(h.root, h.svg, h.c, h.shown);
  await settle();
  const miss = h.fire('pointerdown', h.screen(250, 140)); // 40 world px = 20 screen px from the out handle
  assert.equal(miss.stopped, false);
  const grab = h.fire('pointerdown', h.screen(205, 104)); // within 14 screen px of the out handle (200, 100)
  assert.equal(grab.stopped, true, 'the press is taken before the Select tool sees it');
  h.fire('pointermove', h.screen(220, 40));
  assert.deepEqual([group(h).children[4].attrs.cx, group(h).children[4].attrs.cy], ['560', '220']);
  assert.deepEqual(h.arcs, [], 'nothing is sent while dragging');
  h.fire('pointermove', h.screen(230, 50));
  h.fire('pointerup', h.screen(230, 50));
  assert.equal(h.arcs.length, 1);
  const edit = h.arcs[0];
  assert.deepEqual({ layer: edit.layer, from: edit.from, to: edit.to, matchIndex: edit.matchIndex, which: edit.which }, { layer: 1, from: 0, to: 4, matchIndex: -1, which: 'out' });
  assert.ok(Math.abs(edit.offset[0] - 130) < 1e-9 && Math.abs(edit.offset[1] + 50) < 1e-9, JSON.stringify(edit.offset));
  assert.deepEqual(h.listeners.pointermove, [], 'the drag listeners are released');
});

test('the in handle is measured from the B anchor; a press without a move and a refused drop write nothing lasting', async () => {
  const h = harness({ arcStatus: 'refused' });
  Arcs.draw(h.root, h.svg, h.c, h.shown);
  await settle();
  h.fire('pointerdown', h.screen(300, 100));
  h.fire('pointerup', h.screen(300, 100));
  assert.deepEqual(h.arcs, []);
  h.fire('pointerdown', h.screen(300, 100));
  h.fire('pointermove', h.screen(310, 130));
  h.fire('pointerup', h.screen(310, 130));
  await settle();
  assert.equal(h.arcs[0].which, 'in');
  assert.ok(Math.abs(h.arcs[0].offset[0] + 90) < 1e-9 && Math.abs(h.arcs[0].offset[1] - 30) < 1e-9, JSON.stringify(h.arcs[0].offset));
  const handle = group(h).children[6];
  assert.deepEqual([handle.attrs.cx, handle.attrs.cy], ['500', '300'], 'the refused drop puts the handle back');
});
