'use strict';
// The camera button and the camera panel's Add/Remove key of a native project, through the real bindCameraUI path, the real camera
// contract, the real shared command round trip and the real camera UI adapter, against a fake native owner. No legacy writer may run.
const test = require('node:test');
const assert = require('node:assert/strict');
const Desktop = require('../src/js/adapters/native-object-project-desktop.js');
const Contract = require('../src/js/adapters/native-camera-contract.js');
const Command = require('../src/js/adapters/native-object-vector-command.js');
const CameraUI = require('../src/js/adapters/native-project-camera-ui.js');

const settle = async () => { for (let i = 0; i < 12; i++) await new Promise(setImmediate); };

// A fake native owner with the engine semantics of command.document.object.project.camera.edit (one revision per applied edit).
function owner(options = {}) {
  const doc = { layerOn: options.layerOn, keys: options.keys ? options.keys.slice() : null, revision: 4, totalFrames: 40 };
  const sent = [], undo = [];
  let serial = 0, context = options.context;
  const pin = () => ({ instanceId: 'inst', documentId: 'doc', lifecycleGeneration: 1, contentRevision: doc.revision, documentSnapshotId: 's' + doc.revision });
  const usable = () => doc.layerOn === true && !!doc.keys && doc.keys.length > 0;
  function apply(action) {
    const keys = doc.keys ? doc.keys.slice() : [];
    const at = keys.findIndex(k => k.frame === action.frame);
    if (action.frame !== undefined && action.frame >= doc.totalFrames) return { error: 'invalid_request' };
    if (action.kind === 'ensureCameraLayer') {
      if (doc.layerOn === true && keys.length) return { applied: false };
      if (!keys.length) keys.push({ frame: 0, x: 160, y: 90, w: 320 });
      return { applied: true, next: { layerOn: true, keys } };
    }
    if (action.kind === 'toggleKey') {
      if (at >= 0) keys.splice(at, 1); else { keys.push({ frame: action.frame, x: 160, y: 90, w: 320 }); keys.sort((a, b) => a.frame - b.frame); }
      return { applied: true, next: { layerOn: doc.layerOn, keys } };
    }
    return { error: 'invalid_request' };
  }
  async function dispatch(request) {
    sent.push(request);
    const base = { apiVersion: 2, requestId: request.requestId, instanceId: 'inst', documentId: 'doc' };
    if (options.refuse && request.operation === Contract.EDIT) return Object.assign(base, { contentRevision: doc.revision, ok: false, error: { code: options.refuse } });
    if (request.operation === Contract.EDIT) {
      assert.equal(request.expectedRevision, doc.revision, 'edits are pinned to the presented revision');
      const outcome = apply(request.payload.action);
      if (outcome.error) return Object.assign(base, { contentRevision: doc.revision, ok: false, error: { code: outcome.error } });
      if (outcome.applied) { undo.push({ layerOn: doc.layerOn, keys: doc.keys }); Object.assign(doc, outcome.next); doc.revision++; }
      return Object.assign(base, { contentRevision: doc.revision, ok: true, result: { applied: outcome.applied, historyEntriesAdded: outcome.applied ? 1 : 0 } });
    }
    const p = request.payload, keys = doc.keys || [], items = keys.slice(p.selector.cursor, p.selector.cursor + p.selector.limit)
      .map((k, i) => Object.assign({ ordinal: p.selector.cursor + i + 1 }, k));
    const end = p.selector.cursor + items.length;
    return Object.assign(base, { contentRevision: doc.revision, ok: true, result: { instanceId: 'inst', documentId: 'doc', atRevision: p.atRevision,
      documentSnapshotId: p.documentSnapshotId, contextId: p.contextId, result: { kind: 'cameraKeyPage', keysPresent: !!doc.keys,
        keyCount: keys.length, cursor: p.selector.cursor, items, nextCursor: end < keys.length ? end : null } } });
  }
  const ctx = { dispatch, reconcile: async () => pin(), readPresentedObjectSession: () => session.readPresentedObjectSession() };
  const session = {
    info: () => pin(), isActive: () => true, requestId: label => label + '-' + (++serial),
    readPresentedObjectSession: () => ({ presentation: Object.assign(pin(), { owner: 'native', status: 'presented', contextId: context,
      view: { mode: 'canvas', cameraAvailable: usable() } }) }),
    runResourceCommand: fn => Promise.resolve().then(() => fn(ctx)),
    runResourceQuery: fn => Promise.resolve().then(() => fn(ctx)),
    renderPreview: frame => { session.previews.push(frame); return Promise.resolve(); },
    previews: [],
  };
  return { doc, sent, undo, session, enter: id => { context = id; } };
}
function element(id) {
  const listeners = [];
  return { id, hidden: false, disabled: false, textContent: '', title: '', style: { display: 'none' }, attributes: {},
    addEventListener(type, fn) { assert.equal(type, 'click'); listeners.push(fn); },
    setAttribute(name, value) { this.attributes[name] = value; },
    click() { return listeners.map(fn => fn()); } };
}
// The page: the real desktop camera binding over a state whose legacy camera fields refuse every write.
function page(fake) {
  const nodes = {};
  for (const id of ['btn-camera', 'btn-cam-addkey', 'btn-cam-ease-edit', 'camera-sec', 'cam-key-info']) nodes[id] = element(id);
  const fields = { cameraView: false, currentFrame: 6 }, toasts = [], legacy = [];
  const state = new Proxy(fields, {
    set(target, key, value) {
      assert.ok(!['cameraKeys', 'cameraLayerOn'].includes(key), 'no legacy camera writer: ' + String(key));
      target[key] = value; return true;
    },
  });
  const root = {
    state, document: { getElementById: id => nodes[id] || null },
    NemoNativeObjectProject: { desktop: () => fake.session },
    NemoNativeCameraContract: Contract, NemoNativeObjectVectorCommand: Command, NemoNativeObjectProjectDesktop: Desktop,
    NemoNativeProjectCameraUI: CameraUI,
    SM: { t: key => ({ camKeyAdd: 'Add key {n}', camKeyRemove: 'Remove key {n}', camKeyCountOne: '{n} key', camKeyCountOther: '{n} keys',
      'The key edit was refused.': 'The key edit was refused.' })[key] || key },
    showToast: text => toasts.push(text),
  };
  Desktop.bindCameraUI(root, {
    toggle() { legacy.push('toggle'); assert.fail('legacy camera toggle'); },
    addKey() { legacy.push('addKey'); assert.fail('legacy camera key'); },
    editEase() { legacy.push('editEase'); assert.fail('legacy camera ease'); },
  });
  return { root, nodes, fields, toasts, legacy };
}
const edits = fake => fake.sent.filter(r => r.operation === Contract.EDIT);

