'use strict';
// The timeline of an ENTERED component in Motion (baseline motion.js enterComponentLayer + layer-inout.js, 1065e9d8): the component's layers are
// ordinary Motion rows, the in/out bar and no frame cells, exactly as the scene's Motion rows (native-component-grid.js paintScene). The cells are
// still read so the legacy frame facts of the component (layer.frames) stay the same in both modes. Only the DOM and the pinned reads are simulated.
const test = require('node:test'), assert = require('node:assert/strict');
const Grid = require('../src/js/adapters/native-component-grid.js');
const turn = () => new Promise(setImmediate);
class El {
  constructor(tag) {
    this.tagName = tag; this.children = []; this.dataset = {}; this.className = ''; this.textContent = ''; this.hidden = false; this.parentNode = null; this.listeners = {};
    const props = {}; this.style = { setProperty(k, v) { props[k] = v; }, props };
    const self = this; this.classList = { add(c) { if (!self.className.split(' ').includes(c)) self.className = (self.className + ' ' + c).trim(); },
      remove(c) { self.className = self.className.split(' ').filter((x) => x && x !== c).join(' '); }, contains(c) { return self.className.split(' ').includes(c); },
      toggle(c, on) { if (on) this.add(c); else this.remove(c); } };
  }
  get ownerDocument() { return doc; }
  appendChild(x) { this.children.push(x); x.parentNode = this; return x; }
  replaceChildren(...nodes) { this.children.forEach((c) => { c.parentNode = null; }); this.children = []; nodes.forEach((n) => this.appendChild(n)); }
  addEventListener(type, fn) { (this.listeners[type] = this.listeners[type] || []).push(fn); }
  setAttribute() {}
  querySelector(sel) { const cls = sel.slice(1); return this.children.find((c) => c.className.split(' ').includes(cls)) || null; }
}
const nodes = { 'layer-list': new El('div'), 'frame-hdr': new El('div'), 'frame-grid': new El('div') };
const doc = { createElement: (tag) => new El(tag), getElementById: (id) => nodes[id] || null };
const RUNS = [[0, 1, 'key', 0, true, false], [1, 3, 'held', 0, true, false]];
function bench(answers) {
  const timers = [];
  const host = { document: doc, FC: 10, state: { appMode: 'anim2d', currentFrame: 1, activeLayerIdx: 0, waIn: 0, waOut: 3 }, _layerSel: [0],
    setTimeout: (fn, ms) => { timers.push({ fn, ms }); return timers.length; } };
  const st = { name: 'Comp', totalFrames: 4, rows: [{ layerUid: 'in-1', name: 'Inner', layerKind: 'drawing' }] };
  let live = true;
  const asked = [];
  const ports = { current: () => live, select() {}, read: (kind, uid) => { asked.push(kind); const list = answers[kind]; return Promise.resolve(list.length > 1 ? list.shift() : list[0]); } };
  return { host, st, ports, asked, timers, leave() { live = false; }, cells: () => nodes['frame-grid'].children[0].nativeCells.map((c) => c.className) };
}
const RANGE = { range: { rawInPoint: 1, rawOutPoint: 3, hasCustomRange: true, hasTimeLink: false } };
const row = () => nodes['frame-grid'].children[0];
const cellCount = () => row().children.filter((c) => c.className.split(' ').includes('fc')).length;

test('in Motion an entered component row has the in/out bar and no frame cells', async () => {
  const b = bench({ cells: [RUNS], range: [RANGE] });
  b.host.state.appMode = 'motion';
  assert.equal(Grid.paint(b.host, b.st, b.ports, false), true); await turn(); await turn();
  assert.equal(cellCount(), 0, 'no .fc cell in a Motion row');
  assert.ok(row().querySelector('.layer-inout-bar'), 'the in/out bar is painted');
  assert.equal(row().querySelector('.layer-inout-bar').style.left, '10px', 'at the layer in point');
  assert.deepEqual(b.asked.sort(), ['cells', 'range'], 'both reads are still asked');
  assert.deepEqual(b.st.rows[0].frames.map((f) => f.isKeyframe), [true, false, false, false], 'the legacy frame facts follow the cells read');
});

test('a frame-only paint after a mode switch repaints the rows in the new skin', async () => {
  const b = bench({ cells: [RUNS], range: [RANGE] });
  Grid.paint(b.host, b.st, b.ports, false); await turn(); await turn();
  assert.equal(cellCount(), 4, 'Animation 2D: one cell per frame');
  b.host.state.appMode = 'motion';
  Grid.paint(b.host, b.st, b.ports, true); await turn(); await turn();
  assert.equal(cellCount(), 0, 'Motion: the cells are gone');
  b.host.state.appMode = 'anim2d';
  Grid.paint(b.host, b.st, b.ports, true); await turn(); await turn();
  assert.equal(cellCount(), 4, 'back in Animation 2D the cells are painted again');
});
