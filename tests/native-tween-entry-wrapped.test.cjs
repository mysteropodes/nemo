'use strict';
// PR #2881 review blocker: SM.generateTweens / setResamplePts / setTweenStep are wrapped legacy writers (tween family,
// legacy-writer-families.json) that refuse on a native project before their body runs. This test installs the REAL
// native-opacity-legacy-surface wrapWriter + allowLegacyWrite over SM, then drives the REAL entry points (timeline.js shortcut
// dispatch and panel listeners, the native bar menu item) and proves each reaches the native tween command with the panel's
// Step / Resample values, while no wrapped legacy writer body ever runs.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const Surface = require('../src/js/adapters/native-opacity-legacy-surface.js');
const TweenUI = require('../src/js/adapters/native-object-tween-ui.js');
const Menu = require('../src/js/adapters/native-layer-range-menu.js');
const families = require('../engineering/application/legacy-writer-families.json');

const timeline = fs.readFileSync(path.join(__dirname, '../src/js/timeline.js'), 'utf8');
function fn(name) {
  const start = timeline.indexOf('function ' + name + '(');
  assert.ok(start >= 0, name);
  let end = timeline.indexOf('{', start) + 1, depth = 1;
  while (depth) { if (timeline[end] === '{') depth++; if (timeline[end] === '}') depth--; end++; }
  return timeline.slice(start, end);
}
function listener(id) {
  const line = timeline.split('\n').find((l) => l.startsWith("document.getElementById('" + id + "').addEventListener("));
  assert.ok(line, id + ' listener');
  return line;
}
const CURVE = [{ x: 0, y: 0 }, { x: 1, y: 1 }];
const TWEEN_WRITERS = (function find(node) {
  if (Array.isArray(node)) return node.map(find).find(Boolean);
  if (node && typeof node === 'object') return node.family === 'tween' ? node.entries.timeline : find(Object.values(node));
  return null;
}(families));

function host(native) {
  const legacy = [], sent = [], toasts = [], nodes = {};
  const win = {
    legacy, sent, toasts, nodes,
    state: { activeLayerIdx: 0, layers: [{ layerUid: 'L0' }, { layerUid: 'L1' }], resamplePts: 50, tweenStep: 1, tweenSkipManual: true, easingCurve: { points: CURVE } },
    showToast: (m) => toasts.push(m),
    SM: { t: (k) => k, setActiveLayer(i) { win.state.activeLayerIdx = i; } },
    NemoNativeTweenUI: TweenUI,
    NemoNativeObjectProject: { desktop: () => (native ? { isActive: () => true } : null) },
    NemoNativeObjectTween: { desktop: () => ({ layerUid: (i) => win.state.layers[i].layerUid, declared: () => true,
      generate: (uid, scope, options) => { sent.push({ uid, scope, options }); return Promise.resolve({ applied: true }); } }) },
    document: { getElementById: (id) => nodes[id] || (nodes[id] = { addEventListener(type, handler) { this[type] = handler; } }) },
  };
  if (native) win.__TAURI__ = { core: { invoke() {} } };
  TWEEN_WRITERS.forEach((name) => { win.SM[name] = function () { legacy.push(name); if (name === 'setTweenStep') win.state.tweenStep = parseInt(arguments[0]); if (name === 'setResamplePts') win.state.resamplePts = arguments[0]; return 'legacy'; }; });
  if (native) TWEEN_WRITERS.forEach((name) => Surface.wrapWriter(win.SM, name, (kind) => Surface.allowLegacyWrite(win, kind), 'timeline-' + name, null, () => null));
  win.window = win;
  vm.createContext(win);
  vm.runInContext(fn('runCommandShortcutAction') + '\n' + ['btn-tw', 'p-step', 'p-resamp'].map(listener).join('\n'), win);
  return win;
}
const settle = () => new Promise((done) => setImmediate(done));

test('the tween family is wrapped: on a native project the SM writers refuse before their body runs', () => {
  assert.deepEqual(['generateTweens', 'setResamplePts', 'setTweenStep'].filter((n) => !TWEEN_WRITERS.includes(n)), []);
  const win = host(true);
  assert.equal(win.SM.generateTweens(), false);
  assert.equal(win.SM.setTweenStep('4'), false);
  assert.equal(win.SM.setResamplePts(80), false);
  assert.deepEqual([win.legacy, win.sent, win.state.tweenStep, win.state.resamplePts], [[], [], 1, 50]);
});

test('native project: shortcut, panel button and bar menu item each send the native tween command; no legacy writer runs', async () => {
  const win = host(true);
  vm.runInContext("runCommandShortcutAction('cmdTween',{preventDefault(){}})", win);
  win.nodes['btn-tw'].click();
  let items = null;
  win.showContextMenu = (x, y, list) => { items = list; };
  Menu.open(win, { clientX: 1, clientY: 2 }, { li: 1, uid: 'L1', selection: [{ layerUid: 'L1', part: 'both' }], rows: [], setSelection() {} });
  items.find((i) => i.label === 'Generate / redo the tween').action();
  await settle();
  assert.deepEqual(win.sent.map((s) => s.uid), ['L0', 'L0', 'L1'], 'the bar item tweens the bar layer');
  assert.deepEqual(win.legacy, []);
  assert.deepEqual(win.toasts, []);
});

test('native project: the Step and Resample fields take effect on the native command without the legacy setters', async () => {
  const win = host(true);
  win.nodes['p-step'].change.call({ value: '3' });
  win.nodes['p-resamp'].input.call({ value: '120' });
  assert.deepEqual([win.state.tweenStep, win.state.resamplePts], [3, 120]);
  win.nodes['p-step'].change.call({ value: 'x' });
  assert.equal(win.state.tweenStep, 3, 'a non-numeric field leaves the panel value');
  win.nodes['btn-tw'].click();
  await settle();
  assert.equal(win.sent.length, 1);
  assert.deepEqual([win.sent[0].options.step, win.sent[0].options.resamplePoints, win.sent[0].options.skipManual], [3, 120, true]);
  assert.deepEqual(win.legacy, []);
});

test('a native project whose tween session is missing reports unavailable; the legacy writer still never runs', async () => {
  const win = host(true);
  win.NemoNativeObjectTween = { desktop: () => null };
  const result = await win.NemoNativeTweenUI.entry(win);
  assert.deepEqual([result.status, result.code], ['unavailable', TweenUI.CODES.session]);
  assert.equal(win.toasts.length, 1);
  assert.deepEqual([win.legacy, win.sent], [[], []]);
});

test('without a native project the same entry points keep the baseline SM path', () => {
  const win = host(false);
  vm.runInContext("runCommandShortcutAction('cmdTween',{preventDefault(){}})", win);
  win.nodes['btn-tw'].click();
  win.nodes['p-step'].change.call({ value: '5' });
  win.nodes['p-resamp'].input.call({ value: '70' });
  assert.deepEqual(win.legacy, ['generateTweens', 'generateTweens', 'setTweenStep', 'setResamplePts']);
  assert.deepEqual([win.state.tweenStep, win.state.resamplePts, win.sent], [5, 70, []]);
});
