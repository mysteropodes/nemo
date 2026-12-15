'use strict';
// #2371 Review view, slice 1: the baseline team-review tags of a stroke (serP origin/main app.js:699-733: ownerId,
// ownerName, ownerColor, revisionParentId, isRevisionGhost, revisionAction, preRevisionOpacity) travel through the
// dictionary <-> record mapper into vectorExt.review and back, and the transport contract admits exactly what serP writes.
// Nothing filters, stamps or forks on them yet: the Revision view control stays unavailable on native projects.
const test = require('node:test');
const assert = require('node:assert/strict');
const Stroke = require('../src/js/adapters/native-object-vector-stroke.js');
const Contract = require('../src/js/adapters/native-object-vector-contract.js');
const Unavailable = require('../src/js/adapters/native-inspector-unavailable.js');

const WHERE = { layerUid: 'L1', frame: 0 };
const LINE = { segments: [{ point: [0, 0], handleIn: [0, 0], handleOut: [0, 0] }, { point: [40, 0], handleIn: [0, 0], handleOut: [0, 0] }],
  closed: false, strokeColor: '#112233', hasRealStroke: true, strokeWidth: 4, opacity: 0.21 };
const GHOST = { ownerId: 'u_bo', ownerName: 'Bo', ownerColor: '#ff8800', isRevisionGhost: true, revisionAction: 'delete', preRevisionOpacity: 0.6 };
const create = (record) => Contract.payload(Contract.VECTOR, { command: 'object.vector.create', record });

test('review tags map into vectorExt.review and back, with the ghost opacity kept as stored', () => {
  const mapped = Stroke.toRecord(Object.assign({}, LINE, GHOST), WHERE);
  assert.equal(mapped.ok, true, JSON.stringify(mapped));
  assert.deepEqual(mapped.record.vectorExt, { review: GHOST });
  assert.deepEqual(mapped.unmapped, [], 'no review tag is reported as dropped');
  assert.equal(mapped.record.vector.opacity, 0.21, 'the dimmed ghost opacity is the stored opacity');
  const back = Stroke.toDict(mapped.record);
  for (const key of Object.keys(GHOST)) assert.deepEqual(back[key], GHOST[key], key);
  assert.doesNotThrow(() => create(mapped.record));
  const revision = Stroke.toRecord(Object.assign({}, LINE, { ownerId: 'u_ana', revisionParentId: 'st_0' }), WHERE);
  assert.deepEqual(revision.record.vectorExt, { review: { ownerId: 'u_ana', revisionParentId: 'st_0' } });
});

test('serP truthiness: falsy texts and a false flag are absent, a zero preRevisionOpacity is a value', () => {
  const mapped = Stroke.toRecord(Object.assign({}, LINE, { ownerId: '', ownerName: null, isRevisionGhost: false, revisionAction: '', preRevisionOpacity: 0 }), WHERE);
  assert.deepEqual(mapped.record.vectorExt, { review: { preRevisionOpacity: 0 } });
  assert.equal(Stroke.toRecord(LINE, WHERE).record.vectorExt, undefined, 'an untagged stroke has no extension');
});

test('tags the baseline never writes are refused by the mapper and by the contract', () => {
  for (const bad of [{ ownerId: 7 }, { revisionAction: 'move' }, { preRevisionOpacity: '1' }, { ownerName: 'x'.repeat(1025) }]) {
    const mapped = Stroke.toRecord(Object.assign({}, LINE, bad), WHERE);
    assert.equal(mapped.ok, false, JSON.stringify(bad)); assert.equal(mapped.code, 'invalid_dict');
  }
  const record = Stroke.toRecord(Object.assign({}, LINE, GHOST), WHERE).record;
  for (const review of [{}, { ownerId: '' }, { isRevisionGhost: false }, { revisionAction: 'move' }, { preRevisionOpacity: Infinity }, { ownerId: 'u', role: 'supervisor' }]) {
    const bad = JSON.parse(JSON.stringify(record)); bad.vectorExt.review = review;
    if (review.preRevisionOpacity === Infinity) bad.vectorExt.review.preRevisionOpacity = Infinity;
    assert.throws(() => create(bad), JSON.stringify(review));
  }
});

test('the Revision view control stays unavailable on native projects in this slice', () => {
  assert.equal(Unavailable.noticeFor('btn-revision-view'), 'Revision view is not available on native projects');
});
