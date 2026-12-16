'use strict';
// The timeline of an ENTERED component (native-component-grid.js paint): a row read refused while another queued command hides the
// presentation (a BPM edit inside the component reads the composition settings right after its write) is asked again on its own, as the
// scene rows are, so the component's key cells come back without re-entering it. Only the DOM and the pinned reads are simulated.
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
async function fire(b) { const due = b.timers.splice(0); due.forEach((t) => { assert.equal(t.ms, 250); t.fn(); }); await turn(); await turn(); }

test('an entered component row whose cells read was refused is asked again on its own and painted', async () => {
  const b = bench({ cells: [null, null, RUNS], range: [{ range: { rawInPoint: 0, rawOutPoint: 3, hasCustomRange: false, hasTimeLink: false } }] });
  assert.equal(Grid.paint(b.host, b.st, b.ports, false), true); await turn(); await turn();
  assert.deepEqual(b.cells(), ['fc', 'fc cur', 'fc', 'fc'], 'refused: blank, never a guess');
  assert.equal(b.timers.length, 1, 'one retry is scheduled for the refused row');
  await fire(b); assert.deepEqual(b.cells(), ['fc', 'fc cur', 'fc', 'fc']);
  await fire(b);
  assert.deepEqual(b.cells(), ['fc kf-full', 'fc cur span-full', 'fc span-full', 'fc span-full span-end'], 'the key cells come back without a new paint');
  assert.equal(b.timers.length, 0, 'an answered row is not asked again');
  assert.deepEqual(b.asked.filter((k) => k === 'range'), ['range'], 'the answered range is not asked again');
});

test('the retries are bounded and stop once the entered view is gone', async () => {
  const b = bench({ cells: [null], range: [{ range: { rawInPoint: 0, rawOutPoint: 3, hasCustomRange: false, hasTimeLink: false } }] });
  Grid.paint(b.host, b.st, b.ports, false); await turn(); await turn();
  for (let i = 0; i < 12; i += 1) await fire(b);
  assert.equal(b.asked.filter((k) => k === 'cells').length, 9, 'the first read and eight retries');
  const c = bench({ cells: [null], range: [null] });
  Grid.paint(c.host, c.st, c.ports, false); await turn(); await turn();
  c.leave(); await fire(c);
  assert.deepEqual(c.asked, ['cells', 'range'], 'a context left meanwhile is not asked again');
});
