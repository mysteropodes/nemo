'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const workflow = require('../src/js/application/native-opacity-export-workflow.js');

const root = path.resolve(__dirname, '..');
const exportSource = fs.readFileSync(path.join(root, 'src/js/export.js'), 'utf8');
const timelineSource = fs.readFileSync(path.join(root, 'src/js/timeline.js'), 'utf8');

function between(source, first, last) {
  const start = source.indexOf(first);
  assert.notEqual(start, -1, `missing ${first}`);
  const end = source.indexOf(last, start + first.length);
  assert.notEqual(end, -1, `missing ${last}`);
  return source.slice(start, end);
}

function harness(native, options = {}) {
  const calls = [];
  const pngOptions = [];
  const elements = { 'exp-alpha': { checked: !!options.alpha },
    'exp-include-shadow': { checked: false } };
  const ctx = { SM: { t: (k) => k },
    console, Date, Math, Promise, Error, AbortController, parseFloat, setTimeout() {},
    Blob: class { constructor(parts, meta) { calls.push(['browser-blob',parts[0],meta.type]); } },
    URL: { createObjectURL: () => 'blob:svg-fixture', revokeObjectURL: (url) => calls.push(['browser-revoke',url]) },
    state: { totalFrames: options.totalFrames || 21, waIn: 0, waOut: (options.totalFrames || 21) - 1,
      fps: 24, canvasW: 320, canvasH: 180 },
    rangeSel: { value: options.range || 'all' }, fmtSel: { value: options.format || 'png' },
    ALPHA_FORMATS: ['png'], currentExportScale: () => options.scale || 1,
    progEl: { style: {}, textContent: '' }, cancelBtn: { style: {}, disabled: false,
      addEventListener: (_event, fn) => { ctx.cancel = fn; } },
    modal: { style: {} }, SM: { t: (key) => key === 'exportError' ? 'exportError: {e}' : key }, showToast() {},
    saveAllLayerFrames() { calls.push('legacy-save'); },
    document: { getElementById: (id) => elements[id], createElement: () => ({ click() { calls.push(['browser-download',this.download,this.href]); } }) },
    exportTauriAvailable: () => options.browser !== true,
    exportFrameRange: (opts) => ({ start: opts.start, end: opts.end }),
    exportFrameSVGString: (frame) => { calls.push(['legacy-svg-evaluate',frame]); return '<svg>legacy</svg>'; },
    exportSvgSequenceJob: () => ({ run: async (intent) => { calls.push(['legacy-svg-run',intent.start,intent.end]); return {ok:true}; } }),
    exportPickDir: async () => { calls.push('picker'); if (options.pick) return options.pick(); return options.cancelPicker ? null : '/out'; },
    runBtn: { disabled: false, addEventListener: (_event, fn) => { ctx.click = fn; } },
  };
  ctx.window = ctx;
  elements['exp-cancel'] = ctx.cancelBtn;
  if (native) ctx.NemoNativeOpacityCutover = options.nativeAuthority || {
    blocksLegacy: () => true,
    isActive: () => options.active !== false,
    identity: () => options.identity ? options.identity() : ({instanceId:'instance',documentId:'document',contentRevision:0,documentSnapshotId:'snapshot-0',lifecycleGeneration:1}),
    releaseCurrent: async () => { calls.push('release'); },
    exportSvg: options.olderOpacity ? undefined : async (destination, frames, onProgress, signal) => {
      calls.push(['native-svg', Array.from(frames), destination]);
      if (options.fail) throw new Error('native SVG job failed');
      if (options.pendingSvg) return options.pendingSvg();
      if (signal && signal.aborted) return { status: 'cancelled' };
      if (onProgress) onProgress(frames.length, frames.length);
      return options.svgReceipt || { status: 'succeeded', published: true, cleanupComplete: true };
    },
    pngRefusal: options.n12 ? (scale, transparent) => (scale !== 1 || transparent ? 'n12' : null) : undefined,
    exportPng: async (_destination, frames, onProgress, signal, requested) => {
      calls.push(['native-export', Array.from(frames)]);
      pngOptions.push(requested);
      if (options.fail) throw new Error('native job failed');
      if (options.pending) return new Promise((resolve) => signal.addEventListener('abort',
        () => resolve({ status: 'cancelled' }), { once: true }));
      if (onProgress) onProgress(frames.length, frames.length);
      return { status: 'succeeded' };
    },
  };
  vm.createContext(ctx);
  vm.runInContext(fs.readFileSync(path.join(root, 'src/js/adapters/native-main-svg-export.js'), 'utf8'), ctx, {filename:'native-main-svg-export.js'});
  vm.runInContext(
    between(exportSource, 'function exportNativeOpacity(){', '\nfunction exportEnsureLayer(') + '\n' +
    between(exportSource, 'async function exportRenderPNGsToDir(', '\n// ---- Browser-compatible video export') + '\n' +
    between(exportSource, 'function exportMainSvgWorkflow(){', '\nasync function exportGIFToPath(') + '\n' +
    between(exportSource, 'window.SMExport={', '\n  previewFrame:') +
    'exportSVGSequenceToDir:exportSVGSequenceToDir,svgSequenceJob:function(){throw Error("legacy SVG job must not be read");},' +
    between(exportSource, '  exportSVGSequence:async function(opts){', '\n  exportTIFFSequence:') + '\n};',
    ctx, { filename: 'visible-export.js' });
  vm.runInContext(between(timelineSource, "  var cancelBtn=document.getElementById('exp-cancel')", '\n})();'),
    ctx, { filename: 'visible-export-dialog.js' });
  return { ctx, calls, pngOptions };
}

