'use strict';
// #2357: the two Lottie fronts of export.js (modal and render queue) reach the native owner's
// Lottie job through the real adapter, the real object session and the real request adapter.
// Only the Tauri command, the save dialog and the file read-back are fixtures.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const Project = require('../src/js/adapters/native-object-project.js');

const root = path.resolve(__dirname, '..');
const read = (file) => fs.readFileSync(path.join(root, file), 'utf8');
const exportSource = read('src/js/export.js');
const LOTTIE = '{"v":"5.7.0","fr":24,"layers":[]}';

function between(source, first, last) {
  const start = source.indexOf(first);
  assert.notEqual(start, -1, `missing ${first}`);
  const end = source.indexOf(last, start + first.length);
  assert.notEqual(end, -1, `missing ${last}`);
  return source.slice(start, end);
}

async function session(options = {}) {
  let installed = false, opened = false;
  const requests = [];
  const metadata = {
    apiVersion: 2, instanceId: 'instance', documentId: 'blank-document', lifecycleGeneration: 1,
    documentSnapshotId: 'blank-snapshot', contentRevision: 0, canvasW: 64, canvasH: 64,
    fps: 24, totalFrames: options.totalFrames || 120, waIn: 0, waOut: 119, canvasBg: '#ffffff',
    documentDigest: 'a'.repeat(64), byteCount: 904, layers: [{ layerUid: 'layer-1' }],
    reference: null, undoDepth: 0, redoDepth: 0,
  };
  const project = Project.create({
    mapping: () => ({ cssBounds: { x: 0, y: 0, width: 64, height: 64 },
      physicalExtent: { width: 64, height: 64 }, compositionExtent: { width: 64, height: 64 }, reportedDpr: 1 }),
    frame: () => 0,
    soloLayers: () => (installed && opened ? options.solo || [] : []),
    invoke: async (command, args) => {
      const request = args && JSON.parse(args.requestJson);
      if (command === 'nemo_native_object_client_status') return { ...metadata, available: installed };
      if (command === 'nemo_native_object_bootstrap') {
        installed = true;
        return { ...metadata, requestId: request.requestId, resourceCount: 0, viewportAvailable: false };
      }
      if (command === 'nemo_native_object_reference' && request.action.kind === 'inspect') {
        return { ...metadata, requestId: request.requestId };
      }
      if (command === 'nemo_native_object_preview') return { status: 'presented', workId: 'blank-preview', viewGeneration: 1 };
      assert.equal(command, 'nemo_native_object_export');
      requests.push(request);
      if (options.overBudget) {
        return { apiVersion: 2, requestId: request.requestId, instanceId: metadata.instanceId,
          documentId: metadata.documentId, contentRevision: 0, documentSnapshotId: metadata.documentSnapshotId,
          status: 'failed', cleanupStatus: 'complete', externalEffectDisposition: options.disposition || 'contained',
          errorCode: options.code || 'frame_failed', errorMessage: options.message || 'LOTTIE encoded byte budget exceeded',
          errorReason: options.reason === undefined ? 'encoded_budget_exceeded' : options.reason,
          artifactFiles: [], published: false, cleanupComplete: true };
      }
      if (options.refuse) throw new Error('object export refused: native Lottie export frames must be one bounded contiguous range');
      return { apiVersion: 2, requestId: request.requestId, instanceId: metadata.instanceId,
        documentId: metadata.documentId, contentRevision: 0, documentSnapshotId: metadata.documentSnapshotId,
        status: 'succeeded', cleanupStatus: 'complete', externalEffectDisposition: 'committed',
        errorCode: null, artifactFiles: options.files || ['animation.json'], published: true, cleanupComplete: true };
    },
  });
  await project.openPath('/blank-120.json');
  opened = true;
  return { project, requests };
}

