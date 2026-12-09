'use strict';
// Baseline tween-creation entry points stay reachable on a native project and route only to SM.generateTweens
// (-> NemoNativeTweenUI.generate): the cmdTween shortcut target and the native layer-bar context menu item.
const test = require('node:test');
const assert = require('node:assert/strict');
const Targets = require('../src/js/application/shortcut-targets.js');
const Menu = require('../src/js/adapters/native-layer-range-menu.js');

test('cmdTween is a native shortcut target, not an unavailable refusal', () => {
  assert.equal(Targets.target({}, 'cmdTween').kind, 'native');
  const notices = [];
  assert.equal(Targets.allow({ __TAURI__: { core: {} }, showToast: (m) => notices.push(m) }, 'cmdTween'), true);
  assert.deepEqual(notices, []);
});

function menuFor(view, SM) {
  let shown = null;
  const host = { SM, state: { activeLayerIdx: 0 }, showContextMenu: (x, y, items) => { shown = items; }, NemoNativeLayerParent: null };
  Menu.open(host, { clientX: 1, clientY: 2 }, view);
  return shown;
}

test('the native layer-bar menu offers the tween item and runs generateTweens on the bar layer', () => {
  const calls = [];
  const SM = { generateTweens: () => calls.push('generate'), setActiveLayer: (i) => calls.push('active:' + i), t: (k) => (k === 'ctxRegenerateTween' ? 'Generer le tween' : k) };
  const items = menuFor({ li: 2, uid: 'u', selection: [{ layerUid: 'u', part: 'both' }], rows: [], setSelection() {} }, SM);
  const item = items.find((i) => i.label === 'Generer le tween');
  assert.ok(item, 'tween item present');
  item.action();
  assert.deepEqual(calls, ['active:2', 'generate']);
});

test('a component bar view (its own send) gets no tween item, nor a host without generateTweens', () => {
  const a = menuFor({ li: 0, uid: 'u', send() {}, selection: [], rows: [], setSelection() {} }, { generateTweens() {}, t: (k) => k });
  assert.equal(a.some((i) => i.label === 'ctxRegenerateTween'), false);
  const b = menuFor({ li: 0, uid: 'u', selection: [], rows: [], setSelection() {} }, { t: (k) => k });
  assert.equal(b.some((i) => i.label === 'ctxRegenerateTween'), false);
});
