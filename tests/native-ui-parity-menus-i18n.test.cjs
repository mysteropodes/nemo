'use strict';
// 2026-12-16 parity pass on the native desktop app (base: origin/main JavaScript).
// 1. Motion's layer-row menu offers "Add a marker on this layer" (origin/main motion.js:7489); on a native project the entry goes through
//    the real SMMarkers.addLayerMarker (markers.js nativeAddLayerMarker -> native-layer-marker-ui.js), which is ONE layer.marker.add;
//    an entered component's own rows offer it too (native-component-layer-edit.js), writing in the component's context.
// 2. The layer-row and bar menus, the BPM dialog and the Version History list read the app language: English sentences that are their own
//    i18n-native keys, with fr/ja/es rows in i18n-native-labels.js, through the real runtime over the real tables.
const test = require('node:test'), assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
globalThis.NemoNativeObjectLayerLifecycleIntent = require('../src/js/adapters/native-object-layer-lifecycle-intent.js');
const MarkerUi = require('../src/js/adapters/native-layer-marker-ui.js'), CompLayerEdit = require('../src/js/adapters/native-component-layer-edit.js');
const RowUi = require('../src/js/adapters/native-layer-row-ui.js'), RangeMenu = require('../src/js/adapters/native-layer-range-menu.js');
const Labels = require('../src/js/adapters/i18n-native-labels.js'), Runtime = require('../src/js/adapters/i18n-runtime.js');
const F = require('./helpers/native-layer-row-fixture.cjs');
const SRC = path.join(__dirname, '..', 'src', 'js'), AD = path.join(SRC, 'adapters'), read = (...p) => fs.readFileSync(path.join(...p), 'utf8');
const settle = () => new Promise((r) => setTimeout(r, 5));
const LAYERS = [{ layerUid: 'a', name: 'A', kind: 'draw', visible: true }, { layerUid: 'b', name: 'B', kind: 'draw', visible: true }];
const MARKER = 'Add a marker on this layer';

// The real row menu over the fixture session, with the real markers.js loaded on the same host.
function motionHost(mode) {
  const { host } = F.makeHost(), s = F.session(LAYERS);
  host.NemoNativeObjectProject = { desktop: () => s, selectLayerUI: (h, index) => { h._layerSel = [index]; h.state.activeLayerIdx = index; return true; } };
  host.SM = { t: (k) => k }; host.NemoNativeLayerRowUi = RowUi; host.NemoNativeLayerMarkerUi = MarkerUi; host.__TAURI__ = { core: {} };
  Object.assign(host.state, { appMode: mode, currentFrame: 3, totalFrames: 30, layers: [] });
  const doc = { readyState: 'complete', addEventListener() {}, getElementById: () => null, querySelectorAll: () => [],
    createElement: () => ({ style: { setProperty() {} }, addEventListener() {}, appendChild() {} }) };
  vm.runInNewContext(read(SRC, 'markers.js'), { window: host, document: doc, state: host.state, SM: host.SM, showToast: host.showToast });
  return { host, s };
}

test('Motion: the native layer row menu offers "Add a marker on this layer"; it writes ONE layer.marker.add at the playhead', async () => {
  const { host, s } = motionHost('motion');
  assert.equal(typeof host.SMMarkers.addLayerMarker, 'function', 'the real markers.js is loaded');
  const items = RowUi.menuItems(host, 1), entry = items.find((i) => i.label === MARKER);
  assert.ok(entry, items.map((i) => i.label).join(' | '));
  entry.action(); await settle();
  assert.deepEqual(s.requests.map((q) => q.payload), [{ command: 'object.layer.marker.add', layerUid: 'b', frame: 3 }]);
  assert.deepEqual(host.toasts, []);
});

test('Animation 2D: the row menu has no marker entry (the baseline timeline.js row menu has none)', () => {
  const { host } = motionHost('draw');
  assert.equal(RowUi.menuItems(host, 0).some((i) => i.label === MARKER), false);
});

test('a component context that lists no row is the markers.js refusal: a notice and no scene write', async () => {
  const { host, s } = motionHost('motion');
  host.NemoNativeComponentContext = { presented: () => ({ id: 'sym' }), layers: () => [] };
  RowUi.menuItems(host, 0).find((i) => i.label === MARKER).action(); await settle();
  assert.deepEqual(s.requests, []);
  assert.deepEqual(host.toasts, ['Native markers are unavailable.']);
});

test('Motion inside an entered component: the component row menu offers the entry; it writes ONE layer.marker.add in that context', async () => {
  const { host, s } = motionHost('motion'), sent = [];
  host.NemoNativeComponentContext = { presented: () => ({ contextId: 'sym' }), layers: () => [{ layerUid: 'c0' }, { layerUid: 'c1' }], selectLayer() {} };
  host.NemoNativeObjectProject.desktop = () => Object.assign({}, s, { runComponentCommand: () => Promise.resolve() });
  host.NemoNativeObjectRigContract = {};
  host.NemoNativeObjectRigCommand = { create: () => ({ execute: (op, body) => { sent.push([op, body()]); return Promise.resolve({ applied: true }); } }) };
  const menus = [], row = { appendChild() {}, addEventListener: (k, f) => { if (k === 'contextmenu') row.menu = f; } };
  host.showContextMenu = (x, y, items) => menus.push(items); host.document = { createElement: () => ({ addEventListener() {}, style: {} }) };
  CompLayerEdit.decorate(host, row, { layerUid: 'c1', visible: true }, 1);
  row.menu({ preventDefault() {}, clientX: 0, clientY: 0 });
  menus[0].find((i) => i.label === MARKER).action(); await settle();
  assert.deepEqual(sent, [['command.document.object.layer.marker.add', { command: 'object.layer.marker.add', contextId: 'sym', layerUid: 'c1', frame: 3 }]]);
  assert.deepEqual(s.requests, [], 'never a scene root write');
  host.state.appMode = 'draw'; menus.length = 0; row.menu({ preventDefault() {}, clientX: 0, clientY: 0 });
  assert.equal(menus[0].some((i) => i.label === MARKER), false, 'Animation 2D: no marker entry, as on the scene rows');
});