function harness(authority, options = {}) {
  const calls = [];
  const ctx = { SM: { t: (k) => k },
    console, JSON, Promise, Error, TypeError, Number, Object, Array,
    state: { waIn: 0, waOut: 11, fps: 24, canvasW: 64, canvasH: 64, exportIncludeShadowGuides: options.shadow === true },
    Blob: class { constructor() { calls.push('browser-blob'); } },
    URL: { createObjectURL: () => { calls.push('browser-url'); return 'blob:x'; }, revokeObjectURL() {} },
    document: { createElement: () => ({ click() { calls.push('browser-download'); } }) },
    lottieBuild: (start, end) => { calls.push(['legacy-build', start, end]); return { legacy: true }; },
    saveAllLayerFrames() { calls.push('legacy-save'); },
  };
  ctx.window = ctx;
  if (options.tauri !== false) {
    ctx.__TAURI__ = {
      dialog: { save: async (spec) => { calls.push(['picker', spec.defaultPath]); return options.pick ? options.pick() : '/out/walk.json'; } },
      fs: {
        writeTextFile: async (file) => { calls.push(['legacy-write', file]); },
        readTextFile: async (file) => { calls.push(['read-back', file]); if (options.unreadable) throw new Error('scope'); return LOTTIE; },
      },
    };
  }
  if (authority) ctx.NemoNativeOpacityCutover = authority;
  vm.createContext(ctx);
  vm.runInContext(read('src/js/adapters/native-main-lottie-export.js'), ctx, { filename: 'native-main-lottie-export.js' });
  vm.runInContext(
    between(exportSource, 'function exportTauriAvailable(){', '\nfunction exportEnsureLayer(') + '\n' +
    between(exportSource, 'function exportFrameRange(opts){', '\nasync function exportMkdir(') + '\n' +
    between(exportSource, 'function exportNativeLottie(){', '\n// Render Quality') + '\n' +
    'window.SMExport={exportLottieToPath:exportLottieToPath,\n' +
    between(exportSource, '  exportLottie:async function(opts){', '\n};') + '\n};',
    ctx, { filename: 'lottie-fronts.js' });
  return { ctx, calls };
}
// The object session wrapped the way native-opacity-operations publishes it to export.js.
function owner(project, overrides = {}) {
  return Object.assign({
    blocksLegacy: () => true, isActive: () => project.isActive(), identity: () => project.info(),
    exportLottie: project.exportLottie,
  }, overrides);
}

test('the modal front publishes one native Lottie file for the work area and returns it for preview', async () => {
  const { project, requests } = await session({ solo: ['layer-1'] });
  const before = JSON.stringify(project.info());
  const { ctx, calls } = harness(owner(project), { shadow: true });
  const result = await ctx.SMExport.exportLottie({});
  assert.deepEqual(JSON.parse(JSON.stringify(result)), { ok: true, path: '/out/walk.json', json: JSON.parse(LOTTIE) });
  assert.deepEqual(calls, [['picker', 'animation.json'], ['read-back', '/out/walk.json']]);
  assert.equal(requests.length, 1);
  const request = requests[0];
  assert.equal(request.format, 'lottie');
  assert.equal(request.destinationDirectory, '/out/walk.json');
  assert.deepEqual(request.frames, Array.from({ length: 12 }, (_, frame) => frame));
  assert.equal(request.frame, 0);
  assert.equal(request.includeShadowGuides, true);
  assert.deepEqual(request.soloLayers, ['layer-1']);
  assert.equal(request.maximumEncodedBytes, 64 * 1024 * 1024);
  assert.equal(Object.hasOwn(request, 'frameRange'), false);
  assert.deepEqual([request.instanceId, request.documentId, request.contentRevision, request.documentSnapshotId,
    request.lifecycleGeneration], ['instance', 'blank-document', 0, 'blank-snapshot', 1]);
  assert.equal(JSON.stringify(project.info()), before, 'export leaves the pinned document untouched');
});

