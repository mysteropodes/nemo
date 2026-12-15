'use strict';
// #2371: the Curve editor (#btn-mgraph) and the Revision view cycle (#btn-revision-view) on a native object project, with the real motion-graph.js and the
// real unavailable adapter in a vm. The Curve editor now has a native owner (native-motion-graph.js, tests/native-motion-graph.test.cjs): its gestures open
// the native editor. The Revision view cycle now has a native owner too (native-review-view.js): on a native project the click cycles the view and asks
// the native session for one more preview, with no legacy repaint and no toast. A legacy project behaves as the baseline.
const test = require('node:test'), assert = require('node:assert/strict');
const fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const Unavailable = require('../src/js/adapters/native-inspector-unavailable.js');
const SRC = (f) => fs.readFileSync(path.join(__dirname, '..', 'src/js', f), 'utf8');


class El {
  constructor(id, doc) { this.id = id; this.doc = doc; this.listeners = {}; this.dataset = {}; this.style = {}; this.attrs = {}; this.title = ''; this.textContent = ''; this.children = [];
    const set = new Set(); this.classList = { toggle: (c, on) => { (on === undefined ? !set.has(c) : on) ? set.add(c) : set.delete(c); }, contains: (c) => set.has(c), add: (c) => set.add(c), remove: (c) => set.delete(c) }; }
  addEventListener(type, fn) { (this.listeners[type] = this.listeners[type] || []).push(fn); }
  setAttribute(k, v) { this.attrs[k] = String(v); }
  removeAttribute(k) { delete this.attrs[k]; }
  appendChild(c) { c.parentNode = this; this.children.push(c); return c; }
  querySelector() { return null; }
  querySelectorAll() { return []; }
  get innerHTML() { return ''; }
  set innerHTML(_) {}
  getBoundingClientRect() { return { left: 0, top: 0, right: 0, bottom: 0, width: 0, height: 0 }; }
  dispatch(type, extra) {
    const event = Object.assign({ type, target: this, stopped: false, prevented: false, stopImmediatePropagation() { this.stopped = true; }, stopPropagation() {}, preventDefault() { this.prevented = true; } }, extra);
    for (const fn of this.doc.capture[type] || []) { if (event.stopped) break; fn(event); }
    if (!event.stopped) for (const fn of this.listeners[type] || []) { fn.call(this, event); if (event.stopped) break; }
    return event;
  }
}
function world(native) {
  const doc = { capture: {}, bubble: {}, nodes: new Map(), readyState: 'complete',
    addEventListener(type, fn, cap) { const t = cap ? doc.capture : doc.bubble; (t[type] = t[type] || []).push(fn); },
    getElementById(id) { return doc.nodes.get(id) || null; },
    createElement() { return new El(null, doc); }, querySelector() { return null; }, querySelectorAll() { return []; } };
  ['btn-mgraph', 'btn-revision-view', 'frame-grid', 'fg-wrap'].forEach((id) => doc.nodes.set(id, new El(id, doc)));
  const toasts = [], calls = [];
  const win = { document: doc, FC: 30, toasts, calls, showToast: (m) => toasts.push(m), NemoNativeSelectionStyle: { native: () => native },
    NemoSelectCanvasIntent: { objectProject: () => native }, NemoNativeViewAids: { presentAgain: (root, refused) => calls.push(refused ? 'presentAgain' : 'presentAgain?') },
    SMMotion: new Proxy({}, { get(_, k) { return () => { calls.push('SMMotion.' + String(k)); return []; }; } }), SMEngineBridge: { renderNow: () => calls.push('renderNow') }, addEventListener() {}, SM: { t: (k) => k }, state: { totalFrames: 10, layers: [], activeLayerIdx: 0 } };
  win.window = win;
  const ctx = vm.createContext(Object.assign(win, { console, requestAnimationFrame: (f) => f() }));
  vm.runInContext(SRC('adapters/native-inspector-unavailable.js'), ctx);
  vm.runInContext(SRC('adapters/native-review-owner.js'), ctx);
  vm.runInContext(SRC('adapters/native-review-view.js'), ctx);
  vm.runInContext(SRC('motion-graph.js'), ctx);
  (doc.bubble.DOMContentLoaded || []).forEach((fn) => fn());
  win.NemoNativeInspectorUnavailable.sync(win);
  return { win, doc, toasts, calls, ctx };
}

