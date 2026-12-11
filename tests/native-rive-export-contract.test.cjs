'use strict';
// #2357: the public declaration of the native Rive export job (job.export.rive.*): one declaration per operation,
// schema <-> contract agreement on every structural flaw, and the real common SDK carrying the three operations.
// The host route is not registered: the capability stays typed unavailable and no legacy writer exists. The editor
// endpoint is the host's (the baseline's 127.0.0.1:9791): no payload member names an address.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const root = path.join(__dirname, '..');
const read = (...p) => JSON.parse(fs.readFileSync(path.join(root, ...p), 'utf8'));
const schema = read('engineering', 'application', 'native-transport-v2.schema.json');
const descriptor = read('engineering', 'application', 'capabilities-v2', 'native-vector-export.json');
const contract = require('../src/js/adapters/native-media-export-contract.js');
const { createNativeApplicationAdapter, validateRequest } = require('../src/js/adapters/native-application.js');
const { validator } = require('./native-media-export-schema.cjs');
const { SNAPSHOT } = require('./native-media-export-support.cjs');

const BEGIN = 'job.export.rive.begin', STATUS = 'job.export.rive.status', CANCEL = 'job.export.rive.cancel';
const v = validator(schema);
const inSchema = v.def('ExportRiveBeginPayload');
const inContract = (payload) => { try { contract.payload(BEGIN, payload); return true; } catch (error) { assert.ok(error instanceof TypeError || error instanceof RangeError, String(error)); return false; } };
const rive = (start, end, extra) => ({ documentSnapshotId: SNAPSHOT, contextId: 'scene-root', outputHandle: 'output/a', range: { start, end }, ...extra });
const example = descriptor.examples.find((e) => e.request.operation === BEGIN);

test('the three Rive operations are declared once each in the v2 union and by the vector export descriptor', () => {
  for (const operation of [BEGIN, STATUS, CANCEL]) {
    const found = schema.$defs.Request.oneOf.filter((b) => b.allOf[1].properties.operation.const === operation || (b.allOf[1].properties.operation.enum || []).includes(operation));
    assert.equal(found.length, 1, operation);
    const begin = operation === BEGIN;
    assert.equal(found[0].allOf[0].$ref, begin ? '#/$defs/RequiredRevisionRequest' : '#/$defs/ForbiddenRevisionRequest', operation);
    assert.equal(found[0].allOf[1].properties.payload.$ref, begin ? '#/$defs/ExportRiveBeginPayload' : '#/$defs/JobIdPayload');
    assert.ok(descriptor.operations.includes(operation) && typeof descriptor.purposes[operation] === 'string', operation);
    assert.ok(contract.admitted(operation));
    assert.equal(contract.requiresRevision(operation), begin);
  }
  assert.deepEqual([contract.RIVE_BEGIN, contract.RIVE_STATUS, contract.RIVE_CANCEL], [BEGIN, STATUS, CANCEL]);
  assert.equal(descriptor.availability.state, 'unavailable');
  assert.equal(descriptor.authority.fallback, 'none');
  assert.ok(descriptor.resourceBoundary.forbidden.includes('editor endpoint or URL'));
  assert.match(descriptor.semantics, new RegExp(`Rive job .* \\(at most ${contract.MAX_RIVE_FRAMES} frames\\)`));
  assert.match(descriptor.semantics, /never comes from the wire/);
});

test('schema and contract agree on every structural flaw; order and the frame cap are the contract\'s alone', () => {
  const last = 4294967295;
  for (const payload of [rive(0, 0), rive(5, 1204), rive(last - 1199, last), example.request.payload]) {
    assert.ok(inSchema(payload) && inContract(payload), JSON.stringify(payload));
  }
  const without = (key) => { const payload = rive(0, 3); delete payload[key]; return payload; };
  const flawed = [
    without('documentSnapshotId'), without('contextId'), without('outputHandle'), without('range'),
    rive(0, 3, { contextId: 'other' }), rive(0, 3, { outputHandle: '' }), rive(0, 3, { includeShadowGuides: false }),
    rive(0, 3, { endpoint: 'http://127.0.0.1:9791/mcp' }), rive(0, 3, { url: 'http://127.0.0.1:9791/mcp' }), rive(0, 3, { artboardName: 'A' }),
    rive(0, 3, { frames: [0, 1] }), rive(0, 3, { soloLayers: [] }), rive(0, 3, { outputSpec: {} }), rive(0, 3, { fps: 24 }),
    rive(0, 3, { range: { start: 0 } }), rive(0, 3, { range: { end: 3 } }), rive(0, 3, { range: { start: 0, end: 3, step: 1 } }),
    rive(0.5, 3), rive(-1, 3), rive(0, last + 1), rive('0', 3), rive(0, 3, { range: [0, 3] }), null, [], 'x',
  ];
  for (const payload of flawed) {
    assert.equal(inSchema(payload), false, 'schema: ' + JSON.stringify(payload));
    assert.equal(inContract(payload), false, 'contract: ' + JSON.stringify(payload));
  }
  // What a JSON schema cannot say: the range is ascending and covers at most MAX_RIVE_FRAMES frames.
  for (const payload of [rive(3, 2), rive(5, 1205), rive(0, last)]) {
    assert.equal(inSchema(payload), true, JSON.stringify(payload));
    assert.equal(inContract(payload), false, JSON.stringify(payload));
  }
  assert.throws(() => contract.payload(BEGIN, rive(3, 2)), /precede/);
  assert.throws(() => contract.payload(BEGIN, rive(5, 1205)), /at most 1200 frames/);
  // A Rive payload is no other begin with a different shape.
  assert.throws(() => contract.payload(contract.SVG_BEGIN, rive(0, 3)), TypeError);
  assert.throws(() => contract.payload(contract.MEDIA_BEGIN, rive(0, 3)), TypeError);
  assert.equal(inContract({ documentSnapshotId: SNAPSHOT, contextId: 'scene-root', outputHandle: 'output/a', frames: [0] }), false);
});