test('visible native PNG command exports all 21 frames without a Paper save or release', async () => {
  const { ctx, calls } = harness(true);
  await ctx.click();
  assert.deepEqual(calls.map((call) => Array.isArray(call) ? [call[0], call[1].length] : call),
    ['picker', ['native-export', 21]]);
  assert.deepEqual(calls[1][1], Array.from({ length: 21 }, (_, i) => i));
  assert.equal(ctx.progEl.textContent, 'exportDone');
});

async function objectProjectExport(options, answer, expectText = 'exportDone') {
  const Project = require('../src/js/adapters/native-object-project.js');
  let installed = false;
  const exports = [];
  const metadata = {
    apiVersion: 2, instanceId: 'instance', documentId: 'blank-document', lifecycleGeneration: 1,
    documentSnapshotId: 'blank-snapshot', contentRevision: 0, canvasW: 64, canvasH: 64,
    fps: 24, totalFrames: 120, waIn: 0, waOut: 119, canvasBg: '#ffffff',
    documentDigest: 'a'.repeat(64), byteCount: 904, layers: [{ layerUid: 'layer-1' }],
    reference: null, undoDepth: 0, redoDepth: 0,
  };
  const manifest = Array.from({ length: 120 }, (_, i) => `frame_${String(i + 1).padStart(4, '0')}.png`);
  const project = Project.create({
    mapping: () => ({ cssBounds: { x: 0, y: 0, width: 64, height: 64 },
      physicalExtent: { width: 64, height: 64 }, compositionExtent: { width: 64, height: 64 }, reportedDpr: 1 }),
    frame: () => 0,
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
      exports.push(request);
      if (answer) return answer(request, metadata);
      return { apiVersion: 2, requestId: request.requestId, instanceId: metadata.instanceId,
        documentId: metadata.documentId, contentRevision: 0, documentSnapshotId: metadata.documentSnapshotId,
        status: 'succeeded', cleanupStatus: 'complete', externalEffectDisposition: 'committed',
        errorCode: null, artifactFiles: manifest, published: true, cleanupComplete: true };
    },
  });
  await project.openPath('/blank-120.json');
  const { ctx, calls } = harness(true, { totalFrames: 120, range: 'work', nativeAuthority: project, ...options });
  await ctx.click();
  if (expectText instanceof RegExp) assert.match(ctx.progEl.textContent, expectText);
  else assert.equal(ctx.progEl.textContent, expectText);
  assert.deepEqual(calls, ['picker']);
  assert.equal(exports.length, 1);
  return exports[0];
}

