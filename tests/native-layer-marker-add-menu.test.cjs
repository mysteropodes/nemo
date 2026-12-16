'use strict';
// Motion "Add marker on layer" on a native project: SMMarkers.addLayerMarker is ONE layer.marker.add at the playhead through
// the layer-row writes of the pinned session, not the "unavailable" notice it was before.
const test = require('node:test'), assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const source = fs.readFileSync(path.join(__dirname, '../src/js/markers.js'), 'utf8');
function load(options) {
  const notices = [], added = [], el = { addEventListener() {}, appendChild() {}, querySelectorAll: () => [], getElementById: () => null };
  const window = {
    __TAURI__: { core: {} }, state: { currentFrame: 7, totalFrames: 30, layers: [] }, showToast: (m) => notices.push(m),
    SM: { t: (k) => k },
  };
  if (options.presented) window.NemoNativeComponentContext = { presented: () => ({ id: 'sym' }) };
  if (options.ui) {
    window.NemoNativeLayerRowUi = { native: () => ({
      session: { isActive: () => true, info: () => ({ layers: [{ layerUid: 'u0' }, { layerUid: 'u1' }] }) },
      writes: { addMarker: (uid, frame, name) => { added.push([uid, frame, name]); return Promise.resolve({ ok: true, applied: true }); } },
    }) };
  }
  const document = { readyState: 'complete', addEventListener() {}, getElementById: () => null, querySelectorAll: () => [], createElement: () => ({ style: { setProperty() {} }, addEventListener() {}, appendChild() {} }) };
  window.document = document; window.window = window;
  vm.runInNewContext(source, Object.assign(window, { document, state: window.state, SM: window.SM, showToast: window.showToast }));
  return { window, notices, added };
}
test('native Add marker on layer writes one layer.marker.add at the playhead', async () => {
  const h = load({ ui: true });
  assert.equal(h.window.SMMarkers.addLayerMarker(1, h.window.state.currentFrame, ''), null);
  await new Promise(setImmediate);
  assert.deepEqual(h.added, [['u1', 7, '']]);
  assert.deepEqual(h.notices, []);
});
test('native Add marker on layer without a bound native row stays unavailable and writes nothing', () => {
  const h = load({ ui: false });
  assert.equal(h.window.SMMarkers.addLayerMarker(0, 3, ''), null);
  assert.deepEqual(h.added, []);
  assert.deepEqual(h.notices, ['Native markers are unavailable.']);
});
test('inside an entered component the marker is refused: no write on a wrong root layer', async () => {
  const h = load({ ui: true, presented: true });
  assert.equal(h.window.SMMarkers.addLayerMarker(1, 7, ''), null);
  await new Promise(setImmediate);
  assert.deepEqual(h.added, []);
  assert.deepEqual(h.notices, ['Native markers are unavailable.']);
});
test('a rejected write shows the unavailable notice', async () => {
  const h = load({ ui: true });
  h.window.NemoNativeLayerRowUi.native = () => ({ session: { isActive: () => true, info: () => ({ layers: [{ layerUid: 'u0' }] }) }, writes: { addMarker: () => Promise.reject(new Error('x')) } });
  h.window.SMMarkers.addLayerMarker(0, 1, '');
  await new Promise(setImmediate);
  assert.deepEqual(h.notices, ['Native markers are unavailable.']);
});
