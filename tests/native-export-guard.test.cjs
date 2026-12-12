'use strict';
// E-export-guard-rive-ae (#2357/#2375): on a native object project
// state.layers and state.cameraKeys are projections, so the legacy Rive and
// After Effects camera exporters must never run: AE camera reads the native
// script (tests/native-ae-camera-main-export.test.cjs) and refuses typed when
// that adapter is absent; Rive goes to the native desktop job
// (tests/native-rive-main-export.test.cjs), as Lottie does
// (tests/native-lottie-main-export.test.cjs).
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const ROOT = path.join(__dirname, '..');
const read = (f) => fs.readFileSync(path.join(ROOT, f), 'utf8');

function sandbox(blocksLegacy, file, authority = {}, tauri = false) {
  const exportSrc = read('src/js/export.js');
  const guard = exportSrc.slice(exportSrc.indexOf('function exportNativeOpacity(){'), exportSrc.indexOf('\nfunction exportEnsureLayer('));
  const effects = [];
  const window = {
    NemoNativeOpacityCutover: { blocksLegacy: () => blocksLegacy, isActive: () => true, ...authority },
    NemoNativeMainRiveExport: require('../src/js/adapters/native-main-rive-export.js'),
  };
  const context = vm.createContext({
    window, effects, URL: { createObjectURL() { effects.push('blob'); return 'blob:x'; }, revokeObjectURL() {} },
    Blob: function Blob() {}, document: { createElement() { effects.push('anchor'); return { click() {} }; } },
    fetch() { effects.push('fetch'); throw new Error('network'); },
    state: { cameraLayerOn: true, cameraKeys: [{ f: 0 }], canvasW: 100, canvasH: 100 },
    exportFrameRange() { effects.push('range'); return { start: 0, end: 1 }; },
    exportPickSaveFile() { effects.push('picker'); return null; },
    exportWriteText() { effects.push('write'); },
    exportTauriAvailable() { return tauri; },
  });
  vm.runInContext(guard, context);
  vm.runInContext(read(file), context);
  return { exporters: window.SMExport, effects };
}

test('Rive export refuses typed on a native project with no native Rive job, without touching Rive Editor', async () => {
  const { exporters, effects } = sandbox(true, 'src/js/rive-export.js');
  const result = await exporters.exportRive({ start: 0, end: 1 });
  assert.deepEqual({ ok: result.ok, unavailable: result.unavailable }, { ok: false, unavailable: true });
  assert.equal(result.error, 'Rive export is not available for native projects yet.');
  assert.deepEqual(effects, []);
});

test('Rive export on a native project runs the native desktop job, never the legacy editor calls', async () => {
  const calls = [];
  const exportRive = async (frames) => {
    calls.push(frames);
    return { status: 'succeeded', externalEffectDisposition: 'committed', rive: { artboardName: 'Nemo_1', shapeCount: 2 } };
  };
  const { exporters, effects } = sandbox(true, 'src/js/rive-export.js', { exportRive }, true);
  const result = await exporters.exportRive({ start: 0, end: 1 });
  assert.deepEqual({ ...result }, { ok: true, artboardName: 'Nemo_1', shapeCount: 2 });
  assert.deepEqual(calls.map((frames) => [...frames]), [[0, 1]]);
  assert.deepEqual(effects, ['range'], 'only the range is read; no fetch reaches the editor from the page');
});

test('AE camera export refuses typed on a native project without its native adapter and writes nothing', async () => {
  const { exporters, effects } = sandbox(true, 'src/js/ae-camera-export.js');
  const result = await exporters.exportAECamera({});
  assert.deepEqual({ ok: result.ok, unavailable: result.unavailable }, { ok: false, unavailable: true });
  assert.equal(result.error, 'After Effects camera export is not available for native projects yet.');
  assert.deepEqual(effects, []);
});

test('legacy projects still reach the exporters past the guard', async () => {
  const ae = sandbox(false, 'src/js/ae-camera-export.js');
  const result = await ae.exporters.exportAECamera({});
  assert.notEqual(result.unavailable, true);
  const rive = sandbox(false, 'src/js/rive-export.js');
  await rive.exporters.exportRive({ start: 0, end: 1 }).catch(() => {});
  assert.ok(rive.effects.includes('range'), 'Rive export proceeds on a legacy project');
});

test('Lottie and Rive are routed to their native workflows ahead of the legacy builders', () => {
  const source = read('src/js/export.js');
  for (const front of ['async function exportLottieToPath(outPath,opts){', '  exportLottie:async function(opts){']) {
    const body = source.slice(source.indexOf(front));
    const native = body.indexOf('await exportNativeLottie().'), legacy = body.indexOf('lottieBuild(');
    assert.ok(native > 0 && native < legacy, front);
  }
  assert.match(source, /exportNativeLottie\(\)\{return window\.NemoNativeMainLottieExport\.create\(\{authority:exportNativeOpacity,/);
  assert.equal(source.includes("exportNativeUnavailable('Lottie')"), false);
  assert.equal(read('src/js/rive-export.js').includes("exportNativeUnavailable('Rive')"), false);
  const rive = read('src/js/rive-export.js');
  const body = rive.slice(rive.indexOf('async function exportRive(opts){'));
  const native = body.indexOf('await exportNativeRive().run(opts);'), legacy = body.indexOf('riveEnsureInit(');
  assert.ok(native > 0 && native < legacy, 'Rive reaches the native job before the legacy editor client');
  assert.match(source, /exportNativeRive\(\)\{return window\.NemoNativeMainRiveExport\.create\(\{authority:exportNativeOpacity,/);
});

test('the export modal surfaces the refusal as the visible error line', () => {
  const t = read('src/js/timeline.js');
  assert.match(t, /else\{progEl\.textContent=SM\.t\('exportError'\)\.replace\('\{e\}',res\.error\|\|/);
  // A native Rive cancel after the first editor call carries the partial-artboard note.
  assert.match(t, /if\(res\.cancelled\)\{progEl\.textContent=SM\.t\('exportCancelled'\)\+\(res\.note\|\|''\);\}/);
});
