'use strict';
// #2357: File > Export > Rive on a native project. The main adapter admits the range, forwards the
// progress and the cancel, and reports as the baseline exportRive does; the request adapter shapes
// the private desktop command (`format: "rive"`) and confirms its receipt. Only the host is a fixture.
const test = require('node:test');
const assert = require('node:assert/strict');
const Main = require('../src/js/adapters/native-main-rive-export.js');
const Exports = require('../src/js/adapters/native-object-project-export.js');

const UNREACHABLE = 'Cannot reach Rive Editor (MCP on 127.0.0.1:9791). Open Rive Editor with its MCP server running, then try again. Detail: ';
const EDITOR_REPLY = { ok: true, artboardId: 'ab', artboardName: 'Nemo_1700000000', animationId: 'an',
  shapeCount: 3, keyframeCount: 12, cameraNested: false };

function main(exportRive, { range = { start: 2, end: 5 }, available = true, active = true } = {}) {
  const calls = [];
  const authority = { isActive: () => active, exportRive: exportRive && (async (...args) => { calls.push(args); return exportRive(...args); }) };
  return { calls, run: Main.create({ authority: () => authority, available: () => available, range: () => range }).run };
}

test('a succeeded receipt reports the editor reply as the baseline result, after the baseline progress line', async () => {
  const lines = [], onProgress = () => {}, signal = new AbortController().signal;
  const { calls, run } = main(async () => ({ status: 'succeeded', externalEffectDisposition: 'committed', rive: EDITOR_REPLY }));
  const result = await run({ onRiveProgress: (line) => lines.push(line), onProgress, signal });
  assert.deepEqual({ ...result }, { ...EDITOR_REPLY, ok: true });
  assert.deepEqual(lines, ['Connecting to Rive Editor…']);
  assert.deepEqual(calls.map(([frames, progress, passed]) => [frames, progress === onProgress, passed === signal]),
    [[[2, 3, 4, 5], true, true]]);
});

test('an editor that is not reachable gives the baseline message; other host errors still throw', async () => {
  const unreachable = Object.assign(new Error('connection refused'), { details: { reason: 'rive_editor_unavailable' } });
  const { run } = main(async () => { throw unreachable; });
  assert.deepEqual(await run({}), { ok: false, error: UNREACHABLE + 'connection refused' });
  const other = main(async () => { throw new Error('native object export is busy'); });
  await assert.rejects(other.run({}), /busy/);
});

test('cancel: before the job, and a cancelled or failed receipt after the first editor call', async () => {
  const aborted = new AbortController(); aborted.abort();
  const before = main(async () => assert.fail('no job after an abort'));
  assert.deepEqual(await before.run({ signal: aborted.signal }), { cancelled: true });
  assert.equal(before.calls.length, 0);
  const clean = main(async () => ({ status: 'cancelled', externalEffectDisposition: 'not_started' }));
  assert.deepEqual(await clean.run({}), { cancelled: true });
  const late = main(async () => ({ status: 'cancelled', externalEffectDisposition: 'indeterminate' }));
  assert.deepEqual(await late.run({}), { cancelled: true, partial: true, note: ' (Rive Editor may hold a partial artboard.)' });
  const failed = main(async () => ({ status: 'failed', externalEffectDisposition: 'indeterminate', errorMessage: 'editor said no' }));
  assert.deepEqual(await failed.run({}), { ok: false, error: 'editor said no (Rive Editor may hold a partial artboard.)', partial: true });
});

test('admission: no native owner keeps the legacy exporter; refusals are typed and start no job', async () => {
  assert.equal(await Main.create({ authority: () => null, available: () => true, range: () => ({}) }).run({}), null);
  assert.equal((await main(null).run({})).error, 'Rive export is not available for native projects yet.');
  assert.equal((await main(async () => assert.fail(), { available: false }).run({})).ok, false);
  const long = await main(async () => assert.fail(), { range: { start: 0, end: Main.MAX_FRAMES } }).run({});
  assert.deepEqual({ ok: long.ok, unavailable: long.unavailable }, { ok: false, unavailable: true });
});