test('#2375 a failed native receipt shows its own reason, not a generic unconfirmed publication', async () => {
  const reason = 'scaled export of a layered composition is unavailable';
  await objectProjectExport({ scale: 2 }, (request, metadata) => ({ apiVersion: 2, requestId: request.requestId,
    instanceId: metadata.instanceId, documentId: metadata.documentId, contentRevision: 0,
    documentSnapshotId: metadata.documentSnapshotId, status: 'failed', cleanupStatus: 'complete',
    externalEffectDisposition: 'none', errorCode: 'frame_failed', errorMessage: reason, errorReason: null,
    artifactFiles: [], published: false, cleanupComplete: true }), new RegExp('exportError: Native export failed: ' + reason));
  // An uncorrelated failed receipt stays unconfirmed: its reason is not trusted.
  await objectProjectExport({}, () => ({ apiVersion: 2, requestId: 'other', status: 'failed', published: false,
    errorMessage: 'foreign reason' }), /exportError: Native export publication is unconfirmed/);
});

test('#2375 a request the host rejects shows the host reason', async () => {
  await objectProjectExport({ scale: 1.5, alpha: true }, () => {
    throw { code: 'unavailable', message: 'object export destination exists' };
  }, /exportError: object export destination exists/);
});

test('#2375 what the host would refuse is refused before the folder picker', async () => {
  // 320 x 13 = 4160 px, a negative scale, and options on the N12 job (no object project).
  for (const [options, message] of [[{ scale: 13 }, /limited to 4096 px per side \(4160x2340 requested\)/],
    [{ scale: -1 }, /needs a finite scale above 0/],
    [{ alpha: true, n12: true }, /needs 1× with an opaque background/], [{ scale: 2, n12: true }, /needs 1× with an opaque background/]]) {
    const { ctx, calls } = harness(true, options);
    await ctx.click();
    assert.deepEqual(calls, [], JSON.stringify(options));
    assert.match(ctx.progEl.textContent, message);
  }
  const allowed = harness(true, { scale: 12.8 }); // 4096 x 2304: exactly the bound
  await allowed.ctx.click();
  assert.equal(allowed.ctx.progEl.textContent, 'exportDone');
});

test('#2375 the modal scale and transparent background reach the native PNG request; 1x opaque adds nothing', async () => {
  const plain = await objectProjectExport({});
  for (const key of ['scale', 'transparentBackground']) assert.equal(Object.hasOwn(plain, key), false, key);
  for (const [options, scale, transparent] of [[{ scale: 2 }, 2, undefined], [{ alpha: true }, undefined, true],
    [{ scale: 0.5, alpha: true }, 0.5, true], [{ scale: 4 }, 4, undefined], [{ scale: 1.5 }, 1.5, undefined],
    [{ scale: 1280 / 1920 }, 1280 / 1920, undefined]]) {
    const request = await objectProjectExport(options);
    assert.equal(request.scale, scale, JSON.stringify(options));
    assert.equal(request.transparentBackground, transparent, JSON.stringify(options));
    // The owner still proves the 1x project extent; the host sizes the scaled target.
    assert.deepEqual([request.outputSpec.width, request.outputSpec.height], [64, 64]);
    assert.deepEqual(request.frameRange, { start: 0, end: 119 });
  }
});

test('ordinary 120-frame Work area PNG command reaches the actual object session and full manifest', async () => {
  const Project = require('../src/js/adapters/native-object-project.js');
  let installed = false;
  const exports = [];
  const metadata = {
    apiVersion: 2, instanceId: 'instance', documentId: 'blank-document', lifecycleGeneration: 1,
    documentSnapshotId: 'blank-snapshot', contentRevision: 0, canvasW: 64, canvasH: 64,
    fps: 24, totalFrames: 120, waIn: 0, waOut: 119, canvasBg: '#ffffff',
    documentDigest: 'a'.repeat(64), byteCount: 904, layers: [{ layerUid: 'layer-1' }],
    reference: null, undoDepth: 0, redoDepth: 0,
  };
  const manifest = Array.from({ length: 120 }, (_, i) => `frame_${String(i + 1).padStart(4, '0')}.png`);
  const project = Project.create({
    mapping: () => ({ cssBounds: { x: 0, y: 0, width: 64, height: 64 },
      physicalExtent: { width: 64, height: 64 }, compositionExtent: { width: 64, height: 64 }, reportedDpr: 1 }),
    frame: () => 0,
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
      exports.push(request);
      return { apiVersion: 2, requestId: request.requestId, instanceId: metadata.instanceId,
        documentId: metadata.documentId, contentRevision: 0, documentSnapshotId: metadata.documentSnapshotId,
        status: 'succeeded', cleanupStatus: 'complete', externalEffectDisposition: 'committed',
        errorCode: null, artifactFiles: manifest, published: true, cleanupComplete: true };
    },
  });
  await project.openPath('/blank-120.json');
  const before = JSON.stringify(project.info());
  const { ctx, calls } = harness(true, { totalFrames: 120, range: 'work', nativeAuthority: project });
  await ctx.click();
  assert.equal(ctx.progEl.textContent, 'exportDone');
  assert.equal(exports.length, 1);
  assert.equal(exports[0].contentRevision, 0);
  assert.equal(exports[0].documentSnapshotId, 'blank-snapshot');
  assert.equal(exports[0].lifecycleGeneration, 1);
  assert.deepEqual(exports[0].frameRange, { start: 0, end: 119 });
  assert.equal(exports[0].frame, 0);
  assert.equal(Object.hasOwn(exports[0], 'frames'), false);
  assert.equal(JSON.stringify(project.info()), before);
  assert.deepEqual(calls, ['picker']);
});

