'use strict';
// Motion "Add marker on layer" on a native project: SMMarkers.addLayerMarker is ONE layer.marker.add at the playhead through
// native-layer-marker-ui.js: the layer-row writes of the pinned session at the scene root, the component command route with the
// held context id inside an entered component (the baseline's swapped state.layers), not the "unavailable" notice it was before.
const test = require('node:test'), assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const source = fs.readFileSync(path.join(__dirname, '../src/js/markers.js'), 'utf8');
const adapter = fs.readFileSync(path.join(__dirname, '../src/js/adapters/native-layer-marker-ui.js'), 'utf8');
function load(options) {
  const notices = [], added = [], el = { addEventListener() {}, appendChild() {}, querySelectorAll: () => [], getElementById: () => null };
  const window = {
    __TAURI__: { core: {} }, state: { currentFrame: 7, totalFrames: 30, layers: [] }, showToast: (m) => notices.push(m),
    SM: { t: (k) => k },
  };
  const component = [];
  if (options.presented) {
    window.NemoNativeComponentContext = { presented: () => ({ contextId: 'sym' }), layers: () => [{ layerUid: 'c0' }, { layerUid: 'c1' }] };
    window.NemoNativeObjectProject = { desktop: () => ({ info: () => ({}), isActive: () => true, requestId: () => 'r', runComponentCommand: () => Promise.resolve() }) };
    window.NemoNativeObjectRigContract = {};
    window.NemoNativeObjectRigCommand = { create: (s, label) => ({ execute: (op, body) => {
      if (options.refuse) return Promise.reject(Object.assign(new Error('x'), { code: 'not_found' }));
      component.push([label, op, body()]); return Promise.resolve({ applied: true });
    } }) };
  }
  if (options.ui) {
    window.NemoNativeLayerRowUi = { native: () => ({
      session: { isActive: () => true, info: () => ({ layers: [{ layerUid: 'u0' }, { layerUid: 'u1' }] }) },
      writes: { addMarker: (uid, frame, name) => { added.push([uid, frame, name]); return Promise.resolve({ ok: true, applied: true }); } },
    }) };
  }
  const document = { readyState: 'complete', addEventListener() {}, getElementById: () => null, querySelectorAll: () => [], createElement: () => ({ style: { setProperty() {} }, addEventListener() {}, appendChild() {} }) };
  window.document = document; window.window = window;
  const context = vm.createContext(Object.assign(window, { document, state: window.state, SM: window.SM, showToast: window.showToast }));
  vm.runInContext(source, context);
  if (options.adapter !== false) vm.runInContext(adapter, context);
  return { window, notices, added, component };
}
test('native Add marker on layer writes one layer.marker.add at the playhead', async () => {
  const h = load({ ui: true });
  assert.equal(h.window.SMMarkers.addLayerMarker(1, h.window.state.currentFrame, ''), null);
  await new Promise(setImmediate);
  assert.deepEqual(h.added, [['u1', 7, '']]);
  assert.deepEqual(h.notices, []);
});
test('native Add marker on layer without a bound native row stays unavailable and writes nothing', async () => {
  const h = load({ ui: false });
  assert.equal(h.window.SMMarkers.addLayerMarker(0, 3, ''), null);
  await new Promise(setImmediate);
  assert.deepEqual(h.added, []);
  assert.deepEqual(h.notices, ['Native markers are unavailable.']);
});
test('inside an entered component the marker is added to the component\'s own row: ONE layer.marker.add with the held context id', async () => {
  const h = load({ ui: true, presented: true });
  assert.equal(h.window.SMMarkers.addLayerMarker(1, 7, ''), null);
  await new Promise(setImmediate);
  assert.deepEqual(h.added, [], 'never a scene root layer');
  assert.deepEqual(JSON.parse(JSON.stringify(h.component)), [['layer-marker', 'command.document.object.layer.marker.add',
    { command: 'object.layer.marker.add', contextId: 'sym', layerUid: 'c1', frame: 7 }]]);
  assert.deepEqual(h.notices, []);
});
test('inside a component a row it no longer lists, or a refused write, is the unavailable notice', async () => {
  const h = load({ ui: true, presented: true });
  h.window.SMMarkers.addLayerMarker(5, 7, '');
  const r = load({ ui: true, presented: true, refuse: true });
  r.window.SMMarkers.addLayerMarker(0, 2, 'x');
  await new Promise(setImmediate); await new Promise(setImmediate);
  assert.deepEqual(h.component, []); assert.deepEqual(h.notices, ['Native markers are unavailable.']);
  assert.deepEqual(r.notices, ['Native markers are unavailable.']);
});
test('without the native layer-marker adapter nothing is written', async () => {
  const h = load({ ui: true, adapter: false });
  h.window.SMMarkers.addLayerMarker(1, 7, '');
  await new Promise(setImmediate);
  assert.deepEqual(h.added, []); assert.deepEqual(h.notices, ['Native markers are unavailable.']);
});
test('a rejected write shows the unavailable notice', async () => {
  const h = load({ ui: true });
  h.window.NemoNativeLayerRowUi.native = () => ({ session: { isActive: () => true, info: () => ({ layers: [{ layerUid: 'u0' }] }) }, writes: { addMarker: () => Promise.reject(new Error('x')) } });
  h.window.SMMarkers.addLayerMarker(0, 1, '');
  await new Promise(setImmediate);
  assert.deepEqual(h.notices, ['Native markers are unavailable.']);
});
