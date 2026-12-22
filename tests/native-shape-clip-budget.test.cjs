'use strict';
// X-shape-clipboard-duplicate: the shape clipboard carries its detached clip inline and every edit of a selection names its shapes, so their requests and
// replies get the message budget of the frames clipboard (5246976 bytes) while layer.split keeps 4096. Pinned across the SDK, the edit contract and the declared descriptor/schema.
const test = require('node:test');
const assert = require('node:assert/strict');
const SDK = require('../src/js/adapters/native-application.js');
const Contract = require('../src/js/adapters/native-object-edit-contract.js');
const Frames = require('../src/js/adapters/native-frame-edit-contract.js');
const descriptor = require('../engineering/application/capabilities-v2/native-object-selection-edit.json');
const schema = require('../engineering/application/native-transport-v2.schema.json');
const P = 'command.document.object.';
const count = (v) => Buffer.byteLength(JSON.stringify(v), 'utf8');
const record = (pad) => ({ schemaVersion: 1, family: 'closed-solid-fill-cubic-path', target: { contextId: 'scene-root', frameScope: { kind: 'authored', frame: 0 }, layerUid: 'layer-a', strokeId: 'stroke-1' }, geometry: { pad } });
const clip = (pad) => ({ contextId: 'scene-root', layerUid: 'layer-a', frame: 0, records: [record(pad)] });
function paste(pad) { return { apiVersion: 2, requestId: 'clip-budget', instanceId: 'instance-A', documentId: 'document-A', expectedRevision: 7, operation: P + 'clipboard.paste',
  payload: { command: 'object.clipboard.paste', contextId: 'scene-root', layerUid: 'layer-a', frame: 0, mode: 'motion', clip: clip(pad) } }; }
function reply(kind, pad) { return { apiVersion: 2, requestId: 'clip-budget', instanceId: 'instance-A', documentId: 'document-A', contentRevision: kind === 'cut' ? 8 : 7, ok: true,
  result: { applied: kind === 'cut', historyEntriesAdded: kind === 'cut' ? 1 : 0, clipboard: clip(pad) } }; }
const exact = (build, size) => { const base = count(build('')); const made = build('x'.repeat(size - base)); assert.equal(count(made), size); return made; };

test('the limits are declared once and agree: contract, descriptor and schema', () => {
  assert.equal(Contract.SELECTION_BYTES, 5246976);
  const ops = descriptor.operations;
  assert.equal(descriptor.resourceBoundary.maxRequestBytes, 5246976);
  for (const op of ops) {
    assert.equal(descriptor.resourceBoundary.requestBytesByOperation[op], Contract.requestByteLimit(op), op);
    assert.equal(descriptor.resourceBoundary.responseBytesByOperation[op], Contract.responseByteLimit(op), op);
  }
  for (const op of ops) {
    const limit = op === P + 'layer.split' ? 4096 : 5246976;
    assert.equal(Contract.requestByteLimit(op), limit, op); assert.equal(Contract.responseByteLimit(op), limit, op);
    assert.equal(Frames.requestByteLimit(op), limit, op); assert.equal(Frames.responseByteLimit(op), limit, op);
  }
  for (const op of ['group.create', 'group.ungroup', 'group.combine', 'boolean.apply']) assert.equal(Contract.requestByteLimit(P + op), 5246976, op);
  for (const op of ['group.rename', 'shape.rename', 'boolean.erase', 'layer.rename']) assert.equal(Contract.requestByteLimit(P + op), 4096, op);
  assert.equal(schema.$defs.ObjectClipboardPastePayload['x-maxEncodedRequestBytes'], 5246976);
  for (const kind of ['Copy', 'Cut']) assert.equal(schema.$defs['ObjectClipboard' + kind + 'Result']['x-maxEncodedResponseBytes'], 5246976);
});

test('SDK: a paste request is admitted up to 5246976 encoded bytes and refused one byte over', () => {
  for (const size of [4096, 4097, 5246975, 5246976]) assert.doesNotThrow(() => SDK.validateRequest(exact(paste, size)), String(size));
  assert.throws(() => SDK.validateRequest(exact(paste, 5246977)), /5246976/);
});

test('SDK: an edit of a selection names up to 16384 shapes in one request and refuses one more', () => {
  const make = (op, n) => ({ apiVersion: 2, requestId: 'clip-budget', instanceId: 'instance-A', documentId: 'document-A', expectedRevision: 7, operation: P + op,
    payload: { command: 'object.' + op, contextId: 'scene-root', layerUid: 'layer-a', frame: 0, mode: 'motion', strokeIds: Array.from({ length: n }, (_, k) => 's'.repeat(90) + String(k).padStart(5, '0')) } });
  for (const op of ['clipboard.copy', 'clipboard.cut', 'selection.duplicate', 'selection.delete']) {
    assert.doesNotThrow(() => SDK.validateRequest(make(op, 16384)), op + ' at ' + count(make(op, 16384)));
    assert.throws(() => SDK.validateRequest(make(op, 16385)), /strokeIds has an invalid length/, op);
  }
});

test('SDK: a combine names up to 1024 shapes, like a boolean operation: its group is cut one by one when it is drawn', () => {
  const make = (n) => ({ apiVersion: 2, requestId: 'clip-budget', instanceId: 'instance-A', documentId: 'document-A', expectedRevision: 7, operation: P + 'group.combine',
    payload: { command: 'object.group.combine', layerUid: 'layer-a', contextId: 'scene-root', groupId: 'g', mode: 'unite', strokeIds: Array.from({ length: n }, (_, k) => 's' + k) } });
  for (const n of [1, 1024]) assert.doesNotThrow(() => SDK.validateRequest(make(n)), String(n));
  for (const n of [0, 1025]) assert.throws(() => SDK.validateRequest(make(n)), /strokeIds has an invalid length/, String(n));
  for (const [name, max] of [['Combine', 1024], ['Create', 16384], ['Ungroup', 16384]]) assert.equal(schema.$defs['ObjectGroup' + name + 'Payload'].properties.strokeIds.maxItems, max, name);
});

test('SDK: a copy or cut reply is admitted up to 5246976 encoded bytes and refused one byte over; a paste reply is small', () => {
  for (const kind of ['copy', 'cut']) {
    const make = (pad) => reply(kind, pad);
    for (const size of [4097, 5246975, 5246976]) assert.doesNotThrow(() => SDK.validateResponse(exact(make, size), 'clip-budget', P + 'clipboard.' + kind), kind + size);
    assert.throws(() => SDK.validateResponse(exact(make, 5246977), 'clip-budget', P + 'clipboard.' + kind), /5246976/);
  }
  const pasted = { apiVersion: 2, requestId: 'clip-budget', instanceId: 'instance-A', documentId: 'document-A', contentRevision: 8, ok: true, result: { applied: true, historyEntriesAdded: 1 } };
  assert.doesNotThrow(() => SDK.validateResponse(pasted, 'clip-budget', P + 'clipboard.paste'));
});