test('the render-queue front writes the given path without a picker and omits default options', async () => {
  const { project, requests } = await session();
  const { ctx, calls } = harness(owner(project), { unreadable: true });
  const result = await ctx.SMExport.exportLottieToPath('/queue/shot.json', { start: 3, end: 3 });
  assert.deepEqual(JSON.parse(JSON.stringify(result)), { ok: true, path: '/queue/shot.json' });
  assert.deepEqual(calls, [['read-back', '/queue/shot.json']], 'an unreadable artifact only skips the preview');
  assert.equal(requests[0].frame, 3);
  assert.equal(Object.hasOwn(requests[0], 'frames'), false, 'a single frame rides the selector');
  assert.equal(Object.hasOwn(requests[0], 'includeShadowGuides'), false);
  assert.equal(Object.hasOwn(requests[0], 'soloLayers'), false);
  assert.equal(requests[0].format, 'lottie');
});

test('native refusals are typed and never reach the legacy writer, the picker or the host', async () => {
  const { project, requests } = await session();
  const cases = [
    [owner(project, { exportLottie: undefined }), {}, 'Lottie export is not available for native projects yet.'],
    [owner(project, { isActive: () => false }), {}, 'Lottie export is not available for native projects yet.'],
    [owner(project), { start: 0, end: 1200 }, 'Native Lottie export is limited to 1200 frames per file; shorten the work area.'],
  ];
  for (const [authority, opts, error] of cases) {
    for (const front of ['exportLottie', 'exportLottieToPath']) {
      const { ctx, calls } = harness(authority);
      const result = await (front === 'exportLottie' ? ctx.SMExport.exportLottie(opts) : ctx.SMExport.exportLottieToPath('/out/a.json', opts));
      assert.deepEqual(JSON.parse(JSON.stringify(result)), { ok: false, unavailable: true, error });
      assert.deepEqual(calls, []);
    }
  }
  const browser = harness(owner(project), { tauri: false });
  assert.equal((await browser.ctx.SMExport.exportLottie({})).ok, false);
  assert.deepEqual(browser.calls, [], 'no browser download of a legacy build under native authority');
  const invalid = harness(owner(project));
  await assert.rejects(invalid.ctx.SMExport.exportLottie({ start: 4, end: 2 }), /frame range is invalid/);
  assert.deepEqual(invalid.calls, []);
  assert.deepEqual(requests, []);
});

test('cancellation, a changed owner and an unconfirmed or refused job publish no success', async () => {
  const { project, requests } = await session();
  const cancelled = harness(owner(project), { pick: () => null });
  assert.deepEqual(JSON.parse(JSON.stringify(await cancelled.ctx.SMExport.exportLottie({}))), { cancelled: true });
  const aborted = new AbortController(); aborted.abort();
  const early = harness(owner(project));
  assert.deepEqual(JSON.parse(JSON.stringify(await early.ctx.SMExport.exportLottie({ signal: aborted.signal }))), { cancelled: true });
  assert.deepEqual(early.calls, []);

  let revision = 0;
  const moving = owner(project, { identity: () => Object.assign({}, project.info(), { contentRevision: revision }) });
  const changed = harness(moving, { pick: () => { revision = 1; return '/out/walk.json'; } });
  await assert.rejects(changed.ctx.SMExport.exportLottie({}), /owner changed while choosing destination/);
  assert.deepEqual(requests, []);

  const wrong = await session({ files: ['frame_0001.svg'] });
  await assert.rejects(harness(owner(wrong.project)).ctx.SMExport.exportLottie({}), /publication is unconfirmed/);
  const refused = await session({ refuse: true });
  const refusedHarness = harness(owner(refused.project));
  await assert.rejects(refusedHarness.ctx.SMExport.exportLottie({}), /one bounded contiguous range/);
  assert.equal(refusedHarness.calls.some((call) => call[0] === 'read-back' || String(call[0]).startsWith('legacy')), false);
});