test('the camera button on a project without a camera creates the layer once and shows the stored camera', async () => {
  const fake = owner(), p = page(fake);
  assert.equal(Desktop.renderCameraViewLock(p.root), true);
  assert.equal(p.nodes['btn-camera'].hidden, false, 'the create entry is visible');
  assert.equal(p.nodes['btn-camera'].title, 'btnCameraLayerTitle');
  assert.equal(p.nodes['camera-sec'].style.display, 'none');
  const [done] = p.nodes['btn-camera'].click();
  assert.deepEqual(await done, { status: 'applied', applied: true });
  assert.deepEqual(edits(fake).map(r => r.payload), [{ command: 'object.project.camera.edit', action: { kind: 'ensureCameraLayer' } }]);
  assert.equal(fake.undo.length, 1, 'one undo entry for the one click');
  assert.deepEqual(fake.doc.keys, [{ frame: 0, x: 160, y: 90, w: 320 }]);
  assert.equal(p.fields.cameraView, true, 'the stored camera is shown, as the baseline switched to the camera tool');
  assert.deepEqual(fake.session.previews, [6]);
  await settle();
  // The panel reads the stored keys of the new revision.
  assert.equal(p.nodes['camera-sec'].style.display, '');
  assert.equal(p.nodes['btn-camera'].title, 'titleCameraViewLockHint');
  assert.equal(p.nodes['btn-cam-addkey'].textContent, 'Add key 7');
  assert.equal(p.nodes['cam-key-info'].textContent, '1 key');
  assert.equal(p.nodes['btn-cam-ease-edit'].disabled, true, 'the ease editor stays unavailable natively');
  assert.deepEqual(p.legacy, []);
  // The button again only switches the view (the existing native path): no edit.
  p.nodes['btn-camera'].click();
  assert.equal(edits(fake).length, 1);
  assert.equal(p.fields.cameraView, false);
});

