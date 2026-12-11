'use strict';
// #2357: the public declaration of the native Lottie export job (job.export.lottie.*): one declaration per operation,
// schema <-> contract agreement on every structural flaw, and the real common SDK carrying the three operations.
// The host route is not registered: the capability stays typed unavailable and no legacy writer exists.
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

const BEGIN = 'job.export.lottie.begin', STATUS = 'job.export.lottie.status', CANCEL = 'job.export.lottie.cancel';
const v = validator(schema);
const inSchema = v.def('ExportLottieBeginPayload');
const inContract = (payload) => { try { contract.payload(BEGIN, payload); return true; } catch (error) { assert.ok(error instanceof TypeError || error instanceof RangeError, String(error)); return false; } };
const lottie = (start, end, extra) => ({ documentSnapshotId: SNAPSHOT, contextId: 'scene-root', outputHandle: 'output/a', range: { start, end }, ...extra });
const example = descriptor.examples.find((e) => e.request.operation === BEGIN);

test('the three Lottie operations are declared once each in the v2 union and by the vector export descriptor', () => {
  for (const operation of [BEGIN, STATUS, CANCEL]) {
    const found = schema.$defs.Request.oneOf.filter((b) => b.allOf[1].properties.operation.const === operation || (b.allOf[1].properties.operation.enum || []).includes(operation));
    assert.equal(found.length, 1, operation);
    const begin = operation === BEGIN;
    assert.equal(found[0].allOf[0].$ref, begin ? '#/$defs/RequiredRevisionRequest' : '#/$defs/ForbiddenRevisionRequest', operation);
    assert.equal(found[0].allOf[1].properties.payload.$ref, begin ? '#/$defs/ExportLottieBeginPayload' : '#/$defs/JobIdPayload');
    assert.ok(descriptor.operations.includes(operation) && typeof descriptor.purposes[operation] === 'string', operation);
    assert.ok(contract.admitted(operation));
    assert.equal(contract.requiresRevision(operation), begin);
  }
  assert.deepEqual([contract.LOTTIE_BEGIN, contract.LOTTIE_STATUS, contract.LOTTIE_CANCEL], [BEGIN, STATUS, CANCEL]);
  assert.equal(descriptor.availability.state, 'unavailable');
  assert.equal(descriptor.authority.fallback, 'none');
  assert.ok(descriptor.resourceBoundary.forbidden.includes('Lottie JSON'));
  assert.match(descriptor.semantics, new RegExp(`at most ${contract.MAX_LOTTIE_FRAMES} frames`));
});

test('schema and contract agree on every structural flaw; order and the frame cap are the contract\'s alone', () => {
  const last = 4294967295;
  for (const payload of [lottie(0, 0), lottie(5, 1204), lottie(last - 1199, last), lottie(2, 2, { includeShadowGuides: true }), example.request.payload]) {
    assert.ok(inSchema(payload) && inContract(payload), JSON.stringify(payload));
  }
  const without = (key) => { const payload = lottie(0, 3); delete payload[key]; return payload; };
  const flawed = [
    without('documentSnapshotId'), without('contextId'), without('outputHandle'), without('range'),
    lottie(0, 3, { contextId: 'other' }), lottie(0, 3, { outputHandle: '' }), lottie(0, 3, { includeShadowGuides: 1 }),
    lottie(0, 3, { frames: [0, 1] }), lottie(0, 3, { soloLayers: [] }), lottie(0, 3, { outputSpec: {} }), lottie(0, 3, { fps: 24 }),
    lottie(0, 3, { range: { start: 0 } }), lottie(0, 3, { range: { end: 3 } }), lottie(0, 3, { range: { start: 0, end: 3, step: 1 } }),
    lottie(0.5, 3), lottie(-1, 3), lottie(0, last + 1), lottie('0', 3), lottie(0, 3, { range: [0, 3] }), null, [], 'x',
  ];
  for (const payload of flawed) {
    assert.equal(inSchema(payload), false, 'schema: ' + JSON.stringify(payload));
    assert.equal(inContract(payload), false, 'contract: ' + JSON.stringify(payload));
  }
  // What a JSON schema cannot say: the range is ascending and covers at most MAX_LOTTIE_FRAMES frames.
  for (const payload of [lottie(3, 2), lottie(5, 1205), lottie(0, last)]) {
    assert.equal(inSchema(payload), true, JSON.stringify(payload));
    assert.equal(inContract(payload), false, JSON.stringify(payload));
  }
  assert.throws(() => contract.payload(BEGIN, lottie(3, 2)), /precede/);
  assert.throws(() => contract.payload(BEGIN, lottie(5, 1205)), /at most 1200 frames/);
  // A Lottie payload is no other begin, and the other begins are not a Lottie begin.
  assert.throws(() => contract.payload(contract.SVG_BEGIN, lottie(0, 3)), TypeError);
  assert.throws(() => contract.payload(contract.MEDIA_BEGIN, lottie(0, 3)), TypeError);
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
  assert.throws(() => validateRequest({ ...begin, operation: 'job.export.lottie.begins' }), /not admitted/);
  assert.throws(() => validateRequest({ ...status, payload: { jobId: 'a b' } }), TypeError);
  const send = (request, reply) => createNativeApplicationAdapter('ui', { dispatch: async () => reply }).dispatch(request);
  assert.deepEqual(await send(begin, example.response), example.response);
  const running = example.response.result;
  await assert.rejects(() => send(begin, { ...example.response, result: { ...running, pinnedRevision: 1 } }), /snapshot/);
  await assert.rejects(() => send(begin, { ...example.response, instanceId: 'other' }), /owner/);
  await assert.rejects(() => send(status, { ...example.response, requestId: status.requestId, result: { ...running, jobId: 'native-export-job-2' } }), /another job/);
  const done = { ...running, status: 'succeeded', progress: 1, artifact: { target: 'output/fixture', files: ['animation.json'] }, cleanup: { status: 'complete' }, externalEffectDisposition: 'committed' };
  assert.deepEqual((await send(begin, { ...example.response, result: done })).result.artifact.files, ['animation.json']);
  // Until the host registers the route, the typed refusal is what every caller receives.
  const refusal = { apiVersion: 2, requestId: begin.requestId, instanceId: begin.instanceId, documentId: begin.documentId, contentRevision: 0, ok: false, error: { code: 'unavailable', message: 'host export route is not registered' } };
  assert.equal((await send(begin, refusal)).error.code, 'unavailable');
});