test('a signal aborted while the job waits in the owner queue ends cancelled without a host request', async () => {
  const { project, requests } = await session();
  const controller = new AbortController();
  // The abort lands after the adapter's own checks and before the queued request is built.
  const queued = owner(project, { exportLottie: (...args) => { controller.abort(); return project.exportLottie(...args); } });
  const { ctx, calls } = harness(queued);
  const result = await ctx.SMExport.exportLottieToPath('/queue/a.json', { start: 0, end: 1, signal: controller.signal });
  assert.deepEqual(JSON.parse(JSON.stringify(result)), { cancelled: true });
  assert.deepEqual(calls, []);
  assert.deepEqual(requests, []);
});

test('a whole work area up to the 1200-frame engine cap rides one frameRange request', async () => {
  const { project, requests } = await session({ totalFrames: 1300 });
  const { ctx } = harness(owner(project));
  const full = await ctx.SMExport.exportLottieToPath('/queue/full.json', { start: 100, end: 1299 });
  assert.equal(full.ok, true);
  assert.deepEqual(requests[0].frameRange, { start: 100, end: 1299 });
  assert.equal(requests[0].frame, 100);
  assert.equal(Object.hasOwn(requests[0], 'frames'), false, 'a range past one batch is never a 1200-entry list');
  assert.equal(requests[0].format, 'lottie');
  // One batch or less keeps the explicit list; one frame more than the cap never leaves the adapter.
  await ctx.SMExport.exportLottieToPath('/queue/short.json', { start: 0, end: 31 });
  assert.equal(requests[1].frames.length, 32);
  assert.equal(Object.hasOwn(requests[1], 'frameRange'), false);
  const over = await ctx.SMExport.exportLottieToPath('/queue/over.json', { start: 99, end: 1299 });
  assert.equal(over.unavailable, true);
  await assert.rejects(project.exportLottie('/queue/over.json', Array.from({ length: 1201 }, (_, i) => i)), /frame range is invalid/);
  assert.equal(requests.length, 2);
  // PNG and SVG keep their own bounds on the same session.
  await assert.rejects(project.exportSvg('/out/svg', Array.from({ length: 33 }, (_, i) => i)), /frame range is invalid/);
});

test('an over-budget file is a typed, localized refusal that says how to get under it', async () => {
  const { project, requests } = await session({ overBudget: true });
  for (const front of ['exportLottie', 'exportLottieToPath']) {
    const { ctx, calls } = harness(owner(project));
    const result = await (front === 'exportLottie' ? ctx.SMExport.exportLottie({}) : ctx.SMExport.exportLottieToPath('/out/a.json', {}));
    assert.deepEqual(JSON.parse(JSON.stringify(result)), { ok: false, unavailable: true,
      error: 'The Lottie file would exceed 64 MB; shorten the work area or simplify the drawing.' });
    assert.equal(calls.some((call) => call[0] === 'read-back'), false, 'nothing was published to read back');
  }
  const { ctx } = harness(owner(project));
  ctx.SM = { t: (key) => (key === 'exportLottieTooLarge' ? 'Plus de {n} Mo.' : key) };
  assert.equal((await ctx.SMExport.exportLottie({})).error, 'Plus de 64 Mo.');
  assert.equal(requests.length, 3);
  assert.equal(read('src/js/i18n.js').match(/exportLottieTooLarge:'[^\n']*\{n\}[^\n']*',/g).length, 4);
  // The stable reason decides, never the message text: without it the failure is the frame refusal below.
  const worded = await session({ overBudget: true, reason: null });
  assert.equal((await harness(owner(worded.project)).ctx.SMExport.exportLottie({})).error, FRAME_FAILED);
  const renamed = await session({ overBudget: true, message: 'another wording' });
  assert.equal((await harness(owner(renamed.project)).ctx.SMExport.exportLottie({})).unavailable, true);
  // The same failed receipt on another format stays the generic unconfirmed publication.
  await assert.rejects(project.exportSvg('/out/svg', [0, 1]), /publication is unconfirmed/);
});