test('native: the Curve editor is no longer refused; every gesture opens the native editor (no toast, no legacy holder read)', () => {
  const { win, doc, toasts, calls, ctx } = world(true);
  ['adapters/native-motion-graph-model.js', 'adapters/native-motion-graph.js'].forEach((f) => vm.runInContext(SRC(f), ctx));
  vm.runInContext(SRC('animation/curve.js'), ctx);
  const b = doc.nodes.get('btn-mgraph'), grid = doc.nodes.get('frame-grid');
  assert.equal(b.attrs['aria-disabled'], undefined);
  assert.equal(b.dispatch('click', {}).stopped, false);
  assert.equal(win.SMMotionGraph.isOn(), true);
  assert.equal(grid.style.visibility, 'hidden');
  b.dispatch('contextmenu', {});
  assert.equal(win.SMMotionGraph.mode(), 'speed');
  assert.equal(win.SMMotionGraph.toggle(), false); // Shift+F3 goes through toggle()
  assert.equal(grid.style.visibility, '');
  assert.deepEqual(toasts, []);
  assert.deepEqual(calls, [], 'no legacy holder, no legacy repaint');
});

test('legacy: the Curve editor behaves as the baseline (click hides the grid, click again restores it, no toast)', () => {
  const { win, doc, toasts } = world(false);
  const b = doc.nodes.get('btn-mgraph');
  assert.equal(b.attrs['aria-disabled'], undefined);
  assert.equal(b.dispatch('click', {}).prevented, false);
  assert.equal(win.SMMotionGraph.isOn(), true);
  assert.equal(doc.nodes.get('frame-grid').style.visibility, 'hidden');
  b.dispatch('contextmenu', {});
  assert.equal(win.SMMotionGraph.mode(), 'speed');
  b.dispatch('click', {});
  assert.equal(win.SMMotionGraph.isOn(), false);
  assert.equal(doc.nodes.get('frame-grid').style.visibility, '');
  assert.deepEqual(toasts, []);
});

// The real timeline.js handler, extracted textually: it is one statement in a 11k-line file.
function revisionHandler(win, state) {
  const src = SRC('timeline.js');
  const start = src.indexOf("document.getElementById('btn-revision-view').addEventListener('click',function(){");
  const end = src.indexOf("document.getElementById('btn-os-outline')", start);
  assert.ok(start > 0 && end > start);
  const body = src.slice(start, end).replace("document.getElementById('btn-revision-view').addEventListener('click',", '(').replace(/\);\s*$/, ')');
  const REVISION_VIEW_LABELS = { all: 'Tout', mine: 'Mes traits', revisions: 'Corrections' }, REVISION_VIEW_ORDER = ['all', 'mine', 'revisions'];
  return vm.runInContext(body, Object.assign(win, { state, REVISION_VIEW_LABELS, REVISION_VIEW_ORDER }));
}
test('native: the Revision view cycles like the baseline and rides the next native preview; legacy still cycles', () => {
  for (const native of [true, false]) {
    const w = world(native), state = { revisionView: 'all' }, btn = w.doc.nodes.get('btn-revision-view');
    const handler = revisionHandler(w.win, state);
    handler.call(btn);
    if (native) {
      assert.equal(state.revisionView, 'mine');
      assert.equal(btn.textContent, 'Mes traits');
      assert.equal(btn.classList.contains('active'), true);
      assert.deepEqual(w.toasts, []);
      assert.deepEqual(w.calls, ['presentAgain'], 'one more native preview, no legacy renderNow');
      assert.equal(btn.attrs['aria-disabled'], undefined);
      assert.equal(btn.dispatch('click', {}).stopped, false, 'no capture guard refuses it');
    } else {
      assert.equal(state.revisionView, 'mine');
      assert.equal(btn.textContent, 'Mes traits');
      assert.deepEqual(w.toasts, []);
      assert.deepEqual(w.calls, ['renderNow']);
    }
  }
});
