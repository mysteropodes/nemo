'use strict';
// native-layer-marker-ui.js: the layer marker gestures of the baseline marker strip (src/js/markers.js) as ONE layer.marker.add /
// layer.marker.edit each, on the scene rows through the layer-row writes and on an entered component's rows through the component
// command route with the held context id. A marker drawn in another context, or on a row no longer listed, sends nothing; an edit
// is pinned to the revision of the read the marker was drawn from, and a newer one is a stale_revision refusal that sends nothing.
const test = require('node:test'), assert = require('node:assert/strict');
const Ui = require('../src/js/adapters/native-layer-marker-ui.js');
const clone = (x) => JSON.parse(JSON.stringify(x));

function host(options) {
  const o = options || {}, scene = [], component = [];
  const h = { state: { currentFrame: 4 } };
  h.NemoNativeLayerRowUi = { native: () => ({
    session: { isActive: () => true, info: () => ({ layers: [{ layerUid: 's0' }, { layerUid: 's1' }] }) },
    writes: {
      addMarker: (uid, frame, name) => { scene.push(['add', uid, frame, name]); return Promise.resolve({ ok: true, applied: true }); },
      editMarker: (body, revision) => { scene.push(['edit', body, revision]); return Promise.resolve({ ok: true, applied: true }); },
    },
  }) };
  if (o.inside) {
    h.NemoNativeComponentContext = { presented: () => ({ contextId: 'sym' }), layers: () => [{ layerUid: 'c0' }, { layerUid: 'c1' }] };
    h.NemoNativeObjectProject = { desktop: () => ({ info: () => ({}), isActive: () => true, requestId: () => 'r', runComponentCommand: () => Promise.resolve() }) };
    h.NemoNativeObjectRigContract = {};
    const pin = { contentRevision: o.revision === undefined ? 7 : o.revision };
    h.NemoNativeObjectRigCommand = {
      fault: (code, message) => Object.assign(new Error(message), { code }),
      create: () => ({ execute: (op, build) => { try { component.push([op, build(pin)]); } catch (e) { return Promise.reject(e); } return Promise.resolve({ applied: true }); } }),
    };
  }
  return { h, scene, component };
}

test('at the scene root a marker is added and edited through the layer-row writes', async () => {
  const { h, scene, component } = host();
  assert.deepEqual(await Ui.add(h, 1, null, 'Hit'), { ok: true, applied: true });
  await Ui.edit(h, { layerUid: 's1', contextId: null, frame: 4, occurrence: 1, revision: 3 }, { name: 'Kick' });
  await Ui.edit(h, { layerUid: 's1', contextId: null, frame: 4, occurrence: 0, revision: 3 }, { newFrame: 9 });
  await Ui.edit(h, { layerUid: 's0', contextId: null, frame: 2, occurrence: 0, revision: 4 }, { remove: true });
  assert.deepEqual(clone(scene), [['add', 's1', 4, 'Hit'],
    ['edit', { command: 'object.layer.marker.edit', layerUid: 's1', frame: 4, edit: 'update', occurrence: 1, name: 'Kick' }, 3],
    ['edit', { command: 'object.layer.marker.edit', layerUid: 's1', frame: 4, edit: 'update', newFrame: 9 }, 3],
    ['edit', { command: 'object.layer.marker.edit', layerUid: 's0', frame: 2, edit: 'remove' }, 4]]);
  assert.deepEqual(component, []);
});

test('inside an entered component the body carries the held context id and takes the component route', async () => {
  const { h, scene, component } = host({ inside: true });
  await Ui.add(h, 0, 6, '');
  await Ui.edit(h, { layerUid: 'c1', contextId: 'sym', frame: 6, occurrence: 0, revision: 7 }, { name: '' });
  await Ui.edit(h, { layerUid: 'c1', contextId: 'sym', frame: 6, occurrence: 0, revision: 7 }, { remove: true });
  const P = 'command.document.object.';
  assert.deepEqual(clone(component), [
    [P + 'layer.marker.add', { command: 'object.layer.marker.add', contextId: 'sym', layerUid: 'c0', frame: 6 }],
    [P + 'layer.marker.edit', { command: 'object.layer.marker.edit', layerUid: 'c1', frame: 6, edit: 'update', name: '', contextId: 'sym' }],
    [P + 'layer.marker.edit', { command: 'object.layer.marker.edit', layerUid: 'c1', frame: 6, edit: 'remove', contextId: 'sym' }]]);
  assert.deepEqual(scene, [], 'never a scene root write');
});

test('a marker drawn in another context, a row no longer listed or an empty change sends nothing', async () => {
  const inside = host({ inside: true }), root = host();
  const codes = [
    (await Ui.edit(inside.h, { layerUid: 's1', contextId: null, frame: 1, revision: 7 }, { remove: true })).code,
    (await Ui.edit(root.h, { layerUid: 'c1', contextId: 'sym', frame: 1, revision: 7 }, { remove: true })).code,
    (await Ui.edit(inside.h, { layerUid: 'gone', contextId: 'sym', frame: 1, revision: 7 }, { remove: true })).code,
    (await Ui.add(inside.h, 7, 1, '')).code,
    (await Ui.edit(root.h, { layerUid: 's1', contextId: null, frame: 1, revision: 7 }, {})).code,
    (await Ui.edit(root.h, { layerUid: 's1', contextId: null, frame: -1, revision: 7 }, { remove: true })).code,
    (await Ui.edit(root.h, { layerUid: 's1', contextId: null, frame: 1 }, { remove: true })).code,
  ];
  assert.deepEqual(codes, ['stale_selection', 'stale_selection', 'stale_selection', 'stale_selection', 'invalid_request', 'invalid_request', 'invalid_request']);
  assert.deepEqual([inside.component, inside.scene, root.scene], [[], [], []]);
});

test('inside a component an edit drawn from an older revision is stale_revision and sends nothing', async () => {
  const { h, component } = host({ inside: true, revision: 8 });
  const r = await Ui.edit(h, { layerUid: 'c1', contextId: 'sym', frame: 6, occurrence: 0, revision: 7 }, { newFrame: 2 });
  assert.deepEqual([r.ok, r.code], [false, 'stale_revision']);
  assert.deepEqual(component, []);
});
