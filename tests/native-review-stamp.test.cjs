'use strict';
// #2371 Review view, slice 2: native edits stamp the current profile as the baseline does. tagOwner (origin/main
// tools.js:1978-2001) writes ownerId/ownerName/ownerColor from state.userProfile (app.js:330-354) on every path a Draw,
// Pen, shape, Fill Brush or bitmap-brush commit creates (after Mask mode's tags) and on a Pen continuation (finalizePen);
// forkIfForeignOwner (tools.js:2042-2066) without a team folder takes over a dragged stroke another profile owns. No
// profile, nothing is stamped. The Revision view control itself stays unavailable until slice 3.
const test = require('node:test');
const assert = require('node:assert/strict');
const Owner = require('../src/js/adapters/native-review-owner.js');
const Paint = require('../src/js/adapters/native-object-draw-paint.js');
const Stroke = require('../src/js/adapters/native-object-vector-stroke.js');
const Contract = require('../src/js/adapters/native-object-vector-contract.js');
const Edit = require('../src/js/adapters/native-object-edit-contract.js');
const Vector = require('../src/js/adapters/native-object-vector.js');
const Fill = require('../src/js/adapters/native-fill-desktop.js');
const Unavailable = require('../src/js/adapters/native-inspector-unavailable.js');
const { createFixture } = require('./native-object-vector-support.cjs');

const PROFILE = { id: 'u_ana', name: 'Ana', color: '#4a9eff', role: 'animator', email: '' };
const ANA = { ownerId: 'u_ana', ownerName: 'Ana', ownerColor: '#4a9eff' };
const LINE = { segments: [{ point: [0, 0], handleIn: [0, 0], handleOut: [0, 0] }, { point: [40, 0], handleIn: [0, 0], handleOut: [0, 0] }],
  closed: false, strokeColor: '#112233', hasRealStroke: true, strokeWidth: 4, opacity: 1 };
// The adapters read the host's profile from the global state, as the browser's `var state` is.
async function withProfile(profile, run) {
  const had = Object.prototype.hasOwnProperty.call(globalThis, 'state'), was = globalThis.state;
  globalThis.state = { userProfile: profile };
  try { return await run(); } finally { if (had) globalThis.state = was; else delete globalThis.state; }
}

test('the profile is sent as serP keeps it: an id, and a name and colour only when non-empty and within the bound', () => {
  assert.deepEqual(Owner.profile({ state: { userProfile: PROFILE } }), ANA);
  assert.equal(Owner.profile({ state: { userProfile: null } }), null, 'no profile');
  assert.equal(Owner.profile({ state: { userProfile: { name: 'Ana' } } }), null, 'no id');
  assert.deepEqual(Owner.profile({ state: { userProfile: { id: 'u_bo', name: '', color: 'x'.repeat(1025) } } }), { ownerId: 'u_bo' });
});

test('tagOwner on a committed dictionary: Mask mode tags, then the owner, and the record carries them in vectorExt.review', () => {
  const host = { state: { userProfile: PROFILE, maskMode: true, maskModeType: 'subtract' } };
  const tagged = Paint.tagOwner(host, LINE);
  assert.deepEqual(tagged, Object.assign({}, LINE, { isMask: true, maskMode: 'subtract' }, ANA));
  assert.equal(LINE.ownerId, undefined, 'the drawn dictionary itself is not changed');
  const record = Stroke.toRecord(tagged, { layerUid: 'L1', frame: 0 }).record;
  assert.deepEqual(record.vectorExt.review, ANA);
  assert.deepEqual(Paint.tagOwner({ state: { maskMode: false } }, LINE), LINE, 'no profile and no mask: nothing is added');
});

