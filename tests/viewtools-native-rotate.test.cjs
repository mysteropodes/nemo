'use strict';
const test = require('node:test'), assert = require('node:assert/strict'), fs = require('node:fs'), vm = require('node:vm');
// The actual viewtools-bridge.js on a controlled canvas area. Native ownership and the legacy engine are controlled ports.
function fixture({ native, engine = true, tool = 'rotate', alt = false, active = true, refuse = false }) {
  const handlers = {}, toasts = [], writes = [], renders = [], begins = [], updates = [];
  const area = { addEventListener(type, fn) { handlers[type] = fn; } };
  const canvas = { getBoundingClientRect: () => ({ left: 0, top: 0, width: 800, height: 450 }) };
  const state = { tool, altDown: alt, spaceDown: false, playing: false, canvasW: 800, canvasH: 450, canvasRotation: 0 };
  const view = { zoom: 1, center: { x: 400, y: 225 }, projectToView: p => p, viewToProject: p => p };
  const token = Object.freeze({ kind: 'rotate' });
  const session = { blocksLegacy: () => native, isActive: () => active,
    beginViewportNavigation(kind, point) { begins.push([kind, point]); return refuse ? null : token; },
    updateViewportNavigation(t, point, snap) { updates.push([t === token, point, snap]); return Promise.resolve(); } };
  const root = { state, view, Point: function (x, y) { this.x = x; this.y = y; }, readyState: 'complete', showToast: text => toasts.push(text),
    SMEngineBridge: { isEnabled: () => engine, suspend() { writes.push('suspend'); }, resume() { writes.push('resume'); }, renderNow: flag => renders.push(flag === true ? 'viewport' : 'full') },
    NemoNativeObjectProject: { desktop: () => session }, addEventListener() {},
    document: { readyState: 'complete', getElementById: id => id === 'canvas-area' ? area : id === 'drawing-canvas' ? canvas : null, addEventListener() {} } };
  root.window = root; const context = vm.createContext(root);
  vm.runInContext(fs.readFileSync(require.resolve('../src/js/viewtools-bridge.js'), 'utf8'), context, { filename: 'viewtools-bridge.js' });
  function pointer(type, extra) {
    const event = { type, clientX: 400, clientY: 225, shiftKey: false, altKey: alt, stopped: false, prevented: false,
      stopImmediatePropagation() { this.stopped = true; }, preventDefault() { this.prevented = true; }, ...extra };
    handlers[type](event); return event;
  }
  return { state, toasts, writes, renders, begins, updates, pointer, handlers };
}
const flush = () => new Promise((resolve) => setImmediate(resolve));
test('native Rotate tool drives the native view rotation token and writes no document, legacy view or render', async () => {
  const f = fixture({ native: true });
  const down = f.pointer('pointerdown', { clientX: 500, clientY: 225 });
  assert(down.stopped && down.prevented); assert.equal(JSON.stringify(f.begins), JSON.stringify([['rotate', { x: 500, y: 225 }]]));
  assert(f.pointer('pointermove', { clientX: 400, clientY: 325 }).stopped);
  assert(f.pointer('pointermove', { clientX: 300, clientY: 225, shiftKey: true }).stopped);
  await flush();
  assert.equal(JSON.stringify(f.updates), JSON.stringify([[true, { x: 400, y: 325 }, false], [true, { x: 300, y: 225 }, true]]));
  assert(f.pointer('pointerup').stopped);
  assert.deepEqual(f.toasts, []); assert.equal(f.state.canvasRotation, 0, 'no legacy rotation state'); assert.deepEqual(f.writes, []); assert.deepEqual(f.renders, []);
  assert(!f.pointer('pointermove').stopped, 'a finished gesture no longer consumes moves');
  await flush(); assert.equal(f.updates.length, 2);
  f.pointer('pointerdown'); f.pointer('pointerup'); assert.equal(f.begins.length, 2, 'every new gesture asks for a fresh token');
});
test('a refused or inactive native owner consumes the rotate gesture silently and still writes nothing', async () => {
  for (const options of [{ refuse: true }, { active: false }]) {
    const f = fixture({ native: true, ...options });
    assert(f.pointer('pointerdown').stopped); assert(f.pointer('pointermove', { clientX: 10, clientY: 10 }).stopped); f.pointer('pointerup');
    await flush();
    assert.deepEqual(f.updates, []); assert.deepEqual(f.toasts, []); assert.equal(f.state.canvasRotation, 0); assert.deepEqual(f.renders, []);
  }
});
test('native Alt-drag rotate shortcut is routed only where Alt has no other native meaning', () => {
  const f = fixture({ native: true, tool: 'eyedropper', alt: true });
  assert(f.pointer('pointerdown').stopped); assert.equal(f.begins.length, 1); f.pointer('pointermove'); f.pointer('pointerup');
  assert.equal(f.state.canvasRotation, 0); assert.deepEqual(f.renders, []);
  for (const tool of ['select', 'subselect', 'pen', 'rig', 'fsselect', 'draw', 'fillbrush', 'fill', 'eraser']) {
    const g = fixture({ native: true, tool, alt: true });
    assert(!g.pointer('pointerdown').stopped, tool + ' keeps its own Alt gesture'); assert.deepEqual(g.begins, []);
  }
  for (const tool of ['line', 'rect', 'ellipse', 'star', 'speechbubble', 'text', 'comment']) {
    const g = fixture({ native: true, tool, alt: true });
    assert(g.pointer('pointerdown').stopped, tool + ' rotates the view on Alt-drag like the baseline'); assert.equal(g.begins.length, 1, tool);
    assert(g.pointer('pointermove', { clientX: 300 }).stopped); g.pointer('pointerup'); assert.equal(g.state.canvasRotation, 0, tool);
    const plain = fixture({ native: true, tool, alt: false });
    assert(!plain.pointer('pointerdown').stopped, tool + ' without Alt is untouched'); assert.deepEqual(plain.begins, []);
  }
  const space = fixture({ native: true, tool: 'rotate' }); space.state.spaceDown = true;
  space.pointer('pointerdown'); assert.deepEqual(space.begins, [], 'Space-pan keeps priority over the rotate tool');
});
test('legacy projects keep the engine-backed rotate gesture and native ownership does not depend on the legacy engine flag', () => {
  const legacy = fixture({ native: false });
  legacy.pointer('pointerdown', { clientX: 500, clientY: 225 }); legacy.pointer('pointermove', { clientX: 400, clientY: 325 });
  assert.notEqual(legacy.state.canvasRotation, 0); assert.deepEqual(legacy.begins, []); assert(legacy.renders.includes('viewport'));
  const off = fixture({ native: true, engine: false });
  assert(off.pointer('pointerdown').stopped); assert.equal(off.begins.length, 1);
});
