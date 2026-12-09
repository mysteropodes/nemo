'use strict';
// Mac trial 7d8d0e32 (point 11): MP4/ProRes on a native project reached the PNG
// exporter with a request the native object exporter rejects, and the user saw
// "invalid original object export request". The video exporters must refuse up
// front with the typed unavailable result instead.
const assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path'), test = require('node:test'), vm = require('node:vm');
const src = fs.readFileSync(path.join(__dirname, '../src/js/export.js'), 'utf8');
const body = name => { const i = src.indexOf('async function ' + name + '('); assert.ok(i >= 0, name); return src.slice(i, src.indexOf('\n', src.indexOf('\n', i) + 1)); };
test('MP4 and ProRes exporters open with the native-unavailable guard, before any range, temp dir or render', () => {
  for (const [name, label] of [['exportMP4ToPath', 'MP4 video'], ['exportProResToPath', 'ProRes video']]) {
    const head = body(name);
    assert.ok(head.includes("exportNativeUnavailable('" + label + "')"), name);
    assert.ok(!/exportFrameRange|exportTempDirPath|exportRenderPNGsToDir/.test(head), name + ' touches the renderer before the guard');
  }
});
test('the public dialog entry points (picker first) and the GIF exporters are guarded too', () => {
  for (const [marker, label] of [['  exportMP4:async function(opts){', 'MP4 video'], ['  exportProRes:async function(opts){', 'ProRes video'],
    ['  exportGIF:async function(opts){', 'GIF'], ['async function exportGIFToPath(outPath,opts){', 'GIF']]) {
    const i = src.indexOf(marker); assert.ok(i >= 0, marker);
    assert.ok(src.slice(i, i + marker.length + 120).includes("exportNativeUnavailable('" + label + "')"), marker);
  }
});
test('the guard returns a readable typed refusal on a native project and nothing otherwise', () => {
  const guard = src.slice(src.indexOf('function exportNativeOpacity(){'), src.indexOf('\nfunction exportEnsureLayer('));
  const make = blocks => vm.runInNewContext(guard + ';exportNativeUnavailable', { window: { NemoNativeOpacityCutover: { blocksLegacy: () => blocks } } });
  assert.deepEqual(JSON.parse(JSON.stringify(make(true)('MP4 video'))), { ok: false, unavailable: true, error: 'MP4 video export is not available for native projects yet.' });
  assert.equal(make(false)('MP4 video'), null);
});