// ---- language
function baseTables() {
  let captured = null; const sandbox = { window: { NemoI18nRuntime: { install(_, I) { captured = I; } } }, document: {}, localStorage: {} };
  vm.runInNewContext(read(SRC, 'i18n.js'), sandbox); return captured;
}
function sm(lang) {
  const window = {}, sandbox = { window };
  for (const f of ['i18n-native.js', 'i18n-native-ui.js', 'i18n-native-text.js', 'i18n-native-select.js', 'i18n-native-labels.js']) vm.runInNewContext(read(AD, f), sandbox);
  const node = { style: {}, classList: { toggle() {}, add() {}, remove() {} }, setAttribute() {}, addEventListener() {} };
  const root = { state: { language: lang }, SM: {}, NemoI18nNative: window.NemoI18nNative }, store = { 'nemo-lang': lang };
  const doc = { readyState: 'complete', querySelectorAll: () => [], getElementById: () => null, querySelector: () => null, documentElement: node, body: node, addEventListener() {} };
  Runtime.install({ root, document: doc, state: () => root.state, storage: () => ({ getItem: (k) => store[k], setItem: (k, v) => { store[k] = v; } }) }, baseTables());
  return root.SM;
}
const barLabels = (lang) => {
  const host = { SM: sm(lang), state: { currentFrame: 0 } }, view = { uid: 'a', li: 0, selection: [{ layerUid: 'a' }, { layerUid: 'b' }], rows: [] };
  return RangeMenu.items(host, view, 0, 0).map((i) => (i.sep ? '-' : i.label));
};

test('the layer bar menu reads the app language: English in English, the baseline French in French', () => {
  assert.deepEqual(barLabels('en'), ['Reset (full duration)', '-', 'Align left (in)', 'Align center', 'Align right (out)', 'Distribute evenly',
    'Stagger…', 'Flip order', 'Select every other one', 'Invert the selection']);
  assert.deepEqual(barLabels('fr'), ['Réinitialiser (pleine durée)', '-', 'Aligner à gauche (in)', 'Aligner au centre', 'Aligner à droite (out)',
    'Distribuer uniformément', 'Échelonner (stagger)…', 'Inverser l’ordre (flip)', 'Sélectionner 1 sur 2', 'Inverser la sélection']);
  for (const lang of ['ja', 'es']) assert.notDeepEqual(barLabels(lang), barLabels('en'), lang);
});

test('every sentence the pass routes has its fr, ja and es row, and English is the sentence itself', () => {
  const routed = [
    'Reset (full duration)', 'Align left (in)', 'Align center', 'Align right (out)', 'Stagger…', 'Delete the tween', 'Propagate this fill → all frames',
    'Expand the folder', 'Collapse the folder', 'Path (Follow Path)…', 'Path: None', '(no path)', 'Time linked to « {name} »', 'Follow Path: choose a path layer first.',
    'Tempo in BPM (0 hides the grid)', 'First beat offset, in frames', '{bpm} BPM — {n} frames per beat', 'Beat {n} (bar {bar}) — frame {f}', 'Beat {n} — frame {f}',
    'Restore this version? The current unsaved document will be replaced.', 'Restore a version', 'No snapshot yet — check back in 30s.',
    'Disk history is only available in the desktop app.', 'Restore', '{n}s ago', '{n} min ago', '{h}h ago', '{h}h{m}min ago'];
  const en = sm('en'), langs = { fr: sm('fr'), ja: sm('ja'), es: sm('es') };
  for (const s of routed) {
    assert.equal(en.t(s), s, 'en: ' + s);
    for (const [lang, t] of Object.entries(langs)) {
      assert.ok(Labels[lang][s], lang + ' row: ' + s);
      assert.equal(t.t(s), Labels[lang][s], lang + ': ' + s);
      for (const slot of s.match(/\{\w+\}/g) || []) assert.ok(Labels[lang][s].includes(slot), lang + ' keeps ' + slot + ': ' + s);
    }
  }
  assert.equal(langs.fr.t('Tempo in BPM (0 hides the grid)'), 'Tempo en BPM (0 pour masquer la grille)', 'the baseline French wording');
});

test('no French literal is left in the routed menus and dialogs of the touched files', () => {
  const files = [[AD, 'native-layer-range-menu.js'], [SRC, 'bpm-grid.js'], [AD, 'project-history-placement.js']];
  const french = /'[^'\n]*(Réinitialiser|Aligner|Distribuer|Échelonner|Inverser|Sélectionner|Supprimer le tween|Propager|Décalage|Tempo en BPM|frames par temps|Temps |Restaurer|Aucun instantané|Historique disque)[^'\n]*'/;
  for (const [dir, f] of files) {
    const code = read(dir, f).split('\n').filter((l) => !/^\s*(\/\/|\/?\*)/.test(l)).join('\n');
    assert.doesNotMatch(code, french, f);
  }
  assert.doesNotMatch(read(SRC, 'project.js'), /'il y a '/, 'project.js relTime');
  assert.doesNotMatch(read(AD, 'native-layer-row-ui.js'), /'(Déplier|Replier) le dossier'/);
});