function ports(receiptFor, cancels) {
  const requests = [];
  return { requests, ports: {
    enqueue: (action) => action({ totalFrames: 120 }),
    frameRequest: (frame) => ({ apiVersion: 2, requestId: 'req-' + frame, instanceId: 'i', documentId: 'd',
      contentRevision: 4, documentSnapshotId: 's', frameIndex: frame }),
    soloLayers: () => [],
    invoke: async (request) => { requests.push(request); return receiptFor(request); },
    cancel: async (id) => { cancels.push(id); },
  } };
}

function receipt(request, patch = {}) {
  return { apiVersion: 2, requestId: request.requestId, instanceId: 'i', documentId: 'd', contentRevision: 4,
    documentSnapshotId: 's', status: 'succeeded', cleanupStatus: 'not_required', cleanupComplete: true,
    artifactFiles: [], published: true, externalEffectDisposition: 'committed', errorCode: null, rive: EDITOR_REPLY, ...patch };
}

test('the private desktop request is format rive with the range, no destination and the encoded-bytes bound', async () => {
  const cancels = [], progress = [];
  const { requests, ports: p } = ports((request) => receipt(request), cancels);
  const result = await Exports.rive(p, [3, 4, 5], (done, total) => progress.push([done, total]));
  assert.equal(result.rive, EDITOR_REPLY);
  assert.deepEqual(requests.map(({ format, frameRange, destinationDirectory, maximumEncodedBytes }) =>
    ({ format, frameRange, destinationDirectory, maximumEncodedBytes })),
  [{ format: 'rive', frameRange: { start: 3, end: 5 }, destinationDirectory: '', maximumEncodedBytes: 64 * 1024 * 1024 }]);
  assert.deepEqual(progress, [[3, 3]]);
  assert.deepEqual(cancels, []);
  await assert.rejects(Exports.rive(p, [3, 5]), /frame range is invalid/);
  await assert.rejects(Exports.rive(ports((request) => receipt(request, { artifactFiles: ['x.riv'] }), []).ports, [1]),
    /receipt is unconfirmed/);
  await assert.rejects(Exports.rive(ports((request) => receipt(request, { requestId: 'other' }), []).ports, [1]),
    /receipt is unconfirmed/);
});

test('an abort while the host holds the conversation asks the host to cancel that request', async () => {
  const cancels = [], controller = new AbortController();
  const { ports: p } = ports(async (request) => {
    controller.abort();
    await new Promise((resolve) => setImmediate(resolve));
    return receipt(request, { status: 'cancelled', published: false, externalEffectDisposition: 'indeterminate', rive: null });
  }, cancels);
  const result = await Exports.rive(p, [7, 8], undefined, controller.signal);
  assert.equal(result.status, 'cancelled');
  assert.deepEqual(cancels, ['req-7']);
});

test('a range the Rive plan refuses is a clear, translated refusal decided by its stable reason, not its wording', async () => {
  const PLAN = 'Rive export failed: this range holds content the Rive export does not support yet, such as images or bitmap brush strokes.';
  const detail = 'Rive plan refused: Unsupported { source_object_index: 2, reason: "rasters have no admitted Rive representation" }';
  const refused = main(async () => ({ status: 'failed', externalEffectDisposition: 'contained', errorCode: 'frame_failed',
    errorReason: 'rive_plan_refused', errorMessage: detail }));
  assert.deepEqual(await refused.run({}), { ok: false, error: PLAN, partial: false, detail });
  // The sentence is a native SM.t key with fr, ja and es rows; a page without the row keeps the English.
  const Labels = require('../src/js/adapters/i18n-native-labels.js');
  for (const lang of ['fr', 'ja', 'es']) assert.ok(Labels[lang][PLAN] && Labels[lang][PLAN] !== PLAN, lang);
  globalThis.SM = { t: (key) => Labels.fr[key] || key };
  try { assert.equal((await refused.run({})).error, Labels.fr[PLAN]); } finally { delete globalThis.SM; }
  // Without the reason, or once an editor call went out, the engine's own message is kept as before.
  const worded = main(async () => ({ status: 'failed', externalEffectDisposition: 'contained', errorMessage: detail }));
  assert.equal((await worded.run({})).error, detail);
  const partial = main(async () => ({ status: 'failed', externalEffectDisposition: 'indeterminate',
    errorReason: 'rive_plan_refused', errorMessage: 'editor said no' }));
  assert.equal((await partial.run({})).partial, true);
});
