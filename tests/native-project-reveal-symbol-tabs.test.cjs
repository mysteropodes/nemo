'use strict';
// Mac trial 7d8d0e32: with two project tabs, the component strip (#symbol-tabs: Scene > component) of one project stayed on screen in the
// other. The strip is not part of updateUI, so the REAL File bind reveal (Open, New and the tab switch all pass through it) must redraw it.
// Real modules across the wrap: File.bind, the Project session, the component context and timeline.js renderSymbolTabs (extracted).
const test = require('node:test'), assert = require('node:assert/strict');
const fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const SRC = path.join(__dirname, '..', 'src', 'js');
const Desktop = require('../src/js/adapters/native-object-project-desktop.js');
const Files = require('../src/js/adapters/native-object-project-file.js');
const Project = require('../src/js/adapters/native-object-project.js');
const Context = require('../src/js/adapters/native-component-context.js');
const Component = require('../src/js/adapters/native-object-component.js');
const Workflow = require('../src/js/application/native-object-save-as-workflow.js');
const Ack = require('../src/js/application/native-object-saved-acknowledgement.js');

function element(tag) {
  const kids = [];
  const el = { tagName: tag, className: '', textContent: '', title: '', attributes: {}, setAttribute(k, v) { this.attributes[k] = String(v); }, addEventListener() {},
    appendChild(k) { kids.push(k); return k; }, classList: { contains: () => false } };
  Object.defineProperty(el, 'children', { get: () => kids.slice() });
  Object.defineProperty(el, 'innerHTML', { set() { kids.splice(0); }, get: () => '' });
  return el;
}
const labels = (bar) => bar.children.map((tab) => tab.textContent || tab.children.map((k) => k.textContent).join(''));

function fixture() {
  let installed = false;
  const bar = element('div'), other = element('div');
  const doc = { getElementById: (id) => (id === 'symbol-tabs' ? bar : other), createElement: element };
  const info = () => ({ apiVersion: 2, instanceId: 'instance', documentId: 'document-B', lifecycleGeneration: 1, contentRevision: 0, documentSnapshotId: 'snapshot',
    canvasW: 320, canvasH: 180, fps: 24, totalFrames: 21, documentDigest: 'a'.repeat(64), byteCount: 100, reference: null, undoDepth: 0, redoDepth: 0,
    layers: [{ layerUid: 'drawing', visible: true }] });
  const root = { state: { openSymbolTabs: [], symbols: {} }, document: doc, requestAnimationFrame: (fn) => setImmediate(fn), updateUI() {}, showToast() {},
    NemoNativeObjectProjectFile: Files, NemoNativeObjectProjectDesktop: Desktop, NemoNativeComponentContext: Context, NemoNativeObjectComponent: Component,
    NemoNativeObjectSaveAsWorkflow: Workflow, NemoNativeObjectSavedAcknowledgement: Ack, SMProjectDocument: { baseName: () => 'B' },
    NemoNativeViewportUnderlay: { desktop: () => ({ frame: () => 0, mapping: () => ({ cssBounds: { x: 0, y: 0, width: 320, height: 180 },
      physicalExtent: { width: 320, height: 180 }, compositionExtent: { width: 320, height: 180 }, reportedDpr: 1 }) }) } };
  root.__TAURI__ = { core: { invoke: async (command, args) => {
    const request = args && JSON.parse(args.requestJson);
    if (command === 'nemo_native_object_client_status') return Object.assign(info(), { available: installed });
    if (command === 'nemo_native_object_bootstrap') { installed = true; return Object.assign(info(), { requestId: request.requestId, resourceCount: 0, viewportAvailable: false }); }
    if (command === 'nemo_native_object_reference') return Object.assign(info(), { requestId: request.requestId });
    if (command === 'nemo_native_object_preview') return { status: 'presented', workId: 'work', viewGeneration: 1 };
    throw new Error('Unexpected native command ' + command);
  } } };
  const session = Project.create(Desktop.createPorts(root));
  root.NemoNativeObjectProject = { desktop: () => session };
  // The real renderSymbolTabs of timeline.js (window = the host).
  const text = fs.readFileSync(path.join(SRC, 'timeline.js'), 'utf8'), start = text.indexOf('function renderSymbolTabs(){'), end = text.indexOf('// Footage panel', start);
  assert.ok(start > 0 && end > start, 'renderSymbolTabs located');
  const context = vm.createContext({ window: root, document: doc, SM: { t: (k) => k }, state: root.state });
  vm.runInContext(text.slice(start, end), context);
  root.renderSymbolTabs = vm.runInContext('renderSymbolTabs', context);
  const ports = { read: () => ({ name: 'B', tabId: 'tab' }), show() {}, hide() {}, touchRecent() {}, commit() {}, renderRecents() {}, opened() {}, notice() {}, repaint() {} };
  return { root, bar, ui: Files.bind(root, ports) };
}

test('revealing a native project redraws the component strip: the previous project\'s breadcrumb does not stay on screen', async () => {
  const f = fixture();
  // What the project presented before left in the strip: Scene and its open component tab.
  ['Scene', 'Calque test (Comp)'].forEach((name) => { const tab = element('div'); tab.textContent = name; f.bar.appendChild(tab); });
  assert.deepEqual(labels(f.bar), ['Scene', 'Calque test (Comp)']);
  assert.equal(await f.ui.openPath('/project-b.json'), true);
  assert.deepEqual(labels(f.bar), ['Scene'], 'only this project\'s own strip (no component was ever opened in it)');
  assert.equal(f.root.state.activeSymbolId, null);
});

test('a strip that cannot be drawn never fails the reveal (presentation only)', async () => {
  const f = fixture();
  f.root.renderSymbolTabs = () => { throw new Error('strip unavailable'); };
  assert.equal(await f.ui.openPath('/project-b.json'), true);
});