test('the real SDK carries the three operations: revision rules, closed payloads, correlated receipts', async () => {
  const begin = example.request;
  const status = { ...descriptor.examples.find((e) => e.request.operation === 'job.export.svg.status').request, operation: STATUS };
  assert.ok(v.check({ $ref: '#/$defs/Request' }, begin));
  for (const request of [begin, status, { ...status, operation: CANCEL }]) {
    assert.ok(v.check({ $ref: '#/$defs/Request' }, request), request.operation);
    assert.doesNotThrow(() => validateRequest(request), request.operation);
  }
  const noRevision = { ...begin }; delete noRevision.expectedRevision;
  assert.throws(() => validateRequest(noRevision), /expectedRevision/);
  assert.throws(() => validateRequest({ ...status, expectedRevision: 0 }), /expectedRevision/);
  assert.throws(() => validateRequest({ ...begin, payload: { ...begin.payload, extra: 1 } }), TypeError);
  assert.throws(() => validateRequest({ ...begin, payload: { ...begin.payload, range: { start: 4, end: 1 } } }), /precede/);
  assert.throws(() => validateRequest({ ...begin, operation: 'job.export.rive.begins' }), /not admitted/);
  assert.throws(() => validateRequest({ ...status, payload: { jobId: 'a b' } }), TypeError);
  const send = (request, reply) => createNativeApplicationAdapter('ui', { dispatch: async () => reply }).dispatch(request);
  assert.deepEqual(await send(begin, example.response), example.response);
  const running = example.response.result;
  await assert.rejects(() => send(begin, { ...example.response, result: { ...running, pinnedRevision: 1 } }), /snapshot/);
  await assert.rejects(() => send(begin, { ...example.response, instanceId: 'other' }), /owner/);
  await assert.rejects(() => send(status, { ...example.response, requestId: status.requestId, result: { ...running, jobId: 'native-export-job-2' } }), /another job/);
  // No file: success names the output handle with an empty file list; an editor refusal is a typed indeterminate failure.
  const done = { ...running, status: 'succeeded', progress: 1, artifact: { target: 'output/fixture', files: [] }, externalEffectDisposition: 'committed' };
  assert.deepEqual((await send(begin, { ...example.response, result: done })).result.artifact, { target: 'output/fixture', files: [] });
  const refused = { ...running, status: 'failed', error: { code: 'publish_failed', message: 'injected editor failure', details: { reason: 'rive_editor_failed' } }, externalEffectDisposition: 'indeterminate' };
  assert.ok(v.check({ $ref: '#/$defs/JobReceipt' }, refused));
  assert.deepEqual((await send(begin, { ...example.response, result: refused })).result.error.details, { reason: 'rive_editor_failed' });
  // The Rive reasons belong to Rive receipts only: a Lottie receipt carrying one is refused, as before.
  assert.deepEqual(contract.RIVE_REASONS.slice(-3), ['rive_editor_failed', 'rive_plan_refused', 'encoded_budget_exceeded']);
  const lottieFailed = { ...refused, cleanup: { status: 'complete' }, externalEffectDisposition: 'none' };
  assert.throws(() => contract.result(contract.LOTTIE_STATUS, lottieFailed), /not admitted/);
  const cancelled = { ...running, status: 'cancelled', externalEffectDisposition: 'indeterminate' };
  assert.equal((await send(status, { ...example.response, requestId: status.requestId, result: { ...cancelled, jobId: running.jobId } })).result.status, 'cancelled');
  // The staging receipt shapes of the other jobs are not Rive receipts, and a Rive success never names a file.
  for (const bad of [{ ...running, cleanup: { status: 'pending' } }, { ...done, artifact: { target: 'output/fixture', files: ['a.riv'] } },
    { ...done, cleanup: { status: 'complete' } }, { ...refused, error: undefined }, { ...cancelled, externalEffectDisposition: 'committed' },
    { ...cancelled, error: { code: 'frame_failed', message: 'cancelled' } }]) {
    const result = JSON.parse(JSON.stringify(bad));
    await assert.rejects(() => send(begin, { ...example.response, result }), Error, JSON.stringify(bad));
  }
  // Until the host registers the route, the typed refusal is what every caller receives.
  const refusal = { apiVersion: 2, requestId: begin.requestId, instanceId: begin.instanceId, documentId: begin.documentId, contentRevision: 0, ok: false, error: { code: 'unavailable', message: 'host export route is not registered' } };
  assert.equal((await send(begin, refusal)).error.code, 'unavailable');
});

// Every outcome the engine job ends in, as protocol::job_receipt writes it (pinned by the native-engine test
// every_outcome_is_pinned_as_its_wire_receipt), is a valid v2 JobReceipt and passes the wire's Rive receipt check.
test('every receipt the native Rive job can produce passes the wire check', () => {
  const outcomes = read('native-engine', 'tests', 'fixtures', 'native-vector-export-rive', 'receipts.json');
  assert.deepEqual(Object.keys(outcomes).sort(), ['cancel_callback_panicked', 'cancelled_before_editor', 'cancelled_mid_conversation',
    'editor_refused', 'editor_reply_refused', 'frame_failed', 'over_budget_before_editor', 'over_budget_mid_conversation', 'running', 'succeeded']);
  for (const [label, receipt] of Object.entries(outcomes)) {
    assert.ok(v.check({ $ref: '#/$defs/JobReceipt' }, receipt), label);
    for (const operation of [BEGIN, STATUS, CANCEL]) assert.doesNotThrow(() => contract.result(operation, receipt), label);
  }
});