// Every outcome the engine job ends in, as protocol::job_receipt writes it (pinned by the native-engine test
// every_outcome_is_pinned_as_its_wire_receipt), is a valid v2 JobReceipt and passes the wire's Lottie receipt check.
test('every receipt the native Lottie job can produce passes the wire check', () => {
  const outcomes = read('native-engine', 'tests', 'fixtures', 'native-vector-export-lottie', 'receipts.json');
  assert.deepEqual(Object.keys(outcomes).sort(), ['cancel_callback_panicked', 'cancelled_before_write', 'cancelled_mid_range',
    'foreign_manifest', 'frame_failed', 'over_budget', 'over_budget_cleanup_failed', 'publish_failed', 'publish_failed_cleanup_retried',
    'running', 'staging_failed', 'succeeded', 'write_failed']);
  for (const [label, receipt] of Object.entries(outcomes)) {
    assert.ok(v.check({ $ref: '#/$defs/JobReceipt' }, receipt), label);
    for (const operation of [BEGIN, STATUS, CANCEL]) assert.doesNotThrow(() => contract.result(operation, receipt), label);
  }
  // An attempted publication that did not succeed is the wire's uncontained shape: failed cleanup, indeterminate effect.
  for (const label of ['publish_failed', 'foreign_manifest', 'publish_failed_cleanup_retried']) {
    const { error, cleanup, externalEffectDisposition } = outcomes[label];
    assert.deepEqual([error.code, cleanup.status, cleanup.error.code, externalEffectDisposition], ['cleanup_failed', 'failed', 'cleanup_failed', 'indeterminate'], label);
  }
  assert.deepEqual(outcomes.over_budget.error.details, { reason: 'encoded_budget_exceeded' });
  // The shapes the job emitted before are refused: a cancellation with an error, a running receipt without pending
  // cleanup, a code off the wire, and a contained failure with an indeterminate effect.
  const { cancelled_mid_range: cancelled, running, frame_failed: failed } = outcomes;
  for (const bad of [{ ...cancelled, error: { code: 'cancelled', message: 'object export cancelled' } },
    { ...cancelled, error: { code: 'authority_released', message: 'object export authority released' } },
    { ...running, cleanup: { status: 'not_required' } }, { ...failed, error: { code: 'schedule_failed', message: 'm' } },
    { ...failed, error: { code: 'publish_failed', message: 'm' }, externalEffectDisposition: 'indeterminate' }]) {
    assert.throws(() => contract.result(STATUS, bad), Error, JSON.stringify(bad));
  }
  // The Lottie reason is the Lottie receipt's alone; the Rive reasons stay the Rive receipt's.
  assert.deepEqual(contract.LOTTIE_REASONS.slice(-1), ['encoded_budget_exceeded']);
  assert.throws(() => contract.result(contract.SVG_STATUS, outcomes.over_budget), /not admitted/);
  assert.throws(() => contract.result(contract.MEDIA_STATUS, outcomes.over_budget), /not admitted/);
  const riveReason = { ...failed, error: { ...failed.error, details: { reason: 'rive_editor_failed' } } };
  assert.throws(() => contract.result(STATUS, riveReason), /not admitted/);
});