test('a batch sends the profile and its rule only when asked and when there is a profile', async () => {
  const f = createFixture();
  const vector = Vector.create(f.session);
  const sent = () => f.owner.log.received.at(-1).payload;
  await withProfile(PROFILE, async () => {
    assert.equal((await vector.batchStrokes('L1', 3, [{ create: LINE }], { owner: 'reclaim' })).status, 'applied');
    assert.deepEqual([sent().owner, sent().ownerRule], [ANA, 'reclaim']);
    assert.equal((await vector.batchStrokes('L1', 3, [{ create: LINE }], { owner: 'stamp' })).status, 'applied');
    assert.equal(sent().ownerRule, 'stamp');
    assert.equal((await vector.batchStrokes('L1', 3, [{ create: LINE }])).status, 'applied');
    assert.equal('owner' in sent() || 'ownerRule' in sent(), false, 'no rule, no profile sent');
  });
  assert.equal((await vector.batchStrokes('L1', 3, [{ create: LINE }], { owner: 'stamp' })).status, 'applied');
  assert.equal('owner' in sent(), false, 'no profile, nothing is stamped');
});

test('the vector contract admits the profile on a batch only, with its rule, and refuses what the engine refuses', () => {
  const record = Stroke.toRecord(LINE, { layerUid: 'L1', frame: 0, strokeId: '' }).record;
  const batch = (extra) => Object.assign({ command: 'object.vector.batch', ops: [{ op: 'create', record }] }, extra);
  assert.doesNotThrow(() => Contract.payload(Contract.VECTOR, batch({ owner: ANA, ownerRule: 'reclaim' })));
  assert.doesNotThrow(() => Contract.payload(Contract.VECTOR, batch({ owner: { ownerId: 'u_ana' }, ownerRule: 'stamp' })));
  for (const bad of [{ owner: ANA }, { ownerRule: 'stamp' }, { owner: ANA, ownerRule: 'fork' }, { owner: { ownerId: '' }, ownerRule: 'stamp' },
    { owner: { ownerName: 'Ana' }, ownerRule: 'stamp' }, { owner: { ownerId: 'u', role: 'supervisor' }, ownerRule: 'stamp' },
    { owner: { ownerId: 'u', ownerName: 'x'.repeat(1025) }, ownerRule: 'stamp' }]) {
    assert.throws(() => Contract.payload(Contract.VECTOR, batch(bad)), JSON.stringify(bad));
  }
  assert.throws(() => Contract.payload(Contract.VECTOR, { command: 'object.vector.create', record, owner: ANA, ownerRule: 'stamp' }), 'not on a single create');
});

test('a Fill Brush commit carries the profile, and the edit contract checks it', async () => {
  const BRUSH = 'command.document.object.fill.brush';
  const dispatched = [];
  const pin = { instanceId: 'i', documentId: 'd', lifecycleGeneration: 1, contentRevision: 0, documentSnapshotId: 's' };
  const session = { isActive: () => true, info: () => pin, requestId: () => `fb-${dispatched.length + 1}`,
    runResourceCommand: async (action) => action({ dispatch: async (request) => { dispatched.push(request);
      return { apiVersion: 2, requestId: request.requestId, instanceId: 'i', documentId: 'd', ok: true, contentRevision: 1, result: { applied: true, historyEntriesAdded: 1 } }; },
    reconcile: async () => {} }) };
  const editor = Fill.create({ current: () => session, ready: () => true, target: () => ({ layerUid: 'L', contextId: 'scene-root', frame: 0 }) });
  const outline = [[0, 0], [20, 0], [20, 20]].map((point) => ({ point, handleIn: [0, 0], handleOut: [0, 0] }));
  const input = { outline, color: '#0000ff', opacity: 1, placement: 'merge', mask: false };
  await withProfile(PROFILE, () => editor.brush(input));
  assert.deepEqual(dispatched[0].payload.owner, ANA);
  await editor.brush(input);
  assert.equal('owner' in dispatched[1].payload, false, 'no profile, no owner');
  const payload = Object.assign({}, dispatched[0].payload);
  assert.doesNotThrow(() => Edit.payload(BRUSH, payload));
  for (const owner of [{ ownerId: '' }, { ownerName: 'Ana' }, { ownerId: 'u', role: 'x' }, 'u_ana']) {
    assert.throws(() => Edit.payload(BRUSH, Object.assign({}, payload, { owner })), JSON.stringify(owner));
  }
});

test('the Revision view control stays unavailable on native projects in this slice', () => {
  assert.equal(Unavailable.noticeFor('btn-revision-view'), 'Revision view is not available on native projects');
});