test('Add/Remove key toggles a key on the current frame, one edit and one undo entry per click, read back by the panel', async () => {
  const fake = owner({ layerOn: true, keys: [{ frame: 0, x: 1, y: 2, w: 30 }] }), p = page(fake);
  p.fields.cameraView = true;
  Desktop.renderCameraViewLock(p.root); await settle();
  assert.equal(p.nodes['btn-cam-addkey'].textContent, 'Add key 7');
  p.nodes['btn-cam-addkey'].click(); await settle();
  assert.deepEqual(edits(fake).map(r => r.payload.action), [{ kind: 'toggleKey', frame: 6 }]);
  assert.deepEqual(fake.doc.keys.map(k => k.frame), [0, 6]);
  assert.equal(p.nodes['btn-cam-addkey'].textContent, 'Remove key 7');
  assert.equal(p.nodes['cam-key-info'].textContent, '2 keys');
  p.nodes['btn-cam-addkey'].click(); await settle();
  assert.deepEqual(fake.doc.keys.map(k => k.frame), [0]);
  assert.equal(fake.undo.length, 2);
  assert.equal(p.nodes['btn-cam-addkey'].textContent, 'Add key 7');
  // A frame past the end is refused by the owner: a notice, nothing applied.
  p.fields.currentFrame = 40;
  const [refused] = p.nodes['btn-cam-addkey'].click();
  void refused; await settle();
  assert.equal(fake.undo.length, 2);
  assert.deepEqual(p.toasts, ['The key edit was refused.']);
  assert.deepEqual(p.legacy, []);
});

test('a refusal, an entered component or a bad request change nothing and show a translated notice', async () => {
  const refused = owner({ refuse: 'stale_revision' }), p = page(refused);
  const [done] = p.nodes['btn-camera'].click();
  assert.equal((await done).status, 'refused');
  assert.equal(p.fields.cameraView, false);
  assert.equal(refused.undo.length, 0);
  assert.deepEqual(p.toasts, ['The key edit was refused.']);
  const inside = owner({ context: 'sym_a' }), q = page(inside);
  const [blocked] = q.nodes['btn-camera'].click();
  assert.equal((await blocked).status, 'unavailable');
  assert.equal(edits(inside).length, 0, 'the scene camera is not edited from inside a component');
  assert.equal((await CameraUI.edit(q.root, { kind: 'clearCamera' })).status, 'unavailable');
  inside.enter(undefined);
  assert.deepEqual(await CameraUI.edit(q.root, { kind: 'clearCamera' }), { status: 'refused', applied: null, code: 'invalid_request' });
  assert.equal(edits(inside).length, 0, 'a bad intent is refused before anything is sent');
});

test('the contract admits exactly the closed camera edit and its settings receipt', () => {
  const edit = action => ({ command: 'object.project.camera.edit', action });
  for (const action of [{ kind: 'ensureCameraLayer' }, { kind: 'deleteCameraLayer' }, { kind: 'toggleKey', frame: 0 },
    { kind: 'setCameraKey', frame: 2, x: 1, y: 2, w: 3, rot: 0, hOut: [0, 0], hIn: [0, 0], ease: [0.42, 0, 0.58, 1] },
    { kind: 'removeCameraKey', frame: 2 }, { kind: 'setCameraEase', frame: 2, ease: [0, 0, 1, 1] }]) {
    assert.doesNotThrow(() => Contract.payload(Contract.EDIT, edit(action)), JSON.stringify(action));
  }
  for (const action of [{ kind: 'clearCamera' }, { kind: 'toggleKey' }, { kind: 'toggleKey', frame: 1.5 }, { kind: 'toggleKey', frame: -1 },
    { kind: 'ensureCameraLayer', frame: 0 }, { kind: 'setCameraKey', frame: 0, w: 0 }, { kind: 'setCameraEase', frame: 0, ease: [2, 0, 1, 1] }]) {
    assert.throws(() => Contract.payload(Contract.EDIT, edit(action)), TypeError, JSON.stringify(action));
  }
  assert.equal(Contract.requiresRevision(Contract.EDIT), true);
  assert.equal(Contract.requiresRevision(Contract.READ), false);
  const request = { requestId: 'r', instanceId: 'i', documentId: 'd', operation: Contract.EDIT, expectedRevision: 7, payload: edit({ kind: 'ensureCameraLayer' }) };
  const reply = (revision, applied, entries) => ({ requestId: 'r', instanceId: 'i', documentId: 'd', contentRevision: revision, ok: true,
    result: { applied, historyEntriesAdded: entries } });
  assert.doesNotThrow(() => Contract.correlate(request, reply(8, true, 1)));
  assert.doesNotThrow(() => Contract.correlate(request, reply(7, false, 0)));
  assert.throws(() => Contract.correlate(request, reply(7, true, 1)), TypeError);
  assert.throws(() => Contract.correlate(request, reply(8, true, 0)), TypeError);
});