test('#2375 native scaled and transparent PNG requests reach the native job, never a picker-less refusal or legacy release', async () => {
  for (const [options, expected] of [[{ scale: 2 }, { scale: 2, transparentBackground: false }],
    [{ alpha: true }, { scale: 1, transparentBackground: true }], [{}, { scale: 1, transparentBackground: false }]]) {
    const { ctx, calls, pngOptions } = harness(true, options);
    await ctx.click();
    assert.deepEqual(calls.map((call) => Array.isArray(call) ? call[0] : call), ['picker', 'native-export']);
    assert.deepEqual({ ...pngOptions[0] }, expected);
    assert.equal(ctx.progEl.textContent, 'exportDone');
  }
});

test('native failure and indeterminate authority never start a second writer', async () => {
  for (const options of [{ fail: true }, { active: false }]) {
    const { ctx, calls } = harness(true, options);
    await ctx.click();
    assert.equal(calls.includes('legacy-save'), false);
    assert.equal(calls.includes('release'), false);
    assert.match(ctx.progEl.textContent, /exportError/);
  }
});

test('visible native cancel waits for terminal cancellation without success or legacy fallback', async () => {
  const { ctx, calls } = harness(true, { pending: true });
  const running = ctx.click();
  await new Promise(setImmediate);
  assert.equal(ctx.cancelBtn.style.display, '');
  ctx.cancel();
  await running;
  assert.deepEqual(calls.map((call) => Array.isArray(call) ? call[0] : call), ['picker', 'native-export']);
  assert.equal(ctx.progEl.textContent, 'exportCancelled');
  assert.equal(ctx.cancelBtn.style.display, 'none');
});

test('native workflow binds one pinned job and observes Rust cancellation', async () => {
  const operations = [];
  const abort = new AbortController();
  const identity = { instanceId: 'instance-a', documentId: 'document-a', contentRevision: 7 };
  const receipt = (status) => ({ jobId: 'job-a', status, progress: 0 });
  const target = { exporter: {
    begin: () => ({ operation: 'job.export.png.begin' }),
    status: () => ({ operation: 'job.export.png.status' }),
    cancel: () => ({ operation: 'job.export.png.cancel' }),
    observe: (_request, response) => ({ receipt: response }),
  } };
  const ports = { bindOutput: async (binding) => { operations.push(['bind', binding.expectedRevision]); },
    sleep: async () => { operations.push('sleep'); } };
  const application = { dispatch: async (request) => {
    operations.push(request.operation);
    if (request.operation === 'query.document.snapshot.acquire') return { snapshot: true };
    return receipt(request.operation === 'job.export.png.cancel' ? 'cancelled' : 'running');
  } };
  const result = await workflow.run(ports, { successful: (value) => value }, application,
    target, identity, { frames: [{ sourceFrame: 0 }] },
    (_current, operation) => ({ operation }), (prefix) => prefix, '/tmp/native-out', [0],
    () => abort.abort(), abort.signal);
  assert.equal(result.status, 'cancelled');
  assert.deepEqual(operations, [['bind', 7], 'query.document.snapshot.acquire',
    'job.export.png.begin', 'job.export.png.cancel']);

  const before = [];
  const alreadyAborted = new AbortController(); alreadyAborted.abort();
  const preflight = await workflow.run({ bindOutput: () => before.push('bind') }, {}, {}, {}, identity,
    { frames: [] }, () => ({}), () => 'unused', '/tmp/native-out', [], null, alreadyAborted.signal);
  assert.equal(preflight.status, 'cancelled');
  assert.deepEqual(before, []);
});