const FRAME_FAILED = 'The Lottie export stopped on a frame it could not write. Nothing was saved; try again.';
test('a job that stops on a frame before writing is a clear, translated refusal that keeps the engine detail', async () => {
  const detail = 'object export permit refused: Stale';
  const { project } = await session({ overBudget: true, reason: null, message: detail });
  for (const front of ['exportLottie', 'exportLottieToPath']) {
    const { ctx, calls } = harness(owner(project));
    const result = await (front === 'exportLottie' ? ctx.SMExport.exportLottie({}) : ctx.SMExport.exportLottieToPath('/out/a.json', {}));
    assert.deepEqual(JSON.parse(JSON.stringify(result)), { ok: false, unavailable: true, error: FRAME_FAILED,
      detail: 'Native Lottie export failed: ' + detail });
    assert.equal(calls.some((call) => call[0] === 'read-back'), false, 'nothing was published to read back');
  }
  // The sentence is a native SM.t key with fr, ja and es rows (adapters/i18n-native-labels.js).
  const Labels = require('../src/js/adapters/i18n-native-labels.js');
  for (const lang of ['fr', 'ja', 'es']) assert.ok(Labels[lang][FRAME_FAILED] && Labels[lang][FRAME_FAILED] !== FRAME_FAILED, lang);
  const { ctx } = harness(owner(project));
  ctx.SM = { t: (key) => Labels.ja[key] || key };
  assert.equal((await ctx.SMExport.exportLottie({})).error, Labels.ja[FRAME_FAILED]);
  // A failed write, or an effect the job cannot prove absent, stays the unconfirmed publication.
  for (const options of [{ code: 'write_failed' }, { disposition: 'indeterminate' }]) {
    const other = await session({ overBudget: true, reason: null, ...options });
    await assert.rejects(harness(owner(other.project)).ctx.SMExport.exportLottie({}), /publication is unconfirmed/);
  }
});

test('the frame-limit refusal is localized through SM.t in every locale block', async () => {
  const { project } = await session();
  const { ctx } = harness(owner(project));
  ctx.SM = { t: (key) => (key === 'exportLottieTooLong' ? 'Limite : {n} images.' : key) };
  const result = await ctx.SMExport.exportLottie({ start: 5, end: 1205 });
  assert.deepEqual(JSON.parse(JSON.stringify(result)), { ok: false, unavailable: true, error: 'Limite : 1200 images.' });
  const blocks = read('src/js/i18n.js').match(/exportLottieTooLong:'[^\n]*\{n\}[^\n]*',/g);
  assert.equal(blocks && blocks.length, 4);
});

test('the object session refuses a gapped Lottie range before any host request', async () => {
  const { project, requests } = await session();
  await assert.rejects(project.exportLottie('/out/a.json', [0, 2]), /frame range is invalid/);
  await assert.rejects(project.exportLottie('/out/a.json', []), /frame range is invalid/);
  assert.deepEqual(requests, []);
});

test('legacy projects still build and write the Paper Lottie through both fronts', async () => {
  const modal = harness(null);
  const result = await modal.ctx.SMExport.exportLottie({});
  assert.equal(result.ok, true);
  assert.deepEqual(modal.calls, [['legacy-build', 0, 11], ['picker', 'animation.json'], ['legacy-write', '/out/walk.json']]);
  const queue = harness({ blocksLegacy: () => false });
  await queue.ctx.SMExport.exportLottieToPath('/queue/a.json', { start: 1, end: 2 });
  assert.deepEqual(queue.calls, [['legacy-build', 1, 2], ['legacy-write', '/queue/a.json']]);
  const browser = harness(null, { tauri: false });
  assert.equal((await browser.ctx.SMExport.exportLottie({})).browserFallback, true);
});