test('a native Lottie command shows the typed unavailable refusal without a Paper save (#2343 B1)', async () => {
  const { ctx, calls } = harness(true, { format: 'lottie' });
  ctx.SMExport.exportLottie = async () => ctx.exportNativeUnavailable('Lottie');
  await ctx.click();
  assert.deepEqual(calls, [], 'no legacy save, release, picker or export');
  assert.equal(ctx.progEl.textContent, 'exportError: Lottie export is not available for native projects yet.');
});

test('legacy-owned command retains its frame-save path; browser native export is unavailable', async () => {
  const legacy = harness(false);
  legacy.ctx.SMExport.exportPNGSequence = async () => ({ ok: true });
  await legacy.ctx.click();
  assert.deepEqual(legacy.calls, ['legacy-save']);

  const browser = harness(true, { browser: true });
  await browser.ctx.click();
  assert.deepEqual(browser.calls, []);
  assert.match(browser.ctx.progEl.textContent, /preview navigateur/);
});

test('visible native SVG exports the literal inclusive range without save, release or legacy job',async()=>{
  const {ctx,calls}=harness(true,{format:'svg'});await ctx.click();
  assert.deepEqual(calls.map(c=>Array.isArray(c)?c[0]:c),['picker','native-svg']);
  assert.deepEqual(calls[1][1],Array.from({length:21},(_,i)=>i));
  assert.match(calls[1][2],/^\/out\/nemo-native-svg-/);
  assert.equal(ctx.progEl.textContent,'exportDone');assert.equal(ctx.cancelBtn.style.display,'none');
  ctx.cancel();assert.equal(calls.length,2,'native SVG never reaches legacy cancellation');
});
test('native SVG render-manager ToDir uses the same native entry without a picker',async()=>{
  const {ctx,calls}=harness(true,{format:'svg'}),progress=[];
  const result=await ctx.SMExport.exportSVGSequenceToDir('/batch/',{start:2,end:4,scale:1,onProgress:(...v)=>progress.push(v)});
  assert.equal(result.ok,true);assert.match(result.dir,/^\/batch\/nemo-native-svg-/);
  assert.deepEqual(calls.map(c=>c[0]),['native-svg']);assert.deepEqual(calls[0][1],[2,3,4]);
  assert.deepEqual(progress,[[3,3]]);
});
test('native SVG picker cancellation and pre-aborted callers dispatch nothing',async()=>{
  const cancelled=harness(true,{format:'svg',cancelPicker:true});await cancelled.ctx.click();
  assert.deepEqual(cancelled.calls,['picker']);assert.equal(cancelled.ctx.progEl.textContent,'exportCancelled');
  const aborted=harness(true,{format:'svg'}),signal={aborted:true};
  assert.equal((await aborted.ctx.SMExport.exportSVGSequence({start:0,end:1,signal})).cancelled,true);
  assert.equal((await aborted.ctx.SMExport.exportSVGSequenceToDir('/batch',{start:0,end:1,signal})).cancelled,true);
  assert.deepEqual(aborted.calls,[]);
  const controller=new AbortController(),during=harness(true,{format:'svg',pick:()=>{controller.abort();return '/out';}});
  assert.equal((await during.ctx.SMExport.exportSVGSequence({start:0,end:1,signal:controller.signal})).cancelled,true);
  assert.deepEqual(during.calls,['picker']);
});
test('native SVG indeterminate or older opacity owner is explicitly unavailable before picker',async()=>{
  for(const options of [{active:false},{olderOpacity:true},{scale:2}]){
    const {ctx,calls}=harness(true,{format:'svg',...options});await ctx.click();
    assert.deepEqual(calls,[]);assert.match(ctx.progEl.textContent,/exportError/);
    ctx.cancel();assert.deepEqual(calls,[]);
  }
});
test('native SVG invalid bounded range is refused before picker or loop allocation',async()=>{
  for(const [start,end] of [[-1,1],[2,1],[0.5,1],[0,Infinity],[null,1]]){
    const {ctx,calls}=harness(true,{format:'svg'});
    await assert.rejects(ctx.SMExport.exportSVGSequence({start,end}),/frame range is invalid/);
    assert.deepEqual(calls,[]);
  }
});
test('native SVG past one 32-frame batch says why in the user language, before picker or job',async()=>{
  // A new project's 120-frame work area, exported from the dialog's default range: refused with the reason, not "invalid".
  const fr=require('../src/js/adapters/i18n-native-labels.js').fr;
  const key='Native SVG export writes at most {n} frames per export for now; shorten the work area.';
  assert.equal(typeof fr[key],'string');
  const {ctx,calls}=harness(true,{format:'svg',range:'wa',totalFrames:120});
  ctx.SM={t:(k)=>k==='exportError'?'Erreur : {e}':fr[k]||k};
  await ctx.click();
  assert.deepEqual(calls,[]);
  assert.equal(ctx.progEl.textContent,'Erreur : '+fr[key].replace('{n}','32'));
  const english=harness(true,{format:'svg'});
  const refused=await english.ctx.SMExport.exportSVGSequenceToDir('/batch',{start:0,end:32});
  assert.deepEqual({...refused},{ok:false,unavailable:true,error:key.replace('{n}','32')});
  assert.deepEqual(english.calls,[]);
  const bounded=harness(true,{format:'svg'});
  assert.equal((await bounded.ctx.SMExport.exportSVGSequenceToDir('/batch',{start:0,end:31})).ok,true);
  assert.equal(bounded.calls[0][1].length,32);
});
test('native SVG failures never report publication, release or fall back to legacy',async()=>{
  for(const options of [{fail:true},{svgReceipt:{status:'running'}},{svgReceipt:{status:'succeeded',published:false,cleanupComplete:true}}]){
    const {ctx,calls}=harness(true,{format:'svg',...options});await ctx.click();
    assert.deepEqual(calls.map(c=>Array.isArray(c)?c[0]:c),['picker','native-svg']);
    assert.match(ctx.progEl.textContent,/exportError/);
  }
});
test('native synchronous SVG hides live cancel and a stale cancel cannot enter the legacy job',async()=>{
  let resolve;const pending=new Promise(r=>{resolve=r;});
  const {ctx,calls}=harness(true,{format:'svg',pendingSvg:()=>pending}),running=ctx.click();
  await new Promise(setImmediate);assert.equal(ctx.cancelBtn.style.display,'none');
  ctx.cancel();resolve({status:'succeeded',published:true,cleanupComplete:true});await running;
  assert.equal(ctx.progEl.textContent,'exportDone');
  assert.deepEqual(calls.map(c=>Array.isArray(c)?c[0]:c),['picker','native-svg']);
});
test('legacy-owned SVG keeps its existing save path and browser native SVG cannot fall back',async()=>{
  const legacy=harness(false,{format:'svg'});await legacy.ctx.click();
  assert.deepEqual(legacy.calls,['legacy-save','picker',['legacy-svg-run',0,20]]);
  const browser=harness(true,{format:'svg',browser:true});await browser.ctx.click();
  assert.deepEqual(browser.calls,[]);assert.match(browser.ctx.progEl.textContent,/preview navigateur/);
});

test('native SVG picker intent cannot export a changed owner or revision',async()=>{
  for(const field of ['instanceId','documentId','contentRevision','documentSnapshotId','lifecycleGeneration']){
    const pin={instanceId:'instance',documentId:'document',contentRevision:0,documentSnapshotId:'snapshot-0',lifecycleGeneration:1};
    const {ctx,calls}=harness(true,{format:'svg',identity:()=>pin,pick:()=>{pin[field]=field==='contentRevision'||field==='lifecycleGeneration'?2:'changed';return '/out';}});
    await ctx.click();assert.deepEqual(calls,['picker']);assert.match(ctx.progEl.textContent,/owner changed/);
  }
});

test('legacy browser SVG keeps its evaluator and download contract only when native-inactive',async()=>{
  const {ctx,calls}=harness(false,{format:'svg',browser:true});
  const result=await ctx.SMExport.exportSVGSequence({start:3,end:9});
  assert.equal(result.ok,true);assert.equal(result.browserFallback,true);
  assert.deepEqual(calls,[['legacy-svg-evaluate',3],['browser-blob','<svg>legacy</svg>','image/svg+xml'],
    ['browser-download','frame_0001.svg','blob:svg-fixture'],['browser-revoke','blob:svg-fixture']]);
});
